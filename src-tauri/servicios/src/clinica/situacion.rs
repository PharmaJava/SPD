//! Situación del paciente en el servicio: volver a activarlo y dar por hecha la revisión de su tratamiento.
//! Las reglas son del dominio (`situacion_paciente`); aquí se aplican, se guardan y se auditan.

use serde_json::json;
use spd_dominio::situacion_paciente::{comprobar_reactivacion, comprobar_revision};

use super::comun::*;
use super::pacientes::{estado_paciente_str, exigir_paciente};
use crate::bd::Bd;
use crate::contexto::{Contexto, DatosAuditoria};
use crate::contrato::{EstadoPaciente, PacienteDto, RevisionHecha};
use crate::error::{ErrorSpd, ResultadoSpd};

/// Desde cuándo (AAAA-MM-DD) está el paciente en su situación actual, si no está activo. No hay columna para ello (la
/// de baja sólo se rellena al salir del servicio): sale de la auditoría, que es donde consta quién lo pausó y cuándo.
pub fn estado_desde(bd: &Bd, p: &PacienteDto) -> ResultadoSpd<Option<String>> {
    if p.estado == EstadoPaciente::Activo {
        return Ok(None);
    }
    let momento: Option<String> = una(
        bd,
        "SELECT momento FROM auditoria WHERE entidad = 'paciente' AND accion = 'baja' AND entidad_id = ? ORDER BY id DESC LIMIT 1",
        [p.id.to_string()],
        |r| r.get(0),
    )?;
    Ok(momento
        .and_then(|m| chrono::DateTime::parse_from_rfc3339(&m).ok())
        .map(|t| dia_madrid(t.with_timezone(&chrono::Utc)))
        .or_else(|| p.baja_en.clone()))
}

/// `reactivarPaciente`: vuelve al servicio quien estaba pausado o de baja, con su motivo. De «fallecido» sólo se vuelve
/// con `fue_un_error`. No toca ningún otro dato de la ficha, ni el tratamiento, ni las cajas.
pub fn reactivar_paciente(
    ctx: &dyn Contexto,
    id: f64,
    motivo: Option<&str>,
    fue_un_error: bool,
) -> ResultadoSpd<PacienteDto> {
    exigir_sesion(ctx)?;
    let bd = bd(ctx)?;
    let dto = bd.transaccion(|bd| -> ResultadoSpd<PacienteDto> {
        let antes = exigir_paciente(bd, id)?;
        let estado = estado_paciente_str(antes.estado);
        comprobar_reactivacion(estado, fue_un_error)
            .map_err(|p| ErrorSpd::new(p.texto, p.codigo))?;
        let m = texto_obligatorio(motivo, "el motivo", 500)?;
        bd.run(
            "UPDATE paciente SET estado = 'activo', motivo_estado = NULL, baja_en = NULL WHERE id = ?",
            [antes.id],
        )?;
        let despues = exigir_paciente(bd, id)?;
        ctx.auditar(
            DatosAuditoria::new("reactivar", "paciente")
                .con_id(antes.id)
                .con_antes(json!({ "estado": estado, "motivoEstado": antes.motivo_estado, "bajaEn": antes.baja_en }))
                .con_despues(json!({ "estado": "activo", "motivoEstado": null, "bajaEn": null }))
                .con_motivo(if antes.estado == EstadoPaciente::Fallecido {
                    format!("Se marcó como fallecido por error. {m}")
                } else {
                    m
                }),
        )?;
        Ok(despues)
    })?;
    ctx.persistir();
    Ok(dto)
}

/// `registrarRevision`: el farmacéutico da por revisado HOY el tratamiento y deja la fecha de la próxima. La nota
/// (opcional) no tiene columna propia: queda en el motivo de la auditoría, que es lo que enseña el Historial.
pub fn registrar_revision(ctx: &dyn Contexto, r: &RevisionHecha) -> ResultadoSpd<PacienteDto> {
    let u = exigir_sesion(ctx)?;
    let bd = bd(ctx)?;
    let hoy = hoy_iso(ctx);
    let dto = bd.transaccion(|bd| -> ResultadoSpd<PacienteDto> {
        let antes = exigir_paciente(bd, r.paciente_id)?;
        comprobar_revision(
            rol_dominio(&u),
            estado_paciente_str(antes.estado),
            &hoy,
            &r.proxima,
        )
        .map_err(|p| ErrorSpd::new(p.texto, p.codigo))?;
        let nota = texto(r.nota.as_deref(), "nota", 500)?;
        bd.run(
            "UPDATE paciente SET proxima_revision = ? WHERE id = ?",
            rusqlite::params![r.proxima, antes.id],
        )?;
        let despues = exigir_paciente(bd, r.paciente_id)?;
        let mut m = format!(
            "Revisión del tratamiento hecha el {}. Próxima: {}.",
            formato_fecha(&hoy),
            formato_fecha(&r.proxima)
        );
        if let Some(n) = nota {
            m += &format!(" Nota: {n}");
        }
        ctx.auditar(
            DatosAuditoria::new("revisar_tratamiento", "paciente")
                .con_id(antes.id)
                .con_antes(json!({ "proximaRevision": antes.proxima_revision }))
                .con_despues(json!({ "proximaRevision": despues.proxima_revision }))
                .con_motivo(m),
        )?;
        Ok(despues)
    })?;
    ctx.persistir();
    Ok(dto)
}
