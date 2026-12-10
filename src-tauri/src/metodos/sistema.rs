//! Grupo «Sistema» del contrato: `ApiSistema`: acceso a los datos cifrados, sesión, usuarios, farmacia, ajustes, momentos,
//! auditoría y copias.
//!
//! Cada método tiene UNA entrada en `despachar`; mientras no esté portado responde `NO_IMPLEMENTADO`. Para portar
//! uno, sustituye su `no_implementado()` (ver el ejemplo en `metodos/mod.rs`). Este fichero es sólo de este grupo.

use serde_json::Value;

use super::no_implementado;
use crate::estado::EstadoApp;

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
pub struct EstadoGrupo {}

/// `identificarValidador` del contexto real (lo usa `ContextoApp`): con PIN es la sesión; sin PIN, el usuario
/// elegido (`validadorId`). `None` = aún no portado (vale la sesión). TODO sistema.
pub fn identificar_validador(
    _nucleo: &crate::estado::Nucleo,
    _validador_id: Option<f64>,
) -> Option<spd_servicios::error::ResultadoSpd<spd_servicios::contexto::Validador>> {
    None
}

/// Puntos de enganche que usa el grupo externo (actualizador, bloqueo por inactividad y copias programadas).
/// Firmas FIJAS: el grupo sistema las implementa; el externo sólo las llama. Hasta portarse, NO_IMPLEMENTADO.
///
/// `bloquearPorInactividad` del TS: bloquea la pantalla (cierra la sesión y, con contraseña de arranque, los datos).
pub fn bloquear_por_inactividad(
    estado: &EstadoApp,
) -> spd_servicios::error::ResultadoSpd<spd_servicios::contrato::EstadoSistema> {
    let _ = estado;
    Err(spd_servicios::error::ErrorSpd::new(
        "Función no disponible en esta versión.",
        "NO_IMPLEMENTADO",
    ))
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
    let _ = (estado, args);
    Some(match metodo {
        // estado() → EstadoSistema
        "estado" => no_implementado(),
        // primerUso(datos: PrimerUso) → ResultadoPrimerUso
        "primerUso" => no_implementado(),
        // desbloquear(contrasena: string) → EstadoSistema
        "desbloquear" => no_implementado(),
        // desbloquearConSistema() → EstadoSistema
        "desbloquearConSistema" => no_implementado(),
        // quitarContrasenaArranque(contrasenaActual: string, motivo: string, confirmo: boolean) → EstadoSistema
        "quitarContrasenaArranque" => no_implementado(),
        // ponerContrasenaArranque(nueva: string, motivo: string) → ResultadoPrimerUso
        "ponerContrasenaArranque" => no_implementado(),
        // recuperar(claveRecuperacion: string, nuevaContrasena?: string) → EstadoSistema
        "recuperar" => no_implementado(),
        // bloquear() → EstadoSistema
        "bloquear" => no_implementado(),
        // cambiarContrasena(actual: string, nueva: string) → ResultadoPrimerUso
        "cambiarContrasena" => no_implementado(),
        // listarUsuarios() → UsuarioPublico[]
        "listarUsuarios" => no_implementado(),
        // iniciarSesion(usuarioId: number, pin?: string) → UsuarioPublico
        "iniciarSesion" => no_implementado(),
        // cerrarSesion() → null
        "cerrarSesion" => no_implementado(),
        // crearUsuario(u: { nombre: string; iniciales: string; rol: RolUsuario; numColegiado?: string; pin: string }) → UsuarioPublico & { avisos?: string[] }
        "crearUsuario" => no_implementado(),
        // obtenerFarmacia() → DatosFarmacia
        "obtenerFarmacia" => no_implementado(),
        // guardarFarmacia(d: DatosFarmacia) → DatosFarmacia
        "guardarFarmacia" => no_implementado(),
        // obtenerAjustes() → Ajustes
        "obtenerAjustes" => no_implementado(),
        // guardarAjustes(a: Partial<Ajustes> & { motivo?: string }) → Ajustes
        "guardarAjustes" => no_implementado(),
        // listarMomentos() → MomentoTomaDto[]
        "listarMomentos" => no_implementado(),
        // guardarMomentos(m: { id?: number; nombre: string; hora?: string; orden: number; activo?: boolean }[]) → MomentoTomaDto[]
        "guardarMomentos" => no_implementado(),
        // listarAuditoria(filtro: { entidad?: string; entidadId?: string; limite?: number }) → EntradaAuditoriaDto[]
        "listarAuditoria" => no_implementado(),
        // verificarAuditoria() → { ok: boolean; entradas: number; primerError?: string }
        "verificarAuditoria" => no_implementado(),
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
