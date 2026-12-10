//! Fichero de estado junto a los datos (`spd.estado`): detección de MARCHA ATRÁS (port de `estado-local.ts`).
//!
//! Guarda, FUERA de la base cifrada, el último sello de auditoría visto (contador monótono + hash), firmado con
//! HMAC-SHA256 con una clave derivada (HKDF) de la clave de datos. Sigue teniendo sentido con SQLCipher: `spd.db` es un
//! fichero que se puede sustituir por una copia antigua (a mano, un programa de sincronización, «versiones anteriores» de
//! Windows) y, como la clave de datos no cambia mientras no se cambie la contraseña, la copia antigua abriría sin más.
//! Comparar el sello de la base con el de este fichero lo detecta.
//!
//! Límites (honestos): quien borre a la vez `spd.estado` y sustituya la base no deja rastro aquí.

use std::fs;
use std::path::Path;

use hkdf::Hkdf;
use hmac::{Hmac, Mac};
use serde::{Deserialize, Serialize};
use sha2::Sha256;
use zeroize::Zeroizing;

use crate::fs_atomico::escribir_atomico;

pub const NOMBRE_ESTADO: &str = "spd.estado";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Sello {
    pub contador: i64,
    pub hash: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LecturaEstado {
    Ausente,
    Invalido { motivo: String },
    Valido { sello: Sello },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "tipo", rename_all = "snake_case")]
pub enum EstadoRollback {
    Ausente,
    Ok,
    Retroceso { guardado: Sello, actual: Sello },
    Manipulado { motivo: String },
}

/// Clave para firmar el fichero de estado (HKDF-SHA256, info `SPD-estado-v1`). Cambia al rotar la clave de datos.
pub fn clave_de_estado(clave_datos: &[u8]) -> Zeroizing<[u8; 32]> {
    let mut k = Zeroizing::new([0u8; 32]);
    Hkdf::<Sha256>::new(Some(&[]), clave_datos)
        .expand(b"SPD-estado-v1", &mut k[..])
        .expect("32 B caben en HKDF");
    k
}

/// HMAC-SHA256 (hex) de un texto con la clave de estado.
pub fn firmar_estado(clave_datos: &[u8], texto: &str) -> String {
    let k = clave_de_estado(clave_datos);
    let mut m = <Hmac<Sha256> as Mac>::new_from_slice(&k[..]).expect("HMAC admite cualquier clave");
    m.update(texto.as_bytes());
    hex::encode(m.finalize().into_bytes())
}

/// Comparación en tiempo constante de dos firmas.
pub fn firma_igual(a: &str, b: &str) -> bool {
    let (x, y) = (a.as_bytes(), b.as_bytes());
    x.len() == y.len() && x.iter().zip(y).fold(0u8, |d, (p, q)| d | (p ^ q)) == 0
}

fn texto(s: &Sello) -> String {
    format!("SPD-estado|1|{}|{}", s.contador, s.hash)
}

pub fn leer_estado(ruta: &Path, clave_datos: &[u8]) -> LecturaEstado {
    if !ruta.exists() {
        return LecturaEstado::Ausente;
    }
    let invalido = |m: &str| LecturaEstado::Invalido { motivo: m.into() };
    let Ok(bytes) = fs::read(ruta) else {
        return invalido("el fichero de estado está ilegible");
    };
    let Ok(j) = serde_json::from_slice::<serde_json::Value>(&bytes) else {
        return invalido("el fichero de estado está ilegible");
    };
    let contador = j.get("contador").and_then(|c| c.as_i64());
    let hash = j.get("hash").and_then(|h| h.as_str());
    let mac = j.get("mac").and_then(|m| m.as_str());
    let (Some(1), Some(contador), Some(hash), Some(mac)) =
        (j.get("v").and_then(|v| v.as_i64()), contador, hash, mac)
    else {
        return invalido("el fichero de estado está incompleto");
    };
    if contador < 0 {
        return invalido("el fichero de estado está incompleto");
    }
    let sello = Sello {
        contador,
        hash: hash.into(),
    };
    if !firma_igual(&firmar_estado(clave_datos, &texto(&sello)), mac) {
        return invalido("la firma del fichero de estado no es válida");
    }
    LecturaEstado::Valido { sello }
}

pub fn escribir_estado(ruta: &Path, clave_datos: &[u8], sello: &Sello) -> std::io::Result<()> {
    let j = serde_json::json!({
        "v": 1, "contador": sello.contador, "hash": sello.hash, "mac": firmar_estado(clave_datos, &texto(sello)),
    });
    escribir_atomico(ruta, &serde_json::to_vec(&j).expect("JSON"))
}

/// Compara el sello guardado con el de la base recién abierta. Pura.
pub fn evaluar_retroceso(guardado: &Sello, actual: &Sello) -> bool {
    actual.contador < guardado.contador
        || (actual.contador == guardado.contador && actual.hash != guardado.hash)
}

/// ¿Hay que escribir `nuevo` encima de `guardado` sin permiso para retroceder? (nunca baja el contador)
pub fn debe_actualizar(guardado: &Sello, nuevo: &Sello) -> bool {
    nuevo.contador > guardado.contador
        || (nuevo.contador == guardado.contador && nuevo.hash == guardado.hash)
}
