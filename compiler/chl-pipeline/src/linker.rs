use crate::objects::write_dependent_libraries;
use crate::pipeline_error;
use chl_log::CHLResult;
use chl_log::catalogue::driver as catalogue;
use chl_pipeline_data::config::{
    CodeModel, LinkEntry, LinkKind as LibraryLinkKind, RelocModel,
};
use chl_pipeline_data::{CompilerConfig, LtoMode, OptimizationLevel};
use std::collections::BTreeSet;
use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::process::Command;

#[derive(Debug, Clone, Copy)]
pub(crate) struct LtoLinkConfig {
    pub optimization: OptimizationLevel,
    pub code_model: Option<CodeModel>,
    pub reloc_model: Option<RelocModel>,
}

impl LtoLinkConfig {
    pub(crate) fn from_compiler(config: &CompilerConfig) -> Option<Self> {
        (config.lto == LtoMode::Full).then_some(Self {
            optimization: config.optimization_level,
            code_model: config.flags.code_model,
            reloc_model: config.flags.reloc_model,
        })
    }
}

pub(crate) enum LinkOutput<'a> {
    Executable {
        objects: &'a [PathBuf],
        nostdlib: bool,
    },
    Relocatable {
        own: &'a [PathBuf],
        dependencies: &'a [PathBuf],
        private_symbols: &'a BTreeSet<String>,
    },
}

pub(crate) struct LinkRequest<'a> {
    pub output: &'a Path,
    pub kind: LinkOutput<'a>,
    pub links: &'a [LinkEntry],
    pub lto: Option<LtoLinkConfig>,
}

#[derive(Debug, Clone)]
struct LinkerTool {
    name: &'static str,
    fuse_ld: Option<&'static str>,
    direct_bin: &'static str,
}

impl LinkerTool {
    fn lld() -> Self {
        Self {
            name: "lld",
            fuse_ld: Some("lld"),
            direct_bin: "ld.lld",
        }
    }

    fn mold() -> Self {
        Self {
            name: "mold",
            fuse_ld: Some("mold"),
            direct_bin: "ld.mold",
        }
    }

    fn ld(explicit: bool) -> Self {
        Self {
            name: "ld",
            fuse_ld: explicit.then_some("bfd"),
            direct_bin: "ld",
        }
    }
}

enum LinkerFlavor {
    Cc {
        driver: String,
        linker: Option<String>,
        no_gcc_plugin: bool,
    },
    Direct {
        binary: String,
    },
}

struct LinkerCommand {
    flavor: LinkerFlavor,
    command: Command,
}

impl LinkerCommand {
    fn new(flavor: LinkerFlavor) -> Self {
        let command = match &flavor {
            LinkerFlavor::Cc {
                driver,
                linker,
                no_gcc_plugin,
            } => {
                let mut cmd = Command::new(driver);
                if let Some(name) = linker {
                    cmd.arg(format!("-fuse-ld={name}"));
                }
                if *no_gcc_plugin {
                    cmd.arg("-fno-use-linker-plugin");
                }
                cmd
            }
            LinkerFlavor::Direct { binary } => Command::new(binary),
        };
        Self { flavor, command }
    }

    fn arg(&mut self, arg: impl AsRef<OsStr>) -> &mut Self {
        self.command.arg(arg);
        self
    }

    fn args(&mut self, args: impl IntoIterator<Item = impl AsRef<OsStr>>) -> &mut Self {
        self.command.args(args);
        self
    }

    fn linker_arg(&mut self, arg: &str) -> &mut Self {
        match &self.flavor {
            LinkerFlavor::Cc { .. } => {
                self.command.arg(format!("-Wl,{arg}"));
            }
            LinkerFlavor::Direct { .. } => {
                self.command.arg(arg);
            }
        }
        self
    }

    fn linker_args(&mut self, args: &[&str]) -> &mut Self {
        match &self.flavor {
            LinkerFlavor::Cc { .. } => {
                self.command.arg(format!("-Wl,{}", args.join(",")));
            }
            LinkerFlavor::Direct { .. } => {
                self.command.args(args);
            }
        }
        self
    }

    fn apply_lto(&mut self, tool: &LinkerTool, lto: LtoLinkConfig) -> CHLResult<()> {
        let opt = match lto.optimization {
            OptimizationLevel::O0 => "0",
            OptimizationLevel::O1 => "1",
            OptimizationLevel::O2 | OptimizationLevel::Osize => "2",
            OptimizationLevel::O3 | OptimizationLevel::Ofast => "3",
        };
        let code_model = match lto.code_model {
            Some(CodeModel::Small) => Some("small"),
            Some(CodeModel::Kernel) => Some("kernel"),
            Some(CodeModel::Medium) => Some("medium"),
            Some(CodeModel::Large) => Some("large"),
            Some(CodeModel::Default) | None => None,
        };
        let reloc_model = match lto.reloc_model.unwrap_or_default() {
            RelocModel::Default | RelocModel::Pic => "pic",
            RelocModel::Static => "static",
            RelocModel::DynamicNoPic => "dynamic-no-pic",
        };

        if tool.name == "lld" {
            self.linker_arg(&format!("--lto-O{opt}"));
            if let Some(model) = code_model {
                let flag = format!("-code-model={model}");
                self.linker_args(&["-mllvm", &flag]);
            }
            let reloc_flag = format!("-relocation-model={reloc_model}");
            self.linker_args(&["-mllvm", &reloc_flag]);
        } else {
            let plugin = find_llvm_gold(tool.name)?;
            let plugin_str = plugin.to_str().ok_or_else(|| {
                pipeline_error(&catalogue::PATH_ENCODING, "LLVMgold.so plugin path".into())
            })?;
            self.linker_args(&["-plugin", plugin_str]);
            self.linker_arg(&format!("-plugin-opt=O{opt}"));
            if let Some(model) = code_model {
                self.linker_arg(&format!("-plugin-opt=-code-model={model}"));
            }
            self.linker_arg(&format!("-plugin-opt=-relocation-model={reloc_model}"));
        }
        Ok(())
    }

    fn run(&mut self, kind: &str) -> CHLResult<()> {
        run(&mut self.command, kind)
    }
}

pub(crate) fn link(request: &LinkRequest<'_>) -> CHLResult<()> {
    let tool = resolve_linker()?;
    match request.kind {
        LinkOutput::Executable { objects, nostdlib } => {
            let driver = resolve_cc();
            let no_gcc_plugin = request.lto.is_some() && is_gcc_driver(&driver);
            let mut linker = LinkerCommand::new(LinkerFlavor::Cc {
                driver,
                linker: tool.fuse_ld.map(str::to_string),
                no_gcc_plugin,
            });
            if nostdlib {
                linker.arg("-nostdlib");
            }
            if let Some(lto) = request.lto {
                linker.apply_lto(&tool, lto)?;
            }
            linker.linker_arg("--gc-sections");
            linker.arg("-o").arg(request.output);
            linker.args(objects);

            for entry in request.links {
                match entry.kind {
                    LibraryLinkKind::System | LibraryLinkKind::Dynamic => {
                        linker.arg(format!("-l{}", entry.name));
                    }
                    LibraryLinkKind::Static => {
                        linker.linker_arg("-Bstatic");
                        linker.arg(format!("-l{}", entry.name));
                        linker.linker_arg("-Bdynamic");
                    }
                }
            }

            linker.run("executable")
        }
        LinkOutput::Relocatable {
            own,
            dependencies,
            private_symbols,
        } => {
            let mut inputs = own.iter().chain(dependencies).cloned().collect::<Vec<_>>();
            let deplibs = request.output.with_extension("deplibs.o");
            if !request.links.is_empty() && !inputs.is_empty() {
                write_dependent_libraries(&deplibs, inputs.first().map(PathBuf::as_path), request.links)?;
                inputs.push(deplibs.clone());
            }

            let reloc_tool = if tool.name == "mold" {
                default_linker()
            } else {
                tool
            };
            let mut linker = LinkerCommand::new(LinkerFlavor::Direct {
                binary: reloc_tool.direct_bin.to_string(),
            });
            if let Some(lto) = request.lto {
                linker.apply_lto(&reloc_tool, lto)?;
            }
            linker.arg("-r").arg("-o").arg(request.output).args(&inputs);
            let result = linker.run("relocatable");
            let _ = std::fs::remove_file(&deplibs);
            result?;

            if private_symbols.is_empty() {
                return Ok(());
            }
            localize_symbols(request.output, private_symbols)
        }
    }
}

fn localize_symbols(output: &Path, private_symbols: &BTreeSet<String>) -> CHLResult<()> {
    let list = output.with_extension("private");
    std::fs::write(
        &list,
        private_symbols.iter().cloned().collect::<Vec<_>>().join("\n"),
    )
    .map_err(|error| {
        pipeline_error(
            &catalogue::FILE_OPERATION,
            (
                "write".into(),
                "private symbol list".into(),
                Some(format!("{}", list.display())),
                format!("{}", error),
            ),
        )
    })?;
    let mut command = Command::new("objcopy");
    command
        .arg(format!("--localize-symbols={}", list.display()))
        .arg(output);
    let result = run(&mut command, "relocatable");
    let _ = std::fs::remove_file(&list);
    result
}

fn resolve_cc() -> String {
    std::env::var("CC")
        .ok()
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| "cc".to_string())
}

fn resolve_linker() -> CHLResult<LinkerTool> {
    if let Ok(raw) = std::env::var("LD") {
        let value = raw.trim();
        if !value.is_empty() {
            return match value {
                "lld" | "ld.lld" => Ok(LinkerTool::lld()),
                "mold" | "ld.mold" => Ok(LinkerTool::mold()),
                "ld" | "ld.bfd" | "bfd" => Ok(LinkerTool::ld(true)),
                other => Err(pipeline_error(
                    &catalogue::INVALID_CONFIG,
                    format!("unsupported linker '{other}' in LD; expected lld, mold, or ld"),
                )),
            };
        }
    }

    Ok(default_linker())
}

fn default_linker() -> LinkerTool {
    if find_in_path("ld.lld") {
        LinkerTool::lld()
    } else {
        LinkerTool::ld(false)
    }
}

fn find_in_path(binary: &str) -> bool {
    let Some(paths) = std::env::var_os("PATH") else {
        return false;
    };
    std::env::split_paths(&paths).any(|dir| dir.join(binary).is_file())
}

fn is_gcc_driver(cc: &str) -> bool {
    let Ok(output) = Command::new(cc).arg("--version").output() else {
        return false;
    };
    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    let lower = text.to_ascii_lowercase();
    !lower.contains("clang") && (lower.contains("gcc") || lower.contains("free software foundation"))
}

fn find_llvm_gold(linker_name: &str) -> CHLResult<PathBuf> {
    let mut candidates = Vec::new();
    if let Ok(output) = Command::new("llvm-config").arg("--libdir").output()
        && output.status.success()
    {
        let libdir = String::from_utf8_lossy(&output.stdout).trim().to_string();
        if !libdir.is_empty() {
            candidates.push(PathBuf::from(libdir).join("LLVMgold.so"));
        }
    }
    candidates.extend([
        PathBuf::from("/usr/lib/llvm22/lib/LLVMgold.so"),
        PathBuf::from("/usr/lib/LLVMgold.so"),
        PathBuf::from("/usr/lib64/LLVMgold.so"),
        PathBuf::from("/usr/local/lib/LLVMgold.so"),
    ]);

    candidates
        .into_iter()
        .find(|path| path.is_file())
        .ok_or_else(|| {
            pipeline_error(
                &catalogue::LINKER_EXECUTION,
                format!("LTO with '{linker_name}' requires LLVMgold.so, which was not found"),
            )
        })
}

fn run(command: &mut Command, kind: &str) -> CHLResult<()> {
    let output = command
        .output()
        .map_err(|error| pipeline_error(&catalogue::LINKER_EXECUTION, format!("{}", error)))?;
    match output.status.success() {
        true => Ok(()),
        false => Err(pipeline_error(
            &catalogue::LINKING_FAILED,
            (
                kind.into(),
                format!("{}", String::from_utf8_lossy(&output.stderr)),
            ),
        )),
    }
}
