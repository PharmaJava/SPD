//! Port del antiguo `src/dominio/alertas-calidad.ts`.
//!
//! Alertas de calidad (AEMPS) sobre cajas YA custodiadas y trazabilidad inversa (docs/04-flujos.md §4.7).
//!
//! La entrada de un envase ya comprueba las alertas (entrada_envase.rs); esto cubre el caso contrario: la alerta
//! llega DESPUÉS de que la caja esté en uso.
//!
//! Reglas:
//!  - Coincidencia: cn+lote, sólo lote (cualquier medicamento) o sólo cn (todos los lotes). Lote y CN
//!    normalizados (clave_lote/clave_cn): sin separadores, espacios, ceros iniciales ni mayúsculas. Una alerta sin
//!    cn ni lote NO identifica nada: se ignora y se AVISA (nunca se adivina).
//!  - Un CN de la alerta que no se entiende no casa con nada, y se avisa.
//!  - Sólo clasificación LOGÍSTICA: retirar la caja, rehacer un blíster aún no entregado, avisar al paciente de
//!    uno ya entregado. Nada clínico.
//!  - Ante datos incoherentes (entrega registrada con la preparación sin marcar entregada) se asume ENTREGADA
//!    —lado seguro— y se avisa.
//!
//! FUNCIONES PURAS: sin disco, red ni reloj. Índices hash: lineal en el tamaño.

use std::collections::{BTreeSet, HashMap, HashSet};

use serde::{Deserialize, Serialize};

use crate::gs1::normalizar_cn;
use crate::js::trim_js;
use crate::tipos::{Envase, EstadoEnvase};

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AlertaCalidad {
    pub referencia: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cn: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lote: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fecha: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub descripcion: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LineaPreparacionRef {
    pub preparacion_id: i64,
    pub envase_id: i64,
    /// `[k: string]: unknown` del TS: el resto de campos de la línea, tal cual.
    #[serde(flatten)]
    pub extra: serde_json::Map<String, serde_json::Value>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PreparacionRef {
    pub id: i64,
    pub paciente_id: i64,
    /// borrador | preparado | validado | entregado | anulado
    pub estado: String,
    pub fecha_inicio: String,
    pub fecha_fin: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EntregaRef {
    pub preparacion_id: i64,
    pub entregado_en: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EnvaseAfectado {
    pub envase: Envase,
    pub alertas: Vec<AlertaCalidad>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ResultadoAfectados {
    pub afectados: Vec<EnvaseAfectado>,
    pub avisos: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Actuacion {
    RetirarEnvase,
    RehacerBlisterNoEntregado,
    AvisarPacienteEntregado,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PreparacionAfectada {
    pub preparacion_id: i64,
    pub paciente_id: i64,
    pub estado: String,
    pub entregado: bool,
    pub entregado_en: Option<String>,
    pub envase_ids: Vec<i64>,
    /// None si la preparación está anulada y nunca se entregó: no hay nada que hacer.
    pub actuacion: Option<Actuacion>,
}

/// Elemento de `TrazabilidadAlerta.envasesAparte` (tipo anónimo en el TS).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EnvaseAparte {
    pub envase_id: i64,
    pub paciente_id: i64,
    pub estado: EstadoEnvase,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TrazabilidadAlerta {
    pub alerta: AlertaCalidad,
    /// Todos los envases custodiados que casan (cualquier estado).
    pub envases: Vec<Envase>,
    /// Los que siguen `en_uso`: hay que apartarlos (actuación 'retirar_envase').
    pub envases_a_retirar: Vec<i64>,
    pub preparaciones: Vec<PreparacionAfectada>,
    /// Pacientes con un blíster ya entregado que usó un envase afectado.
    pub pacientes_a_avisar: Vec<i64>,
    /// Cajas «aparte» (no emblistables: insulina, jarabes…) afectadas. No pasan por preparacion_linea; su
    /// paciente consta en la propia caja y se AVISA siempre (puede habérsele entregado ya aparte).
    pub envases_aparte: Vec<EnvaseAparte>,
    /// true si la alerta es por CN y no hay ninguna caja con ese CN en el sistema (informativo, no es un visto bueno).
    pub sin_cajas_en_sistema: bool,
    pub avisos: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ContextoTrazabilidad {
    pub envases: Vec<Envase>,
    pub lineas_preparacion: Vec<LineaPreparacionRef>,
    pub preparaciones: Vec<PreparacionRef>,
    pub entregas: Vec<EntregaRef>,
}

/// Clave de cruce de un LOTE: mayúsculas, sin espacios ni separadores y sin ceros iniciales de cada grupo de
/// dígitos («L-01» = «l 1»). NO equipara «L1» con «L10» ni confunde la O con el 0: un cruce demasiado laxo da
/// alertas falsas.
///
/// Reproduce `l.toUpperCase().replace(/[^A-Z0-9]/g, '').replace(/(^|\D)0+(?=\d)/g, '$1')`: en cada grupo de
/// dígitos se quitan los ceros iniciales, pero el grupo nunca se queda vacío («000» → «0»). Sin la caché del TS.
pub fn clave_lote(l: Option<&str>) -> String {
    let Some(l) = l else { return String::new() };
    let limpio: Vec<char> = l
        .to_uppercase()
        .chars()
        .filter(|c| c.is_ascii_uppercase() || c.is_ascii_digit())
        .collect();
    let mut out = String::with_capacity(limpio.len());
    let mut i = 0;
    while i < limpio.len() {
        if limpio[i].is_ascii_digit() {
            let ini = i;
            while i < limpio.len() && limpio[i].is_ascii_digit() {
                i += 1;
            }
            let mut j = ini;
            while j + 1 < i && limpio[j] == '0' {
                j += 1;
            }
            out.extend(&limpio[j..i]);
        } else {
            out.push(limpio[i]);
            i += 1;
        }
    }
    out
}

/// Clave de cruce de un CN: sólo dígitos (EAN/GTIN → CN, 7 dígitos con control → 6) y sin ceros iniciales, para
/// que «012345» y «12345» casen. El dígito de control no se valida.
pub fn clave_cn(entrada: Option<&str>) -> String {
    let Some(entrada) = entrada else {
        return String::new();
    };
    let corto =
        !entrada.is_empty() && entrada.len() <= 6 && entrada.bytes().all(|b| b.is_ascii_digit());
    let d = if corto {
        entrada.to_string() // caso habitual, sin más trabajo
    } else {
        // `entrada.replace(/c\.?\s*n\.?/i, '').replace(/\D/g, '')`: el primer paso no quita dígitos, así que basta
        // con quedarse con los dígitos ASCII.
        normalizar_cn(entrada)
            .unwrap_or_else(|| entrada.chars().filter(char::is_ascii_digit).collect())
    };
    d.trim_start_matches('0').to_string()
}

/// (cn, malformado)
fn cn_de_alerta(a: &AlertaCalidad) -> (Option<String>, bool) {
    let Some(cn) = a.cn.as_deref() else {
        return (None, false);
    };
    if trim_js(cn).is_empty() {
        return (None, false);
    }
    let k = clave_cn(Some(cn));
    if (3..=6).contains(&k.len()) {
        (Some(k), false)
    } else {
        (None, true)
    }
}

struct IndiceEnvases {
    por_lote: HashMap<String, Vec<usize>>,
    por_cn: HashMap<String, Vec<usize>>,
}

fn cn_de_envase(e: &Envase) -> String {
    let k = clave_cn(Some(&e.cn));
    if k.is_empty() {
        e.cn.clone()
    } else {
        k
    }
}

fn indexar_envases(envases: &[Envase]) -> IndiceEnvases {
    let mut por_lote: HashMap<String, Vec<usize>> = HashMap::new();
    let mut por_cn: HashMap<String, Vec<usize>> = HashMap::new();
    for (i, e) in envases.iter().enumerate() {
        let kl = clave_lote(Some(&e.lote));
        if !kl.is_empty() {
            por_lote.entry(kl).or_default().push(i);
        }
        por_cn.entry(cn_de_envase(e)).or_default().push(i);
    }
    IndiceEnvases { por_lote, por_cn }
}

/// Índices de los envases que casan con UNA alerta; `aviso` si la alerta no se puede usar.
fn casar(
    a: &AlertaCalidad,
    envases: &[Envase],
    idx: &IndiceEnvases,
) -> (Vec<usize>, Option<String>) {
    let (cn, malformado) = cn_de_alerta(a);
    let lote = clave_lote(a.lote.as_deref());
    if malformado {
        let aviso = format!(
            "La alerta {} trae un CN que no se entiende ({}): no se puede cruzar. Revisarla a mano.",
            a.referencia,
            a.cn.as_deref().unwrap_or_default()
        );
        return (Vec::new(), Some(aviso));
    }
    if cn.is_none() && lote.is_empty() {
        let aviso = format!(
            "La alerta {} no trae CN ni lote: no identifica ninguna caja. Revisarla a mano.",
            a.referencia
        );
        return (Vec::new(), Some(aviso));
    }
    if !lote.is_empty() {
        let del_lote = idx.por_lote.get(&lote).cloned().unwrap_or_default();
        return match cn {
            Some(cn) => (
                del_lote
                    .into_iter()
                    .filter(|&i| cn_de_envase(&envases[i]) == cn)
                    .collect(),
                None,
            ),
            None => (del_lote, None),
        };
    }
    (
        cn.and_then(|cn| idx.por_cn.get(&cn).cloned())
            .unwrap_or_default(),
        None,
    )
}

/// Envases (de cualquier estado) afectados por alguna alerta, sin duplicados.
pub fn envases_afectados(envases: &[Envase], alertas: &[AlertaCalidad]) -> ResultadoAfectados {
    let mut avisos = Vec::new();
    if alertas.is_empty() {
        return ResultadoAfectados {
            afectados: Vec::new(),
            avisos,
        };
    }
    let idx = indexar_envases(envases);
    // Orden de inserción (Map del TS) + índices de alerta ya añadidos (el `includes(a)` por identidad del TS).
    let mut afectados: Vec<(usize, Vec<usize>)> = Vec::new();
    let mut posicion: HashMap<i64, usize> = HashMap::new();
    for (ia, a) in alertas.iter().enumerate() {
        let (casan, aviso) = casar(a, envases, &idx);
        if let Some(av) = aviso {
            avisos.push(av);
        }
        for ie in casan {
            let id = envases[ie].id;
            match posicion.get(&id) {
                Some(&p) => {
                    if !afectados[p].1.contains(&ia) {
                        afectados[p].1.push(ia);
                    }
                }
                None => {
                    posicion.insert(id, afectados.len());
                    afectados.push((ie, vec![ia]));
                }
            }
        }
    }
    let afectados = afectados
        .into_iter()
        .map(|(ie, ias)| EnvaseAfectado {
            envase: envases[ie].clone(),
            alertas: ias.into_iter().map(|i| alertas[i].clone()).collect(),
        })
        .collect();
    ResultadoAfectados { afectados, avisos }
}

pub fn trazabilidad_inversa(
    alertas: &[AlertaCalidad],
    ctx: &ContextoTrazabilidad,
) -> Vec<TrazabilidadAlerta> {
    let idx = indexar_envases(&ctx.envases);
    let mut lineas_por_envase: HashMap<i64, Vec<&LineaPreparacionRef>> = HashMap::new();
    for l in &ctx.lineas_preparacion {
        lineas_por_envase.entry(l.envase_id).or_default().push(l);
    }
    let mut prep_por_id: HashMap<i64, &PreparacionRef> = HashMap::new();
    for p in &ctx.preparaciones {
        prep_por_id.insert(p.id, p);
    }
    let mut entrega_por_prep: HashMap<i64, &str> = HashMap::new(); // la más reciente
    for e in &ctx.entregas {
        let prev = entrega_por_prep.get(&e.preparacion_id);
        if prev.is_none_or(|p| e.entregado_en.as_str() > *p) {
            entrega_por_prep.insert(e.preparacion_id, &e.entregado_en);
        }
    }

    alertas
        .iter()
        .map(|alerta| {
            let mut avisos = Vec::new();
            let (casan, aviso) = casar(alerta, &ctx.envases, &idx);
            if let Some(av) = aviso {
                avisos.push(av);
            }
            let envases: Vec<&Envase> = casan.iter().map(|&i| &ctx.envases[i]).collect();
            let sin_cajas_en_sistema =
                envases.is_empty() && cn_de_alerta(alerta).0.is_some() && clave_lote(alerta.lote.as_deref()).is_empty();
            if sin_cajas_en_sistema {
                avisos.push(format!(
                    "Informativo: la alerta {} es por CN ({}) y no hay ninguna caja con ese CN en el sistema. Revisa las existencias físicas por si hubiera cajas sin registrar.",
                    alerta.referencia,
                    alerta.cn.as_deref().unwrap_or_default()
                ));
            }
            let envases_a_retirar: Vec<i64> =
                envases.iter().filter(|e| e.estado == EstadoEnvase::EnUso).map(|e| e.id).collect();

            // Map del TS: orden de inserción.
            let mut por_prep: Vec<(i64, BTreeSet<i64>)> = Vec::new();
            let mut pos_prep: HashMap<i64, usize> = HashMap::new();
            for e in &envases {
                for l in lineas_por_envase.get(&e.id).map(Vec::as_slice).unwrap_or_default() {
                    let p = *pos_prep.entry(l.preparacion_id).or_insert_with(|| {
                        por_prep.push((l.preparacion_id, BTreeSet::new()));
                        por_prep.len() - 1
                    });
                    por_prep[p].1.insert(e.id);
                }
            }

            let mut preparaciones: Vec<PreparacionAfectada> = Vec::new();
            for (prep_id, ids) in por_prep {
                let Some(p) = prep_por_id.get(&prep_id) else {
                    avisos.push(format!(
                        "Hay líneas de la preparación {prep_id} que usan un envase afectado, pero la preparación no consta: revisar."
                    ));
                    continue;
                };
                let fecha_entrega = entrega_por_prep.get(&prep_id).copied();
                let hay_entrega = fecha_entrega.is_some();
                let entregado = hay_entrega || p.estado == "entregado";
                if hay_entrega && p.estado != "entregado" {
                    avisos.push(format!(
                        "La preparación {prep_id} tiene una entrega registrada pero su estado es «{}»: se trata como ENTREGADA. Revisar.",
                        p.estado
                    ));
                }
                if !hay_entrega && p.estado == "entregado" {
                    avisos.push(format!(
                        "La preparación {prep_id} figura «entregado» sin registro de entrega: se trata como entregada. Revisar."
                    ));
                }
                let actuacion = if entregado {
                    Some(Actuacion::AvisarPacienteEntregado)
                } else if p.estado == "anulado" {
                    None
                } else {
                    Some(Actuacion::RehacerBlisterNoEntregado)
                };
                preparaciones.push(PreparacionAfectada {
                    preparacion_id: prep_id,
                    paciente_id: p.paciente_id,
                    estado: p.estado.clone(),
                    entregado,
                    entregado_en: fecha_entrega.map(str::to_string),
                    envase_ids: ids.into_iter().collect(),
                    actuacion,
                });
            }
            preparaciones.sort_by_key(|p| p.preparacion_id);

            let mut envases_aparte: Vec<EnvaseAparte> = Vec::new();
            for e in &envases {
                if e.aparte != Some(true) {
                    continue;
                }
                let Some(paciente_id) = e.paciente_id else {
                    avisos.push(format!(
                        "La caja {} (lote {}) es de medicación «aparte» y no consta de qué paciente es: revisar a mano.",
                        e.id, e.lote
                    ));
                    continue;
                };
                envases_aparte.push(EnvaseAparte { envase_id: e.id, paciente_id, estado: e.estado });
            }
            let mut a_avisar: HashSet<i64> = HashSet::new();
            for x in &preparaciones {
                if x.actuacion == Some(Actuacion::AvisarPacienteEntregado) {
                    a_avisar.insert(x.paciente_id);
                }
            }
            for x in &envases_aparte {
                a_avisar.insert(x.paciente_id);
            }
            let mut pacientes_a_avisar: Vec<i64> = a_avisar.into_iter().collect();
            pacientes_a_avisar.sort_unstable();
            TrazabilidadAlerta {
                alerta: alerta.clone(),
                envases: envases.into_iter().cloned().collect(),
                envases_a_retirar,
                preparaciones,
                pacientes_a_avisar,
                envases_aparte,
                sin_cajas_en_sistema,
                avisos,
            }
        })
        .collect()
}
