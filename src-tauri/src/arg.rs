//! Lectura tipada de los argumentos posicionales de `invocar` (los del método del contrato, en su orden).
//! Si el JSON no casa con el tipo, fallo `ARGUMENTOS` en español (nunca el texto inglés de serde).

use serde::de::DeserializeOwned;
use serde_json::Value;
use spd_servicios::error::{ErrorSpd, ResultadoSpd};

/// Código de un argumento que falta o no tiene la forma del contrato.
pub const COD_ARGUMENTOS: &str = "ARGUMENTOS";

/// Argumento `i` (desde 0) obligatorio. Ausente o `null` → «Falta el argumento N.».
pub fn arg<T: DeserializeOwned>(args: &[Value], i: usize) -> ResultadoSpd<T> {
    match arg_opcional(args, i)? {
        Some(v) => Ok(v),
        None => Err(ErrorSpd::new(
            format!("Falta el argumento {}.", i + 1),
            COD_ARGUMENTOS,
        )),
    }
}

/// Argumento `i` opcional (`x?: T` del contrato): ausente o `null` → `None`.
pub fn arg_opcional<T: DeserializeOwned>(args: &[Value], i: usize) -> ResultadoSpd<Option<T>> {
    match args.get(i) {
        None | Some(Value::Null) => Ok(None),
        Some(v) => T::deserialize(v)
            .map(Some)
            .map_err(|e| ErrorSpd::new(mensaje(i, &e.to_string()), COD_ARGUMENTOS)),
    }
}

/// Traduce lo esencial del error de serde (qué campo) sin enseñar su texto en inglés.
fn mensaje(i: usize, detalle: &str) -> String {
    let base = format!("El argumento {} no tiene el formato esperado", i + 1);
    let entre_comillas = |prefijo: &str| {
        detalle
            .split_once(prefijo)
            .and_then(|(_, r)| r.split_once('`'))
            .map(|(campo, _)| campo.to_string())
    };
    if let Some(c) = entre_comillas("missing field `") {
        format!("{base}: falta «{c}».")
    } else if let Some(v) = entre_comillas("unknown variant `") {
        format!("{base}: «{v}» no es un valor admitido.")
    } else {
        format!("{base}.")
    }
}
