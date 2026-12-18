//! Etiquetas de la TARJETA de blíster semanal (cartón A4 con cazoleta de 4 tomas × 7 días): la etiqueta de
//! cabecera que se pega en la zona blanca de arriba y la tabla de contenido («Medicamento dentro de blíster»).
//!
//! FUNCIONES PURAS: formatos de lo impreso, filas de la tabla de contenido a partir de las tomas, las plantillas
//! predefinidas y el HTML de las tablas que pinta el motor de etiquetas (`etiquetas.rs`).
//!
//! Reglas (CLAUDE.md):
//!  - Nada se inventa: la posología sale de las tomas repartidas; la apariencia es la descripción física CONFIRMADA
//!    por el farmacéutico y, si no la hay, la celda dice «sin confirmar» (nunca un texto propuesto).
//!  - Nada se imprime en blanco: lo que falta se marca «⟦…⟧» y bloquea la impresión.
//!  - El nombre del medicamento es lo ÚNICO que se recorta («…») cuando no cabe: se avisa, y si dos medicamentos
//!    distintos quedasen con el mismo nombre recortado, la etiqueta NO se imprime (se confundirían).
//!  - Marcas: «SP» si precisa, «DE» dosis especial (la dosis no es la misma todos los días de la tarjeta),
//!    «*» medicamento saltado (no se puso en el alvéolo que le tocaba).

use std::collections::HashMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::etiquetas::{
    ajustar_texto, escapar_html, formatear_numero_es, mm, Bloque, Orientacion, Pagina, Plantilla,
    TipoBloque, INTERLINEADO, PT_MM,
};
use crate::js::{numero_js, partes_fecha_ascii, trim_js};

// ───────────────────────── formatos ─────────────────────────

/// Fecha ISO (aaaa-mm-dd, o el principio de una fecha y hora ISO) → dd/mm/aa. Lo que no es una fecha válida se
/// devuelve TAL CUAL: un dato raro tiene que verse raro.
pub fn fecha_corta_es(t: &str) -> String {
    let base = if t.len() > 10 && t.is_char_boundary(10) {
        let resto = &t[10..];
        if resto.starts_with('T') || resto.starts_with(' ') {
            &t[..10]
        } else {
            t
        }
    } else {
        t
    };
    match partes_fecha_ascii(base) {
        Some((a, m, d)) if (1..=12).contains(&m) && (1..=31).contains(&d) && base.len() == 10 => {
            format!("{d:02}/{m:02}/{:02}", a.rem_euclid(100))
        }
        _ => t.to_string(),
    }
}

/// Caducidad (aaaa-mm-dd o aaaa-mm) → MM/AA. Lo que no tiene esa forma se devuelve tal cual.
pub fn caducidad_mm_aa(t: &str) -> String {
    let b = t.as_bytes();
    let digitos =
        |r: std::ops::Range<usize>| r.clone().all(|i| b.get(i).is_some_and(u8::is_ascii_digit));
    let forma = (b.len() == 7 || (b.len() == 10 && b[7] == b'-' && digitos(8..10)))
        && digitos(0..4)
        && b[4] == b'-'
        && digitos(5..7);
    if !forma {
        return t.to_string();
    }
    let mes: u32 = t[5..7].parse().unwrap_or(0);
    if !(1..=12).contains(&mes) {
        return t.to_string();
    }
    format!("{}/{}", &t[5..7], &t[2..4])
}

/// Posología «1-0-0-0»: unidades por toma en el orden de las columnas (desayuno-comida-cena-noche), con coma
/// decimal («0,5»). Un valor no válido (negativo, NaN) sale como «?» para que se vea.
pub fn posologia_guiones(unidades: &[f64]) -> String {
    unidades
        .iter()
        .map(|u| {
            if !u.is_finite() || *u < 0.0 {
                "?".to_string()
            } else {
                formatear_numero_es(*u)
            }
        })
        .collect::<Vec<_>>()
        .join("-")
}

/// Recorta `texto` a `max` caracteres con «…» al final si no cabe (el «…» cuenta como uno). `max` < 2 deja «…».
pub fn recortar_con_puntos(texto: &str, max: usize) -> (String, bool) {
    let t = trim_js(texto);
    let n = t.chars().count();
    if n <= max {
        return (t.to_string(), false);
    }
    let corte: String = t.chars().take(max.saturating_sub(1)).collect();
    (format!("{}…", corte.trim_end()), true)
}

/// Ancho aproximado de un carácter en Arial/Helvetica, en em (fracción del tamaño de letra), redondeado HACIA
/// ARRIBA: así el recorte se queda corto antes que desbordar la celda.
pub fn ancho_caracter_em(c: char) -> f64 {
    match c {
        ' ' => 0.3,
        'i' | 'j' | 'l' | 'I' | '.' | ',' | ';' | ':' | '\'' | '|' | '!' => 0.3,
        'f' | 't' | 'r' | '(' | ')' | '[' | ']' | '/' | '-' => 0.38,
        'm' | 'w' => 0.86,
        'M' | 'W' => 0.88,
        '%' => 0.9,
        c if c.is_ascii_digit() => 0.58,
        c if c.is_uppercase() => 0.72,
        _ => 0.56,
    }
}

/// Ancho estimado (mm) de `texto` a `pt` puntos.
pub fn ancho_texto_mm(texto: &str, pt: f64) -> f64 {
    texto.chars().map(ancho_caracter_em).sum::<f64>() * pt * PT_MM
}

/// Recorta `texto` para que quepa en `ancho_mm` a `pt` puntos, con «…» al final si hace falta. Devuelve el texto y
/// si se ha recortado. Siempre deja al menos 3 caracteres antes del «…».
pub fn recortar_a_ancho(texto: &str, ancho_mm: f64, pt: f64) -> (String, bool) {
    let t = trim_js(texto);
    if ancho_texto_mm(t, pt) <= ancho_mm + 1e-9 {
        return (t.to_string(), false);
    }
    let disponible = ancho_mm - ancho_caracter_em('…') * pt * PT_MM;
    let mut usado = 0.0;
    let mut corte = String::new();
    for c in t.chars() {
        let a = ancho_caracter_em(c) * pt * PT_MM;
        if usado + a > disponible + 1e-9 && corte.chars().count() >= 3 {
            break;
        }
        usado += a;
        corte.push(c);
    }
    (format!("{}…", corte.trim_end()), true)
}

/// «Apellidos, Nombre» (sin dobles espacios; un apellido vacío no deja huecos).
pub fn apellidos_nombre(nombre: &str, apellido1: &str, apellido2: Option<&str>) -> String {
    let apellidos: Vec<&str> = [Some(apellido1), apellido2]
        .into_iter()
        .flatten()
        .map(trim_js)
        .filter(|s| !s.is_empty())
        .collect();
    let nombre = trim_js(nombre);
    match (apellidos.is_empty(), nombre.is_empty()) {
        (true, _) => nombre.to_string(),
        (false, true) => apellidos.join(" "),
        (false, false) => format!("{}, {nombre}", apellidos.join(" ")),
    }
}

const DIAS_CORTOS: [&str; 7] = ["Lun", "Mar", "Mié", "Jue", "Vie", "Sáb", "Dom"];

/// Qué fecha va en cada fila del cartón, de arriba abajo: «Lun 21/12 · Mar 22/12 · Mié — · …». Las filas sin
/// toma (periodo más corto que la tarjeta) dicen «—» para que se vea que esa fila va vacía.
pub fn texto_filas_dias(filas: &[crate::disposicion_blister::FilaBlister]) -> String {
    filas
        .iter()
        .map(|f| {
            let dia = f
                .dia_semana
                .and_then(|d| usize::try_from(d - 1).ok())
                .and_then(|i| DIAS_CORTOS.get(i))
                .copied()
                .unwrap_or("?");
            match &f.fecha {
                Some(fe) => {
                    let c = fecha_corta_es(fe);
                    format!("{dia} {}", c.get(..5).unwrap_or(&c))
                }
                None => format!("{dia} —"),
            }
        })
        .collect::<Vec<_>>()
        .join(" · ")
}

// ───────────────────────── marcas y filas ─────────────────────────

/// Signo que acompaña a un medicamento en la etiqueta.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum MarcaEtiqueta {
    /// Si precisa.
    #[serde(rename = "SP")]
    SiPrecisa,
    /// Dosis especial: la dosis no es la misma todos los días de la tarjeta.
    #[serde(rename = "DE")]
    DosisEspecial,
    /// Medicamento saltado: no se puso en un alvéolo que le tocaba.
    #[serde(rename = "*")]
    Saltado,
}

impl MarcaEtiqueta {
    pub fn signo(self) -> &'static str {
        match self {
            MarcaEtiqueta::SiPrecisa => "SP",
            MarcaEtiqueta::DosisEspecial => "DE",
            MarcaEtiqueta::Saltado => "*",
        }
    }
}

/// Leyenda de signos impresa en la etiqueta.
pub const LEYENDA_SIGNOS: &str = "Si precisa (SP), Dosis especial (DE), Medicamento saltado (*)";

/// Avisos genéricos de conservación (sin marca ni cita de normas).
pub const AVISOS_CONSERVACION: &str = "Mantener fuera de la vista y del alcance de los niños. Conservar en lugar fresco, seco y protegido de la luz. Manipular según las instrucciones facilitadas. Ante cualquier duda o cambio en la medicación, consulte a su farmacéutico.";

/// Una toma de la tarjeta, tal como se repartió (una por medicamento, día y momento; varias si hay varios lotes).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TomaTarjeta {
    /// Qué agrupa una fila de la tabla: el tratamiento.
    pub clave: i64,
    pub nombre: String,
    pub fecha: String,
    pub momento_id: i64,
    pub unidades: f64,
    pub lote: String,
    pub caducidad: String,
    /// Descripción física CONFIRMADA; `None` si no la hay.
    #[serde(default)]
    pub descripcion: Option<String>,
    /// La toma se saltó (no se puso en el alvéolo).
    #[serde(default)]
    pub saltado: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LoteCad {
    pub lote: String,
    pub caducidad: String,
}

/// Una fila de «Medicamento dentro de blíster».
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FilaContenido {
    pub medicamento: String,
    /// «1-0-0-0» o «variable».
    pub posologia: String,
    /// Descripción física confirmada; `None` = sin confirmar.
    pub apariencia: Option<String>,
    pub lotes: Vec<LoteCad>,
    pub marcas: Vec<MarcaEtiqueta>,
    /// Unidades de este medicamento en la tarjeta (para comprobar que no falta ninguna).
    pub unidades: f64,
}

/// Una fila de «Medicamento fuera de blíster».
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FilaFuera {
    pub medicamento: String,
    pub posologia: String,
    #[serde(default)]
    pub marcas: Vec<MarcaEtiqueta>,
}

pub const POSOLOGIA_VARIABLE: &str = "variable";

/// Filas de la tabla de contenido de UNA tarjeta.
///  - `momentos`: ids de las tomas en el orden de las columnas impresas (desayuno, comida, cena, noche);
///  - `fechas`: los días que lleva la tarjeta (filas con fecha).
///
/// La posología es la misma todos los días → «1-0-0-0»; si hay días sin toma → la misma con «DE»; si cambia de
/// un día a otro → «variable» con «DE». Una toma de otro momento o de un día fuera de la tarjeta es un error (no
/// se reparte a ojo). Todos los lotes del medicamento salen, sin repetir el par lote+caducidad.
pub fn filas_contenido(
    tomas: &[TomaTarjeta],
    momentos: &[i64],
    fechas: &[String],
) -> Result<Vec<FilaContenido>, String> {
    if momentos.is_empty() {
        return Err("No hay tomas (columnas) definidas para la tarjeta.".into());
    }
    let mut orden: Vec<i64> = Vec::new();
    let mut por_clave: HashMap<i64, Vec<&TomaTarjeta>> = HashMap::new();
    for t in tomas {
        if !momentos.contains(&t.momento_id) {
            return Err(format!(
                "La toma de «{}» del {} es de un momento que no está en las columnas de la tarjeta.",
                t.nombre, t.fecha
            ));
        }
        if !fechas.contains(&t.fecha) {
            return Err(format!(
                "La toma de «{}» del {} no cae en ningún día de esta tarjeta.",
                t.nombre, t.fecha
            ));
        }
        if !por_clave.contains_key(&t.clave) {
            orden.push(t.clave);
        }
        por_clave.entry(t.clave).or_default().push(t);
    }
    let mut filas = Vec::new();
    for clave in orden {
        let ts = &por_clave[&clave];
        let nombre = trim_js(&ts[0].nombre).to_string();
        // Vector de unidades por momento para cada día de la tarjeta.
        let vectores: Vec<Vec<f64>> = fechas
            .iter()
            .map(|f| {
                momentos
                    .iter()
                    .map(|m| {
                        ts.iter()
                            .filter(|t| &t.fecha == f && t.momento_id == *m)
                            .map(|t| t.unidades)
                            .sum::<f64>()
                    })
                    .collect()
            })
            .collect();
        let con_toma: Vec<&Vec<f64>> = vectores
            .iter()
            .filter(|v| v.iter().any(|u| *u != 0.0))
            .collect();
        let mut marcas = Vec::new();
        let iguales = con_toma.iter().all(|v| {
            v.iter()
                .zip(con_toma[0].iter())
                .all(|(a, b)| (a - b).abs() < 1e-9)
        });
        let posologia = if iguales {
            if con_toma.len() < vectores.len() {
                marcas.push(MarcaEtiqueta::DosisEspecial);
            }
            posologia_guiones(con_toma[0])
        } else {
            marcas.push(MarcaEtiqueta::DosisEspecial);
            POSOLOGIA_VARIABLE.to_string()
        };
        if ts.iter().any(|t| t.saltado) {
            marcas.push(MarcaEtiqueta::Saltado);
        }
        let mut lotes: Vec<LoteCad> = Vec::new();
        for t in ts {
            let l = LoteCad {
                lote: trim_js(&t.lote).to_string(),
                caducidad: trim_js(&t.caducidad).to_string(),
            };
            if !lotes.contains(&l) {
                lotes.push(l);
            }
        }
        // Apariencia: sólo si TODAS las tomas tienen descripción confirmada (si una caja no la tiene, no se da
        // por buena la de otra).
        let apariencia = if ts.iter().all(|t| {
            t.descripcion
                .as_deref()
                .is_some_and(|d| !trim_js(d).is_empty())
        }) {
            let mut ds: Vec<String> = Vec::new();
            for t in ts {
                let d = trim_js(t.descripcion.as_deref().unwrap_or("")).to_string();
                if !ds.contains(&d) {
                    ds.push(d);
                }
            }
            Some(ds.join(" / "))
        } else {
            None
        };
        filas.push(FilaContenido {
            medicamento: nombre,
            posologia,
            apariencia,
            lotes,
            marcas,
            unidades: ts.iter().map(|t| t.unidades).sum(),
        });
    }
    Ok(filas)
}

// ───────────────────────── tablas (las pinta el motor de etiquetas) ─────────────────────────

pub(crate) const TEXTO_SIN_CONFIRMAR: &str = "sin confirmar";
const TAM_MINIMO_TABLA: f64 = 6.0;
/// Relleno vertical de cada fila de tabla (mm, arriba + abajo).
const RELLENO_FILA_MM: f64 = 0.8;
/// Relleno horizontal de cada celda (mm, izquierda + derecha).
const RELLENO_CELDA_MM: f64 = 1.2;

/// Lo que devuelve el pintado de una tabla al motor.
pub(crate) struct TablaPintada {
    pub html: String,
    pub tam_pt: f64,
    pub cabe: bool,
    pub faltan: Vec<String>,
    pub avisos: Vec<String>,
    pub problemas: Vec<String>,
    pub bloqueado: bool,
}

fn texto(v: Option<&Value>) -> String {
    match v {
        Some(Value::String(s)) => trim_js(s).to_string(),
        Some(Value::Number(n)) => n.as_f64().map(numero_js).unwrap_or_default(),
        _ => String::new(),
    }
}

fn marcas_de(v: Option<&Value>) -> Result<Vec<MarcaEtiqueta>, ()> {
    match v {
        None | Some(Value::Null) => Ok(Vec::new()),
        Some(x) => serde_json::from_value(x.clone()).map_err(|_| ()),
    }
}

fn lineas(t: &str, ancho_mm: f64, pt: f64) -> f64 {
    let a = ajustar_texto(t, ancho_mm.max(0.5), 1e9, pt, Some(pt));
    a.lineas.max(1) as f64
}

fn alto_linea(pt: f64) -> f64 {
    pt * PT_MM * INTERLINEADO
}

fn marcas_html(m: &[MarcaEtiqueta]) -> String {
    let t = texto_marcas(m);
    if t.is_empty() {
        return t;
    }
    format!(" <b>{}</b>", escapar_html(t.trim_start()))
}

/// « (DE, *)»: las marcas tal como se imprimen tras el nombre (vacío si no hay).
pub fn texto_marcas(m: &[MarcaEtiqueta]) -> String {
    if m.is_empty() {
        return String::new();
    }
    let s: Vec<&str> = m.iter().map(|x| x.signo()).collect();
    format!(" ({})", s.join(", "))
}

/// Columnas de «Medicamento dentro de blíster» (fracción del ancho).
const COLS_CONTENIDO: [(&str, f64); 5] = [
    ("Medicamento", 0.40),
    ("Posología", 0.12),
    ("Apariencia", 0.26),
    ("Lote", 0.13),
    ("Cad", 0.09),
];

const CSS_TABLA: &str = "border-collapse:collapse;width:100%;table-layout:fixed";

fn celda_css(ancho_mm: f64) -> String {
    format!(
        "box-sizing:border-box;border:0.15mm solid #000;padding:0.4mm 0.6mm;vertical-align:top;width:{};overflow:hidden;white-space:pre-wrap;overflow-wrap:anywhere",
        mm(ancho_mm)
    )
}

/// Tabla «Medicamento dentro de blíster» a partir de `datos.contenido`. Reduce la letra hasta que cabe; el nombre
/// del medicamento (sólo él) se recorta con «…» a una línea.
pub(crate) fn pintar_tabla_contenido(
    b: &Bloque,
    pt0: f64,
    datos: &Value,
    exigir_descripcion: bool,
) -> TablaPintada {
    let mut r = TablaPintada {
        html: String::new(),
        tam_pt: pt0,
        cabe: true,
        faltan: Vec::new(),
        avisos: Vec::new(),
        problemas: Vec::new(),
        bloqueado: false,
    };
    let Some(Value::Array(lista)) = datos.get("contenido") else {
        r.faltan.push("contenido".into());
        r.html = escapar_html("⟦contenido⟧");
        return r;
    };
    if lista.is_empty() {
        r.faltan.push("contenido".into());
    }
    struct F {
        nombre: String,
        posologia: String,
        apariencia: Option<String>,
        lotes: Vec<(String, String)>,
        marcas: Vec<MarcaEtiqueta>,
        unidades: f64,
    }
    let mut filas: Vec<F> = Vec::new();
    for (i, v) in lista.iter().enumerate() {
        let n = i + 1;
        let Some(o) = v.as_object() else {
            r.faltan.push(format!("contenido[{n}]"));
            continue;
        };
        let nombre = texto(o.get("medicamento"));
        if nombre.is_empty() {
            r.faltan.push(format!("contenido[{n}].medicamento"));
        }
        let posologia = texto(o.get("posologia"));
        if posologia.is_empty() {
            r.faltan.push(format!("contenido[{n}].posologia"));
        }
        let apariencia = Some(texto(o.get("apariencia"))).filter(|s| !s.is_empty());
        if apariencia.is_none() {
            if exigir_descripcion {
                r.faltan.push(format!("contenido[{n}].apariencia"));
            } else {
                r.avisos.push(format!(
                    "Apariencia sin confirmar: {}",
                    if nombre.is_empty() {
                        "⟦medicamento⟧"
                    } else {
                        &nombre
                    }
                ));
            }
        }
        let mut lotes = Vec::new();
        match o.get("lotes") {
            Some(Value::Array(ls)) if !ls.is_empty() => {
                for l in ls {
                    let lote = texto(l.get("lote"));
                    let cad = texto(l.get("caducidad"));
                    if lote.is_empty() {
                        r.faltan.push(format!("contenido[{n}].lote"));
                    }
                    if cad.is_empty() {
                        r.faltan.push(format!("contenido[{n}].caducidad"));
                    }
                    lotes.push((lote, cad));
                }
            }
            _ => {
                r.faltan.push(format!("contenido[{n}].lote"));
                lotes.push((String::new(), String::new()));
            }
        }
        let marcas = match marcas_de(o.get("marcas")) {
            Ok(m) => m,
            Err(()) => {
                r.faltan.push(format!("contenido[{n}].marcas"));
                Vec::new()
            }
        };
        let unidades = o
            .get("unidades")
            .and_then(Value::as_f64)
            .filter(|u| u.is_finite() && *u >= 0.0);
        if unidades.is_none() {
            r.faltan.push(format!("contenido[{n}].unidades"));
        }
        filas.push(F {
            nombre,
            posologia,
            apariencia,
            lotes,
            marcas,
            unidades: unidades.unwrap_or(0.0),
        });
    }

    // Las unidades de la tabla tienen que ser las que espera la pauta para esta tarjeta.
    match datos.get("unidadesEsperadas").and_then(Value::as_f64) {
        Some(esp) if esp.is_finite() && esp >= 0.0 => {
            let total: f64 = filas.iter().map(|f| f.unidades).sum();
            if (total - esp).abs() > 1e-6 {
                r.bloqueado = true;
                r.problemas.push(format!(
                    "la tabla de contenido suma {} unidades y la pauta esperaba {}: {}",
                    formatear_numero_es(total),
                    formatear_numero_es(esp),
                    if total < esp {
                        "faltan medicamentos"
                    } else {
                        "sobran medicamentos"
                    }
                ));
            }
        }
        _ => {
            r.bloqueado = true;
            r.problemas.push(
                "no se sabe cuántas unidades espera la pauta: no se puede comprobar que la tabla lleve todo".into(),
            );
        }
    }

    let anchos: Vec<f64> = COLS_CONTENIDO.iter().map(|(_, f)| b.w * f).collect();
    let util = |i: usize| (anchos[i] - RELLENO_CELDA_MM).max(1.0);
    let marcar = |s: &str, que: &str| -> String {
        if s.is_empty() {
            format!("⟦{que}⟧")
        } else {
            s.to_string()
        }
    };
    // Recorte del nombre a una línea para el tamaño `pt`.
    let recortes = |pt: f64| -> Vec<(String, bool)> {
        filas
            .iter()
            .map(|f| {
                // Las marcas van en negrita: se cuentan un 10 % más anchas.
                let marcas = ancho_texto_mm(&texto_marcas(&f.marcas), pt) * 1.1;
                recortar_a_ancho(&marcar(&f.nombre, "medicamento"), util(0) - marcas, pt)
            })
            .collect()
    };
    let alto_tabla = |pt: f64| -> f64 {
        let cab = alto_linea(pt) + RELLENO_FILA_MM;
        let cuerpo: f64 = filas
            .iter()
            .map(|f| {
                let ap = f
                    .apariencia
                    .clone()
                    .unwrap_or_else(|| TEXTO_SIN_CONFIRMAR.into());
                let n_lotes = f.lotes.len() as f64;
                let l = [
                    1.0,
                    lineas(&f.posologia, util(1), pt),
                    lineas(&ap, util(2), pt),
                    f.lotes
                        .iter()
                        .map(|(lo, _)| lineas(lo, util(3), pt))
                        .sum::<f64>()
                        .max(n_lotes),
                    n_lotes,
                ]
                .into_iter()
                .fold(1.0, f64::max);
                l * alto_linea(pt) + RELLENO_FILA_MM
            })
            .sum();
        cab + cuerpo
    };
    let mut pt = pt0.min(crate::etiquetas::TAM_PT_MAXIMO);
    let minimo = TAM_MINIMO_TABLA.min(pt0);
    loop {
        if alto_tabla(pt) <= b.h + 1e-9 {
            break;
        }
        if pt <= minimo {
            r.cabe = false;
            r.problemas.push(
                "la tabla de contenido no cabe en la etiqueta ni con la letra más pequeña".into(),
            );
            break;
        }
        pt = (pt - 0.5).max(minimo);
    }
    r.tam_pt = pt;
    let recortados = recortes(pt);
    // Dos medicamentos DISTINTOS con el mismo nombre recortado se confundirían: no se imprime.
    for i in 0..filas.len() {
        for j in (i + 1)..filas.len() {
            if recortados[i].0 == recortados[j].0 && filas[i].nombre != filas[j].nombre {
                r.bloqueado = true;
                r.problemas.push(format!(
                    "«{}» y «{}» quedan con el mismo nombre recortado («{}»): usa una etiqueta más grande o la tabla en hoja A4",
                    filas[i].nombre, filas[j].nombre, recortados[i].0
                ));
            }
        }
    }
    for (f, (_, recortado)) in filas.iter().zip(&recortados) {
        if *recortado {
            r.avisos
                .push(format!("Nombre recortado en la etiqueta: «{}»", f.nombre));
        }
    }

    let cab: String = COLS_CONTENIDO
        .iter()
        .zip(&anchos)
        .map(|((t, _), w)| {
            format!(
                "<th style=\"{};text-align:left;background:#e6e6e6\">{}</th>",
                celda_css(*w),
                escapar_html(t)
            )
        })
        .collect();
    let cuerpo: String = filas
        .iter()
        .zip(&recortados)
        .map(|(f, (nombre, _))| {
            let ap = match &f.apariencia {
                Some(a) => escapar_html(a),
                None if exigir_descripcion => escapar_html("⟦apariencia⟧"),
                None => format!("<i class=\"sin-confirmar\">{TEXTO_SIN_CONFIRMAR}</i>"),
            };
            let lotes = f
                .lotes
                .iter()
                .map(|(l, _)| escapar_html(&marcar(l, "lote")))
                .collect::<Vec<_>>()
                .join("<br>");
            let cads = f
                .lotes
                .iter()
                .map(|(_, c)| {
                    if c.is_empty() {
                        escapar_html("⟦caducidad⟧")
                    } else {
                        escapar_html(&caducidad_mm_aa(c))
                    }
                })
                .collect::<Vec<_>>()
                .join("<br>");
            format!(
                "<tr><td style=\"{};white-space:nowrap\">{}{}</td><td style=\"{}\">{}</td><td style=\"{}\">{ap}</td><td style=\"{}\">{lotes}</td><td style=\"{}\">{cads}</td></tr>",
                celda_css(anchos[0]),
                escapar_html(nombre),
                marcas_html(&f.marcas),
                celda_css(anchos[1]),
                escapar_html(&marcar(&f.posologia, "posologia")),
                celda_css(anchos[2]),
                celda_css(anchos[3]),
                celda_css(anchos[4]),
            )
        })
        .collect();
    r.html = format!(
        "<table class=\"tabla-blister\" style=\"{CSS_TABLA}\"><thead><tr>{cab}</tr></thead><tbody>{cuerpo}</tbody></table>"
    );
    r
}

/// Tabla «Medicamento fuera de blíster | Posología» a partir de `datos.fuera` (lista; vacía = «Ninguno»).
pub(crate) fn pintar_tabla_fuera(b: &Bloque, pt0: f64, datos: &Value) -> TablaPintada {
    let mut r = TablaPintada {
        html: String::new(),
        tam_pt: pt0,
        cabe: true,
        faltan: Vec::new(),
        avisos: Vec::new(),
        problemas: Vec::new(),
        bloqueado: false,
    };
    let Some(Value::Array(lista)) = datos.get("fuera") else {
        r.faltan.push("fuera".into());
        r.html = escapar_html("⟦fuera⟧");
        return r;
    };
    let mut filas: Vec<(String, String, Vec<MarcaEtiqueta>)> = Vec::new();
    for (i, v) in lista.iter().enumerate() {
        let n = i + 1;
        let med = texto(v.get("medicamento"));
        let pos = texto(v.get("posologia"));
        if med.is_empty() {
            r.faltan.push(format!("fuera[{n}].medicamento"));
        }
        if pos.is_empty() {
            r.faltan.push(format!("fuera[{n}].posologia"));
        }
        let marcas = marcas_de(v.get("marcas")).unwrap_or_else(|_| {
            r.faltan.push(format!("fuera[{n}].marcas"));
            Vec::new()
        });
        filas.push((
            if med.is_empty() {
                "⟦medicamento⟧".into()
            } else {
                med
            },
            if pos.is_empty() {
                "⟦posologia⟧".into()
            } else {
                pos
            },
            marcas,
        ));
    }
    let anchos = [b.w * 0.5, b.w * 0.5];
    let util = |i: usize| (anchos[i] - RELLENO_CELDA_MM).max(1.0);
    let alto = |pt: f64| -> f64 {
        let cab = alto_linea(pt) + RELLENO_FILA_MM;
        if filas.is_empty() {
            return cab * 2.0;
        }
        cab + filas
            .iter()
            .map(|(m, p, mk)| {
                let con_marca = format!("{m}{}", texto_marcas(mk));
                lineas(&con_marca, util(0), pt).max(lineas(p, util(1), pt)) * alto_linea(pt)
                    + RELLENO_FILA_MM
            })
            .sum::<f64>()
    };
    let mut pt = pt0.min(crate::etiquetas::TAM_PT_MAXIMO);
    let minimo = TAM_MINIMO_TABLA.min(pt0);
    loop {
        if alto(pt) <= b.h + 1e-9 {
            break;
        }
        if pt <= minimo {
            r.cabe = false;
            r.problemas
                .push("la tabla de medicamentos fuera de blíster no cabe en la etiqueta".into());
            break;
        }
        pt = (pt - 0.5).max(minimo);
    }
    r.tam_pt = pt;
    let cab = format!(
        "<tr><th style=\"{};text-align:left;background:#e6e6e6\">Medicamento fuera de blíster</th><th style=\"{};text-align:left;background:#e6e6e6\">Posología</th></tr>",
        celda_css(anchos[0]),
        celda_css(anchos[1])
    );
    let cuerpo: String = if filas.is_empty() {
        format!(
            "<tr><td style=\"{}\">Ninguno</td><td style=\"{}\">—</td></tr>",
            celda_css(anchos[0]),
            celda_css(anchos[1])
        )
    } else {
        filas
            .iter()
            .map(|(m, p, mk)| {
                format!(
                    "<tr><td style=\"{}\">{}{}</td><td style=\"{}\">{}</td></tr>",
                    celda_css(anchos[0]),
                    escapar_html(m),
                    marcas_html(mk),
                    celda_css(anchos[1]),
                    escapar_html(p)
                )
            })
            .collect()
    };
    r.html = format!(
        "<table class=\"tabla-blister\" style=\"{CSS_TABLA}\"><thead>{cab}</thead><tbody>{cuerpo}</tbody></table>"
    );
    r
}

/// `<img>` del logo de la farmacia (`datos.farmacia.logo`, data URL PNG o JPEG). Sin logo: nada (es opcional).
/// Un logo que no es una imagen válida no se dibuja y se avisa.
pub(crate) fn pintar_logo(datos: &Value) -> (String, Option<String>) {
    let Some(v) = datos.get("farmacia").and_then(|f| f.get("logo")) else {
        return (String::new(), None);
    };
    let Some(s) = v.as_str().filter(|s| !s.is_empty()) else {
        return (String::new(), None);
    };
    if data_url_imagen_valida(s) {
        (
            format!(
                "<img alt=\"\" src=\"{}\" style=\"max-width:100%;max-height:100%;object-fit:contain;display:block;margin-left:auto\">",
                escapar_html(s)
            ),
            None,
        )
    } else {
        (
            String::new(),
            Some(
                "El logo de la farmacia no es una imagen PNG o JPEG válida: no se imprime.".into(),
            ),
        )
    }
}

/// ¿Es un data URL de imagen PNG/JPEG con base64 limpio?
pub fn data_url_imagen_valida(s: &str) -> bool {
    let cuerpo = s
        .strip_prefix("data:image/png;base64,")
        .or_else(|| s.strip_prefix("data:image/jpeg;base64,"));
    match cuerpo {
        Some(c) => {
            !c.is_empty()
                && c.len() % 4 == 0
                && c.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'+' || b == b'/' || b == b'=')
        }
        None => false,
    }
}

// ───────────────────────── plantillas predefinidas ─────────────────────────

/// Identificadores de las plantillas que se pueden elegir al imprimir.
pub const PLANTILLA_ESTANDAR: &str = "estandar";
pub const PLANTILLA_CABECERA: &str = "tarjeta_cabecera";
pub const PLANTILLA_CONTENIDO: &str = "tarjeta_contenido";
pub const PLANTILLA_CONTENIDO_A4: &str = "contenido_a4";

/// Plantilla elegible: id, nombre para la pantalla y si se coloca en la zona de la tarjeta.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PlantillaElegible {
    pub id: &'static str,
    pub nombre: &'static str,
    pub descripcion: &'static str,
    /// true = del tamaño de la zona de la etiqueta de la tarjeta.
    pub de_tarjeta: bool,
}

pub fn plantillas_elegibles() -> Vec<PlantillaElegible> {
    vec![
        PlantillaElegible {
            id: PLANTILLA_ESTANDAR,
            nombre: "Etiqueta estándar (tomas del periodo)",
            descripcion: "La etiqueta de siempre: rollo, hoja de etiquetas o ajustable.",
            de_tarjeta: false,
        },
        PlantillaElegible {
            id: PLANTILLA_CABECERA,
            nombre: "Tarjeta semanal: cabecera",
            descripcion: "Paciente, rango, farmacia, preparación, tipo y lote de la tarjeta y medicamentos fuera de blíster.",
            de_tarjeta: true,
        },
        PlantillaElegible {
            id: PLANTILLA_CONTENIDO,
            nombre: "Tarjeta semanal: contenido",
            descripcion: "Medicamento dentro de blíster con posología, apariencia, lote y caducidad.",
            de_tarjeta: true,
        },
        PlantillaElegible {
            id: PLANTILLA_CONTENIDO_A4,
            nombre: "Tabla de contenido en hoja A4",
            descripcion: "La misma tabla de contenido en un folio normal, para quien no usa papel adhesivo.",
            de_tarjeta: false,
        },
    ]
}

#[allow(clippy::too_many_arguments)]
fn texto_b(x: f64, y: f64, w: f64, h: f64, c: &str, pt: f64, negrita: bool, borde: bool) -> Bloque {
    Bloque {
        contenido: Some(c.to_string()),
        tam_pt: Some(pt),
        negrita: negrita.then_some(true),
        borde: borde.then_some(true),
        ..Bloque::nuevo(TipoBloque::Texto, x, y, w, h)
    }
}

fn redondear(n: f64) -> f64 {
    (n * 100.0).round() / 100.0
}

/// Cabecera de la tarjeta para una zona de `ancho_mm` × `alto_mm`.
/// Izquierda: paciente, rango y tarjeta sanitaria, farmacia, farmacéutico, contacto, preparación e ID, tipo y lote
/// de la tarjeta, y qué fecha lleva cada fila. Derecha: logo (si hay) y «Medicamento fuera de blíster». Abajo:
/// signos y avisos de conservación.
pub fn plantilla_cabecera_tarjeta(ancho_mm: f64, alto_mm: f64) -> Plantilla {
    let m = 2.0;
    let w = redondear(ancho_mm - 2.0 * m);
    let h = redondear(alto_mm - 2.0 * m);
    let pie = 11.0;
    let h_izq = redondear(h - pie - 1.0);
    let u = redondear(h_izq / 8.6);
    let w_izq = redondear(w * 0.57);
    let x_der = redondear(w_izq + 2.0);
    let w_der = redondear(w - x_der);
    let mitad = redondear(w_izq * 0.55);
    let resto = redondear(w_izq - mitad);
    let pt = (u / (PT_MM * INTERLINEADO) * 0.78).clamp(7.0, 11.0).floor();
    let y = |i: f64| redondear(1.6 * u + i * u);
    let mut bloques = vec![
        texto_b(
            0.0,
            0.0,
            w_izq,
            redondear(1.6 * u),
            "{{paciente.apellidos_nombre}}",
            (pt * 1.5).min(16.0),
            true,
            true,
        ),
        texto_b(
            0.0,
            y(0.0),
            mitad,
            u,
            "Rango: {{periodo.inicio}} - {{periodo.fin}}",
            pt,
            false,
            true,
        ),
        texto_b(
            mitad,
            y(0.0),
            resto,
            u,
            "T. Sanitaria: {{paciente.tarjeta_sanitaria}}",
            pt,
            false,
            true,
        ),
        texto_b(0.0, y(1.0), w_izq, u, "{{farmacia.nombre}}", pt, true, true),
        texto_b(
            0.0,
            y(2.0),
            w_izq,
            u,
            "Farmacéutico: {{val.nombre}}",
            pt,
            false,
            true,
        ),
        texto_b(
            0.0,
            y(3.0),
            w_izq,
            u,
            "Contacto: {{farmacia.telefono}}",
            pt,
            false,
            true,
        ),
        texto_b(
            0.0,
            y(4.0),
            mitad,
            u,
            "Preparación: {{preparacion.fecha}}",
            pt,
            false,
            true,
        ),
        texto_b(
            mitad,
            y(4.0),
            resto,
            u,
            "ID Blíster: {{blister.id}}",
            pt,
            false,
            true,
        ),
        texto_b(
            0.0,
            y(5.0),
            mitad,
            u,
            "Tipo Blíster: {{blister.tipo}}",
            pt,
            false,
            true,
        ),
        texto_b(
            mitad,
            y(5.0),
            resto,
            u,
            "Lote Blíster: {{blister.lote}}",
            pt,
            false,
            true,
        ),
        texto_b(
            0.0,
            y(6.0),
            w_izq,
            redondear(h_izq - y(6.0)),
            "Filas: {{blister.filas}}",
            pt,
            false,
            true,
        ),
    ];
    let alto_logo = redondear(1.6 * u);
    bloques.push(Bloque::nuevo(
        TipoBloque::Logo,
        x_der,
        0.0,
        w_der,
        alto_logo,
    ));
    bloques.push(Bloque {
        tam_pt: Some(pt),
        ..Bloque::nuevo(
            TipoBloque::TablaFuera,
            x_der,
            redondear(alto_logo + 1.0),
            w_der,
            redondear(h_izq - alto_logo - 1.0),
        )
    });
    bloques.push(texto_b(
        0.0,
        redondear(h - pie),
        w,
        3.5,
        LEYENDA_SIGNOS,
        7.0,
        true,
        false,
    ));
    bloques.push(texto_b(
        0.0,
        redondear(h - pie + 3.7),
        w,
        redondear(pie - 3.7),
        AVISOS_CONSERVACION,
        6.5,
        false,
        false,
    ));
    Plantilla {
        pagina: Pagina {
            ancho_mm,
            alto_mm,
            orientacion: Some(Orientacion::Horizontal),
        },
        plancha: None,
        margenes_mm: [m, m, m, m],
        fuente_base_pt: pt,
        bloques,
        formato_es: Some(true),
        exigir_descripcion: Some(false),
        fecha_corta: Some(true),
    }
}

/// Tabla de contenido («Medicamento dentro de blíster») para una zona de `ancho_mm` × `alto_mm`, con la
/// identificación del paciente y la tarjeta arriba y la leyenda abajo.
pub fn plantilla_contenido_tarjeta(ancho_mm: f64, alto_mm: f64) -> Plantilla {
    contenido(ancho_mm, alto_mm, 2.0, 12.0, 11.0)
}

/// La tabla de contenido en un folio A4 vertical.
pub fn plantilla_contenido_a4() -> Plantilla {
    contenido(
        crate::etiquetas::A4_ANCHO_MM,
        crate::etiquetas::A4_ALTO_MM,
        12.0,
        13.0,
        11.0,
    )
}

fn contenido(ancho_mm: f64, alto_mm: f64, m: f64, pt_cab: f64, pt: f64) -> Plantilla {
    let w = redondear(ancho_mm - 2.0 * m);
    let h = redondear(alto_mm - 2.0 * m);
    let cab = redondear((pt_cab * PT_MM * INTERLINEADO * 2.2).max(8.0));
    let pie = 9.0;
    let bloques = vec![
        texto_b(
            0.0,
            0.0,
            w,
            cab,
            "{{paciente.apellidos_nombre}} · Rango: {{periodo.inicio}} - {{periodo.fin}} · ID Blíster: {{blister.id}}",
            pt_cab,
            true,
            false,
        ),
        Bloque {
            tam_pt: Some(pt),
            ..Bloque::nuevo(
                TipoBloque::TablaContenido,
                0.0,
                redondear(cab + 0.5),
                w,
                redondear(h - cab - pie - 1.0),
            )
        },
        texto_b(
            0.0,
            redondear(h - pie),
            w,
            pie,
            &format!("Posología: {{{{blister.rotulos}}}} · {LEYENDA_SIGNOS}\nFilas: {{{{blister.filas}}}}"),
            7.0,
            false,
            false,
        ),
    ];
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
        fuente_base_pt: pt,
        bloques,
        formato_es: Some(true),
        exigir_descripcion: Some(false),
        fecha_corta: Some(true),
    }
}

/// Plantilla por id para una zona de etiqueta (las de tarjeta usan su tamaño; la A4, el folio). `None` si el id
/// no es de una plantilla de tarjeta (la estándar la decide el servicio).
pub fn plantilla_tarjeta(id: &str, ancho_mm: f64, alto_mm: f64) -> Option<Plantilla> {
    match id {
        PLANTILLA_CABECERA => Some(plantilla_cabecera_tarjeta(ancho_mm, alto_mm)),
        PLANTILLA_CONTENIDO => Some(plantilla_contenido_tarjeta(ancho_mm, alto_mm)),
        PLANTILLA_CONTENIDO_A4 => Some(plantilla_contenido_a4()),
        _ => None,
    }
}

/// Texto `numero_js` (para la etiqueta «1 de 2»).
pub fn indice_tarjeta(i: usize, n: usize) -> String {
    format!("{} de {}", numero_js(i as f64 + 1.0), numero_js(n as f64))
}

/// Tamaño máximo del logo de la farmacia.
pub const LOGO_MAX_BYTES: usize = 300 * 1024;

/// Tipo MIME del logo (PNG o JPEG, por su firma; la extensión no cuenta). Error si no es una imagen admitida o es
/// demasiado grande.
pub fn tipo_imagen_logo(b: &[u8]) -> Result<&'static str, String> {
    if b.is_empty() {
        return Err("El logo está vacío.".into());
    }
    if b.len() > LOGO_MAX_BYTES {
        return Err(format!(
            "El logo ocupa {} KB: como mucho {} KB (redúcelo antes de subirlo).",
            b.len().div_ceil(1024),
            LOGO_MAX_BYTES / 1024
        ));
    }
    if b.starts_with(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]) {
        Ok("image/png")
    } else if b.starts_with(&[0xFF, 0xD8, 0xFF]) {
        Ok("image/jpeg")
    } else {
        Err("El logo tiene que ser una imagen PNG o JPEG.".into())
    }
}
