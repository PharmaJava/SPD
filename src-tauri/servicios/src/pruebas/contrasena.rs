//! Política de contraseña y espera tras fallos: traduce esa parte de `tests/seguridad.test.ts`.
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::Arc;

use crate::contrasena::*;
use crate::error::*;

fn reloj(t: &Arc<AtomicI64>) -> impl Fn() -> i64 + Send + Sync + 'static {
    let t = t.clone();
    move || t.load(Ordering::SeqCst)
}

#[test]
fn espera_creciente_1_2_4_8_16_32_y_tope_de_60_s() {
    let v: Vec<u64> = [0, 1, 2, 3, 4, 5, 6, 7, 8, 20, 100]
        .iter()
        .map(|&f| espera_contrasena(f))
        .collect();
    assert_eq!(v, [0, 1, 2, 4, 8, 16, 32, 60, 60, 60, 60]);
}

#[test]
fn limitador_de_contrasena_con_reloj_inyectado() {
    let t = Arc::new(AtomicI64::new(1_000_000));
    let mut l = limitador_contrasena(reloj(&t));
    assert_eq!(l.espera(), 0);
    assert_eq!(l.registrar_fallo(), 1);
    assert_eq!(l.espera(), 1);
    t.fetch_add(400, Ordering::SeqCst);
    assert_eq!(l.espera(), 1); // redondea hacia arriba
    t.fetch_add(700, Ordering::SeqCst);
    assert_eq!(l.espera(), 0);
    assert_eq!(l.registrar_fallo(), 2);
    assert_eq!(l.registrar_fallo(), 4);
    assert_eq!(l.espera(), 4);
    l.reiniciar();
    assert_eq!(l.espera(), 0);
    assert_eq!(l.registrar_fallo(), 1);
}

#[test]
fn limitador_de_pin_4_fallos_libres_el_5_bloquea_30_s() {
    let t = Arc::new(AtomicI64::new(5_000));
    let mut l = limitador_pin(reloj(&t));
    for _ in 0..4 {
        assert_eq!(l.registrar_fallo(), 0);
        assert_eq!(l.espera(), 0);
    }
    assert_eq!(l.registrar_fallo(), 30);
    assert_eq!(l.espera(), 30);
    t.fetch_add(29_000, Ordering::SeqCst);
    assert_eq!(l.espera(), 1);
    t.fetch_add(1_000, Ordering::SeqCst);
    assert_eq!(l.espera(), 0);
    for _ in 0..4 {
        assert_eq!(l.registrar_fallo(), 0);
    }
    assert_eq!(l.registrar_fallo(), 30);
}

#[test]
fn limitador_fallos_con_politica_propia() {
    let mut l = LimitadorFallos::new(|f| f as u64 * 10, || 0, false);
    assert_eq!(l.registrar_fallo(), 10);
    assert_eq!(l.registrar_fallo(), 20);
    assert_eq!(l.seguidos(), 2);
}

#[test]
fn fortaleza_y_politica_de_la_contrasena() {
    assert_eq!(fortaleza_contrasena("abc").nivel, 0);
    assert_eq!(fortaleza_contrasena("Ab1!").nivel, 1); // corta: como mucho 1
    assert_eq!(fortaleza_contrasena("abcdefghij").nivel, 0); // empieza por «abcd»
    assert_eq!(fortaleza_contrasena("qwertyuiop").nivel, 1);
    assert_eq!(fortaleza_contrasena("Qwertyuiop").nivel, 2);
    assert_eq!(fortaleza_contrasena("Qwertyuiop1!").nivel, 3);
    assert_eq!(fortaleza_contrasena("Qwertyuiop1!xyz").nivel, 4);
    assert_eq!(fortaleza_contrasena("Qwertyuiop1!xyz").texto, "Muy buena");
    assert_eq!(fortaleza_contrasena("PASSWORD-largo-1").nivel, 0);
    assert_eq!(fortaleza_contrasena("aaaaaaaaaaaaaaaaaaaa").nivel, 0);
    assert_eq!(
        exigir_contrasena_valida("corta").unwrap_err().codigo,
        COD_CONTRASENA_DEBIL
    );
    assert_eq!(
        exigir_contrasena_valida("qwertyuiop").unwrap_err().codigo,
        COD_CONTRASENA_DEBIL
    );
    assert_eq!(
        exigir_contrasena_valida("mi-contraseña-farmacia").unwrap(),
        "mi-contraseña-farmacia"
    );
}

// Procedencia: tests/correcciones-funcionales.test.ts, punto 5.
#[test]
fn c5_politica_unica_de_contrasena_10_caracteres_y_fortaleza_aceptable_la_misma_que_el_medidor() {
    let nivel = |p: &str| fortaleza_contrasena(p).nivel;
    assert_eq!(nivel("corta"), 0);
    assert_eq!(nivel("qwertyuiop"), 1);
    assert_eq!(nivel("Qwertyuiop"), 2);
    assert_eq!(nivel("qwertyuiopasdf"), 2);
    assert_eq!(nivel("Qwertyuiopasd1!"), 4);
    assert_eq!(
        nivel("contraseña-larga-1"),
        0,
        "empieza por una palabra típica"
    );
    assert_eq!(nivel("aaaaaaaaaaaaaaaa"), 0);
    assert_eq!(fortaleza_contrasena("Qwertyuiop").texto, "Aceptable");
    // 5, null y undefined del TS no son texto: en Rust no llegan (la interfaz manda siempre una cadena).
    for mala in [
        "",
        "corta",
        "123456789",
        "abcdefghi",
        "qwertyuiop",
        "contraseña-larga-1",
        "aaaaaaaaaaaaaaaa",
        "password12345",
    ] {
        assert_eq!(
            exigir_contrasena_valida(mala).unwrap_err().codigo,
            COD_CONTRASENA_DEBIL,
            "{mala}"
        );
    }
    assert!(exigir_contrasena_valida("corta")
        .unwrap_err()
        .mensaje
        .contains("al menos 10 caracteres"));
    assert!(exigir_contrasena_valida("qwertyuiop")
        .unwrap_err()
        .mensaje
        .contains("demasiado fácil de adivinar"));
    for buena in [
        "Qwertyuiop",
        "qwertyuiopasdf",
        "mi-frase-de-paso",
        "Farmacia#2026",
    ] {
        assert_eq!(exigir_contrasena_valida(buena).unwrap(), buena);
    }
}
