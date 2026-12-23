//! Grupo «Sistema» del contrato: `ApiSistema`: acceso a los datos cifrados, sesión, usuarios, farmacia, ajustes, momentos,
//! auditoría y copias.
//!
//! Cada método tiene UNA entrada en `despachar`; mientras no esté portado responde `NO_IMPLEMENTADO`. Para portar
//! uno, sustituye su `no_implementado()` (ver el ejemplo en `metodos/mod.rs`). Este fichero es sólo de este grupo.

use serde_json::Value;
use spd_servicios::contrato::*;
use spd_servicios::error::ResultadoSpd;
use spd_servicios::sistema::{EstadoAcceso, Sistema};

use super::{arg, arg_opcional, responder};
use crate::estado::{EstadoApp, Nucleo};

/// Métodos del grupo, en el orden de `src/servicios/metodos.ts`.
pub const METODOS: &[&str] = &[
    "estado",
    "primerUso",
    "desbloquear",
    "desbloquearConSistema",
    "quitarContrasenaArranque",
    "ponerContrasenaArranque",
    "recuperar",
    "bloquear",
    "cambiarContrasena",
    "listarUsuarios",
    "iniciarSesion",
    "cerrarSesion",
    "crearUsuario",
    "listarUsuariosGestion",
    "desactivarUsuario",
    "reactivarUsuario",
    "cambiarRolUsuario",
    "restablecerPin",
    "cambiarMiPin",
    "obtenerFarmacia",
    "guardarFarmacia",
    "obtenerLogoFarmacia",
    "guardarLogoFarmacia",
    "obtenerAjustes",
    "guardarAjustes",
    "listarMomentos",
    "guardarMomentos",
    "listarAuditoria",
    "verificarAuditoria",
    "estadoCopias",
    "crearCopia",
    "desbloquearConCopia",
    "listarCopias",
    "restaurarCopia",
];

/// Estado propio del grupo. El almacén, la sesión y el aviso de seguridad viven en `Nucleo` (estado.rs);
/// aquí lo propio del grupo: limitadores de intentos (contraseña, PIN por usuario)…
#[derive(Default)]
pub struct EstadoGrupo {
    pub acceso: EstadoAcceso,
}

/// Ejecuta `f` con la vista del sistema sobre el núcleo (cerrojo cogido).
pub fn con_sistema<T>(
    estado: &EstadoApp,
    f: impl FnOnce(&mut Sistema) -> ResultadoSpd<T>,
) -> ResultadoSpd<T> {
    let mut n = estado.nucleo();
    let ahora = n.ahora();
    let Nucleo {
        almacen,
        sesion,
        aviso_seguridad,
        error_persistir,
        sistema,
        ..
    } = &mut *n;
    let mut s = Sistema::new(
        almacen,
        sesion,
        aviso_seguridad,
        error_persistir,
        &mut sistema.acceso,
        ahora,
        &estado.version,
        &estado.ruta_datos,
    );
    f(&mut s)
}

/// `identificarValidador` del contexto real (lo usa `ContextoApp`): con PIN es la sesión; sin PIN, el usuario
/// elegido (`validadorId`). Sólo lee: no hace falta la vista mutable.
pub fn identificar_validador(
    nucleo: &Nucleo,
    validador_id: Option<f64>,
) -> Option<ResultadoSpd<spd_servicios::contexto::Validador>> {
    use spd_servicios::contexto::Validador;
    use spd_servicios::error::ErrorSpd;
    let r = (|| -> ResultadoSpd<Validador> {
        let Some(s) = nucleo.sesion.clone() else {
            return Err(ErrorSpd::new(
                "Inicia sesión con tu PIN para hacer esto.",
                "SIN_SESION",
            ));
        };
        if !nucleo.almacen.esta_desbloqueado() {
            return Err(ErrorSpd::new(
                spd_servicios::sistema::MSG_BLOQUEADO,
                "BLOQUEADO",
            ));
        }
        let bd = nucleo.almacen.bd()?;
        spd_servicios::sistema::usuarios::identificar_validador_en(bd, s, validador_id)
    })();
    Some(r)
}

/// Puntos de enganche que usa el grupo externo (actualizador, bloqueo por inactividad y copias programadas).
/// Firmas FIJAS: el grupo sistema las implementa; el externo sólo las llama. Hasta portarse, NO_IMPLEMENTADO.
///
/// `bloquearPorInactividad` del TS: bloquea la pantalla (cierra la sesión y, con contraseña de arranque, los datos).
pub fn bloquear_por_inactividad(
    estado: &EstadoApp,
) -> spd_servicios::error::ResultadoSpd<spd_servicios::contrato::EstadoSistema> {
    con_sistema(estado, |s| s.bloqueo(Some("inactividad"), false))
}

/// `crearCopiaAutomatica` del TS: copia programada en la carpeta de copias. Devuelve la ruta.
pub fn crear_copia_automatica(estado: &EstadoApp) -> spd_servicios::error::ResultadoSpd<String> {
    con_sistema(estado, |s| s.crear_copia_automatica().map(|r| r.ruta))
}

/// `crearCopiaPreActualizacion` del TS: copia «antes de actualizar a vX». `None` si no hay datos que copiar.
pub fn crear_copia_pre_actualizacion(
    estado: &EstadoApp,
    version: &str,
) -> spd_servicios::error::ResultadoSpd<Option<String>> {
    con_sistema(estado, |s| {
        s.crear_copia_pre_actualizacion(version)
            .map(|r| r.map(|r| r.ruta))
    })
}

/// Atiende `metodo` si es de este grupo (`None` si no lo es).
pub fn despachar(estado: &EstadoApp, metodo: &str, args: &[Value]) -> Option<Value> {
    Some(match metodo {
        // estado() → EstadoSistema
        "estado" => responder(|| con_sistema(estado, |s| Ok(s.estado()))),
        // primerUso(datos: PrimerUso) → ResultadoPrimerUso
        "primerUso" => responder(|| {
            let d: PrimerUso = arg(args, 0)?;
            con_sistema(estado, |s| s.primer_uso(&d))
        }),
        // desbloquear(contrasena: string) → EstadoSistema
        "desbloquear" => responder(|| {
            let c: String = arg_opcional(args, 0)?.unwrap_or_default();
            con_sistema(estado, |s| s.desbloqueo(&c).map(|r| r.estado))
        }),
        // desbloquearConSistema() → EstadoSistema
        "desbloquearConSistema" => {
            responder(|| con_sistema(estado, |s| s.desbloqueo_sistema().map(|r| r.estado)))
        }
        // quitarContrasenaArranque(contrasenaActual: string, motivo: string, confirmo: boolean) → EstadoSistema
        "quitarContrasenaArranque" => responder(|| {
            let c: String = arg_opcional(args, 0)?.unwrap_or_default();
            let m: Option<String> = arg_opcional(args, 1)?;
            let confirmo: Option<bool> = arg_opcional(args, 2)?;
            con_sistema(estado, |s| {
                s.quitar_contrasena_arranque(&c, m.as_deref(), confirmo == Some(true))
            })
        }),
        // ponerContrasenaArranque(nueva: string, motivo: string) → ResultadoPrimerUso
        "ponerContrasenaArranque" => responder(|| {
            let n: String = arg_opcional(args, 0)?.unwrap_or_default();
            let m: Option<String> = arg_opcional(args, 1)?;
            con_sistema(estado, |s| s.poner_contrasena_arranque(&n, m.as_deref()))
        }),
        // recuperar(claveRecuperacion: string, nuevaContrasena?: string) → EstadoSistema
        "recuperar" => responder(|| {
            let c: String = arg_opcional(args, 0)?.unwrap_or_default();
            let n: Option<String> = arg_opcional(args, 1)?;
            con_sistema(estado, |s| {
                s.recuperacion(&c, n.as_deref()).map(|r| r.estado)
            })
        }),
        // bloquear() → EstadoSistema
        "bloquear" => responder(|| con_sistema(estado, |s| s.bloqueo(None, false))),
        // cambiarContrasena(actual: string, nueva: string) → ResultadoPrimerUso
        "cambiarContrasena" => responder(|| {
            let a: String = arg_opcional(args, 0)?.unwrap_or_default();
            let n: String = arg_opcional(args, 1)?.unwrap_or_default();
            con_sistema(estado, |s| s.cambiar_contrasena(&a, &n))
        }),
        // listarUsuarios() → UsuarioPublico[]
        "listarUsuarios" => responder(|| con_sistema(estado, |s| s.listar_usuarios())),
        // iniciarSesion(usuarioId: number, pin?: string) → UsuarioPublico
        "iniciarSesion" => responder(|| {
            let id: f64 = arg(args, 0)?;
            let pin: Option<String> = arg_opcional(args, 1)?;
            con_sistema(estado, |s| s.iniciar_sesion(id, pin.as_deref()))
        }),
        // cerrarSesion() → null
        "cerrarSesion" => {
            responder(|| con_sistema(estado, |s| s.cerrar_sesion().map(|_| Value::Null)))
        }
        // crearUsuario(u: { nombre: string; iniciales: string; rol: RolUsuario; numColegiado?: string; pin: string }) → UsuarioPublico & { avisos?: string[] }
        "crearUsuario" => responder(|| {
            let u: NuevoUsuario = arg(args, 0)?;
            con_sistema(estado, |s| s.crear_usuario(&u))
        }),
        // listarUsuariosGestion() → UsuarioGestion[]
        "listarUsuariosGestion" => {
            responder(|| con_sistema(estado, |s| s.listar_usuarios_gestion()))
        }
        // desactivarUsuario(id: number, motivo: string) → UsuarioGestionado
        "desactivarUsuario" => responder(|| {
            let id: f64 = arg(args, 0)?;
            let motivo: Option<String> = arg_opcional(args, 1)?;
            con_sistema(estado, |s| s.desactivar_usuario(id, motivo.as_deref()))
        }),
        // reactivarUsuario(id: number, motivo: string) → UsuarioGestionado
        "reactivarUsuario" => responder(|| {
            let id: f64 = arg(args, 0)?;
            let motivo: Option<String> = arg_opcional(args, 1)?;
            con_sistema(estado, |s| s.reactivar_usuario(id, motivo.as_deref()))
        }),
        // cambiarRolUsuario(id: number, rol: RolUsuario, motivo: string) → UsuarioGestionado
        "cambiarRolUsuario" => responder(|| {
            let id: f64 = arg(args, 0)?;
            let rol: RolUsuario = arg(args, 1)?;
            let motivo: Option<String> = arg_opcional(args, 2)?;
            con_sistema(estado, |s| {
                s.cambiar_rol_usuario(id, rol, motivo.as_deref())
            })
        }),
        // restablecerPin(id: number, pin: string, motivo: string) → UsuarioGestionado
        "restablecerPin" => responder(|| {
            let id: f64 = arg(args, 0)?;
            let pin: String = arg(args, 1)?;
            let motivo: Option<String> = arg_opcional(args, 2)?;
            con_sistema(estado, |s| s.restablecer_pin(id, &pin, motivo.as_deref()))
        }),
        // cambiarMiPin(actual: string, nuevo: string) → void
        "cambiarMiPin" => responder(|| {
            let actual: String = arg(args, 0)?;
            let nuevo: String = arg(args, 1)?;
            con_sistema(estado, |s| s.cambiar_mi_pin(&actual, &nuevo))
        }),
        // obtenerFarmacia() → DatosFarmacia
        "obtenerFarmacia" => responder(|| con_sistema(estado, |s| s.obtener_farmacia())),
        // guardarFarmacia(d: DatosFarmacia) → DatosFarmacia
        "guardarFarmacia" => responder(|| {
            let d: DatosFarmacia = arg(args, 0)?;
            con_sistema(estado, |s| s.guardar_farmacia(&d))
        }),
        // obtenerLogoFarmacia() → string | null (data URL)
        "obtenerLogoFarmacia" => responder(|| con_sistema(estado, |s| s.obtener_logo_farmacia())),
        // guardarLogoFarmacia(dataUrl: string | null) → string | null
        "guardarLogoFarmacia" => responder(|| {
            let d: Option<String> = arg_opcional(args, 0)?;
            con_sistema(estado, |s| s.guardar_logo_farmacia(d.as_deref()))
        }),
        // obtenerAjustes() → Ajustes
        "obtenerAjustes" => responder(|| con_sistema(estado, |s| s.leer_ajustes())),
        // guardarAjustes(a: Partial<Ajustes> & { motivo?: string }) → Ajustes
        "guardarAjustes" => responder(|| {
            let a: AjustesParciales = arg(args, 0)?;
            con_sistema(estado, |s| s.guardar_ajustes(&a))
        }),
        // listarMomentos() → MomentoTomaDto[]
        "listarMomentos" => responder(|| con_sistema(estado, |s| s.listar_momentos())),
        // guardarMomentos(m: { id?: number; nombre: string; hora?: string; orden: number; activo?: boolean }[]) → MomentoTomaDto[]
        "guardarMomentos" => responder(|| {
            let m: Vec<MomentoEntrada> = arg(args, 0)?;
            con_sistema(estado, |s| s.guardar_momentos(&m))
        }),
        // listarAuditoria(filtro: { entidad?: string; entidadId?: string; limite?: number }) → EntradaAuditoriaDto[]
        "listarAuditoria" => responder(|| {
            let f: FiltroAuditoria = arg_opcional(args, 0)?.unwrap_or_default();
            con_sistema(estado, |s| s.listar_auditoria(&f))
        }),
        // verificarAuditoria() → { ok: boolean; entradas: number; primerError?: string }
        "verificarAuditoria" => responder(|| con_sistema(estado, |s| s.verificar_auditoria())),
        // estadoCopias() → EstadoCopias
        "estadoCopias" => responder(|| con_sistema(estado, |s| s.estado_copias())),
        // crearCopia(carpeta?: string) → { ruta: string }
        "crearCopia" => responder(|| con_sistema(estado, |s| s.crear_copia())),
        // desbloquearConCopia(contrasena: string) → EstadoSistema & { aviso: string }
        "desbloquearConCopia" => responder(|| {
            // Sin `spd.datos.bak` en el diseño nuevo: abre los datos actuales y no hay aviso de copia usada.
            let c: String = arg_opcional(args, 0)?.unwrap_or_default();
            con_sistema(estado, |s| {
                s.desbloqueo(&c).map(|r| EstadoSistemaConAviso {
                    estado: r.estado,
                    aviso: r.aviso.unwrap_or_default(),
                })
            })
        }),
        // listarCopias() → CopiaDto[]
        "listarCopias" => responder(|| con_sistema(estado, |s| s.listar_copias())),
        // restaurarCopia(nombre: string, contrasena: string, contrasenaCopia?: string) → ResultadoRestauracion
        "restaurarCopia" => responder(|| {
            let n: String = arg_opcional(args, 0)?.unwrap_or_default();
            let c: String = arg_opcional(args, 1)?.unwrap_or_default();
            let cc: Option<String> = arg_opcional(args, 2)?;
            con_sistema(estado, |s| s.restaurar_copia(&n, &c, cc.as_deref()))
        }),
        _ => return None,
    })
}
