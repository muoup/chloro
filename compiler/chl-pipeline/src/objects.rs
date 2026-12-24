use crate::pipeline_error;
use chl_log::CHLResult;
use chl_log::catalogue::driver as catalogue;
use chl_pipeline_data::config::LinkEntry;
use object::write::Object;
use object::{
    Architecture, BinaryFormat, Endianness, Object as _, ObjectSymbol, SectionFlags, SectionKind,
    elf,
};
use std::path::Path;

pub(crate) fn defined_globals(path: &Path) -> CHLResult<Vec<String>> {
    let data = read(path)?;
    let file = parse(path, &data)?;
    Ok(file
        .symbols()
        .filter(|symbol| symbol.is_global() && !symbol.is_undefined())
        .filter_map(|symbol| {
            symbol
                .name()
                .ok()
                .filter(|name| !name.is_empty())
                .map(str::to_string)
        })
        .collect())
}

pub(crate) fn write_dependent_libraries(
    output: &Path,
    like: Option<&Path>,
    links: &[LinkEntry],
) -> CHLResult<()> {
    let (format, architecture, endianness) = target_from_sample(like);
    let mut object = Object::new(format, architecture, endianness);
    let section = object.add_section(
        Vec::new(),
        b".deplibs".to_vec(),
        SectionKind::Elf(elf::SHT_LLVM_DEPENDENT_LIBRARIES),
    );
    object.section_mut(section).flags = SectionFlags::Elf {
        sh_flags: (elf::SHF_MERGE | elf::SHF_STRINGS) as u64,
    };
    let mut contents = Vec::new();
    for link in links {
        contents.extend(link.name.as_bytes());
        contents.push(0);
    }
    object.set_section_data(section, contents, 1);
    let bytes = object
        .write()
        .map_err(|error| failure("write", output, error.to_string()))?;
    std::fs::write(output, bytes).map_err(|error| failure("write", output, error.to_string()))
}

fn target_from_sample(sample: Option<&Path>) -> (BinaryFormat, Architecture, Endianness) {
    if let Some(path) = sample
        && let Ok(data) = std::fs::read(path)
        && let Ok(file) = object::File::parse(&*data)
    {
        return (file.format(), file.architecture(), file.endianness());
    }
    host_target()
}

fn host_target() -> (BinaryFormat, Architecture, Endianness) {
    let architecture = match std::env::consts::ARCH {
        "x86_64" => Architecture::X86_64,
        "x86" => Architecture::I386,
        "aarch64" => Architecture::Aarch64,
        "arm" => Architecture::Arm,
        "riscv64" => Architecture::Riscv64,
        "riscv32" => Architecture::Riscv32,
        _ => Architecture::Unknown,
    };
    let endianness = if cfg!(target_endian = "little") {
        Endianness::Little
    } else {
        Endianness::Big
    };
    (BinaryFormat::Elf, architecture, endianness)
}

fn read(path: &Path) -> CHLResult<Vec<u8>> {
    std::fs::read(path).map_err(|error| failure("read", path, error.to_string()))
}

fn parse<'a>(path: &Path, data: &'a [u8]) -> CHLResult<object::File<'a>> {
    object::File::parse(data).map_err(|error| failure("parse", path, error.to_string()))
}

fn failure(operation: &str, path: &Path, error: String) -> chl_log::error::CHLError {
    pipeline_error(
        &catalogue::FILE_OPERATION,
        (
            operation.into(),
            "object file".into(),
            Some(format!("{}", path.display())),
            error,
        ),
    )
}
