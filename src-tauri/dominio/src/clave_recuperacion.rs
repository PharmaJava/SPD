//! Port del antiguo `src/dominio/clave-recuperacion.ts`.
//!
//! Clave de recuperación de la base de datos. La base se cifra con una CLAVE DE DATOS aleatoria de 256 bits que se
//! guarda envuelta con la contraseña (o con el sistema) y que, además, se exporta UNA vez como clave de recuperación
//! para guardarla fuera del ordenador.
//!
//! Formatos de exportación:
//!   - texto en grupos (Base32 + control) para imprimir o copiar a mano;
//!   - URI `otpauth://` para guardarla en una app de autenticación (Google Authenticator, Aegis, 2FAS…). ⚠️ Esas apps
//!     guardan secretos TOTP: el «código de 6 cifras» que enseñan NO sirve para nada; lo que vale es el secreto.
//!
//! FUNCIONES PURAS (sólo codificación); el azar lo pone quien llama.
//!
//! Las longitudes y los cortes se hacen sobre unidades UTF-16, como `String.length` y `slice` en el TS.

const ALFABETO: &[u8; 32] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ234567";

/// `\s` de JavaScript (espacios Unicode y fines de línea).
fn es_espacio_js(c: char) -> bool {
    matches!(
        c,
        '\u{0009}'
            | '\u{000A}'
            | '\u{000B}'
            | '\u{000C}'
            | '\u{000D}'
            | '\u{0020}'
            | '\u{00A0}'
            | '\u{1680}'
            | '\u{2000}'
            ..='\u{200A}'
                | '\u{2028}'
                | '\u{2029}'
                | '\u{202F}'
                | '\u{205F}'
                | '\u{3000}'
                | '\u{FEFF}'
    )
}

/// Separadores que se ignoran: espacios, guion y sus variantes tipográficas, y caracteres invisibles.
fn es_separador(c: char) -> bool {
    es_espacio_js(c)
        || matches!(
            c,
            '-' | '\u{2010}'..='\u{2015}' | '\u{2212}' | '\u{200B}'..='\u{200D}' | '\u{2060}' | '\u{FEFF}'
        )
}

fn limpiar(s: &str) -> String {
    s.to_uppercase()
        .chars()
        .filter(|c| !es_separador(*c))
        .collect()
}

/// Posición en el alfabeto de una unidad UTF-16 (como `ALFABETO.indexOf`), o `None`.
fn indice(u: u16) -> Option<u32> {
    if u > 0x7F {
        return None;
    }
    ALFABETO
        .iter()
        .position(|&a| a as u16 == u)
        .map(|i| i as u32)
}

pub fn a_base32(bytes: &[u8]) -> String {
    let (mut bits, mut valor, mut out) = (0u32, 0u32, String::new());
    for &b in bytes {
        valor = ((valor << 8) | b as u32) & 0xFFFF;
        bits += 8;
        while bits >= 5 {
            out.push(ALFABETO[((valor >> (bits - 5)) & 31) as usize] as char);
            bits -= 5;
        }
    }
    if bits > 0 {
        out.push(ALFABETO[((valor << (5 - bits)) & 31) as usize] as char);
    }
    out
}

pub fn de_base32(s: &str) -> Result<Vec<u8>, String> {
    let limpio = limpiar(s);
    let (mut bits, mut valor, mut out) = (0u32, 0u32, Vec::new());
    for c in limpio.chars() {
        let i = if c.is_ascii() { indice(c as u16) } else { None }
            .ok_or_else(|| "Carácter no válido en la clave de recuperación.".to_string())?;
        valor = ((valor << 5) | i) & 0xFFFF;
        bits += 5;
        if bits >= 8 {
            out.push(((valor >> (bits - 8)) & 255) as u8);
            bits -= 8;
        }
    }
    Ok(out)
}

/// Dos caracteres de control (suma ponderada módulo 1024) para detectar erratas al teclear.
fn control(base32: &[u16]) -> [u16; 2] {
    let mut s: u64 = 0;
    for (i, &u) in base32.iter().enumerate() {
        // indexOf devuelve -1 fuera del alfabeto: (-1 + 1) = 0
        let peso = indice(u).map(|x| x as u64 + 1).unwrap_or(0);
        s += peso * (i as u64 + 1);
    }
    s %= 1024;
    [
        ALFABETO[(s >> 5) as usize] as u16,
        ALFABETO[(s & 31) as usize] as u16,
    ]
}

/// Clave de datos de 32 bytes → texto «XXXX-XXXX-…» con control al final.
pub fn texto_recuperacion(clave: &[u8]) -> Result<String, String> {
    if clave.len() != 32 {
        return Err("La clave de datos debe tener 32 bytes.".into());
    }
    let b = a_base32(clave);
    let u: Vec<u16> = b.encode_utf16().collect();
    let c = control(&u);
    let completo: Vec<char> = b
        .chars()
        .chain(c.iter().map(|&x| x as u8 as char))
        .collect();
    Ok(completo
        .chunks(4)
        .map(|g| g.iter().collect::<String>())
        .collect::<Vec<_>>()
        .join("-"))
}

/// Texto de recuperación → clave de datos. Falla si hay una errata.
pub fn clave_desde_texto(texto: &str) -> Result<Vec<u8>, String> {
    let plano: Vec<u16> = limpiar(texto).encode_utf16().collect();
    if plano.len() != 54 {
        return Err("La clave de recuperación no tiene la longitud esperada.".into());
    }
    let b = &plano[..52];
    if control(b) != [plano[52], plano[53]] {
        return Err("La clave de recuperación tiene una errata.".into());
    }
    let mut clave = de_base32(&String::from_utf16_lossy(b))?;
    clave.truncate(32);
    Ok(clave)
}

/// `encodeURIComponent` de JavaScript.
fn codificar_uri(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"-_.!~*'()".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// URI para importarla en una app de autenticación.
pub fn uri_autenticador(clave: &[u8], farmacia: &str) -> String {
    let texto = format!("SPD {farmacia}");
    let etiqueta = codificar_uri(texto.trim_matches(es_espacio_js));
    format!(
        "otpauth://totp/{etiqueta}?secret={}&issuer=SPD&digits=6&period=30&algorithm=SHA1",
        a_base32(clave)
    )
}
