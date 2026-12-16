//! Documentos y consentimientos (port de `src/servicios/preparacion/documentos.ts`): plantillas con versión, vista
//! previa con las variables rellenas, registro del texto EXACTO firmado (con su hash) y revocación.
//!
//! Las plantillas viajan embebidas en el programa ([`crate::plantillas`]) y se siembran en `plantilla_documento` al
//! primer uso. El documento impreso NO lleva marca de borrador.

use rusqlite::params;
use serde_json::json;

use super::util::*;
use crate::contexto::{Contexto, DatosAuditoria};
use crate::error::{ErrorSpd, ResultadoSpd};
use crate::plantillas::plantillas_documentos;

/// Siembra las plantillas embebidas que aún no estén en la base (versión 1, vigente). Idempotente.
pub fn sembrar_plantillas(ctx: &dyn Contexto) -> ResultadoSpd<()> {
    let bd = bd(ctx)?;
    let mut faltan = Vec::new();
    for p in plantillas_documentos() {
        if una(bd, "SELECT 1 AS x FROM plantilla_documento WHERE codigo = ?", [p.codigo])?.is_none() {
            faltan.push(p);
        }
    }
    if faltan.is_empty() {
        return Ok(());
    }
    bd.transaccion(|bd| {
        for p in &faltan {
            let id = bd
                .run(
                    "INSERT INTO plantilla_documento(codigo, version, titulo, cuerpo, vigente) VALUES (?,?,?,?,1)",
                    params![p.codigo, 1, p.titulo, p.cuerpo],
                )?
                .ultimo_id;
            ctx.auditar(
                DatosAuditoria::new("crear", "plantilla_documento")
                    .con_id(id)
                    .con_despues(json!({ "codigo": p.codigo, "version": 1, "origen": "plantilla embebida" })),
            )?;
        }
        Ok::<_, ErrorSpd>(())
    })?;
    ctx.persistir();
    Ok(())
}
