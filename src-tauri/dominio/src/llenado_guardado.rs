//! Llenado a medias que se guarda y se recupera (la pantalla se bloqueó, se cerró el programa, cambió la persona).
//!
//! El riesgo es un blíster físico medio lleno con la pantalla a cero: se vuelve a poner lo ya puesto y se duplica una
//! dosis. Y el contrario: recuperar marcas de un reparto que ya no es el mismo, que daría por puesto lo que no toca.
//!
//! - `tareas_de`: lo que hay que poner en cada alvéolo (de qué medicamento, de qué caja y cuánto), de la evaluación.
//! - `huella_reparto`: identifica ESE reparto. Cambia si cambia un alvéolo, una cantidad, una caja o el medicamento; no
//!   cambia con lo que no afecta a lo ya puesto (quién prepara, la validez pedida, las unidades que quedan en la caja).
//! - `comprobar_avance`: las marcas que se guardan tienen que ser de ese reparto; una que no se reconoce, no se guarda.
//! - `explicar_cambios`: por qué un llenado guardado ya no se puede recuperar, medicamento a medicamento.
//!
//! Ante la duda no se recupera: se dice qué ha cambiado y decide la persona, con el blíster delante.
//!
//! FUNCIONES PURAS: sin disco, red ni reloj.

use std::collections::{BTreeMap, HashSet};

use serde::{Deserialize, Serialize};

use crate::auditoria::sha256_hex;
use crate::cambios_blister::OrigenVerificacion;
use crate::disposicion_blister::ubicar_toma;
use crate::js::{colapsar_espacios_js, round_js, trim_js};
use crate::preparacion::ResultadoPreparacion;
use crate::vigencia_blister::{comparar_pautas, Destino, PautaDeMedicamento, TomaPauta};

/// De qué caja sale lo que se pone en un alvéolo. `envase_id` ausente: la pauta lo pide y ninguna caja lo cubre.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CajaTarea {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub envase_id: Option<i64>,
    #[serde(default)]
    pub lote: String,
    #[serde(default)]
    pub caducidad: String,
    pub unidades: f64,
}

/// Lo que se pone de UN medicamento en UN alvéolo: lo que se marca como «puesto» de una vez.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TareaLlenado {
    /// «mapa:fila:columna:tratamiento», la misma clave que usa la pantalla.
    pub clave: String,
    pub tratamiento_id: i64,
    pub nombre: String,
    pub fecha: String,
    pub momento_id: i64,
    pub cajas: Vec<CajaTarea>,
}

fn cuartos(u: f64) -> i64 {
    round_js(u * 4.0) as i64
}

/// Las tareas del blíster, ordenadas por clave. `Err` si una toma no tiene alvéolo: entonces no se puede llenar (y la
/// evaluación ya lo bloquea).
pub fn tareas_de(
    res: &ResultadoPreparacion,
    nombre: &dyn Fn(i64) -> String,
) -> Result<Vec<TareaLlenado>, String> {
    let mut out: BTreeMap<String, TareaLlenado> = BTreeMap::new();
    for t in &res.tomas {
        let u = ubicar_toma(&res.mapas, &t.fecha, t.momento_id).ok_or_else(|| {
            format!(
                "{}: la toma del {} (momento {}) no tiene alvéolo en el mapa.",
                nombre(t.tratamiento_id),
                t.fecha,
                t.momento_id
            )
        })?;
        let clave = format!(
            "{}:{}:{}:{}",
            u.mapa.indice, u.celda.fila, u.celda.columna, t.tratamiento_id
        );
        let mut cajas: Vec<CajaTarea> = res
            .lineas_reparto
            .iter()
            .filter(|l| {
                l.tratamiento_id == t.tratamiento_id
                    && l.fecha == t.fecha
                    && l.momento_id == t.momento_id
            })
            .map(|l| CajaTarea {
                envase_id: Some(l.envase_id),
                lote: l.lote.clone(),
                caducidad: l.caducidad.clone(),
                unidades: l.unidades,
            })
            .collect();
        cajas.sort_by_key(|c| (c.envase_id, cuartos(c.unidades)));
        let falta = cuartos(t.unidades) - cajas.iter().map(|c| cuartos(c.unidades)).sum::<i64>();
        if falta != 0 {
            cajas.push(CajaTarea {
                envase_id: None,
                lote: String::new(),
                caducidad: String::new(),
                unidades: falta as f64 / 4.0,
            });
        }
        let nueva = TareaLlenado {
            clave: clave.clone(),
            tratamiento_id: t.tratamiento_id,
            nombre: nombre(t.tratamiento_id),
            fecha: t.fecha.clone(),
            momento_id: t.momento_id,
            cajas,
        };
        if out.insert(clave, nueva).is_some() {
            return Err(format!(
                "{}: dos tomas caen en el mismo alvéolo.",
                nombre(t.tratamiento_id)
            ));
        }
    }
    Ok(out.into_values().collect())
}

/// Versión del modo de calcular la huella: si cambia, los llenados guardados con otra no se recuperan.
const VERSION_HUELLA: &str = "v1";

/// Huella del reparto. Dos repartos con la misma huella ponen lo mismo, de las mismas cajas, en los mismos alvéolos.
pub fn huella_reparto(tareas: &[TareaLlenado]) -> String {
    let mut lineas: Vec<String> = tareas
        .iter()
        .map(|t| {
            let cajas: Vec<String> = t
                .cajas
                .iter()
                .map(|c| {
                    // En JSON para que ningún lote con signos raros se confunda con un separador.
                    serde_json::json!([c.envase_id, c.lote, c.caducidad, cuartos(c.unidades)])
                        .to_string()
                })
                .collect();
            serde_json::json!([
                t.clave,
                t.fecha,
                t.momento_id,
                colapsar_espacios_js(trim_js(&t.nombre)).to_lowercase(),
                cajas
            ])
            .to_string()
        })
        .collect();
    lineas.sort_unstable();
    format!("{VERSION_HUELLA}:{}", sha256_hex(&lineas.join("\n")))
}

/// Un paso que se puede deshacer (llenado por medicamento).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PasoDeshacer {
    pub tratamiento_id: i64,
    pub lineas: Vec<String>,
    pub claves: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ModoLlenado {
    Alveolo,
    Medicamento,
}

/// Cómo se comprobó una caja al llenar.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CajaComprobada {
    pub envase_id: i64,
    pub origen: OrigenVerificacion,
    #[serde(default)]
    pub confirmado: bool,
}

/// Por dónde va el llenado.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AvanceLlenado {
    /// Claves de `TareaLlenado` ya puestas, en el orden en que se marcaron.
    pub hechos: Vec<String>,
    /// «clave:envase»: lo puesto de cada caja en el llenado por medicamento.
    #[serde(default)]
    pub lineas_hechas: Vec<String>,
    #[serde(default)]
    pub pila: Vec<PasoDeshacer>,
    #[serde(default)]
    pub verificaciones: Vec<CajaComprobada>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub modo: Option<ModoLlenado>,
}

impl AvanceLlenado {
    /// ¿Hay algo puesto? (un blíster sin nada marcado no está «a medias»).
    pub fn con_marcas(&self) -> bool {
        !self.hechos.is_empty() || !self.lineas_hechas.is_empty()
    }
}

fn sin_repetir(v: &[String]) -> bool {
    let mut vistos = HashSet::new();
    v.iter().all(|x| vistos.insert(x))
}

/// ¿Son todas las marcas de ESTE reparto? Una clave desconocida o repetida quiere decir que la pantalla y el programa
/// no hablan del mismo blíster: no se guarda nada.
pub fn comprobar_avance(tareas: &[TareaLlenado], a: &AvanceLlenado) -> Result<(), String> {
    let mal = || {
        "Lo marcado en pantalla no corresponde al reparto de este blíster: vuelve a «Revisar» antes de seguir llenando."
            .to_string()
    };
    let claves: HashSet<&str> = tareas.iter().map(|t| t.clave.as_str()).collect();
    let lineas: HashSet<String> = tareas
        .iter()
        .flat_map(|t| {
            t.cajas
                .iter()
                .filter_map(|c| c.envase_id)
                .map(|e| format!("{}:{e}", t.clave))
        })
        .collect();
    let bien = sin_repetir(&a.hechos)
        && sin_repetir(&a.lineas_hechas)
        && a.hechos.iter().all(|k| claves.contains(k.as_str()))
        && a.lineas_hechas.iter().all(|k| lineas.contains(k))
        && a.pila.iter().all(|p| {
            p.claves.iter().all(|k| claves.contains(k.as_str()))
                && p.lineas.iter().all(|k| lineas.contains(k))
        });
    bien.then_some(()).ok_or_else(mal)
}

fn pautas(tareas: &[TareaLlenado]) -> Vec<PautaDeMedicamento> {
    let mut out: Vec<PautaDeMedicamento> = Vec::new();
    for t in tareas {
        let toma = TomaPauta {
            fecha: t.fecha.clone(),
            momento_id: t.momento_id,
            unidades: t.cajas.iter().map(|c| cuartos(c.unidades)).sum::<i64>() as f64 / 4.0,
            si_precisa: false,
        };
        match out
            .iter_mut()
            .find(|p| p.tratamiento_id == t.tratamiento_id)
        {
            Some(p) => p.tomas.get_or_insert_with(Vec::new).push(toma),
            None => out.push(PautaDeMedicamento {
                tratamiento_id: t.tratamiento_id,
                nombre: t.nombre.clone(),
                destino: Destino::Blister,
                tomas: Some(vec![toma]),
            }),
        }
    }
    out
}

/// Día, momento y de qué cajas sale (con sus cuartos).
type PuestoConCajas = (String, i64, Vec<(Option<i64>, i64)>);

/// Lotes que usa un medicamento, sin repetir: «A1 y B2».
fn lotes(tareas: &[TareaLlenado], tratamiento_id: i64) -> String {
    let mut v: Vec<&str> = Vec::new();
    for c in tareas
        .iter()
        .filter(|t| t.tratamiento_id == tratamiento_id)
        .flat_map(|t| &t.cajas)
        .filter(|c| c.envase_id.is_some())
    {
        if !v.contains(&c.lote.as_str()) {
            v.push(&c.lote);
        }
    }
    if v.is_empty() {
        "ninguna caja".to_string()
    } else {
        format!("lote {}", v.join(" y "))
    }
}

/// Qué ha cambiado entre el reparto con el que se llenaba (`antes`) y el de ahora. Vacío sólo si son el mismo.
pub fn explicar_cambios(
    antes: &[TareaLlenado],
    ahora: &[TareaLlenado],
    nombre_momento: &dyn Fn(i64) -> String,
) -> Vec<String> {
    if huella_reparto(antes) == huella_reparto(ahora) {
        return Vec::new();
    }
    let cambios = comparar_pautas(&pautas(antes), &pautas(ahora), nombre_momento);
    let mut out: Vec<String> = cambios.iter().map(|c| c.texto.clone()).collect();
    // Con la misma pauta, qué medicamentos van ahora con otras cajas.
    let mut vistos: Vec<i64> = Vec::new();
    for t in antes {
        let id = t.tratamiento_id;
        if vistos.contains(&id) || cambios.iter().any(|c| c.tratamiento_id == id) {
            continue;
        }
        vistos.push(id);
        let de = |l: &[TareaLlenado]| {
            let mut v: Vec<PuestoConCajas> = l
                .iter()
                .filter(|x| x.tratamiento_id == id)
                .map(|x| {
                    (
                        x.fecha.clone(),
                        x.momento_id,
                        x.cajas
                            .iter()
                            .map(|c| (c.envase_id, cuartos(c.unidades)))
                            .collect(),
                    )
                })
                .collect();
            v.sort();
            v
        };
        if de(antes) != de(ahora) {
            let (a, b) = (lotes(antes, id), lotes(ahora, id));
            out.push(if a == b {
                format!(
                    "{}: han cambiado las cajas con las que va cada alvéolo ({a}).",
                    t.nombre
                )
            } else {
                format!(
                    "{}: han cambiado las cajas. Se llenaba con {a} y ahora toca {b}.",
                    t.nombre
                )
            });
        }
    }
    if out.is_empty() {
        out.push(
            "Ha cambiado el orden de los alvéolos del blíster (la disposición de Ajustes) o los datos de una caja."
                .to_string(),
        );
    }
    out
}
