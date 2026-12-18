//! Port del antiguo `src/dominio/etiquetas-hoja.ts`: modos de impresión de la etiqueta del SPD (doc 07, §7.6).
//!
//! FUNCIONES PURAS: sin DOM, sin disco. Cálculo en milímetros y generación de HTML con `@page` y posiciones
//! absolutas en mm: lo impreso NO depende de los márgenes de la impresora (hay que imprimir con «Escala 100 %»
//! / «sin ajustar al tamaño de la página»).
//!
//!  A) `rollo`      — impresora de etiquetas: una etiqueta del tamaño del rollo configurado.
//!  B) `hoja`       — folio A4 con hoja de etiquetas adhesivas: rejilla configurable, con «primera
//!                    etiqueta libre» para reutilizar hojas empezadas.
//!  C) `ajustable`  — la etiqueta sobre un folio A4 con escala (25–200 %) y desplazamiento X/Y para
//!                    calibrar a la hoja que tenga la farmacia.
//!
//! Reglas de seguridad (CLAUDE.md, regla 1): ante la duda se BLOQUEA. Una rejilla que no cabe en el folio, una
//! etiqueta que no tiene el tamaño de su celda o una etiqueta ajustable que se saldría de la hoja NO se
//! imprimen: se devuelve `html: ''` y el motivo en `problemas`.

use std::sync::LazyLock;

use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::etiquetas::{
    como_objeto, es_entero, mm, numero_de, plantilla_doc07_resumible, posiciones_plancha,
    redondear, validar_plantilla, Bloque, ModoTabla, Orientacion, Pagina, Plancha, Plantilla,
    PosicionPlancha, Simbologia, TipoBloque, A4_ALTO_MM, A4_ANCHO_MM,
};
use crate::js::{max_js, min_js, numero_js, rango_slice_js};

// ───────────────────────── tipos ─────────────────────────

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ModoImpresion {
    Rollo,
    Hoja,
    Ajustable,
}

impl ModoImpresion {
    fn como_texto(self) -> &'static str {
        match self {
            ModoImpresion::Rollo => "rollo",
            ModoImpresion::Hoja => "hoja",
            ModoImpresion::Ajustable => "ajustable",
        }
    }
}

pub const MODOS_IMPRESION: [ModoImpresion; 3] = [
    ModoImpresion::Rollo,
    ModoImpresion::Hoja,
    ModoImpresion::Ajustable,
];

/// `NOMBRE_MODO` del TS.
pub fn nombre_modo(m: ModoImpresion) -> &'static str {
    match m {
        ModoImpresion::Rollo => "Impresora de etiquetas (rollo)",
        ModoImpresion::Hoja => "Folio con hoja de etiquetas",
        ModoImpresion::Ajustable => "Ajustable (folio A4)",
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RejillaHoja {
    pub columnas: f64,
    pub filas: f64,
    pub ancho_mm: f64,
    pub alto_mm: f64,
    pub margen_sup_mm: f64,
    pub margen_izq_mm: f64,
    pub separacion_h_mm: f64,
    pub separacion_v_mm: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PosicionLibre {
    pub fila: f64,
    pub columna: f64,
}

/// `{ anchoMm, altoMm }`: tamaño del rollo o de la etiqueta.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TamanoEtiqueta {
    pub ancho_mm: f64,
    pub alto_mm: f64,
}

/// `ConfigImpresion.ajustable`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Ajuste {
    pub escala_pct: f64,
    pub dx_mm: f64,
    pub dy_mm: f64,
}

/// `RejillaHoja & { primeraLibre }`: en JSON, los campos de la rejilla y `primeraLibre` al mismo nivel.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HojaImpresion {
    #[serde(flatten)]
    pub rejilla: RejillaHoja,
    pub primera_libre: PosicionLibre,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ConfigImpresion {
    pub modo: ModoImpresion,
    pub rollo: TamanoEtiqueta,
    pub hoja: HojaImpresion,
    pub ajustable: Ajuste,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PlantillaHoja {
    pub id: String,
    pub nombre: String,
    pub rejilla: RejillaHoja,
}

// ───────────────────────── constantes ─────────────────────────

pub const ESCALA_MIN_PCT: f64 = 25.0;
pub const ESCALA_MAX_PCT: f64 = 200.0;
/// Desplazamiento máximo (± mm) en el modo ajustable.
pub const DESPLAZAMIENTO_MAX_MM: f64 = 100.0;
pub const COPIAS_MAX: f64 = 100.0;
pub const ROLLO_MIN_MM: f64 = 20.0;
pub const ROLLO_MAX_MM: f64 = 300.0;
const TOL: f64 = 0.01;

/// `TAM_ETIQUETA_POR_DEFECTO`: el tamaño de página de la plantilla de partida (100×150).
pub fn tam_etiqueta_por_defecto() -> TamanoEtiqueta {
    let p = plantilla_doc07_resumible();
    TamanoEtiqueta {
        ancho_mm: p.pagina.ancho_mm,
        alto_mm: p.pagina.alto_mm,
    }
}

#[allow(clippy::too_many_arguments)]
fn rejilla(
    columnas: f64,
    filas: f64,
    ancho_mm: f64,
    alto_mm: f64,
    margen_sup_mm: f64,
    margen_izq_mm: f64,
    separacion_h_mm: f64,
    separacion_v_mm: f64,
) -> RejillaHoja {
    RejillaHoja {
        columnas,
        filas,
        ancho_mm,
        alto_mm,
        margen_sup_mm,
        margen_izq_mm,
        separacion_h_mm,
        separacion_v_mm,
    }
}

/// Plantillas de hoja de etiquetas habituales (EDITABLES: son sólo valores de partida; las medidas reales están
/// en la caja de la hoja). Sin marcas comerciales. (En TS es la constante `PLANTILLAS_HOJA`.)
pub fn plantillas_hoja() -> Vec<PlantillaHoja> {
    let p = |id: &str, nombre: &str, r: RejillaHoja| PlantillaHoja {
        id: id.into(),
        nombre: nombre.into(),
        rejilla: r,
    };
    vec![
        p(
            "3x7",
            "3×7 · 63,5×38,1 mm",
            rejilla(3.0, 7.0, 63.5, 38.1, 15.15, 7.2, 2.5, 0.0),
        ),
        p(
            "2x7",
            "2×7 · 99,1×38,1 mm",
            rejilla(2.0, 7.0, 99.1, 38.1, 15.15, 4.65, 2.5, 0.0),
        ),
        p(
            "2x4",
            "2×4 · 99,1×67,7 mm",
            rejilla(2.0, 4.0, 99.1, 67.7, 13.1, 4.65, 2.5, 0.0),
        ),
        p(
            "3x8",
            "3×8 · 70×36 mm",
            rejilla(3.0, 8.0, 70.0, 36.0, 4.5, 0.0, 0.0, 0.0),
        ),
    ]
}

/// `CONFIG_IMPRESION_POR_DEFECTO` del TS.
pub fn config_impresion_por_defecto() -> ConfigImpresion {
    ConfigImpresion {
        modo: ModoImpresion::Rollo,
        rollo: tam_etiqueta_por_defecto(),
        hoja: HojaImpresion {
            rejilla: plantillas_hoja()[0].rejilla.clone(),
            primera_libre: PosicionLibre {
                fila: 1.0,
                columna: 1.0,
            },
        },
        ajustable: Ajuste {
            escala_pct: 100.0,
            dx_mm: 0.0,
            dy_mm: 0.0,
        },
    }
}

// ───────────────────────── utilidades ─────────────────────────

fn nombre_mm(n: f64) -> String {
    numero_js(redondear(n)).replacen('.', ",", 1)
}

fn valor<T: Serialize>(x: &T) -> Value {
    serde_json::to_value(x).unwrap_or(Value::Null)
}

// ───────────────────────── validación ─────────────────────────

/// Motivos por los que la rejilla no sirve (lista vacía = válida). Comprueba que cabe en el folio A4.
pub fn validar_rejilla(r: &Value) -> Vec<String> {
    let Some(r) = como_objeto(Some(r)) else {
        return vec!["La hoja de etiquetas no es válida.".into()];
    };
    let mut e: Vec<String> = Vec::new();
    for (k, nombre, max) in [("columnas", "Columnas", 10.0), ("filas", "Filas", 30.0)] {
        let v = r.get(k);
        if !es_entero(v) || numero_de(v).is_some_and(|x| !(1.0..=max).contains(&x)) {
            e.push(format!(
                "{nombre}: debe ser un número entero entre 1 y {}.",
                numero_js(max)
            ));
        }
    }
    for (k, n) in [
        ("anchoMm", "Ancho de la etiqueta"),
        ("altoMm", "Alto de la etiqueta"),
    ] {
        if !numero_de(r.get(k)).is_some_and(|x| (5.0..=A4_ALTO_MM).contains(&x)) {
            e.push(format!(
                "{n}: debe estar entre 5 y {} mm.",
                numero_js(A4_ALTO_MM)
            ));
        }
    }
    for (k, n) in [
        ("margenSupMm", "Margen superior"),
        ("margenIzqMm", "Margen izquierdo"),
        ("separacionHMm", "Separación horizontal"),
        ("separacionVMm", "Separación vertical"),
    ] {
        if !numero_de(r.get(k)).is_some_and(|x| (0.0..=100.0).contains(&x)) {
            e.push(format!("{n}: debe estar entre 0 y 100 mm."));
        }
    }
    if !e.is_empty() {
        return e;
    }
    let n = |k: &str| numero_de(r.get(k)).unwrap_or(f64::NAN);
    let fin_x = n("margenIzqMm")
        + n("columnas") * n("anchoMm")
        + (n("columnas") - 1.0) * n("separacionHMm");
    let fin_y =
        n("margenSupMm") + n("filas") * n("altoMm") + (n("filas") - 1.0) * n("separacionVMm");
    if fin_x > A4_ANCHO_MM + TOL {
        e.push(format!(
            "La hoja no cabe en el folio: ocupa {} mm de ancho y el A4 mide {} mm.",
            nombre_mm(fin_x),
            numero_js(A4_ANCHO_MM)
        ));
    }
    if fin_y > A4_ALTO_MM + TOL {
        e.push(format!(
            "La hoja no cabe en el folio: ocupa {} mm de alto y el A4 mide {} mm.",
            nombre_mm(fin_y),
            numero_js(A4_ALTO_MM)
        ));
    }
    e
}

/// `validarPosicionLibre(p, r)`: `r` es `Pick<RejillaHoja, 'filas' | 'columnas'>`, aquí sus dos números.
pub fn validar_posicion_libre(p: &Value, filas: f64, columnas: f64) -> Vec<String> {
    let obj = como_objeto(Some(p));
    let Some(obj) = obj.filter(|o| es_entero(o.get("fila")) && es_entero(o.get("columna"))) else {
        return vec![
            "La primera etiqueta libre debe indicar fila y columna (números enteros).".into(),
        ];
    };
    let fila = numero_de(obj.get("fila")).unwrap_or(f64::NAN);
    let columna = numero_de(obj.get("columna")).unwrap_or(f64::NAN);
    let mut e = Vec::new();
    if fila < 1.0 || fila > filas {
        e.push(format!(
            "La fila de la primera etiqueta libre debe estar entre 1 y {}.",
            numero_js(filas)
        ));
    }
    if columna < 1.0 || columna > columnas {
        e.push(format!(
            "La columna de la primera etiqueta libre debe estar entre 1 y {}.",
            numero_js(columnas)
        ));
    }
    e
}

pub fn validar_ajustable(a: &Value) -> Vec<String> {
    let Some(a) = como_objeto(Some(a)) else {
        return vec!["El ajuste no es válido.".into()];
    };
    let mut e = Vec::new();
    if !numero_de(a.get("escalaPct"))
        .is_some_and(|x| (ESCALA_MIN_PCT..=ESCALA_MAX_PCT).contains(&x))
    {
        e.push(format!(
            "La escala debe estar entre {} % y {} %.",
            numero_js(ESCALA_MIN_PCT),
            numero_js(ESCALA_MAX_PCT)
        ));
    }
    for (k, n) in [
        ("dxMm", "El desplazamiento horizontal"),
        ("dyMm", "El desplazamiento vertical"),
    ] {
        if !numero_de(a.get(k)).is_some_and(|x| x.abs() <= DESPLAZAMIENTO_MAX_MM) {
            e.push(format!(
                "{n} debe estar entre −{} y {} mm.",
                numero_js(DESPLAZAMIENTO_MAX_MM),
                numero_js(DESPLAZAMIENTO_MAX_MM)
            ));
        }
    }
    e
}

pub fn validar_rollo(r: &Value) -> Vec<String> {
    let Some(r) = como_objeto(Some(r)) else {
        return vec!["El tamaño del rollo no es válido.".into()];
    };
    let mut e = Vec::new();
    for (k, n) in [
        ("anchoMm", "El ancho del rollo"),
        ("altoMm", "El alto de la etiqueta"),
    ] {
        if !numero_de(r.get(k)).is_some_and(|x| (ROLLO_MIN_MM..=ROLLO_MAX_MM).contains(&x)) {
            e.push(format!(
                "{n} debe estar entre {} y {} mm.",
                numero_js(ROLLO_MIN_MM),
                numero_js(ROLLO_MAX_MM)
            ));
        }
    }
    e
}

fn modo_de_valor(v: Option<&Value>) -> Option<ModoImpresion> {
    let s = v?.as_str()?;
    MODOS_IMPRESION.into_iter().find(|m| m.como_texto() == s)
}

/// Valida una configuración completa (lo que llega de Ajustes).
pub fn validar_config_impresion(c: &Value) -> Vec<String> {
    let Some(obj) = como_objeto(Some(c)) else {
        return vec!["La configuración de impresión no es válida.".into()];
    };
    let nulo = Value::Null;
    let campo = |k: &str| obj.get(k).unwrap_or(&nulo);
    let mut e = Vec::new();
    if modo_de_valor(obj.get("modo")).is_none() {
        e.push("El modo de impresión no es válido.".into());
    }
    e.extend(validar_rollo(campo("rollo")));
    let h = campo("hoja");
    let eh = validar_rejilla(h);
    let rejilla_ok = eh.is_empty();
    e.extend(eh);
    if let Some(ho) = como_objeto(Some(h)).filter(|_| rejilla_ok) {
        let filas = numero_de(ho.get("filas")).unwrap_or(f64::NAN);
        let columnas = numero_de(ho.get("columnas")).unwrap_or(f64::NAN);
        e.extend(validar_posicion_libre(
            ho.get("primeraLibre").unwrap_or(&nulo),
            filas,
            columnas,
        ));
    }
    e.extend(validar_ajustable(campo("ajustable")));
    e
}

/// Lee una configuración guardada con tolerancia: lo que falta o no vale vuelve al valor por defecto (una
/// configuración corrupta nunca impide imprimir; el modo por defecto es el rollo).
pub fn normalizar_config_impresion(raw: &Value) -> ConfigImpresion {
    let d = config_impresion_por_defecto();
    let Some(r) = como_objeto(Some(raw)) else {
        return d;
    };
    let num = |o: &Value, k: &str| numero_de(o.get(k)).unwrap_or(f64::NAN);
    let rollo = match r.get("rollo") {
        Some(v) if como_objeto(Some(v)).is_some() && validar_rollo(v).is_empty() => {
            TamanoEtiqueta {
                ancho_mm: num(v, "anchoMm"),
                alto_mm: num(v, "altoMm"),
            }
        }
        _ => d.rollo.clone(),
    };
    let ajustable = match r.get("ajustable") {
        Some(v) if como_objeto(Some(v)).is_some() && validar_ajustable(v).is_empty() => Ajuste {
            escala_pct: num(v, "escalaPct"),
            dx_mm: num(v, "dxMm"),
            dy_mm: num(v, "dyMm"),
        },
        _ => d.ajustable.clone(),
    };
    let mut hoja = d.hoja.clone();
    if let Some(h) = r.get("hoja") {
        if como_objeto(Some(h)).is_some() && validar_rejilla(h).is_empty() {
            let rej = rejilla(
                num(h, "columnas"),
                num(h, "filas"),
                num(h, "anchoMm"),
                num(h, "altoMm"),
                num(h, "margenSupMm"),
                num(h, "margenIzqMm"),
                num(h, "separacionHMm"),
                num(h, "separacionVMm"),
            );
            let pl = h.get("primeraLibre").unwrap_or(&Value::Null);
            let primera_libre = if validar_posicion_libre(pl, rej.filas, rej.columnas).is_empty() {
                PosicionLibre {
                    fila: num(pl, "fila"),
                    columna: num(pl, "columna"),
                }
            } else {
                PosicionLibre {
                    fila: 1.0,
                    columna: 1.0,
                }
            };
            hoja = HojaImpresion {
                rejilla: rej,
                primera_libre,
            };
        }
    }
    ConfigImpresion {
        modo: modo_de_valor(r.get("modo")).unwrap_or(d.modo),
        rollo,
        hoja,
        ajustable,
    }
}

// ───────────────────────── rejilla ─────────────────────────

/// `PosicionHoja` del TS: la misma forma que `PosicionPlancha`.
pub type PosicionHoja = PosicionPlancha;

fn a_plancha(r: &RejillaHoja) -> Plancha {
    Plancha {
        filas: r.filas,
        columnas: r.columnas,
        ancho_etiqueta_mm: r.ancho_mm,
        alto_etiqueta_mm: r.alto_mm,
        margen_sup_mm: r.margen_sup_mm,
        margen_izq_mm: r.margen_izq_mm,
        paso_h_mm: r.ancho_mm + r.separacion_h_mm,
        paso_v_mm: r.alto_mm + r.separacion_v_mm,
        primera_libre: None,
    }
}

/// Todas las posiciones de una hoja (por filas), en mm desde la esquina superior izquierda del folio.
pub fn posiciones_hoja(r: &RejillaHoja) -> Vec<PosicionHoja> {
    posiciones_plancha(&a_plancha(r), true)
}

/// Número de huecos de una hoja.
pub fn huecos_por_hoja(r: &RejillaHoja) -> f64 {
    r.filas * r.columnas
}

/// Índice 0-based de la posición (fila y columna 1-based).
pub fn indice_de_posicion(r: &RejillaHoja, p: &PosicionLibre) -> f64 {
    (p.fila - 1.0) * r.columnas + (p.columna - 1.0)
}

pub fn posicion_de_indice(r: &RejillaHoja, i: f64) -> PosicionLibre {
    PosicionLibre {
        fila: (i / r.columnas).floor() + 1.0,
        columna: (i % r.columnas) + 1.0,
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RepartoHojas {
    pub hojas: Vec<Vec<PosicionHoja>>,
    pub siguiente: PosicionLibre,
}

/// Reparte `copias` etiquetas en hojas: la primera hoja desde `primeraLibre`; las siguientes, desde el hueco 1
/// (hoja nueva). `siguiente` es la primera posición libre tras imprimir (si la última hoja queda llena, vuelve a
/// 1,1: la próxima impresión necesita una hoja nueva).
pub fn repartir_en_hojas(r: &RejillaHoja, primera: &PosicionLibre, copias: f64) -> RepartoHojas {
    let todas = posiciones_hoja(r);
    let n = huecos_por_hoja(r);
    let inicio = indice_de_posicion(r, primera);
    let mut hojas: Vec<Vec<PosicionHoja>> = Vec::new();
    let mut resto = max_js(0.0, copias.floor());
    let mut desde = inicio;
    // Guarda añadida en la migración: en el TS, una rejilla sin posiciones o un número de copias infinito
    // dejaban este bucle girando para siempre (en el backend eso congela el programa). `componer_impresion`
    // ya lo impide validando antes; aquí la función pública se protege sola y no reparte nada.
    if todas.is_empty() || !resto.is_finite() {
        resto = 0.0;
    }
    while resto > 0.0 {
        let hoja = todas[rango_slice_js(todas.len(), desde, Some(desde + resto))].to_vec();
        if hoja.is_empty() {
            break;
        }
        resto -= hoja.len() as f64;
        hojas.push(hoja);
        desde = 0.0;
    }
    let usadas_total = inicio + max_js(0.0, copias.floor());
    RepartoHojas {
        hojas,
        siguiente: posicion_de_indice(r, usadas_total % n),
    }
}

/// Primera posición libre después de imprimir `usadas` etiquetas empezando en `primera`.
pub fn siguiente_posicion_libre(
    r: &RejillaHoja,
    primera: &PosicionLibre,
    usadas: f64,
) -> PosicionLibre {
    repartir_en_hojas(r, primera, usadas).siguiente
}

/// Cuántas etiquetas libres quedan en la primera hoja desde `primera` (incluida).
pub fn libres_desde(r: &RejillaHoja, primera: &PosicionLibre) -> f64 {
    huecos_por_hoja(r) - indice_de_posicion(r, primera)
}

// ───────────────────────── plantilla para un tamaño dado ─────────────────────────

fn es_tamano_estandar(ancho: f64, alto: f64) -> bool {
    let t = tam_etiqueta_por_defecto();
    (ancho - t.ancho_mm).abs() < TOL && (alto - t.alto_mm).abs() < TOL
}

/// Plantilla de etiqueta para un tamaño distinto del estándar (100×150): la MISMA estructura (nombre, paciente,
/// tomas «auto», aparte, código a la hoja A4, pie) pensada para el espacio disponible. El código se mantiene
/// cuadrado. NO recorta: si lo que hay que decir no cabe, el motor de etiquetas lo marca y la etiqueta no es
/// imprimible.
pub fn plantilla_para_tamano(ancho_mm: f64, alto_mm: f64) -> Plantilla {
    if es_tamano_estandar(ancho_mm, alto_mm) {
        return plantilla_doc07_resumible();
    }
    let m = if ancho_mm >= 80.0 && alto_mm >= 55.0 {
        3.0
    } else {
        2.0
    };
    let w = redondear(ancho_mm - 2.0 * m);
    let h = redondear(alto_mm - 2.0 * m);
    let q = redondear(min_js(20.0, max_js(8.0, min_js(w * 0.25, h * 0.25))));
    let pie = if h >= 40.0 { 8.0 } else { 6.0 };
    let cabecera = if h >= 40.0 { 5.0 } else { 4.0 };
    let paciente = if h >= 40.0 { 6.0 } else { 5.0 };
    let y_tomas = cabecera + paciente + 0.5;
    let y_footer = redondear(h - pie - q - 0.5);
    let h_tomas = redondear(max_js(1.0, y_footer - y_tomas - 0.5));
    let texto = |y: f64, alto: f64, c: &str| Bloque {
        contenido: Some(c.into()),
        ..Bloque::nuevo(TipoBloque::Texto, 0.0, y, w, alto)
    };
    Plantilla {
        pagina: Pagina {
            ancho_mm,
            alto_mm,
            orientacion: Some(if ancho_mm > alto_mm {
                Orientacion::Horizontal
            } else {
                Orientacion::Vertical
            }),
        },
        plancha: None,
        margenes_mm: [m, m, m, m],
        fuente_base_pt: 6.0,
        formato_es: Some(true),
        exigir_descripcion: None,
        fecha_corta: None,
        bloques: vec![
            Bloque {
                negrita: Some(true),
                ..texto(0.0, cabecera, "{{farmacia.nombre}} · {{farmacia.telefono}}")
            },
            Bloque {
                tam_pt: Some(if h >= 40.0 { 9.0 } else { 8.0 }),
                negrita: Some(true),
                ..texto(cabecera, paciente, "{{paciente.nombre_completo}}")
            },
            Bloque {
                modo: Some(ModoTabla::Auto),
                columnas: Some(
                    ["medicamento", "descripcion", "momentos", "lote_caducidad"]
                        .map(String::from)
                        .to_vec(),
                ),
                ..Bloque::nuevo(TipoBloque::TablaTomas, 0.0, y_tomas, w, h_tomas)
            },
            Bloque::nuevo(TipoBloque::Aparte, 0.0, y_footer, redondear(w - q - 1.0), q),
            Bloque {
                simbologia: Some(Simbologia::Qrcode),
                contenido: Some("{{preparacion.id_publico}}".into()),
                ..Bloque::nuevo(TipoBloque::Codigo, redondear(w - q), y_footer, q, q)
            },
            texto(
                redondear(h - pie),
                pie,
                "Del {{periodo.inicio}} al {{periodo.fin}} · Caduca {{preparacion.caducidad}} · Prep. {{prep.iniciales}} / Val. {{val.iniciales}}",
            ),
        ],
    }
}

/// Errores de la plantilla compacta para un tamaño (vacío = geométricamente válida).
pub fn errores_plantilla_para_tamano(ancho: f64, alto: f64) -> Vec<String> {
    validar_plantilla(&valor(&plantilla_para_tamano(ancho, alto)))
}

/// Tamaño de etiqueta que hay que pedir al servicio según el modo: el rollo, la celda de la hoja o el tamaño
/// estándar (modo ajustable: se escala después). En TS `modo` vale `c.modo` por defecto.
pub fn tamano_de_etiqueta(c: &ConfigImpresion, modo: ModoImpresion) -> TamanoEtiqueta {
    match modo {
        ModoImpresion::Rollo => c.rollo.clone(),
        ModoImpresion::Hoja => TamanoEtiqueta {
            ancho_mm: c.hoja.rejilla.ancho_mm,
            alto_mm: c.hoja.rejilla.alto_mm,
        },
        ModoImpresion::Ajustable => tam_etiqueta_por_defecto(),
    }
}

// ───────────────────────── composición del HTML ─────────────────────────

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PartesDocumento {
    pub estilos: String,
    /// Contenido de la etiqueta (sin la marca de agua).
    pub etiqueta: String,
    /// Marca de agua («SIN VALIDAR», «ANULADA») si la lleva.
    pub marca: Option<String>,
    pub ancho_mm: f64,
    pub alto_mm: f64,
}

static RE_MARCA: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#"(?s)<div class="marca-agua">.*?</div>"#).expect("regex marca"));
static RE_TAM: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"@page\{size:([0-9.]+)mm ([0-9.]+)mm;margin:0\}").expect("regex tamaño")
});
static RE_CUERPO: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?s)<body>(.*)</body>").expect("regex cuerpo"));
static RE_ESTILO: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?s)<style>(.*?)</style>").expect("regex estilo"));
static RE_PAGE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"@page\{[^}]*\}").expect("regex page"));

/// `Number(texto)` de JavaScript para lo que casa con `[\d.]+` (NaN si no es un número).
fn numero_de_texto(t: &str) -> f64 {
    t.parse::<f64>().unwrap_or(f64::NAN)
}

/// Separa el documento de etiqueta que genera el motor en estilos, cuerpo, marca de agua y tamaño de página.
pub fn partes_documento(html: &str) -> Option<PartesDocumento> {
    let tam = RE_TAM.captures(html)?;
    let cuerpo = RE_CUERPO.captures(html)?;
    let cuerpo = cuerpo.get(1).map(|m| m.as_str()).unwrap_or("");
    let estilos: String = RE_ESTILO
        .captures_iter(html)
        .map(|c| RE_PAGE.replace_all(&c[1], "").into_owned())
        .collect();
    let marca = RE_MARCA.find(cuerpo).map(|m| m.as_str().to_string());
    Some(PartesDocumento {
        estilos,
        etiqueta: RE_MARCA.replacen(cuerpo, 1, "").into_owned(),
        marca,
        ancho_mm: numero_de_texto(&tam[1]),
        alto_mm: numero_de_texto(&tam[2]),
    })
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HtmlComponer {
    /// HTML listo para imprimir o guardar en PDF. Vacío si hay problemas bloqueantes.
    pub html: String,
    /// Tamaño de página (mm) con el que hay que imprimir o exportar: el mismo para vista previa, impresión y PDF.
    pub ancho_mm: f64,
    pub alto_mm: f64,
    pub paginas: usize,
    pub etiquetas: usize,
    pub problemas: Vec<String>,
    pub avisos: Vec<String>,
    /// Sólo modo hoja: primera posición libre tras imprimir.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub siguiente: Option<PosicionLibre>,
}

fn vacio(problemas: Vec<String>) -> HtmlComponer {
    HtmlComponer {
        html: String::new(),
        ancho_mm: 0.0,
        alto_mm: 0.0,
        paginas: 0,
        etiquetas: 0,
        problemas,
        avisos: Vec::new(),
        siguiente: None,
    }
}

fn css_pagina(ancho: f64, alto: f64) -> String {
    format!(
        "@page{{size:{} {};margin:0}}html,body{{margin:0;padding:0}}.pg{{position:relative;width:{};height:{};overflow:hidden;break-after:page;page-break-after:always}}.pg:last-child{{break-after:auto;page-break-after:auto}}.cel{{position:absolute;overflow:hidden}}",
        mm(ancho),
        mm(alto),
        mm(ancho),
        mm(alto)
    )
}

fn documento(
    titulo: &str,
    ancho: f64,
    alto: f64,
    estilos: &str,
    extra: &str,
    cuerpo: &str,
) -> String {
    format!(
        "<!DOCTYPE html><html lang=\"es\"><head><meta charset=\"utf-8\"><title>{titulo}</title><style>{estilos}{}{extra}</style></head><body>{cuerpo}</body></html>",
        css_pagina(ancho, alto)
    )
}

fn tam_coincide(p: &PartesDocumento, ancho: f64, alto: f64) -> bool {
    (p.ancho_mm - ancho).abs() < 0.05 && (p.alto_mm - alto).abs() < 0.05
}

fn copias_validas(copias: f64) -> Option<String> {
    if copias.is_finite() && copias.fract() == 0.0 && (1.0..=COPIAS_MAX).contains(&copias) {
        None
    } else {
        Some(format!(
            "El número de copias debe ser un entero entre 1 y {}.",
            numero_js(COPIAS_MAX)
        ))
    }
}

fn errores_hoja(h: &HojaImpresion) -> Vec<String> {
    let mut e = validar_rejilla(&valor(h));
    if e.is_empty() {
        e.extend(validar_posicion_libre(
            &valor(&h.primera_libre),
            h.rejilla.filas,
            h.rejilla.columnas,
        ));
    }
    e
}

/// Compone la página (o páginas) a imprimir a partir del documento de UNA etiqueta que genera el motor.
/// `copias` = cuántas etiquetas iguales se quieren (rollo: una página cada una; hoja: huecos consecutivos;
/// ajustable: siempre una). En TS `modo` vale `c.modo` y `copias` vale 1 por defecto.
pub fn componer_impresion(
    html_etiqueta: &str,
    c: &ConfigImpresion,
    modo: ModoImpresion,
    copias: f64,
) -> HtmlComponer {
    let Some(p) = partes_documento(html_etiqueta) else {
        return vacio(vec![
            "No se pudo leer la etiqueta que hay que colocar en la página.".into(),
        ]);
    };
    if let Some(err) = copias_validas(copias) {
        return vacio(vec![err]);
    }
    let marca = p.marca.clone().unwrap_or_default();
    let n_copias = copias as usize;

    match modo {
        ModoImpresion::Rollo => {
            let e = validar_rollo(&valor(&c.rollo));
            if !e.is_empty() {
                return vacio(e);
            }
            if !tam_coincide(&p, c.rollo.ancho_mm, c.rollo.alto_mm) {
                return vacio(vec![format!(
                    "La etiqueta ({}×{} mm) no tiene el tamaño del rollo ({}×{} mm).",
                    nombre_mm(p.ancho_mm),
                    nombre_mm(p.alto_mm),
                    nombre_mm(c.rollo.ancho_mm),
                    nombre_mm(c.rollo.alto_mm)
                )]);
            }
            let paginas: String = (0..n_copias)
                .map(|_| format!("<section class=\"pg\">{}</section>", p.etiqueta))
                .collect();
            HtmlComponer {
                html: documento(
                    "Etiqueta",
                    c.rollo.ancho_mm,
                    c.rollo.alto_mm,
                    &p.estilos,
                    "",
                    &(paginas + &marca),
                ),
                ancho_mm: c.rollo.ancho_mm,
                alto_mm: c.rollo.alto_mm,
                paginas: n_copias,
                etiquetas: n_copias,
                problemas: Vec::new(),
                avisos: Vec::new(),
                siguiente: None,
            }
        }
        ModoImpresion::Hoja => {
            let e = errores_hoja(&c.hoja);
            if !e.is_empty() {
                return vacio(e);
            }
            let r = &c.hoja.rejilla;
            if !tam_coincide(&p, r.ancho_mm, r.alto_mm) {
                return vacio(vec![format!(
                    "La etiqueta ({}×{} mm) no tiene el tamaño de la etiqueta de la hoja ({}×{} mm).",
                    nombre_mm(p.ancho_mm),
                    nombre_mm(p.alto_mm),
                    nombre_mm(r.ancho_mm),
                    nombre_mm(r.alto_mm)
                )]);
            }
            let reparto = repartir_en_hojas(r, &c.hoja.primera_libre, copias);
            let paginas: String = reparto
                .hojas
                .iter()
                .map(|hoja| {
                    let celdas: String = hoja
                        .iter()
                        .map(|pos| {
                            format!(
                                "<div class=\"cel\" data-fila=\"{}\" data-columna=\"{}\" style=\"left:{};top:{};width:{};height:{}\">{}</div>",
                                numero_js(pos.fila),
                                numero_js(pos.columna),
                                mm(pos.x_mm),
                                mm(pos.y_mm),
                                mm(r.ancho_mm),
                                mm(r.alto_mm),
                                p.etiqueta
                            )
                        })
                        .collect();
                    format!("<section class=\"pg\">{celdas}</section>")
                })
                .collect();
            HtmlComponer {
                html: documento(
                    "Etiquetas en hoja",
                    A4_ANCHO_MM,
                    A4_ALTO_MM,
                    &p.estilos,
                    "",
                    &(paginas + &marca),
                ),
                ancho_mm: A4_ANCHO_MM,
                alto_mm: A4_ALTO_MM,
                paginas: reparto.hojas.len(),
                etiquetas: n_copias,
                problemas: Vec::new(),
                avisos: Vec::new(),
                siguiente: Some(reparto.siguiente),
            }
        }
        ModoImpresion::Ajustable => {
            let e = validar_ajustable(&valor(&c.ajustable));
            if !e.is_empty() {
                return vacio(e);
            }
            let s = c.ajustable.escala_pct / 100.0;
            let (x, y) = (c.ajustable.dx_mm, c.ajustable.dy_mm);
            let (w, h) = (p.ancho_mm * s, p.alto_mm * s);
            let mut salidas: Vec<&str> = Vec::new();
            if x < -TOL {
                salidas.push("izquierda");
            }
            if y < -TOL {
                salidas.push("arriba");
            }
            if x + w > A4_ANCHO_MM + TOL {
                salidas.push("derecha");
            }
            if y + h > A4_ALTO_MM + TOL {
                salidas.push("abajo");
            }
            if !salidas.is_empty() {
                return vacio(vec![format!(
                    "Con esta escala y este desplazamiento la etiqueta se saldría de la hoja por {}: no se imprime para no cortarla.",
                    salidas.join(" y ")
                )]);
            }
            let cel = format!(
                "<div class=\"cel\" style=\"left:{};top:{};width:{};height:{};transform:scale({});transform-origin:0 0;overflow:visible\">{}</div>",
                mm(x),
                mm(y),
                mm(p.ancho_mm),
                mm(p.alto_mm),
                numero_js(redondear(s * 10000.0) / 10000.0),
                p.etiqueta
            );
            let avisos = if s < 0.85 {
                vec![format!(
                    "Escala del {} %: la letra más pequeña se ve a {} pt. Comprueba que se lee bien.",
                    numero_js(c.ajustable.escala_pct),
                    numero_js(redondear(6.0 * s))
                )]
            } else {
                Vec::new()
            };
            HtmlComponer {
                html: documento(
                    "Etiqueta ajustada",
                    A4_ANCHO_MM,
                    A4_ALTO_MM,
                    &p.estilos,
                    "",
                    &(format!("<section class=\"pg\">{cel}</section>") + &marca),
                ),
                ancho_mm: A4_ANCHO_MM,
                alto_mm: A4_ALTO_MM,
                paginas: 1,
                etiquetas: 1,
                problemas: Vec::new(),
                avisos,
                siguiente: None,
            }
        }
    }
}

// ───────────────────────── hoja de prueba ─────────────────────────

const ESTILO_PRUEBA: &str = concat!(
    "body{font-family:Arial,Helvetica,sans-serif;color:#000}.r{position:absolute;box-sizing:border-box;border:0.3mm solid #000}",
    ".t{position:absolute;font-size:6pt;line-height:1}.u{background:#ddd}.p{border-width:0.8mm}",
    ".lin{position:absolute;background:#000}"
);

/// Marcas de regla cada 10 mm en los bordes superior e izquierdo del folio (para comprobar que se imprime a escala 100 %).
fn reglas() -> String {
    let mut s = String::new();
    for v in (0..=200).step_by(10) {
        let largo = if v % 50 == 0 { 4.0 } else { 2.0 };
        let vf = f64::from(v);
        s += &format!(
            "<div class=\"lin\" style=\"left:{};top:0;width:0.2mm;height:{}\"></div>",
            mm(vf),
            mm(largo)
        );
        if v % 50 == 0 && v > 0 {
            s += &format!(
                "<div class=\"t\" style=\"left:{};top:4.5mm\">{v}</div>",
                mm(vf + 0.6)
            );
        }
    }
    for v in (10..=290).step_by(10) {
        let largo = if v % 50 == 0 { 4.0 } else { 2.0 };
        let vf = f64::from(v);
        s += &format!(
            "<div class=\"lin\" style=\"top:{};left:0;height:0.2mm;width:{}\"></div>",
            mm(vf),
            mm(largo)
        );
        if v % 50 == 0 {
            s += &format!(
                "<div class=\"t\" style=\"top:{};left:4.5mm\">{v}</div>",
                mm(vf + 0.6)
            );
        }
    }
    s
}

/// Hoja de prueba SIN datos de nadie, para comprobar la alineación antes de gastar etiquetas:
///  - rollo: marco del tamaño del rollo con diagonales;
///  - hoja: todos los huecos con su borde y su número (los ya usados, en gris) y la primera libre en negrita;
///  - ajustable: el recuadro de la etiqueta (tamaño estándar) con la escala y el desplazamiento actuales.
///
/// Tamaño de página igual al de la impresión real. En TS `modo` vale `c.modo` por defecto.
pub fn hoja_de_prueba(c: &ConfigImpresion, modo: ModoImpresion) -> HtmlComponer {
    let lista = |html: String, ancho: f64, alto: f64| HtmlComponer {
        html,
        ancho_mm: ancho,
        alto_mm: alto,
        paginas: 1,
        etiquetas: 0,
        problemas: Vec::new(),
        avisos: Vec::new(),
        siguiente: None,
    };
    match modo {
        ModoImpresion::Rollo => {
            let e = validar_rollo(&valor(&c.rollo));
            if !e.is_empty() {
                return vacio(e);
            }
            let (w, h) = (c.rollo.ancho_mm, c.rollo.alto_mm);
            let angulo = h.atan2(w) * 180.0 / std::f64::consts::PI;
            let diag = |a: u8| {
                let transform = if a == 1 {
                    format!("rotate({}deg)", numero_js(redondear(angulo)))
                } else {
                    format!(
                        "translateY({}) rotate({}deg)",
                        mm(h),
                        numero_js(redondear(-angulo))
                    )
                };
                format!(
                    "<div class=\"lin\" style=\"left:0;top:0;width:{};height:0.2mm;transform-origin:0 0;transform:{transform}\"></div>",
                    mm(w.hypot(h))
                )
            };
            let cuerpo = format!(
                "<section class=\"pg\"><div class=\"r p\" style=\"left:0;top:0;width:{};height:{}\"></div>{}{}<div class=\"t\" style=\"left:2mm;top:2mm;font-size:7pt\">Prueba · {}×{} mm</div></section>",
                mm(w),
                mm(h),
                diag(1),
                diag(2),
                nombre_mm(w),
                nombre_mm(h)
            );
            lista(
                documento("Hoja de prueba", w, h, ESTILO_PRUEBA, "", &cuerpo),
                w,
                h,
            )
        }
        ModoImpresion::Hoja => {
            let e = errores_hoja(&c.hoja);
            if !e.is_empty() {
                return vacio(e);
            }
            let r = &c.hoja.rejilla;
            let libre = indice_de_posicion(r, &c.hoja.primera_libre);
            let celdas: String = posiciones_hoja(r)
                .iter()
                .enumerate()
                .map(|(i, pos)| {
                    let i = i as f64;
                    let usada = i < libre;
                    let etiqueta = if usada {
                        " · usada"
                    } else if i == libre {
                        " · primera libre"
                    } else {
                        ""
                    };
                    format!(
                        "<div class=\"r{}\" style=\"left:{};top:{};width:{};height:{}\"><div class=\"t\" style=\"left:1.5mm;top:1.5mm;font-size:7pt{}\">{},{}{etiqueta}</div></div>",
                        if usada { " u" } else { "" },
                        mm(pos.x_mm),
                        mm(pos.y_mm),
                        mm(r.ancho_mm),
                        mm(r.alto_mm),
                        if i == libre { ";font-weight:bold" } else { "" },
                        numero_js(pos.fila),
                        numero_js(pos.columna)
                    )
                })
                .collect();
            let cuerpo = format!("<section class=\"pg\">{}{celdas}</section>", reglas());
            lista(
                documento(
                    "Hoja de prueba",
                    A4_ANCHO_MM,
                    A4_ALTO_MM,
                    ESTILO_PRUEBA,
                    "",
                    &cuerpo,
                ),
                A4_ANCHO_MM,
                A4_ALTO_MM,
            )
        }
        ModoImpresion::Ajustable => {
            let e = validar_ajustable(&valor(&c.ajustable));
            if !e.is_empty() {
                return vacio(e);
            }
            let s = c.ajustable.escala_pct / 100.0;
            let t = tam_etiqueta_por_defecto();
            let (w, h) = (t.ancho_mm * s, t.alto_mm * s);
            let (x, y) = (c.ajustable.dx_mm, c.ajustable.dy_mm);
            if x < -TOL || y < -TOL || x + w > A4_ANCHO_MM + TOL || y + h > A4_ALTO_MM + TOL {
                return vacio(vec![
                    "Con esta escala y este desplazamiento la etiqueta se saldría de la hoja."
                        .into(),
                ]);
            }
            let cuerpo = format!(
                "<section class=\"pg\">{}<div class=\"r p\" style=\"left:{};top:{};width:{};height:{}\"></div><div class=\"t\" style=\"left:{};top:{};font-size:7pt\">Escala {} % · X {} mm · Y {} mm</div></section>",
                reglas(),
                mm(x),
                mm(y),
                mm(w),
                mm(h),
                mm(x + 2.0),
                mm(y + 2.0),
                numero_js(redondear(c.ajustable.escala_pct)),
                numero_js(redondear(x)),
                numero_js(redondear(y))
            );
            lista(
                documento(
                    "Hoja de prueba",
                    A4_ANCHO_MM,
                    A4_ALTO_MM,
                    ESTILO_PRUEBA,
                    "",
                    &cuerpo,
                ),
                A4_ANCHO_MM,
                A4_ALTO_MM,
            )
        }
    }
}
