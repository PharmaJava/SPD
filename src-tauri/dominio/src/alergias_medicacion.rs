//! Port del antiguo `src/dominio/alergias-medicacion.ts`.
//!
//! Cruce de las ALERGIAS registradas de un paciente con los principios activos de su tratamiento.
//!
//! REGLA (CLAUDE.md, 2): nada clínico se inventa. Este cruce es SÓLO por nombre (el de grupo, por código ATC, está en
//! `alergias_atc`) normalizado (sin tildes, mayúsculas,
//! dosis ni signos; plural/singular). NO conoce familias, reacciones cruzadas ni marcas («penicilinas» NO casa con
//! «amoxicilina»; «aspirina» NO casa con «ácido acetilsalicílico»): eso lo decide un farmacéutico. Que no haya
//! coincidencia NO significa que no haya riesgo.
//!
//! FUNCIÓN PURA: sin disco, red ni reloj.

use serde::{Deserialize, Serialize};

use crate::aptitud_spd::normalizar;
use crate::js::{longitud_js, trim_js};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TratamientoParaAlergia {
    pub tratamiento_id: i64,
    pub nombre: String,
    pub principio_activo: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CoincidenciaAlergia {
    pub tratamiento_id: i64,
    pub nombre: String,
    pub alergia: String,
}

/// Palabras que no identifican un fármaco por sí solas (relleno de la frase «alergia a la…»).
const RELLENO: &[&str] = &[
    "alergia",
    "alergias",
    "alergico",
    "alergica",
    "alergicos",
    "alergicas",
    "intolerancia",
    "hipersensibilidad",
    "reaccion",
    "reacciones",
    "a",
    "al",
    "ante",
    "de",
    "del",
    "la",
    "las",
    "el",
    "los",
    "por",
    "con",
    "y",
    "o",
    "e",
    "en",
    "tras",
    "medicamento",
    "medicamentos",
    "farmaco",
    "farmacos",
];
const GENERICAS: &[&str] = &[
    "acido",
    "sodio",
    "sodico",
    "potasio",
    "potasico",
    "calcio",
    "magnesio",
    "clorhidrato",
    "hidrocloruro",
    "maleato",
    "sulfato",
    "besilato",
    "fosfato",
    "tartrato",
    "succinato",
    "mesilato",
    "bromhidrato",
    "nitrato",
    "citrato",
    "acetato",
    "fumarato",
    "comprimidos",
    "comprimido",
    "capsulas",
    "capsula",
    "mg",
    "g",
    "mcg",
    "ug",
    "ml",
    "ui",
    "comp",
];

/// Quita una «s» final de plural (>4 letras): «penicilinas» → «penicilina».
fn singular(t: &str) -> String {
    if longitud_js(t) > 4 && t.ends_with('s') {
        t[..t.len() - 1].to_string()
    } else {
        t.to_string()
    }
}

/// `normalizar(texto).replace(/[^a-z0-9ñ]+/g, ' ').split(' ').filter(t => t !== '').map(singular)`.
fn tokens(texto: &str) -> Vec<String> {
    let n = normalizar(Some(texto));
    n.split(|c: char| !(c.is_ascii_lowercase() || c.is_ascii_digit() || c == 'ñ'))
        .filter(|t| !t.is_empty())
        .map(singular)
        .collect()
}

fn es_numerico(t: &str) -> bool {
    t.as_bytes().first().is_some_and(u8::is_ascii_digit)
}

/// Palabras que identifican el principio activo: sin dosis, números ni sales genéricas.
fn claves_principio(principio_activo: &str) -> Vec<String> {
    tokens(principio_activo)
        .into_iter()
        .filter(|t| !es_numerico(t) && !GENERICAS.contains(&t.as_str()) && longitud_js(t) >= 4)
        .collect()
}

/// Palabras de la alergia que identifican algo: sin relleno ni genéricas.
fn claves_alergia(alergia: &str) -> Vec<String> {
    tokens(alergia)
        .into_iter()
        .filter(|t| {
            !RELLENO.contains(&t.as_str())
                && !GENERICAS.contains(&t.as_str())
                && !es_numerico(t)
                && longitud_js(t) >= 4
        })
        .collect()
}

/// Coincidencias alergia ↔ tratamiento: una palabra identificativa de la alergia es TAMBIÉN una palabra
/// identificativa del principio activo (palabra entera, nunca por trozos). Una coincidencia por tratamiento y alergia.
pub fn cruzar_alergias(
    alergias: &[String],
    tratamientos: &[TratamientoParaAlergia],
) -> Vec<CoincidenciaAlergia> {
    let mut out = Vec::new();
    for alergia in alergias {
        let ca = claves_alergia(alergia);
        if ca.is_empty() {
            continue;
        }
        for t in tratamientos {
            let cp = claves_principio(&t.principio_activo);
            if ca.iter().any(|a| cp.contains(a)) {
                out.push(CoincidenciaAlergia {
                    tratamiento_id: t.tratamiento_id,
                    nombre: t.nombre.clone(),
                    alergia: trim_js(alergia).to_string(),
                });
            }
        }
    }
    out
}

/// Texto del aviso fuerte (siempre con las mismas palabras: «posible alergia»).
pub fn texto_posible_alergia(c: &CoincidenciaAlergia) -> String {
    format!(
        "Posible alergia: {} coincide con la alergia registrada «{}». Un farmacéutico debe confirmar que se puede preparar. (Por nombre sólo se cruza el principio activo: una familia o grupo sólo se detecta si la alergia lleva su grupo ATC y el medicamento tiene el ATC confirmado.)",
        c.nombre, c.alergia
    )
}
