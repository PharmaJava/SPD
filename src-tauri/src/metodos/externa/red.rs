//! Grupo «Externo», parte «red»: CIMA, códigos QR/DataMatrix y actualizador. Sólo los métodos de esta parte; el resto los atiende el otro submódulo.

use serde_json::Value;

use crate::estado::EstadoApp;
use crate::metodos::{no_implementado, responder};

/// Estado propio de esta parte (dentro del mutex `EstadoApp::externa`).
#[derive(Default)]
pub struct EstadoRed {}

/// Atiende `metodo` si es de esta parte (`None` si no lo es).
pub fn despachar(estado: &EstadoApp, metodo: &str, args: &[Value]) -> Option<Value> {
    let _ = (estado, args);
    Some(match metodo {
        // consultarCima(cn: string) → RespuestaCima
        "consultarCima" => no_implementado(),
        // codigoSvg(texto: string, simbologia: 'qrcode' | 'datamatrix') → string
        "codigoSvg" => {
            responder(|| spd_servicios::codigos::generar_codigo_svg(args.first(), args.get(1)))
        }
        // estadoActualizaciones() → PreferenciasActualizaciones
        "estadoActualizaciones" => no_implementado(),
        // guardarPreferenciasActualizaciones(p: { comprobarAlArrancar?: boolean; versionIgnorada?: string | null }) → PreferenciasActualizaciones
        "guardarPreferenciasActualizaciones" => no_implementado(),
        // buscarActualizaciones() → ResultadoBusquedaActualizacion
        "buscarActualizaciones" => no_implementado(),
        // listarVersiones() → VersionPublicada[]
        "listarVersiones" => no_implementado(),
        _ => return None,
    })
}
