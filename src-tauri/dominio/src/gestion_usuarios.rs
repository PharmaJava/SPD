//! Usuarios del programa: a quién se puede desactivar, reactivar, cambiar de función o ponerle un PIN nuevo.
//!
//! - Todo lo hace el titular. Nadie se desactiva a sí mismo.
//! - Siempre queda al menos UN titular activo: sin él nadie podría crear usuarios, cambiar el acceso ni la validez.
//! - Un PIN olvidado lo restablece el titular; el propio se cambia sabiendo el actual (si no, quien encontrara el
//!   programa abierto podría quedarse con la cuenta de su dueño).
//!
//! FUNCIONES PURAS: no saben nada del PIN ni de cómo se guarda.

use crate::caducidad_spd::Rol;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Usuario {
    pub id: i64,
    pub rol: Rol,
    pub activo: bool,
}

/// Lo que se pide sobre un usuario.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CambioUsuario {
    Desactivar,
    Reactivar,
    CambiarRol(Rol),
    /// El titular pone un PIN nuevo a OTRA persona.
    RestablecerPin,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProblemaUsuario {
    pub codigo: &'static str,
    pub texto: &'static str,
}

fn problema(codigo: &'static str, texto: &'static str) -> Result<(), ProblemaUsuario> {
    Err(ProblemaUsuario { codigo, texto })
}

/// ¿Puede `quien` hacer `cambio` sobre `sobre`? `usuarios` son TODOS, también los desactivados.
pub fn comprobar_cambio(
    usuarios: &[Usuario],
    quien: i64,
    sobre: i64,
    cambio: CambioUsuario,
) -> Result<(), ProblemaUsuario> {
    let de = |id: i64| usuarios.iter().find(|u| u.id == id);
    if !de(quien).is_some_and(|u| u.activo && u.rol == Rol::Titular) {
        return problema(
            "SIN_PERMISO",
            "Sólo el titular puede gestionar los usuarios.",
        );
    }
    let Some(u) = de(sobre) else {
        return problema("USUARIO_NO_ENCONTRADO", "Usuario no encontrado.");
    };
    // ¿Queda otro titular activo además de éste?
    let otro_titular = usuarios
        .iter()
        .any(|x| x.id != sobre && x.activo && x.rol == Rol::Titular);
    match cambio {
        CambioUsuario::Desactivar => {
            if !u.activo {
                return problema("USUARIO_SIN_CAMBIOS", "Ese usuario ya está desactivado.");
            }
            if quien == sobre {
                return problema(
                    "USUARIO_PROPIO",
                    "No puedes desactivar tu propio usuario: tiene que hacerlo otro titular.",
                );
            }
            if u.rol == Rol::Titular && !otro_titular {
                return ultimo_titular();
            }
        }
        CambioUsuario::Reactivar => {
            if u.activo {
                return problema("USUARIO_SIN_CAMBIOS", "Ese usuario ya está activo.");
            }
        }
        CambioUsuario::CambiarRol(nuevo) => {
            if !u.activo {
                return problema(
                    "USUARIO_DESACTIVADO",
                    "Ese usuario está desactivado: reactívalo antes de cambiar su función.",
                );
            }
            if u.rol == nuevo {
                return problema("USUARIO_SIN_CAMBIOS", "Ese usuario ya tiene esa función.");
            }
            if u.rol == Rol::Titular && !otro_titular {
                return ultimo_titular();
            }
        }
        CambioUsuario::RestablecerPin => {
            if quien == sobre {
                return problema(
                    "USUARIO_PROPIO",
                    "Tu propio PIN se cambia con «Cambiar mi PIN», escribiendo el actual.",
                );
            }
            if !u.activo {
                return problema(
                    "USUARIO_DESACTIVADO",
                    "Ese usuario está desactivado: reactívalo antes de ponerle un PIN.",
                );
            }
        }
    }
    Ok(())
}

fn ultimo_titular() -> Result<(), ProblemaUsuario> {
    problema(
        "ULTIMO_TITULAR",
        "Es el único titular activo: antes, da la función de titular a otra persona.",
    )
}
