//! Copias de seguridad del grupo sistema: `estadoCopias`, `crearCopia`, `listarCopias`, `restaurarCopia` y las dos copias
//! que se hacen sin la interfaz (automática diaria y «antes de actualizar»).
//!
//! La carpeta SIEMPRE sale de los ajustes (o, para las de seguridad, de la del programa), nunca de lo que mande la interfaz.

use std::path::{Path, PathBuf};

use super::{err, Sistema};
use crate::bd::version_esquema;
use crate::contexto::DatosAuditoria;
use crate::contrato::{
    CopiaDto, EstadoCopias, OrigenCopia, ResultadoRestauracion, RolUsuario, RutaDto,
};
use crate::copias::*;
use crate::error::*;
use crate::llave::Modo;

fn nombre_de(ruta: &Path) -> String {
    ruta.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// `describirCopia`.
pub fn describir_copia(c: &CopiaInfo, carpeta: &Path) -> CopiaDto {
    let tamano = std::fs::metadata(carpeta.join(&c.nombre))
        .map(|m| m.len() as i64)
        .unwrap_or(0);
    let esquema = c.meta.as_ref().and_then(|m| m.esquema);
    let tope = version_esquema();
    let aviso = if tamano == 0 {
        Some("La copia está vacía: no se puede restaurar.".to_string())
    } else {
        esquema.filter(|e| *e > tope).map(|e| {
            format!("Es de una versión más nueva del programa (esquema {e}; este programa llega al {tope}). Actualiza SPD para restaurarla.")
        })
    };
    let no_vacio = |s: &str| (!s.is_empty()).then(|| s.to_string());
    CopiaDto {
        nombre: c.nombre.clone(),
        fecha: crate::contexto::iso_js(c.fecha),
        tamano,
        origen: c
            .meta
            .as_ref()
            .map(|m| m.origen)
            .unwrap_or(OrigenCopia::Desconocido),
        motivo: c.meta.as_ref().and_then(|m| no_vacio(&m.motivo)),
        version_app: c.meta.as_ref().and_then(|m| no_vacio(&m.version_app)),
        esquema,
        restaurable: aviso.is_none(),
        aviso_restauracion: aviso,
    }
}

/// `crearCopiaPreActualizacion`: `^\d+\.\d+\.\d+[0-9A-Za-z.-]*$`.
fn version_valida(v: &str) -> bool {
    let mut resto = v;
    for i in 0..3 {
        let n = resto.bytes().take_while(u8::is_ascii_digit).count();
        if n == 0 {
            return false;
        }
        resto = &resto[n..];
        if i < 2 {
            let Some(r) = resto.strip_prefix('.') else {
                return false;
            };
            resto = r;
        }
    }
    resto
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'-')
}

impl Sistema<'_> {
    fn carpeta_ajustes(&self) -> Option<String> {
        if !self.almacen.esta_desbloqueado() {
            return None;
        }
        self.leer_ajustes().ok().and_then(|a| a.carpeta_copias)
    }

    /// La de los ajustes y, si no hay, la del programa.
    fn carpeta_de_copias(&self) -> Option<PathBuf> {
        self.carpeta_ajustes()
            .map(PathBuf::from)
            .or_else(|| self.carpeta_copias_por_defecto.clone())
    }

    fn carpetas_de_copias(&self) -> Vec<PathBuf> {
        let mut v: Vec<PathBuf> = Vec::new();
        for c in [
            self.carpeta_ajustes().map(PathBuf::from),
            self.carpeta_copias_por_defecto.clone(),
        ]
        .into_iter()
        .flatten()
        {
            if !v.contains(&c) {
                v.push(c);
            }
        }
        v
    }

    /// `hacerCopia`. `seguridad`: puede usar la carpeta del programa.
    pub fn hacer_copia(
        &mut self,
        usuario: Option<i64>,
        origen: OrigenCopia,
        motivo: &str,
        seguridad: bool,
        proteger_tambien: &[String],
    ) -> ResultadoSpd<RutaDto> {
        let esquema = self.bd()?.version()?;
        let destino = if seguridad {
            self.carpeta_de_copias()
        } else {
            self.leer_ajustes()?.carpeta_copias.map(PathBuf::from)
        };
        let Some(destino) = destino else {
            return Err(err(
                "No hay carpeta de copias configurada: elige una en Ajustes.",
                "SIN_CARPETA_COPIAS",
            ));
        };
        self.auditar(
            DatosAuditoria::new("exportar", "copia").con_motivo(motivo),
            usuario,
        )?;
        self.persistir();
        let contenido = componer_copia(&self.almacen.instantanea()?);
        let meta = MetaCopia {
            origen,
            motivo: motivo.to_string(),
            version_app: self.version.to_string(),
            esquema: Some(esquema),
        };
        let ruta = crear_copia_fichero(
            &contenido,
            &destino,
            self.ahora,
            Some(&meta),
            proteger_tambien,
        )?;
        Ok(RutaDto {
            ruta: ruta.display().to_string(),
        })
    }

    /// Copia obligatoria antes de cambiar cómo se abren los datos. Devuelve el nombre.
    pub fn copia_previa(&mut self, usuario: i64, motivo: &str) -> ResultadoSpd<String> {
        match self.hacer_copia(Some(usuario), OrigenCopia::AntesCambioAcceso, motivo, true, &[]) {
            Ok(r) => Ok(nombre_de(Path::new(&r.ruta))),
            Err(e) if e.codigo == "SIN_CARPETA_COPIAS" => Err(err("Antes de cambiar cómo se abren los datos se hace una copia de seguridad, y no hay carpeta de copias configurada. Elígela en Ajustes → Copias de seguridad.", "SIN_CARPETA_COPIAS")),
            Err(e) => Err(e),
        }
    }

    pub fn estado_copias(&self) -> ResultadoSpd<EstadoCopias> {
        let a = self.leer_ajustes()?;
        Ok(estado_de_copias(a.carpeta_copias.as_deref(), self.ahora))
    }

    pub fn listar_copias(&self) -> ResultadoSpd<Vec<CopiaDto>> {
        self.bd()?;
        self.exigir_sesion(&[RolUsuario::Titular, RolUsuario::Farmaceutico])?;
        let mut todas: Vec<CopiaDto> = Vec::new();
        for c in self.carpetas_de_copias() {
            for x in listar_copias(&c, Some(self.ahora)) {
                let d = describir_copia(&x, &c);
                // La misma copia en las dos carpetas sale una vez. Con el mismo nombre pero distinta, salen las dos.
                let igual = |y: &CopiaDto| {
                    (&y.nombre, y.tamano, &y.motivo, y.origen)
                        == (&d.nombre, d.tamano, &d.motivo, d.origen)
                };
                if !todas.iter().any(igual) {
                    todas.push(d);
                }
            }
        }
        todas.sort_by(|a, b| b.fecha.cmp(&a.fecha));
        Ok(todas)
    }

    /// `crearCopia`: la carpeta que mande la interfaz se IGNORA.
    pub fn crear_copia(&mut self) -> ResultadoSpd<RutaDto> {
        self.bd()?;
        let quien = self.exigir_sesion(&[RolUsuario::Titular, RolUsuario::Farmaceutico])?;
        self.hacer_copia(
            Some(quien.id),
            OrigenCopia::Manual,
            "Copia de seguridad manual",
            false,
            &[],
        )
    }

    /// Copia diaria automática: no pide sesión.
    pub fn crear_copia_automatica(&mut self) -> ResultadoSpd<RutaDto> {
        self.hacer_copia(
            None,
            OrigenCopia::Automatica,
            "Copia automática diaria",
            false,
            &[],
        )
    }

    /// Copia antes de instalar una versión nueva. Funciona bloqueado (copia el fichero cifrado). `None` = aún no hay datos.
    pub fn crear_copia_pre_actualizacion(
        &mut self,
        version: &str,
    ) -> ResultadoSpd<Option<RutaDto>> {
        if !version_valida(version) {
            return Err(err("Versión no válida.", "VERSION_INVALIDA"));
        }
        let motivo = format!("Antes de actualizar a v{version}");
        if !self.almacen.existe() {
            return Ok(None);
        }
        if self.almacen.esta_desbloqueado() {
            let u = self.sesion.as_ref().map(|s| s.id);
            return self
                .hacer_copia(u, OrigenCopia::AntesActualizar, &motivo, true, &[])
                .map(Some);
        }
        let Some(destino) = self.carpeta_copias_por_defecto.clone() else {
            return Err(err(
                "No hay carpeta donde guardar la copia previa.",
                "SIN_CARPETA_COPIAS",
            ));
        };
        let meta = MetaCopia {
            origen: OrigenCopia::AntesActualizar,
            motivo,
            version_app: self.version.to_string(),
            esquema: None,
        };
        let contenido = componer_copia(&self.almacen.instantanea()?);
        let ruta = crear_copia_fichero(&contenido, &destino, self.ahora, Some(&meta), &[])?;
        Ok(Some(RutaDto {
            ruta: ruta.display().to_string(),
        }))
    }

    pub fn restaurar_copia(
        &mut self,
        nombre: &str,
        contrasena: &str,
        contrasena_copia: Option<&str>,
    ) -> ResultadoSpd<ResultadoRestauracion> {
        self.bd()?;
        let quien = self.exigir_sesion(&[RolUsuario::Titular])?;
        self.exigir_sin_espera()?;
        let sistema = self.almacen.modo_acceso() == Some(Modo::Sistema);
        // Con contraseña de arranque se confirma con ella; sin ella basta ser titular (y escribir RESTAURAR en la interfaz).
        if !sistema {
            if !self.almacen.verificar_contrasena(contrasena)? {
                return Err(self.fallar_contrasena());
            }
            self.acceso.lim_contrasena.reiniciar();
        }
        // La copia sale de NUESTRAS carpetas por su nombre (patrón exacto): nunca una ruta recibida de la interfaz.
        let mut hallada: Option<(PathBuf, PathBuf)> = None;
        for c in self.carpetas_de_copias() {
            if let Ok(r) = ruta_de_copia(&c, nombre) {
                hallada = Some((r, c));
                break;
            }
        }
        let Some((ruta, carpeta)) = hallada else {
            return Err(err(
                "Esa copia no existe en la carpeta de copias.",
                "COPIA_NO_ENCONTRADA",
            ));
        };
        let meta = listar_copias(&carpeta, None)
            .into_iter()
            .find(|x| x.nombre == nombre)
            .and_then(|x| x.meta);
        let info = describir_copia(
            &CopiaInfo {
                nombre: nombre.to_string(),
                fecha: chrono::DateTime::UNIX_EPOCH,
                meta,
            },
            &carpeta,
        );
        if !info.restaurable {
            let codigo = if info.tamano == 0 {
                "COPIA_VACIA"
            } else {
                "COPIA_MAS_NUEVA"
            };
            return Err(err(info.aviso_restauracion.unwrap_or_default(), codigo));
        }
        let contenido = leer_copia(&leer_fichero_copia(&ruta)?)?;
        let pass = contrasena_copia.unwrap_or(if sistema { "" } else { contrasena });
        // Fase 1: abrir y comprobar la copia aparte. Si algo falla, no se ha tocado nada.
        let r = match self.almacen.preparar_restauracion(&contenido, pass) {
            Ok(r) => r,
            Err(e) if e.codigo == COD_CLAVE_SISTEMA || e.codigo == "COPIA_SISTEMA_AJENA" => {
                return Err(err("Esa copia se hizo sin contraseña de arranque y está ligada al usuario de Windows (y al equipo) que la creó: aquí no se puede abrir con el sistema. Escribe su clave de recuperación (la de entonces).", "COPIA_SISTEMA_AJENA"))
            }
            Err(e) if e.codigo == COD_CONTRASENA => {
                return Err(err(
                    if contrasena_copia.is_some_and(|c| !c.is_empty()) {
                        "Ni la contraseña ni la clave de recuperación indicadas abren esa copia."
                    } else {
                        "La copia está protegida con otra contraseña (¿es de antes de cambiarla?). Indica la contraseña que tenía entonces (o su clave de recuperación)."
                    },
                    "CONTRASENA_COPIA",
                ))
            }
            Err(e) if e.codigo == COD_VERSION_BASE => return Err(err(e.mensaje, "COPIA_MAS_NUEVA")),
            Err(e) => return Err(e),
        };
        let cuenta = |bd: &crate::bd::Bd| -> ResultadoSpd<i64> {
            Ok(bd.query_row("SELECT count(*) FROM auditoria", [], |f| f.get(0))?)
        };
        let perdidas = (cuenta(self.almacen.bd()?)? - cuenta(r.bd()?)?).max(0);
        // Fase 2: copia del estado actual (para poder deshacer) y sustitución.
        let previa = self.hacer_copia(
            Some(quien.id),
            OrigenCopia::AntesRestaurar,
            &format!("Antes de restaurar la copia {nombre}"),
            true,
            &[nombre.to_string()],
        )?;
        let previa = nombre_de(Path::new(&previa.ruta));
        let distinta = r.clave_distinta;
        self.almacen.aplicar_restauracion(r)?;
        *self.sesion = None;
        self.acceso.lim_pines.clear();
        self.auditar_y_guardar(
            DatosAuditoria::new("restaurar", "copia").con_motivo(format!(
                "Restaurada la copia {nombre}; estado anterior guardado en {previa}; {perdidas} entradas de auditoría posteriores a la copia quedan sólo en la copia previa{}",
                if distinta { "; la copia tenía otra clave de datos (anterior a un cambio de contraseña) y se ha recifrado con la actual" } else { "" }
            )),
            Some(None),
        )?;
        // Restauración legítima: la auditoría vuelve atrás A PROPÓSITO y queda registrada.
        let _ = self.almacen.fijar_estado(true);
        Ok(ResultadoRestauracion {
            copia_previa: previa.clone(),
            entradas_auditoria_perdidas: perdidas,
            aviso: format!(
                "Copia restaurada. Se ha perdido lo hecho después de ella{}. Para deshacerlo, restaura «{previa}». Vuelve a iniciar sesión con tu PIN.",
                if perdidas > 0 { format!(" ({perdidas} entradas de auditoría)") } else { String::new() }
            ),
        })
    }
}
