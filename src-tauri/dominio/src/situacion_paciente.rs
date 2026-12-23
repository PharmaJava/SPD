//! Situación del paciente en el servicio: cuándo vuelve quien estaba pausado o de baja, y cuándo se da por hecha la
//! revisión periódica de su tratamiento (docs/04 §4.8 y §4.9).
//!
//! - Volver al servicio se pide de forma expresa y con motivo. Un fallecimiento sólo se deshace confirmando que se
//!   marcó POR ERROR: nunca de pasada.
//! - La revisión la da por hecha un farmacéutico o el titular. La fecha de la siguiente se PROPONE (seis meses) y se
//!   puede cambiar; aquí sólo se comprueba que sea futura y verosímil: con una fecha a décadas vista por un dedazo,
//!   el aviso de «Hoy» no volvería a salir nunca.
//!
//! FUNCIONES PURAS.

use crate::caducidad_spd::{puede_validar, Rol};
use crate::js::{dias_del_mes, iso_fecha_js, partes_fecha_ascii};

/// Meses hasta la próxima revisión que se proponen (docs/04 §4.9: semestral).
pub const MESES_PROXIMA_REVISION: i64 = 6;
/// Tope de verosimilitud de la próxima revisión: es una barrera contra fechas mal tecleadas, no un criterio clínico.
pub const MESES_PROXIMA_REVISION_MAX: i64 = 24;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProblemaSituacion {
    pub codigo: &'static str,
    pub texto: String,
}

fn problema(codigo: &'static str, texto: impl Into<String>) -> ProblemaSituacion {
    ProblemaSituacion {
        codigo,
        texto: texto.into(),
    }
}

/// Mismo día del mes `meses` después (o el último día, si ese mes es más corto). `None` si la fecha no es AAAA-MM-DD.
pub fn sumar_meses(fecha: &str, meses: i64) -> Option<String> {
    let (anio, mes, dia) = partes_fecha_ascii(fecha)?;
    if !(1..=12).contains(&mes) || dia == 0 || dia > dias_del_mes(anio, mes) {
        return None;
    }
    let total = anio * 12 + i64::from(mes) - 1 + meses;
    let (a, m) = (total.div_euclid(12), total.rem_euclid(12) as u32 + 1);
    Some(iso_fecha_js(a, m, dia.min(dias_del_mes(a, m))))
}

/// ¿Puede volver al servicio un paciente en `estado`? `fue_un_error`: quien lo pide confirma que el fallecimiento se
/// marcó por error (sólo cuenta para ese caso).
pub fn comprobar_reactivacion(estado: &str, fue_un_error: bool) -> Result<(), ProblemaSituacion> {
    match estado {
        "pausado" | "baja" => Ok(()),
        "fallecido" if fue_un_error => Ok(()),
        "fallecido" => Err(problema(
            "FALLECIDO_SIN_CONFIRMAR",
            "Este paciente consta como fallecido: sólo se vuelve a activar si se marcó por error, y hay que confirmarlo expresamente.",
        )),
        "activo" => Err(problema("ESTADO", "El paciente ya está activo.")),
        otro => Err(problema(
            "ESTADO",
            format!("Estado de paciente desconocido («{otro}»): no se puede reactivar."),
        )),
    }
}

/// ¿Se puede pasar de `antes` a `despues` (pausado, baja o fallecido)? De «fallecido» sólo se sale reactivando, con su
/// confirmación: pasarlo antes a «baja» sería la forma de saltársela.
pub fn comprobar_salida(antes: &str, despues: &str) -> Result<(), ProblemaSituacion> {
    if antes == despues {
        return Err(problema(
            "VALIDACION",
            format!("El paciente ya está en estado «{despues}»."),
        ));
    }
    if antes == "fallecido" {
        return Err(problema(
            "ESTADO",
            "Este paciente consta como fallecido. Si se marcó por error, vuelve a activarlo primero.",
        ));
    }
    Ok(())
}

/// Fecha que se propone para la próxima revisión, contando desde `hoy`.
pub fn proponer_proxima_revision(hoy: &str) -> Option<String> {
    sumar_meses(hoy, MESES_PROXIMA_REVISION)
}

/// ¿Se puede dar por hecha hoy la revisión del tratamiento, con la siguiente en `proxima`?
pub fn comprobar_revision(
    rol: Rol,
    estado: &str,
    hoy: &str,
    proxima: &str,
) -> Result<(), ProblemaSituacion> {
    if !puede_validar(rol) {
        return Err(problema(
            "PERMISO",
            "Sólo un farmacéutico o el titular puede dar por hecha la revisión del tratamiento.",
        ));
    }
    if estado != "activo" && estado != "pausado" {
        return Err(problema(
            "ESTADO",
            "Este paciente ya no está en el servicio: no hay revisión que registrar.",
        ));
    }
    // `sumar_meses(…, 0)` sólo devuelve algo si la fecha existe.
    if sumar_meses(proxima, 0).as_deref() != Some(proxima) {
        return Err(problema(
            "VALIDACION",
            "La fecha de la próxima revisión no es válida.",
        ));
    }
    if proxima <= hoy {
        return Err(problema(
            "VALIDACION",
            "La próxima revisión tiene que ser posterior a hoy.",
        ));
    }
    let tope = sumar_meses(hoy, MESES_PROXIMA_REVISION_MAX)
        .ok_or_else(|| problema("VALIDACION", "No se conoce la fecha de hoy."))?;
    if proxima > tope.as_str() {
        return Err(problema(
            "VALIDACION",
            format!("La próxima revisión está a más de {MESES_PROXIMA_REVISION_MAX} meses: comprueba el año."),
        ));
    }
    Ok(())
}
