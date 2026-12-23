//! Cómo y HASTA CUÁNDO se toma cada medicamento, dicho con palabras: lo que lee el paciente en su hoja, quien prepara
//! en la mesa y el farmacéutico mientras escribe la pauta.
//!
//! REGLAS (CLAUDE.md, reglas 1 y 2):
//!  - Aquí no se inventa nada: sólo se ordenan y se fechan las pautas y las instrucciones que escribió el farmacéutico.
//!  - Manda la versión de la pauta vigente CADA DÍA del periodo del blíster. Si cambia a mitad, se dicen las dos, cada
//!    una con sus fechas; nunca una sola como si valiera para todo.
//!  - Una pauta que ya ha terminado no se enseña como si siguiera: se dice que terminó.
//!
//! FUNCIONES PURAS: sin disco, red ni reloj (la fecha de hoy la pone quien llama).

use serde::{Deserialize, Serialize};

use crate::calendario_pauta::{
    dia_semana, dia_toca, exigir_dia, iso_de_dia, numero_dia, pauta_vigente_en, MAX_DIAS_PERIODO,
};
use crate::js::trim_js;
use crate::tipos::{PatronPauta, Pauta};

// ───────────────────────── fechas para leer ─────────────────────────

const DIAS_CORTOS: [&str; 7] = ["lun", "mar", "mié", "jue", "vie", "sáb", "dom"];

/// AAAA-MM-DD → «08/01/2027». Lo que no es una fecha se devuelve tal cual (un dato raro tiene que verse raro).
pub fn fecha_es(iso: &str) -> String {
    match numero_dia(iso) {
        Some(_) => format!("{}/{}/{}", &iso[8..10], &iso[5..7], &iso[..4]),
        None => iso.to_string(),
    }
}

/// AAAA-MM-DD → «vie 08/01/2027».
pub fn fecha_dia_es(iso: &str) -> String {
    match numero_dia(iso) {
        Some(n) => format!(
            "{} {}",
            DIAS_CORTOS[dia_semana(n) as usize - 1],
            fecha_es(iso)
        ),
        None => iso.to_string(),
    }
}

// ───────────────────────── qué pauta manda en cada tramo del periodo ─────────────────────────

/// Días seguidos del periodo en los que manda la misma versión de la pauta.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TramoPauta {
    /// Posición de la versión en la lista que se pasó.
    pub indice: usize,
    pub desde: String,
    pub hasta: String,
}

/// Tramos del periodo `desde`…`hasta` (inclusive) con la versión que manda en cada uno. Los días sin ninguna pauta
/// vigente no salen (y separan tramos).
pub fn tramos_de_pauta(
    versiones: &[Pauta],
    desde: &str,
    hasta: &str,
) -> Result<Vec<TramoPauta>, String> {
    let d = exigir_dia(desde, "desde")?;
    let h = exigir_dia(hasta, "hasta")?;
    if h < d {
        return Err(format!("Rango invertido: {desde} es posterior a {hasta}"));
    }
    if h - d + 1 > MAX_DIAS_PERIODO {
        return Err(format!(
            "El periodo supera el máximo de {MAX_DIAS_PERIODO} días"
        ));
    }
    let mut out: Vec<TramoPauta> = Vec::new();
    let mut seguido = false;
    for n in d..=h {
        let dia = iso_de_dia(n);
        let Some(p) = pauta_vigente_en(versiones, &dia)? else {
            seguido = false;
            continue;
        };
        let indice = versiones
            .iter()
            .position(|v| std::ptr::eq(v, p))
            .unwrap_or_default();
        match out.last_mut() {
            Some(t) if seguido && t.indice == indice => t.hasta = dia,
            _ => out.push(TramoPauta {
                indice,
                desde: dia.clone(),
                hasta: dia,
            }),
        }
        seguido = true;
    }
    Ok(out)
}

/// Qué pasa con la pauta de un medicamento en el periodo de un blíster.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VigenciaPeriodo {
    /// No tiene ninguna pauta escrita.
    SinPauta,
    /// Todas sus pautas acabaron antes del periodo (último día de la más larga).
    Terminada { el: String },
    /// Ninguna vale todavía en el periodo: la primera empieza ese día.
    SinEmpezar { el: String },
    /// Vale algún día del periodo.
    Vigente(Vec<TramoPauta>),
}

pub fn vigencia_en_periodo(
    versiones: &[Pauta],
    desde: &str,
    hasta: &str,
) -> Result<VigenciaPeriodo, String> {
    if versiones.is_empty() {
        return Ok(VigenciaPeriodo::SinPauta);
    }
    let tramos = tramos_de_pauta(versiones, desde, hasta)?;
    if !tramos.is_empty() {
        return Ok(VigenciaPeriodo::Vigente(tramos));
    }
    // Las fechas son ISO y ya se han comprobado (`pauta_vigente_en`): se comparan como texto.
    if let Some(el) = versiones
        .iter()
        .map(|v| v.vigente_desde.as_str())
        .filter(|x| *x > hasta)
        .min()
    {
        return Ok(VigenciaPeriodo::SinEmpezar { el: el.to_string() });
    }
    let el = versiones
        .iter()
        .filter_map(|v| v.vigente_hasta.as_deref())
        .max()
        .unwrap_or(desde);
    Ok(VigenciaPeriodo::Terminada { el: el.to_string() })
}

// ───────────────────────── fin de la pauta ─────────────────────────

/// Último día con pauta de un tratamiento, si lo tiene.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FinPauta {
    /// AAAA-MM-DD.
    pub hasta: String,
    /// Ese día ya ha pasado: no entra en más blísteres.
    pub terminada: bool,
}

/// Fin del tratamiento según TODAS sus versiones. `None` si alguna no tiene fin (o no hay ninguna).
pub fn fin_de_pauta(versiones: &[Pauta], hoy: &str) -> Result<Option<FinPauta>, String> {
    let h = exigir_dia(hoy, "La fecha")?;
    let mut fin: Option<i64> = None;
    for v in versiones {
        let Some(vh) = &v.vigente_hasta else {
            return Ok(None);
        };
        let n = exigir_dia(vh, "vigenteHasta")?;
        fin = Some(fin.map_or(n, |f| f.max(n)));
    }
    Ok(fin.map(|n| FinPauta {
        hasta: iso_de_dia(n),
        terminada: n < h,
    }))
}

/// ¿Las cajas llegan hasta el último día de la pauta? `dias_cobertura` cuenta desde hoy, hoy incluido.
pub fn cubre_hasta_el_final(dias_cobertura: f64, fin: &FinPauta, hoy: &str) -> bool {
    match (numero_dia(hoy), numero_dia(&fin.hasta)) {
        (Some(h), Some(f)) => !fin.terminada && dias_cobertura >= (f - h + 1) as f64,
        _ => false,
    }
}

/// Último día en que TOCA toma (en una pauta de lunes, el último lunes). `None` si la pauta no tiene fin, si es «si
/// precisa» o si no toca ninguna.
pub fn ultima_toma(pauta: &Pauta) -> Result<Option<String>, String> {
    let desde = exigir_dia(&pauta.vigente_desde, "vigenteDesde")?;
    let Some(vh) = &pauta.vigente_hasta else {
        return Ok(None);
    };
    if pauta.patron == PatronPauta::SiPrecisa {
        return Ok(None);
    }
    let mut n = exigir_dia(vh, "vigenteHasta")?;
    while n >= desde {
        let dia = iso_de_dia(n);
        if dia_toca(pauta, &dia)? {
            return Ok(Some(dia));
        }
        n -= 1;
    }
    Ok(None)
}

// ───────────────────────── textos fechados para la hoja ─────────────────────────

/// Un texto por día (o ninguno) → las líneas que se imprimen. Si es el mismo todos los días sale tal cual; si cambia, o
/// sólo vale unos días, cada uno lleva sus fechas. `dias` tiene que venir ordenado por fecha.
pub fn textos_con_fechas(dias: &[(String, Option<String>)]) -> Vec<String> {
    struct Grupo {
        desde: String,
        hasta: String,
        texto: Option<String>,
    }
    let mut grupos: Vec<Grupo> = Vec::new();
    for (fecha, texto) in dias {
        let texto = texto
            .as_deref()
            .map(trim_js)
            .filter(|t| !t.is_empty())
            .map(str::to_string);
        match grupos.last_mut() {
            Some(g) if g.texto == texto => g.hasta = fecha.clone(),
            _ => grupos.push(Grupo {
                desde: fecha.clone(),
                hasta: fecha.clone(),
                texto,
            }),
        }
    }
    let unico = grupos.len() == 1;
    grupos
        .into_iter()
        .filter_map(|g| {
            let t = g.texto?;
            Some(if unico {
                t
            } else if g.desde == g.hasta {
                format!("El {}: {t}", fecha_es(&g.desde))
            } else {
                format!("Del {} al {}: {t}", fecha_es(&g.desde), fecha_es(&g.hasta))
            })
        })
        .collect()
}

/// Posología de un medicamento que va aparte, con sus fechas cuando no vale para todo el periodo: «1 desayuno, a diario
/// (hasta el 08/01/2027)». `textos[i]` es el de `tramos[i]`; `fin` es el último día del tratamiento, si lo tiene.
pub fn posologia_con_vigencia(
    tramos: &[TramoPauta],
    textos: &[String],
    desde: &str,
    hasta: &str,
    fin: Option<&str>,
) -> String {
    let ultimo = tramos.len().saturating_sub(1);
    tramos
        .iter()
        .zip(textos)
        .enumerate()
        .map(|(i, (t, texto))| {
            let ini = (t.desde.as_str() > desde).then(|| fecha_es(&t.desde));
            let fin = if t.hasta.as_str() < hasta {
                Some(fecha_es(&t.hasta))
            } else if i == ultimo {
                fin.map(fecha_es)
            } else {
                None
            };
            match (ini, fin) {
                (None, None) => texto.clone(),
                (Some(a), None) => format!("{texto} (desde el {a})"),
                (None, Some(b)) => format!("{texto} (hasta el {b})"),
                (Some(a), Some(b)) if a == b => format!("{texto} (sólo el {a})"),
                (Some(a), Some(b)) => format!("{texto} (del {a} al {b})"),
            }
        })
        .collect::<Vec<_>>()
        .join("; después, ")
}

// ───────────────────────── lo que se dice mientras se escribe la pauta ─────────────────────────

/// Qué va a pasar al terminar la pauta, con palabras.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FraseFin {
    pub texto: String,
    /// Hay que mirarlo dos veces (la pauta ya ha pasado o no toca ninguna toma).
    pub atencion: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExplicacionPauta {
    /// Ausente si la pauta no tiene fin.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fin: Option<FraseFin>,
    /// Lo que le va a faltar a la hoja del paciente. Avisa, no bloquea.
    pub avisos: Vec<String>,
}

pub const AVISO_SI_PRECISA_SIN_CUANTO: &str = "La hoja del paciente dirá sólo «si precisa». Escribe en las instrucciones cuánto puede tomar, cada cuánto y el máximo al día.";
pub const AVISO_APARTE_SIN_UNIDAD: &str = "La hoja del paciente dirá la cantidad, pero no de qué. Escribe la unidad en las instrucciones: sobres, inhalaciones, gotas, ml…";

/// Explica la pauta que se está escribiendo: qué pasa cuando termine y qué le falta a la hoja del paciente.
/// `emblistable` = va en el blíster. `Err` si la pauta está mal configurada (lo mismo que `dia_toca`).
pub fn explicar_pauta(
    pauta: &Pauta,
    instrucciones: Option<&str>,
    emblistable: bool,
    hoy: &str,
) -> Result<ExplicacionPauta, String> {
    let si_precisa = pauta.patron == PatronPauta::SiPrecisa;
    let sin_texto = instrucciones.map(trim_js).unwrap_or_default().is_empty();
    let mut avisos = Vec::new();
    if sin_texto && si_precisa {
        avisos.push(AVISO_SI_PRECISA_SIN_CUANTO.to_string());
    } else if sin_texto && !emblistable {
        avisos.push(AVISO_APARTE_SIN_UNIDAD.to_string());
    }
    let Some(hasta) = pauta.vigente_hasta.as_deref() else {
        return Ok(ExplicacionPauta { fin: None, avisos });
    };
    let pasada = exigir_dia(hasta, "vigenteHasta")? < exigir_dia(hoy, "La fecha")?;
    let papel = "la etiqueta y en la hoja del paciente";
    let fin = if si_precisa {
        FraseFin {
            texto: if pasada {
                format!(
                    "Esta pauta ya terminó el {}: no saldrá en {papel}.",
                    fecha_dia_es(hasta)
                )
            } else {
                format!(
                    "Vale hasta el {}. Después deja de salir en {papel}.",
                    fecha_dia_es(hasta)
                )
            },
            atencion: pasada,
        }
    } else {
        match ultima_toma(pauta)? {
            None => FraseFin {
                texto: format!(
                    "Entre el {} y el {} no toca ninguna toma: revisa las fechas.",
                    fecha_dia_es(&pauta.vigente_desde),
                    fecha_dia_es(hasta)
                ),
                atencion: true,
            },
            Some(u) => {
                let despues = match (pasada, emblistable) {
                    (false, true) => "Después deja de entrar en el blíster.".to_string(),
                    (false, false) => format!("Después deja de salir en {papel}."),
                    (true, true) => "Ya ha pasado: no entrará en ningún blíster nuevo.".to_string(),
                    (true, false) => format!("Ya ha pasado: no saldrá en {papel}."),
                };
                let vale = if u == hasta {
                    String::new()
                } else {
                    format!(" (la pauta vale hasta el {})", fecha_dia_es(hasta))
                };
                FraseFin {
                    texto: format!("Última toma: {}{vale}. {despues}", fecha_dia_es(&u)),
                    atencion: pasada,
                }
            }
        }
    };
    Ok(ExplicacionPauta {
        fin: Some(fin),
        avisos,
    })
}

// ───────────────────────── medicación aparte sin posología ─────────────────────────

/// Aviso de «Revisar» para un medicamento que va aparte y del que no se ha escrito cómo se toma. No inventa nada: dice
/// que la hoja saldrá sin ello. `None` si tiene pauta o nota (la nota de lo que va aparte se imprime).
pub fn aviso_aparte_sin_posologia(
    nombre: &str,
    versiones: &[Pauta],
    nota: Option<&str>,
) -> Option<String> {
    let con_nota = nota.is_some_and(|n| !trim_js(n).is_empty());
    (versiones.is_empty() && !con_nota).then(|| {
        format!("{nombre}: se da aparte sin decir cómo se toma: la hoja del paciente saldrá sin su posología. Define su pauta o escribe la nota en el tratamiento.")
    })
}
