//! Port del antiguo `src/dominio/etiquetas.ts`: motor de plantillas de etiqueta del SPD (doc 07, §7.3-7.4).
//!
//! FUNCIONES PURAS: sin DOM, sin disco. Generan cadenas (HTML con CSS en mm).
//! El código (QR, DataMatrix…) lo dibuja otra capa: aquí sólo se emite un
//! `<div data-codigo=...>` con su contenido y simbología.
//!
//! Reglas de seguridad (CLAUDE.md, regla 1):
//!  - Una variable SIN valor NUNCA se imprime en blanco: se marca «⟦ruta⟧» y se
//!    devuelve en `faltan`; la etiqueta deja de ser imprimible.
//!  - Un texto que no cabe NUNCA se corta: se reduce la letra hasta el mínimo y,
//!    si aun así no cabe, se marca y se bloquea la impresión definitiva.
//!  - Todo valor que entra en el HTML se escapa (el nombre «O'Brien <b>» no
//!    inyecta nada).
//!
//! Convención de coordenadas: x, y de cada bloque son relativas al área
//! interior (página menos márgenes). Márgenes: [superior, derecho, inferior,
//! izquierdo] en mm.
//!
//! Notas del port:
//!  - Lo que en TS es `unknown` (validar una plantilla o una configuración, los `datos` de una etiqueta) es
//!    `serde_json::Value`: así un dato de tipo equivocado recibe el mismo mensaje que en TS.
//!  - Los números se pasan a texto como `String(n)` de JavaScript (`numero_js`) y se redondean como
//!    `Math.round` (`round_js`), para que el HTML salga idéntico carácter a carácter.

use std::collections::HashMap;
use std::sync::LazyLock;

use crate::js::{
    es_espacio_js, max_js, min_js, numero_js, rango_slice_js, round_js, texto_js, trim_js,
    CLASE_ESPACIO_JS,
};
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

// ───────────────────────── tipos ─────────────────────────

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TipoBloque {
    Texto,
    TablaTomas,
    Aparte,
    Codigo,
    ResumenPeriodo,
    /// «Medicamento dentro de blíster» de la tarjeta semanal (`datos.contenido`).
    TablaContenido,
    /// «Medicamento fuera de blíster | Posología» (`datos.fuera`).
    TablaFuera,
    /// Logo de la farmacia (`datos.farmacia.logo`), opcional: sin logo el bloque queda vacío.
    Logo,
}

/// Cómo pinta un bloque de tomas: tabla completa, resumen por medicamento o la que quepa (nunca recorta).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ModoTabla {
    Completa,
    Resumen,
    Auto,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Simbologia {
    Qrcode,
    Datamatrix,
    Code128,
}

impl Simbologia {
    pub fn como_texto(self) -> &'static str {
        match self {
            Simbologia::Qrcode => "qrcode",
            Simbologia::Datamatrix => "datamatrix",
            Simbologia::Code128 => "code128",
        }
    }
}

/// Modo con el que se pinta un bloque de tomas (`'completa' | 'resumen'`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ModoEtiqueta {
    Completa,
    Resumen,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Orientacion {
    Vertical,
    Horizontal,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Bloque {
    pub tipo: TipoBloque,
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub contenido: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub negrita: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tam_pt: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub columnas: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub simbologia: Option<Simbologia>,
    /// Sólo `tabla_tomas`. Por defecto «completa» (comportamiento histórico). «auto» = completa si cabe, si no resumen.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub modo: Option<ModoTabla>,
    /// Si es true y la plantilla imprime la descripción física, su ausencia es un dato faltante (bloquea).
    #[serde(
        default,
        rename = "exigirDescripcion",
        skip_serializing_if = "Option::is_none"
    )]
    pub exigir_descripcion: Option<bool>,
    /// Sólo `texto`: recuadro de línea fina (las celdas de la cabecera de la tarjeta).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub borde: Option<bool>,
}

impl Bloque {
    /// Bloque con sólo tipo y geometría (el resto, ausente). Comodidad del port: en TS es un literal.
    pub fn nuevo(tipo: TipoBloque, x: f64, y: f64, w: f64, h: f64) -> Bloque {
        Bloque {
            tipo,
            x,
            y,
            w,
            h,
            contenido: None,
            negrita: None,
            tam_pt: None,
            columnas: None,
            simbologia: None,
            modo: None,
            exigir_descripcion: None,
            borde: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Plancha {
    pub filas: f64,
    pub columnas: f64,
    pub ancho_etiqueta_mm: f64,
    pub alto_etiqueta_mm: f64,
    pub margen_sup_mm: f64,
    pub margen_izq_mm: f64,
    pub paso_h_mm: f64,
    pub paso_v_mm: f64,
    /// 1-based: primer hueco libre de una plancha empezada (por filas).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub primera_libre: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Pagina {
    pub ancho_mm: f64,
    pub alto_mm: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub orientacion: Option<Orientacion>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Plantilla {
    pub pagina: Pagina,
    /// `Plancha | null`: se serializa como `null` (no se omite), igual que en TS.
    #[serde(default)]
    pub plancha: Option<Plancha>,
    pub margenes_mm: [f64; 4],
    pub fuente_base_pt: f64,
    pub bloques: Vec<Bloque>,
    /// true = fechas dd/mm/aaaa (caducidades mm/aaaa) y decimales con coma en lo IMPRESO. Los datos no se tocan. Por defecto false.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub formato_es: Option<bool>,
    /// Como `Bloque::exigir_descripcion`, para toda la plantilla.
    #[serde(
        default,
        rename = "exigirDescripcion",
        skip_serializing_if = "Option::is_none"
    )]
    pub exigir_descripcion: Option<bool>,
    /// true = en lo IMPRESO las fechas ISO salen dd/mm/aa (la etiqueta de la tarjeta). Por defecto false.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fecha_corta: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PosicionPlancha {
    /// 1-based.
    pub fila: f64,
    /// 1-based.
    pub columna: f64,
    pub x_mm: f64,
    pub y_mm: f64,
}

/// Un medicamento de una toma (en TS es un literal anónimo dentro de `TomaEntrada`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MedicamentoToma {
    pub nombre: String,
    pub unidades: f64,
    pub lote: String,
    pub caducidad: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub descripcion: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TomaEntrada {
    pub fecha: String,
    pub momento_nombre: String,
    pub medicamentos: Vec<MedicamentoToma>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FilaTomas {
    pub fecha: String,
    pub momento: String,
    pub medicamento: String,
    pub unidades: f64,
    pub lote: String,
    pub caducidad: String,
    /// Descripción física (resumenDescripcion). Ausente si no se conoce.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub descripcion: Option<String>,
    /// true si falta lote o caducidad: la etiqueta no es imprimible.
    pub falta_traza: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ResultadoRender {
    pub html: String,
    pub cabe: bool,
    pub problemas: Vec<String>,
    pub faltan: Vec<String>,
    pub imprimible: bool,
    /// Avisos NO bloqueantes (p. ej. tomas sin descripción física cuando no se exige).
    pub avisos: Vec<String>,
    /// Modo con el que se pintó el último bloque de tomas (si lo hay).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub modo: Option<ModoEtiqueta>,
}

/// Resultado de `resolver_variables`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ResultadoVariables {
    pub texto: String,
    pub faltan: Vec<String>,
}

/// Resultado de `ajustar_texto`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AjusteTexto {
    pub tam_pt: f64,
    pub cabe: bool,
    pub lineas: usize,
}

// ───────────────────────── constantes ─────────────────────────

pub const A4_ANCHO_MM: f64 = 210.0;
pub const A4_ALTO_MM: f64 = 297.0;
pub const PT_MM: f64 = 25.4 / 72.0;
/// Ancho medio de un carácter = 0.5 × tamaño de letra (en pt, pasado a mm).
/// Aproximación conservadora para Arial/Helvetica en texto con mayúsculas y
/// dígitos; no sustituye a medir con la fuente real.
pub const ANCHO_CARACTER_EM: f64 = 0.5;
/// Interlineado = 1.2 × tamaño de letra.
pub const INTERLINEADO: f64 = 1.2;

pub const VARIABLES_PERMITIDAS: &[&str] = &[
    "farmacia.nombre",
    "farmacia.direccion",
    "farmacia.telefono",
    "paciente.nombre_completo",
    "paciente.id_corto",
    "preparacion.id_publico",
    "preparacion.caducidad",
    "periodo.inicio",
    "periodo.fin",
    "prep.iniciales",
    "val.iniciales",
    "prescriptor.nombre",
    // Tarjeta semanal (cabecera y contenido).
    "paciente.apellidos_nombre",
    "paciente.tarjeta_sanitaria",
    "val.nombre",
    "preparacion.fecha",
    "blister.id",
    "blister.indice",
    "blister.tipo",
    "blister.lote",
    "blister.filas",
    "blister.rotulos",
    // Blíster que corrige a otro (ver `correccion_blister`).
    "correccion.nota",
];

const TIPOS: &[&str] = &[
    "texto",
    "tabla_tomas",
    "aparte",
    "codigo",
    "resumen_periodo",
    "tabla_contenido",
    "tabla_fuera",
    "logo",
];
const MODOS: &[&str] = &["completa", "resumen", "auto"];
/// Texto impreso cuando una toma no tiene descripción física y no se exige.
pub const TEXTO_SIN_DESCRIPCION: &str = "sin descripción física";
const SIMBOLOGIAS: &[&str] = &["qrcode", "datamatrix", "code128"];
const COLUMNAS_TABLA: &[&str] = &["medicamento", "descripcion", "momentos", "lote_caducidad"];
const TOL: f64 = 0.001;
/// Tamaño de letra máximo aceptado (pt): por encima no es una etiqueta, es un error de la plantilla.
pub const TAM_PT_MAXIMO: f64 = 200.0;

// ───────────────────────── semántica de JavaScript ─────────────────────────

/// Número finito de un valor (`typeof v === 'number' && Number.isFinite(v)`).
pub(crate) fn numero_de(v: Option<&Value>) -> Option<f64> {
    match v {
        Some(Value::Number(n)) => n.as_f64().filter(|x| x.is_finite()),
        _ => None,
    }
}

/// `Number.isInteger(v)`.
pub(crate) fn es_entero(v: Option<&Value>) -> bool {
    numero_de(v).is_some_and(|x| x.fract() == 0.0)
}

/// Objeto que no es lista ni null.
pub(crate) fn como_objeto(v: Option<&Value>) -> Option<&Map<String, Value>> {
    match v {
        Some(Value::Object(m)) => Some(m),
        _ => None,
    }
}

// ───────────────────────── utilidades ─────────────────────────

pub(crate) fn redondear(n: f64) -> f64 {
    round_js(n * 100.0) / 100.0
}

pub(crate) fn mm(n: f64) -> String {
    format!("{}mm", numero_js(redondear(n)))
}

static RE_SIN_CONTENIDO: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^[\p{Cc}\p{Cf}\p{Z}]*$").expect("regex sin contenido"));

/// true si el texto no tiene nada visible (vacío, espacios, controles, U+200B, marcas bidi sueltas…).
fn sin_contenido(t: &str) -> bool {
    RE_SIN_CONTENIDO.is_match(t)
}

/// `textoDe`: el texto de un valor si es texto o número finito; si no, cadena vacía.
fn texto_de(v: Option<&Value>) -> String {
    match v {
        Some(Value::String(s)) => s.clone(),
        Some(Value::Number(_)) => numero_de(v).map(numero_js).unwrap_or_default(),
        _ => String::new(),
    }
}

pub fn escapar_html(t: &str) -> String {
    t.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}

static RE_VAR: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(&format!(
        r"\{{\{{{CLASE_ESPACIO_JS}*([^{{}}]*?){CLASE_ESPACIO_JS}*\}}\}}"
    ))
    .expect("regex var")
});

fn variables_de(texto: &str) -> Vec<String> {
    RE_VAR
        .captures_iter(texto)
        .map(|c| c.get(1).map(|m| m.as_str().to_string()).unwrap_or_default())
        .collect()
}

fn valor_en_ruta(datos: &Value, ruta: &str) -> Option<String> {
    let mut actual = datos;
    for parte in ruta.split('.') {
        let obj = como_objeto(Some(actual))?;
        actual = obj.get(parte)?;
    }
    match actual {
        Value::String(s) => {
            if sin_contenido(s) {
                None
            } else {
                Some(s.clone())
            }
        }
        Value::Number(_) => numero_de(Some(actual)).map(numero_js),
        _ => None,
    }
}

fn resolver(
    texto: &str,
    datos: &Value,
    escapar: bool,
    formatear: Option<fn(&str) -> String>,
) -> ResultadoVariables {
    let esc = |s: &str| {
        if escapar {
            escapar_html(s)
        } else {
            s.to_string()
        }
    };
    let mut faltan: Vec<String> = Vec::new();
    let mut salida = String::new();
    let mut ultimo = 0;
    for c in RE_VAR.captures_iter(texto) {
        let m0 = c.get(0).expect("coincidencia completa");
        salida.push_str(&esc(&texto[ultimo..m0.start()]));
        ultimo = m0.end();
        let ruta = c.get(1).map(|m| m.as_str()).unwrap_or("");
        let valor = if VARIABLES_PERMITIDAS.contains(&ruta) {
            valor_en_ruta(datos, ruta)
        } else {
            None
        };
        match valor {
            None => {
                if !faltan.iter().any(|f| f == ruta) {
                    faltan.push(ruta.to_string());
                }
                salida.push_str(&esc(&format!("⟦{ruta}⟧")));
            }
            Some(v) => {
                let v = match formatear {
                    Some(f) => f(&v),
                    None => v,
                };
                salida.push_str(&esc(&v));
            }
        }
    }
    salida.push_str(&esc(&texto[ultimo..]));
    ResultadoVariables {
        texto: salida,
        faltan,
    }
}

/// Sustituye {{ruta.con.puntos}}. El resultado YA está escapado para HTML
/// (literales y valores). Las variables sin valor (o fuera de la lista
/// blanca) no se imprimen en blanco: dejan «⟦ruta⟧» y se listan en `faltan`.
pub fn resolver_variables(texto: &str, datos: &Value) -> ResultadoVariables {
    resolver(texto, datos, true, None)
}

// ───────────────────────── ajuste de texto ─────────────────────────

fn contar_lineas(texto: &str, ancho_mm: f64, tam_pt: f64) -> f64 {
    let ancho_car = tam_pt * PT_MM * ANCHO_CARACTER_EM;
    let max_car = max_js(1.0, (ancho_mm / ancho_car + 1e-9).floor());
    // `largo % maxCar || maxCar`: 0 y NaN son falsos en JavaScript.
    let resto = |largo: f64| {
        let r = largo % max_car;
        if r == 0.0 || r.is_nan() {
            max_car
        } else {
            r
        }
    };
    let mut total = 0.0;
    for parrafo in texto.split('\n') {
        let palabras: Vec<&str> = parrafo
            .split(es_espacio_js)
            .filter(|p| !p.is_empty())
            .collect();
        if palabras.is_empty() {
            total += 1.0;
            continue;
        }
        let mut lineas = 1.0;
        let mut usado = 0.0;
        for p in palabras {
            let largo = p.chars().count() as f64;
            if usado == 0.0 {
                if largo > max_car {
                    lineas += (largo / max_car).ceil() - 1.0;
                    usado = resto(largo);
                } else {
                    usado = largo;
                }
            } else if usado + 1.0 + largo <= max_car {
                usado += 1.0 + largo;
            } else {
                lineas += 1.0;
                if largo > max_car {
                    lineas += (largo / max_car).ceil() - 1.0;
                    usado = resto(largo);
                } else {
                    usado = largo;
                }
            }
        }
        total += lineas;
    }
    total
}

/// Estima si el texto cabe en anchoMm × altoMm y reduce la letra (pasos de
/// 0.5 pt) hasta tamPtMinimo (`None` = 6, el valor por defecto del TS). NUNCA
/// recorta: si no cabe, `cabe:false` con el tamaño mínimo.
pub fn ajustar_texto(
    texto: &str,
    ancho_mm: f64,
    alto_mm: f64,
    tam_pt_inicial: f64,
    tam_pt_minimo: Option<f64>,
) -> AjusteTexto {
    let minimo = min_js(tam_pt_minimo.unwrap_or(6.0), tam_pt_inicial);
    // `!(x > 0)`: también rechaza NaN.
    let positivo = |x: f64| x > 0.0;
    if !positivo(ancho_mm) || !positivo(alto_mm) || !positivo(tam_pt_inicial) {
        return AjusteTexto {
            tam_pt: max_js(minimo, 0.0),
            cabe: false,
            lineas: contar_lineas(texto, max_js(ancho_mm, 0.0001), max_js(minimo, 0.1)) as usize,
        };
    }
    // Tope: un tam_pt absurdo (1e9) no debe convertir la reducción en medio millón de pasos.
    let mut pt = min_js(tam_pt_inicial, TAM_PT_MAXIMO);
    loop {
        let lineas = contar_lineas(texto, ancho_mm, pt);
        if lineas * pt * PT_MM * INTERLINEADO <= alto_mm + 1e-9 {
            return AjusteTexto {
                tam_pt: pt,
                cabe: true,
                lineas: lineas as usize,
            };
        }
        if pt <= minimo {
            return AjusteTexto {
                tam_pt: minimo,
                cabe: false,
                lineas: contar_lineas(texto, ancho_mm, minimo) as usize,
            };
        }
        pt = max_js(minimo, redondear(pt - 0.5));
    }
}

// ───────────────────────── tabla de tomas ─────────────────────────

/// Una fila por medicamento y toma. Los lotes múltiples de un mismo
/// medicamento (misma toma o distinta) son entradas distintas y se listan
/// TODOS; no se fusionan ni se omite ninguno.
/// Unidades que lleva la etiqueta: suma de las filas de la tabla de tomas (las unidades no válidas cuentan 0).
/// Es lo que se compara con las `unidadesEsperadas` de la pauta. Única copia de esta cuenta.
pub fn unidades_en_tomas(tomas: &[TomaEntrada]) -> f64 {
    filas_tabla_tomas(tomas)
        .iter()
        .map(|f| {
            if unidades_validas(f.unidades) {
                f.unidades
            } else {
                0.0
            }
        })
        .fold(0.0, |s, u| s + u)
}

/// `unidades_en_tomas` a partir de los `datos` JSON de una etiqueta (campo `tomas`). `None` si las tomas no
/// tienen el formato esperado.
pub fn unidades_en_datos(datos: &Value) -> Option<f64> {
    match datos.get("tomas") {
        Some(Value::Array(a)) => tomas_de_valor(a).ok().map(|t| unidades_en_tomas(&t)),
        _ => Some(0.0),
    }
}

pub fn filas_tabla_tomas(tomas: &[TomaEntrada]) -> Vec<FilaTomas> {
    let mut filas = Vec::new();
    for t in tomas {
        for m in &t.medicamentos {
            let lote = if sin_contenido(&m.lote) {
                String::new()
            } else {
                trim_js(&m.lote).to_string()
            };
            let cad = if sin_contenido(&m.caducidad) {
                String::new()
            } else {
                trim_js(&m.caducidad).to_string()
            };
            let falta_traza = lote.is_empty() || cad.is_empty();
            let descripcion = m
                .descripcion
                .as_deref()
                .filter(|d| !sin_contenido(d))
                .map(|d| trim_js(d).to_string());
            filas.push(FilaTomas {
                fecha: t.fecha.clone(),
                momento: t.momento_nombre.clone(),
                medicamento: m.nombre.clone(),
                unidades: m.unidades,
                lote,
                caducidad: cad,
                descripcion,
                falta_traza,
            });
        }
    }
    filas
}

/// `datos.tomas` (sin tipo, como en TS) → tomas. Un campo de tipo equivocado se lee como `textoDe` lo
/// haría (texto vacío; las unidades, NaN → inválidas). Donde el TS lanzaría un TypeError (una toma que no es
/// un objeto, `medicamentos` que no es una lista, un medicamento null) se devuelve `Err`: la etiqueta no se
/// genera.
fn tomas_de_valor(lista: &[Value]) -> Result<Vec<TomaEntrada>, String> {
    const MAL: &str = "las tomas de la etiqueta no tienen el formato esperado";
    let mut r = Vec::new();
    for t in lista {
        let obj = como_objeto(Some(t)).ok_or_else(|| MAL.to_string())?;
        let meds = match obj.get("medicamentos") {
            Some(Value::Array(a)) => a,
            _ => return Err(MAL.to_string()),
        };
        let mut medicamentos = Vec::new();
        for m in meds {
            if m.is_null() {
                return Err(MAL.to_string());
            }
            // Un medicamento que es texto o número no tiene campos: todos ausentes (como en TS).
            let campo = |k: &str| como_objeto(Some(m)).and_then(|o| o.get(k));
            medicamentos.push(MedicamentoToma {
                nombre: texto_de(campo("nombre")),
                unidades: match campo("unidades") {
                    Some(Value::Number(n)) => n.as_f64().unwrap_or(f64::NAN),
                    _ => f64::NAN,
                },
                lote: texto_de(campo("lote")),
                caducidad: texto_de(campo("caducidad")),
                descripcion: campo("descripcion").map(|d| texto_de(Some(d))),
            });
        }
        r.push(TomaEntrada {
            fecha: texto_de(obj.get("fecha")),
            momento_nombre: texto_de(obj.get("momentoNombre")),
            medicamentos,
        });
    }
    Ok(r)
}

// ───────────────────────── formato español ─────────────────────────

static RE_FECHA: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^([0-9]{4})-([0-9]{2})-([0-9]{2})$").expect("regex fecha"));
static RE_MES: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^([0-9]{4})-([0-9]{2})$").expect("regex mes"));

/// Fecha ISO → dd/mm/aaaa; caducidad aaaa-mm → mm/aaaa. Cualquier otra cosa (incluida una fecha ISO
/// imposible como 2026-13-45) se devuelve TAL CUAL: un dato raro debe verse raro, no «arreglarse».
pub fn formatear_fecha_es(t: &str) -> String {
    if let Some(d) = RE_FECHA.captures(t) {
        let mes: u32 = d[2].parse().unwrap_or(0);
        let dia: u32 = d[3].parse().unwrap_or(0);
        if (1..=12).contains(&mes) && (1..=31).contains(&dia) {
            return format!("{}/{}/{}", &d[3], &d[2], &d[1]);
        }
        return t.to_string();
    }
    if let Some(m) = RE_MES.captures(t) {
        let mes: u32 = m[2].parse().unwrap_or(0);
        if (1..=12).contains(&mes) {
            return format!("{}/{}", &m[2], &m[1]);
        }
    }
    t.to_string()
}

fn redondear4(n: f64) -> f64 {
    round_js(n * 10000.0) / 10000.0
}

/// Número con coma decimal (0.25 → «0,25»), hasta 4 decimales y sin ruido de coma flotante.
pub fn formatear_numero_es(n: f64) -> String {
    if !n.is_finite() {
        return numero_js(n);
    }
    numero_js(redondear4(n)).replacen('.', ",", 1)
}

/// Unidades legibles: «2», «0,25 (¼)», «1,5 (1½)», «3,3333».
pub fn formatear_unidades(n: f64) -> String {
    let base = formatear_numero_es(n);
    if !n.is_finite() || n < 0.0 {
        return base;
    }
    let r = redondear4(n);
    let ent = r.floor();
    let f = redondear4(r - ent);
    let sim = if f == 0.25 {
        "¼"
    } else if f == 0.5 {
        "½"
    } else if f == 0.75 {
        "¾"
    } else {
        return base;
    };
    let entero = if ent > 0.0 {
        numero_js(ent)
    } else {
        String::new()
    };
    format!("{base} ({entero}{sim})")
}

#[derive(Debug, Clone, Copy)]
struct OpcionesTexto {
    formato_es: bool,
    /// Se imprime la descripción física (columna incluida en la plantilla o resumen).
    descripcion: bool,
    exigir_descripcion: bool,
}

fn fecha_imp(v: &str, o: &OpcionesTexto) -> String {
    if o.formato_es {
        formatear_fecha_es(v)
    } else {
        v.to_string()
    }
}

struct CeldasFila {
    fecha: String,
    momento: String,
    medicamento: String,
    unidades: String,
    lote: String,
    caducidad: String,
    descripcion: String,
    faltan: Vec<String>,
}

fn unidades_validas(u: f64) -> bool {
    u.is_finite() && u > 0.0
}

/// Celdas de una fila: ningún dato ausente se imprime en blanco ni como «undefined»/«NaN».
fn celdas_fila(f: &FilaTomas, o: &OpcionesTexto) -> CeldasFila {
    let mut falta: Vec<String> = Vec::new();
    let unidades_ok = unidades_validas(f.unidades);
    if !unidades_ok {
        falta.push("unidades".into());
    }
    let mut descripcion = String::new();
    if o.descripcion {
        match &f.descripcion {
            Some(d) if !sin_contenido(d) => descripcion = d.clone(),
            _ => {
                if o.exigir_descripcion {
                    falta.push("descripcion".into());
                    descripcion = "⟦descripcion⟧".into();
                } else {
                    descripcion = TEXTO_SIN_DESCRIPCION.into();
                }
            }
        }
    }
    let mut t = |x: &str, marca: &str, nombre: &str| {
        if sin_contenido(x) {
            falta.push(nombre.into());
            format!("⟦{marca}⟧")
        } else {
            x.to_string()
        }
    };
    let fecha = t(&f.fecha, "fecha", "fecha");
    let momento = t(&f.momento, "toma", "momento");
    let medicamento = t(&f.medicamento, "medicamento", "medicamento");
    CeldasFila {
        fecha: fecha_imp(&fecha, o),
        momento,
        medicamento,
        unidades: if unidades_ok {
            if o.formato_es {
                formatear_unidades(f.unidades)
            } else {
                numero_js(f.unidades)
            }
        } else {
            "⟦unidades⟧".into()
        },
        lote: if f.lote.is_empty() {
            "⟦lote⟧".into()
        } else {
            f.lote.clone()
        },
        caducidad: if f.caducidad.is_empty() {
            "⟦caducidad⟧".into()
        } else {
            fecha_imp(&f.caducidad, o)
        },
        descripcion,
        faltan: falta,
    }
}

fn texto_fila(f: &FilaTomas, o: &OpcionesTexto) -> String {
    let c = celdas_fila(f, o);
    let desc = if c.descripcion.is_empty() {
        String::new()
    } else {
        format!(" · {}", c.descripcion)
    };
    format!(
        "{} {} · {} ×{}{} · Lote {} · Cad {}",
        c.fecha, c.momento, c.medicamento, c.unidades, desc, c.lote, c.caducidad
    )
}

// ───────────────────────── resumen por medicamento ─────────────────────────

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LoteCaducidad {
    pub lote: String,
    pub caducidad: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GrupoResumen {
    pub medicamento: String,
    /// Suma de unidades de todas las filas del medicamento (sólo las válidas).
    pub unidades_totales: f64,
    /// Días distintos con toma.
    pub dias: usize,
    /// Unidades por día si es la MISMA todos los días; null si la pauta varía.
    pub por_dia: Option<f64>,
    /// TODOS los lotes con su caducidad, sin repetir el par; en orden de aparición.
    pub lotes: Vec<LoteCaducidad>,
    pub descripciones: Vec<String>,
    /// Posición (1-based) en `filas` de cada fila del grupo.
    pub filas: Vec<usize>,
}

/// Agrupa las filas por medicamento (nombre exacto). NUNCA descarta un lote: cada par lote+caducidad
/// distinto del medicamento aparece una vez; un lote con otra caducidad es otro par.
pub fn resumir_tomas(filas: &[FilaTomas]) -> Vec<GrupoResumen> {
    // Orden de inserción, como el Map de JavaScript.
    let mut grupos: Vec<(GrupoResumen, Vec<(String, f64)>)> = Vec::new();
    let mut indice: HashMap<String, usize> = HashMap::new();
    for (k, f) in filas.iter().enumerate() {
        let nombre = trim_js(&f.medicamento).to_string();
        let i = *indice.entry(nombre.clone()).or_insert_with(|| {
            grupos.push((
                GrupoResumen {
                    medicamento: nombre,
                    unidades_totales: 0.0,
                    dias: 0,
                    por_dia: None,
                    lotes: Vec::new(),
                    descripciones: Vec::new(),
                    filas: Vec::new(),
                },
                Vec::new(),
            ));
            grupos.len() - 1
        });
        let (g, por_fecha) = &mut grupos[i];
        g.filas.push(k + 1);
        let u = if unidades_validas(f.unidades) {
            f.unidades
        } else {
            0.0
        };
        g.unidades_totales += u;
        let fecha = trim_js(&f.fecha).to_string();
        match por_fecha.iter_mut().find(|(d, _)| *d == fecha) {
            Some((_, v)) => *v += u,
            None => por_fecha.push((fecha, u)),
        }
        if !g
            .lotes
            .iter()
            .any(|l| l.lote == f.lote && l.caducidad == f.caducidad)
        {
            g.lotes.push(LoteCaducidad {
                lote: f.lote.clone(),
                caducidad: f.caducidad.clone(),
            });
        }
        if let Some(d) = &f.descripcion {
            if !sin_contenido(d) && !g.descripciones.contains(d) {
                g.descripciones.push(d.clone());
            }
        }
    }
    grupos
        .into_iter()
        .map(|(mut g, por_fecha)| {
            let valores: Vec<f64> = por_fecha.iter().map(|(_, v)| redondear4(*v)).collect();
            let iguales =
                !valores.is_empty() && valores.iter().all(|v| *v == valores[0]) && valores[0] > 0.0;
            g.unidades_totales = redondear4(g.unidades_totales);
            g.dias = valores.len();
            g.por_dia = if iguales { Some(valores[0]) } else { None };
            g
        })
        .collect()
}

/// Una línea por medicamento: «Metformina 850 mg — 2 al día — lotes: L1 (cad 05/2028), L2 (cad 11/2027) — Comprimido blanco».
fn linea_resumen(g: &GrupoResumen, o: &OpcionesTexto) -> String {
    let u = |n: f64| {
        if o.formato_es {
            formatear_unidades(n)
        } else {
            numero_js(n)
        }
    };
    let nombre = if g.medicamento.is_empty() {
        "⟦medicamento⟧".to_string()
    } else {
        g.medicamento.clone()
    };
    let pauta = match g.por_dia {
        Some(p) => format!("{} al día", u(p)),
        None => format!(
            "{} en {} día{} (pauta variable)",
            u(g.unidades_totales),
            g.dias,
            if g.dias == 1 { "" } else { "s" }
        ),
    };
    let lotes = g
        .lotes
        .iter()
        .map(|l| {
            let lote = if l.lote.is_empty() {
                "⟦lote⟧".to_string()
            } else {
                l.lote.clone()
            };
            let cad = if l.caducidad.is_empty() {
                "⟦caducidad⟧".to_string()
            } else {
                fecha_imp(&l.caducidad, o)
            };
            format!("{lote} (cad {cad})")
        })
        .collect::<Vec<_>>()
        .join(", ");
    let mut partes = vec![
        nombre,
        pauta,
        format!(
            "{}: {}",
            if g.lotes.len() == 1 { "lote" } else { "lotes" },
            lotes
        ),
    ];
    if !g.descripciones.is_empty() {
        partes.push(g.descripciones.join(" / "));
    } else if o.exigir_descripcion {
        partes.push("⟦descripcion⟧".into());
    } else {
        partes.push(TEXTO_SIN_DESCRIPCION.into());
    }
    partes.join(" — ")
}

pub const CABECERA_RESUMEN: &str =
    "RESUMEN DEL PERIODO · detalle de cada toma en la hoja A4 (código)";

fn lineas_resumen(filas: &[FilaTomas], o: &OpcionesTexto) -> Vec<String> {
    let mut r = vec![CABECERA_RESUMEN.to_string()];
    let o2 = OpcionesTexto {
        descripcion: true,
        ..*o
    };
    r.extend(resumir_tomas(filas).iter().map(|g| linea_resumen(g, &o2)));
    r
}

fn texto_completo(filas: &[FilaTomas], o: &OpcionesTexto) -> String {
    filas
        .iter()
        .map(|f| texto_fila(f, o))
        .collect::<Vec<_>>()
        .join("\n")
}

fn pide_descripcion(b: &Bloque) -> bool {
    b.tipo == TipoBloque::ResumenPeriodo
        || b.columnas
            .as_ref()
            .is_some_and(|c| c.iter().any(|x| x == "descripcion"))
}

/// ¿Alguna fila lleva descripción? Si ninguna y no se exige, la columna no se imprime (se avisa aparte).
fn opciones_de(def: &Plantilla, b: &Bloque, filas: &[FilaTomas]) -> OpcionesTexto {
    let exigir = b.exigir_descripcion == Some(true) || def.exigir_descripcion == Some(true);
    let pide = pide_descripcion(b);
    let hay = filas.iter().any(|f| f.descripcion.is_some());
    OpcionesTexto {
        formato_es: def.formato_es == Some(true),
        descripcion: pide && (hay || exigir),
        exigir_descripcion: exigir,
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DecisionModo {
    pub modo: ModoEtiqueta,
    /// La tabla completa cabe (letra ≥ mínimo legible).
    pub cabe_completa: bool,
    /// El resumen cabe. Sólo se evalúa si la completa no cabe.
    pub cabe_resumen: bool,
    /// El modo elegido cabe: si es false, NO se puede imprimir (ni se recorta).
    pub cabe: bool,
    /// El resumen exige un bloque `codigo` (QR a la hoja A4) y la plantilla no lo tiene.
    pub sin_codigo: bool,
    pub motivo: String,
}

fn decidir_modo(def: &Plantilla, b: &Bloque, filas: &[FilaTomas]) -> DecisionModo {
    let o = opciones_de(def, b, filas);
    let pt0 = b.tam_pt.unwrap_or(def.fuente_base_pt);
    let hay_codigo = def.bloques.iter().any(|x| x.tipo == TipoBloque::Codigo);
    let forzado = if b.tipo == TipoBloque::ResumenPeriodo {
        ModoTabla::Resumen
    } else {
        b.modo.unwrap_or(ModoTabla::Completa)
    };
    let completa = ajustar_texto(&texto_completo(filas, &o), b.w, b.h, pt0, None);
    if forzado == ModoTabla::Completa || (forzado == ModoTabla::Auto && completa.cabe) {
        return DecisionModo {
            modo: ModoEtiqueta::Completa,
            cabe_completa: completa.cabe,
            cabe_resumen: false,
            cabe: completa.cabe,
            sin_codigo: false,
            motivo: if completa.cabe {
                "la tabla completa cabe"
            } else {
                "la tabla completa no cabe y el bloque no admite resumen"
            }
            .into(),
        };
    }
    let res = ajustar_texto(&lineas_resumen(filas, &o).join("\n"), b.w, b.h, pt0, None);
    DecisionModo {
        modo: ModoEtiqueta::Resumen,
        cabe_completa: completa.cabe,
        cabe_resumen: res.cabe,
        cabe: res.cabe,
        sin_codigo: !hay_codigo,
        motivo: if forzado == ModoTabla::Resumen {
            "modo resumen pedido"
        } else {
            "la tabla completa no cabe: se pasa al resumen por medicamento"
        }
        .into(),
    }
}

/// Decide qué modo de etiqueta usar: tabla completa si cabe; si no, resumen por medicamento (con todos los
/// lotes y el código a la hoja A4). NUNCA recorta: si ni el resumen cabe, `cabe:false` y la etiqueta no
/// es imprimible. Mira el primer bloque de tomas de la plantilla.
pub fn elegir_modo_etiqueta(plantilla: &Plantilla, tomas: &[TomaEntrada]) -> DecisionModo {
    let b = plantilla
        .bloques
        .iter()
        .find(|x| x.tipo == TipoBloque::TablaTomas || x.tipo == TipoBloque::ResumenPeriodo);
    let Some(b) = b else {
        return DecisionModo {
            modo: ModoEtiqueta::Completa,
            cabe_completa: false,
            cabe_resumen: false,
            cabe: false,
            sin_codigo: false,
            motivo: "la plantilla no tiene bloque de tomas".into(),
        };
    };
    let filas = filas_tabla_tomas(tomas);
    decidir_modo(plantilla, b, &filas)
}

// ───────────────────────── validación ─────────────────────────

fn validar_plancha(p: Option<&Value>, pagina: Option<&Map<String, Value>>) -> Vec<String> {
    let mut e: Vec<String> = Vec::new();
    let Some(p) = como_objeto(p) else {
        return vec!["plancha: debe ser un objeto o null".into()];
    };
    for k in [
        "ancho_etiqueta_mm",
        "alto_etiqueta_mm",
        "paso_h_mm",
        "paso_v_mm",
    ] {
        if !numero_de(p.get(k)).is_some_and(|v| v > 0.0) {
            e.push(format!("plancha.{k}: debe ser un número > 0"));
        }
    }
    for k in ["margen_sup_mm", "margen_izq_mm"] {
        if !numero_de(p.get(k)).is_some_and(|v| v >= 0.0) {
            e.push(format!("plancha.{k}: debe ser un número >= 0"));
        }
    }
    for k in ["filas", "columnas"] {
        if !es_entero(p.get(k)) || numero_de(p.get(k)).is_some_and(|v| v < 1.0) {
            e.push(format!("plancha.{k}: debe ser un entero >= 1"));
        }
    }
    if !e.is_empty() {
        return e;
    }
    let n = |k: &str| numero_de(p.get(k)).unwrap_or(f64::NAN);
    let (filas, columnas) = (n("filas"), n("columnas"));
    let (ancho, alto) = (n("ancho_etiqueta_mm"), n("alto_etiqueta_mm"));
    let (paso_h, paso_v) = (n("paso_h_mm"), n("paso_v_mm"));
    let (msup, mizq) = (n("margen_sup_mm"), n("margen_izq_mm"));
    if let Some(pl) = p.get("primera_libre") {
        let v = numero_de(Some(pl)).unwrap_or(f64::NAN);
        if !es_entero(Some(pl)) || v < 1.0 || v > filas * columnas {
            e.push(format!(
                "plancha.primera_libre: debe ser un entero entre 1 y {}",
                numero_js(filas * columnas)
            ));
        }
    }
    if paso_h + TOL < ancho && columnas > 1.0 {
        e.push("plancha: paso_h_mm menor que el ancho de la etiqueta (se solaparían)".into());
    }
    if paso_v + TOL < alto && filas > 1.0 {
        e.push("plancha: paso_v_mm menor que el alto de la etiqueta (se solaparían)".into());
    }
    let fin_x = mizq + (columnas - 1.0) * paso_h + ancho;
    let fin_y = msup + (filas - 1.0) * paso_v + alto;
    if fin_x > A4_ANCHO_MM + TOL {
        e.push(format!(
            "plancha: las etiquetas no caben en A4 (ancho {} mm > {} mm)",
            numero_js(redondear(fin_x)),
            numero_js(A4_ANCHO_MM)
        ));
    }
    if fin_y > A4_ALTO_MM + TOL {
        e.push(format!(
            "plancha: las etiquetas no caben en A4 (alto {} mm > {} mm)",
            numero_js(redondear(fin_y)),
            numero_js(A4_ALTO_MM)
        ));
    }
    if let Some(pg) = pagina {
        if let (Some(pa), Some(pal)) = (numero_de(pg.get("ancho_mm")), numero_de(pg.get("alto_mm")))
        {
            if (pa - ancho).abs() > 0.01 || (pal - alto).abs() > 0.01 {
                e.push("plancha: el tamaño de la página de la plantilla no coincide con el de la etiqueta de la plancha".into());
            }
        }
    }
    e
}

/// Errores que impiden usar la plantilla. Vacío = válida.
pub fn validar_plantilla(def: &Value) -> Vec<String> {
    let mut e: Vec<String> = Vec::new();
    let Some(def) = como_objeto(Some(def)) else {
        return vec!["la plantilla debe ser un objeto".into()];
    };
    let pg = como_objeto(def.get("pagina"));
    let mut ancho = f64::NAN;
    let mut alto = f64::NAN;
    match pg {
        None => e.push("pagina: falta".into()),
        Some(pg) => {
            match numero_de(pg.get("ancho_mm")) {
                Some(v) if v > 0.0 => ancho = v,
                _ => e.push("pagina.ancho_mm: debe ser un número > 0".into()),
            }
            match numero_de(pg.get("alto_mm")) {
                Some(v) if v > 0.0 => alto = v,
                _ => e.push("pagina.alto_mm: debe ser un número > 0".into()),
            }
            if let Some(o) = pg.get("orientacion") {
                if o != "vertical" && o != "horizontal" {
                    e.push("pagina.orientacion: debe ser «vertical» u «horizontal»".into());
                }
            }
        }
    }
    let (mut ms, mut md, mut mb, mut mi) = (0.0, 0.0, 0.0, 0.0);
    match def.get("margenes_mm") {
        Some(Value::Array(m))
            if m.len() == 4
                && m.iter()
                    .all(|n| numero_de(Some(n)).is_some_and(|v| v >= 0.0)) =>
        {
            let v: Vec<f64> = m
                .iter()
                .map(|n| numero_de(Some(n)).unwrap_or(0.0))
                .collect();
            (ms, md, mb, mi) = (v[0], v[1], v[2], v[3]);
        }
        _ => e.push("margenes_mm: debe ser [sup, der, inf, izq] con números >= 0".into()),
    }
    let ancho_util = ancho - mi - md;
    let alto_util = alto - ms - mb;
    if ancho_util.is_finite() && (ancho_util <= 0.0 || alto_util <= 0.0) {
        e.push("margenes_mm: no dejan área útil".into());
    }
    if !numero_de(def.get("fuente_base_pt")).is_some_and(|v| v > 0.0 && v <= TAM_PT_MAXIMO) {
        e.push(format!(
            "fuente_base_pt: debe ser un número entre 0 y {}",
            numero_js(TAM_PT_MAXIMO)
        ));
    }
    match def.get("plancha") {
        None | Some(Value::Null) => {}
        Some(p) => e.extend(validar_plancha(Some(p), pg)),
    }
    if def.get("formato_es").is_some_and(|v| !v.is_boolean()) {
        e.push("formato_es: debe ser true o false".into());
    }
    if def.get("fecha_corta").is_some_and(|v| !v.is_boolean()) {
        e.push("fecha_corta: debe ser true o false".into());
    }
    if def
        .get("exigirDescripcion")
        .is_some_and(|v| !v.is_boolean())
    {
        e.push("exigirDescripcion: debe ser true o false".into());
    }
    let Some(Value::Array(bloques)) = def.get("bloques") else {
        e.push("bloques: debe ser una lista".into());
        return e;
    };
    for (i, b) in bloques.iter().enumerate() {
        let id = format!("bloque {}", i + 1);
        let Some(b) = como_objeto(Some(b)) else {
            e.push(format!("{id}: debe ser un objeto"));
            continue;
        };
        let tipo = match b.get("tipo") {
            Some(Value::String(t)) if TIPOS.contains(&t.as_str()) => t.as_str(),
            otro => {
                e.push(format!("{id}: tipo desconocido «{}»", texto_js(otro)));
                continue;
            }
        };
        let mut geom_ok = true;
        for k in ["x", "y"] {
            if !numero_de(b.get(k)).is_some_and(|v| v >= 0.0) {
                e.push(format!("{id}: {k} debe ser un número >= 0"));
                geom_ok = false;
            }
        }
        for k in ["w", "h"] {
            if !numero_de(b.get(k)).is_some_and(|v| v > 0.0) {
                e.push(format!("{id}: {k} debe ser un número > 0"));
                geom_ok = false;
            }
        }
        if geom_ok && ancho_util.is_finite() {
            let n = |k: &str| numero_de(b.get(k)).unwrap_or(f64::NAN);
            let (x, y, w, h) = (n("x"), n("y"), n("w"), n("h"));
            if x + w > ancho_util + TOL {
                e.push(format!(
                    "{id}: se sale de la página por la derecha (x+w = {} > {} mm útiles)",
                    numero_js(redondear(x + w)),
                    numero_js(redondear(ancho_util))
                ));
            }
            if y + h > alto_util + TOL {
                e.push(format!(
                    "{id}: se sale de la página por abajo (y+h = {} > {} mm útiles)",
                    numero_js(redondear(y + h)),
                    numero_js(redondear(alto_util))
                ));
            }
        }
        if let Some(t) = b.get("tam_pt") {
            if !numero_de(Some(t)).is_some_and(|v| v > 0.0 && v <= TAM_PT_MAXIMO) {
                e.push(format!(
                    "{id}: tam_pt debe ser un número entre 0 y {}",
                    numero_js(TAM_PT_MAXIMO)
                ));
            }
        }
        if tipo == "texto" || tipo == "codigo" {
            match b.get("contenido") {
                Some(Value::String(c)) if !c.is_empty() => {
                    for v in variables_de(c) {
                        if !VARIABLES_PERMITIDAS.contains(&v.as_str()) {
                            e.push(format!("{id}: variable desconocida «{v}»"));
                        }
                    }
                }
                _ => e.push(format!("{id}: falta contenido")),
            }
        }
        if tipo == "codigo" {
            let ok = matches!(b.get("simbologia"), Some(Value::String(s)) if SIMBOLOGIAS.contains(&s.as_str()));
            if !ok {
                e.push(format!(
                    "{id}: simbología desconocida «{}»",
                    texto_js(b.get("simbologia"))
                ));
            }
        }
        if let Some(m) = b.get("modo") {
            let ok = matches!(m, Value::String(s) if MODOS.contains(&s.as_str()));
            if !ok {
                e.push(format!("{id}: modo desconocido «{}»", texto_js(Some(m))));
            }
            if tipo != "tabla_tomas" {
                e.push(format!("{id}: «modo» sólo es válido en tabla_tomas"));
            }
        }
        if b.get("exigirDescripcion").is_some_and(|v| !v.is_boolean()) {
            e.push(format!("{id}: exigirDescripcion debe ser true o false"));
        }
        if let Some(v) = b.get("borde") {
            if !v.is_boolean() {
                e.push(format!("{id}: borde debe ser true o false"));
            } else if tipo != "texto" {
                e.push(format!("{id}: «borde» sólo es válido en texto"));
            }
        }
        if tipo == "tabla_tomas" {
            if let Some(c) = b.get("columnas") {
                match c {
                    Value::Array(cs) => {
                        for c in cs {
                            let ok = matches!(c, Value::String(s) if COLUMNAS_TABLA.contains(&s.as_str()));
                            if !ok {
                                e.push(format!(
                                    "{id}: columna desconocida «{}»",
                                    texto_js(Some(c))
                                ));
                            }
                        }
                    }
                    _ => e.push(format!("{id}: columnas debe ser una lista")),
                }
            }
        }
    }
    e
}

/// Avisos NO bloqueantes: bloques que se solapan.
pub fn avisos_plantilla(def: &Value) -> Vec<String> {
    let mut a = Vec::new();
    let Some(Value::Array(bloques)) = como_objeto(Some(def)).and_then(|d| d.get("bloques")) else {
        return a;
    };
    // Sólo los bloques con geometría numérica; los números de los avisos son posiciones en ESTA lista (igual que en TS).
    let bs: Vec<[f64; 4]> = bloques
        .iter()
        .filter_map(|b| {
            let o = como_objeto(Some(b))?;
            Some([
                numero_de(o.get("x"))?,
                numero_de(o.get("y"))?,
                numero_de(o.get("w"))?,
                numero_de(o.get("h"))?,
            ])
        })
        .collect();
    for i in 0..bs.len() {
        for j in (i + 1)..bs.len() {
            let [px, py, pw, ph] = bs[i];
            let [qx, qy, qw, qh] = bs[j];
            let ox = min_js(px + pw, qx + qw) - max_js(px, qx);
            let oy = min_js(py + ph, qy + qh) - max_js(py, qy);
            if ox > TOL && oy > TOL {
                a.push(format!("los bloques {} y {} se solapan", i + 1, j + 1));
            }
        }
    }
    a
}

// ───────────────────────── plantilla de partida (doc 07) ─────────────────────────

/// Plantilla de docs/07 (100×150 mm) con las tres mejoras activadas: modo «auto» (tabla completa si
/// cabe, si no resumen por medicamento + código a la hoja A4), formato español y descripción física.
/// Es una plantilla de PARTIDA: la definitiva la guarda el usuario en `plantilla_etiqueta`.
/// (En TS es la constante `PLANTILLA_DOC07_RESUMIBLE`.)
pub fn plantilla_doc07_resumible() -> Plantilla {
    let texto = |x, y, w, h, c: &str| Bloque {
        contenido: Some(c.to_string()),
        ..Bloque::nuevo(TipoBloque::Texto, x, y, w, h)
    };
    Plantilla {
        pagina: Pagina {
            ancho_mm: 100.0,
            alto_mm: 150.0,
            orientacion: Some(Orientacion::Vertical),
        },
        plancha: None,
        margenes_mm: [3.0, 3.0, 3.0, 3.0],
        fuente_base_pt: 7.0,
        formato_es: Some(true),
        exigir_descripcion: None,
        fecha_corta: None,
        bloques: vec![
            Bloque {
                negrita: Some(true),
                ..texto(0.0, 0.0, 94.0, 8.0, "{{farmacia.nombre}} · {{farmacia.telefono}}")
            },
            Bloque {
                tam_pt: Some(10.0),
                ..texto(0.0, 9.0, 94.0, 6.0, "{{paciente.nombre_completo}}")
            },
            Bloque {
                modo: Some(ModoTabla::Auto),
                columnas: Some(
                    ["medicamento", "descripcion", "momentos", "lote_caducidad"]
                        .map(String::from)
                        .to_vec(),
                ),
                ..Bloque::nuevo(TipoBloque::TablaTomas, 0.0, 16.0, 94.0, 80.0)
            },
            Bloque::nuevo(TipoBloque::Aparte, 0.0, 98.0, 70.0, 20.0),
            Bloque {
                simbologia: Some(Simbologia::Qrcode),
                contenido: Some("{{preparacion.id_publico}}".into()),
                ..Bloque::nuevo(TipoBloque::Codigo, 74.0, 98.0, 20.0, 20.0)
            },
            texto(
                0.0,
                120.0,
                94.0,
                20.0,
                "Del {{periodo.inicio}} al {{periodo.fin}} · Caduca {{preparacion.caducidad}} · Prep. {{prep.iniciales}} / Val. {{val.iniciales}}",
            ),
        ],
    }
}

// ───────────────────────── plancha ─────────────────────────

/// Huecos libres de la PRIMERA hoja, por filas, respetando primera_libre
/// (1-based). Con `todas = true` devuelve los de una hoja completa.
/// fila y columna son 1-based; coordenadas en mm redondeadas a 0.01.
pub fn posiciones_plancha(plancha: &Plancha, todas: bool) -> Vec<PosicionPlancha> {
    let mut r = Vec::new();
    let mut f = 0.0;
    while f < plancha.filas {
        let mut c = 0.0;
        while c < plancha.columnas {
            r.push(PosicionPlancha {
                fila: f + 1.0,
                columna: c + 1.0,
                x_mm: redondear(plancha.margen_izq_mm + c * plancha.paso_h_mm),
                y_mm: redondear(plancha.margen_sup_mm + f * plancha.paso_v_mm),
            });
            c += 1.0;
        }
        f += 1.0;
    }
    if todas {
        return r;
    }
    let saltar = max_js(0.0, plancha.primera_libre.unwrap_or(1.0) - 1.0);
    let rango = rango_slice_js(r.len(), saltar, None);
    r[rango].to_vec()
}

// ───────────────────────── render ─────────────────────────

const ESTILO_BASE: &str = concat!(
    "html,body{margin:0;padding:0}body{font-family:Arial,Helvetica,sans-serif;color:#000}",
    ".etq{position:relative;overflow:hidden;box-sizing:border-box}",
    ".b{position:absolute;box-sizing:border-box;overflow:visible;line-height:1.2;white-space:pre-wrap;overflow-wrap:anywhere}",
    ".b.nocabe{outline:0.3mm solid #d00}",
    ".hoja{position:relative;width:210mm;height:297mm;overflow:hidden;page-break-after:always}",
    ".hoja>.etq{position:absolute}",
    "table.tomas{border-collapse:collapse;width:100%}table.tomas td{vertical-align:top;padding:0 0.5mm}"
);

/// Recuadro fino de un bloque de texto con `borde` (celdas de la cabecera de la tarjeta).
const CSS_BORDE: &str =
    "border:0.15mm solid #000;padding:0.5mm 0.9mm;display:flex;align-items:center;";
const RELLENO_BORDE_H_MM: f64 = 2.2;
const RELLENO_BORDE_V_MM: f64 = 1.4;

struct Fragmento {
    fragmento: String,
    cabe: bool,
    problemas: Vec<String>,
    faltan: Vec<String>,
    avisos: Vec<String>,
    /// true si hay un bloqueo que no es un dato faltante (unidades esperadas, resumen sin código…).
    bloqueado: bool,
    modo: Option<ModoEtiqueta>,
}

fn render_fragmento(def: &Plantilla, datos: &Value) -> Result<Fragmento, String> {
    let mut problemas: Vec<String> = Vec::new();
    let mut faltan: Vec<String> = Vec::new();
    let mut cabe = true;
    let ms = def.margenes_mm[0];
    let mi = def.margenes_mm[3];
    let mut partes: Vec<String> = Vec::new();
    fn anotar_faltan(faltan: &mut Vec<String>, fs: &[String]) {
        for f in fs {
            if !faltan.contains(f) {
                faltan.push(f.clone());
            }
        }
    }
    let mut avisos: Vec<String> = Vec::new();
    let mut bloqueado = false;
    let mut modo_usado: Option<ModoEtiqueta> = None;
    let fmt: Option<fn(&str) -> String> = if def.fecha_corta == Some(true) {
        Some(crate::etiqueta_blister::fecha_corta_es)
    } else if def.formato_es == Some(true) {
        Some(formatear_fecha_es)
    } else {
        None
    };
    let tomas_datos: Result<Vec<TomaEntrada>, String> = match datos.get("tomas") {
        Some(Value::Array(a)) => tomas_de_valor(a),
        _ => Ok(Vec::new()),
    };
    let mut hay_bloque_tomas = false;
    // La tabla de contenido de la tarjeta compara ella misma sus unidades con `unidadesEsperadas`.
    let hay_tabla_contenido = def
        .bloques
        .iter()
        .any(|b| b.tipo == TipoBloque::TablaContenido);

    for (i, b) in def.bloques.iter().enumerate() {
        let id = format!("bloque {}", i + 1);
        let pt0 = b.tam_pt.unwrap_or(def.fuente_base_pt);
        let pos = format!(
            "left:{};top:{};width:{};height:{}",
            mm(mi + b.x),
            mm(ms + b.y),
            mm(b.w),
            mm(b.h)
        );
        let medida: String;
        let interior: String;
        let mut extra = String::new();

        match b.tipo {
            TipoBloque::Texto | TipoBloque::Aparte => {
                let plano: String;
                let html: String;
                if b.tipo == TipoBloque::Texto {
                    let contenido = b.contenido.as_deref().unwrap_or("");
                    let crudo = resolver(contenido, datos, false, fmt);
                    anotar_faltan(&mut faltan, &crudo.faltan);
                    plano = crudo.texto;
                    html = resolver(contenido, datos, true, fmt).texto;
                } else {
                    // Lo que no es una lista de textos (o trae elementos que no son texto) se señala: un medicamento
                    // «aparte» descartado en silencio es un medicamento que falta en la etiqueta.
                    let bruto = match datos.get("aparte") {
                        Some(Value::Array(a)) => Some(a),
                        _ => None,
                    };
                    if bruto.is_none_or(|a| a.iter().any(|x| !x.is_null() && !x.is_string())) {
                        anotar_faltan(&mut faltan, &["aparte".to_string()]);
                    }
                    let aparte: Vec<&str> = bruto
                        .map(|a| {
                            a.iter()
                                .filter_map(|x| x.as_str())
                                .filter(|s| !sin_contenido(s))
                                .collect()
                        })
                        .unwrap_or_default();
                    plano = if aparte.is_empty() {
                        String::new()
                    } else {
                        format!("ADMINISTRAR APARTE: {}", aparte.join("; "))
                    };
                    html = escapar_html(&plano);
                }
                medida = plano;
                interior = html;
                if b.negrita == Some(true) {
                    extra.push_str("font-weight:bold;");
                }
                if b.borde == Some(true) {
                    extra.push_str(CSS_BORDE);
                }
            }
            TipoBloque::Codigo => {
                let contenido = b.contenido.as_deref().unwrap_or("");
                let crudo = resolver(contenido, datos, false, None);
                anotar_faltan(&mut faltan, &crudo.faltan);
                let html = resolver(contenido, datos, true, None).texto;
                let sim = escapar_html(
                    b.simbologia
                        .map(Simbologia::como_texto)
                        .unwrap_or("undefined"),
                );
                partes.push(format!(
                    "<div class=\"b\" data-codigo=\"{html}\" data-simbologia=\"{sim}\" style=\"{pos}\"></div>"
                ));
                continue;
            }
            TipoBloque::TablaContenido | TipoBloque::TablaFuera => {
                let t = if b.tipo == TipoBloque::TablaContenido {
                    let exigir =
                        b.exigir_descripcion == Some(true) || def.exigir_descripcion == Some(true);
                    crate::etiqueta_blister::pintar_tabla_contenido(b, pt0, datos, exigir)
                } else {
                    crate::etiqueta_blister::pintar_tabla_fuera(b, pt0, datos)
                };
                anotar_faltan(&mut faltan, &t.faltan);
                avisos.extend(t.avisos);
                if t.bloqueado {
                    bloqueado = true;
                }
                for p in t.problemas {
                    problemas.push(format!("{id}: {p}"));
                }
                if !t.cabe {
                    cabe = false;
                }
                partes.push(format!(
                    "<div class=\"b{}\" style=\"{pos};font-size:{}pt;white-space:normal\">{}</div>",
                    if t.cabe { "" } else { " nocabe" },
                    numero_js(t.tam_pt),
                    t.html
                ));
                continue;
            }
            TipoBloque::Logo => {
                let (img, aviso) = crate::etiqueta_blister::pintar_logo(datos);
                avisos.extend(aviso);
                partes.push(format!("<div class=\"b\" style=\"{pos}\">{img}</div>"));
                continue;
            }
            TipoBloque::TablaTomas | TipoBloque::ResumenPeriodo => {
                hay_bloque_tomas = true;
                let tomas = tomas_datos.clone()?;
                let filas = filas_tabla_tomas(&tomas);
                if filas.is_empty() {
                    faltan.push("tomas".into());
                }
                let dec = decidir_modo(def, b, &filas);
                let o = opciones_de(def, b, &filas);
                modo_usado = Some(dec.modo);
                for (k, f) in filas.iter().enumerate() {
                    if f.falta_traza {
                        anotar_faltan(&mut faltan, &[format!("tomas[{}].lote_caducidad", k + 1)]);
                    }
                    for x in celdas_fila(f, &o).faltan {
                        anotar_faltan(&mut faltan, &[format!("tomas[{}].{x}", k + 1)]);
                    }
                }
                // Descripción física: se avisa (sin bloquear) si la plantilla la pide y falta; con exigirDescripcion bloquea (arriba).
                if pide_descripcion(b) && !o.exigir_descripcion {
                    let mut sin: Vec<&str> = Vec::new();
                    for f in filas.iter().filter(|f| f.descripcion.is_none()) {
                        if !sin.contains(&f.medicamento.as_str()) {
                            sin.push(&f.medicamento);
                        }
                    }
                    if !sin.is_empty() {
                        avisos.push(format!("sin descripción física: {}", sin.join("; ")));
                    }
                }
                if dec.modo == ModoEtiqueta::Resumen {
                    if dec.sin_codigo {
                        bloqueado = true;
                        problemas.push(format!(
                            "{id}: el modo resumen necesita un bloque «codigo» con el enlace a la hoja A4"
                        ));
                    }
                    let lineas = lineas_resumen(&filas, &o);
                    medida = lineas.join("\n");
                    let cab = format!("<div><b>{}</b></div>", escapar_html(&lineas[0]));
                    interior = cab
                        + &lineas[1..]
                            .iter()
                            .map(|l| format!("<div>{}</div>", escapar_html(l)))
                            .collect::<String>();
                } else {
                    medida = texto_completo(&filas, &o);
                    let trs: String = filas
                        .iter()
                        .map(|f| {
                            let c = celdas_fila(f, &o);
                            let desc = if o.descripcion {
                                format!("<td>{}</td>", escapar_html(&c.descripcion))
                            } else {
                                String::new()
                            };
                            format!(
                                "<tr><td>{}</td><td>{}</td><td>{} ×{}</td>{desc}<td>Lote {} · Cad {}</td></tr>",
                                escapar_html(&c.fecha),
                                escapar_html(&c.momento),
                                escapar_html(&c.medicamento),
                                escapar_html(&c.unidades),
                                escapar_html(&c.lote),
                                escapar_html(&c.caducidad)
                            )
                        })
                        .collect();
                    interior = format!("<table class=\"tomas\"><tbody>{trs}</tbody></table>");
                }
            }
        }

        // Con recuadro, el texto dispone del interior (sin el relleno ni la línea).
        let (aw, ah) = if b.borde == Some(true) {
            (b.w - RELLENO_BORDE_H_MM, b.h - RELLENO_BORDE_V_MM)
        } else {
            (b.w, b.h)
        };
        let aj = ajustar_texto(&medida, aw, ah, pt0, None);
        if !aj.cabe {
            cabe = false;
            problemas.push(format!(
                "{id}: el texto no cabe ni con {} pt",
                numero_js(aj.tam_pt)
            ));
        }
        partes.push(format!(
            "<div class=\"b{}\" style=\"{pos};font-size:{}pt;{extra}\">{interior}</div>",
            if aj.cabe { "" } else { " nocabe" },
            numero_js(aj.tam_pt)
        ));
    }

    // Unidades esperadas (lo que dice la pauta): una etiqueta con tomas ausentes NO es imprimible.
    if let Some(esp) = datos.get("unidadesEsperadas") {
        match numero_de(Some(esp)).filter(|v| *v >= 0.0) {
            None => {
                bloqueado = true;
                problemas.push("unidadesEsperadas no es un número válido".into());
            }
            Some(_) if !hay_bloque_tomas && hay_tabla_contenido => {}
            Some(_) if !hay_bloque_tomas => {
                bloqueado = true;
                problemas.push(
                    "hay unidades esperadas pero la plantilla no tiene bloque de tomas: no se puede comprobar"
                        .into(),
                );
            }
            Some(esp) => {
                let tomas = tomas_datos.clone()?;
                let reales = unidades_en_tomas(&tomas);
                if (reales - esp).abs() > 1e-6 {
                    bloqueado = true;
                    problemas.push(format!(
                        "las tomas de la etiqueta suman {} unidades y la pauta esperaba {}: {}",
                        formatear_numero_es(redondear4(reales)),
                        formatear_numero_es(esp),
                        if reales < esp {
                            "faltan tomas"
                        } else {
                            "sobran tomas"
                        }
                    ));
                }
            }
        }
    } else if hay_bloque_tomas {
        // Añadido en la migración (seguridad del paciente, regla 1: ante la duda, bloquea). En el TS, sin
        // `unidadesEsperadas` la etiqueta se daba por imprimible sin comprobar que llevara todas las tomas: una
        // etiqueta a la que le faltaban unidades podía imprimirse. Ahora, si hay bloque de tomas y no llega lo
        // que espera la pauta, no se puede comprobar y la etiqueta NO es imprimible.
        bloqueado = true;
        problemas.push(
            "no se sabe cuántas unidades espera la pauta: no se puede comprobar que la etiqueta lleve todas las tomas"
                .into(),
        );
    }
    for f in &faltan {
        problemas.push(format!("falta el dato «{f}»"));
    }
    let estilo = format!(
        "width:{};height:{}",
        mm(def.pagina.ancho_mm),
        mm(def.pagina.alto_mm)
    );
    Ok(Fragmento {
        fragmento: format!(
            "<div class=\"etq\" style=\"{estilo}\">{}</div>",
            partes.join("")
        ),
        cabe,
        problemas,
        faltan,
        avisos,
        bloqueado,
        modo: modo_usado,
    })
}

fn documento(tam_ancho: f64, tam_alto: f64, cuerpo: &str) -> String {
    format!(
        "<!DOCTYPE html><html lang=\"es\"><head><meta charset=\"utf-8\"><title>Etiqueta</title><style>@page{{size:{} {};margin:0}}{ESTILO_BASE}</style></head><body>{cuerpo}</body></html>",
        mm(tam_ancho),
        mm(tam_alto)
    )
}

fn valor_plantilla(def: &Plantilla) -> Value {
    serde_json::to_value(def).unwrap_or(Value::Null)
}

/// HTML autocontenido de una etiqueta. `imprimible` exige: válida, cabe, sin faltantes.
/// `datos` es el `Record<string, unknown>` del TS (un valor que no es objeto se lee como objeto vacío).
pub fn renderizar_etiqueta(def: &Plantilla, datos: &Value) -> ResultadoRender {
    let errores = validar_plantilla(&valor_plantilla(def));
    let invalido = |problemas: Vec<String>| ResultadoRender {
        html: String::new(),
        cabe: false,
        problemas,
        faltan: Vec::new(),
        imprimible: false,
        avisos: Vec::new(),
        modo: None,
    };
    if !errores.is_empty() {
        return invalido(errores);
    }
    let r = match render_fragmento(def, datos) {
        Ok(r) => r,
        Err(e) => return invalido(vec![e]),
    };
    ResultadoRender {
        html: documento(def.pagina.ancho_mm, def.pagina.alto_mm, &r.fragmento),
        cabe: r.cabe,
        imprimible: r.cabe && r.faltan.is_empty() && !r.bloqueado,
        problemas: r.problemas,
        faltan: r.faltan,
        avisos: r.avisos,
        modo: r.modo,
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ResultadoPlancha {
    pub html: String,
    pub cabe: bool,
    pub problemas: Vec<String>,
    pub faltan: Vec<String>,
    pub imprimible: bool,
    pub avisos: Vec<String>,
    pub hojas: usize,
    pub etiquetas: usize,
}

/// Coloca una etiqueta por cada elemento de listaDatos en la plancha, desde
/// primera_libre, y pagina en hojas A4 cuando faltan huecos.
pub fn renderizar_plancha(
    def: &Plantilla,
    lista_datos: &[Value],
    plancha: &Plancha,
) -> ResultadoPlancha {
    let mut v = valor_plantilla(def);
    if let Value::Object(m) = &mut v {
        m.insert(
            "plancha".into(),
            serde_json::to_value(plancha).unwrap_or(Value::Null),
        );
    }
    let invalido = |problemas: Vec<String>| ResultadoPlancha {
        html: String::new(),
        cabe: false,
        problemas,
        faltan: Vec::new(),
        imprimible: false,
        avisos: Vec::new(),
        hojas: 0,
        etiquetas: 0,
    };
    let errores = validar_plantilla(&v);
    if !errores.is_empty() {
        return invalido(errores);
    }
    let completa = posiciones_plancha(plancha, true);
    let primera = posiciones_plancha(plancha, false);
    let mut problemas: Vec<String> = Vec::new();
    let mut faltan: Vec<String> = Vec::new();
    let mut cabe = true;
    let mut bloqueada = false;
    let mut avisos: Vec<String> = Vec::new();
    let mut hojas_html: Vec<String> = Vec::new();
    let mut n = 0;
    let mut idx_hoja = 0;
    while n < lista_datos.len() {
        let huecos = if idx_hoja == 0 { &primera } else { &completa };
        let mut hoja: Vec<String> = Vec::new();
        for h in huecos {
            if n >= lista_datos.len() {
                break;
            }
            let r = match render_fragmento(def, &lista_datos[n]) {
                Ok(r) => r,
                // En TS el TypeError aborta toda la plancha: no se imprime ninguna.
                Err(e) => return invalido(vec![format!("Etiqueta {}: {e}", n + 1)]),
            };
            n += 1;
            if !r.cabe {
                cabe = false;
            }
            if r.bloqueado {
                bloqueada = true;
            }
            for a in &r.avisos {
                avisos.push(format!("Etiqueta {n}: {a}"));
            }
            for p in &r.problemas {
                problemas.push(format!("Etiqueta {n}: {p}"));
            }
            for f in &r.faltan {
                if !faltan.contains(f) {
                    faltan.push(f.clone());
                }
            }
            let marco = r.fragmento.replacen(
                "class=\"etq\" style=\"",
                &format!(
                    "class=\"etq\" style=\"left:{};top:{};",
                    mm(h.x_mm),
                    mm(h.y_mm)
                ),
                1,
            );
            hoja.push(marco);
        }
        hojas_html.push(format!(
            "<section class=\"hoja\">{}</section>",
            hoja.join("")
        ));
        idx_hoja += 1;
    }
    if lista_datos.is_empty() {
        problemas.push("no hay etiquetas que imprimir".into());
    }
    ResultadoPlancha {
        html: documento(A4_ANCHO_MM, A4_ALTO_MM, &hojas_html.join("")),
        imprimible: !lista_datos.is_empty() && cabe && faltan.is_empty() && !bloqueada,
        cabe,
        problemas,
        faltan,
        avisos,
        hojas: hojas_html.len(),
        etiquetas: lista_datos.len(),
    }
}
