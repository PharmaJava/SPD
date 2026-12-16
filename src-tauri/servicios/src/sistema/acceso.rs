//! Acceso a los datos: primer uso, desbloquear, recuperar, bloquear y contraseña de arranque.

use rusqlite::params;
use serde_json::{json, Value};
use spd_dominio::clave_recuperacion::clave_desde_texto;
use zeroize::Zeroizing;

use super::ajustes::{escribir_farmacia, normalizar_farmacia, validar_momentos, MomentoAValidar};
use super::usuarios::{hash_pin, usuario_activo, validar_pin};
use super::{err, largo, texto, Sistema};
use crate::contexto::DatosAuditoria;
use crate::contrasena::exigir_contrasena_valida;
use crate::contrato::{EstadoSistema, PrimerUso, ResultadoPrimerUso, RolUsuario, UsuarioPublico};
use crate::error::*;
use crate::estado_local::EstadoRollback;
use crate::llave::Modo;

/// Resultado interno de abrir: el estado y, si lo hubo, un aviso.
#[derive(Debug)]
pub struct Abierto {
    pub estado: EstadoSistema,
    pub aviso: Option<String>,
}

fn texto_espera(s: u64) -> String {
    format!("Espera {s} s antes de volver a probar.")
}

impl Sistema<'_> {
    pub(crate) fn exigir_sin_espera(&self) -> ResultadoSpd<()> {
        let e = self.acceso.lim_contrasena.espera();
        if e > 0 {
            return Err(err(
                format!("Demasiados intentos. {}", texto_espera(e)),
                "ESPERA_ACTIVA",
            ));
        }
        Ok(())
    }

    pub(crate) fn fallar_contrasena(&mut self) -> ErrorSpd {
        let s = self.acceso.lim_contrasena.registrar_fallo();
        err(
            format!("Contraseña incorrecta. {}", texto_espera(s)),
            COD_CONTRASENA,
        )
    }

    // ───────────────────────────── primer uso ─────────────────────────────

    pub fn primer_uso(&mut self, datos: &PrimerUso) -> ResultadoSpd<ResultadoPrimerUso> {
        if self.almacen.existe() {
            return Err(err(
                "Ya hay datos creados en esta carpeta.",
                COD_YA_INICIALIZADO,
            ));
        }
        let farmacia = normalizar_farmacia(&datos.farmacia)?;
        let nombre = texto(Some(&datos.titular.nombre));
        let iniciales = texto(Some(&datos.titular.iniciales)).map(|s| s.to_uppercase());
        let (Some(nombre), Some(iniciales)) = (nombre, iniciales) else {
            return Err(err(
                "Faltan el nombre y las iniciales del titular.",
                "TITULAR_INVALIDO",
            ));
        };
        if largo(&iniciales) > 4 {
            return Err(err(
                "Las iniciales pueden tener como máximo 4 letras.",
                "TITULAR_INVALIDO",
            ));
        }
        let pin = validar_pin(&datos.titular.pin)?;
        let sin_contrasena = datos.sin_contrasena == Some(true);
        if sin_contrasena {
            if datos.contrasena.as_deref().is_some_and(|c| !c.is_empty()) {
                return Err(err("Has indicado una contraseña y también empezar sin contraseña: elige una de las dos.", "PRIMER_USO_INVALIDO"));
            }
            if datos.reconoce_riesgo_sin_contrasena != Some(true) {
                return Err(err("Para empezar sin contraseña de arranque tienes que confirmar que has leído el aviso.", "RIESGO_NO_RECONOCIDO"));
            }
            if !self.almacen.acceso_sistema_disponible() {
                return Err(err(
                    format!("No se puede empezar sin contraseña en este equipo: {}. Usa una contraseña.", self.almacen.motivo_sistema_no_disponible()),
                    COD_PROTECTOR,
                ));
            }
        }
        let contrasena = if sin_contrasena {
            None
        } else {
            Some(exigir_contrasena_valida(datos.contrasena.as_deref().unwrap_or(""))?.to_string())
        };
        let val: Vec<MomentoAValidar> = datos
            .momentos
            .iter()
            .enumerate()
            .map(|(i, m)| MomentoAValidar {
                nombre: &m.nombre,
                hora: m.hora.as_deref(),
                orden: (i + 1) as f64,
                activo: None,
            })
            .collect();
        validar_momentos(&val)?;
        let hash = hash_pin(pin, &self.acceso.kdf_pin)?;
        let mut usuario_id = 0i64;
        let clave = self.almacen.crear(contrasena.as_deref(), |bd| {
            escribir_farmacia(bd, &farmacia)?;
            usuario_id = bd
                .run(
                    "INSERT INTO usuario(nombre,iniciales,rol,hash_clave) VALUES (?,?,?,?)",
                    params![nombre, iniciales, "titular", hash],
                )?
                .ultimo_id;
            for (i, m) in datos.momentos.iter().enumerate() {
                bd.run(
                    "INSERT INTO momento_toma(nombre,hora,orden) VALUES (?,?,?)",
                    params![
                        spd_dominio::js::trim_js(&m.nombre),
                        m.hora.clone().filter(|h| !h.is_empty()),
                        (i + 1) as i64
                    ],
                )?;
            }
            Ok(())
        })?;
        *self.sesion = Some(UsuarioPublico {
            id: usuario_id,
            nombre: nombre.clone(),
            iniciales: iniciales.clone(),
            rol: RolUsuario::Titular,
        });
        self.acceso.lim_contrasena.reiniciar();
        let u = Some(usuario_id);
        let this = &*self;
        this.almacen.bd()?.transaccion(|_| {
            this.auditar(
                DatosAuditoria::new("crear", "farmacia")
                    .con_id(1)
                    .con_despues(serde_json::to_value(&farmacia).unwrap_or(Value::Null)),
                u,
            )?;
            this.auditar(
                DatosAuditoria::new("crear", "usuario")
                    .con_id(usuario_id)
                    .con_despues(json!({"nombre": nombre, "iniciales": iniciales, "rol": "titular"})),
                u,
            )?;
            let nombres: Vec<&str> = datos
                .momentos
                .iter()
                .map(|m| spd_dominio::js::trim_js(&m.nombre))
                .collect();
            this.auditar(DatosAuditoria::new("crear", "momentos_toma").con_despues(json!(nombres)), u)?;
            if sin_contrasena {
                this.auditar(
                    DatosAuditoria::new("crear", "acceso")
                        .con_despues(json!({"modo": "sistema"}))
                        .con_motivo("Primer uso SIN contraseña de arranque: clave de datos ligada al usuario de Windows; riesgo reconocido por el titular"),
                    u,
                )?;
            }
            this.auditar(DatosAuditoria::new("login", "usuario").con_id(usuario_id), u)
        })?;
        self.persistir();
        Ok(ResultadoPrimerUso {
            clave_recuperacion: clave.texto.to_string(),
            uri_autenticador: clave.uri.to_string(),
        })
    }

    // ───────────────────────────── abrir ─────────────────────────────

    /// Compara la auditoría con `spd.estado`: si la base es MÁS ANTIGUA que la última vez, avisa y lo audita. Va ANTES de
    /// la entrada de «desbloquear».
    fn comprobar_marcha_atras(&mut self) {
        *self.aviso_seguridad = None;
        let Ok(r) = self.almacen.comprobar_estado() else {
            return;
        };
        let aviso = match r {
            EstadoRollback::Retroceso { guardado: g, actual: a } => Some(if a.contador < g.contador {
                format!("Los datos son MÁS ANTIGUOS que la última vez que se abrió el programa (la auditoría llega a la entrada {} y antes llegaba a la {}). Puede que se haya puesto una copia antigua en su sitio. Si no la has restaurado tú desde Ajustes, avisa al titular y revisa la auditoría.", a.contador, g.contador)
            } else {
                format!("La historia de la auditoría no coincide con la de la última vez que se abrió el programa (entrada {}). Puede que se haya puesto una copia antigua en su sitio. Si no la has restaurado tú desde Ajustes, avisa al titular.", a.contador)
            }),
            EstadoRollback::Manipulado { motivo } => Some(format!("El fichero de estado que acompaña a los datos no es válido ({motivo}). Alguien lo ha modificado o los datos no son los de siempre. Revisa la auditoría.")),
            _ => None,
        };
        *self.aviso_seguridad = aviso.clone();
        if let Some(a) = aviso {
            // Se avisa una vez y queda en la auditoría; si no se puede auditar, el aviso se enseña igual.
            let _ = self.auditar(
                DatosAuditoria::new("alerta_seguridad", "sistema").con_motivo(a),
                None,
            );
            let _ = self.almacen.fijar_estado(true);
        } else {
            let _ = self.almacen.fijar_estado(false);
        }
    }

    /// Sin «pedir usuario al arrancar» (y sin PIN), entra el usuario predeterminado. Sólo al ABRIR los datos.
    fn inicio_automatico(&mut self) -> ResultadoSpd<()> {
        let a = self.leer_ajustes()?;
        if a.pedir_usuario_al_arrancar || a.pedir_pin {
            return Ok(());
        }
        let Some(id) = a.usuario_predeterminado_id else {
            return Ok(());
        };
        let Some(u) = usuario_activo(self.almacen.bd()?, id)? else {
            return Ok(()); // el usuario ya no está: se pide elegir
        };
        *self.sesion = Some(u.clone());
        self.auditar_y_guardar(
            DatosAuditoria::new("login", "usuario")
                .con_id(u.id)
                .con_motivo(
                    "Inicio automático: el titular ha desactivado pedir usuario al arrancar",
                ),
            Some(Some(u.id)),
        )
    }

    fn tras_abrir(&mut self, accion: &str, motivo: Option<&str>) -> ResultadoSpd<Abierto> {
        *self.sesion = None;
        self.comprobar_marcha_atras();
        let mut d = DatosAuditoria::new(accion, "sistema");
        d.motivo = motivo.map(str::to_string);
        self.auditar_y_guardar(d, Some(None))?;
        self.inicio_automatico()?;
        Ok(Abierto {
            estado: self.estado(),
            aviso: None,
        })
    }

    /// Abre unos datos «sin contraseña de arranque» con el almacén de claves del sistema. No cuenta intentos.
    pub fn desbloqueo_sistema(&mut self) -> ResultadoSpd<Abierto> {
        if self.almacen.esta_desbloqueado() {
            return Ok(Abierto {
                estado: self.estado(),
                aviso: None,
            });
        }
        if !self.almacen.existe() {
            return Err(err(
                "Todavía no hay datos: haz el primer uso.",
                COD_NO_INICIALIZADO,
            ));
        }
        if self.almacen.modo_acceso() != Some(Modo::Sistema) {
            return Err(err(
                "Estos datos tienen contraseña de arranque: escríbela para abrirlos.",
                COD_CON_CONTRASENA,
            ));
        }
        self.almacen.desbloquear_con_sistema()?;
        self.tras_abrir(
            "desbloquear",
            Some("Apertura sin contraseña de arranque (usuario de Windows)"),
        )
    }

    pub fn desbloqueo(&mut self, contrasena: &str) -> ResultadoSpd<Abierto> {
        if self.almacen.esta_desbloqueado() {
            return Ok(Abierto {
                estado: self.estado(),
                aviso: None,
            });
        }
        if !self.almacen.existe() {
            return Err(err(
                "Todavía no hay datos: haz el primer uso.",
                COD_NO_INICIALIZADO,
            ));
        }
        if self.almacen.modo_acceso() == Some(Modo::Sistema) {
            return self.desbloqueo_sistema();
        }
        self.exigir_sin_espera()?;
        if let Err(e) = self.almacen.desbloquear(contrasena) {
            if e.codigo == COD_CONTRASENA {
                return Err(self.fallar_contrasena());
            }
            return Err(e);
        }
        self.acceso.lim_contrasena.reiniciar();
        self.tras_abrir("desbloquear", None)
    }

    pub fn recuperacion(&mut self, clave: &str, nueva: Option<&str>) -> ResultadoSpd<Abierto> {
        if self.almacen.esta_desbloqueado() {
            return Err(err(
                "El programa ya está desbloqueado: usa «cambiar contraseña».",
                COD_YA_DESBLOQUEADO,
            ));
        }
        if !self.almacen.existe() {
            return Err(err(
                "Todavía no hay datos: haz el primer uso.",
                COD_NO_INICIALIZADO,
            ));
        }
        // Con contraseña de arranque hace falta una nueva; sin ella es opcional.
        let modo = self.almacen.modo_acceso();
        let con_nueva = nueva.is_some_and(|n| !n.is_empty());
        if modo != Some(Modo::Sistema) || con_nueva {
            exigir_contrasena_valida(nueva.unwrap_or(""))?;
        }
        self.exigir_sin_espera()?;
        let bytes = Zeroizing::new(
            clave_desde_texto(clave).map_err(|m| err(m, "CLAVE_RECUPERACION_INVALIDA"))?,
        );
        let r = self
            .almacen
            .recuperar(&bytes, if con_nueva { nueva } else { None });
        if let Err(e) = r {
            // Con la clave de datos no hay «contraseña incorrecta»: si no abre, la clave no es la de esta base.
            if e.codigo == COD_FICHERO {
                self.acceso.lim_contrasena.registrar_fallo();
                return Err(err("La clave de recuperación no corresponde a estos datos (o el fichero está dañado).", "CLAVE_RECUPERACION_INCORRECTA"));
            }
            return Err(e);
        }
        self.acceso.lim_contrasena.reiniciar();
        self.tras_abrir(
            "recuperar",
            Some(if con_nueva {
                "Contraseña restablecida con la clave de recuperación"
            } else {
                "Acceso restablecido con la clave de recuperación: datos ligados de nuevo al usuario de Windows actual (sin contraseña de arranque)"
            }),
        )
    }

    /// Bloquear. Con contraseña de arranque cierra los datos. SIN ella, bloquear = cerrar la sesión (los datos siguen
    /// abiertos en memoria). `total` (cierre del programa) lo cierra todo siempre.
    pub fn bloqueo(&mut self, motivo: Option<&str>, total: bool) -> ResultadoSpd<EstadoSistema> {
        if !self.almacen.esta_desbloqueado() {
            *self.sesion = None;
            return Ok(self.estado());
        }
        let usuario = self.sesion.as_ref().map(|s| s.id);
        if !total && self.almacen.modo_acceso() == Some(Modo::Sistema) {
            let m = format!(
                "{} (sin contraseña de arranque: se cierra la sesión del usuario)",
                motivo.unwrap_or("manual")
            );
            if self
                .auditar(
                    DatosAuditoria::new("bloquear", "sistema").con_motivo(m),
                    usuario,
                )
                .is_ok()
            {
                self.persistir();
            }
            *self.sesion = None;
            if let Some(e) = self.error_persistir.take() {
                return Err(err(format!("Se ha cerrado la sesión, pero no se pudieron guardar los últimos cambios: {}", e.mensaje), COD_ERROR_GUARDADO));
            }
            return Ok(self.estado());
        }
        let mut d = DatosAuditoria::new("bloquear", "sistema");
        d.motivo = motivo.map(str::to_string);
        let _ = self.auditar(d, usuario); // si no se puede auditar, se bloquea igual
        *self.sesion = None;
        *self.aviso_seguridad = None;
        if let Some(e) = self.almacen.bloquear() {
            return Err(err(format!("El programa se ha bloqueado, pero no se pudieron guardar los últimos cambios: {}", e.mensaje), COD_ERROR_GUARDADO));
        }
        Ok(self.estado())
    }

    // ───────────────────────────── contraseña de arranque ─────────────────────────────

    pub fn cambiar_contrasena(
        &mut self,
        actual: &str,
        nueva: &str,
    ) -> ResultadoSpd<ResultadoPrimerUso> {
        self.bd()?;
        self.exigir_sesion(&[RolUsuario::Titular])?;
        if self.almacen.modo_acceso() == Some(Modo::Sistema) {
            return Err(err(
                "No hay contraseña de arranque que cambiar. Puedes ponerla en Ajustes → Seguridad.",
                COD_SIN_CONTRASENA,
            ));
        }
        exigir_contrasena_valida(nueva)?;
        self.exigir_sin_espera()?;
        let clave = match self.almacen.cambiar_contrasena(actual, nueva) {
            Ok(c) => c,
            Err(e) if e.codigo == COD_CONTRASENA => return Err(self.fallar_contrasena()),
            Err(e) => return Err(e),
        };
        self.acceso.lim_contrasena.reiniciar();
        // La clave de datos ha ROTADO: la clave de recuperación de antes ya no abre el fichero.
        self.auditar_y_guardar(
            DatosAuditoria::new("cambiar_contrasena", "sistema").con_motivo("Contraseña cambiada y clave de datos rotada (clave de recuperación nueva). Las copias anteriores siguen abriéndose con la contraseña de entonces."),
            None,
        )?;
        Ok(ResultadoPrimerUso {
            clave_recuperacion: clave.texto.to_string(),
            uri_autenticador: clave.uri.to_string(),
        })
    }

    pub fn quitar_contrasena_arranque(
        &mut self,
        actual: &str,
        motivo: Option<&str>,
        confirmo: bool,
    ) -> ResultadoSpd<EstadoSistema> {
        self.bd()?;
        let quien = self.exigir_sesion(&[RolUsuario::Titular])?;
        if self.almacen.modo_acceso() == Some(Modo::Sistema) {
            return Err(err(
                "Los datos ya se abren sin contraseña de arranque.",
                COD_YA_SIN_CONTRASENA,
            ));
        }
        if !confirmo {
            return Err(err(
                "Marca la casilla para confirmar que has leído el aviso.",
                "RIESGO_NO_RECONOCIDO",
            ));
        }
        let Some(m) = texto(motivo).filter(|m| largo(m) >= 5) else {
            return Err(err("Quitar la contraseña de arranque exige un motivo escrito (mín. 5 letras): queda en el historial.", "MOTIVO_OBLIGATORIO"));
        };
        if !self.almacen.acceso_sistema_disponible() {
            return Err(err(
                format!(
                    "No se puede quitar la contraseña en este equipo: {}.",
                    self.almacen.motivo_sistema_no_disponible()
                ),
                COD_PROTECTOR,
            ));
        }
        self.exigir_sin_espera()?;
        if !self.almacen.verificar_contrasena(actual)? {
            return Err(self.fallar_contrasena());
        }
        self.acceso.lim_contrasena.reiniciar();
        let copia = self.copia_previa(quien.id, "Antes de quitar la contraseña de arranque")?;
        if let Err(e) = self.almacen.quitar_contrasena(actual) {
            if e.codigo == COD_CONTRASENA {
                return Err(self.fallar_contrasena());
            }
            return Err(e);
        }
        self.acceso.lim_pines.clear();
        self.auditar_y_guardar(
            DatosAuditoria::new("modificar", "acceso")
                .con_antes(json!({"modo": "contrasena"}))
                .con_despues(json!({"modo": "sistema"}))
                .con_motivo(format!("{m}. Ahora los datos se abren con el usuario de Windows, sin contraseña (la clave de recuperación sigue valiendo). Copia previa: {copia}")),
            None,
        )?;
        Ok(self.estado())
    }

    pub fn poner_contrasena_arranque(
        &mut self,
        nueva: &str,
        motivo: Option<&str>,
    ) -> ResultadoSpd<ResultadoPrimerUso> {
        self.bd()?;
        let quien = self.exigir_sesion(&[RolUsuario::Titular])?;
        if self.almacen.modo_acceso() != Some(Modo::Sistema) {
            return Err(err("Los datos ya tienen contraseña de arranque. Para cambiarla usa «Cambiar contraseña».", COD_YA_CON_CONTRASENA));
        }
        let Some(m) = texto(motivo).filter(|m| largo(m) >= 5) else {
            return Err(err("Poner la contraseña de arranque exige un motivo escrito (mín. 5 letras): queda en el historial.", "MOTIVO_OBLIGATORIO"));
        };
        exigir_contrasena_valida(nueva)?;
        let copia = self.copia_previa(quien.id, "Antes de poner contraseña de arranque")?;
        let clave = self.almacen.poner_contrasena(nueva)?;
        self.acceso.lim_contrasena.reiniciar();
        self.auditar_y_guardar(
            DatosAuditoria::new("modificar", "acceso")
                .con_antes(json!({"modo": "sistema"}))
                .con_despues(json!({"modo": "contrasena"}))
                .con_motivo(format!("{m}. Clave de datos rotada (clave de recuperación nueva: la anterior ya no abre el fichero actual). Copia previa: {copia}")),
            None,
        )?;
        Ok(ResultadoPrimerUso {
            clave_recuperacion: clave.texto.to_string(),
            uri_autenticador: clave.uri.to_string(),
        })
    }
}
