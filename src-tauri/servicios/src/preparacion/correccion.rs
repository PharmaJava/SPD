//! Corrección de un blíster validado (`corregirPreparacion`, versión 2.4).
//!
//! Un blíster VALIDADO (entregado o no) con un error se corrige con un blíster NUEVO que «corrige a» ese. Quién y
//! cuándo lo decide `spd_dominio::correccion_blister`; aquí, en UNA transacción:
//!  1. el original se anula con la anulación de siempre (`ciclo::anular_dentro`): si estaba validado sin entregar,
//!     sus unidades vuelven a las cajas (el blíster físico se deshace en la farmacia y esas unidades son las que se
//!     usan para el nuevo); si estaba entregado NO vuelven (salió de la farmacia: lo que se recoge se desecha) y la
//!     retirada del blíster físico tiene que estar confirmada. Nada más del original cambia;
//!  2. se crea el borrador nuevo del mismo paciente y periodo (`ciclo::crear_borrador_correccion`), que pasa por
//!     todas las comprobaciones y, después, por su propia preparación y validación;
//!  3. se registra la corrección (`preparacion_correccion`, migración 8: no se modifica ni se borra) y se audita en
//!     el blíster original y en el historial del paciente.
//!
//! Si algo falla (p. ej. el borrador nuevo no se puede guardar), no cambia nada: el original sigue como estaba.

use rusqlite::params;
use serde_json::json;
use spd_dominio::correccion_blister::{codigo_blister, comprobar_correccion, SolicitudCorreccion};
use spd_dominio::js::trim_js;

use super::ciclo::{a_dto, anular_dentro, crear_borrador_correccion, leer_prep};
use super::util::*;
use crate::contexto::{Contexto, DatosAuditoria};
use crate::contrato::{OpcionesCorreccion, PreparacionDto, RolUsuario};
use crate::error::{ErrorSpd, ResultadoSpd};

/// Correcciones de `pid`: (vigentes, alguna vez).
fn correcciones_de(bd: &crate::bd::Bd, pid: i64) -> ResultadoSpd<(usize, bool)> {
    let (vigentes, todas): (i64, i64) = bd.query_row(
        "SELECT COALESCE(SUM(estado <> 'anulado'), 0), COUNT(*) FROM preparacion WHERE corrige_preparacion_id = ?",
        [pid],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    Ok((vigentes.max(0) as usize, todas > 0))
}

/// `corregirPreparacion(id, { motivo, confirmarRetirada? })`: anula el blíster `id` (validado o entregado) y crea el
/// borrador que lo corrige. Devuelve el blíster NUEVO.
pub fn corregir_preparacion(
    ctx: &dyn Contexto,
    id: f64,
    opciones: Option<&OpcionesCorreccion>,
) -> ResultadoSpd<PreparacionDto> {
    let u = exigir_sesion(ctx)?;
    let bd = bd(ctx)?;
    let original = leer_prep(bd, id)?;
    let pid = js_num(campo(&original, "id")) as i64;
    let estado = js_texto(campo(&original, "estado"));
    let motivo = trim_js(opciones.map_or("", |o| o.motivo.as_str())).to_string();
    let retirada = opciones.and_then(|o| o.confirmar_retirada) == Some(true);
    let (vigentes, antes) = correcciones_de(bd, pid)?;
    let plan = comprobar_correccion(&SolicitudCorreccion {
        estado: &estado,
        rol: rol_de(&u),
        motivo: &motivo,
        correcciones_vigentes: vigentes,
        corregido_antes: antes,
        retirada_confirmada: retirada,
    })
    .map_err(|p| ErrorSpd::new(p.texto, p.codigo))?;
    let codigo_original = codigo_blister(&js_texto(campo(&original, "id_publico")));
    let rol = if u.rol == RolUsuario::Titular {
        "titular"
    } else {
        "farmaceutico"
    };

    let nueva = bd.transaccion(|bd| {
        // Otra persona puede haber empezado una corrección a la vez: se vuelve a mirar dentro de la transacción.
        if correcciones_de(bd, pid)?.0 > 0 {
            return Err(ErrorSpd::new(
                "Este blíster ya tiene una corrección en curso: sigue con ella (o anúlala antes de empezar otra).",
                "CORRECCION_VIGENTE",
            ));
        }
        if plan.anular_original {
            let retirado = if plan.entregado {
                " (entregado: blíster físico recogido o retirado, confirmado al corregir)"
            } else {
                ""
            };
            anular_dentro(
                ctx,
                bd,
                &original,
                &format!("Corrección: lo sustituye un blíster nuevo{retirado}. {motivo}"),
                false,
            )?;
        }
        let nueva = crear_borrador_correccion(ctx, bd, &u, &original).map_err(|e| {
            ErrorSpd::new(
                format!(
                    "No se puede empezar la corrección (el blíster {codigo_original} no se ha tocado): {}",
                    e.mensaje
                ),
                e.codigo,
            )
        })?;
        bd.run(
            "INSERT INTO preparacion_correccion(original_id, nueva_id, motivo, estado_original, retirada_confirmada, unidades_devueltas, registrado_por, rol, registrado_en)
             VALUES (?,?,?,?,?,?,?,?,?)",
            params![
                pid,
                nueva,
                motivo,
                estado,
                i64::from(plan.entregado && retirada),
                i64::from(plan.devolver_unidades),
                u.id,
                rol,
                ahora_iso(ctx)
            ],
        )?;
        let codigo_nuevo = codigo_blister(&js_texto(campo(&leer_prep(bd, nueva as f64)?, "id_publico")));
        ctx.auditar(
            DatosAuditoria::new("corregir", "preparacion")
                .con_id(pid)
                .con_antes(json!({ "estado": estado }))
                .con_despues(json!({
                    "estado": "anulado", "sustituidoPor": nueva, "blisterNuevo": codigo_nuevo,
                    "entregado": plan.entregado, "retiradaConfirmada": plan.entregado && retirada,
                    "unidadesDevueltas": plan.devolver_unidades, "yaEstabaAnulado": !plan.anular_original,
                }))
                .con_motivo(motivo.clone()),
        )?;
        // En el historial del paciente: qué blíster se corrigió y por cuál.
        ctx.auditar(
            DatosAuditoria::new("corregir", "paciente")
                .con_id(js_num(campo(&original, "paciente_id")) as i64)
                .con_despues(json!({
                    "blister": codigo_original, "corregidoPor": codigo_nuevo,
                    "entregado": plan.entregado, "retiradaConfirmada": plan.entregado && retirada,
                }))
                .con_motivo(motivo.clone()),
        )?;
        Ok::<_, ErrorSpd>(nueva)
    })?;
    ctx.persistir();
    a_dto(&leer_prep(bd, nueva as f64)?)
}
