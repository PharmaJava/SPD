//! Blísteres YA HECHOS (preparados, validados o entregados) que ya no dicen lo mismo que el tratamiento de hoy: cambió
//! la pauta, se añadió un medicamento, se finalizó otro… El blíster físico no se entera del cambio: hay que decirlo
//! hasta que se corrija (docs/04 §4.6).
//!
//! REGLAS (seguridad del paciente primero):
//!  - Se compara lo que el blíster LLEVA con lo que la pauta de HOY pide, día a día y toma a toma, desde hoy hasta su
//!    último día. Los días pasados ya no se pueden arreglar: no cuentan.
//!  - No se guarda ninguna marca de «visto»: el desajuste desaparece sólo cuando deja de haberlo (se corrige el
//!    blíster, se vuelve a la pauta que llevaba o se acaba su periodo).
//!  - Lo que se omitió a propósito en ese blíster ya sale en sus papeles como «medicamento saltado»: no es un desajuste.
//!  - Lo que va aparte no está dentro: se mira si la etiqueta y la hoja lo dicen, y si dicen la pauta de ahora.
//!  - Ante la duda (una pauta que no se puede calcular), se avisa.
//!
//! FUNCIONES PURAS: sin disco, red ni reloj. Fechas ISO, comparables como texto.

use std::collections::{BTreeMap, BTreeSet};

use crate::calendario_pauta::{pauta_vigente_en, tomas_del_periodo_versiones};
use crate::correccion_blister::codigo_blister;
use crate::indicaciones::{fecha_dia_es, fecha_es, tramos_de_pauta};
use crate::js::{round_js, trim_js};
use crate::tipos::{PatronPauta, Pauta};

/// Una toma tal como se puso en el blíster.
#[derive(Debug, Clone, PartialEq)]
pub struct TomaHecha {
    pub tratamiento_id: i64,
    pub fecha: String,
    pub momento_id: i64,
    pub unidades: f64,
    /// Instrucciones de la pauta con la que se hizo.
    pub instrucciones: Option<String>,
}

/// Un blíster preparado, validado o entregado.
#[derive(Debug, Clone, PartialEq)]
pub struct BlisterHecho {
    pub id_publico: String,
    pub estado: String,
    pub fecha_inicio: String,
    pub fecha_fin: String,
    /// Instante en que quedaron fijados su etiqueta y su hoja. `None` si todavía no lo están (falta validarlo: al
    /// validar se ponen al día).
    pub papeles_de: Option<String>,
    pub tomas: Vec<TomaHecha>,
    /// Tratamientos que dice como medicación aparte.
    pub aparte: Vec<i64>,
    /// Tratamientos omitidos a propósito en este blíster.
    pub omitidos: Vec<i64>,
}

/// Una versión de la pauta, tal como está hoy.
#[derive(Debug, Clone, PartialEq)]
pub struct PautaHoy {
    pub pauta: Pauta,
    /// Instante en que se escribió.
    pub creada_en: String,
    pub instrucciones: Option<String>,
}

/// Un tratamiento del paciente, tal como está hoy.
#[derive(Debug, Clone, PartialEq)]
pub struct TratamientoHoy {
    pub id: i64,
    pub nombre: String,
    /// No va en el blíster.
    pub aparte: bool,
    pub finalizado: bool,
    pub pautas: Vec<PautaHoy>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TipoDesajuste {
    /// Lleva otras tomas que las de la pauta de hoy.
    PautaAnterior,
    /// Lleva (dentro o en sus papeles) un medicamento finalizado.
    Finalizado,
    /// No lleva un medicamento que hoy toca.
    Falta,
    /// Lleva las tomas que tocan, pero su hoja dice otras instrucciones.
    InstruccionesAnteriores,
    /// Va aparte y ni la etiqueta ni la hoja lo dicen.
    AparteSinDecir,
    /// Va aparte y la etiqueta y la hoja dicen su pauta anterior.
    AparteAnterior,
}

/// En qué ya no coincide un blíster hecho con el tratamiento de hoy.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Desajuste {
    pub tratamiento_id: i64,
    pub tipo: TipoDesajuste,
    /// Frase que sigue a «El blíster…»: «contiene la pauta anterior de Enalapril 20 mg del jue 05/11/2026 al…».
    pub texto: String,
}

fn rango(desde: &str, hasta: &str) -> String {
    if desde == hasta {
        format!("el {}", fecha_dia_es(desde))
    } else {
        format!("del {} al {}", fecha_dia_es(desde), fecha_dia_es(hasta))
    }
}

fn limpio(t: Option<&str>) -> &str {
    t.map(trim_js).unwrap_or_default()
}

/// Tomas por día y momento, en cuartos de unidad.
type Mapa = BTreeMap<(String, i64), i64>;

fn sumar(m: &mut Mapa, fecha: &str, momento_id: i64, unidades: f64) {
    *m.entry((fecha.to_string(), momento_id)).or_insert(0) += round_js(unidades * 4.0) as i64;
}

/// Desajustes de un blíster con los tratamientos de hoy, en el orden en que se dan los tratamientos.
pub fn desajustes(
    b: &BlisterHecho,
    tratamientos: &[TratamientoHoy],
    hoy: &str,
) -> Result<Vec<Desajuste>, String> {
    let desde = b.fecha_inicio.as_str().max(hoy);
    let hasta = b.fecha_fin.as_str();
    if hasta < desde {
        return Ok(Vec::new());
    }
    let mut out = Vec::new();
    for t in tratamientos {
        if b.omitidos.contains(&t.id) {
            continue;
        }
        if let Some((tipo, texto)) = desajuste_de(b, t, desde, hasta)? {
            out.push(Desajuste {
                tratamiento_id: t.id,
                tipo,
                texto,
            });
        }
    }
    Ok(out)
}

fn desajuste_de(
    b: &BlisterHecho,
    t: &TratamientoHoy,
    desde: &str,
    hasta: &str,
) -> Result<Option<(TipoDesajuste, String)>, String> {
    let n = &t.nombre;
    let va_dentro = b.tomas.iter().any(|x| x.tratamiento_id == t.id);
    let en_papeles = b.aparte.contains(&t.id);
    let versiones: Vec<Pauta> = t.pautas.iter().map(|p| p.pauta.clone()).collect();
    let mut lleva = Mapa::new();
    for x in &b.tomas {
        if x.tratamiento_id == t.id && x.fecha.as_str() >= desde {
            sumar(&mut lleva, &x.fecha, x.momento_id, x.unidades);
        }
    }

    if t.finalizado {
        if !lleva.is_empty() {
            return Ok(Some((
                TipoDesajuste::Finalizado,
                format!("todavía contiene este medicamento, ya finalizado: {n}"),
            )));
        }
        // Si su pauta ya había acabado, sus papeles lo decían: no hay nada que corregir.
        let seguia = versiones.is_empty() || !tramos_de_pauta(&versiones, desde, hasta)?.is_empty();
        return Ok((en_papeles && seguia).then(|| {
            (
                TipoDesajuste::Finalizado,
                format!("todavía contiene este medicamento en su etiqueta y en su hoja, ya finalizado: {n}"),
            )
        }));
    }

    // 1. Lo que va dentro (o tendría que ir).
    if va_dentro || !(t.aparte || en_papeles) {
        if versiones.is_empty() {
            return Ok(Some((
                TipoDesajuste::Falta,
                format!("NO lleva {n}, que todavía no tiene pauta"),
            )));
        }
        let mut toca = Mapa::new();
        match tomas_del_periodo_versiones(&versiones, desde, hasta) {
            Ok(v) => {
                for x in v {
                    sumar(&mut toca, &x.fecha, x.momento_id, x.unidades);
                }
            }
            Err(e) => {
                return Ok(Some((
                    TipoDesajuste::PautaAnterior,
                    format!("no se puede comparar con la pauta de {n} ({e})"),
                )))
            }
        }
        if !va_dentro {
            if let Some((primero, _)) = toca.keys().next() {
                return Ok(Some((
                    TipoDesajuste::Falta,
                    format!("NO lleva {n}, que toca desde el {}", fecha_dia_es(primero)),
                )));
            }
        }
        let distintos: BTreeSet<&str> = lleva
            .keys()
            .chain(toca.keys())
            .filter(|k| lleva.get(*k) != toca.get(*k))
            .map(|k| k.0.as_str())
            .collect();
        if let (Some(a), Some(z)) = (distintos.first(), distintos.last()) {
            return Ok(Some((
                TipoDesajuste::PautaAnterior,
                format!("contiene la pauta anterior de {n} {}", rango(a, z)),
            )));
        }
        if b.papeles_de.is_some() {
            for x in &b.tomas {
                if x.tratamiento_id != t.id || x.fecha.as_str() < desde {
                    continue;
                }
                let ahora = pauta_vigente_en(&versiones, &x.fecha)?
                    .and_then(|p| versiones.iter().position(|v| std::ptr::eq(v, p)))
                    .and_then(|i| t.pautas[i].instrucciones.as_deref());
                if limpio(ahora) != limpio(x.instrucciones.as_deref()) {
                    return Ok(Some((
                        TipoDesajuste::InstruccionesAnteriores,
                        format!("lleva bien {n}, pero su hoja no dice las instrucciones de ahora"),
                    )));
                }
            }
        }
    }

    // 2. Lo que va aparte: lo tienen que decir la etiqueta y la hoja. De lo que va dentro, sólo lo «si precisa».
    let tramos = tramos_de_pauta(&versiones, desde, hasta)?;
    let fuera: Vec<usize> = tramos
        .iter()
        .map(|x| x.indice)
        .filter(|i| {
            (!va_dentro && (t.aparte || en_papeles))
                || versiones[*i].patron == PatronPauta::SiPrecisa
        })
        .collect();
    let sin_pauta = versiones.is_empty() && t.aparte;
    if !en_papeles {
        return Ok((!va_dentro && (sin_pauta || !fuera.is_empty())).then(|| {
            (
                TipoDesajuste::AparteSinDecir,
                format!("no dice en su etiqueta ni en su hoja que toma {n}, que va aparte"),
            )
        }));
    }
    let fijados = b.papeles_de.as_deref();
    Ok(fijados
        .filter(|f| fuera.iter().any(|i| t.pautas[*i].creada_en.as_str() > *f))
        .map(|_| {
            (
                TipoDesajuste::AparteAnterior,
                format!(
                    "contiene la pauta anterior de {n}, que va aparte, en su etiqueta y en su hoja"
                ),
            )
        }))
}

/// ¿Sirve «Corregir»? Sólo con un blíster validado o entregado que no ha empezado: la corrección repite sus mismos días y
/// un SPD no se prepara para días pasados.
pub fn se_puede_corregir(b: &BlisterHecho, hoy: &str) -> bool {
    b.papeles_de.is_some() && b.fecha_inicio.as_str() >= hoy
}

/// Qué se puede hacer con el blíster.
pub fn que_hacer(b: &BlisterHecho, hoy: &str) -> &'static str {
    if se_puede_corregir(b, hoy) {
        "Corrígelo o da instrucciones al paciente."
    } else if b.papeles_de.is_none() {
        "Anúlalo y vuelve a prepararlo."
    } else {
        "Ya está empezado: da instrucciones al paciente, o anúlalo y prepara otro desde hoy."
    }
}

/// Frase completa de un desajuste, con el blíster y lo que se puede hacer.
pub fn aviso_de_blister(b: &BlisterHecho, d: &Desajuste, hoy: &str) -> String {
    format!(
        "El blíster {} ({}), del {} al {}, {}. {}",
        codigo_blister(&b.id_publico),
        b.estado,
        fecha_es(&b.fecha_inicio),
        fecha_es(&b.fecha_fin),
        d.texto,
        que_hacer(b, hoy)
    )
}
