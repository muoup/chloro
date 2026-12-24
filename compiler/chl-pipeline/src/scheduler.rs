use crate::backends;
use crate::pipeline::{FailurePolicy, PipelineFailure};
use crate::{COMPILER_STACK_SIZE, pipeline_error};
use chl_hir::intrinsic_types::INTRINSIC_IMPORTS;
use chl_hir_lowering::generate_hmir;
use chl_hmir_lowering::{env::HMIREnvironment, generate_mir};
use chl_lmir::LMIRUnit;
use chl_log::{
    CHLResult,
    catalogue::driver as catalogue,
    error::{CHLError, context::from_token_range},
};
use chl_mir_analysis::{MIRAnalysisOptions, analyze};
use chl_mir_lowering::generate_lmir;
use chl_namespace::module::{ModulePath, NamespacePath};
use chl_parsing::preparse::PreparseConfig;
use chl_parsing::{parse_ast, preparse};
use chl_pipeline_data::internal_storage::resource_path;
use chl_pipeline_data::jobs::CompilationStep;
use chl_pipeline_data::{CompilationUnit, GlobalCompilationContext};
use chl_preparse_data::{Import, ImportPath};
use chl_tokens::{TokenIter, TokenRange};
use chl_util::format::{dump_data, dumps_enabled, with_dump_directory, with_dump_file};
use chl_util::identifier::CHLIdent;
use fs2::FileExt;
use rustc_hash::FxHashSet;
use std::any::Any;
use std::collections::VecDeque;
use std::io::{ErrorKind, Write};
use std::num::NonZeroUsize;
use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};
use std::sync::{Mutex, mpsc};

enum Task {
    PreParse(CompilationUnit),
    HMIR(CompilationUnit),
    Compile(CompilationUnit),
}

enum WorkerEvent {
    Step(CompilationUnit, CompilationStep),
    PreParsed(CompilationUnit, CHLResult<Vec<CompilationUnit>>),
    Finished(CompilationUnit, Result<(), (CompilationStep, CHLError)>),
    Panicked(Box<dyn Any + Send>),
}

pub(crate) fn run_waves(
    context: &GlobalCompilationContext,
    completed: &mut FxHashSet<CompilationUnit>,
    roots: impl IntoIterator<Item = CompilationUnit>,
    until: CompilationStep,
    policy: FailurePolicy,
    mut on_start: impl FnMut(&CompilationUnit, CompilationStep),
) -> Result<(), Vec<PipelineFailure>> {
    let mut seen = FxHashSet::default();
    let mut pending = VecDeque::new();
    for unit in roots {
        if !completed.contains(&unit) && seen.insert(unit.clone()) {
            pending.push_back(unit);
        }
    }
    if pending.is_empty() {
        return Ok(());
    }

    let workers = std::thread::available_parallelism().map_or(1, NonZeroUsize::get);
    let dumps = dumps_enabled();
    let (work_tx, work_rx) = mpsc::channel::<Task>();
    let work_rx = Mutex::new(work_rx);
    let (event_tx, event_rx) = mpsc::channel::<WorkerEvent>();

    std::thread::scope(|scope| {
        let work_tx = work_tx;
        for _ in 0..workers {
            let work_rx = &work_rx;
            let event_tx = event_tx.clone();
            std::thread::Builder::new()
                .stack_size(COMPILER_STACK_SIZE)
                .spawn_scoped(scope, move || {
                    with_dump_directory(context.config.internal_directory.clone(), dumps, || {
                        worker_loop(context, until, work_rx, &event_tx);
                    });
                })
                .expect("failed to spawn a compiler worker thread");
        }
        drop(event_tx);

        let mut failures = Vec::new();

        let mut in_flight = 0;
        let mut preparsed = Vec::new();
        let mut preparsed_set = FxHashSet::default();
        loop {
            let dispatching = failures.is_empty() || policy == FailurePolicy::Continue;
            while dispatching && in_flight < workers {
                let Some(unit) = pending.pop_front() else {
                    break;
                };
                context.module_db.register_unit(&unit);
                on_start(&unit, CompilationStep::PreParse);
                work_tx
                    .send(Task::PreParse(unit))
                    .expect("compiler workers are active");
                in_flight += 1;
            }
            if in_flight == 0 {
                break;
            }
            match event_rx
                .recv()
                .expect("compiler workers hold a sender until they exit")
            {
                WorkerEvent::PreParsed(unit, Ok(imports)) => {
                    in_flight -= 1;
                    for imported in imports {
                        if !completed.contains(&imported) && seen.insert(imported.clone()) {
                            pending.push_back(imported);
                        }
                    }
                    preparsed_set.insert(unit.clone());
                    preparsed.push(unit);
                }
                WorkerEvent::PreParsed(unit, Err(error)) => {
                    in_flight -= 1;
                    failures.push(PipelineFailure {
                        unit,
                        step: CompilationStep::PreParse,
                        error,
                    });
                }
                WorkerEvent::Panicked(payload) => resume_unwind(payload),
                WorkerEvent::Step(..) | WorkerEvent::Finished(..) => {
                    unreachable!("unexpected worker event during preparse wave")
                }
            }
        }

        if until == CompilationStep::PreParse {
            completed.extend(preparsed);
            return finish_failures(failures);
        }
        if !failures.is_empty() && policy == FailurePolicy::Halt {
            return Err(failures);
        }

        let wave2: VecDeque<_> = match failures.is_empty() {
            true => preparsed.into(),
            false => preparsed
                .into_iter()
                .filter(|unit| {
                    import_units_for_unit(context, unit)
                        .unwrap_or_default()
                        .iter()
                        .all(|imp| completed.contains(imp) || preparsed_set.contains(imp))
                })
                .collect(),
        };
        let hmir_done = run_fixed_wave(
            wave2,
            workers,
            policy,
            CompilationStep::HMIR,
            Task::HMIR,
            &work_tx,
            &event_rx,
            &mut failures,
            &mut on_start,
        );

        if until == CompilationStep::HMIR {
            completed.extend(hmir_done);
            return finish_failures(failures);
        }
        if !failures.is_empty() && policy == FailurePolicy::Halt {
            return Err(failures);
        }

        let wave3: VecDeque<_> = match failures.is_empty() {
            true => hmir_done.into(),
            false => {
                let hmir_set: FxHashSet<_> = hmir_done.iter().cloned().collect();
                let is_ready = |unit: &CompilationUnit| {
                    completed.contains(unit) || hmir_set.contains(unit)
                };
                hmir_done
                    .into_iter()
                    .filter(|unit| transitive_imports_ready(context, unit, &is_ready))
                    .collect()
            }
        };
        let compiled = run_fixed_wave(
            wave3,
            workers,
            policy,
            CompilationStep::MIR,
            Task::Compile,
            &work_tx,
            &event_rx,
            &mut failures,
            &mut on_start,
        );
        completed.extend(compiled);

        finish_failures(failures)
    })
}

fn finish_failures(failures: Vec<PipelineFailure>) -> Result<(), Vec<PipelineFailure>> {
    if failures.is_empty() {
        Ok(())
    } else {
        Err(failures)
    }
}

#[allow(clippy::too_many_arguments)]
fn run_fixed_wave(
    mut queue: VecDeque<CompilationUnit>,
    workers: usize,
    policy: FailurePolicy,
    initial_step: CompilationStep,
    make_task: impl Fn(CompilationUnit) -> Task,
    work_tx: &mpsc::Sender<Task>,
    event_rx: &mpsc::Receiver<WorkerEvent>,
    failures: &mut Vec<PipelineFailure>,
    on_start: &mut impl FnMut(&CompilationUnit, CompilationStep),
) -> Vec<CompilationUnit> {
    let mut in_flight = 0;
    let mut succeeded = Vec::new();
    loop {
        let dispatching = failures.is_empty() || policy == FailurePolicy::Continue;
        while dispatching && in_flight < workers {
            let Some(unit) = queue.pop_front() else {
                break;
            };
            on_start(&unit, initial_step);
            work_tx
                .send(make_task(unit))
                .expect("compiler workers are active");
            in_flight += 1;
        }
        if in_flight == 0 {
            break;
        }
        match event_rx
            .recv()
            .expect("compiler workers hold a sender until they exit")
        {
            WorkerEvent::Step(unit, step) => on_start(&unit, step),
            WorkerEvent::Finished(unit, Ok(())) => {
                in_flight -= 1;
                succeeded.push(unit);
            }
            WorkerEvent::Finished(unit, Err((step, error))) => {
                in_flight -= 1;
                failures.push(PipelineFailure { unit, step, error });
            }
            WorkerEvent::Panicked(payload) => resume_unwind(payload),
            WorkerEvent::PreParsed(..) => {
                unreachable!("unexpected preparse event during fixed wave")
            }
        }
    }
    succeeded
}

fn worker_loop(
    context: &GlobalCompilationContext,
    until: CompilationStep,
    work_rx: &Mutex<mpsc::Receiver<Task>>,
    event_tx: &mpsc::Sender<WorkerEvent>,
) {
    loop {
        let task = match work_rx.lock().expect("work queue poisoned").recv() {
            Ok(task) => task,
            Err(_) => break,
        };
        let event = match catch_unwind(AssertUnwindSafe(|| execute_task(context, until, task, event_tx)))
        {
            Ok(event) => event,
            Err(payload) => WorkerEvent::Panicked(payload),
        };
        if event_tx.send(event).is_err() {
            break;
        }
    }
}

fn execute_task(
    context: &GlobalCompilationContext,
    until: CompilationStep,
    task: Task,
    event_tx: &mpsc::Sender<WorkerEvent>,
) -> WorkerEvent {
    match task {
        Task::PreParse(unit) => {
            let result = create_dump_file(context, &unit)
                .and_then(|()| with_unit_dump(context, &unit, || preparse_unit(context, &unit)));
            WorkerEvent::PreParsed(unit, result)
        }
        Task::HMIR(unit) => {
            let result = with_unit_dump(context, &unit, || parse_and_hmir(context, &unit))
                .map_err(|error| (CompilationStep::HMIR, error));
            WorkerEvent::Finished(unit, result)
        }
        Task::Compile(unit) => {
            let result = with_unit_dump(context, &unit, || {
                compile_unit(context, &unit, until, |step| {
                    let _ = event_tx.send(WorkerEvent::Step(unit.clone(), step));
                })
            });
            WorkerEvent::Finished(unit, result)
        }
    }
}

fn transitive_imports_ready(
    context: &GlobalCompilationContext,
    root: &CompilationUnit,
    is_ready: &impl Fn(&CompilationUnit) -> bool,
) -> bool {
    let mut seen = FxHashSet::default();
    let mut queue = VecDeque::new();
    seen.insert(root.clone());
    queue.push_back(root.clone());
    while let Some(unit) = queue.pop_front() {
        let Some(imports) = import_units_for_unit(context, &unit) else {
            return false;
        };
        for import in imports {
            if !is_ready(&import) {
                return false;
            }
            if seen.insert(import.clone()) {
                queue.push_back(import);
            }
        }
    }
    true
}

fn create_dump_file(context: &GlobalCompilationContext, unit: &CompilationUnit) -> CHLResult<()> {
    if !dumps_enabled() {
        return Ok(());
    }
    let dump_path = resource_path(context, unit, ".dump");
    let parent = dump_path.parent().unwrap();
    std::fs::create_dir_all(parent).map_err(|error| {
        pipeline_error(
            &catalogue::FILE_OPERATION,
            (
                "create".into(),
                "dump directory".into(),
                Some(format!("{}", parent.display())),
                format!("{}", error),
            ),
        )
    })?;
    std::fs::File::create(&dump_path).map_err(|error| {
        pipeline_error(
            &catalogue::FILE_OPERATION,
            (
                "create".into(),
                "dump file".into(),
                Some(format!("{}", dump_path.display())),
                format!("{}", error),
            ),
        )
    })?;
    Ok(())
}

fn with_unit_dump<T>(
    context: &GlobalCompilationContext,
    unit: &CompilationUnit,
    work: impl FnOnce() -> T,
) -> T {
    if !dumps_enabled() {
        return work();
    }
    with_dump_file(resource_path(context, unit, ".dump"), work)
}

fn dump_enabled_for(context: &GlobalCompilationContext, unit: &CompilationUnit) -> bool {
    let package = context.config.packages.get(unit.package());
    !package.builtin || context.config.verbose
}

fn preparse_unit(
    context: &GlobalCompilationContext,
    unit: &CompilationUnit,
) -> CHLResult<Vec<CompilationUnit>> {
    let package = context.config.packages.get(unit.package());
    let file_path = unit.module().as_path().to_path_buf();
    let file_contents = std::fs::read_to_string(&file_path).map_err(|error| {
        pipeline_error(
            &catalogue::FILE_OPERATION,
            (
                "read".into(),
                "source file".into(),
                Some(format!("{}", file_path.display())),
                format!("{}", error),
            ),
        )
    })?;

    let lexer_options = chl_lexer::LexerOptions {
        freestanding: context.config.compiler.flags.freestanding,
        nostdinc: context.config.compiler.flags.nostdinc,
    };
    let tokens = chl_lexer::lex_with_context(
        file_contents.as_str(),
        &file_path,
        &package.lexer_includes(&file_path),
        &package.defines,
        lexer_options,
    )?;

    let preparse_config = PreparseConfig {
        module_mode: context.config.module_mode,
        scope: context.config.packages.scope(unit.package()),
    };
    let mut output = preparse(
        &preparse_config,
        TokenIter::new(&tokens, file_path.clone()),
        file_path.to_string_lossy().into_owned(),
        unit.namespace().clone(),
    )?;

    if !package.intrinsic {
        output.imports.extend(
            INTRINSIC_IMPORTS
                .iter()
                .map(|s| import_from_module_path(ModulePath::from_source_path(s))),
        );
    }

    let imports = output
        .imports
        .iter()
        .flat_map(|import| &import.paths)
        .map(|path| resolve_import(context, unit, path))
        .collect::<CHLResult<Vec<_>>>()?;

    context
        .module_db
        .preparse_registry
        .insert_module(output.module_symbols.clone());
    context
        .module_db
        .lex_tokens
        .insert(unit.namespace().clone(), tokens.into_boxed_slice());
    context
        .module_db
        .preparse_base
        .insert(unit.namespace().clone(), output);

    Ok(imports)
}

fn parse_and_hmir(context: &GlobalCompilationContext, unit: &CompilationUnit) -> CHLResult<()> {
    let dump = dump_enabled_for(context, unit);
    let pp_data = context.module_db.preparse_base.get(unit.namespace());
    let lexemes = context.module_db.lex_tokens.get(unit.namespace());

    let parsed_ast = parse_ast(
        TokenIter::new(&lexemes, unit.module().as_path().to_path_buf()),
        pp_data.as_ref(),
        &context.module_db.preparse_registry,
    )?;
    if dump {
        dump_data(&parsed_ast);
    }

    let hmir = generate_hmir(
        &parsed_ast,
        context.module_db.hmir.allocate(),
        unit.namespace().clone(),
    )?;
    if dump {
        dump_data(&hmir);
    }

    context.module_db.hmir.insert(hmir);
    Ok(())
}

fn compile_unit(
    context: &GlobalCompilationContext,
    unit: &CompilationUnit,
    until: CompilationStep,
    mut on_step: impl FnMut(CompilationStep),
) -> Result<(), (CompilationStep, CHLError)> {
    let dump = dump_enabled_for(context, unit);
    let hmir = context
        .module_db
        .hmir
        .get(unit.namespace())
        .expect("HMIR unit not found for its compilation unit");
    let mut env = HMIREnvironment::new(context, unit, &hmir);
    generate_mir(hmir.as_ref(), &mut env).map_err(|error| (CompilationStep::MIR, error))?;
    let mir = env.finish();

    if dump {
        dump_data(&mir);
    }

    if !context.config.compiler.unsafe_flags.no_analysis {
        analyze(&mir, MIRAnalysisOptions::default())
            .map_err(|error| (CompilationStep::MIR, error))?;
    }

    if until == CompilationStep::MIR {
        return Ok(());
    }

    on_step(CompilationStep::Codegen);

    let module = unit.module().as_path();
    if context.config.header_modules.contains(module) {
        let header = chl_c_header::generate_header(&mir);
        context
            .headers
            .lock()
            .expect("Deadlock on headers mutex")
            .insert(module.to_path_buf(), header);
    }
    let lmir = generate_lmir(&mir, &context.config.compiler.flags)
        .map_err(|error| (CompilationStep::Codegen, error))?;

    if dump {
        dump_data(&lmir);
    }

    emit_object(context, unit, &lmir).map_err(|error| (CompilationStep::Codegen, error))
}

fn emit_object(
    context: &GlobalCompilationContext,
    unit: &CompilationUnit,
    lmir: &LMIRUnit,
) -> CHLResult<()> {
    let object_path = resource_path(context, unit, ".o");
    if let Some(parent) = object_path.parent() {
        std::fs::create_dir_all(parent).map_err(|error| {
            pipeline_error(
                &catalogue::FILE_OPERATION,
                (
                    "create".into(),
                    "object directory".into(),
                    Some(format!("{}", parent.display())),
                    format!("{}", error),
                ),
            )
        })?;
    }
    let object_path_str = object_path.to_str().ok_or(pipeline_error(
        &catalogue::PATH_ENCODING,
        "internal directory".into(),
    ))?;

    let buffer = backends::compile(lmir, object_path_str, &context.config.compiler)?;

    let mut file =
        std::fs::File::create(&object_path).expect("Failed to create object file");

    file.lock_exclusive()
        .expect("Failed to lock object file for writing");
    file.write_all(&buffer)
        .expect("Failed to write object file");

    context
        .unit_symbols
        .lock()
        .expect("Deadlock on unit symbols mutex")
        .insert(unit.clone(), lmir.defined_globals());
    context
        .linking_files
        .lock()
        .expect("Deadlock on linking files mutex")
        .insert(object_path);
    Ok(())
}

fn resolve_import(
    context: &GlobalCompilationContext,
    importer: &CompilationUnit,
    path: &ImportPath,
) -> CHLResult<CompilationUnit> {
    let unknown_module = || {
        CHLError::new(
            catalogue::UNKNOWN_MODULE.bind(path.written.to_string()),
            from_token_range(&path.span),
        )
    };
    let single_file_import = || {
        CHLError::new(
            catalogue::SINGLE_FILE_IMPORT.bind(path.written.to_string()),
            from_token_range(&path.span),
        )
    };
    let packages = &context.config.packages;
    let Some(resolved) = &path.resolved else {
        return Err(if context.config.module_mode {
            unknown_module()
        } else {
            single_file_import()
        });
    };
    let imported = packages.locate(resolved).ok_or_else(unknown_module)?;
    if !context.config.module_mode && !packages.get(imported.package()).builtin {
        return Err(single_file_import());
    }

    let source = imported.module().as_path();
    match std::fs::metadata(source) {
        Ok(metadata) if metadata.is_file() => {}
        Err(error) if !matches!(error.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory) => {
            return Err(CHLError::new(
                catalogue::FILE_OPERATION.bind((
                    "inspect".into(),
                    "source file".into(),
                    Some(source.display().to_string()),
                    error.to_string(),
                )),
                from_token_range(&path.span),
            ));
        }
        _ => return Err(unknown_module()),
    }

    let owner = packages.get(imported.package());
    if imported.package() != importer.package() && !owner.exports(source) {
        let package = owner
            .name
            .as_ref()
            .map(ToString::to_string)
            .unwrap_or_default();
        return Err(CHLError::new(
            catalogue::UNEXPORTED_MODULE.bind((path.written.to_string(), package)),
            from_token_range(&path.span),
        ));
    }
    Ok(imported)
}

pub fn import_units_for_unit(
    context: &GlobalCompilationContext,
    unit: &CompilationUnit,
) -> Option<Vec<CompilationUnit>> {
    context
        .module_db
        .preparse_base
        .lock()
        .get(unit.namespace())
        .map(|preparse| import_units(context, &preparse.imports).collect())
}

fn import_units<'a>(
    context: &'a GlobalCompilationContext,
    imports: &'a [Import],
) -> impl Iterator<Item = CompilationUnit> + 'a {
    imports
        .iter()
        .flat_map(|import| &import.paths)
        .filter_map(|path| path.resolved.as_ref())
        .filter_map(|resolved| context.config.packages.locate(resolved))
}

fn import_from_module_path(path: ModulePath) -> Import {
    let segments = path
        .as_path()
        .components()
        .map(|component| CHLIdent::new(component.as_os_str().to_string_lossy().as_ref()))
        .collect::<Vec<_>>();
    let namespace = NamespacePath::new(segments);
    Import {
        paths: vec![ImportPath {
            written: namespace.clone(),
            resolved: Some(namespace),
            span: TokenRange::internal(),
        }],
        alias: None,
    }
}
