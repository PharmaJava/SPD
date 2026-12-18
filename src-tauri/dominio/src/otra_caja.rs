//! «Añadir otra caja durante la preparación»: una caja se queda a la mitad y hay que seguir con otra.
//!
//! Dos reglas, las dos puras:
//!
//! - `validar_ajuste_unidades`: corregir cuántas unidades tenía DE VERDAD una caja. Sólo baja (nunca sube: lo que
//!   sobra no aparece; si el recuento físico es mayor, es otra caja o un error de entrada), nunca por debajo de 0,
//!   en cuartos (como el resto del consumo) y sólo con la caja en uso. Con 0 unidades la caja queda AGOTADA (el
//!   mismo estado que deja el consumo al validar), así no vuelve a entrar en ningún reparto.
//! - `conciliar_llenado`: al rehacer el reparto a mitad del llenado, lo ya marcado como puesto se conserva SÓLO si ese
//!   alvéolo sigue llevando exactamente lo mismo (mismas cajas y mismas unidades de cada una). Si cambia la caja (el
//!   lote) de un alvéolo hecho, vuelve a pendiente y se dice con qué caja va ahora: ante la duda, se comprueba otra
//!   vez con las manos. Un alvéolo que no se encuentra en el reparto anterior o en el nuevo también vuelve a pendiente.
//!
//! FUNCIONES PURAS: sin disco, red ni reloj.

use serde::{Deserialize, Serialize};

use crate::js::{numero_js, round_js};
use crate::llenado::{clave_tarea, CeldaLlenado, PasoLlenado};

/// Resultado de un ajuste válido.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AjusteUnidades {
    pub unidades_restantes: f64,
    /// true si se queda a 0: la caja pasa a «agotado».
    pub agotada: bool,
}

fn cuartos(u: f64) -> Option<f64> {
    if !u.is_finite() || u < 0.0 {
        return None;
    }
    let c = round_js(u * 4.0);
    ((u * 4.0 - c).abs() <= 1e-9).then_some(c)
}

/// ¿Se puede dejar la caja con `nuevas` unidades? `restantes` y `inicio` son las de la base; `en_uso`, su estado.
pub fn validar_ajuste_unidades(
    restantes: f64,
    inicio: f64,
    en_uso: bool,
    nuevas: f64,
) -> Result<AjusteUnidades, String> {
    if !en_uso {
        return Err("La caja no está en uso: sus unidades ya no se pueden corregir.".to_string());
    }
    let Some(n) = cuartos(nuevas) else {
        return Err(format!(
            "Las unidades reales no son válidas ({}): escribe un número igual o mayor que 0, con medios o cuartos como mucho.",
            numero_js(nuevas)
        ));
    };
    let (Some(r), Some(i)) = (cuartos(restantes), cuartos(inicio)) else {
        return Err(
            "Las unidades guardadas de la caja no son válidas: revísala en su ficha.".to_string(),
        );
    };
    if n > i {
        return Err(format!(
            "La caja se registró con {} unidades: no puede tener {}.",
            numero_js(i / 4.0),
            numero_js(n / 4.0)
        ));
    }
    if n > r {
        return Err(format!(
            "Sólo se puede corregir a la baja: el programa cuenta {} y has puesto {}. Si de verdad hay más, revisa la caja: puede ser otra.",
            numero_js(r / 4.0),
            numero_js(n / 4.0)
        ));
    }
    if n == r {
        return Err(format!(
            "El programa ya cuenta {} unidades en esa caja: no hay nada que corregir.",
            numero_js(r / 4.0)
        ));
    }
    Ok(AjusteUnidades {
        unidades_restantes: n / 4.0,
        agotada: n == 0.0,
    })
}

/// Lo que lleva un alvéolo de una caja.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CajaDelAlveolo {
    pub envase_id: i64,
    pub lote: String,
    pub unidades: f64,
    /// «2», «½»…
    pub cantidad: String,
}

/// Un alvéolo que estaba marcado como puesto y vuelve a pendiente.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AlveoloReabierto {
    /// «mapa:fila:columna:tratamiento».
    pub clave: String,
    pub tratamiento_id: i64,
    pub nombre: String,
    pub mapa: usize,
    pub fila: usize,
    pub columna: usize,
    /// Día y momento de la toma (vacío / 0 si ya no está en el reparto nuevo y tampoco en el anterior).
    pub fecha: String,
    pub momento_id: i64,
    pub antes: Vec<CajaDelAlveolo>,
    /// Con qué caja(s) va ahora (vacío: ya no lleva ese medicamento).
    pub ahora: Vec<CajaDelAlveolo>,
}

/// Lo que queda del llenado tras rehacer el reparto.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Conciliacion {
    /// Claves «mapa:fila:columna:tratamiento» que siguen hechas (en el orden en que llegaron).
    pub hechos: Vec<String>,
    /// Claves «…:envase» del llenado por medicamento que siguen hechas.
    pub lineas_hechas: Vec<String>,
    pub reabiertos: Vec<AlveoloReabierto>,
}

struct Celdas<'a> {
    nombre: &'a str,
    celdas: Vec<&'a CeldaLlenado>,
}

fn celdas_de<'a>(pasos: &'a [PasoLlenado], clave: &str) -> Option<Celdas<'a>> {
    for p in pasos {
        let celdas: Vec<&CeldaLlenado> = p
            .celdas
            .iter()
            .filter(|c| clave_tarea(c, p.tratamiento_id) == clave)
            .collect();
        if !celdas.is_empty() {
            return Some(Celdas {
                nombre: &p.nombre,
                celdas,
            });
        }
    }
    None
}

fn cajas(c: &Option<Celdas<'_>>) -> Vec<CajaDelAlveolo> {
    let mut v: Vec<CajaDelAlveolo> = c
        .as_ref()
        .map(|x| {
            x.celdas
                .iter()
                .map(|c| CajaDelAlveolo {
                    envase_id: c.envase_id,
                    lote: c.lote.clone(),
                    unidades: c.unidades,
                    cantidad: c.cantidad.clone(),
                })
                .collect()
        })
        .unwrap_or_default();
    v.sort_by(|a, b| {
        a.envase_id.cmp(&b.envase_id).then(
            a.unidades
                .partial_cmp(&b.unidades)
                .unwrap_or(std::cmp::Ordering::Equal),
        )
    });
    v
}

fn mismas(a: &[CajaDelAlveolo], b: &[CajaDelAlveolo]) -> bool {
    a.len() == b.len()
        && a.iter().zip(b).all(|(x, y)| {
            x.envase_id == y.envase_id
                && cuartos(x.unidades).is_some()
                && cuartos(x.unidades) == cuartos(y.unidades)
        })
}

/// «mapa:fila:columna:tratamiento» → (mapa, fila, columna, tratamiento).
fn partes(clave: &str) -> Option<(usize, usize, usize, i64)> {
    let mut it = clave.split(':');
    let m = it.next()?.parse().ok()?;
    let f = it.next()?.parse().ok()?;
    let c = it.next()?.parse().ok()?;
    let t = it.next()?.parse().ok()?;
    it.next().is_none().then_some((m, f, c, t))
}

/// Concilia lo marcado (`hechos` del llenado alvéolo a alvéolo y `lineas_hechas` del llenado por medicamento) con el
/// reparto nuevo. `antes` son los pasos con los que se marcó; `despues`, los del reparto rehecho.
pub fn conciliar_llenado(
    antes: &[PasoLlenado],
    despues: &[PasoLlenado],
    hechos: &[String],
    lineas_hechas: &[String],
) -> Conciliacion {
    // Todas las claves de alvéolo que tienen algo marcado, sin repetir y en orden de llegada.
    let mut claves: Vec<String> = Vec::new();
    for k in hechos
        .iter()
        .cloned()
        .chain(lineas_hechas.iter().filter_map(|l| {
            let (k, _) = l.rsplit_once(':')?;
            Some(k.to_string())
        }))
    {
        if !claves.contains(&k) {
            claves.push(k);
        }
    }
    let mut reabiertas: Vec<String> = Vec::new();
    let mut reabiertos = Vec::new();
    for k in &claves {
        let a = celdas_de(antes, k);
        let d = celdas_de(despues, k);
        let ca = cajas(&a);
        let cd = cajas(&d);
        if a.is_some() && d.is_some() && mismas(&ca, &cd) {
            continue;
        }
        let (mapa, fila, columna, tid) = partes(k).unwrap_or((0, 0, 0, 0));
        let celda = d
            .as_ref()
            .or(a.as_ref())
            .and_then(|x| x.celdas.first().copied());
        reabiertas.push(k.clone());
        reabiertos.push(AlveoloReabierto {
            clave: k.clone(),
            tratamiento_id: tid,
            nombre: d
                .as_ref()
                .or(a.as_ref())
                .map(|x| x.nombre.to_string())
                .unwrap_or_default(),
            mapa,
            fila,
            columna,
            fecha: celda.map(|c| c.fecha.clone()).unwrap_or_default(),
            momento_id: celda.map_or(0, |c| c.momento_id),
            antes: ca,
            ahora: cd,
        });
    }
    let hechos_out: Vec<String> = hechos
        .iter()
        .filter(|k| !reabiertas.contains(k))
        .cloned()
        .collect();
    let lineas_out: Vec<String> = lineas_hechas
        .iter()
        .filter(|l| {
            let Some((k, env)) = l.rsplit_once(':') else {
                return false; // clave que no se entiende: no se da por puesta
            };
            if reabiertas.iter().any(|r| r == k) {
                return false;
            }
            // La línea sigue existiendo con esa caja en el reparto nuevo.
            celdas_de(despues, k)
                .is_some_and(|c| c.celdas.iter().any(|x| x.envase_id.to_string() == env))
        })
        .cloned()
        .collect();
    Conciliacion {
        hechos: hechos_out,
        lineas_hechas: lineas_out,
        reabiertos,
    }
}
