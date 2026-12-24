use crate::error::OsuDbError;
use byteorder::{LittleEndian, ReadBytesExt};

/// Reads an unsigned LEB128 integer from a byte slice cursor.
///
/// # Errors
/// Returns `OsuDbError::UnexpectedEof` if the cursor ends prematurely,
/// or `OsuDbError::MalformedUleb128` if the encoded integer exceeds 64 bits.
pub fn read_uleb128(cursor: &mut &[u8]) -> Result<usize, OsuDbError> {
    let mut result: usize = 0;
    let mut shift: u32 = 0;
    loop {
        if cursor.is_empty() {
            return Err(OsuDbError::UnexpectedEof);
        }
        let byte = cursor[0];
        *cursor = &cursor[1..];
        result |= ((byte & 0x7F) as usize) << shift;
        if (byte & 0x80) == 0 {
            return Ok(result);
        }
        shift += 7;
        if shift >= 64 {
            return Err(OsuDbError::MalformedUleb128);
        }
    }
}

/// Encodes an unsigned integer as ULEB128 into the destination buffer.
#[allow(clippy::cast_possible_truncation)]
pub fn write_uleb128(buf: &mut Vec<u8>, mut value: usize) {
    while value >= 0x80 {
        buf.push(((value as u8) & 0x7F) | 0x80);
        value >>= 7;
    }
    buf.push(value as u8);
}

/// Reads an osu! binary string (`0x00` empty or `0x0B` length-prefixed UTF-8).
///
/// Uses `String::from_utf8_lossy` to gracefully tolerate legacy 2008 beatmap metadata.
///
/// # Errors
/// Returns `OsuDbError::InvalidStringPrefix` if the indicator byte is not `0x00` or `0x0B`.
pub fn read_osu_string(cursor: &mut &[u8]) -> Result<String, OsuDbError> {
    if cursor.is_empty() {
        return Err(OsuDbError::UnexpectedEof);
    }
    let flag = cursor[0];
    *cursor = &cursor[1..];

    match flag {
        0x00 => Ok(String::new()),
        0x0B => {
            let len = read_uleb128(cursor)?;
            if cursor.len() < len {
                return Err(OsuDbError::UnexpectedEof);
            }
            let bytes = &cursor[..len];
            *cursor = &cursor[len..];
            Ok(String::from_utf8_lossy(bytes).to_string())
        }
        other => Err(OsuDbError::InvalidStringPrefix(other)),
    }
}

/// Writes an osu! string to a byte buffer (`0x00` for empty, `0x0B` + ULEB128 + UTF-8 bytes otherwise).
pub fn write_osu_string(buf: &mut Vec<u8>, text: &str) {
    if text.is_empty() {
        buf.push(0x00);
    } else {
        buf.push(0x0B);
        let bytes = text.as_bytes();
        write_uleb128(buf, bytes.len());
        buf.extend_from_slice(bytes);
    }
}

/// Tagged conditional value used in osu! binary serialization (`OsuConditionalRead`).
#[derive(Debug, Clone, PartialEq)]
pub enum ConditionalValue {
    Bool(bool),
    Byte(u8),
    UShort(u16),
    UInt(u32),
    ULong(u64),
    SByte(i8),
    Short(i16),
    Int(i32),
    Long(i64),
    Char(char),
    String(String),
    Float(f32),
    Double(f64),
    Decimal([u8; 16]),
    DateTime(i64),
    ByteArray(Vec<u8>),
    CharArray(String),
}

impl ConditionalValue {
    #[must_use]
    pub fn as_i32(&self) -> Option<i32> {
        match *self {
            Self::Int(v) => Some(v),
            Self::Short(v) => Some(i32::from(v)),
            Self::Byte(v) => Some(i32::from(v)),
            Self::SByte(v) => Some(i32::from(v)),
            Self::UShort(v) => Some(i32::from(v)),
            Self::UInt(v) => i32::try_from(v).ok(),
            Self::Long(v) => i32::try_from(v).ok(),
            _ => None,
        }
    }

    #[must_use]
    pub fn as_f64(&self) -> Option<f64> {
        match *self {
            Self::Double(v) => Some(v),
            Self::Float(v) => Some(f64::from(v)),
            Self::Int(v) => Some(f64::from(v)),
            _ => None,
        }
    }
}

/// Reads a tagged conditional value (`ObjType` byte followed by value).
///
/// Specifically supports tag 12 (`f32`) and tag 13 (`f64`) for star ratings.
///
/// # Errors
/// Returns `OsuDbError::InvalidConditionalTag` or `UnexpectedEof`.
pub fn read_conditional_value(cursor: &mut &[u8]) -> Result<ConditionalValue, OsuDbError> {
    if cursor.is_empty() {
        return Err(OsuDbError::UnexpectedEof);
    }
    let tag = cursor[0];
    *cursor = &cursor[1..];

    match tag {
        1 => {
            let b = read_u8(cursor)?;
            Ok(ConditionalValue::Bool(b != 0))
        }
        2 => Ok(ConditionalValue::Byte(read_u8(cursor)?)),
        3 => Ok(ConditionalValue::UShort(read_u16(cursor)?)),
        4 => Ok(ConditionalValue::UInt(read_u32(cursor)?)),
        5 => Ok(ConditionalValue::ULong(read_u64(cursor)?)),
        6 => {
            let b = read_u8(cursor)?;
            #[allow(clippy::cast_possible_wrap)]
            Ok(ConditionalValue::SByte(b as i8))
        }
        7 => Ok(ConditionalValue::Short(read_i16(cursor)?)),
        8 => Ok(ConditionalValue::Int(read_i32(cursor)?)),
        9 => Ok(ConditionalValue::Long(read_i64(cursor)?)),
        10 => {
            let b = read_u8(cursor)?;
            Ok(ConditionalValue::Char(b as char))
        }
        11 => {
            let len = read_uleb128(cursor)?;
            if cursor.len() < len {
                return Err(OsuDbError::UnexpectedEof);
            }
            let slice = &cursor[..len];
            *cursor = &cursor[len..];
            Ok(ConditionalValue::String(
                String::from_utf8_lossy(slice).to_string(),
            ))
        }
        12 => Ok(ConditionalValue::Float(read_f32(cursor)?)),
        13 => Ok(ConditionalValue::Double(read_f64(cursor)?)),
        14 => {
            let slice = read_exact_bytes(cursor, 16)?;
            let mut arr = [0u8; 16];
            arr.copy_from_slice(slice);
            Ok(ConditionalValue::Decimal(arr))
        }
        15 => Ok(ConditionalValue::DateTime(read_i64(cursor)?)),
        16 => {
            let n = read_i32(cursor)?;
            if n > 0 {
                let len = usize::try_from(n).map_err(|_| {
                    OsuDbError::MalformedBinary("Negative byte array length".to_string())
                })?;
                let slice = read_exact_bytes(cursor, len)?;
                Ok(ConditionalValue::ByteArray(slice.to_vec()))
            } else {
                Ok(ConditionalValue::ByteArray(Vec::new()))
            }
        }
        17 => {
            let n = read_i32(cursor)?;
            if n > 0 {
                let len = usize::try_from(n).map_err(|_| {
                    OsuDbError::MalformedBinary("Negative char array length".to_string())
                })?;
                let slice = read_exact_bytes(cursor, len)?;
                Ok(ConditionalValue::CharArray(
                    String::from_utf8_lossy(slice).to_string(),
                ))
            } else {
                Ok(ConditionalValue::CharArray(String::new()))
            }
        }
        other => Err(OsuDbError::InvalidConditionalTag(other)),
    }
}

/// Reads exactly `len` bytes from the cursor.
///
/// # Errors
/// Returns `OsuDbError::UnexpectedEof` if fewer than `len` bytes remain.
pub fn read_exact_bytes<'a>(cursor: &mut &'a [u8], len: usize) -> Result<&'a [u8], OsuDbError> {
    if cursor.len() < len {
        return Err(OsuDbError::UnexpectedEof);
    }
    let slice = &cursor[..len];
    *cursor = &cursor[len..];
    Ok(slice)
}

/// Reads a single byte.
///
/// # Errors
/// Returns `OsuDbError::UnexpectedEof` if cursor is empty.
pub fn read_u8(cursor: &mut &[u8]) -> Result<u8, OsuDbError> {
    if cursor.is_empty() {
        return Err(OsuDbError::UnexpectedEof);
    }
    let byte = cursor[0];
    *cursor = &cursor[1..];
    Ok(byte)
}

/// Reads a boolean flag (`u8 != 0`).
///
/// # Errors
/// Returns `OsuDbError::UnexpectedEof` if cursor is empty.
pub fn read_bool(cursor: &mut &[u8]) -> Result<bool, OsuDbError> {
    Ok(read_u8(cursor)? != 0)
}

/// Reads a 16-bit signed integer (LE).
///
/// # Errors
/// Returns `OsuDbError::UnexpectedEof` if fewer than 2 bytes remain.
pub fn read_i16(cursor: &mut &[u8]) -> Result<i16, OsuDbError> {
    cursor
        .read_i16::<LittleEndian>()
        .map_err(|_| OsuDbError::UnexpectedEof)
}

/// Reads a 16-bit unsigned integer (LE).
///
/// # Errors
/// Returns `OsuDbError::UnexpectedEof` if fewer than 2 bytes remain.
pub fn read_u16(cursor: &mut &[u8]) -> Result<u16, OsuDbError> {
    cursor
        .read_u16::<LittleEndian>()
        .map_err(|_| OsuDbError::UnexpectedEof)
}

/// Reads a 32-bit signed integer (LE).
///
/// # Errors
/// Returns `OsuDbError::UnexpectedEof` if fewer than 4 bytes remain.
pub fn read_i32(cursor: &mut &[u8]) -> Result<i32, OsuDbError> {
    cursor
        .read_i32::<LittleEndian>()
        .map_err(|_| OsuDbError::UnexpectedEof)
}

/// Reads a 32-bit unsigned integer (LE).
///
/// # Errors
/// Returns `OsuDbError::UnexpectedEof` if fewer than 4 bytes remain.
pub fn read_u32(cursor: &mut &[u8]) -> Result<u32, OsuDbError> {
    cursor
        .read_u32::<LittleEndian>()
        .map_err(|_| OsuDbError::UnexpectedEof)
}

/// Reads a 64-bit signed integer (LE).
///
/// # Errors
/// Returns `OsuDbError::UnexpectedEof` if fewer than 8 bytes remain.
pub fn read_i64(cursor: &mut &[u8]) -> Result<i64, OsuDbError> {
    cursor
        .read_i64::<LittleEndian>()
        .map_err(|_| OsuDbError::UnexpectedEof)
}

/// Reads a 64-bit unsigned integer (LE).
///
/// # Errors
/// Returns `OsuDbError::UnexpectedEof` if fewer than 8 bytes remain.
pub fn read_u64(cursor: &mut &[u8]) -> Result<u64, OsuDbError> {
    cursor
        .read_u64::<LittleEndian>()
        .map_err(|_| OsuDbError::UnexpectedEof)
}

/// Reads a 32-bit float (LE).
///
/// # Errors
/// Returns `OsuDbError::UnexpectedEof` if fewer than 4 bytes remain.
pub fn read_f32(cursor: &mut &[u8]) -> Result<f32, OsuDbError> {
    cursor
        .read_f32::<LittleEndian>()
        .map_err(|_| OsuDbError::UnexpectedEof)
}

/// Reads a 64-bit float (LE).
///
/// # Errors
/// Returns `OsuDbError::UnexpectedEof` if fewer than 8 bytes remain.
pub fn read_f64(cursor: &mut &[u8]) -> Result<f64, OsuDbError> {
    cursor
        .read_f64::<LittleEndian>()
        .map_err(|_| OsuDbError::UnexpectedEof)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::assert_is_empty)]
mod tests {
    use super::*;

    #[test]
    fn test_uleb128_roundtrip() {
        let values = [0, 1, 127, 128, 255, 300, 16384, 1_000_000];
        for v in values {
            let mut buf = Vec::new();
            write_uleb128(&mut buf, v);
            let mut cursor = buf.as_slice();
            let decoded = read_uleb128(&mut cursor).unwrap();
            assert_eq!(decoded, v);
            assert!(cursor.is_empty());
        }
    }

    #[test]
    fn test_osu_string_roundtrip() {
        let mut buf = Vec::new();
        write_osu_string(&mut buf, "");
        write_osu_string(&mut buf, "Megumin");
        write_osu_string(&mut buf, "Tiếng Việt 123");

        let mut cursor = buf.as_slice();
        assert_eq!(read_osu_string(&mut cursor).unwrap(), "");
        assert_eq!(read_osu_string(&mut cursor).unwrap(), "Megumin");
        assert_eq!(read_osu_string(&mut cursor).unwrap(), "Tiếng Việt 123");
        assert!(cursor.is_empty());
    }

    #[test]
    fn test_conditional_value_tags() {
        let data = vec![
            12, 0, 0, 0x80, 0x3F, // f32: 1.0 (tag 12)
            13, 0, 0, 0, 0, 0, 0, 0, 0x40, // f64: 2.0 (tag 13)
            8, 4, 0, 0, 0, // i32: 4 (tag 8)
        ];
        let mut cursor = data.as_slice();
        let val12 = read_conditional_value(&mut cursor).unwrap();
        assert_eq!(val12.as_f64(), Some(1.0));
        let val13 = read_conditional_value(&mut cursor).unwrap();
        assert_eq!(val13.as_f64(), Some(2.0));
        let val8 = read_conditional_value(&mut cursor).unwrap();
        assert_eq!(val8.as_i32(), Some(4));
    }
}
