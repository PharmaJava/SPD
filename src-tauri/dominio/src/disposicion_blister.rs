//! Port de `src/dominio/disposicion-blister.ts`.
//!
//! Disposición del blíster: en qué fila y columna cae cada día y cada toma.
//!
//! Es lo que decide qué se ve en la pantalla de preparación, en la hoja de trabajo y en la etiqueta. Los
//! blísteres reales difieren en cómo se orientan y de qué día arrancan, así que todo es configurable:
//!
//!   - inicioDia 'convencional': las filas son los días de la semana fijos (lunes … domingo); un periodo que
//!     empieza en miércoles rellena la fila del miércoles con su fecha, la del jueves…, y la del lunes con la
//!     fecha del lunes SIGUIENTE.
//!   - inicioDia 'cronologico': la primera fila es el primer día del periodo y cada fila siguiente es el día
//!     siguiente.
//!   - sentidoTomas: orden de las columnas (algunos blísteres leen de derecha a izquierda: noche … desayuno).
//!   - rotar180: el blíster se coloca girado (invierte filas y columnas).
//!   - posicionInicial: por qué lado se empieza a llenar (sólo afecta a `orden_llenado`, no al mapa).
//!
//! Un periodo de más de 7 días se parte en varios blísteres de 7 días.
//! FUNCIONES PURAS. Fechas ISO AAAA-MM-DD, aritmética UTC.
//!
//! Exactitud con el TS: la fecha se valida con `new Date(s + 'T00:00:00Z')` de V8. Con un día que no existe en
//! ese mes (30 de febrero) el TS dice «Fecha de inicio no válida.». Con un mes fuera de 01-12 o un día fuera de
//! 01-31 el TS dejaba escapar el texto inglés de V8 («Invalid time value»); aquí se da el mismo mensaje español
//! que para el 30 de febrero (decisión anotada en docs/MIGRACION-TAURI.md: el resultado, un error que bloquea,
//! es el mismo; sólo cambia el texto, por la regla 7 de CLAUDE.md). A diferencia de calendario-pauta,
//! los años 0000-0099 SÍ son válidos (el parseo ISO no los desplaza).

use crate::calendario_pauta::partes_fecha;
use crate::tipos::MomentoToma;
use chrono::{Datelike, NaiveDate};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InicioDia {
    Convencional,
    Cronologico,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SentidoTomas {
    IzquierdaDerecha,
    DerechaIzquierda,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PosicionInicial {
    Izquierda,
    Derecha,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OpcionesDisposicion {
    pub inicio_dia: InicioDia,
    pub rotar180: bool,
    pub sentido_tomas: SentidoTomas,
    pub posicion_inicial: PosicionInicial,
}

/// `Partial<OpcionesDisposicion>` del TS: lo que falta se toma de `DISPOSICION_POR_DEFECTO`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OpcionesDisposicionParcial {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub inicio_dia: Option<InicioDia>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rotar180: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sentido_tomas: Option<SentidoTomas>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub posicion_inicial: Option<PosicionInicial>,
}

pub const DISPOSICION_POR_DEFECTO: OpcionesDisposicion = OpcionesDisposicion {
    inicio_dia: InicioDia::Convencional,
    rotar180: false,
    sentido_tomas: SentidoTomas::IzquierdaDerecha,
    posicion_inicial: PosicionInicial::Izquierda,
};

/// 1 = lunes … 7 = domingo.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FilaBlister {
    pub fecha: Option<String>,
    pub dia_semana: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CeldaBlister {
    pub fila: usize,
    pub columna: usize,
    pub fecha: Option<String>,
    pub momento_id: i64,
    pub usada: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MapaBlister {
    /// 0, 1, 2… dentro del periodo.
    pub indice: usize,
    pub desde: String,
    pub hasta: String,
    pub filas: Vec<FilaBlister>,
    pub columnas: Vec<MomentoToma>,
    /// Fila a fila.
    pub celdas: Vec<CeldaBlister>,
}

/// Resultado de `ubicar_toma`: el blíster y la celda donde cae la toma.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct UbicacionToma<'a> {
    pub mapa: &'a MapaBlister,
    pub celda: &'a CeldaBlister,
}

pub const MAX_DIAS_PERIODO: i64 = 366;

/// 9999-12-31: más allá `toISOString` da '+010000-…' (corrupto).
const MAX_DIA: i64 = 2_932_896;

fn epoca() -> NaiveDate {
    NaiveDate::from_ymd_opt(1970, 1, 1).expect("1970-01-01 existe")
}

/// `esFecha` del TS. Mes o día fuera de rango → no es fecha (el TS lanzaba el texto inglés de V8).
fn es_fecha(s: &str) -> Result<bool, String> {
    let Some((a, m, d)) = partes_fecha(s) else {
        return Ok(false);
    };
    if !(1..=12).contains(&m) || !(1..=31).contains(&d) {
        return Ok(false);
    }
    Ok(NaiveDate::from_ymd_opt(a, m, d).is_some())
}

/// Número de día de una fecha ya validada con `es_fecha`.
fn a_dia(s: &str) -> i64 {
    let (a, m, d) = partes_fecha(s).expect("fecha ya validada");
    let f = NaiveDate::from_ymd_opt(a, m, d).expect("fecha ya validada");
    (f - epoca()).num_days()
}

fn de_dia(n: i64) -> Result<String, String> {
    if n > MAX_DIA {
        return Err("El periodo se sale del año 9999.".to_string());
    }
    let f = epoca() + chrono::Duration::days(n);
    let (a, m, d) = (f.year(), f.month(), f.day());
    Ok(if a < 0 {
        format!("-{:06}-{m:02}-{d:02}", -a)
    } else {
        format!("{a:04}-{m:02}-{d:02}")
    })
}

/// 1 = lunes … 7 = domingo, de una fecha ya validada.
fn dia_semana(f: &str) -> i64 {
    let d = (a_dia(f) + 4).rem_euclid(7); // 1970-01-01 fue jueves; 0 = domingo
    if d == 0 {
        7
    } else {
        d
    }
}

pub fn construir_mapas(
    desde: &str,
    dias: f64,
    momentos: &[MomentoToma],
    opciones: OpcionesDisposicionParcial,
) -> Result<Vec<MapaBlister>, String> {
    let op = OpcionesDisposicion {
        inicio_dia: opciones
            .inicio_dia
            .unwrap_or(DISPOSICION_POR_DEFECTO.inicio_dia),
        rotar180: opciones
            .rotar180
            .unwrap_or(DISPOSICION_POR_DEFECTO.rotar180),
        sentido_tomas: opciones
            .sentido_tomas
            .unwrap_or(DISPOSICION_POR_DEFECTO.sentido_tomas),
        posicion_inicial: opciones
            .posicion_inicial
            .unwrap_or(DISPOSICION_POR_DEFECTO.posicion_inicial),
    };
    if !es_fecha(desde)? {
        return Err("Fecha de inicio no válida.".to_string());
    }
    if !(dias.is_finite() && dias.fract() == 0.0) || dias < 1.0 || dias > MAX_DIAS_PERIODO as f64 {
        return Err(format!(
            "Los días deben ser un entero entre 1 y {MAX_DIAS_PERIODO}."
        ));
    }
    if momentos.is_empty() {
        return Err("Hay que definir al menos un momento de toma.".to_string());
    }
    let ids: std::collections::HashSet<i64> = momentos.iter().map(|m| m.id).collect();
    if ids.len() != momentos.len() {
        return Err("Momentos de toma repetidos.".to_string());
    }
    let dias = dias as i64;

    let mut columnas: Vec<MomentoToma> = momentos.to_vec();
    // `a.orden - b.orden || a.id - b.id`: una diferencia 0 o NaN cae al id.
    columnas.sort_by(|a, b| {
        let d = a.orden - b.orden;
        if d != 0.0 && !d.is_nan() {
            d.partial_cmp(&0.0).unwrap_or(std::cmp::Ordering::Equal)
        } else {
            a.id.cmp(&b.id)
        }
    });
    if op.sentido_tomas == SentidoTomas::DerechaIzquierda {
        columnas.reverse();
    }
    if op.rotar180 {
        columnas.reverse();
    }

    let inicio = a_dia(desde);
    let mut mapas = Vec::new();
    let mut k: i64 = 0;
    while k * 7 < dias {
        let mut fechas: Vec<String> = Vec::new();
        for i in k * 7..dias.min(k * 7 + 7) {
            fechas.push(de_dia(inicio + i)?);
        }

        let mut filas: Vec<FilaBlister> = if op.inicio_dia == InicioDia::Cronologico {
            let mut f: Vec<FilaBlister> = fechas
                .iter()
                .map(|x| FilaBlister {
                    fecha: Some(x.clone()),
                    dia_semana: Some(dia_semana(x)),
                })
                .collect();
            while f.len() < 7 {
                f.push(FilaBlister {
                    fecha: None,
                    dia_semana: None,
                });
            }
            f
        } else {
            (0..7)
                .map(|r| FilaBlister {
                    fecha: fechas.iter().find(|x| dia_semana(x) == r + 1).cloned(),
                    dia_semana: Some(r + 1),
                })
                .collect()
        };
        if op.rotar180 {
            filas.reverse();
        }

        let mut celdas = Vec::new();
        for (r, fila) in filas.iter().enumerate() {
            for (c, m) in columnas.iter().enumerate() {
                celdas.push(CeldaBlister {
                    fila: r,
                    columna: c,
                    fecha: fila.fecha.clone(),
                    momento_id: m.id,
                    usada: fila.fecha.is_some(),
                });
            }
        }
        mapas.push(MapaBlister {
            indice: k as usize,
            desde: fechas[0].clone(),
            hasta: fechas[fechas.len() - 1].clone(),
            filas,
            columnas: columnas.clone(),
            celdas,
        });
        k += 1;
    }
    Ok(mapas)
}

pub fn buscar_celda<'a>(
    mapa: &'a MapaBlister,
    fecha: &str,
    momento_id: i64,
) -> Option<&'a CeldaBlister> {
    mapa.celdas
        .iter()
        .find(|c| c.usada && c.fecha.as_deref() == Some(fecha) && c.momento_id == momento_id)
}

/// Celdas usadas en el orden en que conviene llenarlas, empezando por el lado indicado.
pub fn orden_llenado(mapa: &MapaBlister, posicion_inicial: PosicionInicial) -> Vec<&CeldaBlister> {
    let mut usadas: Vec<&CeldaBlister> = mapa.celdas.iter().filter(|c| c.usada).collect();
    usadas.sort_by(|a, b| {
        a.fila.cmp(&b.fila).then_with(|| {
            if posicion_inicial == PosicionInicial::Izquierda {
                a.columna.cmp(&b.columna)
            } else {
                b.columna.cmp(&a.columna)
            }
        })
    });
    usadas
}

/// Encuentra en qué blíster del periodo está una toma.
pub fn ubicar_toma<'a>(
    mapas: &'a [MapaBlister],
    fecha: &str,
    momento_id: i64,
) -> Option<UbicacionToma<'a>> {
    for mapa in mapas {
        if let Some(celda) = buscar_celda(mapa, fecha, momento_id) {
            return Some(UbicacionToma { mapa, celda });
        }
    }
    None
}
