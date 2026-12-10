//! Port de `src/dominio/documentos-gestion.ts`.
//!
//! Documentos «gestionados sin firma individual»: la farmacia da por gestionado un consentimiento que no firma el
//! paciente uno a uno (p. ej. lo recoge la residencia). FUNCIONES PURAS: las usan el servicio y la interfaz.
//! No es una firma y nunca se presenta como tal.

use serde::{Deserialize, Serialize};

use crate::auditoria::numero_js;

/// Cómo consta un documento: firma real del paciente (o su representante) o «gestionado sin firma individual» por
/// la farmacia.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OrigenDocumento {
    Firma,
    GestionadoSinFirma,
}

/// Documentos que la farmacia puede dar por «gestionados sin firma individual» (p. ej. los recoge la residencia):
/// son los de consentimiento/información. Los que se firman cada vez (recibí, baja) o por persona (autorización a
/// terceros) NO: allí la firma ES el acto.
pub const GESTIONABLES_SIN_FIRMA: &[&str] =
    &["consentimiento_spd", "info_rgpd", "comunicacion_medico"];

/// Datos de `textoGestionadoSinFirma`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DatosGestionadoSinFirma {
    pub titulo: String,
    pub version: f64,
    pub motivo: String,
    pub usuario: String,
    pub fecha: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub centro: Option<String>,
}

/// Espacio en blanco de JS (`\s` y `String.prototype.trim`): WhiteSpace + LineTerminator de ECMAScript.
/// No es el `char::is_whitespace` de Rust (éste incluye U+0085 y no U+FEFF).
pub(crate) fn es_espacio_js(c: char) -> bool {
    matches!(
        c,
        '\t' | '\n' | '\u{0B}' | '\u{0C}' | '\r' | ' ' | '\u{A0}' | '\u{1680}' | '\u{2000}'
            ..='\u{200A}'
                | '\u{2028}'
                | '\u{2029}'
                | '\u{202F}'
                | '\u{205F}'
                | '\u{3000}'
                | '\u{FEFF}'
    )
}

/// `String.prototype.trim` de JS.
pub(crate) fn trim_js(s: &str) -> &str {
    s.trim_matches(es_espacio_js)
}

/// `String.prototype.trimEnd` de JS.
pub(crate) fn trim_end_js(s: &str) -> &str {
    s.trim_end_matches(es_espacio_js)
}

/// `s.replace(/\s+/g, ' ')` de JS.
pub(crate) fn colapsar_espacios_js(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut en_espacio = false;
    for c in s.chars() {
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

/// Texto que queda guardado cuando la farmacia da un documento por «gestionado sin firma individual».
/// NO imita una firma ni el documento: dice con claridad lo que es. Es lo único que se guarda como `texto_impreso`
/// (y de lo que sale el hash) de ese registro, y es lo que se muestra; nunca se imprime como firmado.
pub fn texto_gestionado_sin_firma(d: &DatosGestionadoSinFirma) -> String {
    let una = |x: &str| trim_js(&colapsar_espacios_js(x)).to_string();
    let centro = match &d.centro {
        Some(c) if !c.is_empty() => format!("Centro: {}.", una(c)),
        _ => String::new(),
    };
    [
        "GESTIONADO SIN FIRMA INDIVIDUAL".to_string(),
        format!("Documento: {} (versión {}).", una(&d.titulo), numero_js(d.version)),
        centro,
        format!("Motivo: {}.", una(&d.motivo)),
        format!("Registrado por {} el {}.", una(&d.usuario), d.fecha),
        "No consta firma del paciente ni de su representante en este registro: la farmacia asume la gestión del documento fuera del programa.".to_string(),
    ]
    .into_iter()
    .filter(|l| !l.is_empty())
    .collect::<Vec<_>>()
    .join("\n")
}
