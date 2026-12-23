//! Gestión de usuarios por el titular (`listarUsuariosGestion`, `desactivarUsuario`, `reactivarUsuario`,
//! `cambiarRolUsuario`, `restablecerPin`) y el PIN propio (`cambiarMiPin`).
//!
//! Quién puede hacer qué lo decide el dominio (`gestion_usuarios`). Un usuario NUNCA se borra: se desactiva, y su nombre
//! sigue en el historial. Todo queda en la auditoría con su motivo; del PIN sólo consta que se cambió, nunca cuál.

use rusqlite::{params, OptionalExtension};
use serde_json::json;
use spd_dominio::caducidad_spd::Rol;
use spd_dominio::gestion_usuarios::{comprobar_cambio, CambioUsuario, Usuario};

use super::ajustes::{guardar_clave, leer_ajustes};
use super::usuarios::{hash_pin, validar_pin};
use super::{err, largo, texto, Sistema};
use crate::bd::Bd;
use crate::contexto::{iso_js, DatosAuditoria};
use crate::contrato::{RolUsuario, UsuarioGestion, UsuarioGestionado, UsuarioPublico};
use crate::error::{ErrorSpd, ResultadoSpd};

fn rol_dominio(r: RolUsuario) -> Rol {
    match r {
        RolUsuario::Titular => Rol::Titular,
        RolUsuario::Farmaceutico => Rol::Farmaceutico,
        RolUsuario::Tecnico => Rol::Tecnico,
        RolUsuario::Administrativo => Rol::Administrativo,
    }
}

/// Todos los usuarios (también los desactivados), con el que abre el programa solo, si lo hay.
fn leer_todos(bd: &Bd) -> ResultadoSpd<Vec<UsuarioGestion>> {
    let a = leer_ajustes(bd)?;
    let entra_solo = (!a.pedir_usuario_al_arrancar && !a.pedir_pin)
        .then_some(a.usuario_predeterminado_id)
        .flatten();
    let mut st = bd.prepare(
        "SELECT id, nombre, iniciales, rol, num_colegiado, activo, baja_en FROM usuario ORDER BY activo DESC, id",
    )?;
    let v = st
        .query_map([], |f| {
            let usuario = super::a_publico(f)?;
            Ok(UsuarioGestion {
                entra_solo: entra_solo == Some(usuario.id),
                num_colegiado: f.get("num_colegiado")?,
                activo: f.get::<_, i64>("activo")? == 1,
                baja_en: f.get("baja_en")?,
                usuario,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(v)
}

fn motivo_obligatorio(m: Option<&str>) -> ResultadoSpd<String> {
    texto(m).filter(|m| largo(m) >= 5).ok_or_else(|| {
        err(
            "Escribe el motivo (mín. 5 letras): queda en el historial.",
            "MOTIVO_OBLIGATORIO",
        )
    })
}

/// Comprueba el cambio con las reglas del dominio y devuelve el usuario tal como está ahora.
fn comprobar(
    bd: &Bd,
    quien: &UsuarioPublico,
    id: f64,
    cambio: CambioUsuario,
) -> ResultadoSpd<UsuarioGestion> {
    let todos = leer_todos(bd)?;
    let lista: Vec<Usuario> = todos
        .iter()
        .map(|u| Usuario {
            id: u.usuario.id,
            rol: rol_dominio(u.usuario.rol),
            activo: u.activo,
        })
        .collect();
    // Un id con decimales no es de nadie: no se redondea al del vecino.
    let sobre = if id.fract() == 0.0 { id as i64 } else { 0 };
    comprobar_cambio(&lista, quien.id, sobre, cambio)
        .map_err(|p| ErrorSpd::new(p.texto, p.codigo))?;
    todos
        .into_iter()
        .find(|u| u.usuario.id == sobre)
        .ok_or_else(|| err("Usuario no encontrado.", "USUARIO_NO_ENCONTRADO"))
}

fn releer(bd: &Bd, id: i64, avisos: Vec<String>) -> ResultadoSpd<UsuarioGestionado> {
    let usuario = leer_todos(bd)?
        .into_iter()
        .find(|u| u.usuario.id == id)
        .ok_or_else(|| err("Usuario no encontrado.", "USUARIO_NO_ENCONTRADO"))?;
    Ok(UsuarioGestionado {
        usuario,
        avisos: (!avisos.is_empty()).then_some(avisos),
    })
}

impl Sistema<'_> {
    /// Sólo el titular, con la base abierta. (Que además siga siendo titular ACTIVO lo mira el dominio en cada cambio.)
    fn exigir_titular(&self) -> ResultadoSpd<UsuarioPublico> {
        self.bd()?;
        self.exigir_sesion(&[RolUsuario::Titular])
    }

    pub fn listar_usuarios_gestion(&self) -> ResultadoSpd<Vec<UsuarioGestion>> {
        self.exigir_titular()?;
        leer_todos(self.bd()?)
    }

    pub fn desactivar_usuario(
        &mut self,
        id: f64,
        motivo: Option<&str>,
    ) -> ResultadoSpd<UsuarioGestionado> {
        let quien = self.exigir_titular()?;
        let m = motivo_obligatorio(motivo)?;
        let this = &*self;
        let r = this.bd()?.transaccion(|bd| {
            let u = comprobar(bd, &quien, id, CambioUsuario::Desactivar)?;
            let uid = u.usuario.id;
            let ahora = iso_js(this.ahora);
            bd.run(
                "UPDATE usuario SET activo = 0, baja_en = ? WHERE id = ?",
                params![ahora, uid],
            )?;
            this.auditar(
                DatosAuditoria::new("desactivar", "usuario")
                    .con_id(uid)
                    .con_antes(json!({ "activo": true }))
                    .con_despues(json!({ "activo": false, "bajaEn": ahora }))
                    .con_motivo(m.clone()),
                Some(quien.id),
            )?;
            // El programa no puede seguir abriéndose con su cuenta, ni volver a hacerlo solo si un día se le reactiva:
            // se olvida como usuario predeterminado y se vuelve a pedir quién es al arrancar.
            let antes = leer_ajustes(bd)?;
            let mut avisos = Vec::new();
            if antes.usuario_predeterminado_id == Some(uid) {
                guardar_clave(bd, "usuario_predeterminado_id", &json!(null))?;
                guardar_clave(bd, "pedir_usuario_arranque", &json!(true))?;
                this.auditar(
                    DatosAuditoria::new("modificar", "ajustes")
                        .con_antes(json!({ "pedirUsuarioAlArrancar": antes.pedir_usuario_al_arrancar, "usuarioPredeterminadoId": uid }))
                        .con_despues(json!({ "pedirUsuarioAlArrancar": true, "usuarioPredeterminadoId": null }))
                        .con_motivo(format!("Se desactiva a {}, que era el usuario con el que se abría el programa", u.usuario.nombre)),
                    Some(quien.id),
                )?;
                if u.entra_solo {
                    avisos.push(format!(
                        "El programa se abría solo con {}. A partir de ahora pedirá elegir usuario al arrancar; puedes cambiarlo en Seguridad.",
                        u.usuario.nombre
                    ));
                }
            }
            releer(bd, uid, avisos)
        })?;
        self.persistir();
        Ok(r)
    }

    pub fn reactivar_usuario(
        &mut self,
        id: f64,
        motivo: Option<&str>,
    ) -> ResultadoSpd<UsuarioGestionado> {
        let quien = self.exigir_titular()?;
        let m = motivo_obligatorio(motivo)?;
        let this = &*self;
        let r = this.bd()?.transaccion(|bd| {
            let u = comprobar(bd, &quien, id, CambioUsuario::Reactivar)?;
            let uid = u.usuario.id;
            bd.run(
                "UPDATE usuario SET activo = 1, baja_en = NULL WHERE id = ?",
                [uid],
            )?;
            this.auditar(
                DatosAuditoria::new("reactivar", "usuario")
                    .con_id(uid)
                    .con_antes(json!({ "activo": false, "bajaEn": u.baja_en }))
                    .con_despues(json!({ "activo": true, "bajaEn": null }))
                    .con_motivo(m.clone()),
                Some(quien.id),
            )?;
            releer(
                bd,
                uid,
                vec!["Entrará con el PIN que tenía. Si no lo recuerda, ponle uno nuevo.".into()],
            )
        })?;
        self.persistir();
        Ok(r)
    }

    pub fn cambiar_rol_usuario(
        &mut self,
        id: f64,
        rol: RolUsuario,
        motivo: Option<&str>,
    ) -> ResultadoSpd<UsuarioGestionado> {
        let quien = self.exigir_titular()?;
        let m = motivo_obligatorio(motivo)?;
        let this = &*self;
        let r = this.bd()?.transaccion(|bd| {
            let u = comprobar(bd, &quien, id, CambioUsuario::CambiarRol(rol_dominio(rol)))?;
            let uid = u.usuario.id;
            bd.run(
                "UPDATE usuario SET rol = ? WHERE id = ?",
                params![rol.como_str(), uid],
            )?;
            this.auditar(
                DatosAuditoria::new("modificar", "usuario")
                    .con_id(uid)
                    .con_antes(json!({ "rol": u.usuario.rol.como_str() }))
                    .con_despues(json!({ "rol": rol.como_str() }))
                    .con_motivo(m.clone()),
                Some(quien.id),
            )?;
            let avisos = if u.entra_solo && matches!(rol, RolUsuario::Titular | RolUsuario::Farmaceutico) {
                vec![format!(
                    "El programa se abre solo con {}: quien lo abra tendrá su nueva función sin identificarse. Revísalo en Seguridad.",
                    u.usuario.nombre
                )]
            } else {
                vec![]
            };
            releer(bd, uid, avisos)
        })?;
        // Si el titular se ha cambiado a sí mismo, su sesión abierta deja de serlo YA.
        if let Some(s) = self
            .sesion
            .as_mut()
            .filter(|s| s.id == r.usuario.usuario.id)
        {
            s.rol = rol;
        }
        self.persistir();
        Ok(r)
    }

    /// El titular pone un PIN nuevo a otra persona. Los intentos fallidos que llevara siguen contando.
    pub fn restablecer_pin(
        &mut self,
        id: f64,
        pin: &str,
        motivo: Option<&str>,
    ) -> ResultadoSpd<UsuarioGestionado> {
        let quien = self.exigir_titular()?;
        let m = motivo_obligatorio(motivo)?;
        let hash = hash_pin(validar_pin(pin)?, &self.acceso.kdf_pin)?;
        let this = &*self;
        let r = this.bd()?.transaccion(|bd| {
            let u = comprobar(bd, &quien, id, CambioUsuario::RestablecerPin)?;
            let uid = u.usuario.id;
            bd.run(
                "UPDATE usuario SET hash_clave = ? WHERE id = ?",
                params![hash, uid],
            )?;
            this.auditar(
                DatosAuditoria::new("restablecer_pin", "usuario")
                    .con_id(uid)
                    .con_motivo(m.clone()),
                Some(quien.id),
            )?;
            releer(bd, uid, vec![])
        })?;
        self.persistir();
        Ok(r)
    }

    /// Cada cual cambia SU PIN sabiendo el actual, con el mismo limitador de intentos que al entrar.
    pub fn cambiar_mi_pin(&mut self, actual: &str, nuevo: &str) -> ResultadoSpd<()> {
        self.bd()?;
        let s = self.exigir_sesion(&[])?;
        validar_pin(nuevo)?;
        let hash: Option<String> = self
            .bd()?
            .query_row(
                "SELECT hash_clave FROM usuario WHERE id = ? AND activo = 1",
                [s.id],
                |f| f.get(0),
            )
            .optional()?;
        let Some(hash) = hash else {
            return Err(err("Usuario no encontrado.", "USUARIO_NO_ENCONTRADO"));
        };
        self.exigir_pin(s.id, actual, &hash, "cambio_pin_fallido")?;
        if actual == nuevo {
            return Err(err(
                "El PIN nuevo tiene que ser distinto del actual.",
                "PIN_INVALIDO",
            ));
        }
        let hash = hash_pin(nuevo, &self.acceso.kdf_pin)?;
        let this = &*self;
        this.bd()?.transaccion(|bd| {
            bd.run(
                "UPDATE usuario SET hash_clave = ? WHERE id = ?",
                params![hash, s.id],
            )?;
            this.auditar(
                DatosAuditoria::new("cambiar_pin", "usuario").con_id(s.id),
                Some(s.id),
            )
        })?;
        self.persistir();
        Ok(())
    }
}
