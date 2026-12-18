//! Quién recoge un SPD: reglas para registrar la entrega. Dominio puro.
//!
//! - Nombre de quien recoge: obligatorio.
//! - DNI/NIE: obligatorio. Sólo puede faltar si recoge el propio paciente Y la farmacia lo ha configurado así.
//! - DNI/NIE con la letra comprobada. Un documento extranjero (u otro, sin validar) sólo si la farmacia lo admite.
//! - Si la ficha (del paciente o del contacto) ya tiene un documento y el que se enseña es otro, NO se entrega: hay
//!   que corregir uno de los dos. Ante la duda, se bloquea.
//! - Quien no es el paciente ni un contacto autorizado puede recoger sólo si alguien lo confirma expresamente (queda
//!   anotado en la entrega y en la auditoría).

use serde::{Deserialize, Serialize};

use crate::documento_identidad::{comprobar_dni_nie, mismo_documento, normalizar_documento};
use crate::documento_identidad::{ComprobacionDocumento, TipoDocumento};
use crate::js::trim_js;

/// Relación de quien recoge con el paciente.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RelacionRecoge {
    Paciente,
    Familiar,
    Cuidador,
    Residencia,
    Otra,
}

pub const RELACIONES: [RelacionRecoge; 5] = [
    RelacionRecoge::Paciente,
    RelacionRecoge::Familiar,
    RelacionRecoge::Cuidador,
    RelacionRecoge::Residencia,
    RelacionRecoge::Otra,
];

impl RelacionRecoge {
    pub fn como_str(self) -> &'static str {
        match self {
            RelacionRecoge::Paciente => "paciente",
            RelacionRecoge::Familiar => "familiar",
            RelacionRecoge::Cuidador => "cuidador",
            RelacionRecoge::Residencia => "residencia",
            RelacionRecoge::Otra => "otra",
        }
    }
    /// Cómo se enseña (justificante, historial).
    pub fn etiqueta(self) -> &'static str {
        match self {
            RelacionRecoge::Paciente => "El propio paciente",
            RelacionRecoge::Familiar => "Familiar",
            RelacionRecoge::Cuidador => "Cuidador/a",
            RelacionRecoge::Residencia => "Personal del centro o residencia",
            RelacionRecoge::Otra => "Otra persona",
        }
    }
}

/// Relación que se propone al elegir un contacto, según su tipo en la ficha (se puede cambiar).
pub fn relacion_de_contacto(tipo: &str) -> RelacionRecoge {
    match tipo {
        "familiar" => RelacionRecoge::Familiar,
        "cuidador" => RelacionRecoge::Cuidador,
        "centro" => RelacionRecoge::Residencia,
        _ => RelacionRecoge::Otra,
    }
}

/// Lo que decide la farmacia (Ajustes). Por defecto, lo más estricto.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct PoliticaRecogida {
    /// Si recoge el propio paciente, ¿se puede entregar sin anotar su DNI/NIE?
    pub documento_opcional_si_paciente: bool,
    /// ¿Se admite un documento extranjero (u otro) sin validar?
    pub admite_documento_extranjero: bool,
}

/// Lo que llega de la pantalla, ya con lo que sabe el programa de la ficha.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DatosRecogida<'a> {
    pub nombre: &'a str,
    pub documento: Option<&'a str>,
    /// La persona dice que es un documento extranjero u otro (no DNI/NIE).
    pub documento_extranjero: bool,
    pub relacion: RelacionRecoge,
    /// Es un contacto del paciente autorizado para recoger (o su representante legal).
    pub contacto_autorizado: bool,
    /// Documento que consta en la ficha de esa persona (el paciente o el contacto elegido), si consta.
    pub documento_en_ficha: Option<&'a str>,
    /// Alguien ha confirmado que entrega a una persona que no es el paciente ni un autorizado.
    pub confirmar_no_autorizado: bool,
}

/// Lo que se guarda: ya normalizado.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecogidaValida {
    pub nombre: String,
    pub documento: Option<String>,
    pub tipo_documento: Option<TipoDocumento>,
    pub relacion: RelacionRecoge,
    /// Recoge alguien que no es el paciente ni un autorizado (y se ha confirmado).
    pub no_autorizado: bool,
}

/// Por qué no se puede registrar así. `codigo` es estable (la interfaz decide qué ofrecer según él).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProblemaRecogida {
    pub codigo: &'static str,
    pub texto: String,
}

fn problema(codigo: &'static str, texto: impl Into<String>) -> ProblemaRecogida {
    ProblemaRecogida {
        codigo,
        texto: texto.into(),
    }
}

/// Comprueba quién recoge. El orden de las comprobaciones es el de la pantalla (nombre, documento, autorización).
pub fn comprobar_recogida(
    d: &DatosRecogida,
    politica: PoliticaRecogida,
) -> Result<RecogidaValida, ProblemaRecogida> {
    let nombre = trim_js(d.nombre).to_string();
    if nombre.is_empty() {
        return Err(problema(
            "RECOGE_SIN_NOMBRE",
            "Indica el nombre de quien recoge.",
        ));
    }
    let escrito = d.documento.map(normalizar_documento).unwrap_or_default();
    let (documento, tipo_documento) = if escrito.is_empty() {
        let puede_faltar =
            d.relacion == RelacionRecoge::Paciente && politica.documento_opcional_si_paciente;
        if !puede_faltar {
            return Err(problema(
                "RECOGE_SIN_DOCUMENTO",
                "Falta el DNI/NIE de quien recoge.",
            ));
        }
        (None, None)
    } else if d.documento_extranjero {
        if !politica.admite_documento_extranjero {
            return Err(problema(
                "DOCUMENTO_EXTRANJERO_NO_ADMITIDO",
                "La farmacia no admite documentos que no sean DNI o NIE para recoger (se cambia en Ajustes).",
            ));
        }
        (Some(escrito), Some(TipoDocumento::Extranjero))
    } else {
        match comprobar_dni_nie(&escrito) {
            ComprobacionDocumento::Valido { tipo, normalizado } => (Some(normalizado), Some(tipo)),
            ComprobacionDocumento::LetraIncorrecta { tipo } => {
                let que = if tipo == TipoDocumento::Nie {
                    "NIE"
                } else {
                    "DNI"
                };
                return Err(problema(
                    "DOCUMENTO_LETRA_INCORRECTA",
                    format!("La letra del {que} no corresponde al número. Revisa el documento y corrige el número o la letra."),
                ));
            }
            ComprobacionDocumento::FormatoIncorrecto | ComprobacionDocumento::Vacio => {
                let extra = if politica.admite_documento_extranjero {
                    " Si es un documento extranjero, márcalo como tal."
                } else {
                    ""
                };
                return Err(problema(
                    "DOCUMENTO_FORMATO_INCORRECTO",
                    format!("«{escrito}» no tiene la forma de un DNI (8 cifras y letra) ni de un NIE (X, Y o Z, 7 cifras y letra).{extra}"),
                ));
            }
        }
    };
    if let (Some(doc), Some(ficha)) = (documento.as_deref(), d.documento_en_ficha) {
        if !normalizar_documento(ficha).is_empty() && !mismo_documento(doc, ficha) {
            let quien = if d.relacion == RelacionRecoge::Paciente {
                "en la ficha del paciente"
            } else {
                "en la ficha de este contacto"
            };
            return Err(problema(
                "DOCUMENTO_NO_COINCIDE",
                format!("El documento no coincide con el que consta {quien}. Comprueba quién recoge o corrige la ficha."),
            ));
        }
    }
    let no_autorizado = d.relacion != RelacionRecoge::Paciente && !d.contacto_autorizado;
    if no_autorizado && !d.confirmar_no_autorizado {
        return Err(problema(
            "RECOGE_NO_AUTORIZADO",
            format!("{nombre} no es el paciente ni figura como autorizado para recoger. Confirma que se le entrega igualmente (queda anotado)."),
        ));
    }
    Ok(RecogidaValida {
        nombre,
        documento,
        tipo_documento,
        relacion: d.relacion,
        no_autorizado,
    })
}

/// Documento enmascarado para mostrar en listas y en la auditoría: sólo los 3 últimos caracteres.
pub fn documento_enmascarado(doc: &str) -> String {
    let n: Vec<char> = normalizar_documento(doc).chars().collect();
    if n.len() <= 3 {
        return "***".into();
    }
    let visibles: String = n[n.len() - 3..].iter().collect();
    format!("{}{}", "*".repeat(n.len() - 3), visibles)
}
