//! Pinceles compartidos como código QR por ibis Paint.
//!
//! El formato no está documentado. Lo observado: "IPBZ", una versión, dos
//! bytes más y los ajustes comprimidos con DEFLATE, en orden big-endian. Solo
//! se leen los datos que se han podido identificar: el nombre y el grosor. El
//! resto de los números no tiene etiquetas, así que no se interpreta. Las
//! texturas no van dentro del código, solo sus identificadores.

use crate::inflate::inflate;

const NOT_A_BRUSH: &str = "el código QR no es un pincel compartido";
const UNKNOWN: &str = "este pincel usa un formato que todavía no se reconoce";

#[derive(Debug, PartialEq)]
pub struct SharedBrush {
    pub name: String,
    /// Grosor en píxeles del lienzo.
    pub thickness: f32,
}

pub fn parse(payload: &[u8]) -> Result<SharedBrush, &'static str> {
    if !payload.starts_with(b"IPBZ") {
        return Err(NOT_A_BRUSH);
    }
    if payload.get(4..6) != Some(&[0, 2]) {
        return Err(UNKNOWN);
    }
    let packed = payload.get(8..).ok_or(UNKNOWN)?;
    let (data, _) = inflate(packed, 1 << 20).ok_or(UNKNOWN)?;
    let thickness = f32::from_be_bytes(data.get(20..24).ok_or(UNKNOWN)?.try_into().unwrap());
    if !(thickness > 0.0 && thickness <= 2000.0) {
        return Err(UNKNOWN);
    }
    let name = find_name(&data).ok_or(UNKNOWN)?;
    Ok(SharedBrush { name, thickness })
}

/// El nombre va después de dos identificadores de 16 bytes, cada uno
/// precedido por su longitud.
fn find_name(data: &[u8]) -> Option<String> {
    const SIXTEEN: [u8; 4] = [0, 0, 0, 16];
    (24..data.len().saturating_sub(42)).find_map(|at| {
        if data[at..at + 4] != SIXTEEN || data[at + 20..at + 24] != SIXTEEN {
            return None;
        }
        let len = u16::from_be_bytes([data[at + 40], data[at + 41]]) as usize;
        let text = std::str::from_utf8(data.get(at + 42..at + 42 + len)?).ok()?;
        (!text.trim().is_empty() && !text.chars().any(char::is_control)).then(|| text.to_string())
    })
}
