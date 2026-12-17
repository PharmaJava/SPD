//! Traducción de las pruebas de inactividad de `tests/principal-misc.test.ts`, con un reloj falso.

use serde_json::json;

use super::*;

const MIN: u64 = 60_000;

/// Reloj falso: `avanzar` comprueba el vencimiento en cada instante en que vence, como los temporizadores del TS.
struct Reloj {
    ahora: u64,
    v: Vigilante,
    bloqueos: u32,
}

impl Reloj {
    fn new(minutos: serde_json::Value) -> Self {
        let ahora = 1_000_000;
        Reloj {
            ahora,
            v: Vigilante::new(&minutos, ahora),
            bloqueos: 0,
        }
    }
    fn avanzar(&mut self, ms: u64) {
        let fin = self.ahora + ms;
        while let Some(t) = self.v.vence().filter(|t| *t <= fin) {
            self.ahora = t;
            if self.v.vencido(t) {
                self.bloqueos += 1;
            }
        }
        self.ahora = fin;
    }
    fn actividad(&mut self) {
        self.v.actividad(self.ahora);
    }
}

#[test]
fn bloquea_a_los_n_minutos_sin_actividad() {
    let mut r = Reloj::new(json!(5));
    r.avanzar(4 * MIN + 59_000);
    assert_eq!(r.bloqueos, 0);
    r.avanzar(2_000);
    assert_eq!(r.bloqueos, 1);
}

#[test]
fn la_actividad_reinicia_el_reloj() {
    let mut r = Reloj::new(json!(5));
    for _ in 0..10 {
        r.avanzar(3 * MIN);
        r.actividad();
    }
    assert_eq!(r.bloqueos, 0);
    r.avanzar(6 * MIN);
    assert_eq!(r.bloqueos, 1);
}

#[test]
fn una_rafaga_de_eventos_no_rearma_sin_parar_pero_si_cuenta_la_primera() {
    let mut r = Reloj::new(json!(1));
    r.avanzar(50_000);
    r.actividad();
    r.actividad();
    r.actividad();
    r.avanzar(59_000);
    assert_eq!(r.bloqueos, 0);
    r.avanzar(2_000);
    assert_eq!(r.bloqueos, 1);
}

#[test]
fn una_rafaga_no_rearma_cada_vez() {
    // Prueba añadida: con una actividad cada 500 ms durante un minuto, el reloj sólo se rearma una vez por segundo
    // (la del TS no lo distinguía de rearmar siempre).
    let mut r = Reloj::new(json!(1));
    r.actividad();
    let rearmado = r.v.vence();
    r.avanzar(500);
    r.actividad();
    assert_eq!(r.v.vence(), rearmado, "a los 500 ms no se rearma");
    r.avanzar(600);
    r.actividad();
    assert_ne!(r.v.vence(), rearmado, "pasado el segundo, sí");
}

#[test]
fn tras_bloquear_no_vuelve_a_bloquear_hasta_nueva_actividad() {
    let mut r = Reloj::new(json!(1));
    r.avanzar(10 * MIN);
    assert_eq!(r.bloqueos, 1);
}

#[test]
fn configurar_cambia_el_plazo_0_no_bloquear_solo_valores_raros_el_de_por_defecto() {
    let mut r = Reloj::new(json!(5));
    let a = r.ahora;
    r.v.configurar(&json!(1), a);
    r.avanzar(61_000);
    assert_eq!(r.bloqueos, 1);
    for raro in [json!(-3), json!(null), json!("5"), json!({})] {
        assert_eq!(minutos_validos(&raro), BLOQUEO_POR_DEFECTO_MIN, "{raro}");
    }
    for raro in [f64::NAN, f64::INFINITY, -3.0] {
        assert_eq!(minutos_validos_f64(raro), BLOQUEO_POR_DEFECTO_MIN, "{raro}");
    }
    assert_eq!(minutos_validos(&json!(0)), 0);
    assert_eq!(minutos_validos(&json!(100000)), BLOQUEO_MAXIMO_MIN);
    assert_eq!(BLOQUEO_MAXIMO_MIN, 240);
    let a = r.ahora;
    r.v.configurar(&json!(0), a);
    r.bloqueos = 0;
    r.avanzar(300 * MIN);
    assert_eq!(r.bloqueos, 0, "0 = no bloquear solo");
    let a = r.ahora;
    r.v.configurar(&json!(1), a);
    r.avanzar(61_000);
    assert_eq!(r.bloqueos, 1, "al volver a un plazo, bloquea");
    assert_eq!(minutos_validos(&json!(2.9)), 2);
}

#[test]
fn parar_deja_de_bloquear() {
    // «un fallo de alBloquear no rompe el reloj»: en Rust lo cubre el `catch_unwind` del hilo (no hay excepciones
    // en la lógica pura).
    let mut r = Reloj::new(json!(1));
    r.v.parar();
    r.avanzar(5 * MIN);
    assert_eq!(r.bloqueos, 0);
    assert_eq!(r.v.vence(), None);
    r.actividad();
    assert_eq!(r.v.vence(), None, "parado no se rearma");
}

#[test]
fn el_hilo_real_bloquea_y_relee_el_plazo() {
    // Con plazo 0 no bloquea; el comando `actividad` pide releer los ajustes.
    use std::sync::atomic::{AtomicU32, Ordering};
    let lecturas = Arc::new(AtomicU32::new(0));
    let l = Arc::clone(&lecturas);
    let s = arrancar(
        move || {
            l.fetch_add(1, Ordering::SeqCst);
            Some(json!(0))
        },
        || panic!("con 0 minutos no debe bloquear"),
    );
    s.actividad();
    std::thread::sleep(Duration::from_millis(100));
    assert!(lecturas.load(Ordering::SeqCst) >= 1);
}

#[test]
fn la_interfaz_avisa_de_la_actividad_con_los_eventos_del_preload_y_una_vez_por_segundo() {
    // El preload de Electron (que no existe en Tauri) lo hacía con estos eventos y este límite; ahora lo hace api.ts.
    let api = include_str!("../../src/interfaz/api.ts");
    assert!(api.contains(
        "EVENTOS_ACTIVIDAD = ['keydown', 'pointerdown', 'pointermove', 'wheel', 'touchstart']"
    ));
    assert!(api.contains("INTERVALO_ACTIVIDAD_MS = 1000;"));
    assert!(
        api.contains("if (n - ultima < INTERVALO_ACTIVIDAD_MS) return;"),
        "sin límite, una ráfaga de ratón son cientos de comandos"
    );
    assert!(api.contains("limitarActividad(() => { void invoke('actividad')"));
    assert!(
        api.contains("listen('spd:estado'")
            && include_str!("inactividad.rs").contains("\"spd:estado\"")
    );
}
