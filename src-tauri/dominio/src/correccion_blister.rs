//! Corrección de un blíster ya VALIDADO (entregado o no) que resulta tener un error: un alvéolo mal, un lote mal
//! anotado, una pauta que cambió…
//!
//! REGLAS (seguridad del paciente primero; ante la duda, bloquea):
//!  - Sólo un farmacéutico o el titular inicia una corrección, y siempre con un motivo escrito (el mismo mínimo que
//!    una omisión: [`MIN_MOTIVO`] caracteres).
//!  - Sólo se corrige un blíster validado o entregado. Un borrador o uno preparado se edita o se anula (no hay nada
//!    que corregir: todavía no ha salido de la mesa). Uno anulado no se corrige… salvo que se anulara precisamente
//!    por una corrección y esa corrección también se anulara: entonces se puede empezar otra (sin volver a anularlo).
//!  - Un blíster tiene, como mucho, UNA corrección vigente (no anulada).
//!  - Si el blíster ya se entregó, hay que confirmar que el blíster físico se ha recogido o retirado: sin esa
//!    confirmación no se corrige (no se da por retirado lo que nadie ha dicho que se retiró).
//!  - El original NO se modifica ni se borra: queda anulado («sustituido»), enlazado con el nuevo.
//!  - Validado sin entregar: el blíster físico se deshace en la farmacia y sus unidades VUELVEN a las cajas (las
//!    mismas que se descontaron al validarlo; es lo que hace la anulación de siempre).
//!  - Entregado: el blíster salió de la farmacia; lo que se recoge no vuelve a las cajas (se desecha) y las unidades
//!    NO se devuelven.
//!  - El blíster nuevo pasa por TODAS las comprobaciones y por su propia validación: no hay atajos.
//!
//! También aquí, para que haya una sola copia: cómo se identifica un blíster en los documentos y qué marca llevan
//! el original sustituido y la corrección.
//!
//! FUNCIONES PURAS: sin disco, red ni reloj.

use serde::{Deserialize, Serialize};

use crate::caducidad_spd::{puede_validar, Rol};
use crate::cambios_blister::motivo_valido;
pub use crate::cambios_blister::MIN_MOTIVO;
use crate::etiquetas::{Plantilla, TipoBloque};

/// Lo que se sabe del blíster que se quiere corregir y de quién lo pide.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SolicitudCorreccion<'a> {
    /// Estado guardado del blíster (`borrador`, `preparado`, `validado`, `entregado`, `anulado`).
    pub estado: &'a str,
    pub rol: Rol,
    pub motivo: &'a str,
    /// Blísteres que lo corrigen y NO están anulados.
    pub correcciones_vigentes: usize,
    /// ¿Lo corrigió alguna vez otro blíster (aunque esa corrección se anulara después)?
    pub corregido_antes: bool,
    /// Confirmación de que el blíster físico entregado se ha recogido o retirado.
    pub retirada_confirmada: bool,
}

/// Qué hay que hacer con el original si la corrección es posible.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlanCorreccion {
    /// Pasarlo a anulado (`false` si ya lo estaba por una corrección anterior que se anuló).
    pub anular_original: bool,
    /// Devolver a las cajas las unidades que se descontaron al validarlo (sólo si no se entregó).
    pub devolver_unidades: bool,
    /// El original se había entregado (y se ha confirmado que se retiró).
    pub entregado: bool,
}

/// Por qué no se puede corregir (con el código de error del servicio).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProblemaCorreccion {
    pub codigo: String,
    pub texto: String,
}

fn problema(codigo: &str, texto: impl Into<String>) -> ProblemaCorreccion {
    ProblemaCorreccion {
        codigo: codigo.to_string(),
        texto: texto.into(),
    }
}

/// ¿Se puede corregir este blíster? El orden de las comprobaciones es el de la pantalla: quién, qué blíster, si ya
/// tiene corrección, el motivo y, por último, la retirada del blíster entregado.
pub fn comprobar_correccion(
    s: &SolicitudCorreccion<'_>,
) -> Result<PlanCorreccion, ProblemaCorreccion> {
    if !puede_validar(s.rol) {
        return Err(problema(
            "PERMISO",
            "Sólo un farmacéutico o el titular puede corregir un blíster validado.",
        ));
    }
    let plan = match s.estado {
        "validado" => PlanCorreccion {
            anular_original: true,
            devolver_unidades: true,
            entregado: false,
        },
        "entregado" => PlanCorreccion {
            anular_original: true,
            devolver_unidades: false,
            entregado: true,
        },
        "borrador" | "preparado" => return Err(problema(
            "ESTADO",
            "Este blíster todavía no está validado: no se corrige, se sigue llenando o se anula.",
        )),
        "anulado" if s.corregido_antes => PlanCorreccion {
            anular_original: false,
            devolver_unidades: false,
            entregado: false,
        },
        "anulado" => {
            return Err(problema(
                "ESTADO",
                "Un blíster anulado no se corrige: prepara uno nuevo para ese periodo.",
            ))
        }
        otro => {
            return Err(problema(
                "ESTADO",
                format!("Estado de blíster desconocido («{otro}»): no se corrige."),
            ))
        }
    };
    if s.correcciones_vigentes > 0 {
        return Err(problema(
            "CORRECCION_VIGENTE",
            "Este blíster ya tiene una corrección en curso: sigue con ella (o anúlala antes de empezar otra).",
        ));
    }
    if !motivo_valido(s.motivo) {
        return Err(problema(
            "VALIDACION",
            format!("Explica el motivo de la corrección (al menos {MIN_MOTIVO} caracteres): queda en el historial."),
        ));
    }
    if plan.entregado && !s.retirada_confirmada {
        return Err(problema(
            "RETIRADA_SIN_CONFIRMAR",
            "Este blíster ya se entregó: confirma que el blíster físico se ha recogido o retirado antes de corregirlo.",
        ));
    }
    Ok(plan)
}

// ───────────────────────── identificación y marcas ─────────────────────────

/// Identificador corto y legible de un blíster («SPD-» y los 8 primeros caracteres de su identificador público, en
/// mayúsculas). Es el que enseña la interfaz en las listas.
pub fn codigo_blister(id_publico: &str) -> String {
    let base: String = id_publico.chars().filter(|c| *c != '-').take(8).collect();
    format!("SPD-{}", base.to_uppercase())
}

/// Nota de un blíster que corrige a otro.
pub fn nota_corrige(codigo: &str) -> String {
    format!("Corrige al blíster {codigo}")
}

/// Nota de un blíster anulado porque lo sustituye una corrección.
pub fn nota_sustituido(codigo: &str) -> String {
    format!("Sustituido por el blíster {codigo}")
}

/// Marca de agua del original sustituido (no se imprime como válido).
pub const MARCA_SUSTITUIDO: &str = "ANULADA · SUSTITUIDA";

/// Por qué no se imprime el original sustituido.
pub fn problema_sustituido(codigo: &str) -> String {
    format!(
        "La preparación está anulada: la sustituye el blíster {codigo} (corrección). No se imprime: imprime el nuevo."
    )
}

/// Variable de las plantillas con la nota de la corrección.
pub const VARIABLE_NOTA: &str = "{{correccion.nota}}";

/// Añade la nota de la corrección ([`VARIABLE_NOTA`], en una línea propia) al primer bloque de texto que contiene
/// `ancla`. Devuelve `false` si la plantilla no tiene ese bloque: entonces la nota no saldría y quien llama NO
/// debe dar el documento por imprimible. El ajuste del texto lo comprueba el motor de etiquetas (si no cabe, no se
/// imprime: nunca se recorta).
pub fn anotar_en_plantilla(p: &mut Plantilla, ancla: &str) -> bool {
    let Some(b) = p.bloques.iter_mut().find(|b| {
        b.tipo == TipoBloque::Texto && b.contenido.as_deref().is_some_and(|c| c.contains(ancla))
    }) else {
        return false;
    };
    let c = b.contenido.take().unwrap_or_default();
    b.contenido = Some(format!("{c}\n{VARIABLE_NOTA}"));
    true
}
