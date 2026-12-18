//! Llenado «por medicamento»: se escanea la caja de UN medicamento, se señalan TODOS los alvéolos donde va (con su
//! cantidad) y se reparte ese medicamento de una vez; luego el siguiente.
//!
//! Este módulo sólo ACELERA el llenado: la validación del farmacéutico sigue siendo alvéolo por alvéolo contra el
//! mapa, y lo que se reparte sale del MISMO reparto de la evaluación (`ResultadoPreparacion::lineas_reparto`): aquí
//! no se calcula ninguna dosis ni se elige ninguna caja.
//!
//! - `pasos_por_medicamento`: para cada medicamento del blíster, las celdas (mapa, fila, columna) con su cantidad,
//!   su caja y su lote; el resumen «1 × 7 · 0,5 × 14» (unidades por toma × nº de tomas) y los lotes que usa.
//! - `comprobar_caja_escaneada`: la caja leída (CN, lote y caducidad) tiene que ser una de las de ese medicamento
//!   en este blíster; si no, no se ilumina nada.
//! - `totales_por_alveolo`: para la PRERREVISIÓN (antes de validar), cuántas unidades en total lleva cada alvéolo
//!   sumando todos los medicamentos: el técnico cuenta las pastillas de cada alvéolo antes de cerrar.
//! - `IndicadorAlveolos`: capa para, en el futuro, encender una luz bajo cada alvéolo físico. Hoy sólo existe la
//!   implementación nula (`IndicadorNulo`): el programa no habla con ningún aparato.
//!
//! FUNCIONES PURAS.

use serde::{Deserialize, Serialize};

use crate::alertas_calidad::{clave_cn, clave_lote};
use crate::disposicion_blister::ubicar_toma;
use crate::etiquetas::formatear_numero_es;
use crate::js::round_js;
use crate::preparacion::ResultadoPreparacion;

/// Una celda que lleva el medicamento: dónde, cuánto y de qué caja.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CeldaLlenado {
    pub mapa: usize,
    pub fila: usize,
    pub columna: usize,
    pub fecha: String,
    pub momento_id: i64,
    pub unidades: f64,
    /// La cantidad como se lee en la mesa: «2», «½», «1½».
    pub cantidad: String,
    pub envase_id: i64,
    pub lote: String,
}

/// Una caja (lote) que usa el medicamento en este blíster y cuántas celdas llena.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LoteDelPaso {
    pub envase_id: i64,
    /// CN de la caja (vacío si no se conoce: entonces ninguna lectura casa con ella).
    pub cn: String,
    pub lote: String,
    pub caducidad: String,
    pub celdas: usize,
}

/// Todo lo de un medicamento para llenarlo de una vez.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PasoLlenado {
    pub tratamiento_id: i64,
    pub nombre: String,
    pub celdas: Vec<CeldaLlenado>,
    /// «1 × 7 · 0,5 × 14»: unidades por toma × nº de tomas.
    pub resumen: String,
    pub lotes: Vec<LoteDelPaso>,
    pub unidades_total: f64,
}

fn cuartos(u: f64) -> f64 {
    round_js(u * 4.0)
}

/// Cantidad corta para la celda: «2», «½», «1½», «¾». Si no es un múltiplo de un cuarto, el número con coma.
pub fn cantidad_corta(u: f64) -> String {
    if !u.is_finite() || u < 0.0 {
        return formatear_numero_es(u);
    }
    let c = cuartos(u);
    if (c - u * 4.0).abs() > 1e-9 {
        return formatear_numero_es(u);
    }
    let entero = (c / 4.0).floor();
    let resto = c - entero * 4.0;
    let fraccion = match resto as i64 {
        1 => "¼",
        2 => "½",
        3 => "¾",
        _ => "",
    };
    match (entero as i64, fraccion) {
        (0, "") => "0".to_string(),
        (0, f) => f.to_string(),
        (e, f) => format!("{e}{f}"),
    }
}

/// Clave de una tarea de llenado (la misma que usa la pantalla): «mapa:fila:columna:tratamiento».
pub fn clave_tarea(c: &CeldaLlenado, tratamiento_id: i64) -> String {
    format!("{}:{}:{}:{}", c.mapa, c.fila, c.columna, tratamiento_id)
}

/// Claves de todas las tareas que se dan por hechas al pulsar «Medicamento completado» (sin repetir: una celda
/// con dos lotes es una sola tarea).
pub fn claves_del_paso(p: &PasoLlenado) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for c in &p.celdas {
        let k = clave_tarea(c, p.tratamiento_id);
        if !out.contains(&k) {
            out.push(k);
        }
    }
    out
}

/// Total de un alvéolo (todos los medicamentos juntos) para la prerrevisión.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TotalAlveolo {
    pub mapa: usize,
    pub fila: usize,
    pub columna: usize,
    pub unidades: f64,
    /// «4», «2», «1½».
    pub cantidad: String,
}

/// Unidades totales de cada alvéolo que lleva algo, sumando TODAS las líneas del reparto (en cuartos, para que dos
/// medias sumen exactamente 1). Los alvéolos sin nada no salen. `Err` si una línea no tiene alvéolo en el mapa.
pub fn totales_por_alveolo(res: &ResultadoPreparacion) -> Result<Vec<TotalAlveolo>, String> {
    let mut out: Vec<(usize, usize, usize, f64)> = Vec::new();
    for l in &res.lineas_reparto {
        let u = ubicar_toma(&res.mapas, &l.fecha, l.momento_id).ok_or_else(|| {
            format!(
                "{}: la toma del {} (momento {}) no tiene alvéolo en el mapa.",
                l.nombre, l.fecha, l.momento_id
            )
        })?;
        let k = (u.mapa.indice, u.celda.fila, u.celda.columna);
        match out.iter_mut().find(|x| (x.0, x.1, x.2) == k) {
            Some(x) => x.3 += cuartos(l.unidades),
            None => out.push((k.0, k.1, k.2, cuartos(l.unidades))),
        }
    }
    out.sort_by_key(|x| (x.0, x.1, x.2));
    Ok(out
        .into_iter()
        .map(|(mapa, fila, columna, c)| TotalAlveolo {
            mapa,
            fila,
            columna,
            unidades: c / 4.0,
            cantidad: cantidad_corta(c / 4.0),
        })
        .collect())
}

/// Pasos de llenado por medicamento a partir del reparto (en orden de tratamiento, como la leyenda). `Err` si una
/// línea no tiene celda en el mapa: entonces no se puede llenar por medicamento (y la evaluación ya bloquea).
pub fn pasos_por_medicamento(
    res: &ResultadoPreparacion,
    cn_de_caja: &dyn Fn(i64) -> Option<String>,
) -> Result<Vec<PasoLlenado>, String> {
    let mut ids: Vec<i64> = res
        .lineas_reparto
        .iter()
        .map(|l| l.tratamiento_id)
        .collect();
    ids.sort_unstable();
    ids.dedup();
    let mut out = Vec::new();
    for tid in ids {
        let mut celdas = Vec::new();
        let mut lotes: Vec<LoteDelPaso> = Vec::new();
        let mut nombre = String::new();
        for l in res
            .lineas_reparto
            .iter()
            .filter(|l| l.tratamiento_id == tid)
        {
            nombre.clone_from(&l.nombre);
            let u = ubicar_toma(&res.mapas, &l.fecha, l.momento_id).ok_or_else(|| {
                format!(
                    "{}: la toma del {} (momento {}) no tiene alvéolo en el mapa.",
                    l.nombre, l.fecha, l.momento_id
                )
            })?;
            celdas.push(CeldaLlenado {
                mapa: u.mapa.indice,
                fila: u.celda.fila,
                columna: u.celda.columna,
                fecha: l.fecha.clone(),
                momento_id: l.momento_id,
                unidades: l.unidades,
                cantidad: cantidad_corta(l.unidades),
                envase_id: l.envase_id,
                lote: l.lote.clone(),
            });
            match lotes.iter_mut().find(|x| x.envase_id == l.envase_id) {
                Some(x) => x.celdas += 1,
                None => lotes.push(LoteDelPaso {
                    envase_id: l.envase_id,
                    cn: cn_de_caja(l.envase_id).unwrap_or_default(),
                    lote: l.lote.clone(),
                    caducidad: l.caducidad.clone(),
                    celdas: 1,
                }),
            }
        }
        // Resumen por TOMA (no por línea: una toma con dos lotes cuenta una vez, con su total).
        let mut tomas: Vec<(f64, usize)> = Vec::new();
        for t in res.tomas.iter().filter(|t| t.tratamiento_id == tid) {
            let c = cuartos(t.unidades);
            match tomas.iter_mut().find(|x| x.0 == c) {
                Some(x) => x.1 += 1,
                None => tomas.push((c, 1)),
            }
        }
        tomas.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal));
        let resumen = tomas
            .iter()
            .map(|(c, n)| format!("{} × {n}", formatear_numero_es(c / 4.0)))
            .collect::<Vec<_>>()
            .join(" · ");
        let total = celdas.iter().map(|c| cuartos(c.unidades)).sum::<f64>() / 4.0;
        out.push(PasoLlenado {
            tratamiento_id: tid,
            nombre,
            celdas,
            resumen,
            lotes,
            unidades_total: total,
        });
    }
    Ok(out)
}

/// La caja leída al llenar por medicamento.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CajaLeida {
    pub cn: Option<String>,
    pub lote: Option<String>,
    /// AAAA-MM-DD.
    pub caducidad: Option<String>,
}

/// ¿Es esta caja una de las del medicamento `paso` en este blíster? Devuelve la caja (envase) que casa. Sin CN, sin
/// lote o sin caducidad leídos NO se ilumina nada: se pide escanear el DataMatrix o elegir y comprobar a mano.
pub fn comprobar_caja_escaneada(paso: &PasoLlenado, leida: &CajaLeida) -> Result<i64, String> {
    let cn = leida
        .cn
        .as_deref()
        .filter(|c| !c.is_empty())
        .ok_or("No se ha leído el código nacional de la caja: escanea su DataMatrix.")?;
    let lote = leida
        .lote
        .as_deref()
        .filter(|c| !c.is_empty())
        .ok_or("No se ha leído el lote de la caja: escanea su DataMatrix.")?;
    let cad = leida
        .caducidad
        .as_deref()
        .filter(|c| !c.is_empty())
        .ok_or("No se ha leído la caducidad de la caja: escanea su DataMatrix.")?;
    for l in &paso.lotes {
        let mismo_cn = !l.cn.is_empty() && clave_cn(Some(&l.cn)) == clave_cn(Some(cn));
        if mismo_cn && clave_lote(Some(&l.lote)) == clave_lote(Some(lote)) && l.caducidad == cad {
            return Ok(l.envase_id);
        }
    }
    Err(format!(
        "Esta caja (CN {cn}, lote {lote}, caducidad {cad}) NO es una de las de {} en este blíster. Déjala y coge la que indica la pantalla.",
        paso.nombre
    ))
}

/// Capa para señalar alvéolos FÍSICOS (una luz bajo cada alvéolo de la mesa de llenado), para el futuro.
///
/// El programa llama a `iluminar` con la lista de celdas (y su cantidad) de cada paso y a `apagar` al terminarlo o
/// cancelarlo. Hoy sólo existe `IndicadorNulo`, que no hace nada: el programa no habla con ningún aparato ni
/// implementa ningún protocolo. Quien conecte uno lo hará con su propia implementación, y un fallo del aparato
/// nunca puede dar un medicamento por repartido (se devuelve el error y se sigue con la pantalla).
pub trait IndicadorAlveolos {
    fn iluminar(&mut self, celdas: &[CeldaLlenado]) -> Result<(), String>;
    fn apagar(&mut self) -> Result<(), String>;
}

/// Implementación por defecto: no señala nada.
#[derive(Debug, Default, Clone, Copy)]
pub struct IndicadorNulo;

impl IndicadorAlveolos for IndicadorNulo {
    fn iluminar(&mut self, _celdas: &[CeldaLlenado]) -> Result<(), String> {
        Ok(())
    }
    fn apagar(&mut self) -> Result<(), String> {
        Ok(())
    }
}
