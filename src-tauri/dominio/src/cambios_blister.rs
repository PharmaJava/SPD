//! Cambios de un blíster concreto al llenarlo: medicamento OMITIDO, medicamento SUSTITUIDO por un equivalente y
//! «cargar los últimos datos» de una caja (reutilizar lote, caducidad y serie en vez de escanear).
//!
//! REGLAS (seguridad del paciente primero; ante la duda, bloquea):
//!  - Omitir exige un motivo escrito (5 caracteres o más). El blíster sale SIN ese medicamento, que figura como
//!    «medicamento saltado (*)», y el farmacéutico que valida tiene que aceptarlo expresamente.
//!  - Sustituir sólo por un medicamento con el MISMO principio activo, la MISMA dosis y la MISMA forma farmacéutica,
//!    comparando los datos que ya hay en el catálogo. Si falta un dato para comparar, NO se puede comprobar y se
//!    bloquea (no se supone que coinciden). Sólo lo autoriza un farmacéutico o el titular, con motivo. Si la
//!    apariencia cambia (o no se puede saber), hay que confirmar la descripción física del sustituto.
//!  - Reutilizar los datos de la última caja nunca se da por bueno solo: hace falta la confirmación explícita de
//!    quien llena, la caja tiene que seguir en custodia, con unidades, sin caducar y ser la que toca en este blíster.
//!
//! FUNCIONES PURAS: sin disco, red ni reloj («hoy» entra por parámetro).

use serde::{Deserialize, Serialize};

use crate::aptitud_spd::normalizar;
use crate::caducidad_spd::{puede_validar, Rol};
use crate::js::{longitud_js, trim_js};

/// Caracteres mínimos de un motivo (omitir, sustituir).
pub const MIN_MOTIVO: usize = 5;

/// ¿El motivo es suficiente? (sin espacios a los lados, 5 caracteres o más).
pub fn motivo_valido(motivo: &str) -> bool {
    longitud_js(trim_js(motivo)) >= MIN_MOTIVO
}

// ───────────────────────── omitir ─────────────────────────

/// Un medicamento que NO va en este blíster (p. ej. «sin existencias, se entrega aparte»).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OmisionPreparacion {
    pub tratamiento_id: i64,
    pub motivo: String,
}

/// Lo que sale en la evaluación: el medicamento saltado y por qué. En la etiqueta, «medicamento saltado (*)».
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Omitido {
    pub tratamiento_id: i64,
    pub nombre: String,
    pub motivo: String,
}

/// Marca con la que sale en la etiqueta y en las hojas.
pub const MARCA_SALTADO: &str = "medicamento saltado (*)";

// ───────────────────────── sustituir ─────────────────────────

/// Un principio activo con su dosis tal como está en el catálogo.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct PrincipioDosis {
    pub nombre: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cantidad: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unidad: Option<String>,
}

/// Datos de un medicamento para comparar si es equivalente.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct DatosEquivalencia {
    pub cn: String,
    pub nombre: String,
    /// `None` = no hay principios activos en el catálogo (no se puede comprobar).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub principios: Option<Vec<PrincipioDosis>>,
    /// Forma farmacéutica (la simplificada si la hay; si no, la completa).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub forma: Option<String>,
    /// Descripción física CONFIRMADA por un farmacéutico (resumida). `None` = sin confirmar.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub descripcion: Option<String>,
}

/// Resultado de comparar un medicamento con su sustituto.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Equivalencia {
    /// true sólo si se ha podido comprobar todo y todo coincide.
    pub equivalente: bool,
    /// Por qué no (vacío si es equivalente).
    pub motivos: Vec<String>,
    /// La apariencia cambia o no se puede saber: hay que confirmar la descripción física del sustituto.
    pub apariencia_cambia: bool,
}

fn norm_cantidad(c: &str) -> String {
    let t = trim_js(c).replace(',', ".");
    match t.parse::<f64>() {
        Ok(x) if x.is_finite() => format!("{x}"),
        _ => normalizar(Some(&t)),
    }
}

fn norm_unidad(u: &str) -> String {
    normalizar(Some(u)).replace([' ', '.'], "")
}

/// Clave «nombre|cantidad|unidad» de un principio; `None` si le falta la dosis (no comprobable).
fn clave_principio(p: &PrincipioDosis) -> Option<String> {
    let nombre = normalizar(Some(&p.nombre));
    let cantidad = p
        .cantidad
        .as_deref()
        .map(trim_js)
        .filter(|s| !s.is_empty())?;
    let unidad = p.unidad.as_deref().map(trim_js).filter(|s| !s.is_empty())?;
    if nombre.is_empty() {
        return None;
    }
    Some(format!(
        "{nombre}|{}|{}",
        norm_cantidad(cantidad),
        norm_unidad(unidad)
    ))
}

/// Claves ordenadas de los principios; `Err` con el motivo si no se pueden comprobar.
fn claves(d: &DatosEquivalencia) -> Result<Vec<String>, String> {
    let ps = d
        .principios
        .as_ref()
        .filter(|p| !p.is_empty())
        .ok_or_else(|| {
            format!(
                "{} (CN {}) no tiene principios activos en el catálogo: no se puede comprobar.",
                d.nombre, d.cn
            )
        })?;
    let mut out = Vec::new();
    for p in ps {
        out.push(clave_principio(p).ok_or_else(|| {
            format!(
                "{} (CN {}): falta la dosis de «{}» en el catálogo: no se puede comprobar.",
                d.nombre, d.cn, p.nombre
            )
        })?);
    }
    out.sort();
    Ok(out)
}

/// ¿Es `sustituto` equivalente a `original`? Mismo principio activo, misma dosis y misma forma; lo que no se
/// pueda comprobar cuenta como NO equivalente.
pub fn comparar_equivalencia(
    original: &DatosEquivalencia,
    sustituto: &DatosEquivalencia,
) -> Equivalencia {
    let mut motivos = Vec::new();
    if original.cn == sustituto.cn {
        motivos.push("El sustituto es el mismo medicamento (mismo CN).".to_string());
    }
    match (claves(original), claves(sustituto)) {
        (Ok(a), Ok(b)) => {
            if a != b {
                motivos.push(format!(
                    "El principio activo o la dosis no coinciden: {} frente a {}.",
                    texto_principios(original),
                    texto_principios(sustituto)
                ));
            }
        }
        (a, b) => {
            for e in [a.err(), b.err()].into_iter().flatten() {
                motivos.push(e);
            }
        }
    }
    let forma = |d: &DatosEquivalencia| {
        d.forma
            .as_deref()
            .map(|f| normalizar(Some(f)))
            .filter(|f| !f.is_empty())
    };
    match (forma(original), forma(sustituto)) {
        (Some(a), Some(b)) if a == b => {}
        (Some(a), Some(b)) => motivos.push(format!(
            "La forma farmacéutica no coincide: «{a}» frente a «{b}»."
        )),
        (fa, fb) => {
            for (f, d) in [(fa, original), (fb, sustituto)] {
                if f.is_none() {
                    motivos.push(format!(
                        "{} (CN {}) no tiene la forma farmacéutica en el catálogo: no se puede comprobar.",
                        d.nombre, d.cn
                    ));
                }
            }
        }
    }
    let desc = |d: &DatosEquivalencia| {
        d.descripcion
            .as_deref()
            .map(|x| normalizar(Some(x)))
            .filter(|x| !x.is_empty())
    };
    let apariencia_cambia = match (desc(original), desc(sustituto)) {
        (Some(a), Some(b)) => a != b,
        _ => true, // no se puede saber: se trata como si cambiara
    };
    Equivalencia {
        equivalente: motivos.is_empty(),
        motivos,
        apariencia_cambia,
    }
}

/// «metformina 850 mg + sitagliptina 50 mg» (o «sin datos»).
pub fn texto_principios(d: &DatosEquivalencia) -> String {
    match d.principios.as_ref().filter(|p| !p.is_empty()) {
        None => "sin datos".to_string(),
        Some(ps) => ps
            .iter()
            .map(|p| {
                [
                    Some(p.nombre.as_str()),
                    p.cantidad.as_deref(),
                    p.unidad.as_deref(),
                ]
                .into_iter()
                .flatten()
                .map(trim_js)
                .filter(|s| !s.is_empty())
                .collect::<Vec<_>>()
                .join(" ")
            })
            .collect::<Vec<_>>()
            .join(" + "),
    }
}

/// Una sustitución pedida para un tratamiento de este blíster.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SustitucionPreparacion {
    pub tratamiento_id: i64,
    pub original: DatosEquivalencia,
    pub sustituto: DatosEquivalencia,
    pub motivo: String,
    /// Rol de quien la autoriza (farmacéutico o titular). Ausente = nadie: bloquea.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rol_autoriza: Option<Rol>,
    /// Quien autoriza confirma la descripción física del sustituto (obligatorio si la apariencia cambia).
    #[serde(default)]
    pub descripcion_confirmada: bool,
}

/// Lo que sale en la evaluación (y en la etiqueta y la hoja: «sustituye a …»).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SustitucionAplicada {
    pub tratamiento_id: i64,
    pub nombre: String,
    pub cn_original: String,
    pub nombre_original: String,
    pub cn_sustituto: String,
    pub nombre_sustituto: String,
    pub motivo: String,
    pub apariencia_cambia: bool,
}

/// Problemas que impiden aplicar una sustitución (vacío = se puede aplicar).
pub fn problemas_sustitucion(s: &SustitucionPreparacion) -> (Equivalencia, Vec<String>) {
    let eq = comparar_equivalencia(&s.original, &s.sustituto);
    let mut out: Vec<String> = eq.motivos.clone();
    if !s.rol_autoriza.is_some_and(puede_validar) {
        out.push("Sólo un farmacéutico o el titular puede autorizar una sustitución.".to_string());
    }
    if !motivo_valido(&s.motivo) {
        out.push("Falta el motivo de la sustitución (5 caracteres o más).".to_string());
    }
    if eq.apariencia_cambia && !s.descripcion_confirmada {
        out.push(format!(
            "La apariencia de {} puede ser distinta: hay que confirmar su descripción física antes de usarlo.",
            s.sustituto.nombre
        ));
    }
    (eq, out)
}

// ───────────────────────── reutilizar los últimos datos ─────────────────────────

/// La caja de la que se reutilizan lote, caducidad y serie, tal como está AHORA.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CajaReutilizable {
    pub envase_id: i64,
    pub lote: String,
    pub caducidad: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub numero_serie: Option<String>,
    /// Estado en custodia («en_uso», «agotado», «devuelto»…).
    pub estado: String,
    pub unidades_restantes: f64,
    /// ¿Es una de las cajas que el reparto usa en este blíster?
    pub en_reparto: bool,
}

/// ¿Se pueden usar los datos de esta caja sin escanearla? `Err` con el motivo si no.
pub fn comprobar_reutilizacion(
    caja: &CajaReutilizable,
    hoy: &str,
    confirmado: bool,
) -> Result<(), String> {
    if caja.estado != "en_uso" {
        return Err(format!(
            "La caja con lote {} ya no está en custodia («{}»): escanea la caja que vas a usar.",
            caja.lote, caja.estado
        ));
    }
    if caja.unidades_restantes <= 0.0 {
        return Err(format!(
            "La caja con lote {} ya no tiene unidades en custodia: escanea la caja que vas a usar.",
            caja.lote
        ));
    }
    if caja.caducidad.as_str() < hoy {
        return Err(format!(
            "La caja con lote {} caducó el {}: no se usa.",
            caja.lote, caja.caducidad
        ));
    }
    if !caja.en_reparto {
        return Err(format!(
            "La caja con lote {} no es la que toca en este blíster: escanea la caja que vas a usar.",
            caja.lote
        ));
    }
    if !confirmado {
        return Err(
            "Confirma que la caja que tienes en la mano tiene ese lote, esa caducidad y ese número de serie."
                .to_string(),
        );
    }
    Ok(())
}

/// Cómo se comprobó una caja al llenar.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OrigenVerificacion {
    /// Se escaneó su DataMatrix.
    Lector,
    /// Se reutilizaron los datos de la última caja usada, confirmándolos a mano.
    DatosReutilizados,
}

impl OrigenVerificacion {
    pub fn como_str(self) -> &'static str {
        match self {
            Self::Lector => "lector",
            Self::DatosReutilizados => "datos_reutilizados",
        }
    }
}
