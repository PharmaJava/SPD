//! Tipo de blíster (la tarjeta física que usa la farmacia) y su impresión a tamaño real.
//!
//! FUNCIONES PURAS. Medidas en milímetros.
//!
//! Regla de seguridad (CLAUDE.md, regla 1): si el cartón TRAE LOS DÍAS IMPRESOS (Lun … Dom en las filas), la fila
//! impresa «Lun» tiene que llevar SIEMPRE el lunes. Por eso con ese tipo la disposición tiene que ser «días fijos de
//! la semana» (`InicioDia::Convencional`) y sin girar la tarjeta (`rotar180 = false`): con «empieza en el primer
//! día» o girada, la fila «Lun» llevaría otro día y el paciente tomaría la medicación del día equivocado. Esa
//! combinación se BLOQUEA y se explica por qué (`motivos_disposicion`).
//!
//! La etiqueta de la tarjeta se coloca en un folio A4 en la posición de la zona blanca de la tarjeta, más la
//! calibración de la impresora (X/Y en mm). Si con la calibración se saliera del folio, no se imprime.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::disposicion_blister::InicioDia;
use crate::etiquetas::{como_objeto, mm, numero_de, A4_ALTO_MM, A4_ANCHO_MM};
use crate::etiquetas_hoja::{partes_documento, HtmlComponer};
use crate::js::{numero_js, trim_js};
use crate::mesa_luz::{cazoleta_de_partida, validar_cazoleta, Cazoleta};

/// Zona blanca de la tarjeta donde se pega (o se imprime) la etiqueta, medida desde la esquina superior izquierda
/// de la tarjeta.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZonaEtiqueta {
    pub x_mm: f64,
    pub y_mm: f64,
    pub ancho_mm: f64,
    pub alto_mm: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TipoBlister {
    pub nombre: String,
    /// Filas de alvéolos (un día por fila). El programa reparte 7 días por tarjeta.
    pub filas: f64,
    /// Columnas de alvéolos (una toma por columna).
    pub columnas: f64,
    /// Rótulos impresos de las columnas, de izquierda a derecha mirando la tarjeta DE FRENTE (desayuno … noche).
    /// La columna i lleva el momento de toma i (por su orden).
    pub rotulos_tomas: Vec<String>,
    /// El cartón trae impresos los días de la semana en las filas (Lun … Dom, de arriba abajo).
    pub dias_impresos: bool,
    pub ancho_tarjeta_mm: f64,
    pub alto_tarjeta_mm: f64,
    pub zona_etiqueta: ZonaEtiqueta,
    /// Lote del material de la tarjeta EN USO (trazabilidad): se anota en cada preparación.
    #[serde(default)]
    pub lote_material: String,
    /// Medidas de la cazoleta (para la mesa de luz). Opcional: sin ellas no hay mesa de luz.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cazoleta: Option<Cazoleta>,
}

/// Calibración de una impresora: cuánto hay que mover lo impreso (mm, + derecha / + abajo) para que caiga donde debe.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Calibracion {
    pub dx_mm: f64,
    pub dy_mm: f64,
}

pub const CALIBRACION_MAX_MM: f64 = 20.0;
pub const FILAS_TARJETA: f64 = 7.0;
pub const COLUMNAS_MAX: f64 = 8.0;
pub const LOTE_MATERIAL_MAX: usize = 40;
const TOL: f64 = 0.01;

/// Tarjeta semanal A4 vertical de 4 tomas × 7 días con los días impresos. Las medidas son VALORES DE PARTIDA: hay
/// que comprobarlas con una regla sobre la tarjeta real y corregirlas en Ajustes.
pub fn tipo_blister_de_partida() -> TipoBlister {
    TipoBlister {
        nombre: "Standard".into(),
        filas: 7.0,
        columnas: 4.0,
        rotulos_tomas: ["DESAYUNO", "ALMUERZO/COMIDA", "CENA", "NOCHE"]
            .map(String::from)
            .to_vec(),
        dias_impresos: true,
        ancho_tarjeta_mm: 210.0,
        alto_tarjeta_mm: 297.0,
        zona_etiqueta: ZonaEtiqueta {
            x_mm: 10.0,
            y_mm: 10.0,
            ancho_mm: 190.0,
            alto_mm: 88.0,
        },
        lote_material: String::new(),
        cazoleta: Some(cazoleta_de_partida()),
    }
}

/// Motivos por los que el tipo no vale (vacío = válido). `v` es lo que llega de la pantalla.
pub fn validar_tipo_blister(v: &Value) -> Vec<String> {
    let Some(o) = como_objeto(Some(v)) else {
        return vec!["El tipo de blíster no es válido.".into()];
    };
    let mut e = Vec::new();
    match o.get("nombre").and_then(Value::as_str).map(trim_js) {
        Some(n) if !n.is_empty() && n.chars().count() <= 60 => {}
        _ => e.push("El tipo de blíster necesita un nombre (hasta 60 caracteres).".into()),
    }
    let n = |k: &str| numero_de(o.get(k));
    if n("filas") != Some(FILAS_TARJETA) {
        e.push(
            "Filas: el programa reparte 7 días por tarjeta, un día por fila (tienen que ser 7)."
                .into(),
        );
    }
    let columnas = n("columnas");
    if !columnas.is_some_and(|c| c.fract() == 0.0 && (1.0..=COLUMNAS_MAX).contains(&c)) {
        e.push(format!(
            "Columnas: un número entero entre 1 y {}.",
            numero_js(COLUMNAS_MAX)
        ));
    }
    match o.get("rotulosTomas") {
        Some(Value::Array(r)) => {
            if r.iter().any(|x| {
                x.as_str()
                    .map(trim_js)
                    .is_none_or(|s| s.is_empty() || s.chars().count() > 30)
            }) {
                e.push("Cada columna necesita su rótulo (el que trae impreso la tarjeta, hasta 30 caracteres).".into());
            }
            if let Some(c) = columnas {
                if r.len() as f64 != c {
                    e.push(format!(
                        "Hay {} rótulos de columna y la tarjeta tiene {} columnas.",
                        r.len(),
                        numero_js(c)
                    ));
                }
            }
        }
        _ => e.push("Faltan los rótulos de las columnas.".into()),
    }
    if !o.get("diasImpresos").is_some_and(Value::is_boolean) {
        e.push("Indica si la tarjeta trae los días de la semana impresos.".into());
    }
    let ancho = n("anchoTarjetaMm");
    let alto = n("altoTarjetaMm");
    for (v, nombre) in [
        (ancho, "El ancho de la tarjeta"),
        (alto, "El alto de la tarjeta"),
    ] {
        if !v.is_some_and(|x| (50.0..=A4_ALTO_MM).contains(&x)) {
            e.push(format!(
                "{nombre} debe estar entre 50 y {} mm.",
                numero_js(A4_ALTO_MM)
            ));
        }
    }
    let z = como_objeto(o.get("zonaEtiqueta"));
    match z {
        None => e.push("Falta la zona de la etiqueta.".into()),
        Some(z) => {
            let g = |k: &str| numero_de(z.get(k));
            let (x, y, w, h) = (g("xMm"), g("yMm"), g("anchoMm"), g("altoMm"));
            if !x.is_some_and(|v| v >= 0.0) || !y.is_some_and(|v| v >= 0.0) {
                e.push("La posición de la zona de la etiqueta debe ser 0 mm o más.".into());
            }
            if !w.is_some_and(|v| (60.0..=A4_ANCHO_MM).contains(&v)) {
                e.push("El ancho de la zona de la etiqueta debe estar entre 60 y 210 mm.".into());
            }
            if !h.is_some_and(|v| (40.0..=200.0).contains(&v)) {
                e.push("El alto de la zona de la etiqueta debe estar entre 40 y 200 mm.".into());
            }
            if let (Some(x), Some(y), Some(w), Some(h), Some(a), Some(al)) =
                (x, y, w, h, ancho, alto)
            {
                if x + w > a + TOL || y + h > al + TOL {
                    e.push("La zona de la etiqueta se sale de la tarjeta.".into());
                }
            }
        }
    }
    match o.get("cazoleta") {
        None | Some(Value::Null) => {}
        Some(c) => e.extend(validar_cazoleta(
            c,
            FILAS_TARJETA,
            columnas.unwrap_or(1.0),
            ancho,
            alto,
        )),
    }
    match o.get("loteMaterial") {
        None | Some(Value::Null) => {}
        Some(Value::String(s)) if s.chars().count() <= LOTE_MATERIAL_MAX => {}
        _ => e.push(format!(
            "El lote del material: texto de hasta {LOTE_MATERIAL_MAX} caracteres."
        )),
    }
    e
}

/// Tipo guardado → tipo, sólo si es válido (uno dañado no se usa: `None`).
pub fn normalizar_tipo_blister(v: &Value) -> Option<TipoBlister> {
    if !validar_tipo_blister(v).is_empty() {
        return None;
    }
    let mut t: TipoBlister = serde_json::from_value(v.clone()).ok()?;
    t.nombre = trim_js(&t.nombre).to_string();
    t.lote_material = trim_js(&t.lote_material).to_string();
    t.rotulos_tomas = t
        .rotulos_tomas
        .iter()
        .map(|r| trim_js(r).to_string())
        .collect();
    Some(t)
}

/// La REGLA de los días impresos: motivos por los que esta disposición no vale con este tipo (vacío = vale).
pub fn motivos_disposicion(tipo: &TipoBlister, inicio: InicioDia, rotar180: bool) -> Vec<String> {
    let mut e = Vec::new();
    if !tipo.dias_impresos {
        return e;
    }
    if inicio != InicioDia::Convencional {
        e.push(format!(
            "La tarjeta «{}» trae los días de la semana impresos en las filas: las filas tienen que ser «días fijos de la semana». Con «empieza en el primer día», la fila impresa «Lun» llevaría el primer día de la preparación aunque no sea lunes y el paciente tomaría la medicación del día equivocado.",
            tipo.nombre
        ));
    }
    if rotar180 {
        e.push(format!(
            "La tarjeta «{}» trae los días de la semana impresos: no se puede girar 180°, porque la fila impresa «Lun» llevaría el domingo.",
            tipo.nombre
        ));
    }
    e
}

/// Las columnas de la tarjeta tienen que ser tantas como los momentos de toma activos (uno por columna).
pub fn motivo_columnas(tipo: &TipoBlister, momentos_activos: usize) -> Option<String> {
    (tipo.columnas != momentos_activos as f64).then(|| {
        format!(
            "La tarjeta «{}» tiene {} columnas y la farmacia tiene {} momentos de toma activos: cada columna es un momento. Ajusta los momentos o el tipo de blíster.",
            tipo.nombre,
            numero_js(tipo.columnas),
            momentos_activos
        )
    })
}

pub fn validar_calibracion(v: &Value) -> Vec<String> {
    let Some(o) = como_objeto(Some(v)) else {
        return vec!["La calibración no es válida.".into()];
    };
    let mut e = Vec::new();
    for (k, n) in [("dxMm", "horizontal"), ("dyMm", "vertical")] {
        if !numero_de(o.get(k)).is_some_and(|x| x.abs() <= CALIBRACION_MAX_MM) {
            e.push(format!(
                "La calibración {n} debe estar entre −{0} y {0} mm.",
                numero_js(CALIBRACION_MAX_MM)
            ));
        }
    }
    e
}

/// Validación de la lista de calibraciones guardada en Ajustes: `{ "<impresora>": {dxMm, dyMm} }` (la clave vacía
/// es la impresora predeterminada).
pub fn validar_calibraciones(v: &Value) -> Vec<String> {
    let Some(o) = como_objeto(Some(v)) else {
        return vec!["Las calibraciones de impresora no son válidas.".into()];
    };
    let mut e = Vec::new();
    if o.len() > 50 {
        e.push("Demasiadas calibraciones de impresora (como mucho 50).".into());
    }
    for (k, c) in o {
        if k.chars().count() > 500 {
            e.push("El nombre de una impresora es demasiado largo.".into());
        }
        for m in validar_calibracion(c) {
            e.push(format!(
                "{}: {m}",
                if k.is_empty() { "Predeterminada" } else { k }
            ));
        }
    }
    e
}

/// Calibración de `impresora` (sin calibrar = 0, 0).
pub fn calibracion_de(calibraciones: &Value, impresora: &str) -> Calibracion {
    calibraciones
        .get(impresora)
        .filter(|c| validar_calibracion(c).is_empty())
        .and_then(|c| serde_json::from_value(c.clone()).ok())
        .unwrap_or_default()
}

fn nombre_mm(n: f64) -> String {
    numero_js((n * 100.0).round() / 100.0).replacen('.', ",", 1)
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

fn documento_a4(titulo: &str, estilos: &str, cuerpo: &str) -> String {
    format!(
        "<!DOCTYPE html><html lang=\"es\"><head><meta charset=\"utf-8\"><title>{titulo}</title><style>{estilos}@page{{size:210mm 297mm;margin:0}}html,body{{margin:0;padding:0}}.pg{{position:relative;width:210mm;height:297mm;overflow:hidden}}.cel{{position:absolute;overflow:hidden}}</style></head><body>{cuerpo}</body></html>"
    )
}

/// Dónde cae la esquina de la etiqueta en el folio: zona + calibración. Error si la etiqueta se saldría del folio.
fn posicion(tipo: &TipoBlister, cal: &Calibracion) -> Result<(f64, f64), String> {
    let x = tipo.zona_etiqueta.x_mm + cal.dx_mm;
    let y = tipo.zona_etiqueta.y_mm + cal.dy_mm;
    let mut por = Vec::new();
    if x < -TOL {
        por.push("izquierda");
    }
    if y < -TOL {
        por.push("arriba");
    }
    if x + tipo.zona_etiqueta.ancho_mm > A4_ANCHO_MM + TOL {
        por.push("derecha");
    }
    if y + tipo.zona_etiqueta.alto_mm > A4_ALTO_MM + TOL {
        por.push("abajo");
    }
    if por.is_empty() {
        Ok((x, y))
    } else {
        Err(format!(
            "Con esta zona y esta calibración la etiqueta se saldría del folio por {}: no se imprime para no cortarla.",
            por.join(" y ")
        ))
    }
}

/// Coloca la etiqueta de la tarjeta (documento del motor, del tamaño de la zona) en un folio A4, en la zona de la
/// tarjeta más la calibración. A tamaño real: imprimir con «Escala 100 %».
pub fn componer_en_tarjeta(
    html_etiqueta: &str,
    tipo: &TipoBlister,
    cal: &Calibracion,
) -> HtmlComponer {
    let Some(p) = partes_documento(html_etiqueta) else {
        return vacio(vec![
            "No se pudo leer la etiqueta que hay que colocar en la tarjeta.".into(),
        ]);
    };
    let z = &tipo.zona_etiqueta;
    if (p.ancho_mm - z.ancho_mm).abs() > 0.05 || (p.alto_mm - z.alto_mm).abs() > 0.05 {
        return vacio(vec![format!(
            "La etiqueta ({}×{} mm) no tiene el tamaño de la zona de la tarjeta ({}×{} mm).",
            nombre_mm(p.ancho_mm),
            nombre_mm(p.alto_mm),
            nombre_mm(z.ancho_mm),
            nombre_mm(z.alto_mm)
        )]);
    }
    let (x, y) = match posicion(tipo, cal) {
        Ok(v) => v,
        Err(e) => return vacio(vec![e]),
    };
    let cel = format!(
        "<div class=\"cel\" style=\"left:{};top:{};width:{};height:{}\">{}</div>",
        mm(x),
        mm(y),
        mm(z.ancho_mm),
        mm(z.alto_mm),
        p.etiqueta
    );
    HtmlComponer {
        html: documento_a4(
            "Etiqueta de la tarjeta",
            &p.estilos,
            &format!(
                "<section class=\"pg\">{cel}</section>{}",
                p.marca.unwrap_or_default()
            ),
        ),
        ancho_mm: A4_ANCHO_MM,
        alto_mm: A4_ALTO_MM,
        paginas: 1,
        etiquetas: 1,
        problemas: Vec::new(),
        avisos: Vec::new(),
        siguiente: None,
    }
}

/// Hoja de calibración SIN datos de nadie: folio A4 con regla en los cuatro bordes (cada mm, cada 5 y cada 10 con
/// su número), cuadrícula de 10 mm (y de 5 mm dentro de la zona), la silueta de la tarjeta y el recuadro de la zona
/// de la etiqueta con la calibración actual aplicada. Se imprime, se pone encima de la tarjeta a contraluz y se mide
/// cuánto hay que mover X/Y.
pub fn hoja_calibracion(tipo: &TipoBlister, cal: &Calibracion) -> HtmlComponer {
    let (zx, zy) = match posicion(tipo, cal) {
        Ok(v) => v,
        Err(e) => return vacio(vec![e]),
    };
    let z = &tipo.zona_etiqueta;
    let (w, h) = (A4_ANCHO_MM, A4_ALTO_MM);
    let mut s = String::new();
    let n = |v: f64| numero_js((v * 100.0).round() / 100.0);
    // Cuadrícula de 10 mm (gris claro) en todo el folio.
    for i in (10..210).step_by(10) {
        s += &format!(
            "<line x1=\"{i}\" y1=\"0\" x2=\"{i}\" y2=\"{}\" class=\"c10\"/>",
            n(h)
        );
    }
    for i in (10..297).step_by(10) {
        s += &format!(
            "<line x1=\"0\" y1=\"{i}\" x2=\"{}\" y2=\"{i}\" class=\"c10\"/>",
            n(w)
        );
    }
    // Cuadrícula de 5 mm dentro de la zona.
    let mut v = (zx / 5.0).ceil() * 5.0;
    while v < zx + z.ancho_mm {
        s += &format!(
            "<line x1=\"{0}\" y1=\"{1}\" x2=\"{0}\" y2=\"{2}\" class=\"c5\"/>",
            n(v),
            n(zy),
            n(zy + z.alto_mm)
        );
        v += 5.0;
    }
    let mut v = (zy / 5.0).ceil() * 5.0;
    while v < zy + z.alto_mm {
        s += &format!(
            "<line x1=\"{1}\" y1=\"{0}\" x2=\"{2}\" y2=\"{0}\" class=\"c5\"/>",
            n(v),
            n(zx),
            n(zx + z.ancho_mm)
        );
        v += 5.0;
    }
    // Reglas en los cuatro bordes.
    for i in 0..=210 {
        let l = if i % 10 == 0 {
            5.0
        } else if i % 5 == 0 {
            3.5
        } else {
            2.0
        };
        s += &format!(
            "<line x1=\"{i}\" y1=\"0\" x2=\"{i}\" y2=\"{}\" class=\"r\"/>",
            n(l)
        );
        s += &format!(
            "<line x1=\"{i}\" y1=\"{}\" x2=\"{i}\" y2=\"{}\" class=\"r\"/>",
            n(h - l),
            n(h)
        );
        if i % 10 == 0 && i > 0 && i < 210 {
            s += &format!("<text x=\"{i}\" y=\"8\" class=\"t\" text-anchor=\"middle\">{i}</text>");
            s += &format!(
                "<text x=\"{i}\" y=\"{}\" class=\"t\" text-anchor=\"middle\">{i}</text>",
                n(h - 6.5)
            );
        }
    }
    for i in 0..=297 {
        let l = if i % 10 == 0 {
            5.0
        } else if i % 5 == 0 {
            3.5
        } else {
            2.0
        };
        s += &format!(
            "<line x1=\"0\" y1=\"{i}\" x2=\"{}\" y2=\"{i}\" class=\"r\"/>",
            n(l)
        );
        s += &format!(
            "<line x1=\"{}\" y1=\"{i}\" x2=\"{}\" y2=\"{i}\" class=\"r\"/>",
            n(w - l),
            n(w)
        );
        if i % 10 == 0 && i > 0 && i < 297 {
            s += &format!(
                "<text x=\"6.5\" y=\"{}\" class=\"t\">{i}</text>",
                n(i as f64 + 1.0)
            );
            s += &format!(
                "<text x=\"{}\" y=\"{}\" class=\"t\" text-anchor=\"end\">{i}</text>",
                n(w - 6.5),
                n(i as f64 + 1.0)
            );
        }
    }
    // Silueta de la tarjeta (con la calibración) y la zona de la etiqueta.
    s += &format!(
        "<rect x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\" class=\"tarjeta\"/>",
        n(cal.dx_mm),
        n(cal.dy_mm),
        n(tipo.ancho_tarjeta_mm),
        n(tipo.alto_tarjeta_mm)
    );
    s += &format!(
        "<rect x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\" class=\"zona\"/>",
        n(zx),
        n(zy),
        n(z.ancho_mm),
        n(z.alto_mm)
    );
    // Cruces en las esquinas de la zona.
    for (cx, cy) in [
        (zx, zy),
        (zx + z.ancho_mm, zy),
        (zx, zy + z.alto_mm),
        (zx + z.ancho_mm, zy + z.alto_mm),
    ] {
        s += &format!(
            "<line x1=\"{}\" y1=\"{}\" x2=\"{}\" y2=\"{}\" class=\"cruz\"/><line x1=\"{}\" y1=\"{}\" x2=\"{}\" y2=\"{}\" class=\"cruz\"/>",
            n(cx - 4.0),
            n(cy),
            n(cx + 4.0),
            n(cy),
            n(cx),
            n(cy - 4.0),
            n(cx),
            n(cy + 4.0)
        );
    }
    let cx = zx + 4.0;
    let cy = zy + z.alto_mm / 2.0;
    s += &format!(
        "<text x=\"{}\" y=\"{}\" class=\"g\">Zona de la etiqueta · {} × {} mm · esquina en X {} mm, Y {} mm</text>",
        n(cx),
        n(cy - 3.0),
        nombre_mm(z.ancho_mm),
        nombre_mm(z.alto_mm),
        nombre_mm(z.x_mm),
        nombre_mm(z.y_mm)
    );
    s += &format!(
        "<text x=\"{}\" y=\"{}\" class=\"g\">Calibración de la impresora: X {} mm · Y {} mm (+ derecha / + abajo)</text>",
        n(cx),
        n(cy + 3.0),
        nombre_mm(cal.dx_mm),
        nombre_mm(cal.dy_mm)
    );
    // Instrucciones debajo de la zona (o encima, si la zona llega al pie del folio).
    let y0 = if zy + z.alto_mm + 30.0 < h {
        zy + z.alto_mm + 10.0
    } else {
        (zy - 22.0).max(12.0)
    };
    for (i, l) in [
        "Cómo calibrar: imprime esta hoja con «Escala 100 %» o «Tamaño real» (nunca «Ajustar a la página»).",
        "Ponla sobre la tarjeta, alineando las esquinas, y mírala a contraluz: el recuadro de trazos tiene que",
        "caer sobre la zona blanca. Si no, mide con la regla cuántos mm hay que moverlo (+ derecha, + abajo)",
        "y anótalo en Ajustes → Impresoras → Calibración de la tarjeta. Vuelve a imprimirla para comprobarlo.",
    ]
    .iter()
    .enumerate()
    {
        s += &format!(
            "<text x=\"14\" y=\"{}\" class=\"p\">{l}</text>",
            n(y0 + i as f64 * 4.5)
        );
    }
    let css = ".c10{stroke:#bbb;stroke-width:0.15}.c5{stroke:#ddd;stroke-width:0.1}.r{stroke:#000;stroke-width:0.15}\
.t{font:2.4px Arial,Helvetica,sans-serif;fill:#000}.g{font:bold 3.4px Arial,Helvetica,sans-serif;fill:#000}.p{font:3.2px Arial,Helvetica,sans-serif;fill:#000}\
.zona{fill:none;stroke:#000;stroke-width:0.5;stroke-dasharray:2 1}.tarjeta{fill:none;stroke:#555;stroke-width:0.3}.cruz{stroke:#000;stroke-width:0.25}";
    let cuerpo = format!(
        "<section class=\"pg\"><svg xmlns=\"http://www.w3.org/2000/svg\" width=\"210mm\" height=\"297mm\" viewBox=\"0 0 210 297\" style=\"position:absolute;left:0;top:0\"><style>{css}</style>{s}</svg></section>"
    );
    HtmlComponer {
        html: documento_a4("Hoja de calibración de la tarjeta", "", &cuerpo),
        ancho_mm: A4_ANCHO_MM,
        alto_mm: A4_ALTO_MM,
        paginas: 1,
        etiquetas: 0,
        problemas: Vec::new(),
        avisos: Vec::new(),
        siguiente: None,
    }
}
