use chl_compile_config::ArchitectureConfig;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HIRIntrinsicType {
    Void,
    Unreachable,
    Str,
    Bool,
    Integer { signed: bool, bytes: u8 },
    Float { bytes: u8 },
    Builtin { size: usize, alignment: usize },
}

pub const INTRINSIC_IMPORTS: &[&str] = &["intrinsic/assertion.chl"];

pub fn is_intrinsic_type(name: &str) -> bool {
    resolve_intrinsic_type(name, &ArchitectureConfig::new(8, 8)).is_some()
}

pub fn resolve_intrinsic_type(
    name: &str,
    arch: &ArchitectureConfig,
) -> Option<HIRIntrinsicType> {
    let ptr = arch.pointer_size();
    let single = match name {
        "void" => HIRIntrinsicType::Void,
        "unreachable" => HIRIntrinsicType::Unreachable,
        "str" => HIRIntrinsicType::Str,
        "bool" | "_Bool" => HIRIntrinsicType::Bool,
        "i8" => HIRIntrinsicType::Integer { signed: true, bytes: 1 },
        "i16" => HIRIntrinsicType::Integer { signed: true, bytes: 2 },
        "i32" => HIRIntrinsicType::Integer { signed: true, bytes: 4 },
        "i64" if ptr >= 8 => HIRIntrinsicType::Integer { signed: true, bytes: 8 },
        "u8" => HIRIntrinsicType::Integer { signed: false, bytes: 1 },
        "u16" => HIRIntrinsicType::Integer { signed: false, bytes: 2 },
        "u32" => HIRIntrinsicType::Integer { signed: false, bytes: 4 },
        "u64" if ptr >= 8 => HIRIntrinsicType::Integer { signed: false, bytes: 8 },
        "isize" => HIRIntrinsicType::Integer { signed: true, bytes: ptr as u8 },
        "usize" => HIRIntrinsicType::Integer { signed: false, bytes: ptr as u8 },
        "f32" => HIRIntrinsicType::Float { bytes: 4 },
        "f64" if ptr >= 8 => HIRIntrinsicType::Float { bytes: 8 },
        "__builtin_va_list" => HIRIntrinsicType::Builtin { size: 24, alignment: 8 },
        "__float128" => HIRIntrinsicType::Builtin { size: 16, alignment: 16 },
        _ => return resolve_c_specifiers(name, arch),
    };
    Some(single)
}

fn resolve_c_specifiers(name: &str, arch: &ArchitectureConfig) -> Option<HIRIntrinsicType> {
    let (mut signed, mut unsigned, mut shorts, mut longs) = (0u8, 0u8, 0u8, 0u8);
    let (mut chars, mut ints, mut floats, mut doubles, mut complex) = (0u8, 0u8, 0u8, 0u8, 0u8);

    for word in name.split_ascii_whitespace() {
        match word {
            "signed" => signed += 1,
            "unsigned" => unsigned += 1,
            "short" => shorts += 1,
            "long" => longs += 1,
            "char" => chars += 1,
            "int" => ints += 1,
            "float" => floats += 1,
            "double" => doubles += 1,
            "_Complex" => complex += 1,
            _ => return None,
        }
    }

    match (signed, unsigned, shorts, longs, chars, ints, floats, doubles, complex) {
        (0, 0, 0, 0, 0, 0, 1, 0, 0) => Some(HIRIntrinsicType::Float { bytes: 4 }),
        (0, 0, 0, 0, 0, 0, 0, 1, 0) => {
            (arch.pointer_size() >= 8).then_some(HIRIntrinsicType::Float { bytes: 8 })
        }
        (0, 0, 0, 1, 0, 0, 0, 1, 0) => Some(HIRIntrinsicType::Float { bytes: 8 }),
        (0, 0, 0, 0, 0, 0, 1, 0, 1) | (0, 0, 0, 0..=1, 0, 0, 0, 1, 1) => {
            Some(HIRIntrinsicType::Float { bytes: 8 })
        }
        (s @ 0..=1, u @ 0..=1, 0, 0, 1, 0, 0, 0, 0) if s + u <= 1 => {
            Some(HIRIntrinsicType::Integer { signed: s == 1, bytes: 1 })
        }
        (s @ 0..=1, u @ 0..=1, 1, 0, 0, 0..=1, 0, 0, 0) if s + u <= 1 => {
            Some(HIRIntrinsicType::Integer { signed: u == 0, bytes: 2 })
        }
        (s @ 0..=1, u @ 0..=1, 0, 0, 0, i @ 0..=1, 0, 0, 0) if s + u <= 1 && s + u + i >= 1 => {
            Some(HIRIntrinsicType::Integer { signed: u == 0, bytes: 4 })
        }
        (s @ 0..=1, u @ 0..=1, 0, 1..=2, 0, 0..=1, 0, 0, 0) if s + u <= 1 => {
            Some(HIRIntrinsicType::Integer { signed: u == 0, bytes: 8 })
        }
        _ => None,
    }
}
