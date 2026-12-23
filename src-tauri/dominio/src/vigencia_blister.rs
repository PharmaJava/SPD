//! ¿Se puede ENTREGAR este blíster hoy? Lo que se validó tiene que seguir siendo lo que toca.
//!
//! Entre validar y entregar pueden pasar días, y en ese tiempo la pauta cambia, el blíster caduca o el paciente deja
//! el servicio. Este módulo es la barrera común de la entrega de una en una y de la entrega por lotes.
//!
//! - `tomas_a_comparar`: lo que la pauta manda de un medicamento cada día del blíster (también «si precisa»).
//! - `comparar_pautas`: lo validado frente a la pauta de hoy, por medicamento, día, momento y unidades. **No se
//!   comparan cajas ni lotes**: las cajas SÍ han cambiado (sus unidades se descontaron al validar) y eso no es un
//!   cambio de lo que el paciente tiene que tomar. Un medicamento omitido a propósito en el blíster no cuenta como
//!   cambio (quien llama no lo pone en ninguno de los dos lados) y uno sustituido por un equivalente lleva las mismas
//!   tomas del mismo tratamiento, así que tampoco sale. Uno NUEVO sí: es un cambio.
//! - `revisar_entrega`: junta todo lo que impide entregar y dice cuál es la salida (corregir el blíster o anularlo).
//!
//! Ante la duda, bloquea. No hay forma de «entregar de todas formas».
//!
//! FUNCIONES PURAS: sin disco, red ni reloj (la fecha de hoy la pone quien llama).

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::calendario_pauta::{pauta_vigente_en, tomas_del_periodo_versiones};
use crate::etiquetas::formatear_fecha_es;
use crate::js::{colapsar_espacios_js, round_js, trim_js};
use crate::llenado::cantidad_corta;
use crate::tipos::{PatronPauta, Pauta};

/// Una toma que manda la pauta.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TomaPauta {
    pub fecha: String,
    pub momento_id: i64,
    pub unidades: f64,
    /// Pauta «si precisa»: no va en el blíster, sale en la etiqueta.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub si_precisa: bool,
}

/// Dónde va el medicamento: dentro del blíster o «aparte» (sale en la etiqueta).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Destino {
    Blister,
    Aparte,
}

/// Lo que dice la pauta de UN medicamento en los días que cubre el blíster.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PautaDeMedicamento {
    pub tratamiento_id: i64,
    /// Principio activo y dosis, como sale en la etiqueta.
    pub nombre: String,
    pub destino: Destino,
    /// `None`: no se sabe (un blíster validado con una versión anterior del programa, que no lo guardaba): sólo se
    /// comprueba que el medicamento siga estando.
    pub tomas: Option<Vec<TomaPauta>>,
}

/// Qué clase de cambio es.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TipoCambioPauta {
    Nuevo,
    Retirado,
    Cambiado,
    /// Las tomas son las mismas, pero el medicamento o su dosis ya no se llaman igual («10 mg» → «20 mg»).
    Renombrado,
}

/// Un cambio de la pauta respecto a lo que lleva el blíster.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CambioPauta {
    pub tratamiento_id: i64,
    pub nombre: String,
    pub tipo: TipoCambioPauta,
    pub destino: Destino,
    /// Primer día (AAAA-MM-DD) en que el blíster ya no coincide con la pauta. `None` si no depende del día.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub desde: Option<String>,
    pub texto: String,
}

fn cuartos(u: f64) -> i64 {
    round_js(u * 4.0) as i64
}

/// Lo que mandan estas versiones de pauta entre `desde` y `hasta`. Lo «si precisa» no tiene días de toma: cuenta cada
/// día en que esa pauta está vigente (si cambia la dosis de rescate, la etiqueta del blíster ya no vale).
pub fn tomas_a_comparar(
    versiones: &[Pauta],
    desde: &str,
    hasta: &str,
    dias: &[String],
) -> Result<Vec<TomaPauta>, String> {
    let mut out: Vec<TomaPauta> = tomas_del_periodo_versiones(versiones, desde, hasta)?
        .into_iter()
        .map(|t| TomaPauta {
            fecha: t.fecha,
            momento_id: t.momento_id,
            unidades: t.unidades,
            si_precisa: false,
        })
        .collect();
    for d in dias {
        let Some(p) = pauta_vigente_en(versiones, d)? else {
            continue;
        };
        if p.patron != PatronPauta::SiPrecisa {
            continue;
        }
        if p.dosis.is_empty() {
            out.push(TomaPauta {
                fecha: d.clone(),
                momento_id: 0,
                unidades: 0.0,
                si_precisa: true,
            });
        }
        for x in &p.dosis {
            out.push(TomaPauta {
                fecha: d.clone(),
                momento_id: x.momento_id,
                unidades: x.unidades,
                si_precisa: true,
            });
        }
    }
    Ok(out)
}

/// Clave: día, momento y si es «si precisa». Valor: cuartos de unidad.
type Tomas = BTreeMap<(String, i64, bool), i64>;

fn sumar(tomas: &[TomaPauta]) -> Tomas {
    let mut m = Tomas::new();
    for t in tomas {
        *m.entry((t.fecha.clone(), t.momento_id, t.si_precisa))
            .or_insert(0) += cuartos(t.unidades);
    }
    m
}

/// Primer día en que las dos listas no dicen lo mismo.
fn primer_dia_distinto(a: &Tomas, b: &Tomas) -> Option<String> {
    a.iter()
        .filter(|(k, v)| b.get(*k) != Some(*v))
        .chain(b.iter().filter(|(k, v)| a.get(*k) != Some(*v)))
        .map(|(k, _)| k.0.clone())
        .min()
}

fn dosis_del_dia(m: &Tomas, dia: &str, nombre_momento: &dyn Fn(i64) -> String) -> String {
    let partes: Vec<String> = m
        .iter()
        .filter(|(k, _)| k.0 == dia)
        .map(|(k, c)| {
            let n = cantidad_corta(*c as f64 / 4.0);
            let cuando = nombre_momento(k.1).to_lowercase();
            if k.2 {
                format!("{n} si precisa ({cuando})")
            } else {
                format!("{n} en {cuando}")
            }
        })
        .collect();
    if partes.is_empty() {
        "nada ese día".to_string()
    } else {
        partes.join(" y ")
    }
}

fn mismo_nombre(a: &str, b: &str) -> bool {
    let n = |s: &str| colapsar_espacios_js(trim_js(s)).to_lowercase();
    n(a) == n(b)
}

fn comparar_uno(
    antes: Option<&PautaDeMedicamento>,
    ahora: Option<&PautaDeMedicamento>,
    nombre_momento: &dyn Fn(i64) -> String,
) -> Option<CambioPauta> {
    let ref_ = ahora.or(antes)?;
    let aparte = ref_.destino == Destino::Aparte;
    let cambio = |tipo, desde: Option<String>, texto: String| CambioPauta {
        tratamiento_id: ref_.tratamiento_id,
        nombre: ref_.nombre.clone(),
        tipo,
        destino: ref_.destino,
        desde,
        texto,
    };
    let vacias = Vec::new();
    let tomas_de =
        |x: Option<&PautaDeMedicamento>| sumar(x.and_then(|p| p.tomas.as_ref()).unwrap_or(&vacias));
    let (a, b) = (tomas_de(antes), tomas_de(ahora));
    let nombre = &ref_.nombre;
    match (antes, ahora) {
        (None, Some(_)) if aparte => {
            let desde = b.keys().map(|k| k.0.clone()).min();
            return Some(cambio(
                TipoCambioPauta::Nuevo,
                desde,
                format!(
                    "{nombre}: es nuevo y se toma aparte; la etiqueta de este blíster no lo dice."
                ),
            ));
        }
        (Some(_), None) if aparte => {
            return Some(cambio(
                TipoCambioPauta::Retirado,
                None,
                format!("{nombre}: ya no se toma aparte, y la etiqueta de este blíster lo sigue diciendo."),
            ));
        }
        _ => {}
    }
    // Sin tomas guardadas (blíster validado con una versión anterior) no hay con qué comparar los días.
    let comparables = [antes, ahora].iter().flatten().all(|p| p.tomas.is_some());
    if let Some(dia) = comparables.then(|| primer_dia_distinto(&a, &b)).flatten() {
        let f = formatear_fecha_es(&dia);
        if a.is_empty() {
            return Some(cambio(
                TipoCambioPauta::Nuevo,
                Some(dia),
                format!("{nombre}: medicamento nuevo desde el {f}; este blíster no lo lleva."),
            ));
        }
        if !b.keys().any(|k| k.0 >= dia) {
            return Some(cambio(
                TipoCambioPauta::Retirado,
                Some(dia),
                if aparte {
                    format!("{nombre} (aparte): ya no se toma desde el {f}, y la etiqueta de este blíster lo sigue diciendo.")
                } else {
                    format!("{nombre}: ya no se toma desde el {f}, y este blíster lo lleva.")
                },
            ));
        }
        let (lleva, toca) = (
            dosis_del_dia(&a, &dia, nombre_momento),
            dosis_del_dia(&b, &dia, nombre_momento),
        );
        return Some(cambio(
            TipoCambioPauta::Cambiado,
            Some(dia),
            if aparte {
                format!("{nombre} (aparte): la pauta ha cambiado desde el {f}. La etiqueta dice {lleva}; ahora toca {toca}.")
            } else {
                format!("{nombre}: la pauta ha cambiado desde el {f}. El blíster lleva {lleva}; ahora toca {toca}.")
            },
        ));
    }
    if let (Some(x), Some(y)) = (antes, ahora) {
        if !mismo_nombre(&x.nombre, &y.nombre) {
            return Some(cambio(
                TipoCambioPauta::Renombrado,
                None,
                format!(
                    "{}: en la ficha figura ahora como «{}». Lo que lleva el blíster se validó con el nombre y la dosis de antes.",
                    x.nombre, y.nombre
                ),
            ));
        }
    }
    None
}

/// Lo validado frente a la pauta de hoy. Vacío = el blíster sigue siendo lo que toca. En orden: primero lo que cambia
/// antes, y a igualdad de día, por tratamiento.
pub fn comparar_pautas(
    validada: &[PautaDeMedicamento],
    hoy: &[PautaDeMedicamento],
    nombre_momento: &dyn Fn(i64) -> String,
) -> Vec<CambioPauta> {
    let mut out: Vec<CambioPauta> = Vec::new();
    for destino in [Destino::Blister, Destino::Aparte] {
        let de = |l: &[PautaDeMedicamento], id: i64| {
            l.iter()
                .find(|p| p.destino == destino && p.tratamiento_id == id)
                .cloned()
        };
        let mut ids: Vec<i64> = validada
            .iter()
            .chain(hoy)
            .filter(|p| p.destino == destino)
            .map(|p| p.tratamiento_id)
            .collect();
        ids.sort_unstable();
        ids.dedup();
        for id in ids {
            let (a, b) = (de(validada, id), de(hoy, id));
            out.extend(comparar_uno(a.as_ref(), b.as_ref(), nombre_momento));
        }
    }
    out.sort_by(|x, y| {
        // Lo que no depende del día (None) va al final.
        let k = |c: &CambioPauta| (c.desde.is_none(), c.desde.clone(), c.tratamiento_id);
        k(x).cmp(&k(y))
    });
    out
}

/// Por qué no se puede entregar. Códigos estables.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum CodigoImpedimento {
    PacienteNoActivo,
    SpdCaducado,
    PautaCambiada,
    AlertaCalidad,
}

impl CodigoImpedimento {
    pub fn como_str(self) -> &'static str {
        match self {
            Self::PacienteNoActivo => "PACIENTE_NO_ACTIVO",
            Self::SpdCaducado => "SPD_CADUCADO",
            Self::PautaCambiada => "PAUTA_CAMBIADA",
            Self::AlertaCalidad => "ALERTA_CALIDAD",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImpedimentoEntrega {
    pub codigo: CodigoImpedimento,
    pub texto: String,
}

/// Qué se puede hacer con un blíster que no se puede entregar.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SalidaEntrega {
    /// «Corregir el blíster»: se anula y se prepara otro del mismo periodo.
    Corregir,
    /// El periodo ya ha empezado: un blíster nuevo no puede empezar antes de prepararse. Se anula y se prepara otro
    /// con los días que quedan.
    AnularYPreparar,
    /// El paciente no está activo: se anula (o se reactiva al paciente si es un error).
    Anular,
}

/// Resultado de revisar un blíster VALIDADO antes de entregarlo.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RevisionEntrega {
    /// Vacío = se puede entregar.
    pub impedimentos: Vec<ImpedimentoEntrega>,
    /// Sólo si hay impedimentos.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub salida: Option<SalidaEntrega>,
}

/// Lo que se sabe del blíster y del paciente en el momento de entregar.
#[derive(Debug, Clone, Copy)]
pub struct DatosEntrega<'a> {
    pub hoy: &'a str,
    /// Primer día del blíster.
    pub fecha_inicio: &'a str,
    /// Último día en que vale (inclusive).
    pub caducidad_spd: &'a str,
    /// `activo`, `pausado`, `baja`, `fallecido`.
    pub estado_paciente: &'a str,
    /// Cambios de `comparar_pautas`.
    pub cambios: &'a [CambioPauta],
    /// La pauta de hoy no se ha podido calcular (pauta mal definida…): sin saber qué toca, no se entrega.
    pub pauta_no_comprobable: Option<&'a str>,
    /// Alertas de calidad sobre las cajas del blíster.
    pub alertas: &'a [String],
}

/// Todo lo que impide entregar, no sólo lo primero: quien está en el mostrador tiene que ver el problema entero.
pub fn revisar_entrega(d: &DatosEntrega<'_>) -> RevisionEntrega {
    let mut out: Vec<ImpedimentoEntrega> = Vec::new();
    let mut poner = |codigo, texto: String| out.push(ImpedimentoEntrega { codigo, texto });
    let activo = d.estado_paciente == "activo";
    if !activo {
        let como = match d.estado_paciente {
            "baja" => "de baja",
            otro => otro,
        };
        poner(
            CodigoImpedimento::PacienteNoActivo,
            format!("El paciente figura como «{como}» en su ficha."),
        );
    }
    if d.hoy > d.caducidad_spd {
        poner(
            CodigoImpedimento::SpdCaducado,
            format!(
                "El blíster caducó el {}.",
                formatear_fecha_es(d.caducidad_spd)
            ),
        );
    }
    if let Some(t) = d.pauta_no_comprobable {
        poner(
            CodigoImpedimento::PautaCambiada,
            format!("No se puede comprobar si el blíster sigue siendo lo que toca: {t}"),
        );
    }
    for c in d.cambios {
        poner(CodigoImpedimento::PautaCambiada, c.texto.clone());
    }
    for a in d.alertas {
        poner(CodigoImpedimento::AlertaCalidad, a.clone());
    }
    let salida = if out.is_empty() {
        None
    } else if !activo {
        Some(SalidaEntrega::Anular)
    } else if d.hoy > d.fecha_inicio {
        Some(SalidaEntrega::AnularYPreparar)
    } else {
        Some(SalidaEntrega::Corregir)
    };
    RevisionEntrega {
        impedimentos: out,
        salida,
    }
}

impl SalidaEntrega {
    /// Qué hacer, dicho a quien está entregando.
    pub fn texto(self) -> &'static str {
        match self {
            Self::Corregir => "Usa «Corregir este blíster»: éste queda anulado y se prepara otro con la pauta de hoy.",
            Self::AnularYPreparar => {
                "Su periodo ya ha empezado: anula este blíster y prepara uno nuevo con los días que quedan."
            }
            Self::Anular => {
                "Anula este blíster (sus unidades vuelven a las cajas). Si el paciente sigue en el servicio, reactívalo antes en su ficha."
            }
        }
    }
}

impl RevisionEntrega {
    pub fn entregable(&self) -> bool {
        self.impedimentos.is_empty()
    }
    /// Los impedimentos y la salida en una frase, para el mensaje de error.
    pub fn mensaje(&self) -> String {
        let textos: Vec<&str> = self.impedimentos.iter().map(|i| i.texto.as_str()).collect();
        format!(
            "No se puede entregar: {} {}",
            textos.join(" "),
            self.salida.map_or("", SalidaEntrega::texto)
        )
        .trim_end()
        .to_string()
    }
}
