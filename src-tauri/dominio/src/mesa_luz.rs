//! Mesa de luz con pantalla: una tableta o un monitor plano tumbado bajo la cazoleta transparente del blíster dibuja
//! la cuadrícula de alvéolos a TAMAÑO REAL y enciende los del medicamento que se está llenando, con su cantidad.
//!
//! FUNCIONES PURAS. Medidas en milímetros, con el origen en la esquina superior izquierda del PRIMER alvéolo (la
//! pantalla dibuja sólo la cuadrícula, no la tarjeta).
//!
//! Reglas (CLAUDE.md, regla 1 y regla 3):
//!  - La mesa sólo SEÑALA; la referencia es la pantalla de llenado y la validación sigue siendo alvéolo a alvéolo.
//!  - Una celda que no existe en la cuadrícula (o repetida, o con una cantidad vacía) NO se dibuja a medias: no se
//!    ilumina nada y se dice por qué.
//!  - En la mesa no hay ningún dato del paciente: sólo la cuadrícula y las cantidades (la puede ver cualquiera).

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::etiquetas::{como_objeto, numero_de};
use crate::js::numero_js;

/// Geometría de la cazoleta de la tarjeta, medida desde la esquina superior izquierda de la tarjeta vista DE FRENTE.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Cazoleta {
    /// Esquina superior izquierda del primer alvéolo.
    pub x_mm: f64,
    pub y_mm: f64,
    pub ancho_alveolo_mm: f64,
    pub alto_alveolo_mm: f64,
    /// Hueco entre dos alvéolos vecinos (horizontal y vertical).
    pub separacion_x_mm: f64,
    pub separacion_y_mm: f64,
}

/// VALORES DE PARTIDA para una tarjeta A4 de 4 × 7: hay que medirlos con una regla sobre la tarjeta real.
pub fn cazoleta_de_partida() -> Cazoleta {
    Cazoleta {
        x_mm: 15.0,
        y_mm: 110.0,
        ancho_alveolo_mm: 40.0,
        alto_alveolo_mm: 21.0,
        separacion_x_mm: 7.0,
        separacion_y_mm: 4.0,
    }
}

/// Motivos por los que la cazoleta no vale para una tarjeta de `filas` × `columnas` y `ancho` × `alto` mm.
pub fn validar_cazoleta(
    v: &Value,
    filas: f64,
    columnas: f64,
    ancho_tarjeta: Option<f64>,
    alto_tarjeta: Option<f64>,
) -> Vec<String> {
    let Some(o) = como_objeto(Some(v)) else {
        return vec!["La cazoleta no es válida.".into()];
    };
    let g = |k: &str| numero_de(o.get(k));
    let mut e = Vec::new();
    let (x, y) = (g("xMm"), g("yMm"));
    if !x.is_some_and(|v| v >= 0.0) || !y.is_some_and(|v| v >= 0.0) {
        e.push("Cazoleta: la posición del primer alvéolo debe ser 0 mm o más.".into());
    }
    let (w, h) = (g("anchoAlveoloMm"), g("altoAlveoloMm"));
    if !w.is_some_and(|v| (3.0..=100.0).contains(&v))
        || !h.is_some_and(|v| (3.0..=100.0).contains(&v))
    {
        e.push("Cazoleta: el alvéolo debe medir entre 3 y 100 mm de ancho y de alto.".into());
    }
    let (sx, sy) = (g("separacionXMm"), g("separacionYMm"));
    if !sx.is_some_and(|v| (0.0..=50.0).contains(&v))
        || !sy.is_some_and(|v| (0.0..=50.0).contains(&v))
    {
        e.push("Cazoleta: la separación entre alvéolos debe estar entre 0 y 50 mm.".into());
    }
    if let (Some(x), Some(y), Some(w), Some(h), Some(sx), Some(sy), Some(a), Some(al)) =
        (x, y, w, h, sx, sy, ancho_tarjeta, alto_tarjeta)
    {
        let fin_x = x + columnas * w + (columnas - 1.0).max(0.0) * sx;
        let fin_y = y + filas * h + (filas - 1.0).max(0.0) * sy;
        if fin_x > a + 0.01 || fin_y > al + 0.01 {
            e.push(format!(
                "Cazoleta: {} × {} alvéolos con esas medidas ocupan hasta {} × {} mm y se salen de la tarjeta.",
                numero_js(columnas),
                numero_js(filas),
                numero_js((fin_x * 10.0).round() / 10.0),
                numero_js((fin_y * 10.0).round() / 10.0)
            ));
        }
    }
    e
}

/// Una celda que hay que encender: posición en el mapa (fila = día, columna = toma, como la pantalla de llenado) y
/// la cantidad tal como se lee («1», «½», «1½»). Es la parte que interesa a la mesa de `CeldaLlenado`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CeldaIluminada {
    pub fila: usize,
    pub columna: usize,
    pub cantidad: String,
}

/// Un alvéolo de la mesa: dónde se dibuja (mm) y si va encendido. `x_espejo_mm` es su posición si la tarjeta se
/// llena por detrás (columnas en espejo).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AlveoloMesa {
    pub fila: usize,
    pub columna: usize,
    pub x_mm: f64,
    pub x_espejo_mm: f64,
    pub y_mm: f64,
    pub ancho_mm: f64,
    pub alto_mm: f64,
    pub encendido: bool,
    /// Cantidad que va dentro (sólo en los encendidos).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cantidad: Option<String>,
}

/// Lo que dibuja la mesa: el tamaño de la cuadrícula y sus alvéolos (fila a fila).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DibujoMesa {
    pub ancho_mm: f64,
    pub alto_mm: f64,
    pub filas: usize,
    pub columnas: usize,
    pub alveolos: Vec<AlveoloMesa>,
    pub encendidos: usize,
}

/// Cuadrícula de `filas` × `columnas` con las celdas `celdas` encendidas. Error (y nada encendido) si una celda no
/// existe, está repetida o no dice cuánto va.
pub fn dibujo_mesa(
    c: &Cazoleta,
    filas: usize,
    columnas: usize,
    celdas: &[CeldaIluminada],
) -> Result<DibujoMesa, String> {
    if filas == 0 || columnas == 0 {
        return Err("La cuadrícula no tiene alvéolos.".into());
    }
    let mut cantidad: Vec<Option<String>> = vec![None; filas * columnas];
    for k in celdas {
        if k.fila >= filas || k.columna >= columnas {
            return Err(format!(
                "La celda fila {}, columna {} no existe en una tarjeta de {filas} × {columnas}: no se ilumina nada.",
                k.fila + 1,
                k.columna + 1
            ));
        }
        let t = k.cantidad.trim();
        if t.is_empty() {
            return Err(format!(
                "La celda fila {}, columna {} no dice cuánto va: no se ilumina nada.",
                k.fila + 1,
                k.columna + 1
            ));
        }
        let i = k.fila * columnas + k.columna;
        if cantidad[i].is_some() {
            return Err(format!(
                "La celda fila {}, columna {} viene dos veces: no se ilumina nada.",
                k.fila + 1,
                k.columna + 1
            ));
        }
        cantidad[i] = Some(t.to_string());
    }
    let paso_x = c.ancho_alveolo_mm + c.separacion_x_mm;
    let paso_y = c.alto_alveolo_mm + c.separacion_y_mm;
    let ancho = columnas as f64 * c.ancho_alveolo_mm + (columnas - 1) as f64 * c.separacion_x_mm;
    let alto = filas as f64 * c.alto_alveolo_mm + (filas - 1) as f64 * c.separacion_y_mm;
    let mut alveolos = Vec::with_capacity(filas * columnas);
    for f in 0..filas {
        for col in 0..columnas {
            let q = cantidad[f * columnas + col].clone();
            let x = col as f64 * paso_x;
            alveolos.push(AlveoloMesa {
                fila: f,
                columna: col,
                x_mm: x,
                x_espejo_mm: ancho - x - c.ancho_alveolo_mm,
                y_mm: f as f64 * paso_y,
                ancho_mm: c.ancho_alveolo_mm,
                alto_mm: c.alto_alveolo_mm,
                encendido: q.is_some(),
                cantidad: q,
            });
        }
    }
    Ok(DibujoMesa {
        ancho_mm: ancho,
        alto_mm: alto,
        filas,
        columnas,
        encendidos: celdas.len(),
        alveolos,
    })
}
