//! `Contexto` real (el que `crearSistema` construye en sistema.ts): base del almacén, sesión, reloj del programa y
//! auditoría encadenada con [`auditar_en`]. Se construye en cada llamada con el cerrojo del núcleo cogido.

use std::cell::Cell;

use chrono::{DateTime, Utc};
use spd_servicios::bd::Bd;
use spd_servicios::contexto::{auditar_en, iso_js, Contexto, DatosAuditoria, Validador};
use spd_servicios::contrato::UsuarioPublico;
use spd_servicios::error::{ErrorSpd, ResultadoSpd};

use crate::estado::{EstadoApp, Nucleo};
use crate::metodos::sistema;

pub struct ContextoApp<'a> {
    nucleo: &'a Nucleo,
    persistir: Cell<bool>,
}

impl<'a> ContextoApp<'a> {
    pub fn new(nucleo: &'a Nucleo) -> Self {
        ContextoApp {
            nucleo,
            persistir: Cell::new(false),
        }
    }

    /// ¿Algún servicio pidió `persistir` durante la llamada?
    pub fn pide_persistir(&self) -> bool {
        self.persistir.get()
    }
}

impl Contexto for ContextoApp<'_> {
    fn bd(&self) -> ResultadoSpd<&Bd> {
        self.nucleo.almacen.bd()
    }

    fn ahora(&self) -> DateTime<Utc> {
        self.nucleo.ahora()
    }

    fn sesion(&self) -> Option<UsuarioPublico> {
        self.nucleo.sesion.clone()
    }

    fn identificar_validador(&self, validador_id: Option<f64>) -> Option<ResultadoSpd<Validador>> {
        sistema::identificar_validador(self.nucleo, validador_id)
    }

    fn auditar(&self, d: DatosAuditoria) -> ResultadoSpd<()> {
        let bd = self.nucleo.almacen.bd()?;
        let usuario = d.usuario_efectivo(self.nucleo.sesion.as_ref());
        auditar_en(bd, &d, usuario, &iso_js(self.ahora())).map(|_| ())
    }

    fn persistir(&self) {
        // Como el TS (que agrupa con un temporizador): se anota una vez, al terminar la llamada.
        self.persistir.set(true);
    }
}

/// Ejecuta un servicio con el contexto real: toma el núcleo, llama a `f` y, si pidió `persistir`, anota el estado.
/// Un fallo al anotar no cambia la respuesta (el cambio ya está en la base): queda en `Nucleo::error_persistir`.
pub fn con_contexto<T>(
    estado: &EstadoApp,
    f: impl FnOnce(&dyn Contexto) -> ResultadoSpd<T>,
) -> ResultadoSpd<T> {
    let mut nucleo = estado.nucleo();
    let (resultado, pide) = {
        let ctx = ContextoApp::new(&nucleo);
        let r = f(&ctx);
        (r, ctx.pide_persistir())
    };
    if pide && nucleo.almacen.esta_desbloqueado() {
        let error: Option<ErrorSpd> = nucleo.almacen.persistir().err();
        nucleo.error_persistir = error;
    }
    resultado
}
