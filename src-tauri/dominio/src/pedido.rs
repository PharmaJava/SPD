//! Qué cajas hay que pedir para cubrir los próximos N días (lista para el farmacéutico: el programa NO pide nada).
//!
//! Reglas:
//!  - Mismo criterio que la cobertura (`servicios::clinica::cobertura`): sólo cajas `en_uso` con unidades; primero la
//!    que caduca antes (FEFO; desempate: menos unidades, id menor); una caja deja de contar el día SIGUIENTE a su
//!    caducidad. Por eso las unidades de una caja que caduca antes de usarse NO cubren nada y se enseñan aparte.
//!  - Las cantidades se llevan en CUARTOS enteros (como el reparto) para no arrastrar errores de coma flotante.
//!  - Una pauta «si precisa» en cualquier día del periodo NO se calcula: el tratamiento se revisa a mano.
//!  - Sin pauta en el periodo: no hace falta nada (no es un error).
//!  - Las cajas aproximadas son un redondeo HACIA ARRIBA de lo que falta entre las unidades de la caja; si no se conoce
//!    el tamaño de la caja, no se dice ninguna cifra.
//!
//! FUNCIONES PURAS: sin disco, red ni reloj; fechas ISO AAAA-MM-DD.

use serde::{Deserialize, Serialize};

use crate::calendario_pauta::{pauta_vigente_en, tomas_del_periodo_versiones, MAX_DIAS_PERIODO};
use crate::js::partes_fecha_ascii;
use crate::tipos::{Envase, EstadoEnvase, PatronPauta, Pauta};

/// Días que cubre la lista por defecto (lo puede cambiar el farmacéutico en Ajustes).
pub const DIAS_PEDIDO_POR_DEFECTO: f64 = 14.0;
/// Límites del ajuste.
pub const DIAS_PEDIDO_MIN: f64 = 1.0;
pub const DIAS_PEDIDO_MAX: f64 = 90.0;

/// ¿Es un número de días válido para la lista (entero entre 1 y 90)?
pub fn dias_pedido_valido(d: f64) -> bool {
    d.is_finite() && d.fract() == 0.0 && (DIAS_PEDIDO_MIN..=DIAS_PEDIDO_MAX).contains(&d)
}

/// Lo que necesita un tratamiento en el periodo.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Necesidad {
    /// Unidades que tocan en el periodo según la pauta.
    pub necesarias: f64,
    /// De ellas, las que salen de las cajas en custodia.
    pub cubiertas: f64,
    /// Las que faltan (necesarias − cubiertas).
    pub faltan: f64,
    /// Unidades de cajas en custodia que caducan dentro del periodo sin haberse podido usar.
    pub caducan_sin_usar: f64,
    /// Días completos cubiertos desde hoy (como la cobertura), como mucho los del periodo.
    pub dias_cubiertos: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "tipo")]
pub enum ResultadoNecesidad {
    /// Calculada.
    Calculada(Necesidad),
    /// La pauta es «si precisa» algún día del periodo: no se calcula, se revisa a mano.
    SiPrecisa,
    /// Ninguna pauta en el periodo: no hace falta nada.
    SinPauta,
}

fn fecha(s: &str) -> Option<chrono::NaiveDate> {
    let (a, m, d) = partes_fecha_ascii(s)?;
    chrono::NaiveDate::from_ymd_opt(i32::try_from(a).ok()?, m, d)
}

fn sumar(f: chrono::NaiveDate, n: i64) -> String {
    (f + chrono::Duration::days(n))
        .format("%Y-%m-%d")
        .to_string()
}

/// `Math.round(u * 4)` de JS (las mitades suben), como la cobertura.
fn a_cuartos(u: f64) -> f64 {
    (u * 4.0 + 0.5).floor()
}

/// Necesidad de un tratamiento para `dias` días a partir de `hoy` (incluido). `Err` = datos imposibles (fecha mala,
/// pauta que el calendario rechaza, días fuera de rango): el llamador lo pone en «revisar a mano».
pub fn necesidad_tratamiento(
    versiones: &[Pauta],
    envases: &[Envase],
    hoy: &str,
    dias: i64,
) -> Result<ResultadoNecesidad, String> {
    let Some(h) = fecha(hoy) else {
        return Err(format!("Fecha no válida: {hoy}"));
    };
    if !(1..=MAX_DIAS_PERIODO).contains(&dias) {
        return Err(format!("Días fuera de rango: {dias}"));
    }
    let fin = sumar(h, dias - 1);
    let mut alguna = false;
    for d in 0..dias {
        if let Some(p) = pauta_vigente_en(versiones, &sumar(h, d))? {
            alguna = true;
            if p.patron == PatronPauta::SiPrecisa {
                return Ok(ResultadoNecesidad::SiPrecisa);
            }
        }
    }
    if !alguna {
        return Ok(ResultadoNecesidad::SinPauta);
    }
    let tomas = tomas_del_periodo_versiones(versiones, hoy, &fin)?;
    let mut necesidad = vec![0.0_f64; dias as usize];
    for t in tomas {
        let Some(f) = fecha(&t.fecha) else { continue };
        let i = (f - h).num_days();
        if (0..dias).contains(&i) {
            necesidad[i as usize] += a_cuartos(t.unidades);
        }
    }
    struct Caja {
        id: i64,
        caducidad: String,
        cuartos: f64,
    }
    let mut cajas: Vec<Caja> = envases
        .iter()
        .filter(|e| e.estado == EstadoEnvase::EnUso && e.unidades_restantes > 0.0)
        .map(|e| Caja {
            id: e.id,
            caducidad: e.caducidad.clone(),
            cuartos: a_cuartos(e.unidades_restantes),
        })
        .collect();
    cajas.sort_by(|a, b| {
        a.caducidad
            .cmp(&b.caducidad)
            .then(
                a.cuartos
                    .partial_cmp(&b.cuartos)
                    .unwrap_or(std::cmp::Ordering::Equal),
            )
            .then(a.id.cmp(&b.id))
    });
    let mut faltan = 0.0;
    let mut dias_cubiertos: Option<i64> = None;
    for (d, pedido) in necesidad.iter().enumerate() {
        let dia = sumar(h, d as i64);
        let mut pendiente = *pedido;
        for c in cajas.iter_mut() {
            if pendiente == 0.0 {
                break;
            }
            // Caja caducada ese día: ya no cuenta.
            if c.caducidad.as_str() < dia.as_str() || c.cuartos == 0.0 {
                continue;
            }
            let toma = c.cuartos.min(pendiente);
            c.cuartos -= toma;
            pendiente -= toma;
        }
        if pendiente > 0.0 && dias_cubiertos.is_none() {
            dias_cubiertos = Some(d as i64);
        }
        faltan += pendiente;
    }
    let necesarias: f64 = necesidad.iter().sum();
    let caducan: f64 = cajas
        .iter()
        .filter(|c| c.caducidad.as_str() < fin.as_str())
        .map(|c| c.cuartos)
        .sum();
    Ok(ResultadoNecesidad::Calculada(Necesidad {
        necesarias: necesarias / 4.0,
        cubiertas: (necesarias - faltan) / 4.0,
        faltan: faltan / 4.0,
        caducan_sin_usar: caducan / 4.0,
        dias_cubiertos: dias_cubiertos.unwrap_or(dias),
    }))
}

/// Cajas aproximadas para `faltan` unidades con cajas de `unidades_envase` (hacia arriba). `None` si el tamaño de la
/// caja no se conoce o no es válido: no se inventa una cifra.
pub fn cajas_aproximadas(faltan: f64, unidades_envase: Option<f64>) -> Option<i64> {
    let u = unidades_envase.filter(|u| u.is_finite() && *u > 0.0)?;
    if !(faltan.is_finite() && faltan >= 0.0) {
        return None;
    }
    // En cuartos para que 28 / 28 no salga 1,0000001 → 2.
    let f = a_cuartos(faltan);
    let c = a_cuartos(u);
    if c <= 0.0 {
        return None;
    }
    Some((f / c).ceil() as i64)
}

/// Línea del CSV para el programa de gestión: sólo medicamento (nunca datos del paciente). Separador «;» (Excel en
/// español) y comillas dobles cuando hace falta; las fórmulas se neutralizan (un nombre que empieza por «=», «+», «-»
/// o «@» lleva un apóstrofo delante para que la hoja de cálculo no lo ejecute).
pub fn campo_csv(v: &str) -> String {
    let mut t = v.replace(['\r', '\n'], " ");
    if t.starts_with(['=', '+', '-', '@']) {
        t.insert(0, '\'');
    }
    if t.contains([';', '"', ',']) || t.starts_with(' ') || t.ends_with(' ') {
        format!("\"{}\"", t.replace('"', "\"\""))
    } else {
        t
    }
}

/// Número para el CSV con coma decimal («1,5»), sin ceros sobrantes.
pub fn numero_csv(n: f64) -> String {
    if n.fract() == 0.0 {
        format!("{}", n as i64)
    } else {
        let s = format!("{n:.2}");
        s.trim_end_matches('0')
            .trim_end_matches('.')
            .replace('.', ",")
    }
}

/// Una fila del CSV de pedido.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FilaCsvPedido {
    pub cn: Option<String>,
    pub nombre: String,
    pub unidades_faltan: f64,
    pub unidades_envase: Option<f64>,
    pub cajas_aprox: Option<i64>,
}

/// CSV completo (con cabecera y BOM para que Excel lo abra en UTF-8). Sólo CN, nombre, unidades y cajas.
pub fn csv_pedido(filas: &[FilaCsvPedido]) -> String {
    let mut s = String::from(
        "\u{feff}CN;Medicamento;Unidades que faltan;Unidades por caja;Cajas aproximadas\r\n",
    );
    for f in filas {
        let linea = [
            campo_csv(f.cn.as_deref().unwrap_or("")),
            campo_csv(&f.nombre),
            numero_csv(f.unidades_faltan),
            f.unidades_envase.map(numero_csv).unwrap_or_default(),
            f.cajas_aprox.map(|c| c.to_string()).unwrap_or_default(),
        ]
        .join(";");
        s.push_str(&linea);
        s.push_str("\r\n");
    }
    s
}
