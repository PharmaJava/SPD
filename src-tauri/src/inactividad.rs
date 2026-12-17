//! Bloqueo por inactividad (port del antiguo `src/principal/inactividad.ts`). Cada actividad de la ventana (comando
//! `actividad`, que la interfaz manda como mucho una vez por segundo) reinicia un reloj; si pasan `bloqueoMinutos`
//! sin actividad se bloquea con `metodos::sistema::bloquear_por_inactividad` y se avisa a la interfaz con el evento
//! `spd:estado` (en Electron era un evento DOM lanzado con `executeJavaScript`).
//!
//! [`Vigilante`] es la lógica pura, con el reloj en milisegundos por parámetro (se prueba con un reloj falso); el
//! hilo de [`arrancar`] la mueve con el reloj real.

use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use serde_json::Value;

/// Valor por defecto de `bloqueoMinutos`.
pub const BLOQUEO_POR_DEFECTO_MIN: u32 = 5;
/// Máximo de `bloqueoMinutos`.
pub const BLOQUEO_MAXIMO_MIN: u32 = 240;
/// Cada cuánto se relee el plazo de los ajustes (con actividad).
pub const RELEER_AJUSTES_MS: u64 = 30_000;
/// Nombre del evento que avisa a la interfaz de que el estado del sistema ha cambiado.
pub const EVENTO_ESTADO: &str = "spd:estado";

/// Un valor ausente, no numérico o negativo usa el de por defecto; el máximo es 240. `0` = NO bloquear solo.
pub fn minutos_validos_f64(v: f64) -> u32 {
    if !v.is_finite() || v < 0.0 {
        return BLOQUEO_POR_DEFECTO_MIN;
    }
    (v.floor().min(f64::from(BLOQUEO_MAXIMO_MIN))) as u32
}

/// `minutosValidos(unknown)` del TS.
pub fn minutos_validos(v: &Value) -> u32 {
    match v {
        Value::Number(n) => n
            .as_f64()
            .map_or(BLOQUEO_POR_DEFECTO_MIN, minutos_validos_f64),
        _ => BLOQUEO_POR_DEFECTO_MIN,
    }
}

/// Reloj del vigilante (ms): cuándo vence, si está armado.
#[derive(Debug, Clone)]
pub struct Vigilante {
    minutos: u32,
    vence: Option<u64>,
    ultimo: Option<u64>,
    parado: bool,
}

impl Vigilante {
    pub fn new(minutos: &Value, ahora: u64) -> Self {
        let mut v = Vigilante {
            minutos: minutos_validos(minutos),
            vence: None,
            ultimo: None,
            parado: false,
        };
        v.armar(ahora);
        v
    }

    fn armar(&mut self, ahora: u64) {
        self.vence = (self.minutos != 0).then(|| ahora + u64::from(self.minutos) * 60_000);
    }

    /// Una acción del usuario. Con ráfagas (mover el ratón) sólo se rearma una vez por segundo.
    pub fn actividad(&mut self, ahora: u64) {
        if self.parado {
            return;
        }
        if self.vence.is_some() && self.ultimo.is_some_and(|u| ahora.saturating_sub(u) < 1000) {
            return;
        }
        self.ultimo = Some(ahora);
        self.armar(ahora);
    }

    /// Cambia el plazo y reinicia el reloj.
    pub fn configurar(&mut self, minutos: &Value, ahora: u64) {
        self.minutos = minutos_validos(minutos);
        self.ultimo = None;
        if !self.parado {
            self.armar(ahora);
        }
    }

    pub fn parar(&mut self) {
        self.parado = true;
        self.vence = None;
    }

    /// ¿Ha vencido en `ahora`? Si sí, se desarma (no vuelve a vencer hasta nueva actividad).
    pub fn vencido(&mut self, ahora: u64) -> bool {
        match self.vence {
            Some(v) if !self.parado && ahora >= v => {
                self.vence = None;
                true
            }
            _ => false,
        }
    }

    /// Cuándo vence (ms), si está armado.
    pub fn vence(&self) -> Option<u64> {
        self.vence
    }

    pub fn minutos(&self) -> u32 {
        self.minutos
    }
}

struct Interno {
    vigilante: Vigilante,
    releer_ajustes: bool,
    ultimo_ajuste: Option<u64>,
}

/// Servicio en marcha (lo guarda `app.manage`): recibe la actividad del comando y despierta al hilo.
pub struct Inactividad {
    inicio: Instant,
    estado: Mutex<Interno>,
    aviso: Condvar,
}

impl Inactividad {
    fn ahora(&self) -> u64 {
        self.inicio.elapsed().as_millis() as u64
    }

    /// Comando `actividad`. Barato: no toca la base (los ajustes los relee el hilo).
    pub fn actividad(&self) {
        let ahora = self.ahora();
        let mut e = crate::estado::tomar(&self.estado);
        e.vigilante.actividad(ahora);
        if e.ultimo_ajuste
            .is_none_or(|u| ahora.saturating_sub(u) > RELEER_AJUSTES_MS)
        {
            e.ultimo_ajuste = Some(ahora);
            e.releer_ajustes = true;
        }
        self.aviso.notify_one();
    }
}

/// Lanza el hilo del vigilante. `plazo` lee `bloqueoMinutos` de los ajustes (None si no se puede);
/// `bloquear` bloquea y avisa a la interfaz.
pub fn arrancar(
    plazo: impl Fn() -> Option<Value> + Send + 'static,
    bloquear: impl Fn() + Send + 'static,
) -> Arc<Inactividad> {
    let s = Arc::new(Inactividad {
        inicio: Instant::now(),
        estado: Mutex::new(Interno {
            vigilante: Vigilante::new(&Value::Null, 0),
            releer_ajustes: true,
            ultimo_ajuste: None,
        }),
        aviso: Condvar::new(),
    });
    let h = Arc::clone(&s);
    std::thread::Builder::new()
        .name("spd-inactividad".into())
        .spawn(move || loop {
            let mut e = crate::estado::tomar(&h.estado);
            if std::mem::take(&mut e.releer_ajustes) {
                drop(e);
                let m = plazo();
                e = crate::estado::tomar(&h.estado);
                if let Some(m) = m {
                    let ahora = h.ahora();
                    e.vigilante.configurar(&m, ahora);
                }
            }
            let ahora = h.ahora();
            if e.vigilante.vencido(ahora) {
                drop(e);
                // Un fallo de `bloquear` nunca debe parar el reloj.
                let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(&bloquear));
                continue;
            }
            let espera = e.vigilante.vence().map_or(Duration::from_secs(3600), |v| {
                Duration::from_millis(v.saturating_sub(ahora).max(1))
            });
            let _ = h.aviso.wait_timeout(e, espera);
        })
        .expect("no se pudo lanzar el vigilante de inactividad");
    s
}

#[cfg(test)]
#[path = "pruebas_inactividad.rs"]
mod pruebas;
