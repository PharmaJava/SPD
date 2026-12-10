//! Port de `src/dominio/consumo-envases.ts`.
//!
//! Consumo de envases (cajas custodiadas) al preparar un SPD.
//!
//! Reglas:
//!  - FEFO: primero la caja que caduca antes; desempate: menos unidades restantes, después id menor.
//!  - Sólo se usan cajas `en_uso`, con unidades y con caducidad >= fin del periodo. Una caja que caduca a mitad del
//!    periodo NO se usa: se explica en los avisos y el farmacéutico decide.
//!  - Nunca se adivina: si faltan unidades, ok = false y se dice cuántas.
//!  - Las cantidades admiten fracciones de cuarto (0.5, 0.25). Internamente se trabaja en CUARTOS enteros para que
//!    no haya errores de coma flotante. (Los cuartos se guardan en `f64`, como en el TS: enteros exactos hasta 2^53.)
//!
//! FUNCIONES PURAS: sin disco, red ni reloj; fechas ISO AAAA-MM-DD.

use std::collections::{HashMap, HashSet};

use chrono::{Datelike, Duration, NaiveDate};
use serde::{Deserialize, Serialize};

use crate::alertas_calidad::{envases_afectados, AlertaCalidad};
use crate::gs1::numero_js;
use crate::tipos::{Envase, EstadoEnvase, TomaDia};

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OpcionesReparto {
    pub fecha_preparacion: String,
    pub fecha_fin_periodo: String,
    /// Alertas de calidad vigentes: las cajas afectadas NO se reparten (se avisa). Opcional.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub alertas: Option<Vec<AlertaCalidad>>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Asignacion {
    pub envase_id: i64,
    pub unidades: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ResultadoReparto {
    pub ok: bool,
    pub asignaciones: Vec<Asignacion>,
    pub faltan: f64,
    pub avisos: Vec<String>,
    pub errores: Vec<String>,
}

/// `TomaPedida` del TS tiene la misma forma que `TomaDia` (fecha, momentoId, unidades).
pub type TomaPedida = TomaDia;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LineaToma {
    pub fecha: String,
    pub momento_id: i64,
    pub envase_id: i64,
    pub unidades: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ResultadoTomas {
    pub ok: bool,
    pub lineas: Vec<LineaToma>,
    pub faltan: f64,
    pub avisos: Vec<String>,
    pub errores: Vec<String>,
}

/// Resultado de `dias_de_cobertura` (tipo anónimo en el TS).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Cobertura {
    pub dias: i64,
    pub hasta: Option<String>,
}

/// Una línea de `aplicar_consumo` (tipo anónimo en el TS).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LineaConsumo {
    pub envase_id: i64,
    pub unidades: f64,
}

/// AAAA-MM-DD con fecha real (el TS lo comprueba con `Date.parse` + ida y vuelta por `toISOString`, que rechaza
/// «2026-02-31»).
fn a_fecha(s: &str) -> Option<NaiveDate> {
    let b = s.as_bytes();
    if b.len() != 10 || b[4] != b'-' || b[7] != b'-' {
        return None;
    }
    if !b
        .iter()
        .enumerate()
        .all(|(i, c)| i == 4 || i == 7 || c.is_ascii_digit())
    {
        return None;
    }
    NaiveDate::from_ymd_opt(
        s[0..4].parse().ok()?,
        s[5..7].parse().ok()?,
        s[8..10].parse().ok()?,
    )
}

fn es_fecha(s: &str) -> bool {
    a_fecha(s).is_some()
}

/// `new Date(…).toISOString().slice(0, 10)`.
fn iso_js(d: NaiveDate) -> String {
    let y = d.year();
    if (0..=9999).contains(&y) {
        d.format("%Y-%m-%d").to_string()
    } else {
        let signo = if y < 0 { '-' } else { '+' };
        format!("{signo}{:06}-{:02}-{:02}", y.abs(), d.month(), d.day())
            .chars()
            .take(10)
            .collect()
    }
}

fn sumar_dias(fecha: &str, dias: i64) -> String {
    let d = a_fecha(fecha).expect("fecha comprobada antes");
    iso_js(d + Duration::days(dias))
}

fn dias_entre(desde: &str, hasta: &str) -> i64 {
    match (a_fecha(desde), a_fecha(hasta)) {
        (Some(a), Some(b)) => (b - a).num_days(),
        _ => 0, // no se llega: sólo se llama con fechas comprobadas
    }
}

/// Unidades → cuartos enteros; None si no es un múltiplo de 0.25 válido (>= 0).
fn a_cuartos(u: f64) -> Option<f64> {
    if !u.is_finite() || u < 0.0 {
        return None;
    }
    let c = (u * 4.0).round();
    if (u * 4.0 - c).abs() > 1e-9 {
        return None;
    }
    Some(c)
}

fn de_cuartos(c: f64) -> f64 {
    c / 4.0
}

#[derive(Debug, Clone)]
struct CajaInterna {
    id: i64,
    caducidad: String,
    cuartos: f64,
}

/// Orden FEFO: caduca antes → menos restantes → id menor.
fn orden_fefo(a: &CajaInterna, b: &CajaInterna) -> std::cmp::Ordering {
    a.caducidad
        .cmp(&b.caducidad)
        .then_with(|| {
            a.cuartos
                .partial_cmp(&b.cuartos)
                .unwrap_or(std::cmp::Ordering::Equal)
        })
        .then_with(|| a.id.cmp(&b.id))
}

struct Preparadas {
    cajas: Vec<CajaInterna>,
    avisos: Vec<String>,
    errores: Vec<String>,
}

/// Validación común y selección de cajas utilizables, ya en orden FEFO.
fn preparar_cajas(envases: &[Envase], op: &OpcionesReparto) -> Preparadas {
    let mut avisos = Vec::new();
    let mut errores = Vec::new();
    if !es_fecha(&op.fecha_preparacion) {
        errores.push(format!(
            "Fecha de preparación no válida: {}",
            op.fecha_preparacion
        ));
    }
    if !es_fecha(&op.fecha_fin_periodo) {
        errores.push(format!(
            "Fecha de fin de periodo no válida: {}",
            op.fecha_fin_periodo
        ));
    }
    if errores.is_empty() && op.fecha_fin_periodo < op.fecha_preparacion {
        errores.push("El fin del periodo es anterior a la preparación".to_string());
    }

    let mut ids = HashSet::new();
    for e in envases {
        if !ids.insert(e.id) {
            errores.push(format!("Envase con id repetido: {}", e.id));
        }
    }

    let en_uso: Vec<Envase> = envases
        .iter()
        .filter(|e| e.estado == EstadoEnvase::EnUso)
        .cloned()
        .collect();
    // Dos cajas del MISMO lote son normales (se dispensan juntas): se distinguen por id y número de serie. Sólo un
    // id repetido (arriba) es un dato corrupto.
    if en_uso
        .iter()
        .map(|e| e.tratamiento_id)
        .collect::<HashSet<_>>()
        .len()
        > 1
    {
        errores.push("Las cajas pertenecen a tratamientos distintos".to_string());
    }

    let mut bloqueadas: HashMap<i64, String> = HashMap::new();
    if let Some(alertas) = op.alertas.as_deref().filter(|a| !a.is_empty()) {
        let r = envases_afectados(&en_uso, alertas);
        avisos.extend(r.avisos);
        for a in r.afectados {
            let refs: Vec<&str> = a.alertas.iter().map(|x| x.referencia.as_str()).collect();
            bloqueadas.insert(a.envase.id, refs.join(", "));
        }
    }

    let mut cajas = Vec::new();
    for e in &en_uso {
        if let Some(r) = bloqueadas.get(&e.id) {
            avisos.push(format!(
                "La caja {} (lote {}) tiene alerta de calidad ({}): no se usa. Apártala.",
                e.id, e.lote, r
            ));
            continue;
        }
        let Some(c) = a_cuartos(e.unidades_restantes) else {
            errores.push(format!(
                "Unidades restantes no válidas en la caja {} (lote {}): {}",
                e.id,
                e.lote,
                numero_js(e.unidades_restantes)
            ));
            continue;
        };
        if !es_fecha(&e.caducidad) {
            errores.push(format!(
                "Caducidad no válida en la caja {} (lote {}): {}",
                e.id, e.lote, e.caducidad
            ));
            continue;
        }
        if c == 0.0 {
            avisos.push(format!(
                "La caja {} (lote {}) está en uso pero sin unidades: se ignora.",
                e.id, e.lote
            ));
            continue;
        }
        if errores.is_empty() && e.caducidad < op.fecha_fin_periodo {
            avisos.push(format!(
                "La caja {} (lote {}) caduca el {}, antes del fin del periodo ({}): no se usa.",
                e.id, e.lote, e.caducidad, op.fecha_fin_periodo
            ));
            continue;
        }
        cajas.push(CajaInterna {
            id: e.id,
            caducidad: e.caducidad.clone(),
            cuartos: c,
        });
    }
    cajas.sort_by(orden_fefo);
    Preparadas {
        cajas,
        avisos,
        errores,
    }
}

pub fn repartir_unidades(
    envases: &[Envase],
    unidades_necesarias: f64,
    opciones: &OpcionesReparto,
) -> ResultadoReparto {
    let Preparadas {
        cajas,
        mut avisos,
        mut errores,
    } = preparar_cajas(envases, opciones);
    let necesarias = a_cuartos(unidades_necesarias);
    if necesarias.is_none() {
        errores.push(format!(
            "Unidades necesarias no válidas: {}",
            numero_js(unidades_necesarias)
        ));
    }
    let Some(necesarias) = necesarias.filter(|_| errores.is_empty()) else {
        let faltan = if necesarias.is_some() {
            unidades_necesarias
        } else {
            0.0
        };
        return ResultadoReparto {
            ok: false,
            asignaciones: Vec::new(),
            faltan,
            avisos,
            errores,
        };
    };

    let mut asignaciones = Vec::new();
    let mut pendiente = necesarias;
    for c in &cajas {
        if pendiente == 0.0 {
            break;
        }
        let toma = c.cuartos.min(pendiente);
        asignaciones.push(Asignacion {
            envase_id: c.id,
            unidades: de_cuartos(toma),
        });
        pendiente -= toma;
    }
    if pendiente > 0.0 {
        avisos.push(format!(
            "No alcanzan las unidades: faltan {}. Hay que abrir otra caja o reducir el periodo.",
            numero_js(de_cuartos(pendiente))
        ));
    }
    ResultadoReparto {
        ok: pendiente == 0.0,
        asignaciones,
        faltan: de_cuartos(pendiente),
        avisos,
        errores,
    }
}

pub fn repartir_tomas(
    envases: &[Envase],
    tomas: &[TomaPedida],
    opciones: &OpcionesReparto,
) -> ResultadoTomas {
    let Preparadas {
        cajas,
        mut avisos,
        mut errores,
    } = preparar_cajas(envases, opciones);
    let mut pedidas: Vec<(&TomaPedida, f64, usize)> = Vec::new();
    for (orden, t) in tomas.iter().enumerate() {
        let c = a_cuartos(t.unidades);
        if !es_fecha(&t.fecha) {
            errores.push(format!("Fecha de toma no válida: {}", t.fecha));
        } else if let Some(c) = c {
            pedidas.push((t, c, orden));
        } else {
            errores.push(format!(
                "Unidades de toma no válidas ({}, momento {}): {}",
                t.fecha,
                t.momento_id,
                numero_js(t.unidades)
            ));
        }
    }
    if !errores.is_empty() {
        return ResultadoTomas {
            ok: false,
            lineas: Vec::new(),
            faltan: 0.0,
            avisos,
            errores,
        };
    }

    // Orden cronológico (estable: a igual fecha, el orden de entrada).
    pedidas.sort_by(|a, b| a.0.fecha.cmp(&b.0.fecha).then(a.2.cmp(&b.2)));

    let mut lineas = Vec::new();
    let mut faltan_c = 0.0;
    let mut i = 0; // caja actual
    let mut restante: Vec<f64> = cajas.iter().map(|c| c.cuartos).collect();
    for (t, c, _) in pedidas {
        if c == 0.0 {
            continue;
        }
        let mut pendiente = c;
        let mut usadas = 0;
        while pendiente > 0.0 && i < cajas.len() {
            if restante[i] == 0.0 {
                i += 1;
                continue;
            }
            let toma = restante[i].min(pendiente);
            lineas.push(LineaToma {
                fecha: t.fecha.clone(),
                momento_id: t.momento_id,
                envase_id: cajas[i].id,
                unidades: de_cuartos(toma),
            });
            restante[i] -= toma;
            pendiente -= toma;
            usadas += 1;
        }
        if usadas > 1 {
            avisos.push(format!(
                "Toma con dos lotes: {}, momento {}.",
                t.fecha, t.momento_id
            ));
        }
        if pendiente > 0.0 {
            faltan_c += pendiente;
        }
    }
    if faltan_c > 0.0 {
        avisos.push(format!(
            "No alcanzan las unidades: faltan {}.",
            numero_js(de_cuartos(faltan_c))
        ));
    }
    ResultadoTomas {
        ok: faltan_c == 0.0,
        lineas,
        faltan: de_cuartos(faltan_c),
        avisos,
        errores,
    }
}

/// Días completos que cubren las unidades en uso, contando desde `hoy` (día 0).
/// Una caja deja de contar el día siguiente a su caducidad.
/// Err si unidades_por_dia no es un múltiplo positivo de 0.25 o `hoy` no es fecha.
pub fn dias_de_cobertura(
    envases: &[Envase],
    unidades_por_dia: f64,
    hoy: &str,
) -> Result<Cobertura, String> {
    let por_dia = match a_cuartos(unidades_por_dia) {
        Some(p) if p > 0.0 => p,
        _ => {
            return Err(format!(
                "unidadesPorDia debe ser > 0 (múltiplo de 0.25): {}",
                numero_js(unidades_por_dia)
            ))
        }
    };
    if !es_fecha(hoy) {
        return Err(format!("Fecha no válida: {hoy}"));
    }

    let mut cajas = Vec::new();
    for e in envases {
        if e.estado != EstadoEnvase::EnUso || !es_fecha(&e.caducidad) {
            continue;
        }
        let Some(c) = a_cuartos(e.unidades_restantes) else {
            continue;
        };
        if c == 0.0 {
            continue;
        }
        cajas.push(CajaInterna {
            id: e.id,
            caducidad: e.caducidad.clone(),
            cuartos: c,
        });
    }
    cajas.sort_by(orden_fefo);
    let total: f64 = cajas.iter().map(|c| c.cuartos).sum();
    let max_dias = (total / por_dia).floor();
    let mut dias: i64 = 0;
    let mut d: i64 = 0;
    while (d as f64) < max_dias {
        let fecha = sumar_dias(hoy, d);
        let mut pendiente = por_dia;
        for c in cajas.iter_mut() {
            if pendiente == 0.0 {
                break;
            }
            if c.caducidad < fecha || c.cuartos == 0.0 {
                continue;
            }
            let toma = c.cuartos.min(pendiente);
            c.cuartos -= toma;
            pendiente -= toma;
        }
        if pendiente > 0.0 {
            break;
        }
        dias += 1;
        d += 1;
    }
    let hasta = if dias > 0 {
        Some(sumar_dias(hoy, dias - 1))
    } else {
        None
    };
    Ok(Cobertura { dias, hasta })
}

/// `umbral_dias`: None = 30 (valor por defecto del TS).
pub fn avisos_cajas(
    envases: &[Envase],
    hoy: &str,
    umbral_dias: Option<f64>,
) -> Result<Vec<String>, String> {
    let umbral = umbral_dias.unwrap_or(30.0);
    if !es_fecha(hoy) {
        return Err(format!("Fecha no válida: {hoy}"));
    }
    let mut avisos = Vec::new();
    for e in envases {
        if e.estado != EstadoEnvase::EnUso {
            continue;
        }
        let nombre = format!("caja {} (lote {})", e.id, e.lote);
        if es_fecha(&e.caducidad) {
            if e.caducidad.as_str() < hoy {
                avisos.push(format!(
                    "La {nombre} está caducada desde el {}.",
                    e.caducidad
                ));
            } else {
                let d = dias_entre(hoy, &e.caducidad);
                if (d as f64) <= umbral {
                    avisos.push(format!(
                        "La {nombre} caduca el {} (en {d} días).",
                        e.caducidad
                    ));
                }
            }
        } else {
            avisos.push(format!(
                "La {nombre} tiene una caducidad no válida: {}.",
                e.caducidad
            ));
        }
        if e.unidades_restantes.is_nan() || e.unidades_restantes <= 0.0 {
            avisos.push(format!(
                "La {nombre} figura en uso pero sin unidades: inconsistencia, revisar."
            ));
        }
    }
    Ok(avisos)
}

/// Devuelve COPIAS con las unidades descontadas; `agotado` al llegar a 0.
/// Err si una línea apunta a un envase inexistente o no en uso, trae cantidades no válidas o pide más de lo que hay.
pub fn aplicar_consumo(envases: &[Envase], lineas: &[LineaConsumo]) -> Result<Vec<Envase>, String> {
    let mut gasto: HashMap<i64, f64> = HashMap::new();
    let mut orden: Vec<i64> = Vec::new();
    for l in lineas {
        let Some(c) = a_cuartos(l.unidades) else {
            return Err(format!(
                "Cantidad no válida para el envase {}: {}",
                l.envase_id,
                numero_js(l.unidades)
            ));
        };
        let g = gasto.entry(l.envase_id).or_insert_with(|| {
            orden.push(l.envase_id);
            0.0
        });
        *g += c;
    }
    let ids: HashSet<i64> = envases.iter().map(|e| e.id).collect();
    for id in &orden {
        if !ids.contains(id) {
            return Err(format!("Envase inexistente: {id}"));
        }
    }
    envases
        .iter()
        .map(|e| {
            let g = match gasto.get(&e.id) {
                Some(&g) if g != 0.0 => g,
                _ => return Ok(e.clone()),
            };
            if e.estado != EstadoEnvase::EnUso {
                let estado = serde_json::to_value(e.estado)
                    .ok()
                    .and_then(|v| v.as_str().map(str::to_string));
                return Err(format!(
                    "El envase {} no está en uso ({})",
                    e.id,
                    estado.unwrap_or_default()
                ));
            }
            let Some(resto) = a_cuartos(e.unidades_restantes) else {
                return Err(format!(
                    "Unidades restantes no válidas en el envase {}",
                    e.id
                ));
            };
            if g > resto {
                return Err(format!(
                    "Se piden {} del envase {} y sólo quedan {}",
                    numero_js(de_cuartos(g)),
                    e.id,
                    numero_js(de_cuartos(resto))
                ));
            }
            let queda = resto - g;
            let mut n = e.clone();
            n.unidades_restantes = de_cuartos(queda);
            if queda == 0.0 {
                n.estado = EstadoEnvase::Agotado;
            }
            Ok(n)
        })
        .collect()
}
