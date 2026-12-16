//! Auditoría: `listarAuditoria` y `verificarAuditoria`.
//!
//! **Hueco cerrado** (heredado del TS): borrar la ÚLTIMA entrada y rehacer a la vez el testigo `auditoria_ultimo_hash`
//! (que vive en la misma base) dejaba una cadena coherente y sin rastro. Ahora también se compara con el sello que el
//! almacén guarda FUERA de la base, firmado (`spd.estado`: id y hash de la última entrada): si la base tiene menos
//! entradas, u otra historia, se dice.

use serde_json::Value;
use spd_dominio::auditoria::{diferencias, verificar_cadena, EntradaAuditoria};

use super::Sistema;
use crate::contexto::{json_js, CAMPOS_OCULTOS, ULTIMO_HASH};
use crate::contrato::{EntradaAuditoriaDto, FiltroAuditoria, RolUsuario, VerificacionAuditoria};
use crate::error::ResultadoSpd;
use crate::estado_local::EstadoRollback;

fn ocultos() -> Vec<String> {
    CAMPOS_OCULTOS.iter().map(|c| c.to_string()).collect()
}

/// `corto`: `undefined` → «—»; un texto tal cual; lo demás en JSON; más de 40 → 37 + «…».
fn corto(v: &Option<Value>) -> String {
    let s = match v {
        None => return "—".into(),
        Some(Value::String(s)) => s.clone(),
        Some(o) => json_js(o),
    };
    let u: Vec<u16> = s.encode_utf16().collect();
    if u.len() > 40 {
        String::from_utf16_lossy(&u[..37]) + "…"
    } else {
        s
    }
}

fn parse(s: Option<String>) -> Value {
    s.and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or(Value::Null)
}

/// Resumen legible de una entrada.
pub fn resumir(
    accion: &str,
    entidad: &str,
    entidad_id: Option<&str>,
    antes: Option<String>,
    despues: Option<String>,
    motivo: Option<&str>,
) -> String {
    let difs = diferencias(&parse(antes), &parse(despues), &ocultos());
    let mut r = format!(
        "{accion} {entidad}{}",
        entidad_id.map(|i| format!(" #{i}")).unwrap_or_default()
    );
    if !difs.is_empty() {
        let partes: Vec<String> = difs
            .iter()
            .take(6)
            .map(|d| format!("{}: {} → {}", d.campo, corto(&d.antes), corto(&d.despues)))
            .collect();
        r += &format!(": {}", partes.join("; "));
        if difs.len() > 6 {
            r += &format!(" … (+{})", difs.len() - 6);
        }
    }
    if let Some(m) = motivo.filter(|m| !m.is_empty()) {
        r += &format!(" (motivo: {m})");
    }
    r
}

impl Sistema<'_> {
    pub fn listar_auditoria(
        &self,
        filtro: &FiltroAuditoria,
    ) -> ResultadoSpd<Vec<EntradaAuditoriaDto>> {
        let bd = self.bd()?;
        self.exigir_sesion(&[RolUsuario::Titular, RolUsuario::Farmaceutico])?;
        let mut cond = Vec::new();
        let mut params: Vec<String> = Vec::new();
        if let Some(e) = filtro.entidad.as_ref().filter(|e| !e.is_empty()) {
            cond.push("a.entidad = ?");
            params.push(e.clone());
        }
        if let Some(e) = filtro.entidad_id.as_ref().filter(|e| !e.is_empty()) {
            cond.push("a.entidad_id = ?");
            params.push(e.clone());
        }
        let l = filtro.limite.unwrap_or(200.0).trunc();
        let l = if l.is_finite() && l != 0.0 { l } else { 200.0 };
        let limite = l.clamp(1.0, 1000.0) as i64;
        let sql = format!(
            "SELECT a.id, a.momento, u.nombre, a.accion, a.entidad, a.entidad_id, a.motivo, a.antes, a.despues FROM auditoria a LEFT JOIN usuario u ON u.id = a.usuario_id {} ORDER BY a.id DESC LIMIT {limite}",
            if cond.is_empty() { String::new() } else { format!("WHERE {}", cond.join(" AND ")) }
        );
        let mut st = bd.prepare(&sql)?;
        let v = st
            .query_map(rusqlite::params_from_iter(params.iter()), |f| {
                let accion: String = f.get(3)?;
                let entidad: String = f.get(4)?;
                let entidad_id: Option<String> = f.get(5)?;
                let motivo: Option<String> = f.get(6)?;
                let resumen = resumir(
                    &accion,
                    &entidad,
                    entidad_id.as_deref(),
                    f.get(7)?,
                    f.get(8)?,
                    motivo.as_deref(),
                );
                Ok(EntradaAuditoriaDto {
                    id: f.get(0)?,
                    momento: f.get(1)?,
                    usuario: f.get(2)?,
                    accion,
                    entidad,
                    entidad_id,
                    motivo,
                    resumen,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(v)
    }

    pub fn verificar_auditoria(&self) -> ResultadoSpd<VerificacionAuditoria> {
        let bd = self.bd()?;
        self.exigir_sesion(&[RolUsuario::Titular, RolUsuario::Farmaceutico])?;
        let mut st = bd.prepare(
            "SELECT id,momento,usuario_id,accion,entidad,entidad_id,antes,despues,motivo,hash_previo,hash FROM auditoria ORDER BY id",
        )?;
        type Fila = (i64, Option<EntradaAuditoria>);
        let filas: Vec<Fila> = st
            .query_map([], |f| {
                let json = |t: Option<String>| -> Option<Value> {
                    match t {
                        None => Some(Value::Null),
                        Some(t) => serde_json::from_str(&t).ok(),
                    }
                };
                let (antes, despues) = (json(f.get(6)?), json(f.get(7)?));
                let e = match (antes, despues) {
                    (Some(antes), Some(despues)) => Some(EntradaAuditoria {
                        momento: f.get(1)?,
                        usuario_id: f.get(2)?,
                        accion: f.get(3)?,
                        entidad: f.get(4)?,
                        entidad_id: f.get(5)?,
                        antes,
                        despues,
                        motivo: f.get(8)?,
                        hash_previo: f.get(9)?,
                        hash: f.get(10)?,
                    }),
                    _ => None,
                };
                Ok((f.get(0)?, e))
            })?
            .collect::<Result<_, _>>()?;
        let n = filas.len() as i64;
        let fallo = |entradas: i64, m: &str| VerificacionAuditoria {
            ok: false,
            entradas,
            primer_error: Some(m.to_string()),
        };
        let Some(entradas) = filas
            .iter()
            .map(|(_, e)| e.clone())
            .collect::<Option<Vec<_>>>()
        else {
            return Ok(fallo(n, "Una entrada tiene contenido ilegible."));
        };
        let r = verificar_cadena(&entradas);
        if let Some(e) = r.primer_error.filter(|_| !r.ok) {
            let motivo = serde_json::to_value(e.motivo)
                .ok()
                .and_then(|v| v.as_str().map(str::to_string))
                .unwrap_or_default();
            return Ok(fallo(
                n,
                &format!(
                    "Entrada nº {} (id {}): {motivo}.",
                    e.indice + 1,
                    filas[e.indice].0
                ),
            ));
        }
        let guardado: Option<String> = rusqlite::OptionalExtension::optional(bd.query_row(
            "SELECT valor FROM ajuste WHERE clave = ?",
            [ULTIMO_HASH],
            |f| f.get(0),
        ))?;
        let guardado = guardado.filter(|g| !g.is_empty());
        let ultimo = entradas.last().map(|e| e.hash.clone());
        match (&ultimo, &guardado) {
            (None, Some(_)) => return Ok(fallo(0, "La auditoría está vacía pero consta que tuvo entradas: se han borrado.")),
            (Some(_), None) => return Ok(fallo(n, "Falta el sello del último registro de auditoría.")),
            (Some(u), Some(g)) if u != g => {
                return Ok(fallo(n, "La última entrada de la auditoría no coincide con el sello guardado: se han borrado entradas finales."))
            }
            _ => {}
        }
        // Segundo sello, FUERA de la base (spd.estado): lo que el testigo de dentro no puede ver.
        match self.almacen.comprobar_estado() {
            Ok(EstadoRollback::Retroceso { guardado, actual }) => {
                return Ok(fallo(
                    n,
                    &if actual.contador < guardado.contador {
                        format!("La auditoría llega a la entrada {} y el sello guardado fuera de la base llegaba a la {}: se han borrado entradas finales.", actual.contador, guardado.contador)
                    } else {
                        "La última entrada de la auditoría no coincide con el sello guardado fuera de la base: se han cambiado entradas finales.".to_string()
                    },
                ))
            }
            Ok(EstadoRollback::Manipulado { motivo }) => {
                return Ok(fallo(
                    n,
                    &format!("El sello guardado fuera de la base no es válido ({motivo})."),
                ))
            }
            _ => {}
        }
        Ok(VerificacionAuditoria {
            ok: true,
            entradas: n,
            primer_error: None,
        })
    }
}
