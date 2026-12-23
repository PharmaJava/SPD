//! Usuarios y PIN: `listarUsuarios`, `iniciarSesion`, `cerrarSesion`, `crearUsuario` e `identificarValidador`.
//!
//! El PIN se guarda con **Argon2id** (en el TS, scrypt): `argon2id$19$m$t$p$<sal b64>$<hash b64>`, con NFKC como antes.
//! Un hash mal formado o con parámetros fuera de los topes nunca verifica.

use argon2::{Algorithm, Argon2, Params, Version};
use base64::engine::general_purpose::STANDARD as B64;
use base64::Engine;
use rusqlite::{params, OptionalExtension};
use unicode_normalization::UnicodeNormalization;
use zeroize::Zeroizing;

use super::{a_publico, err, largo, texto, Sistema};
use crate::contexto::{DatosAuditoria, Validador};
use crate::contrato::{NuevoUsuario, RolUsuario, UsuarioCreado, UsuarioPublico};
use crate::error::ResultadoSpd;
use crate::llave::{kdf_aceptable, ParametrosKdf};

/// `validarPin`: 4 a 8 cifras ASCII.
pub fn validar_pin(p: &str) -> ResultadoSpd<&str> {
    if !(4..=8).contains(&p.len()) || !p.bytes().all(|b| b.is_ascii_digit()) {
        return Err(err("El PIN debe tener entre 4 y 8 cifras.", "PIN_INVALIDO"));
    }
    Ok(p)
}

fn argon(k: &ParametrosKdf) -> Option<Argon2<'static>> {
    Params::new(k.m, k.t, k.p, Some(32))
        .ok()
        .map(|p| Argon2::new(Algorithm::Argon2id, Version::V0x13, p))
}

fn derivar(pin: &str, sal: &[u8], k: &ParametrosKdf) -> Option<Zeroizing<[u8; 32]>> {
    let norm = Zeroizing::new(pin.nfkc().collect::<String>());
    let mut out = Zeroizing::new([0u8; 32]);
    argon(k)?
        .hash_password_into(norm.as_bytes(), sal, &mut out[..])
        .ok()?;
    Some(out)
}

/// `hashPin`.
pub fn hash_pin(pin: &str, k: &ParametrosKdf) -> ResultadoSpd<String> {
    let mut sal = [0u8; 16];
    getrandom::getrandom(&mut sal).map_err(|e| err(e.to_string(), "ERROR_INTERNO"))?;
    let h =
        derivar(pin, &sal, k).ok_or_else(|| err("No se pudo proteger el PIN.", "ERROR_INTERNO"))?;
    Ok(format!(
        "argon2id$19${}${}${}${}${}",
        k.m,
        k.t,
        k.p,
        B64.encode(sal),
        B64.encode(&h[..])
    ))
}

/// `verificarPin`: comparación en tiempo constante; un hash mal formado nunca verifica.
pub fn verificar_pin(pin: &str, almacenado: &str) -> bool {
    let partes: Vec<&str> = almacenado.split('$').collect();
    if partes.len() != 7 || partes[0] != "argon2id" || partes[1] != "19" {
        return false;
    }
    let num = |s: &str| s.parse::<u32>().ok();
    let (Some(m), Some(t), Some(p)) = (num(partes[2]), num(partes[3]), num(partes[4])) else {
        return false;
    };
    let k = ParametrosKdf { m, t, p };
    if !kdf_aceptable(&k) {
        return false;
    }
    let (Ok(sal), Ok(esperado)) = (B64.decode(partes[5]), B64.decode(partes[6])) else {
        return false;
    };
    if !(8..=64).contains(&sal.len()) || esperado.len() != 32 {
        return false;
    }
    let Some(h) = derivar(pin, &sal, &k) else {
        return false;
    };
    h.iter().zip(&esperado).fold(0u8, |d, (x, y)| d | (x ^ y)) == 0
}

const SQL_USUARIO: &str =
    "SELECT id, nombre, iniciales, rol FROM usuario WHERE id = ? AND activo = 1";

pub(crate) fn usuario_activo(bd: &crate::bd::Bd, id: i64) -> ResultadoSpd<Option<UsuarioPublico>> {
    Ok(bd.query_row(SQL_USUARIO, [id], a_publico).optional()?)
}

impl Sistema<'_> {
    pub fn listar_usuarios(&self) -> ResultadoSpd<Vec<UsuarioPublico>> {
        let bd = self.bd()?;
        let mut st = bd.prepare(
            "SELECT id, nombre, iniciales, rol FROM usuario WHERE activo = 1 ORDER BY id",
        )?;
        let v = st
            .query_map([], a_publico)?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(v)
    }

    pub fn iniciar_sesion(
        &mut self,
        usuario_id: f64,
        pin: Option<&str>,
    ) -> ResultadoSpd<UsuarioPublico> {
        let bd = self.bd()?;
        let fila = bd
            .query_row(
                "SELECT id, nombre, iniciales, rol, hash_clave FROM usuario WHERE id = ? AND activo = 1",
                [usuario_id],
                |f| Ok((a_publico(f)?, f.get::<_, String>("hash_clave")?)),
            )
            .optional()?;
        let Some((u, hash)) = fila else {
            return Err(err("Usuario no encontrado.", "USUARIO_NO_ENCONTRADO"));
        };
        if !self.leer_ajustes()?.pedir_pin {
            // El titular ha desactivado el PIN: basta elegir usuario. Queda constancia de que entró sin PIN.
            *self.sesion = Some(u.clone());
            self.auditar_y_guardar(
                DatosAuditoria::new("login", "usuario")
                    .con_id(u.id)
                    .con_motivo("Entrada sin PIN (desactivado por el titular)"),
                Some(Some(u.id)),
            )?;
            return Ok(u);
        }
        self.exigir_pin(u.id, pin.unwrap_or(""), &hash, "login_fallido")?;
        *self.sesion = Some(u.clone());
        self.auditar_y_guardar(
            DatosAuditoria::new("login", "usuario").con_id(u.id),
            Some(Some(u.id)),
        )?;
        Ok(u)
    }

    /// Comprueba el PIN de un usuario con su limitador: cinco fallos seguidos lo bloquean 30 s, y cada fallo queda en la
    /// auditoría como `accion_fallo`. Es el ÚNICO sitio donde se da por bueno un PIN (entrar y cambiar el propio).
    pub(super) fn exigir_pin(
        &mut self,
        id: i64,
        pin: &str,
        hash: &str,
        accion_fallo: &str,
    ) -> ResultadoSpd<()> {
        let e = self.acceso.lim_pin(id).espera();
        if e > 0 {
            return Err(err(
                format!("Demasiados intentos con este usuario. Espera {e} s."),
                "USUARIO_BLOQUEADO",
            ));
        }
        if !verificar_pin(pin, hash) {
            let s = self.acceso.lim_pin(id).registrar_fallo();
            self.auditar_y_guardar(
                DatosAuditoria::new(accion_fallo, "usuario").con_id(id),
                Some(Some(id)),
            )?;
            return Err(if s > 0 {
                err(
                    format!("PIN incorrecto. Usuario bloqueado {s} s por demasiados intentos."),
                    "USUARIO_BLOQUEADO",
                )
            } else {
                err("PIN incorrecto.", "PIN_INCORRECTO")
            });
        }
        self.acceso.lim_pin(id).reiniciar();
        Ok(())
    }

    pub fn cerrar_sesion(&mut self) -> ResultadoSpd<()> {
        if let Some(s) = self.sesion.clone() {
            if self.almacen.esta_desbloqueado() {
                self.auditar_y_guardar(
                    DatosAuditoria::new("logout", "usuario").con_id(s.id),
                    None,
                )?;
            }
        }
        *self.sesion = None;
        Ok(())
    }

    pub fn crear_usuario(&mut self, u: &NuevoUsuario) -> ResultadoSpd<UsuarioCreado> {
        self.bd()?;
        self.exigir_sesion(&[RolUsuario::Titular])?;
        let nombre = texto(Some(&u.nombre));
        let iniciales = texto(Some(&u.iniciales)).map(|s| s.to_uppercase());
        let (Some(nombre), Some(iniciales)) = (nombre, iniciales) else {
            return Err(err("Faltan el nombre y las iniciales.", "USUARIO_INVALIDO"));
        };
        if largo(&iniciales) > 4 {
            return Err(err(
                "Las iniciales pueden tener como máximo 4 letras.",
                "USUARIO_INVALIDO",
            ));
        }
        let num_colegiado = texto(u.num_colegiado.as_deref());
        let hash = hash_pin(validar_pin(&u.pin)?, &self.acceso.kdf_pin)?;
        let this = &*self;
        let bd = this.bd()?;
        let r = bd.transaccion(|bd| {
            // Iniciales repetidas: no bloquea, pero en los registros impresos no se sabría quién es quién.
            let mut st = bd.prepare(
                "SELECT nombre FROM usuario WHERE activo = 1 AND upper(iniciales) = ? ORDER BY id",
            )?;
            let iguales = st
                .query_map([&iniciales], |f| f.get::<_, String>(0))?
                .collect::<Result<Vec<_>, _>>()?;
            let avisos: Vec<String> = if iguales.is_empty() {
                vec![]
            } else {
                vec![format!("Las iniciales «{iniciales}» ya las usa {}: en las etiquetas y registros impresos no se distinguirá quién hizo cada cosa. Valora usar otras.", iguales.join(", "))]
            };
            let id = bd
                .run(
                    "INSERT INTO usuario(nombre,iniciales,rol,num_colegiado,hash_clave) VALUES (?,?,?,?,?)",
                    params![nombre, iniciales, u.rol.como_str(), num_colegiado, hash],
                )?
                .ultimo_id;
            let mut d = DatosAuditoria::new("crear", "usuario").con_id(id).con_despues(serde_json::json!({
                "nombre": nombre, "iniciales": iniciales, "rol": u.rol.como_str(), "numColegiado": num_colegiado,
            }));
            if !avisos.is_empty() {
                d = d.con_motivo("Iniciales repetidas con otro usuario");
            }
            this.auditar(d, this.sesion.as_ref().map(|s| s.id))?;
            Ok::<_, crate::error::ErrorSpd>(UsuarioCreado {
                usuario: UsuarioPublico {
                    id,
                    nombre: nombre.clone(),
                    iniciales: iniciales.clone(),
                    rol: u.rol,
                },
                avisos: (!avisos.is_empty()).then_some(avisos),
            })
        })?;
        self.persistir();
        Ok(r)
    }

    /// `identificarValidador`.
    pub fn identificar_validador(&self, validador_id: Option<f64>) -> ResultadoSpd<Validador> {
        let s = self.exigir_sesion(&[])?;
        identificar_validador_en(self.bd()?, s, validador_id)
    }
}

/// `identificarValidador`: con PIN, la sesión; sin PIN hay que ELEGIR al farmacéutico/titular (el rol lo comprueba quien
/// llama).
pub fn identificar_validador_en(
    bd: &crate::bd::Bd,
    s: UsuarioPublico,
    validador_id: Option<f64>,
) -> ResultadoSpd<Validador> {
    if super::ajustes::leer_ajustes(bd)?.pedir_pin {
        return Ok(Validador {
            usuario: s.clone(),
            sesion: s,
            sin_pin: false,
        });
    }
    let Some(v) = validador_id else {
        return Err(err(
            "Sin PIN hay que decir quién valida: elige al farmacéutico o titular y confirma que eres tú.",
            "VALIDADOR_REQUERIDO",
        ));
    };
    let Some(u) = bd.query_row(SQL_USUARIO, [v], a_publico).optional()? else {
        return Err(err(
            "El usuario que valida no existe o está dado de baja.",
            "USUARIO_NO_ENCONTRADO",
        ));
    };
    Ok(Validador {
        usuario: u,
        sesion: s,
        sin_pin: true,
    })
}
