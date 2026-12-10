//! Port de `src/dominio/entrada-envase.ts`.
//!
//! Validación de la ENTRADA de un envase (docs/04-flujos.md §4.2).
//!
//! DECISIÓN DE ANTONIO: el DataMatrix es OPCIONAL (y con él el nº de serie), pero LOTE y CADUCIDAD son
//! OBLIGATORIOS. Sin lector, la entrada manual pasa por los mismos controles.
//!
//! FUNCIONES PURAS: sin disco, red ni interfaz. «Hoy» y todo el contexto (envases ya registrados, catálogo,
//! alertas) entran por parámetro.
//!
//! Reglas de seguridad:
//!  - NUNCA adivina un lote, una caducidad ni un CN: lo que falta o no se entiende bloquea y se pregunta.
//!  - Si hay lectura del DataMatrix y el teclado la contradice, gana el CÓDIGO (lo imprimió el fabricante) y se avisa.
//!  - Si la lectura es ambigua (el lector se comió el separador GS) se pide confirmar: no se usa ninguna de las
//!    interpretaciones.
//!  - El lote sólo se toca para quitar espacios sobrantes (y se avisa); mayúsculas y minúsculas se conservan tal cual.

use std::collections::HashSet;
use std::sync::OnceLock;

use chrono::NaiveDate;
use regex::Regex;
use serde::{Deserialize, Serialize};

use crate::alertas_calidad::{clave_cn, clave_lote};
use crate::gs1::{
    es_espacio_js, normalizar_cn, numero_js, parsear_gs1, trim_js, ultimo_dia_mes_js, OpcionesGS1,
};

/// La `AlertaCalidad` del TS de este módulo (cn?, lote?, referencia) es un subconjunto de la de
/// `alertas_calidad`: se usa ésa, con el mismo JSON.
pub use crate::alertas_calidad::AlertaCalidad;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Aviso {
    pub codigo: String,
    pub texto: String,
}

/// Ninguna caja de medicamento tiene más unidades que esto: por encima es un error al teclear.
pub const MAX_UNIDADES_ENVASE: f64 = 9999.0;

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EntradaEnvase {
    /// Cualquier forma que normalice `gs1::normalizar_cn` (puede venir vacío si hay DataMatrix).
    pub cn: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lote: Option<String>,
    /// AAAA-MM-DD, MM/AAAA o MM/AA (en estos dos, el último día del mes).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub caducidad: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub numero_serie: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lectura_datamatrix: Option<String>,
    pub unidades: f64,
    /// Hoy, AAAA-MM-DD.
    pub hoy: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EnvaseExistente {
    pub cn: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub numero_serie: Option<String>,
    pub lote: String,
    pub estado: String,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ContextoEntrada {
    pub envases_existentes: Vec<EnvaseExistente>,
    /// CN (6 dígitos) del catálogo local.
    pub cn_conocidos: HashSet<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cn_ultimo_de_la_linea: Option<String>,
    pub alertas_calidad: Vec<AlertaCalidad>,
    /// Por defecto 60.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dias_aviso_caducidad: Option<f64>,
    /// Fin previsto del periodo de uso (AAAA-MM-DD): no debe caducar antes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fin_previsto_periodo: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OrigenLectura {
    Datamatrix,
    Manual,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EnvaseNormalizado {
    pub cn: String,
    pub lote: String,
    pub caducidad: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub numero_serie: Option<String>,
    pub origen_lectura: OrigenLectura,
    pub unidades: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ResultadoEntrada {
    pub ok: bool,
    pub bloqueos: Vec<Aviso>,
    pub atencion: Vec<Aviso>,
    pub info: Vec<Aviso>,
    /// Sólo si ok: lo que se puede guardar.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub envase_normalizado: Option<EnvaseNormalizado>,
}

pub const DIAS_AVISO_CADUCIDAD_POR_DEFECTO: f64 = 60.0;

/// (año, mes, día) de `^(\d{4})-(\d{2})-(\d{2})$` (dígitos ASCII, como `\d` en JS).
fn partes_iso(s: &str) -> Option<(i64, u32, u32)> {
    let b = s.as_bytes();
    if b.len() != 10 || b[4] != b'-' || b[7] != b'-' {
        return None;
    }
    if !b
        .iter()
        .enumerate()
        .all(|(i, c)| i == 4 || i == 7 || c.is_ascii_digit())
    {
        return None;
    }
    Some((
        s[0..4].parse().ok()?,
        s[5..7].parse().ok()?,
        s[8..10].parse().ok()?,
    ))
}

fn fecha_iso_valida(s: &str) -> bool {
    let Some((a, mes, d)) = partes_iso(s) else {
        return false;
    };
    if !(1..=12).contains(&mes) || d < 1 {
        return false;
    }
    d <= ultimo_dia_mes_js(a, mes)
}

fn re_mes_anio() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        // `\s` de JS escrito a mano: la clase `\s` de Rust no es la misma.
        let s = r"[\t\n\x0B\x0C\r \x{A0}\x{1680}\x{2000}-\x{200A}\x{2028}\x{2029}\x{202F}\x{205F}\x{3000}\x{FEFF}]";
        Regex::new(&format!(r"^([0-9]{{1,2}}){s}*[/-]{s}*([0-9]{{4}}|[0-9]{{2}})$")).expect("expresión válida")
    })
}

fn re_letra_o_cifra() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"[\p{L}\p{N}]").expect("expresión válida"))
}

/// AAAA-MM-DD | MM/AAAA | MM/AA → AAAA-MM-DD (último día del mes en los dos últimos formatos). None si no se
/// entiende: no se adivina.
///
/// Corregido en la migración (seguridad del paciente): en el TS un año de 4 cifras por debajo de 1000 («02/0028»)
/// salía como «28-02-29», que al compararse como texto no contaba como caducado ni daba ningún aviso: la caja
/// entraba sin que nadie lo viera. Ahora ese año no se entiende como fecha → `None` → CADUCIDAD_INVALIDA, que bloquea.
pub fn parsear_caducidad(texto: &str) -> Option<String> {
    let t = trim_js(texto);
    if fecha_iso_valida(t) {
        return Some(t.to_string());
    }
    let m = re_mes_anio().captures(t)?;
    let mes: u32 = m[1].parse().ok()?;
    if !(1..=12).contains(&mes) {
        return None;
    }
    let a = &m[2];
    let anio: i64 = if a.len() == 2 {
        2000 + a.parse::<i64>().ok()?
    } else {
        a.parse().ok()?
    };
    if anio < 1000 {
        return None;
    }
    let ultimo = ultimo_dia_mes_js(anio, mes);
    Some(format!("{anio}-{mes:02}-{ultimo:02}"))
}

/// Días entre dos fechas como `Math.round((Date.parse(hasta+'T00:00:00Z') - Date.parse(desde+…)) / 86400000)`.
/// NaN si alguna no es AAAA-MM-DD (p. ej. «28-02-29», que puede salir de `parsear_caducidad`): `Date.parse` da NaN.
fn dias_entre(desde: &str, hasta: &str) -> f64 {
    let fecha = |s: &str| {
        partes_iso(s).and_then(|(a, m, d)| NaiveDate::from_ymd_opt(i32::try_from(a).ok()?, m, d))
    };
    match (fecha(desde), fecha(hasta)) {
        (Some(a), Some(b)) => (b - a).num_days() as f64,
        _ => f64::NAN,
    }
}

/// `l.trim().replace(/\s+/g, ' ')`.
fn limpiar_lote(l: &str) -> String {
    let mut out = String::new();
    let mut en_espacio = false;
    for c in trim_js(l).chars() {
        if es_espacio_js(c) {
            if !en_espacio {
                out.push(' ');
            }
            en_espacio = true;
        } else {
            out.push(c);
            en_espacio = false;
        }
    }
    out
}

fn no_vacio(s: Option<&str>) -> Option<&str> {
    s.filter(|x| !x.is_empty())
}

/// Err(«hoy» debe ser AAAA-MM-DD) es el `RangeError` del TS: un error de programación, no un resultado.
pub fn validar_entrada_envase(
    entrada: &EntradaEnvase,
    contexto: &ContextoEntrada,
) -> Result<ResultadoEntrada, String> {
    if !fecha_iso_valida(&entrada.hoy) {
        return Err("«hoy» debe ser AAAA-MM-DD".to_string());
    }
    let hoy = entrada.hoy.as_str();
    let mut bloqueos: Vec<Aviso> = Vec::new();
    let mut atencion: Vec<Aviso> = Vec::new();
    let mut info: Vec<Aviso> = Vec::new();
    let av = |codigo: &str, texto: String| Aviso {
        codigo: codigo.to_string(),
        texto,
    };

    // ── 1. Lectura del DataMatrix (opcional) ───────────────────────────────
    let mut origen = OrigenLectura::Manual;
    let mut cn_codigo: Option<String> = None;
    let mut lote_codigo: Option<String> = None;
    let mut caducidad_codigo: Option<String> = None;
    let mut serie_codigo: Option<String> = None;
    let mut lectura_ambigua = false;

    if let Some(lectura) = entrada
        .lectura_datamatrix
        .as_deref()
        .filter(|l| !trim_js(l).is_empty())
    {
        let hoy_fecha = partes_iso(hoy)
            .and_then(|(a, m, d)| NaiveDate::from_ymd_opt(i32::try_from(a).ok()?, m, d));
        let l = parsear_gs1(
            lectura,
            &OpcionesGS1 {
                separadores: None,
                hoy: hoy_fecha,
            },
        );
        if l.gtin.is_none() {
            atencion.push(av("LECTURA_NO_VALIDA", "El DataMatrix no se ha podido leer: se usan los datos tecleados. Comprueba lote y caducidad con la caja.".to_string()));
        } else if l.ambiguo {
            lectura_ambigua = true;
            bloqueos.push(av("LECTURA_AMBIGUA", "La lectura del DataMatrix es ambigua (el lector no envió el separador entre lote y serie). Confirma el lote y el nº de serie mirando la caja y vuelve a introducirlos.".to_string()));
        } else {
            origen = OrigenLectura::Datamatrix;
            cn_codigo = l.cn;
            lote_codigo = l.lote;
            caducidad_codigo = l.caducidad;
            serie_codigo = l.serie;
            for a in l.avisos {
                atencion.push(av("LECTURA_AVISO", a));
            }
        }
    }

    // ── 2. CN ──────────────────────────────────────────────────────────────
    let cn_escrito = !trim_js(&entrada.cn).is_empty();
    let cn_teclado = if cn_escrito {
        normalizar_cn(&entrada.cn)
    } else {
        None
    };
    let mut cn: Option<String> = None;
    if let Some(cc) = no_vacio(cn_codigo.as_deref()) {
        cn = Some(cc.to_string());
        match &cn_teclado {
            Some(ct) if ct != cc => atencion.push(av(
                "CN_CONTRADICE_CODIGO",
                format!("El CN tecleado ({ct}) no coincide con el del DataMatrix ({cc}). Se usa el del código: comprueba que la caja es la que crees."),
            )),
            None if cn_escrito => atencion.push(av(
                "CN_TECLEADO_NO_VALIDO",
                format!("El CN tecleado no es válido; se usa el del DataMatrix ({cc})."),
            )),
            _ => {}
        }
    } else if let Some(ct) = cn_teclado {
        cn = Some(ct);
    } else {
        bloqueos.push(av("CN_INVALIDO", "El código nacional no es válido: debe tener 6 dígitos (con o sin dígito de control) o ser un EAN-13 español.".to_string()));
    }

    // ── 3. Lote ────────────────────────────────────────────────────────────
    let mut lote: Option<String> = None;
    let lote_tecleado_crudo = entrada.lote.as_deref().unwrap_or_default();
    let lote_teclado = limpiar_lote(lote_tecleado_crudo);
    if let Some(lc) = no_vacio(lote_codigo.as_deref()) {
        lote = Some(lc.to_string());
        if !lote_teclado.is_empty() && lote_teclado != lc {
            atencion.push(av(
                "LOTE_CONTRADICE_CODIGO",
                format!("El lote tecleado («{lote_teclado}») no coincide con el del DataMatrix («{lc}»). Se usa el del código."),
            ));
        }
    } else if !lote_teclado.is_empty() && !re_letra_o_cifra().is_match(&lote_teclado) {
        // «,,,» o «-» no son un lote: es como no haberlo leído.
        bloqueos.push(av(
            "LOTE_INVALIDO",
            format!("El lote «{lote_teclado}» no contiene letras ni cifras. Es obligatorio: léelo en la caja."),
        ));
    } else if !lote_teclado.is_empty() {
        if lote_teclado != lote_tecleado_crudo {
            atencion.push(av(
                "LOTE_NORMALIZADO",
                format!("Se han quitado espacios sobrantes del lote: «{lote_tecleado_crudo}» → «{lote_teclado}». Comprueba que es el de la caja."),
            ));
        }
        if lote_teclado.bytes().any(|b| b.is_ascii_lowercase()) {
            info.push(av("LOTE_CON_MINUSCULAS", "El lote lleva minúsculas; se guarda tal cual. Los lotes suelen ir en mayúsculas: compruébalo con la caja.".to_string()));
        }
        lote = Some(lote_teclado);
    } else if !lectura_ambigua {
        bloqueos.push(av(
            "FALTA_LOTE",
            "Falta el lote. Es obligatorio: léelo en la caja.".to_string(),
        ));
    }

    // ── 4. Caducidad ───────────────────────────────────────────────────────
    let mut caducidad: Option<String> = None;
    let cad_tecleada_txt = trim_js(entrada.caducidad.as_deref().unwrap_or_default());
    let cad_teclada = if cad_tecleada_txt.is_empty() {
        None
    } else {
        parsear_caducidad(cad_tecleada_txt)
    };
    if let Some(cc) = no_vacio(caducidad_codigo.as_deref()) {
        caducidad = Some(cc.to_string());
        match &cad_teclada {
            Some(ct) if ct != cc => atencion.push(av(
                "CADUCIDAD_CONTRADICE_CODIGO",
                format!("La caducidad tecleada ({ct}) no coincide con la del DataMatrix ({cc}). Se usa la del código."),
            )),
            None if !cad_tecleada_txt.is_empty() => atencion.push(av(
                "CADUCIDAD_TECLEADA_NO_VALIDA",
                format!("La caducidad tecleada («{cad_tecleada_txt}») no se entiende; se usa la del DataMatrix ({cc})."),
            )),
            _ => {}
        }
    } else if cad_tecleada_txt.is_empty() {
        if !lectura_ambigua {
            bloqueos.push(av(
                "FALTA_CADUCIDAD",
                "Falta la caducidad. Es obligatoria: léela en la caja.".to_string(),
            ));
        }
    } else if let Some(ct) = cad_teclada {
        if !fecha_iso_valida(cad_tecleada_txt) {
            info.push(av(
                "CADUCIDAD_FIN_DE_MES",
                format!("«{cad_tecleada_txt}» se interpreta como el último día del mes: {ct}."),
            ));
        }
        caducidad = Some(ct);
    } else {
        bloqueos.push(av(
            "CADUCIDAD_INVALIDA",
            format!(
                "La caducidad «{cad_tecleada_txt}» no es válida. Usa AAAA-MM-DD, MM/AAAA o MM/AA."
            ),
        ));
    }

    if let Some(cad) = caducidad.as_deref() {
        if cad < hoy {
            bloqueos.push(av("CADUCADO", format!("El envase está caducado ({cad}).")));
        } else {
            let dias = dias_entre(hoy, cad);
            let limite = contexto
                .dias_aviso_caducidad
                .unwrap_or(DIAS_AVISO_CADUCIDAD_POR_DEFECTO);
            if dias <= limite {
                let s = if dias == 1.0 { "" } else { "s" };
                atencion.push(av(
                    "CADUCA_PRONTO",
                    format!(
                        "Caduca en {} día{s} ({cad}). Confírmalo antes de admitirlo.",
                        numero_js(dias)
                    ),
                ));
            }
            if dias > 3650.0 {
                atencion.push(av(
                    "CADUCIDAD_LEJANA",
                    format!("La caducidad ({cad}) está a más de 10 años: probablemente es un error al teclear el año. Compárala con la caja."),
                ));
            }
            if let Some(fin) = no_vacio(contexto.fin_previsto_periodo.as_deref()) {
                if cad < fin {
                    atencion.push(av(
                        "CADUCA_ANTES_DEL_PERIODO",
                        format!("Caduca ({cad}) antes del fin previsto del periodo ({fin})."),
                    ));
                }
            }
        }
    }

    // ── 5. Nº de serie ─────────────────────────────────────────────────────
    let serie_cruda = serie_codigo
        .as_deref()
        .or(entrada.numero_serie.as_deref())
        .unwrap_or_default();
    let serie: Option<String> = Some(trim_js(serie_cruda).to_string()).filter(|s| !s.is_empty());
    if let (Some(sc), Some(ns)) = (
        no_vacio(serie_codigo.as_deref()),
        no_vacio(entrada.numero_serie.as_deref()),
    ) {
        let ns = trim_js(ns);
        if !ns.is_empty() && ns != sc {
            atencion.push(av(
                "SERIE_CONTRADICE_CODIGO",
                format!("El nº de serie tecleado no coincide con el del DataMatrix («{sc}»). Se usa el del código."),
            ));
        }
    }
    if let (Some(s), Some(c)) = (serie.as_deref(), cn.as_deref()) {
        if let Some(dup) = contexto
            .envases_existentes
            .iter()
            .find(|e| e.cn == c && e.numero_serie.as_deref() == Some(s))
        {
            bloqueos.push(av(
                "SERIE_REPETIDA",
                format!(
                    "Ese nº de serie ya está registrado para el CN {c} (lote {}, estado {}): caja duplicada.",
                    dup.lote, dup.estado
                ),
            ));
        }
    }

    // ── 6. Alertas de calidad ──────────────────────────────────────────────
    if let (Some(c), Some(l)) = (cn.as_deref(), lote.as_deref()) {
        for a in &contexto.alertas_calidad {
            let a_cn = no_vacio(a.cn.as_deref());
            let a_lote = no_vacio(a.lote.as_deref());
            let cn_alerta = a_cn.map(|x| clave_cn(Some(x))).filter(|k| !k.is_empty());
            if a_cn.is_some() && cn_alerta.is_none() {
                continue; // alerta mal formada: no casa
            }
            if a_cn.is_none() && a_lote.is_none() {
                continue; // sin CN ni lote no identifica nada
            }
            if let Some(ca) = &cn_alerta {
                if *ca != clave_cn(Some(c)) {
                    continue;
                }
            }
            if let Some(la) = a_lote {
                if clave_lote(Some(la)) != clave_lote(Some(l)) {
                    continue;
                }
            }
            bloqueos.push(av(
                "LOTE_CON_ALERTA",
                format!(
                    "Lote con alerta de calidad ({}). No se admite: apártalo.",
                    a.referencia
                ),
            ));
        }
    }

    // ── 7. CN respecto al catálogo y a la línea ────────────────────────────
    if let Some(c) = cn.as_deref() {
        if !contexto.cn_conocidos.contains(c) {
            atencion.push(av(
                "CN_DESCONOCIDO",
                format!("El CN {c} no está en el catálogo local: hay que consultarlo en CIMA y guardarlo antes de usarlo."),
            ));
        }
        let ultimo = no_vacio(contexto.cn_ultimo_de_la_linea.as_deref()).and_then(normalizar_cn);
        if let Some(u) = ultimo.filter(|u| u != c) {
            atencion.push(av(
                "CN_DISTINTO_DE_LA_LINEA",
                format!("Es un CN distinto del último usado en esta línea ({u}): puede cambiar el aspecto. Confirma la descripción física."),
            ));
        }
    }

    // ── 8. Unidades ────────────────────────────────────────────────────────
    let u = entrada.unidades;
    if !u.is_finite() || u <= 0.0 {
        bloqueos.push(av(
            "UNIDADES_INVALIDAS",
            "Las unidades del envase deben ser mayores que cero.".to_string(),
        ));
    } else if (u * 4.0 - (u * 4.0).round()).abs() > 1e-9 {
        bloqueos.push(av(
            "UNIDADES_NO_MULTIPLO",
            "Las unidades deben ser múltiplo de 0,25 (cuartos de comprimido).".to_string(),
        ));
    } else if u > MAX_UNIDADES_ENVASE {
        bloqueos.push(av(
            "UNIDADES_EXCESIVAS",
            format!(
                "Las unidades del envase ({}) superan el máximo razonable ({}): ¿es un error al teclear?",
                numero_js(u),
                numero_js(MAX_UNIDADES_ENVASE)
            ),
        ));
    }

    let ok = bloqueos.is_empty();
    let envase_normalizado = match (ok, cn, lote, caducidad) {
        (true, Some(cn), Some(lote), Some(caducidad)) => Some(EnvaseNormalizado {
            cn,
            lote,
            caducidad,
            numero_serie: serie,
            origen_lectura: origen,
            unidades: u,
        }),
        _ => None,
    };
    Ok(ResultadoEntrada {
        ok,
        bloqueos,
        atencion,
        info,
        envase_normalizado,
    })
}
