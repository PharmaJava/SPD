//! DNI y NIE españoles: forma y letra de control. Dominio puro.
//!
//! La letra de control es un algoritmo público y fijo (Ministerio del Interior): el número módulo 23 indexa la
//! cadena `TRWAGMYFPDXBNJZSQVHLCKE`. En el NIE la letra inicial X, Y o Z vale 0, 1 o 2 y va delante del número.
//!
//! Qué se acepta:
//! - DNI: de 1 a 8 cifras y la letra (las que faltan son ceros a la izquierda: `1234567L` es `01234567L`).
//! - NIE: X, Y o Z, 7 cifras y la letra.
//!
//! Lo demás (pasaportes, documentos de otros países, los DNI especiales K/L/M, NIE antiguos con otro formato) NO se
//! valida aquí: si la farmacia lo admite, se registra como «otro documento» sin comprobar (ver `recogida`).
//!
//! ⚠️ Cuando la letra no cuadra NO se dice cuál sería la buena: el error puede estar en el número, y «arreglar» la
//! letra dejaría pasar un número equivocado con apariencia de válido.

use serde::{Deserialize, Serialize};

/// Letras de control, en el orden del resto de dividir entre 23.
pub const LETRAS_CONTROL: &str = "TRWAGMYFPDXBNJZSQVHLCKE";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TipoDocumento {
    Dni,
    Nie,
    /// Otro documento (extranjero, pasaporte…): se guarda tal cual, sin validar.
    Extranjero,
}

impl TipoDocumento {
    pub fn como_str(self) -> &'static str {
        match self {
            TipoDocumento::Dni => "dni",
            TipoDocumento::Nie => "nie",
            TipoDocumento::Extranjero => "extranjero",
        }
    }
}

/// Resultado de comprobar un DNI/NIE.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ComprobacionDocumento {
    /// Forma y letra correctas. `normalizado`: mayúsculas, sin espacios ni signos y con las 8 cifras del DNI.
    Valido {
        tipo: TipoDocumento,
        normalizado: String,
    },
    /// Tiene forma de DNI/NIE pero la letra no corresponde al número.
    LetraIncorrecta { tipo: TipoDocumento },
    /// No tiene forma de DNI ni de NIE.
    FormatoIncorrecto,
    /// No se ha escrito nada.
    Vacio,
}

/// Mayúsculas y sin espacios, guiones, puntos ni barras (como se suele escribir: «12.345.678-Z»).
pub fn normalizar_documento(texto: &str) -> String {
    texto
        .chars()
        .filter(|c| !c.is_whitespace() && !matches!(c, '-' | '.' | '/' | '_'))
        .flat_map(char::to_uppercase)
        .collect()
}

/// Letra de control de un número (el del DNI o el del NIE con su prefijo ya convertido).
pub fn letra_control(numero: u32) -> char {
    let i = (numero % 23) as usize;
    LETRAS_CONTROL.as_bytes()[i] as char
}

fn solo_cifras(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit())
}

/// Comprueba la forma y la letra de un DNI o NIE.
pub fn comprobar_dni_nie(texto: &str) -> ComprobacionDocumento {
    let n = normalizar_documento(texto);
    if n.is_empty() {
        return ComprobacionDocumento::Vacio;
    }
    // Sólo ASCII: así los cortes por bytes de abajo no parten un carácter.
    if !n.is_ascii() || n.len() < 2 {
        return ComprobacionDocumento::FormatoIncorrecto;
    }
    let (cuerpo, letra) = n.split_at(n.len() - 1);
    let letra = letra.chars().next().unwrap_or(' ');
    if !letra.is_ascii_uppercase() {
        return ComprobacionDocumento::FormatoIncorrecto;
    }
    let primera = cuerpo.chars().next().unwrap_or(' ');
    let (tipo, numero, normalizado) = match primera {
        'X' | 'Y' | 'Z' => {
            let cifras = &cuerpo[1..];
            if cifras.len() != 7 || !solo_cifras(cifras) {
                return ComprobacionDocumento::FormatoIncorrecto;
            }
            let prefijo = match primera {
                'X' => "0",
                'Y' => "1",
                _ => "2",
            };
            let numero: u32 = match format!("{prefijo}{cifras}").parse() {
                Ok(x) => x,
                Err(_) => return ComprobacionDocumento::FormatoIncorrecto,
            };
            (TipoDocumento::Nie, numero, n.clone())
        }
        _ => {
            if cuerpo.len() > 8 || !solo_cifras(cuerpo) {
                return ComprobacionDocumento::FormatoIncorrecto;
            }
            let numero: u32 = match cuerpo.parse() {
                Ok(x) => x,
                Err(_) => return ComprobacionDocumento::FormatoIncorrecto,
            };
            (TipoDocumento::Dni, numero, format!("{numero:08}{letra}"))
        }
    };
    if letra_control(numero) != letra {
        return ComprobacionDocumento::LetraIncorrecta { tipo };
    }
    ComprobacionDocumento::Valido { tipo, normalizado }
}

/// ¿Son el mismo documento? Compara normalizados (y con las cifras del DNI completadas) para no confundir
/// «1234567L» con «01234567L».
pub fn mismo_documento(a: &str, b: &str) -> bool {
    let forma = |s: &str| match comprobar_dni_nie(s) {
        ComprobacionDocumento::Valido { normalizado, .. } => normalizado,
        _ => normalizar_documento(s),
    };
    let (x, y) = (forma(a), forma(b));
    !x.is_empty() && x == y
}
