//! Port del antiguo `src/servicios/preparacion/carga.ts`: carga de la base y evaluación de una preparación.
//!
//! Lee del paciente todo lo que necesita el dominio, llama a `evaluar_preparacion` y completa el resultado con lo
//! que la interfaz necesita para pintar (leyenda y alvéolos). Aquí NO se escribe nada.

use std::collections::{HashMap, HashSet};

use rusqlite::params_from_iter;
use serde_json::{json, Value};
use spd_dominio::alergias_atc::{AlergiaGrupoAtc, MedicamentoAtc};
use spd_dominio::alertas_calidad::{envases_afectados, AlertaCalidad};
use spd_dominio::caducidad_spd::{puede_validar, ResultadoCaducidad, Rol};
use spd_dominio::calendario_pauta::pauta_vigente_en;
use spd_dominio::cambios_blister::{
    DatosEquivalencia, OmisionPreparacion, Omitido, PrincipioDosis, SustitucionAplicada,
    SustitucionPreparacion,
};
use spd_dominio::descripcion_fisica::{analizar_descripcion, resumen_descripcion};
use spd_dominio::disposicion_blister::{construir_mapas, MapaBlister};
use spd_dominio::documentos::{
    estado_consentimientos, ConsentimientoFirmado, EstadoConsentimientos,
    OpcionesEstadoConsentimientos, OrigenDocumento, PlantillaVigente, REQUERIDOS_PARA_VALIDAR_SPD,
};
use spd_dominio::etiquetas::formatear_unidades;
use spd_dominio::indicaciones::{
    fin_de_pauta, posologia_con_vigencia, textos_con_fechas, tramos_de_pauta,
};
use spd_dominio::js::{numero_js, trim_js};
use spd_dominio::preparacion::{
    evaluar_preparacion, texto_periodo_solapado, Aparte, Aviso, Bloqueo, CodigoAviso,
    CodigoBloqueo, EntradaPreparacion, LineaReparto, MedicamentoPreparacion, ResultadoPreparacion,
    TomaPreparacion, TratamientoPreparacion,
};
use spd_dominio::tipos::{DosisMomento, Envase, EstadoEnvase, MomentoToma, PatronPauta, Pauta};
use unicode_normalization::UnicodeNormalization;

use super::util::*;
use crate::bd::Bd;
use crate::contexto::Contexto;
use crate::contrato::{
    AlveoloDto, ContenidoAlveolo, ElementoLeyenda, EvaluacionPreparacion, PacienteDeEvaluacion,
};
use crate::error::ResultadoSpd;

// ───────────────────────── tipos internos ─────────────────────────

#[derive(Debug, Clone)]
pub struct InfoTrat {
    pub id: i64,
    /// «Metformina 850 mg»: principio activo + dosis.
    pub nombre: String,
    pub principio_activo: String,
    pub emblistable: bool,
    pub nota: Option<String>,
    pub motivo_no_emblistable: Option<String>,
    pub cn_preferente: Option<String>,
    pub versiones: Vec<Pauta>,
    /// Id de la versión de pauta de cada `versiones[i]`.
    pub version_ids: Vec<i64>,
    /// «Instrucciones para la toma» de cada `versiones[i]`.
    pub instrucciones: Vec<Option<String>>,
}

impl InfoTrat {
    /// No entra en el reparto pase lo que pase: va aparte, o todas sus pautas son «si precisa».
    fn va_fuera(&self) -> bool {
        !self.emblistable
            || (!self.versiones.is_empty()
                && self
                    .versiones
                    .iter()
                    .all(|v| v.patron == PatronPauta::SiPrecisa))
    }
}

#[derive(Debug, Clone)]
pub struct InfoEnvase {
    pub id: i64,
    pub cn: String,
    pub medicamento: String,
    pub lote: String,
    pub caducidad: String,
    /// Descripción física CONFIRMADA (resumida); `None` si no hay una confirmada.
    pub descripcion: Option<String>,
}

#[derive(Debug, Clone)]
pub struct Aux {
    pub paciente: R,
    pub farmacia: Option<R>,
    pub momentos: Vec<MomentoToma>,
    /// En orden de inserción (el `Map` del TS).
    pub trats: Vec<InfoTrat>,
    pub envases: Vec<InfoEnvase>,
    /// Texto «aparte» de cada tratamiento no emblistable.
    pub aparte_textos: HashMap<i64, String>,
    pub ajustes: AjustesPrep,
    pub entrada: Option<EntradaPreparacion>,
}

impl Aux {
    pub fn trat(&self, id: i64) -> Option<&InfoTrat> {
        self.trats.iter().find(|t| t.id == id)
    }
    pub fn envase(&self, id: i64) -> Option<&InfoEnvase> {
        self.envases.iter().find(|e| e.id == id)
    }
}

/// Resultado de la carga: el resultado del dominio (ya con los bloqueos y avisos de la base), la evaluación para la
/// interfaz y los datos auxiliares.
#[derive(Debug, Clone)]
pub struct Cargado {
    pub res: ResultadoPreparacion,
    pub leyenda: Vec<ElementoLeyenda>,
    pub alveolos: Vec<AlveoloDto>,
    pub paciente: PacienteDeEvaluacion,
    pub aux: Aux,
}

impl Cargado {
    /// `EvaluacionPreparacion`: `{...res, lineasReparto (con su CN), paciente, leyenda, alveolos}`.
    pub fn evaluacion(&self) -> EvaluacionPreparacion {
        let mut mapa = match serde_json::to_value(&self.res) {
            Ok(Value::Object(m)) => m,
            _ => serde_json::Map::new(),
        };
        let lineas: Vec<Value> = self
            .res
            .lineas_reparto
            .iter()
            .map(|l| {
                let mut v = serde_json::to_value(l).unwrap_or(Value::Null);
                if let (Value::Object(o), Some(e)) = (&mut v, self.aux.envase(l.envase_id)) {
                    o.insert("cn".into(), Value::String(e.cn.clone()));
                }
                v
            })
            .collect();
        mapa.insert("lineasReparto".into(), Value::Array(lineas));
        // Lo que va aparte, con el texto que saldrá en la etiqueta y en la hoja: se revisa antes de imprimirlo.
        if let Some(Value::Array(aparte)) = mapa.get_mut("aparte") {
            for (v, a) in aparte.iter_mut().zip(&self.res.aparte) {
                if let (Value::Object(o), Some(t)) =
                    (v, self.aux.aparte_textos.get(&a.tratamiento_id))
                {
                    o.insert("texto".into(), Value::String(t.clone()));
                }
            }
        }
        // Llenado por medicamento: las celdas de cada medicamento con su lote. Sólo si el reparto se puede ubicar
        // entero en el mapa; si no, la interfaz se queda con el llenado alvéolo a alvéolo.
        if !self.res.lineas_reparto.is_empty() {
            let cn_de = |id: i64| self.aux.envase(id).map(|e| e.cn.clone());
            if let Ok(pasos) = spd_dominio::llenado::pasos_por_medicamento(&self.res, &cn_de) {
                if let Ok(v) = serde_json::to_value(pasos) {
                    mapa.insert("pasosLlenado".into(), v);
                }
            }
            // Con qué reparto se marca: se manda al guardar el llenado, para no mezclarlo con otro.
            if let Ok(t) = super::llenado::tareas(self) {
                mapa.insert(
                    "huellaReparto".into(),
                    Value::String(spd_dominio::llenado_guardado::huella_reparto(&t)),
                );
            }
            // Prerrevisión: total de unidades de cada alvéolo (todos los medicamentos).
            if let Ok(t) = spd_dominio::llenado::totales_por_alveolo(&self.res) {
                if let Ok(v) = serde_json::to_value(t) {
                    mapa.insert("totalesAlveolo".into(), v);
                }
            }
        }
        EvaluacionPreparacion {
            resultado: mapa,
            paciente: self.paciente.clone(),
            leyenda: self.leyenda.clone(),
            alveolos: self.alveolos.clone(),
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct OpcionesCarga {
    pub paciente_id: f64,
    pub desde: String,
    pub dias: f64,
    pub fecha_preparacion: String,
    pub dias_validez: Option<f64>,
    pub justificacion: Option<String>,
    pub rol: Option<Rol>,
    /// Si se indica, SÓLO se consideran estas cajas (validación: las que se usaron al preparar).
    pub solo_envases: Option<HashSet<i64>>,
    /// El usuario pide dar por revisadas las posibles alergias. Sólo vale si su rol puede validar.
    pub confirmar_alergias: bool,
    /// Preparación que se está re-evaluando: no cuenta como «solapada» consigo misma.
    pub excluir_preparacion_id: Option<i64>,
    /// Medicamentos omitidos o sustituidos en este blíster.
    pub cambios: CambiosCarga,
}

/// Una sustitución tal como se pide (o se guardó): el servicio completa los datos del catálogo.
#[derive(Debug, Clone, Default)]
pub struct SustitucionPedida {
    pub tratamiento_id: i64,
    pub cn_sustituto: String,
    pub motivo: String,
    pub descripcion_confirmada: bool,
    /// Rol de quien la autoriza (el de la sesión si aún no se ha guardado; el guardado si ya lo está).
    pub rol_autoriza: Option<Rol>,
}

/// Omisiones y sustituciones de un blíster.
#[derive(Debug, Clone, Default)]
pub struct CambiosCarga {
    pub omisiones: Vec<OmisionPreparacion>,
    pub sustituciones: Vec<SustitucionPedida>,
    /// El farmacéutico que valida acepta las omisiones.
    pub omisiones_aceptadas: bool,
}

impl CambiosCarga {
    pub fn vacio(&self) -> bool {
        self.omisiones.is_empty() && self.sustituciones.is_empty()
    }
}

fn texto_valor(v: &Value) -> Option<String> {
    match v {
        Value::String(x) if !trim_js(x).is_empty() => Some(trim_js(x).to_string()),
        Value::Number(n) => n.as_f64().map(numero_js),
        _ => None,
    }
}

/// Principios activos con su dosis tal como están en el catálogo (`[{nombre, cantidad, unidad}]`). `None` si no hay
/// o no tienen esa forma: entonces la equivalencia no se puede comprobar.
pub fn principios_de(raw: Option<&str>) -> Option<Vec<PrincipioDosis>> {
    let v: Value = serde_json::from_str(raw?).ok()?;
    let lista = v.as_array()?;
    let out: Vec<PrincipioDosis> = lista
        .iter()
        .filter_map(|p| {
            let nombre = texto_valor(p.get("nombre")?)?;
            Some(PrincipioDosis {
                nombre,
                cantidad: p.get("cantidad").and_then(texto_valor),
                unidad: p.get("unidad").and_then(texto_valor),
            })
        })
        .collect();
    (!out.is_empty() && out.len() == lista.len()).then_some(out)
}

/// Datos del catálogo para comparar equivalencias. Un CN que no está en el catálogo sale sin datos (no comprobable).
pub fn datos_equivalencia(bd: &Bd, cn: &str) -> ResultadoSpd<DatosEquivalencia> {
    let m = una(
        bd,
        "SELECT cn, nombre, principios_activos, forma_simplificada, forma_farmaceutica, descripcion_estado, descripcion_fisica, marcas_grabado FROM medicamento WHERE cn = ?",
        [cn],
    )?;
    Ok(match m {
        None => DatosEquivalencia {
            cn: cn.to_string(),
            nombre: if cn.is_empty() {
                "(sin medicamento de referencia)".to_string()
            } else {
                format!("CN {cn}")
            },
            ..Default::default()
        },
        Some(m) => DatosEquivalencia {
            cn: cn.to_string(),
            nombre: js_texto(campo(&m, "nombre")),
            principios: principios_de(campo(&m, "principios_activos").as_str()),
            forma: texto_no_vacio(campo(&m, "forma_simplificada"))
                .or_else(|| texto_no_vacio(campo(&m, "forma_farmaceutica")))
                .map(str::to_string),
            descripcion: descripcion_confirmada(Some(&m)),
        },
    })
}

/// CN de referencia de un tratamiento para comparar un sustituto: el CN preferente o, si no hay, el de la última
/// caja usada en un blíster no anulado. `None` si no hay ninguno (entonces no se puede comprobar).
pub fn cn_referencia(
    bd: &Bd,
    tratamiento_id: i64,
    cn_preferente: Option<&str>,
) -> ResultadoSpd<Option<String>> {
    if let Some(c) = cn_preferente.filter(|c| !c.is_empty()) {
        return Ok(Some(c.to_string()));
    }
    Ok(una(
        bd,
        "SELECT e.cn FROM preparacion_linea l JOIN envase e ON e.id = l.envase_id JOIN preparacion p ON p.id = l.preparacion_id
          WHERE l.tratamiento_id = ? AND p.estado <> 'anulado' ORDER BY p.id DESC, l.id DESC LIMIT 1",
        [tratamiento_id],
    )?
    .map(|r| js_texto(campo(&r, "cn"))))
}

/// Omisiones y sustituciones guardadas de un blíster.
pub fn cambios_guardados(bd: &Bd, preparacion_id: i64) -> ResultadoSpd<CambiosCarga> {
    let omisiones = todas(
        bd,
        "SELECT tratamiento_id, motivo FROM preparacion_omision WHERE preparacion_id = ? ORDER BY id",
        [preparacion_id],
    )?
    .iter()
    .map(|r| OmisionPreparacion {
        tratamiento_id: js_num(campo(r, "tratamiento_id")) as i64,
        motivo: js_texto(campo(r, "motivo")),
    })
    .collect();
    let sustituciones = todas(
        bd,
        "SELECT tratamiento_id, cn_sustituto, motivo, descripcion_confirmada, rol_autoriza FROM preparacion_sustitucion WHERE preparacion_id = ? ORDER BY id",
        [preparacion_id],
    )?
    .iter()
    .map(|r| SustitucionPedida {
        tratamiento_id: js_num(campo(r, "tratamiento_id")) as i64,
        cn_sustituto: js_texto(campo(r, "cn_sustituto")),
        motivo: js_texto(campo(r, "motivo")),
        descripcion_confirmada: js_num(campo(r, "descripcion_confirmada")) == 1.0,
        rol_autoriza: serde_json::from_value(campo(r, "rol_autoriza").clone()).ok(),
    })
    .collect();
    Ok(CambiosCarga {
        omisiones,
        sustituciones,
        omisiones_aceptadas: false,
    })
}

// ───────────────────────── descripción y leyenda ─────────────────────────

/// Descripción física CONFIRMADA resumida para la etiqueta; `None` si no hay una confirmada.
pub fn descripcion_confirmada(m: Option<&R>) -> Option<String> {
    let m = m?;
    if campo(m, "descripcion_estado").as_str() != Some("confirmada") {
        return None;
    }
    let bruto = campo(m, "descripcion_fisica")
        .as_str()
        .map(trim_js)
        .unwrap_or("");
    if bruto.is_empty() {
        return None;
    }
    let mut base = resumen_descripcion(Some(&analizar_descripcion(Some(bruto))));
    if base.is_empty() {
        base = bruto.to_string();
    }
    let marcas = campo(m, "marcas_grabado")
        .as_str()
        .map(trim_js)
        .unwrap_or("");
    if !marcas.is_empty() && !base.contains(marcas) {
        base.push_str(&format!(" (grabado: {marcas})"));
    }
    Some(base)
}

fn quitar_tildes(s: &str) -> String {
    s.nfd()
        .filter(|c| !('\u{0300}'..='\u{036f}').contains(c))
        .collect()
}

/// 3-4 letras del principio activo, distinta de las ya usadas.
pub fn abreviar(principio_activo: &str, usadas: &mut HashSet<String>) -> String {
    let mayus: String = quitar_tildes(principio_activo)
        .to_uppercase()
        .chars()
        .map(|c| {
            if c.is_ascii_uppercase() || c == ' ' {
                c
            } else {
                ' '
            }
        })
        .collect();
    let primera = mayus.split_whitespace().next().unwrap_or("").to_string();
    let letras = if primera.is_empty() {
        "MED".to_string()
    } else {
        primera
    };
    for n in [4usize, 3] {
        let c: String = letras.chars().take(n).collect();
        if c.len() >= 3.min(letras.len()) && !usadas.contains(&c) {
            usadas.insert(c.clone());
            return c;
        }
    }
    let raiz: String = letras.chars().take(3).collect();
    let mut k = 2;
    loop {
        let c = format!("{raiz}{k}");
        if !usadas.contains(&c) {
            usadas.insert(c.clone());
            return c;
        }
        k += 1;
    }
}

pub struct ItemLeyenda {
    pub tratamiento_id: i64,
    pub cn: Option<String>,
    pub nombre: String,
    pub principio_activo: String,
    pub descripcion: Option<String>,
    /// Motivo, si el medicamento está omitido en este blíster.
    pub omitido: Option<String>,
    /// «Nombre (CN …)» del medicamento al que sustituye, si lo hay.
    pub sustituye_a: Option<String>,
    /// Instrucciones para la toma en los días de este blíster.
    pub instrucciones: Vec<String>,
    /// Nota del farmacéutico (interna).
    pub nota: Option<String>,
}

/// A…Z, luego AA, AB…
fn letra_de(i: usize) -> String {
    let mut s = String::new();
    let mut n = i as i64;
    loop {
        s.insert(0, char::from(b'A' + (n % 26) as u8));
        n = n / 26 - 1;
        if n < 0 {
            break;
        }
    }
    s
}

/// Leyenda en orden estable (por id de tratamiento): letra A, B, C… y color --med-1…--med-8.
pub fn construir_leyenda(mut items: Vec<ItemLeyenda>) -> Vec<ElementoLeyenda> {
    items.sort_by_key(|i| i.tratamiento_id);
    let mut usadas = HashSet::new();
    items
        .into_iter()
        .enumerate()
        .map(|(i, it)| ElementoLeyenda {
            tratamiento_id: it.tratamiento_id,
            cn: it.cn,
            nombre: it.nombre,
            abreviatura: abreviar(&it.principio_activo, &mut usadas),
            color: format!("var(--med-{})", (i % 8) + 1),
            letra: letra_de(i),
            descripcion: it.descripcion.filter(|d| !d.is_empty()),
            omitido: it.omitido,
            sustituye_a: it.sustituye_a,
            instrucciones: it.instrucciones,
            nota: it.nota,
        })
        .collect()
}

// ───────────────────────── alvéolos ─────────────────────────

pub fn construir_alveolos(
    mapas: &[MapaBlister],
    tomas: &[TomaPreparacion],
    lineas: &[LineaReparto],
) -> Vec<AlveoloDto> {
    let mut out = Vec::new();
    for mapa in mapas {
        for c in &mapa.celdas {
            let mut contenido = Vec::new();
            if let Some(fecha) = &c.fecha {
                for t in tomas
                    .iter()
                    .filter(|t| &t.fecha == fecha && t.momento_id == c.momento_id)
                {
                    let mut asignado = 0.0;
                    for l in lineas {
                        if l.tratamiento_id == t.tratamiento_id
                            && &l.fecha == fecha
                            && l.momento_id == c.momento_id
                        {
                            contenido.push(ContenidoAlveolo {
                                tratamiento_id: t.tratamiento_id,
                                unidades: l.unidades,
                                envase_id: Some(l.envase_id),
                                lote: Some(l.lote.clone()),
                            });
                            asignado += a_cuartos(l.unidades);
                        }
                    }
                    let resto = a_cuartos(t.unidades) - asignado;
                    // Unidades que la pauta pide y ninguna caja cubre: se enseñan SIN caja (no se inventa un lote).
                    if resto > 0.0 {
                        contenido.push(ContenidoAlveolo {
                            tratamiento_id: t.tratamiento_id,
                            unidades: resto / 4.0,
                            envase_id: None,
                            lote: None,
                        });
                    }
                }
            }
            out.push(AlveoloDto {
                mapa: mapa.indice as i64,
                fila: c.fila as i64,
                columna: c.columna as i64,
                fecha: c.fecha.clone(),
                momento_id: c.momento_id,
                contenido,
            });
        }
    }
    out
}

// ───────────────────────── consentimientos ─────────────────────────

#[derive(Debug, Clone)]
pub struct FirmadoFila {
    pub id: i64,
    pub codigo: String,
    pub version: f64,
    pub firmado_en: String,
    pub firmante: String,
    pub revocado_en: Option<String>,
    pub origen: OrigenDocumento,
    pub motivo_gestion: Option<String>,
    pub registrado_por: Option<String>,
}

pub fn consentimientos_de(
    bd: &Bd,
    paciente_id: f64,
) -> ResultadoSpd<(EstadoConsentimientos, Vec<FirmadoFila>)> {
    let filas = todas(
        bd,
        "SELECT d.id, p.codigo, p.version, d.firmado_en, d.firmante, d.revocado_en, d.origen, d.motivo_gestion, u.nombre AS registrado_por
           FROM documento_firmado d JOIN plantilla_documento p ON p.id = d.plantilla_id LEFT JOIN usuario u ON u.id = d.registrado_por
          WHERE d.paciente_id = ? ORDER BY d.id",
        [paciente_id],
    )?;
    let firmados: Vec<FirmadoFila> = filas
        .iter()
        .map(|f| FirmadoFila {
            id: js_num(campo(f, "id")) as i64,
            codigo: js_texto(campo(f, "codigo")),
            version: js_num(campo(f, "version")),
            firmado_en: js_texto(campo(f, "firmado_en")),
            firmante: js_texto(campo(f, "firmante")),
            revocado_en: opt_texto(campo(f, "revocado_en")),
            origen: if campo(f, "origen").as_str() == Some("gestionado_sin_firma") {
                OrigenDocumento::GestionadoSinFirma
            } else {
                OrigenDocumento::Firma
            },
            motivo_gestion: opt_texto(campo(f, "motivo_gestion")),
            registrado_por: opt_texto(campo(f, "registrado_por")),
        })
        .collect();
    let vigentes: Vec<PlantillaVigente> = todas(
        bd,
        "SELECT codigo, version FROM plantilla_documento WHERE vigente = 1",
        [],
    )?
    .iter()
    .map(|v| PlantillaVigente {
        codigo: js_texto(campo(v, "codigo")),
        version: js_num(campo(v, "version")),
    })
    .collect();
    let lista: Vec<ConsentimientoFirmado> = firmados
        .iter()
        .map(|f| ConsentimientoFirmado {
            codigo: f.codigo.clone(),
            version: f.version,
            revocado_en: f.revocado_en.clone(),
            origen: Some(f.origen),
        })
        .collect();
    let requeridos: Vec<String> = REQUERIDOS_PARA_VALIDAR_SPD
        .iter()
        .map(|s| s.to_string())
        .collect();
    let estado = estado_consentimientos(
        &lista,
        &vigentes,
        &requeridos,
        &OpcionesEstadoConsentimientos {
            exigir: Some(exigir_consentimientos(bd)?),
        },
    );
    Ok((estado, firmados))
}

// ───────────────────────── texto de la pauta (para «aparte») ─────────────────────────

const DIAS_SEMANA: [&str; 7] = [
    "lunes",
    "martes",
    "miércoles",
    "jueves",
    "viernes",
    "sábado",
    "domingo",
];

fn numero_o_undefined(x: Option<f64>) -> String {
    x.map_or_else(|| "undefined".to_string(), numero_js)
}

pub fn texto_pauta(p: &Pauta, nombre_momento: &dyn Fn(i64) -> String) -> String {
    let dosis = p
        .dosis
        .iter()
        .map(|d| {
            format!(
                "{} {}",
                formatear_unidades(d.unidades),
                nombre_momento(d.momento_id).to_lowercase()
            )
        })
        .collect::<Vec<_>>()
        .join(" + ");
    let patron = match p.patron {
        PatronPauta::Diario => "a diario".to_string(),
        PatronPauta::DiasSemana => format!(
            "los {}",
            p.dias_semana
                .as_deref()
                .unwrap_or(&[])
                .iter()
                .map(|d| {
                    let i = *d - 1.0;
                    if i.fract() == 0.0 && (0.0..7.0).contains(&i) {
                        DIAS_SEMANA[i as usize].to_string()
                    } else {
                        numero_js(*d)
                    }
                })
                .collect::<Vec<_>>()
                .join(", ")
        ),
        PatronPauta::CadaNDias => format!("cada {} días", numero_o_undefined(p.cada_n_dias)),
        PatronPauta::Ciclo => format!(
            "ciclo: {} días con toma y {} de descanso",
            numero_o_undefined(p.ciclo_on),
            numero_o_undefined(p.ciclo_off)
        ),
        PatronPauta::SiPrecisa => "si precisa".to_string(),
    };
    if dosis.is_empty() {
        patron
    } else {
        format!("{dosis}, {patron}")
    }
}

/// Cómo se toma lo que va aparte en los días `desde`…`hasta`: la pauta que manda cada día, con sus fechas, y las
/// instrucciones tal como se escribieron. `None` si no hay ninguna pauta para esos días.
/// `a_demanda`: va en el blíster, pero su pauta es «si precisa»: sólo se dicen esos tramos.
fn posologia_aparte(
    t: &InfoTrat,
    a_demanda: bool,
    desde: &str,
    hasta: &str,
    nombre_momento: &dyn Fn(i64) -> String,
) -> ResultadoSpd<Option<String>> {
    let mut tramos = tramos_de_pauta(&t.versiones, desde, hasta).map_err(interno)?;
    if a_demanda {
        tramos.retain(|x| t.versiones[x.indice].patron == PatronPauta::SiPrecisa);
    }
    let Some(ultimo) = tramos.last().map(|x| x.indice) else {
        return Ok(None);
    };
    let instrucciones = |i: usize| t.instrucciones.get(i).and_then(|x| x.as_deref());
    let iguales = tramos
        .iter()
        .all(|x| instrucciones(x.indice) == instrucciones(ultimo));
    let textos: Vec<String> = tramos
        .iter()
        .map(|x| {
            let pauta = texto_pauta(&t.versiones[x.indice], nombre_momento);
            match instrucciones(x.indice) {
                Some(i) if !iguales => format!("{pauta}. {i}"),
                _ => pauta,
            }
        })
        .collect();
    // Sólo se dice «hasta el…» si detrás no viene otra pauta: si viene, la siguiente hoja la dirá.
    let fin = fin_de_pauta(&t.versiones, desde)
        .map_err(interno)?
        .map(|f| f.hasta)
        .filter(|f| t.versiones[ultimo].vigente_hasta.as_deref() == Some(f.as_str()));
    let mut texto = posologia_con_vigencia(&tramos, &textos, desde, hasta, fin.as_deref());
    if let Some(i) = instrucciones(ultimo).filter(|_| iguales) {
        texto = format!("{texto} — {i}");
    }
    Ok(Some(texto))
}

/// Instrucciones de cada tratamiento en los días que tiene tomas en este blíster (de `(fecha, instrucciones)`).
fn instrucciones_por_dia(mut dias: Vec<(String, Option<String>)>) -> Vec<String> {
    dias.sort_by(|a, b| a.0.cmp(&b.0)); // estable: fechas ISO
    textos_con_fechas(&dias)
}

// ───────────────────────── carga + evaluación ─────────────────────────

pub(super) fn nombre_de(t: &R) -> String {
    ["principio_activo", "dosis_texto"]
        .iter()
        .filter_map(|k| texto_no_vacio(campo(t, k)))
        .collect::<Vec<_>>()
        .join(" ")
}

fn patron_de(v: &Value) -> ResultadoSpd<PatronPauta> {
    serde_json::from_value(v.clone())
        .map_err(|_| interno(format!("Patrón de pauta desconocido: {}", js_texto(v))))
}

fn pauta_de_fila(bd: &Bd, v: &R) -> ResultadoSpd<Pauta> {
    let dosis = todas(
        bd,
        "SELECT momento_id, unidades FROM pauta_dosis WHERE pauta_version_id = ? ORDER BY momento_id",
        [js_num(campo(v, "id"))],
    )?;
    let patron = patron_de(campo(v, "patron"))?;
    let mut p = Pauta {
        vigente_desde: js_texto(campo(v, "vigente_desde")),
        vigente_hasta: opt_texto(campo(v, "vigente_hasta")),
        patron,
        dias_semana: None,
        cada_n_dias: None,
        ciclo_on: None,
        ciclo_off: None,
        fecha_ancla: None,
        dosis: dosis
            .iter()
            .map(|d| DosisMomento {
                momento_id: js_num(campo(d, "momento_id")) as i64,
                unidades: js_num(campo(d, "unidades")),
            })
            .collect(),
    };
    if patron == PatronPauta::DiasSemana {
        p.dias_semana = Some(
            js_texto_o_vacio(campo(v, "dias_semana"))
                .split(',')
                .map(|s| numero_de_texto(trim_js(s)))
                .collect(),
        );
    }
    if !campo(v, "cada_n_dias").is_null() {
        p.cada_n_dias = Some(js_num(campo(v, "cada_n_dias")));
    }
    if !campo(v, "ciclo_on").is_null() {
        p.ciclo_on = Some(js_num(campo(v, "ciclo_on")));
    }
    if !campo(v, "ciclo_off").is_null() {
        p.ciclo_off = Some(js_num(campo(v, "ciclo_off")));
    }
    if !campo(v, "fecha_ancla").is_null() {
        p.fecha_ancla = Some(js_texto(campo(v, "fecha_ancla")));
    } else if matches!(patron, PatronPauta::CadaNDias | PatronPauta::Ciclo) {
        // legado: su fase efectiva siempre fue vigente_desde
        p.fecha_ancla = Some(p.vigente_desde.clone());
    }
    Ok(p)
}

pub fn leer_momentos(bd: &Bd, solo_activos: bool) -> ResultadoSpd<Vec<MomentoToma>> {
    let sql = format!(
        "SELECT id, nombre, orden, hora FROM momento_toma {} ORDER BY orden, id",
        if solo_activos { "WHERE activo = 1" } else { "" }
    );
    Ok(todas(bd, &sql, [])?
        .iter()
        .map(|m| MomentoToma {
            id: js_num(campo(m, "id")) as i64,
            nombre: js_texto(campo(m, "nombre")),
            orden: js_num(campo(m, "orden")),
            hora: if veraz(campo(m, "hora")) {
                Some(js_texto(campo(m, "hora")))
            } else {
                None
            },
        })
        .collect())
}

pub fn leer_alertas(bd: &Bd) -> ResultadoSpd<Vec<AlertaCalidad>> {
    let si = |a: &R, k: &str| {
        if veraz(campo(a, k)) {
            Some(js_texto(campo(a, k)))
        } else {
            None
        }
    };
    Ok(todas(
        bd,
        "SELECT referencia, cn, lote, fecha, descripcion FROM alerta_calidad ORDER BY id",
        [],
    )?
    .iter()
    .map(|a| AlertaCalidad {
        referencia: js_texto(campo(a, "referencia")),
        cn: si(a, "cn"),
        lote: si(a, "lote"),
        fecha: si(a, "fecha"),
        descripcion: si(a, "descripcion"),
    })
    .collect())
}

fn estado_envase(v: &Value) -> ResultadoSpd<EstadoEnvase> {
    serde_json::from_value(v.clone())
        .map_err(|_| interno(format!("Estado de caja desconocido: {}", js_texto(v))))
}

/// Fila de envase (con su medicamento) → `Envase` del dominio e `InfoEnvase`.
pub fn envase_de_fila(e: &R) -> ResultadoSpd<(Envase, InfoEnvase)> {
    let id = js_num(campo(e, "id")) as i64;
    let dom = Envase {
        id,
        tratamiento_id: js_num(campo(e, "tratamiento_id")) as i64,
        cn: js_texto(campo(e, "cn")),
        lote: js_texto(campo(e, "lote")),
        caducidad: js_texto(campo(e, "caducidad")),
        numero_serie: if veraz(campo(e, "numero_serie")) {
            Some(js_texto(campo(e, "numero_serie")))
        } else {
            None
        },
        unidades_restantes: js_num(campo(e, "unidades_restantes")),
        estado: estado_envase(campo(e, "estado"))?,
        paciente_id: None,
        aparte: None,
    };
    let info = InfoEnvase {
        id,
        cn: js_texto(campo(e, "cn")),
        medicamento: js_texto_o_vacio(campo(e, "med_nombre")),
        lote: js_texto_o_vacio(campo(e, "lote")),
        caducidad: js_texto_o_vacio(campo(e, "caducidad")),
        descripcion: descripcion_confirmada(Some(e)),
    };
    Ok((dom, info))
}

pub const SQL_ENVASE_CON_MED: &str = "SELECT e.*, m.nombre AS med_nombre, m.descripcion_estado, m.descripcion_fisica, m.marcas_grabado
     FROM envase e JOIN medicamento m ON m.cn = e.cn";

fn anadir_bloqueo(res: &mut ResultadoPreparacion, codigo: CodigoBloqueo, texto: String) {
    res.bloqueos.push(Bloqueo { codigo, texto });
    res.validable = false;
}

/// Evalúa con los datos ACTUALES de la base. No escribe nada.
pub fn cargar_evaluacion(ctx: &dyn Contexto, o: &OpcionesCarga) -> ResultadoSpd<Cargado> {
    let bd = bd(ctx)?;
    let paciente = una(bd, "SELECT * FROM paciente WHERE id = ?", [o.paciente_id])?
        .ok_or_else(|| no_encontrado("El paciente no existe."))?;
    let farmacia = una(bd, "SELECT * FROM farmacia WHERE id = 1", [])?;
    let mut ajustes = leer_ajustes_prep(bd)?;
    if let Some(id) = o.excluir_preparacion_id {
        // Una preparación ya empezada se reparte con la disposición con la que se creó (o la que se usaba entonces).
        ajustes.disposicion =
            super::tarjeta::disposicion_guardada(bd, id)?.unwrap_or(ajustes.disposicion_legada);
    }
    let momentos = leer_momentos(bd, true)?;
    let nombre_momento = |id: i64| {
        momentos
            .iter()
            .find(|m| m.id == id)
            .map_or_else(|| format!("momento {id}"), |m| m.nombre.clone())
    };

    // Tratamientos activos con TODAS las versiones de su pauta.
    let mut trats: Vec<InfoTrat> = Vec::new();
    for t in todas(
        bd,
        "SELECT * FROM tratamiento WHERE paciente_id = ? AND finalizado_en IS NULL ORDER BY id",
        [o.paciente_id],
    )? {
        let tid = js_num(campo(&t, "id")) as i64;
        let mut versiones = Vec::new();
        let mut version_ids = Vec::new();
        let mut instrucciones = Vec::new();
        for v in todas(
            bd,
            "SELECT * FROM pauta_version WHERE tratamiento_id = ? ORDER BY version",
            [tid],
        )? {
            versiones.push(pauta_de_fila(bd, &v)?);
            version_ids.push(js_num(campo(&v, "id")) as i64);
            instrucciones
                .push(texto_no_vacio(campo(&v, "instrucciones")).map(|s| trim_js(s).to_string()));
        }
        trats.push(InfoTrat {
            id: tid,
            nombre: nombre_de(&t),
            principio_activo: js_texto_o_vacio(campo(&t, "principio_activo")),
            emblistable: js_num(campo(&t, "emblistable")) != 0.0,
            nota: texto_no_vacio(campo(&t, "nota_farmaceutico")).map(|s| trim_js(s).to_string()),
            motivo_no_emblistable: texto_no_vacio(campo(&t, "motivo_no_emblistable"))
                .map(|s| trim_js(s).to_string()),
            cn_preferente: opt_texto(campo(&t, "cn_preferente")),
            versiones,
            version_ids,
            instrucciones,
        });
    }

    // Cajas en uso del paciente, agrupadas por la línea que abastecen. Una caja sin línea no se usa.
    let mut envases_por_trat: HashMap<i64, Vec<Envase>> = HashMap::new();
    let mut envases: Vec<InfoEnvase> = Vec::new();
    let mut avisos_extra: Vec<Aviso> = Vec::new();
    let sql = format!(
        "{SQL_ENVASE_CON_MED} WHERE e.paciente_id = ? AND e.estado = 'en_uso' ORDER BY e.id"
    );
    for e in todas(bd, &sql, [o.paciente_id])? {
        let id = js_num(campo(&e, "id")) as i64;
        // Las cajas de lo que va aparte no están en el reparto, pero salen en la etiqueta y en la hoja: se miran
        // siempre (una alerta o una caducidad de última hora también cuenta al validar).
        let suelta = trats
            .iter()
            .any(|t| Some(t.id) == campo(&e, "tratamiento_id").as_i64() && t.va_fuera());
        if !suelta && o.solo_envases.as_ref().is_some_and(|s| !s.contains(&id)) {
            continue;
        }
        if campo(&e, "tratamiento_id").is_null() {
            avisos_extra.push(Aviso {
                codigo: CodigoAviso::RepartoAviso,
                texto: format!(
                    "La caja {id} ({}, lote {}) no está asignada a ningún tratamiento: no se usa.",
                    js_texto(campo(&e, "med_nombre")),
                    js_texto(campo(&e, "lote"))
                ),
            });
            continue;
        }
        let tid = js_num(campo(&e, "tratamiento_id")) as i64;
        if !trats.iter().any(|t| t.id == tid) {
            continue; // línea finalizada: no se usa
        }
        let (dom, info) = envase_de_fila(&e)?;
        envases_por_trat.entry(tid).or_default().push(dom);
        if let Some(i) = envases.iter().position(|x| x.id == id) {
            envases[i] = info;
        } else {
            envases.push(info);
        }
    }

    // Alergias por grupo ATC: cada tratamiento con los medicamentos (CN) que puede usar —sus cajas en uso y su CN
    // preferente— y el ATC CONFIRMADO de cada uno. Un ATC propuesto y sin confirmar no cuenta.
    let mut atc_por_cn: HashMap<String, MedicamentoAtc> = HashMap::new();
    let mut medicamentos_atc: HashMap<i64, Vec<MedicamentoAtc>> = HashMap::new();
    for t in &trats {
        let mut cns: Vec<String> = envases_por_trat
            .get(&t.id)
            .map(|v| v.iter().map(|e| e.cn.clone()).collect())
            .unwrap_or_default();
        if let Some(c) = t.cn_preferente.clone() {
            cns.push(c);
        }
        let mut lista: Vec<MedicamentoAtc> = Vec::new();
        for cn in cns {
            if lista.iter().any(|m| m.cn == cn) {
                continue;
            }
            if !atc_por_cn.contains_key(&cn) {
                let fila = una(
                    bd,
                    "SELECT nombre, atc, atc_estado FROM medicamento WHERE cn = ?",
                    [&cn],
                )?;
                let m = MedicamentoAtc {
                    cn: cn.clone(),
                    nombre: fila
                        .as_ref()
                        .map_or_else(|| format!("CN {cn}"), |f| js_texto(campo(f, "nombre"))),
                    atc_confirmado: fila
                        .as_ref()
                        .filter(|f| campo(f, "atc_estado").as_str() == Some("confirmada"))
                        .and_then(|f| {
                            campo(f, "atc")
                                .as_str()
                                .map(|a| a.split(',').map(|x| x.trim().to_string()).collect())
                        }),
                };
                atc_por_cn.insert(cn.clone(), m);
            }
            if let Some(m) = atc_por_cn.get(&cn) {
                lista.push(m.clone());
            }
        }
        medicamentos_atc.insert(t.id, lista);
    }

    let tratamientos: Vec<TratamientoPreparacion> = trats
        .iter()
        .map(|t| TratamientoPreparacion {
            tratamiento_id: t.id,
            nombre: if t.nombre.is_empty() {
                format!("tratamiento {}", t.id)
            } else {
                t.nombre.clone()
            },
            principio_activo: Some(t.principio_activo.clone()),
            emblistable: Some(t.emblistable),
            versiones: t.versiones.clone(),
            envases: envases_por_trat.get(&t.id).cloned().unwrap_or_default(),
            medicamentos_atc: Some(medicamentos_atc.get(&t.id).cloned().unwrap_or_default()),
            nota: t.nota.clone(),
        })
        .collect();
    // Regla 2: lo que llega al blíster se identifica por una descripción física CONFIRMADA.
    let mut medicamentos: Vec<MedicamentoPreparacion> = Vec::new();
    for e in &envases {
        if !medicamentos.iter().any(|m| m.cn == e.cn) {
            medicamentos.push(MedicamentoPreparacion {
                cn: e.cn.clone(),
                nombre: e.medicamento.clone(),
                descripcion_confirmada: e.descripcion.is_some(),
            });
        }
    }
    let alergias: Vec<String> = todas(
        bd,
        "SELECT descripcion FROM salud_dato WHERE paciente_id = ? AND tipo = 'alergia' AND vigente = 1 ORDER BY id",
        [o.paciente_id],
    )?
    .iter()
    .map(|a| js_texto(campo(a, "descripcion")))
    .collect();

    let alergias_grupo: Vec<AlergiaGrupoAtc> = todas(
        bd,
        "SELECT descripcion, atc_prefijo FROM salud_dato WHERE paciente_id = ? AND tipo = 'alergia' AND vigente = 1 AND atc_prefijo IS NOT NULL ORDER BY id",
        [o.paciente_id],
    )?
    .iter()
    .map(|a| AlergiaGrupoAtc {
        prefijo: js_texto(campo(a, "atc_prefijo")),
        descripcion: js_texto(campo(a, "descripcion")),
    })
    .collect();

    // Sustituciones: los datos de comparación salen del catálogo, nunca de lo que mande la pantalla.
    let mut sustituciones_dom: Vec<SustitucionPreparacion> = Vec::new();
    for s in &o.cambios.sustituciones {
        let pref = trats
            .iter()
            .find(|t| t.id == s.tratamiento_id)
            .and_then(|t| t.cn_preferente.clone());
        let cn_orig = cn_referencia(bd, s.tratamiento_id, pref.as_deref())?.unwrap_or_default();
        sustituciones_dom.push(SustitucionPreparacion {
            tratamiento_id: s.tratamiento_id,
            original: datos_equivalencia(bd, &cn_orig)?,
            sustituto: datos_equivalencia(bd, &s.cn_sustituto)?,
            motivo: s.motivo.clone(),
            rol_autoriza: s.rol_autoriza,
            descripcion_confirmada: s.descripcion_confirmada,
        });
    }
    let (consentimiento, _) = consentimientos_de(bd, o.paciente_id)?;
    let entrada = EntradaPreparacion {
        desde: o.desde.clone(),
        dias: o.dias,
        fecha_preparacion: o.fecha_preparacion.clone(),
        momentos: momentos.clone(),
        tratamientos,
        dias_validez: Some(o.dias_validez.unwrap_or(ajustes.dias_validez_spd)),
        validez_extendida_permitida: Some(ajustes.validez_extendida_permitida),
        justificacion: o.justificacion.clone(),
        rol_valida: o.rol,
        consentimiento: serde_json::to_value(&consentimiento).unwrap_or(Value::Null),
        disposicion: Some(ajustes.disposicion),
        alertas: Some(leer_alertas(bd)?),
        medicamentos: Some(medicamentos),
        alergias: Some(alergias),
        alergias_confirmadas: Some(o.confirmar_alergias && o.rol.is_some_and(puede_validar)),
        alergias_grupo: Some(alergias_grupo),
        omisiones: (!o.cambios.omisiones.is_empty()).then(|| o.cambios.omisiones.clone()),
        omisiones_aceptadas: Some(o.cambios.omisiones_aceptadas),
        sustituciones: (!sustituciones_dom.is_empty()).then_some(sustituciones_dom),
    };
    let mut res = evaluar_preparacion(&entrada);
    res.avisos.extend(avisos_extra);

    // Bloqueos que el dominio no conoce (datos de la base): ante la duda, bloquea.
    if let Some(m) =
        super::tarjeta::motivo_disposicion_tarjeta(&ajustes.tipo_blister, &ajustes.disposicion)
    {
        anadir_bloqueo(&mut res, CodigoBloqueo::DisposicionInvalida, m);
    }
    if campo(&paciente, "estado").as_str() != Some("activo") {
        anadir_bloqueo(
            &mut res,
            CodigoBloqueo::EntradaInvalida,
            format!(
                "El paciente figura como «{}»: no se prepara un SPD hasta reactivarlo.",
                js_texto(campo(&paciente, "estado"))
            ),
        );
    }
    for t in &trats {
        if t.emblistable && t.versiones.is_empty() {
            let nombre = if t.nombre.is_empty() {
                format!("Tratamiento {}", t.id)
            } else {
                t.nombre.clone()
            };
            anadir_bloqueo(
                &mut res,
                CodigoBloqueo::PautaInvalida,
                format!("{nombre}: no tiene ninguna pauta definida."),
            );
        }
    }
    // La fecha de preparación es la de HOY o anterior.
    if forma_iso(&o.fecha_preparacion) && o.fecha_preparacion > hoy_iso(ctx) {
        anadir_bloqueo(
            &mut res,
            CodigoBloqueo::FechaPreparacionFutura,
            format!(
                "La fecha de preparación ({}) es futura: un SPD se prepara hoy o antes, nunca en el futuro.",
                formato_fecha(&o.fecha_preparacion)
            ),
        );
    }
    // Otra preparación del mismo paciente que ya cubre días de este periodo.
    if let Some(fin) = res.fin_periodo.clone() {
        let solapadas = todas(
            bd,
            "SELECT id_publico, fecha_inicio, fecha_fin, estado FROM preparacion
              WHERE paciente_id = ? AND id <> ? AND estado IN ('borrador','preparado','validado','entregado') AND fecha_inicio <= ? AND fecha_fin >= ? ORDER BY id",
            rusqlite::params![o.paciente_id, o.excluir_preparacion_id.unwrap_or(0), fin, o.desde],
        )?;
        for x in solapadas {
            let texto = texto_periodo_solapado(
                &js_texto(campo(&x, "estado")),
                &codigo_corto(&js_texto(campo(&x, "id_publico"))),
                &formato_fecha_v(campo(&x, "fecha_inicio")),
                &formato_fecha_v(campo(&x, "fecha_fin")),
            );
            if campo(&x, "estado").as_str() == Some("borrador") {
                res.avisos.push(Aviso {
                    codigo: CodigoAviso::BorradorSolapado,
                    texto: format!("{texto} Revisa si el borrador sobra."),
                });
            } else {
                anadir_bloqueo(&mut res, CodigoBloqueo::PeriodoSolapado, texto);
            }
        }
    }

    // «Aparte»: el texto que sale en la etiqueta lo escribe el farmacéutico (nota) o sale de la pauta.
    let mut aparte_textos = HashMap::new();
    for a in &res.aparte {
        let Some(t) = trats.iter().find(|t| t.id == a.tratamiento_id) else {
            continue;
        };
        let ademanda = a.ademanda == Some(true);
        let mut partes = vec![t.nombre.clone()];
        // Sin periodo válido no hay días que mirar (ya está bloqueado): sólo el nombre.
        if let Some(fin) = res.fin_periodo.as_deref() {
            partes.extend(posologia_aparte(
                t,
                ademanda,
                &o.desde,
                fin,
                &nombre_momento,
            )?);
        }
        let texto = format!(
            "{}{}",
            if ademanda { "A DEMANDA: " } else { "" },
            partes.join(": ")
        );
        let cajas: Vec<String> = envases_por_trat
            .get(&t.id)
            .map(|v| v.as_slice())
            .unwrap_or(&[])
            .iter()
            .filter(|e| e.unidades_restantes > 0.0)
            .map(|e| format!("lote {}, cad. {}", e.lote, e.caducidad))
            .collect();
        let piezas: Vec<String> = [
            Some(texto),
            if cajas.is_empty() {
                None
            } else {
                Some(format!("({})", cajas.join("; ")))
            },
            t.nota.clone(),
            if !ademanda {
                t.motivo_no_emblistable
                    .as_ref()
                    .map(|m| format!("no emblistable: {m}"))
            } else {
                None
            },
        ]
        .into_iter()
        .flatten()
        .filter(|s| !s.is_empty())
        .collect();
        aparte_textos.insert(t.id, piezas.join(" — "));
    }

    // Leyenda: la descripción es la de la caja usada (si hay) o la del medicamento preferente, sólo si está CONFIRMADA.
    let mut items = Vec::new();
    for t in &trats {
        let linea = res.lineas_reparto.iter().find(|l| l.tratamiento_id == t.id);
        let mut descripcion = linea
            .and_then(|l| envases.iter().find(|e| e.id == l.envase_id))
            .and_then(|e| e.descripcion.clone());
        if descripcion.is_none() {
            if let Some(cn) = t.cn_preferente.as_deref().filter(|c| !c.is_empty()) {
                let m = una(bd, "SELECT descripcion_estado, descripcion_fisica, marcas_grabado FROM medicamento WHERE cn = ?", [cn])?;
                descripcion = descripcion_confirmada(m.as_ref());
            }
        }
        let sust = res.sustituciones.iter().find(|x| x.tratamiento_id == t.id);
        let mut dias = Vec::new();
        for x in res.tomas.iter().filter(|x| x.tratamiento_id == t.id) {
            let i = indice_de_version(t, &x.fecha)?;
            dias.push((x.fecha.clone(), i.and_then(|i| t.instrucciones[i].clone())));
        }
        items.push(ItemLeyenda {
            tratamiento_id: t.id,
            cn: sust
                .map(|x| x.cn_sustituto.clone())
                .or_else(|| t.cn_preferente.clone()),
            nombre: if t.nombre.is_empty() {
                format!("Tratamiento {}", t.id)
            } else {
                t.nombre.clone()
            },
            principio_activo: t.principio_activo.clone(),
            descripcion,
            omitido: res
                .omitidos
                .iter()
                .find(|x| x.tratamiento_id == t.id)
                .map(|x| x.motivo.clone()),
            sustituye_a: sust.map(|x| format!("{} (CN {})", x.nombre_original, x.cn_original)),
            instrucciones: instrucciones_por_dia(dias),
            // Lo que va aparte ya lleva la nota en su texto (ahí sí se imprime).
            nota: t
                .nota
                .clone()
                .filter(|_| !res.aparte.iter().any(|a| a.tratamiento_id == t.id)),
        });
    }

    let paciente_ev = PacienteDeEvaluacion {
        id: js_num(campo(&paciente, "id")) as i64,
        nombre_completo: nombre_completo(&paciente),
    };
    let leyenda = construir_leyenda(items);
    let alveolos = construir_alveolos(&res.mapas, &res.tomas, &res.lineas_reparto);
    Ok(Cargado {
        res,
        leyenda,
        alveolos,
        paciente: paciente_ev,
        aux: Aux {
            paciente,
            farmacia,
            momentos,
            trats,
            envases,
            aparte_textos,
            ajustes,
            entrada: Some(entrada),
        },
    })
}

/// Frases sobre las cajas (ids) que tienen una alerta de calidad vigente. Vacío = ninguna.
pub fn alertas_sobre_cajas(bd: &Bd, ids: &[i64]) -> ResultadoSpd<Vec<String>> {
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    let sql = format!(
        "SELECT id, cn, lote, caducidad FROM envase WHERE id IN ({})",
        marcadores(ids.len())
    );
    let cajas: Vec<Envase> = todas(bd, &sql, params_from_iter(ids.iter()))?
        .iter()
        .map(|e| Envase {
            id: js_num(campo(e, "id")) as i64,
            tratamiento_id: 0,
            cn: js_texto(campo(e, "cn")),
            lote: js_texto_o_vacio(campo(e, "lote")),
            caducidad: js_texto_o_vacio(campo(e, "caducidad")),
            numero_serie: None,
            unidades_restantes: 0.0,
            estado: EstadoEnvase::EnUso,
            paciente_id: None,
            aparte: None,
        })
        .collect();
    Ok(envases_afectados(&cajas, &leer_alertas(bd)?)
        .afectados
        .iter()
        .map(|a| {
            format!(
                "La caja {} (lote {}) tiene una alerta de calidad ({}).",
                a.envase.id,
                a.envase.lote,
                a.alertas
                    .iter()
                    .map(|x| x.referencia.clone())
                    .collect::<Vec<_>>()
                    .join(", ")
            )
        })
        .collect())
}

/// Posición de la versión de pauta que manda el día `fecha`.
fn indice_de_version(t: &InfoTrat, fecha: &str) -> ResultadoSpd<Option<usize>> {
    let p = pauta_vigente_en(&t.versiones, fecha).map_err(interno)?;
    Ok(p.and_then(|p| t.versiones.iter().position(|v| std::ptr::eq(v, p))))
}

/// Versión de pauta (id) que aplicaba a una línea el día `fecha`.
pub fn version_de_linea(aux: &Aux, tratamiento_id: i64, fecha: &str) -> ResultadoSpd<Option<i64>> {
    let Some(t) = aux.trat(tratamiento_id) else {
        return Ok(None);
    };
    Ok(indice_de_version(t, fecha)?.map(|i| t.version_ids[i]))
}

// ───────────────────────── instantánea de una preparación guardada ─────────────────────────

/// Evaluación de una preparación YA guardada (validada, entregada o anulada) a partir de lo que se guardó, sin
/// volver a calcular el reparto: las cajas ya se descontaron.
pub fn cargar_instantanea(ctx: &dyn Contexto, prep: &R) -> ResultadoSpd<Cargado> {
    let bd = bd(ctx)?;
    let paciente = una(
        bd,
        "SELECT * FROM paciente WHERE id = ?",
        [campo(prep, "paciente_id").as_i64()],
    )?
    .ok_or_else(|| no_encontrado("El paciente de la preparación no existe."))?;
    let farmacia = una(bd, "SELECT * FROM farmacia WHERE id = 1", [])?;
    let mut ajustes = leer_ajustes_prep(bd)?;
    let prep_id = js_num(campo(prep, "id")) as i64;
    // El mapa se reconstruye con la disposición con la que se llenó, no con la de Ajustes de hoy.
    ajustes.disposicion =
        super::tarjeta::disposicion_guardada(bd, prep_id)?.unwrap_or(ajustes.disposicion_legada);

    let lineas_db = todas(
        bd,
        "SELECT l.*, t.principio_activo, t.dosis_texto, e.lote AS e_lote, e.caducidad AS e_caducidad, e.cn AS e_cn,
                m.nombre AS med_nombre, m.descripcion_estado, m.descripcion_fisica, m.marcas_grabado,
                v.instrucciones AS pauta_instrucciones
           FROM preparacion_linea l
           LEFT JOIN pauta_version v ON v.id = l.pauta_version_id
           JOIN tratamiento t ON t.id = l.tratamiento_id
           JOIN envase e ON e.id = l.envase_id
           JOIN medicamento m ON m.cn = e.cn
          WHERE l.preparacion_id = ? ORDER BY l.fecha, l.momento_id, l.id",
        [prep_id],
    )?;
    let apartes = todas(
        bd,
        "SELECT a.tratamiento_id, a.texto, t.principio_activo, t.dosis_texto FROM preparacion_aparte a
           JOIN tratamiento t ON t.id = a.tratamiento_id WHERE a.preparacion_id = ? ORDER BY a.tratamiento_id",
        [prep_id],
    )?;

    let ids_momento: HashSet<i64> = lineas_db
        .iter()
        .map(|l| js_num(campo(l, "momento_id")) as i64)
        .collect();
    let mut momentos = leer_momentos(bd, true)?;
    for m in leer_momentos(bd, false)? {
        if ids_momento.contains(&m.id) && !momentos.iter().any(|x| x.id == m.id) {
            momentos.push(m);
        }
    }
    momentos.sort_by(|a, b| {
        a.orden
            .partial_cmp(&b.orden)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then(a.id.cmp(&b.id))
    });

    let mut envases: Vec<InfoEnvase> = Vec::new();
    let mut trats: Vec<InfoTrat> = Vec::new();
    let mut lineas: Vec<LineaReparto> = Vec::new();
    let mut tomas: Vec<TomaPreparacion> = Vec::new();
    let nuevo_trat = |id: i64, nombre: String, pa: &Value, emblistable: bool| InfoTrat {
        id,
        nombre,
        principio_activo: js_texto_o_vacio(pa),
        emblistable,
        nota: None,
        motivo_no_emblistable: None,
        cn_preferente: None,
        versiones: Vec::new(),
        version_ids: Vec::new(),
        instrucciones: Vec::new(),
    };
    for l in &lineas_db {
        let env_id = js_num(campo(l, "envase_id")) as i64;
        let tid = js_num(campo(l, "tratamiento_id")) as i64;
        let nombre = nombre_de(l);
        if !envases.iter().any(|e| e.id == env_id) {
            envases.push(InfoEnvase {
                id: env_id,
                cn: js_texto(campo(l, "e_cn")),
                medicamento: js_texto_o_vacio(campo(l, "med_nombre")),
                lote: js_texto_o_vacio(campo(l, "e_lote")),
                caducidad: js_texto_o_vacio(campo(l, "e_caducidad")),
                descripcion: descripcion_confirmada(Some(l)),
            });
        }
        if !trats.iter().any(|t| t.id == tid) {
            trats.push(nuevo_trat(
                tid,
                nombre.clone(),
                campo(l, "principio_activo"),
                true,
            ));
        }
        let fecha = js_texto(campo(l, "fecha"));
        let momento_id = js_num(campo(l, "momento_id")) as i64;
        let unidades = js_num(campo(l, "unidades"));
        lineas.push(LineaReparto {
            tratamiento_id: tid,
            nombre: if nombre.is_empty() {
                format!("tratamiento {tid}")
            } else {
                nombre
            },
            fecha: fecha.clone(),
            momento_id,
            envase_id: env_id,
            unidades,
            lote: js_texto_o_vacio(campo(l, "e_lote")),
            caducidad: js_texto_o_vacio(campo(l, "e_caducidad")),
        });
        if let Some(previa) = tomas
            .iter_mut()
            .find(|t| t.tratamiento_id == tid && t.fecha == fecha && t.momento_id == momento_id)
        {
            previa.unidades = (a_cuartos(previa.unidades) + a_cuartos(unidades)) / 4.0;
        } else {
            tomas.push(TomaPreparacion {
                tratamiento_id: tid,
                fecha,
                momento_id,
                unidades,
            });
        }
    }
    let mut aparte_textos = HashMap::new();
    let mut aparte = Vec::new();
    for a in &apartes {
        let tid = js_num(campo(a, "tratamiento_id")) as i64;
        let nombre = nombre_de(a);
        aparte_textos.insert(tid, js_texto(campo(a, "texto")));
        aparte.push(Aparte {
            tratamiento_id: tid,
            nombre: if nombre.is_empty() {
                format!("tratamiento {tid}")
            } else {
                nombre.clone()
            },
            ademanda: None,
        });
        if !trats.iter().any(|t| t.id == tid) {
            trats.push(nuevo_trat(tid, nombre, campo(a, "principio_activo"), false));
        }
    }

    // Omisiones y sustituciones guardadas: se enseñan tal como se registraron.
    let cambios = cambios_guardados(bd, prep_id)?;
    let mut omitidos: Vec<Omitido> = Vec::new();
    for o in &cambios.omisiones {
        let t = una(
            bd,
            "SELECT principio_activo, dosis_texto FROM tratamiento WHERE id = ?",
            [o.tratamiento_id],
        )?;
        let nombre = t
            .as_ref()
            .map(nombre_de)
            .filter(|n| !n.is_empty())
            .unwrap_or_else(|| format!("tratamiento {}", o.tratamiento_id));
        if !trats.iter().any(|x| x.id == o.tratamiento_id) {
            trats.push(nuevo_trat(
                o.tratamiento_id,
                nombre.clone(),
                t.as_ref()
                    .map_or(&Value::Null, |t| campo(t, "principio_activo")),
                true,
            ));
        }
        omitidos.push(Omitido {
            tratamiento_id: o.tratamiento_id,
            nombre,
            motivo: o.motivo.clone(),
        });
    }
    let mut sustituciones: Vec<SustitucionAplicada> = Vec::new();
    for x in todas(
        bd,
        "SELECT s.*, mo.nombre AS nombre_original, ms.nombre AS nombre_sustituto FROM preparacion_sustitucion s
           LEFT JOIN medicamento mo ON mo.cn = s.cn_original LEFT JOIN medicamento ms ON ms.cn = s.cn_sustituto
          WHERE s.preparacion_id = ? ORDER BY s.id",
        [prep_id],
    )? {
        let tid = js_num(campo(&x, "tratamiento_id")) as i64;
        sustituciones.push(SustitucionAplicada {
            tratamiento_id: tid,
            nombre: trats.iter().find(|t| t.id == tid).map_or_else(|| format!("tratamiento {tid}"), |t| t.nombre.clone()),
            cn_original: js_texto(campo(&x, "cn_original")),
            nombre_original: js_texto_o_vacio(campo(&x, "nombre_original")),
            cn_sustituto: js_texto(campo(&x, "cn_sustituto")),
            nombre_sustituto: js_texto_o_vacio(campo(&x, "nombre_sustituto")),
            motivo: js_texto(campo(&x, "motivo")),
            apariencia_cambia: js_num(campo(&x, "apariencia_cambia")) == 1.0,
        });
    }

    let fecha_inicio = js_texto(campo(prep, "fecha_inicio"));
    let fecha_fin = js_texto(campo(prep, "fecha_fin"));
    let dias = spd_dominio::js::round_js(dias_entre(&fecha_inicio, &fecha_fin)) + 1.0;
    let mut avisos = Vec::new();
    let mapas = match construir_mapas(&fecha_inicio, dias, &momentos, ajustes.disposicion) {
        Ok(m) => m,
        Err(e) => {
            avisos.push(Aviso {
                codigo: CodigoAviso::RepartoAviso,
                texto: format!("No se ha podido reconstruir el mapa del blíster: {e}"),
            });
            Vec::new()
        }
    };
    // Alertas de calidad posteriores sobre las cajas usadas: se avisa (no se oculta).
    let ids: Vec<i64> = envases.iter().map(|e| e.id).collect();
    for texto in alertas_sobre_cajas(bd, &ids)? {
        avisos.push(Aviso {
            codigo: CodigoAviso::RepartoAviso,
            texto,
        });
    }

    let total = lineas.iter().map(|l| a_cuartos(l.unidades)).sum::<f64>() / 4.0;
    let res = ResultadoPreparacion {
        validable: true,
        bloqueos: Vec::new(),
        avisos,
        lineas_reparto: lineas,
        unidades_esperadas: total,
        unidades_asignadas: total,
        faltantes: Vec::new(),
        tomas,
        aparte,
        mapas,
        fin_periodo: Some(fecha_fin),
        caducidad_spd: Some(ResultadoCaducidad {
            ok: true,
            fuera_de_estandar: js_num(campo(prep, "fuera_de_estandar")) == 1.0,
            avisos: Vec::new(),
            errores: Vec::new(),
            caducidad_spd: Some(js_texto(campo(prep, "caducidad_spd"))),
            limitada_por: None,
        }),
        omitidos,
        sustituciones,
    };
    let items: Vec<ItemLeyenda> = trats
        .iter()
        .map(|t| {
            let env = res
                .lineas_reparto
                .iter()
                .find(|l| l.tratamiento_id == t.id)
                .and_then(|l| envases.iter().find(|e| e.id == l.envase_id));
            ItemLeyenda {
                tratamiento_id: t.id,
                cn: env.map(|e| e.cn.clone()),
                nombre: if t.nombre.is_empty() {
                    format!("Tratamiento {}", t.id)
                } else {
                    t.nombre.clone()
                },
                principio_activo: t.principio_activo.clone(),
                descripcion: env.and_then(|e| e.descripcion.clone()),
                omitido: res
                    .omitidos
                    .iter()
                    .find(|x| x.tratamiento_id == t.id)
                    .map(|x| x.motivo.clone()),
                sustituye_a: res
                    .sustituciones
                    .iter()
                    .find(|x| x.tratamiento_id == t.id)
                    .map(|x| format!("{} (CN {})", x.nombre_original, x.cn_original)),
                // Las de la pauta con la que se hizo, no las de la pauta de hoy.
                instrucciones: instrucciones_por_dia(
                    lineas_db
                        .iter()
                        .filter(|l| js_num(campo(l, "tratamiento_id")) as i64 == t.id)
                        .map(|l| {
                            (
                                js_texto(campo(l, "fecha")),
                                texto_no_vacio(campo(l, "pauta_instrucciones")).map(str::to_string),
                            )
                        })
                        .collect(),
                ),
                nota: None,
            }
        })
        .collect();
    let paciente_ev = PacienteDeEvaluacion {
        id: js_num(campo(&paciente, "id")) as i64,
        nombre_completo: nombre_completo(&paciente),
    };
    let leyenda = construir_leyenda(items);
    let alveolos = construir_alveolos(&res.mapas, &res.tomas, &res.lineas_reparto);
    Ok(Cargado {
        res,
        leyenda,
        alveolos,
        paciente: paciente_ev,
        aux: Aux {
            paciente,
            farmacia,
            momentos,
            trats,
            envases,
            aparte_textos,
            ajustes,
            entrada: None,
        },
    })
}

/// Para quien use `json!` con estas cajas en la auditoría.
pub fn estado_json(e: EstadoEnvase) -> Value {
    serde_json::to_value(e).unwrap_or_else(|_| json!(null))
}
