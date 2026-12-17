//! Copia automática (port del antiguo `src/principal/planificador-copias.ts`): intenta una copia cifrada cada pocas horas y
//! como máximo una por día (UTC) mientras el programa esté abierto. Un fallo no se repite en bucle: se reintenta en
//! el siguiente turno y se anota (sin datos de pacientes). Sin carpeta de copias configurada no es un fallo del
//! planificador ni se anota: no se copia a ningún otro sitio, el día NO se da por hecho (en cuanto se elija carpeta,
//! el siguiente turno copia) y quien avisa es el panel «Hoy», con un bloqueo que no se puede ocultar
//! (`sin_carpeta_copias` en `spd_servicios::clinica::panel`).
//!
//! [`Planificador`] es la lógica pura con el reloj en ms por parámetro; [`arrancar`] la mueve con el reloj real
//! y llama a `metodos::sistema::crear_copia_automatica`.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use chrono::DateTime;
use spd_servicios::error::ResultadoSpd;

pub const PRIMERA_COPIA_MS: u64 = 2 * 60_000;
pub const CADA_MS: u64 = 3 * 3_600_000;

/// Día UTC (`AAAA-MM-DD`) de un instante en ms desde 1970 (`new Date(ms).toISOString().slice(0, 10)`).
pub fn dia_utc(ms: u64) -> String {
    DateTime::from_timestamp_millis(ms as i64)
        .map(|d| d.format("%Y-%m-%d").to_string())
        .unwrap_or_default()
}

#[derive(Debug, Clone)]
pub struct Planificador {
    pub ultimo_dia: Option<String>,
    proximo: Option<u64>,
    cada_ms: u64,
}

impl Planificador {
    pub fn new(ahora: u64, primera_ms: u64, cada_ms: u64) -> Self {
        Planificador {
            ultimo_dia: None,
            proximo: Some(ahora + primera_ms),
            cada_ms,
        }
    }

    /// Cuándo toca el próximo turno (None si está parado).
    pub fn proximo(&self) -> Option<u64> {
        self.proximo
    }

    pub fn parar(&mut self) {
        self.proximo = None;
    }

    /// Si toca turno en `ahora`, lo hace: copia si hoy no hay; `al_fallar` recibe el código (no el texto).
    pub fn turno<T>(
        &mut self,
        ahora: u64,
        ejecutar: impl FnOnce() -> ResultadoSpd<T>,
        al_fallar: impl FnOnce(&str),
    ) {
        match self.proximo {
            Some(p) if ahora >= p => {}
            _ => return,
        }
        let hoy = dia_utc(ahora);
        if self.ultimo_dia.as_deref() != Some(hoy.as_str()) {
            match std::panic::catch_unwind(std::panic::AssertUnwindSafe(ejecutar)) {
                Ok(Ok(_)) => self.ultimo_dia = Some(hoy),
                // Sin carpeta: lo avisa el panel «Hoy»; aquí sólo no se marca el día.
                Ok(Err(e)) if e.codigo == "SIN_CARPETA_COPIAS" => {}
                Ok(Err(e)) => al_fallar(if e.codigo.is_empty() {
                    "COPIA"
                } else {
                    &e.codigo
                }),
                Err(_) => al_fallar("COPIA"),
            }
        }
        if self.proximo.is_some() {
            self.proximo = Some(ahora + self.cada_ms);
        }
    }
}

fn ahora_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}

/// Lanza el hilo de las copias automáticas.
pub fn arrancar<T>(ejecutar: impl Fn() -> ResultadoSpd<T> + Send + 'static) {
    std::thread::Builder::new()
        .name("spd-copias".into())
        .spawn(move || {
            let mut p = Planificador::new(ahora_ms(), PRIMERA_COPIA_MS, CADA_MS);
            while let Some(proximo) = p.proximo() {
                let ahora = ahora_ms();
                if ahora < proximo {
                    std::thread::sleep(Duration::from_millis(proximo - ahora));
                    continue;
                }
                p.turno(ahora_ms(), &ejecutar, |m| {
                    eprintln!("copia automática: {m}")
                });
            }
        })
        .expect("no se pudo lanzar el planificador de copias");
}

#[cfg(test)]
#[path = "pruebas_planificador.rs"]
mod pruebas;
