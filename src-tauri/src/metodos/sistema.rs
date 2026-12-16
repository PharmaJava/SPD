//! Grupo «Sistema» del contrato: `ApiSistema`: acceso a los datos cifrados, sesión, usuarios, farmacia, ajustes, momentos,
//! auditoría y copias.
//!
//! Cada método tiene UNA entrada en `despachar`; mientras no esté portado responde `NO_IMPLEMENTADO`. Para portar
//! uno, sustituye su `no_implementado()` (ver el ejemplo en `metodos/mod.rs`). Este fichero es sólo de este grupo.

use serde_json::Value;
use spd_servicios::contrato::*;
use spd_servicios::error::ResultadoSpd;
use spd_servicios::sistema::{EstadoAcceso, Sistema};

use super::{arg, arg_opcional, no_implementado, responder};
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
    "obtenerFarmacia",
    "guardarFarmacia",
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
    let _ = estado;
    Err(spd_servicios::error::ErrorSpd::new(
        "Función no disponible en esta versión.",
        "NO_IMPLEMENTADO",
    ))
}

/// `crearCopiaPreActualizacion` del TS: copia «antes de actualizar a vX». `None` si no hay datos que copiar.
pub fn crear_copia_pre_actualizacion(
    estado: &EstadoApp,
    version: &str,
) -> spd_servicios::error::ResultadoSpd<Option<String>> {
    let _ = (estado, version);
    Err(spd_servicios::error::ErrorSpd::new(
        "Función no disponible en esta versión.",
        "NO_IMPLEMENTADO",
    ))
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
        "desbloquearConSistema" => no_implementado(),
        // quitarContrasenaArranque(contrasenaActual: string, motivo: string, confirmo: boolean) → EstadoSistema
        "quitarContrasenaArranque" => no_implementado(),
        // ponerContrasenaArranque(nueva: string, motivo: string) → ResultadoPrimerUso
        "ponerContrasenaArranque" => no_implementado(),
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
        "cambiarContrasena" => no_implementado(),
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
        // obtenerFarmacia() → DatosFarmacia
        "obtenerFarmacia" => responder(|| con_sistema(estado, |s| s.obtener_farmacia())),
        // guardarFarmacia(d: DatosFarmacia) → DatosFarmacia
        "guardarFarmacia" => responder(|| {
            let d: DatosFarmacia = arg(args, 0)?;
            con_sistema(estado, |s| s.guardar_farmacia(&d))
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
        "estadoCopias" => no_implementado(),
        // crearCopia(carpeta?: string) → { ruta: string }
        "crearCopia" => no_implementado(),
        // desbloquearConCopia(contrasena: string) → EstadoSistema & { aviso: string }
        "desbloquearConCopia" => no_implementado(),
        // listarCopias() → CopiaDto[]
        "listarCopias" => no_implementado(),
        // restaurarCopia(nombre: string, contrasena: string, contrasenaCopia?: string) → ResultadoRestauracion
        "restaurarCopia" => no_implementado(),
        _ => return None,
    })
}
