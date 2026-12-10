//! Port de `src/dominio/documentos.ts`.
//!
//! Renderizado de las plantillas de consentimiento (docs/09-consentimientos.md) y estado de los consentimientos
//! firmados de un paciente.
//!
//! FUNCIONES PURAS: sin disco ni red. El texto resultante es EL TEXTO EXACTO que se imprime y del que se guarda el
//! hash SHA-256 (`documento_firmado`).
//!
//! Reglas de seguridad:
//!  - Una variable sin valor NO se imprime en blanco: sale «⟦ruta⟧» y entra en `faltan`, lo que impide imprimir la
//!    versión definitiva.
//!  - Los valores se insertan tal cual en Markdown (no HTML), pero se les quitan los saltos de línea (no pueden abrir
//!    un título ni un párrafo nuevo) y se neutralizan `{{` y `}}` (nunca se re-evalúan ni llegan a otro renderizado).
//!  - Cada valor se limita a 300 caracteres (unidades UTF-16, como `length` en JS), con aviso. Nada se corta en
//!    silencio.
//!  - Los comentarios HTML de la plantilla no se imprimen. El documento impreso NO lleva marca de borrador ni banner.
//!
//! Diferencias con el TS por el sistema de tipos: una `String` de Rust siempre es UTF-8 válido, así que el aviso de
//! «caracteres Unicode inválidos» (`isWellFormed`) no puede darse; la conversión a `String` ya los sustituye por
//! U+FFFD, igual que hacía `toWellFormed`.

use std::collections::HashSet;
use std::sync::OnceLock;

use regex::{Captures, Regex};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::auditoria::{numero_js, sha256_hex};
use crate::documentos_gestion::{colapsar_espacios_js, trim_end_js, trim_js};
pub use crate::documentos_gestion::{
    texto_gestionado_sin_firma, OrigenDocumento, GESTIONABLES_SIN_FIRMA,
};

/// Variables que el programa sabe rellenar (docs/09 §9.4). Una plantilla con otra, falla el test.
pub const VARIABLES_DOCUMENTO: &[&str] = &[
    "farmacia.nombre",
    "farmacia.titular",
    "farmacia.nif",
    "farmacia.direccion",
    "farmacia.municipio",
    "farmacia.telefono",
    "farmacia.email",
    "farmacia.rgpd_contacto",
    "farmacia.rgpd_dpd",
    "paciente.nombre_completo",
    "paciente.dni_nie",
    "paciente.fecha_nacimiento",
    "paciente.direccion",
    "firmante.nombre",
    "firmante.dni_nie",
    "firmante.calidad",
    "fecha.hoy",
    "fecha.efecto",
    "autorizado.nombre",
    "autorizado.dni_nie",
    "autorizado.parentesco",
    "autorizado.telefono",
    "motivo",
    "tabla_envases_devueltos",
    "tabla_envases_sigre",
    "documento.version",
    "documento.id",
];

/// Variables OPCIONALES: vacías no bloquean y se imprimen con su texto. `farmacia.rgpd_dpd`: el delegado de
/// protección de datos sólo existe si la farmacia lo ha designado: se dice con el texto genérico, nunca se inventa.
pub const TEXTOS_OPCIONAL_VACIO: &[(&str, &str)] = &[
    ("motivo", "no indicado"),
    (
        "farmacia.rgpd_dpd",
        "no designado (la farmacia no ha designado delegado de protección de datos; para consultas y para ejercer sus derechos, utilice el contacto indicado)",
    ),
];
pub const VARIABLES_OPCIONALES: &[&str] = &["motivo", "farmacia.rgpd_dpd"];

/// Variables que son tablas de varias líneas: conservan los saltos de línea.
pub const VARIABLES_BLOQUE: &[&str] = &["tabla_envases_devueltos", "tabla_envases_sigre"];

pub const LIMITE_VALOR: usize = 300;
pub const LIMITE_VALOR_BLOQUE: usize = 3000;
pub const TEXTO_OPCIONAL_VACIO: &str = "no indicado";

/// `string | number | null | undefined` del TS. Cualquier otro `Value` (objeto, booleano) cuenta como vacío,
/// igual que en el TS (no se imprime «[object Object]»).
pub type ValorDocumento = Value;

/// Espacio de JS (`\s`) como clase de `regex`.
const S_JS: &str = r"[\t\n\x0B\x0C\r \x{A0}\x{1680}\x{2000}-\x{200A}\x{2028}\x{2029}\x{202F}\x{205F}\x{3000}\x{FEFF}]";

fn re_variable() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    // /\{\{\s*([^{}\s][^{}]*?)\s*\}\}/g
    R.get_or_init(|| {
        let no_s = S_JS.trim_start_matches('[');
        Regex::new(&format!(
            r"\{{\{{{S_JS}*([^{{}}{no_s}[^{{}}]*?){S_JS}*\}}\}}"
        ))
        .expect("regex")
    })
}

fn re_comentario() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    // /<!--([\s\S]*?)-->[ \t]*\r?\n?/g
    R.get_or_init(|| Regex::new(r"(?s)<!--(.*?)-->[ \t]*\r?\n?").expect("regex"))
}

fn re_a_completar() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    // /\[\s*A\s+COMPLETAR[^\]]*\]?/gi — `i` sin `u`: sólo casa las letras ASCII de cada caso.
    R.get_or_init(|| {
        Regex::new(&format!(
            r"\[{S_JS}*[Aa]{S_JS}+[Cc][Oo][Mm][Pp][Ll][Ee][Tt][Aa][Rr][^\]]*\]?"
        ))
        .expect("regex")
    })
}

fn re_invisibles() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"^[\p{Cc}\p{Cf}\p{Z}]*$").expect("regex"))
}

/// De quién es el dato que falta (para que la interfaz mande a completar la ficha correcta).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EntidadFaltante {
    Paciente,
    Firmante,
    Farmacia,
    Autorizado,
    Documento,
    Otro,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FaltaDocumento {
    pub ruta: String,
    pub entidad: EntidadFaltante,
    pub campo: String,
    pub etiqueta: String,
}

fn etiqueta_falta(ruta: &str) -> Option<&'static str> {
    Some(match ruta {
        "farmacia.nombre" => "nombre de la farmacia",
        "farmacia.titular" => "titular de la farmacia",
        "farmacia.nif" => "NIF de la farmacia",
        "farmacia.direccion" => "dirección de la farmacia",
        "farmacia.municipio" => "municipio de la farmacia",
        "farmacia.telefono" => "teléfono de la farmacia",
        "farmacia.email" => "correo de la farmacia",
        "farmacia.rgpd_contacto" => "contacto de protección de datos (o correo de la farmacia)",
        "farmacia.rgpd_dpd" => "delegado de protección de datos",
        "paciente.nombre_completo" => "nombre del paciente",
        "paciente.dni_nie" => "DNI/NIE del paciente",
        "paciente.fecha_nacimiento" => "fecha de nacimiento del paciente",
        "paciente.direccion" => "dirección del paciente",
        "firmante.nombre" => "nombre del firmante",
        "firmante.dni_nie" => "DNI/NIE del firmante",
        "firmante.calidad" => "calidad del firmante",
        "autorizado.nombre" => "nombre de la persona autorizada",
        "autorizado.dni_nie" => "DNI/NIE de la persona autorizada",
        "autorizado.parentesco" => "parentesco de la persona autorizada",
        "autorizado.telefono" => "teléfono de la persona autorizada",
        _ => return None,
    })
}

/// Rutas que faltan → entidad y campo (`farmacia.nif` → farmacia / nif). Una ruta desconocida sale como «otro»,
/// nunca se pierde.
pub fn detalle_faltan(rutas: &[String]) -> Vec<FaltaDocumento> {
    rutas
        .iter()
        .map(|ruta| {
            let mut partes = ruta.split('.');
            let prefijo = partes.next().unwrap_or("");
            let resto: Vec<&str> = partes.collect();
            let entidad = match prefijo {
                "paciente" => EntidadFaltante::Paciente,
                "firmante" => EntidadFaltante::Firmante,
                "farmacia" => EntidadFaltante::Farmacia,
                "autorizado" => EntidadFaltante::Autorizado,
                "documento" | "fecha" => EntidadFaltante::Documento,
                _ => EntidadFaltante::Otro,
            };
            let campo = if resto.is_empty() {
                ruta.clone()
            } else {
                resto.join(".")
            };
            FaltaDocumento {
                ruta: ruta.clone(),
                entidad,
                campo,
                etiqueta: etiqueta_falta(ruta).map_or_else(|| ruta.clone(), str::to_string),
            }
        })
        .collect()
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DocumentoRenderizado {
    pub texto: String,
    /// Rutas sin valor (excepto las opcionales). Bloquean el definitivo.
    pub faltan: Vec<String>,
    /// Lo mismo con la entidad (paciente, firmante, farmacia…) y el campo.
    pub faltan_detalle: Vec<FaltaDocumento>,
    /// SHA-256 hex del texto resultante.
    pub hash: String,
    /// Falta algún dato, queda un «[A COMPLETAR …]», llaves sin resolver o un valor se recortó → false.
    pub imprimible_definitivo: bool,
    /// Fragmentos «[A COMPLETAR …]» que la farmacia debe rellenar en la plantilla.
    pub sin_completar: Vec<String>,
    /// Valores recortados, con saltos de línea quitados, etc.
    pub avisos: Vec<String>,
}

fn quitar_comentarios(plantilla: &str) -> String {
    re_comentario().replace_all(plantilla, "").into_owned()
}

/// Todas las variables distintas de la plantilla, en orden de aparición (ignora las de comentarios).
pub fn variables_de(plantilla: &str) -> Vec<String> {
    let sin = quitar_comentarios(plantilla);
    let mut vistas: Vec<String> = Vec::new();
    for c in re_variable().captures_iter(&sin) {
        let v = trim_js(&c[1]).to_string();
        if !vistas.contains(&v) {
            vistas.push(v);
        }
    }
    vistas
}

/// Rompe TODA pareja de llaves consecutivas (también en «{{{» o «}}}»): cada llave seguida de otra lleva un espacio
/// detrás (`/\{(?=\{)/g` y `/\}(?=\})/g`).
fn neutralizar_llaves(s: &str) -> String {
    let cs: Vec<char> = s.chars().collect();
    let mut out = String::with_capacity(s.len());
    for (i, &c) in cs.iter().enumerate() {
        out.push(c);
        if (c == '{' || c == '}') && cs.get(i + 1) == Some(&c) {
            out.push(' ');
        }
    }
    out
}

fn longitud_utf16(s: &str) -> usize {
    s.encode_utf16().count()
}

/// `s.slice(0, n)` de JS en unidades UTF-16. Un par sustituto partido (que en JS dejaría un sustituto suelto)
/// sale como U+FFFD, que es lo que daría al codificarlo a UTF-8.
fn cortar_utf16(s: &str, n: usize) -> String {
    let u: Vec<u16> = s.encode_utf16().take(n).collect();
    String::from_utf16_lossy(&u)
}

fn limpiar_valor(
    ruta: &str,
    bruto: &str,
    avisos: &mut Vec<String>,
    recortado: &mut bool,
) -> String {
    let es_bloque = VARIABLES_BLOQUE.contains(&ruta);
    let mut v = bruto.replace("\r\n", "\n").replace('\r', "\n");
    if es_bloque {
        let lineas: Vec<String> = v
            .split('\n')
            .map(|l| trim_end_js(&l.replace(['\u{2028}', '\u{2029}'], " ")).to_string())
            .collect();
        v = trim_js(&lineas.join("\n")).to_string();
    } else {
        // replace(/[\n  ]+/g, ' ')
        let mut plano = String::with_capacity(v.len());
        let mut en_salto = false;
        for c in v.chars() {
            if matches!(c, '\n' | '\u{2028}' | '\u{2029}') {
                if !en_salto {
                    plano.push(' ');
                }
                en_salto = true;
            } else {
                plano.push(c);
                en_salto = false;
            }
        }
        let plano = trim_js(&plano).to_string();
        if plano != trim_js(&v) {
            avisos.push(format!(
                "«{ruta}»: se han quitado saltos de línea del valor."
            ));
        }
        v = plano;
    }
    if v.contains("{{") || v.contains("}}") {
        avisos.push(format!(
            "«{ruta}»: el valor contenía «{{{{» o «}}}}» y se ha neutralizado."
        ));
    }
    v = neutralizar_llaves(&v);
    let limite = if es_bloque {
        LIMITE_VALOR_BLOQUE
    } else {
        LIMITE_VALOR
    };
    let largo = longitud_utf16(&v);
    if largo > limite {
        avisos.push(format!(
            "«{ruta}»: el valor tenía {largo} caracteres y se ha recortado a {limite}."
        ));
        *recortado = true;
        // No partir un par sustituto: se cortan los caracteres enteros que caben en `limite` unidades UTF-16.
        let mut usadas = 0;
        let mut corte = String::new();
        for c in v.chars() {
            if usadas + c.len_utf16() > limite {
                break;
            }
            usadas += c.len_utf16();
            corte.push(c);
        }
        v = corte;
    }
    v
}

/// `typeof x === 'string' ? x : (number finito ? String(x) : '')`.
fn crudo_de(v: Option<&Value>) -> String {
    match v {
        Some(Value::String(s)) => s.clone(),
        Some(Value::Number(n)) => n
            .as_f64()
            .filter(|x| x.is_finite())
            .map(numero_js)
            .unwrap_or_default(),
        _ => String::new(),
    }
}

fn texto_opcional_vacio(ruta: &str) -> Option<&'static str> {
    TEXTOS_OPCIONAL_VACIO
        .iter()
        .find(|(r, _)| *r == ruta)
        .map(|(_, t)| *t)
}

pub fn renderizar_documento(
    plantilla: &str,
    datos: &Map<String, ValorDocumento>,
) -> DocumentoRenderizado {
    let sin_comentarios = quitar_comentarios(plantilla);
    let mut faltan: Vec<String> = Vec::new();
    let mut avisos: Vec<String> = Vec::new();
    let mut ya: HashSet<String> = HashSet::new();
    let mut avisados: HashSet<String> = HashSet::new();
    let mut recortado = false;
    let comentario_sin_cerrar = sin_comentarios.contains("<!--");

    // Una sola pasada sobre la PLANTILLA: lo insertado no se vuelve a evaluar.
    let texto = re_variable()
        .replace_all(&sin_comentarios, |c: &Captures| {
            let ruta = trim_js(&c[1]).to_string();
            let crudo = crudo_de(datos.get(&ruta));
            if re_invisibles().is_match(&crudo) {
                if VARIABLES_OPCIONALES.contains(&ruta.as_str()) {
                    return texto_opcional_vacio(&ruta).unwrap_or_default().to_string();
                }
                if ya.insert(ruta.clone()) {
                    faltan.push(ruta.clone());
                }
                return format!("⟦{ruta}⟧");
            }
            let primera = avisados.insert(ruta.clone());
            let mut descartados = Vec::new();
            let destino = if primera {
                &mut avisos
            } else {
                &mut descartados
            };
            limpiar_valor(&ruta, &crudo, destino, &mut recortado)
        })
        .into_owned();

    let mut sin_completar: Vec<String> = re_a_completar()
        .find_iter(&texto)
        .map(|m| {
            let s = m.as_str();
            if s.ends_with(']') {
                s.to_string()
            } else {
                format!("{}…", cortar_utf16(s, 80))
            }
        })
        .collect();
    // Los valores ya vienen sin «{{»/«}}»: lo que quede son llaves de la propia plantilla sin variable válida.
    let u: Vec<u16> = texto.encode_utf16().collect();
    let (llave_a, llave_c) = (u16::from(b'{'), u16::from(b'}'));
    let mut i = 0;
    while i + 1 < u.len() {
        if (u[i] == llave_a && u[i + 1] == llave_a) || (u[i] == llave_c && u[i + 1] == llave_c) {
            let desde = i.saturating_sub(12);
            let hasta = (i + 20).min(u.len());
            let trozo = String::from_utf16_lossy(&u[desde..hasta]);
            sin_completar.push(format!(
                "[llaves sin resolver: «{}»]",
                colapsar_espacios_js(&trozo)
            ));
            i += 2;
        } else {
            i += 1;
        }
    }
    if comentario_sin_cerrar {
        sin_completar.push("[comentario «<!--» sin cerrar en la plantilla]".to_string());
    }
    let hash = sha256_hex(&texto);
    DocumentoRenderizado {
        imprimible_definitivo: faltan.is_empty() && sin_completar.is_empty() && !recortado,
        faltan_detalle: detalle_faltan(&faltan),
        texto,
        faltan,
        hash,
        sin_completar,
        avisos,
    }
}

// ── Estado de los consentimientos de un paciente ──────────────────────────

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConsentimientoFirmado {
    pub codigo: String,
    pub version: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub revocado_en: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub origen: Option<OrigenDocumento>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlantillaVigente {
    pub codigo: String,
    pub version: f64,
}

fn verdadero() -> bool {
    true
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EstadoConsentimientos {
    /// Todo lo requerido consta, vigente y sin revocar (firmado o gestionado). Es un HECHO.
    pub completo: bool,
    /// Nunca firmados (o sin plantilla vigente que firmar).
    pub faltan: Vec<String>,
    /// Firmados, pero la plantilla vigente es una versión posterior.
    pub desactualizados: Vec<String>,
    /// Su última versión firmada está revocada.
    pub revocados: Vec<String>,
    /// Constan vigentes SÓLO como «gestionado sin firma individual»: no hay firma del paciente.
    pub gestionados: Vec<String>,
    /// ¿La farmacia exige estos consentimientos para validar? Por defecto SÍ (también un estado antiguo sin el
    /// campo: en el TS `exigido !== false`).
    #[serde(default = "verdadero")]
    pub exigido: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OpcionesEstadoConsentimientos {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exigir: Option<bool>,
}

/// Sin estos vigentes y sin revocar NO se puede validar un SPD (docs/09 §9.1), salvo que el titular haya
/// desactivado la exigencia.
pub const REQUERIDOS_PARA_VALIDAR_SPD: &[&str] = &["consentimiento_spd", "info_rgpd"];

fn maximo(xs: impl Iterator<Item = f64>) -> f64 {
    // Math.max: −Infinity sin elementos; NaN si alguno lo es.
    xs.fold(f64::NEG_INFINITY, |m, x| {
        if x.is_nan() || m.is_nan() {
            f64::NAN
        } else {
            m.max(x)
        }
    })
}

pub fn estado_consentimientos(
    firmados: &[ConsentimientoFirmado],
    plantillas_vigentes: &[PlantillaVigente],
    requeridos: &[String],
    opciones: &OpcionesEstadoConsentimientos,
) -> EstadoConsentimientos {
    let mut faltan = Vec::new();
    let mut desactualizados = Vec::new();
    let mut revocados = Vec::new();
    let mut gestionados = Vec::new();
    let revocado = |f: &ConsentimientoFirmado| matches!(&f.revocado_en, Some(s) if !s.is_empty());
    let mut vistos: Vec<&String> = Vec::new();
    for codigo in requeridos {
        if vistos.contains(&codigo) {
            continue;
        }
        vistos.push(codigo);
        let propios: Vec<&ConsentimientoFirmado> =
            firmados.iter().filter(|f| &f.codigo == codigo).collect();
        if propios.is_empty() {
            faltan.push(codigo.clone());
            continue;
        }
        let max_version = maximo(propios.iter().map(|f| f.version));
        let en_max: Vec<&&ConsentimientoFirmado> = propios
            .iter()
            .filter(|f| f.version == max_version)
            .collect();
        if en_max.iter().all(|f| revocado(f)) {
            revocados.push(codigo.clone());
            continue;
        }
        let versiones: Vec<&PlantillaVigente> = plantillas_vigentes
            .iter()
            .filter(|p| &p.codigo == codigo)
            .collect();
        if versiones.is_empty() {
            faltan.push(codigo.clone()); // no hay versión vigente que dar por buena
            continue;
        }
        let vigente = maximo(versiones.iter().map(|p| p.version));
        if max_version < vigente {
            desactualizados.push(codigo.clone());
            continue;
        }
        // Vigente. Si NINGUNA de las vigentes es una firma real, consta sólo como gestionado.
        let vivos: Vec<&&&ConsentimientoFirmado> = en_max.iter().filter(|f| !revocado(f)).collect();
        if !vivos.is_empty()
            && vivos
                .iter()
                .all(|f| f.origen == Some(OrigenDocumento::GestionadoSinFirma))
        {
            gestionados.push(codigo.clone());
        }
    }
    EstadoConsentimientos {
        completo: faltan.is_empty() && desactualizados.is_empty() && revocados.is_empty(),
        faltan,
        desactualizados,
        revocados,
        gestionados,
        exigido: opciones.exigir != Some(false),
    }
}

/// ¿Este estado impide validar? Sólo si hay algo pendiente Y la farmacia lo exige (única fuente de esta regla).
pub fn consentimientos_bloquean(e: &EstadoConsentimientos) -> bool {
    !e.completo && e.exigido
}
