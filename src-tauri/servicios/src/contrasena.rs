//! Política de la contraseña de la farmacia y espera tras fallos (port de la parte correspondiente de `seguridad.ts`).
//! Las longitudes se cuentan en unidades UTF-16, como `String.length` en el TS.

use crate::error::*;

/// Longitud mínima de la contraseña de la farmacia (la misma que exige el asistente de la interfaz).
pub const CONTRASENA_MIN: usize = 10;
/// Fortaleza mínima aceptada (0-4): «Aceptable» o mejor.
pub const CONTRASENA_FORTALEZA_MIN: u8 = 2;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fortaleza {
    pub nivel: u8,
    pub texto: &'static str,
}

const TEXTOS: [&str; 5] = ["Muy débil", "Débil", "Aceptable", "Buena", "Muy buena"];

fn es_fin_de_linea(u: u16) -> bool {
    matches!(u, 0x0A | 0x0D | 0x2028 | 0x2029)
}

/// Fortaleza 0-4: MISMO criterio que el medidor de la interfaz.
pub fn fortaleza_contrasena(p: &str) -> Fortaleza {
    let u: Vec<u16> = p.encode_utf16().collect();
    let ascii = |f: fn(u8) -> bool| u.iter().any(|&c| c < 0x80 && f(c as u8));
    let mut n: u8 = 0;
    if u.len() >= 10 {
        n += 1;
    }
    if u.len() >= 14 {
        n += 1;
    }
    if ascii(|c| c.is_ascii_lowercase()) && ascii(|c| c.is_ascii_uppercase()) {
        n += 1;
    }
    let no_alnum = u
        .iter()
        .any(|&c| !(c < 0x80 && (c as u8).is_ascii_alphanumeric()));
    if ascii(|c| c.is_ascii_digit()) && no_alnum {
        n += 1;
    }
    if u.len() < 10 {
        n = n.min(1);
    }
    // /^(.)\1+$/ : la misma unidad (que no sea fin de línea) repetida dos o más veces.
    let repetida = u.len() >= 2 && !es_fin_de_linea(u[0]) && u.iter().all(|&c| c == u[0]);
    let min = String::from_utf16_lossy(&u).to_ascii_lowercase();
    let obvia = ["1234", "abcd", "password", "contrase"]
        .iter()
        .any(|pre| min.starts_with(pre));
    if repetida || obvia {
        n = 0;
    }
    Fortaleza {
        nivel: n,
        texto: TEXTOS[n as usize],
    }
}

/// Política ÚNICA de la contraseña de la farmacia (primer uso, cambio y recuperación). `CONTRASENA_DEBIL`.
pub fn exigir_contrasena_valida(c: &str) -> ResultadoSpd<&str> {
    if c.encode_utf16().count() < CONTRASENA_MIN {
        return Err(ErrorSpd::new(
            format!("La contraseña debe tener al menos {CONTRASENA_MIN} caracteres."),
            COD_CONTRASENA_DEBIL,
        ));
    }
    if fortaleza_contrasena(c).nivel < CONTRASENA_FORTALEZA_MIN {
        return Err(ErrorSpd::new(
            "La contraseña es demasiado fácil de adivinar: usa mayúsculas y minúsculas, números y símbolos, o alárgala (14 o más caracteres).",
            COD_CONTRASENA_DEBIL,
        ));
    }
    Ok(c)
}

// ───────────────────────────── espera tras fallos ─────────────────────────────

/// Segundos de espera tras `fallos` fallos seguidos de contraseña: 1, 2, 4, 8… hasta 60.
pub fn espera_contrasena(fallos: u32) -> u64 {
    if fallos == 0 {
        return 0;
    }
    60.min(1u64 << (fallos - 1).min(10))
}

pub const PIN_MAX_FALLOS: u32 = 5;
pub const PIN_BLOQUEO_S: u64 = 30;

/// Cuenta fallos seguidos y dice cuántos segundos hay que esperar. En memoria; reloj inyectable (ms).
pub struct LimitadorFallos {
    fallos: u32,
    hasta: i64,
    politica: Box<dyn Fn(u32) -> u64 + Send + Sync>,
    reloj: Box<dyn Fn() -> i64 + Send + Sync>,
    reiniciar_al_bloquear: bool,
}

impl LimitadorFallos {
    pub fn new(
        politica: impl Fn(u32) -> u64 + Send + Sync + 'static,
        reloj: impl Fn() -> i64 + Send + Sync + 'static,
        reiniciar_al_bloquear: bool,
    ) -> Self {
        LimitadorFallos {
            fallos: 0,
            hasta: 0,
            politica: Box::new(politica),
            reloj: Box::new(reloj),
            reiniciar_al_bloquear,
        }
    }
    /// Segundos que faltan (redondeados hacia arriba); 0 si ya se puede intentar.
    pub fn espera(&self) -> u64 {
        let ms = self.hasta - (self.reloj)();
        if ms <= 0 {
            0
        } else {
            ((ms + 999) / 1000) as u64
        }
    }
    pub fn registrar_fallo(&mut self) -> u64 {
        self.fallos += 1;
        let s = (self.politica)(self.fallos);
        self.hasta = if s > 0 {
            (self.reloj)() + s as i64 * 1000
        } else {
            0
        };
        if s > 0 && self.reiniciar_al_bloquear {
            self.fallos = 0;
        }
        s
    }
    pub fn reiniciar(&mut self) {
        self.fallos = 0;
        self.hasta = 0;
    }
    pub fn seguidos(&self) -> u32 {
        self.fallos
    }
}

pub fn limitador_contrasena(reloj: impl Fn() -> i64 + Send + Sync + 'static) -> LimitadorFallos {
    LimitadorFallos::new(espera_contrasena, reloj, false)
}

/// 5 fallos seguidos → 30 s de bloqueo; pasado el bloqueo el contador vuelve a cero.
pub fn limitador_pin(reloj: impl Fn() -> i64 + Send + Sync + 'static) -> LimitadorFallos {
    LimitadorFallos::new(
        |f| {
            if f >= PIN_MAX_FALLOS {
                PIN_BLOQUEO_S
            } else {
                0
            }
        },
        reloj,
        true,
    )
}
