//! Grupo «Externo», parte «red»: CIMA, códigos QR/DataMatrix y actualizador. Sólo los métodos de esta parte; el resto
//! los atiende el otro submódulo. Port de `consultarCima` y `codigoSvg` del antiguo `src/principal/externo.ts` y de los cuatro
//! métodos del actualizador que `main.ts` añadía a `externoCompleto`.
//!
//! - `codigoSvg` no necesita nada: responde siempre.
//! - `consultarCima` usa el cliente HTTP de [`EstadoRed::http`]; sin él responde `disponible: false` («Este equipo no
//!   puede consultar CIMA.»), como el TS sin `fetch`. Un error inesperado (en Rust, un pánico) también da
//!   `disponible: false` con «No se pudo consultar CIMA: …», como el `catch` de `externo.ts`. El CN mal escrito sigue
//!   siendo el fallo `CN_NO_VALIDO`, igual que en el TS (allí no se lanzaba: se devolvía).
//! - Los cuatro del actualizador usan [`EstadoRed::actualizador`] (el adaptador real lo pone `lib.rs`); sin él,
//!   `NO_IMPLEMENTADO`, como el escritorio sin plataforma.
//!
//! Se clona lo necesario y se SUELTA el cerrojo `externa` antes de ir a la red: un diálogo abierto o una descarga de
//! minutos no deben dejar parado el grupo ni, mucho menos, la base (que está en el cerrojo `nucleo`, que aquí no se
//! toca salvo para la copia previa, que lo toma y lo suelta ella misma).

use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::atomic::AtomicBool;
use std::sync::Arc;

use serde_json::{json, Value};
use spd_servicios::actualizador::{Actualizador, DepsActualizador};
use spd_servicios::cima::{consultar_cima, OpcionesCima};
use spd_servicios::codigos::generar_codigo_svg;
use spd_servicios::contrato::{a_resultado, ok, PreferenciasActualizacionesParciales};
use spd_servicios::http::ClienteHttp;

use crate::estado::EstadoApp;
use crate::metodos::{arg_opcional, no_implementado, responder};

/// Dependencias del actualizador tal como se guardan en el estado (compartidas entre hilos).
pub type DepsCompartidas = Arc<dyn DepsActualizador + Send + Sync>;

/// Estado propio de esta parte (dentro del mutex `EstadoApp::externa`).
#[derive(Default)]
pub struct EstadoRed {
    /// Cliente HTTP para CIMA. `None` = este equipo no puede consultar (o pruebas sin red).
    pub http: Option<Arc<dyn ClienteHttp>>,
    /// Dependencias reales del actualizador (diálogos, disco, copia, lanzar). Las pone `lib.rs` al arrancar.
    pub actualizador: Option<DepsCompartidas>,
    /// Una comprobación o instalación a la vez, también entre llamadas (el `ocupado` del TS).
    pub ocupado: Arc<AtomicBool>,
}

/// Mensaje de un pánico (el `e.message` del TS).
fn mensaje_panico(p: &(dyn std::any::Any + Send)) -> String {
    p.downcast_ref::<&str>()
        .map(|s| (*s).to_string())
        .or_else(|| p.downcast_ref::<String>().cloned())
        .unwrap_or_else(|| "error interno".into())
}

/// `consultarCima` de `externo.ts`: el resultado de `consultar_cima`, o `disponible: false` si algo revienta.
pub fn consultar_cima_externo(
    http: Option<&dyn ClienteHttp>,
    cn: &Value,
    o: &OpcionesCima,
) -> Value {
    match catch_unwind(AssertUnwindSafe(|| consultar_cima(cn, http, o))) {
        Ok(r) => a_resultado(r),
        Err(p) => ok(json!({
            "disponible": false,
            "aviso": format!("No se pudo consultar CIMA: {}", mensaje_panico(p.as_ref())),
        })),
    }
}

/// Lo que el actualizador necesita del estado, clonado para soltar el cerrojo enseguida.
fn piezas_actualizador(estado: &EstadoApp) -> Option<(DepsCompartidas, Arc<AtomicBool>)> {
    let g = estado.externa();
    let deps = g.red.actualizador.clone()?;
    Some((deps, Arc::clone(&g.red.ocupado)))
}

/// La comprobación «al arrancar» (si la preferencia está activada). Nunca muestra errores ni lanza; sin adaptador no
/// hace nada. La llama `lib.rs` en un hilo propio.
pub fn comprobar_al_arrancar(estado: &EstadoApp) {
    let Some((deps, ocupado)) = piezas_actualizador(estado) else {
        return;
    };
    let _ = catch_unwind(AssertUnwindSafe(|| {
        Actualizador::new(deps.as_ref(), &ocupado).comprobar_al_arrancar();
    }));
}

/// Atiende `metodo` si es de esta parte (`None` si no lo es).
pub fn despachar(estado: &EstadoApp, metodo: &str, args: &[Value]) -> Option<Value> {
    let a = |i: usize| args.get(i).unwrap_or(&Value::Null);
    Some(match metodo {
        // codigoSvg(texto: string, simbologia: 'qrcode' | 'datamatrix') → string
        "codigoSvg" => responder(|| generar_codigo_svg(a(0), a(1))),
        // consultarCima(cn: string) → RespuestaCima
        "consultarCima" => {
            let http = estado.externa().red.http.clone(); // el cerrojo se suelta aquí
            consultar_cima_externo(http.as_deref(), a(0), &OpcionesCima::default())
        }
        "estadoActualizaciones"
        | "guardarPreferenciasActualizaciones"
        | "buscarActualizaciones"
        | "listarVersiones" => {
            let Some((deps, ocupado)) = piezas_actualizador(estado) else {
                return Some(no_implementado());
            };
            let act = Actualizador::new(deps.as_ref(), &ocupado);
            match metodo {
                // estadoActualizaciones() → PreferenciasActualizaciones
                "estadoActualizaciones" => responder(|| act.estado()),
                // guardarPreferenciasActualizaciones(p: { comprobarAlArrancar?: boolean; versionIgnorada?: string | null })
                "guardarPreferenciasActualizaciones" => responder(|| {
                    let p: Option<PreferenciasActualizacionesParciales> = arg_opcional(args, 0)?;
                    act.guardar_preferencias(&p.unwrap_or_default())
                }),
                // buscarActualizaciones() → ResultadoBusquedaActualizacion (la pide la persona: manual)
                "buscarActualizaciones" => responder(|| act.buscar(true)),
                // listarVersiones() → VersionPublicada[]
                _ => responder(|| act.listar_versiones()),
            }
        }
        _ => return None,
    })
}

#[cfg(test)]
#[path = "pruebas_red.rs"]
mod pruebas;
