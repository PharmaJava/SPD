//! Port del antiguo `src/dominio/origen-paciente.ts`.
//!
//! Origen del paciente: individual (vive en su domicilio) o procedente de un centro. Dominio puro.
//!
//! ⚠️ El origen NO se guarda aparte: sale de si el paciente tiene centro. Una columna `origen` más podría
//! contradecir a `centro_id` y habría dos verdades.

use std::cmp::Ordering;
use std::collections::HashMap;

use serde::{Deserialize, Serialize};

use crate::aptitud_spd::normalizar;
use crate::js::{es_espacio_js, trim_js};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TipoCentro {
    ResidenciaMayores,
    SaludMental,
    InfantilMenores,
    Discapacidad,
    Hospital,
    Sociosanitario,
    Penitenciario,
    Otro,
}

pub const TIPOS_CENTRO: [TipoCentro; 8] = [
    TipoCentro::ResidenciaMayores,
    TipoCentro::SaludMental,
    TipoCentro::InfantilMenores,
    TipoCentro::Discapacidad,
    TipoCentro::Hospital,
    TipoCentro::Sociosanitario,
    TipoCentro::Penitenciario,
    TipoCentro::Otro,
];

impl TipoCentro {
    /// El literal del TS (`'residencia_mayores'`…).
    pub fn como_str(self) -> &'static str {
        match self {
            TipoCentro::ResidenciaMayores => "residencia_mayores",
            TipoCentro::SaludMental => "salud_mental",
            TipoCentro::InfantilMenores => "infantil_menores",
            TipoCentro::Discapacidad => "discapacidad",
            TipoCentro::Hospital => "hospital",
            TipoCentro::Sociosanitario => "sociosanitario",
            TipoCentro::Penitenciario => "penitenciario",
            TipoCentro::Otro => "otro",
        }
    }
}

/// `ETIQUETA_TIPO_CENTRO[tipo]`.
pub fn etiqueta_tipo_centro(tipo: TipoCentro) -> &'static str {
    match tipo {
        TipoCentro::ResidenciaMayores => "Residencia de mayores",
        TipoCentro::SaludMental => "Centro psiquiátrico / salud mental",
        TipoCentro::InfantilMenores => "Centro infantil / menores",
        TipoCentro::Discapacidad => "Centro de discapacidad",
        TipoCentro::Hospital => "Hospital",
        TipoCentro::Sociosanitario => "Centro sociosanitario",
        TipoCentro::Penitenciario => "Centro penitenciario",
        TipoCentro::Otro => "Otro centro",
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OrigenPaciente {
    Individual,
    Centro,
}

/// `None` = el valor no es texto.
pub fn es_tipo_centro(v: Option<&str>) -> bool {
    v.is_some_and(|s| TIPOS_CENTRO.iter().any(|t| t.como_str() == s))
}

pub fn origen_de(centro_id: Option<i64>) -> OrigenPaciente {
    match centro_id {
        None => OrigenPaciente::Individual,
        Some(_) => OrigenPaciente::Centro,
    }
}

/// Clave para comparar nombres de centro: sin tildes, mayúsculas ni signos, con espacios colapsados.
/// Si queda vacía, no es un nombre válido. `None` = el valor no es texto.
pub fn normalizar_nombre_centro(nombre: Option<&str>) -> String {
    use std::sync::OnceLock;
    static R: OnceLock<regex::Regex> = OnceLock::new();
    let r = R.get_or_init(|| regex::Regex::new(r"[^\p{L}\p{N}]+").expect("regex"));
    trim_js(&r.replace_all(&normalizar(nombre), " ")).to_string()
}

/// Lo que se necesita de un centro para sugerirlo.
pub trait ConNombre {
    fn nombre(&self) -> &str;
}

/// Lo que se necesita de un centro para buscar duplicados.
pub trait ConIdNombre: ConNombre {
    fn id(&self) -> i64;
}

/// Un centro con id y nombre (el `{ id, nombre }` del TS).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CentroBasico {
    pub id: i64,
    pub nombre: String,
}

impl ConNombre for CentroBasico {
    fn nombre(&self) -> &str {
        &self.nombre
    }
}

impl ConIdNombre for CentroBasico {
    fn id(&self) -> i64 {
        self.id
    }
}

/// Primer centro cuyo nombre normalizado coincide (excluyendo `excluir_id`).
pub fn buscar_centro_igual<'a, T: ConIdNombre>(
    centros: &'a [T],
    nombre: &str,
    excluir_id: Option<i64>,
) -> Option<&'a T> {
    let clave = normalizar_nombre_centro(Some(nombre));
    if clave.is_empty() {
        return None;
    }
    centros
        .iter()
        .find(|c| Some(c.id()) != excluir_id && normalizar_nombre_centro(Some(c.nombre())) == clave)
}

/// Sugerencias para el autocompletado: contienen lo escrito; los que empiezan por ello, primero. Tope `max`
/// (8 en el TS por defecto).
pub fn sugerir_centros<'a, T: ConNombre>(
    centros: &'a [T],
    escrito: &str,
    max: usize,
) -> Vec<&'a T> {
    let q = normalizar_nombre_centro(Some(escrito));
    if q.is_empty() {
        return centros.iter().take(max).collect();
    }
    let mut con: Vec<(&T, String)> = centros
        .iter()
        .map(|c| (c, normalizar_nombre_centro(Some(c.nombre()))))
        .filter(|(_, n)| n.contains(&q))
        .collect();
    con.sort_by(|a, b| {
        let ea = !a.1.starts_with(&q);
        let eb = !b.1.starts_with(&q);
        ea.cmp(&eb)
            .then_with(|| comparar_es(a.0.nombre(), b.0.nombre()))
    });
    con.into_iter().take(max).map(|(c, _)| c).collect()
}

/// Tope por defecto de `sugerirCentros`.
pub const MAX_SUGERENCIAS: usize = 8;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PacienteOrigen {
    pub centro_id: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub centro_nombre: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub centro_tipo: Option<TipoCentro>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CentroConTipo {
    pub id: i64,
    pub nombre: String,
    pub tipo: TipoCentro,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ResumenTipo {
    pub tipo: TipoCentro,
    pub etiqueta: String,
    pub pacientes: i64,
    pub centros: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ResumenCentro {
    pub centro_id: i64,
    pub nombre: String,
    pub tipo: TipoCentro,
    pub pacientes: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ResumenOrigen {
    pub total: i64,
    pub individuales: i64,
    /// Un elemento por cada tipo de centro (aunque sea 0), en el orden de TIPOS_CENTRO.
    pub por_tipo: Vec<ResumenTipo>,
    pub por_centro: Vec<ResumenCentro>,
}

/// Cuenta pacientes por origen. `centros` aporta los centros con 0 pacientes.
pub fn resumir_origen(pacientes: &[PacienteOrigen], centros: &[CentroConTipo]) -> ResumenOrigen {
    let mut cuenta: HashMap<i64, i64> = HashMap::new();
    // Map de JS: orden de inserción; una clave repetida conserva su sitio y toma el último valor.
    let mut info: Vec<(i64, String, TipoCentro)> = Vec::new();
    for c in centros {
        match info.iter_mut().find(|x| x.0 == c.id) {
            Some(x) => {
                x.1 = c.nombre.clone();
                x.2 = c.tipo;
            }
            None => info.push((c.id, c.nombre.clone(), c.tipo)),
        }
    }
    let mut individuales = 0;
    for p in pacientes {
        let Some(id) = p.centro_id else {
            individuales += 1;
            continue;
        };
        *cuenta.entry(id).or_insert(0) += 1;
        if !info.iter().any(|x| x.0 == id) {
            info.push((
                id,
                p.centro_nombre
                    .clone()
                    .unwrap_or_else(|| "Centro".to_string()),
                p.centro_tipo.unwrap_or(TipoCentro::Otro),
            ));
        }
    }
    let mut por_centro: Vec<ResumenCentro> = info
        .into_iter()
        .map(|(centro_id, nombre, tipo)| ResumenCentro {
            centro_id,
            nombre,
            tipo,
            pacientes: cuenta.get(&centro_id).copied().unwrap_or(0),
        })
        .collect();
    por_centro.sort_by(|a, b| {
        b.pacientes
            .cmp(&a.pacientes)
            .then_with(|| comparar_es(&a.nombre, &b.nombre))
    });
    let por_tipo = TIPOS_CENTRO
        .iter()
        .map(|&tipo| {
            let cs: Vec<&ResumenCentro> = por_centro.iter().filter(|c| c.tipo == tipo).collect();
            ResumenTipo {
                tipo,
                etiqueta: etiqueta_tipo_centro(tipo).to_string(),
                pacientes: cs.iter().map(|c| c.pacientes).sum(),
                centros: cs.len() as i64,
            }
        })
        .collect();
    ResumenOrigen {
        total: pacientes.len() as i64,
        individuales,
        por_tipo,
        por_centro,
    }
}

// ───────────────────────── localeCompare(…, 'es') ─────────────────────────

/// Aproximación de `a.localeCompare(b, 'es')` (ICU, español) sin ICU: tres niveles como la colación de Unicode.
/// 1) primario: espacios < signos < cifras < letras, letras sin tilde ni mayúscula y la «ñ» entre «n» y «o»;
/// 2) secundario: sin tilde antes que con tilde; 3) terciario: minúscula antes que mayúscula.
///
/// Sólo desempata al ordenar nombres de centro; no decide nada clínico.
pub fn comparar_es(a: &str, b: &str) -> Ordering {
    let ka: Vec<(u32, u32, u32)> = claves_colacion(a);
    let kb: Vec<(u32, u32, u32)> = claves_colacion(b);
    let primario = |k: &[(u32, u32, u32)]| k.iter().map(|x| x.0).collect::<Vec<_>>();
    let secundario = |k: &[(u32, u32, u32)]| k.iter().map(|x| x.1).collect::<Vec<_>>();
    let terciario = |k: &[(u32, u32, u32)]| k.iter().map(|x| x.2).collect::<Vec<_>>();
    primario(&ka)
        .cmp(&primario(&kb))
        .then_with(|| secundario(&ka).cmp(&secundario(&kb)))
        .then_with(|| terciario(&ka).cmp(&terciario(&kb)))
}

fn claves_colacion(s: &str) -> Vec<(u32, u32, u32)> {
    use unicode_normalization::UnicodeNormalization;
    let mut out = Vec::new();
    for c in s.nfc() {
        let mayuscula = c.is_uppercase();
        let minus: String = c.to_lowercase().collect();
        let base: String = minus
            .nfd()
            .filter(|x| !('\u{0300}'..='\u{036F}').contains(x))
            .collect();
        let tilde = u32::from(base != minus);
        // la ñ es una letra propia en español
        let es_enye = minus == "ñ";
        let primario = if es_espacio_js(c) {
            1
        } else if es_enye {
            // tras la «n» (0x6E), antes de la «o» (0x6F)
            0x4_0000 + 0x6E * 2 + 1
        } else if let Some(d) = c.to_digit(10) {
            0x3_0000 + d
        } else if c.is_alphabetic() {
            let b = base.chars().next().unwrap_or(c) as u32;
            0x4_0000 + b * 2
        } else {
            0x2_0000 + c as u32
        };
        out.push((
            primario,
            if es_enye { 0 } else { tilde },
            u32::from(mayuscula),
        ));
    }
    out
}
