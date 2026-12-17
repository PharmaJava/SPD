//! Traducción de las pruebas de copias automáticas de `tests/principal-misc.test.ts`, con un reloj falso.

use std::cell::{Cell, RefCell};

use spd_servicios::error::{ErrorSpd, ResultadoSpd};

use super::*;

const HORA: u64 = 3_600_000;

fn avanzar(
    p: &mut Planificador,
    ahora: &mut u64,
    ms: u64,
    mut f: impl FnMut(&mut Planificador, u64),
) {
    let fin = *ahora + ms;
    while let Some(t) = p.proximo().filter(|t| *t <= fin) {
        *ahora = t;
        f(p, t);
    }
    *ahora = fin;
}

#[test]
fn una_por_dia_reintenta_si_falla_ignora_sin_carpeta() {
    let mut ahora = 1_000_000u64;
    let mut p = Planificador::new(ahora, 1000, HORA);
    let llamadas = Cell::new(0);
    let fallos = RefCell::new(Vec::<String>::new());
    let resultado = RefCell::new(Err::<(), _>(ErrorSpd::new("x", "SIN_CARPETA_COPIAS")));
    let mut paso = |p: &mut Planificador, t: u64| {
        p.turno(
            t,
            || -> ResultadoSpd<()> {
                llamadas.set(llamadas.get() + 1);
                resultado.borrow().clone()
            },
            |m| fallos.borrow_mut().push(m.into()),
        )
    };
    avanzar(&mut p, &mut ahora, 2000, &mut paso);
    assert_eq!(llamadas.get(), 1);
    assert!(fallos.borrow().is_empty());
    assert!(
        p.ultimo_dia.is_none(),
        "sin carpeta el día no se da por hecho: al elegirla, el siguiente turno copia"
    );
    *resultado.borrow_mut() = Err(ErrorSpd::new("disco lleno", "COPIA_FALLIDA"));
    avanzar(&mut p, &mut ahora, HORA, &mut paso);
    assert_eq!(llamadas.get(), 2);
    assert_eq!(*fallos.borrow(), ["COPIA_FALLIDA"]);
    *resultado.borrow_mut() = Ok(());
    avanzar(&mut p, &mut ahora, HORA, &mut paso);
    assert_eq!(llamadas.get(), 3);
    assert!(p.ultimo_dia.is_some());
    avanzar(&mut p, &mut ahora, 5 * HORA, &mut paso);
    assert_eq!(llamadas.get(), 3, "ya hay copia de hoy");
    p.parar();
    avanzar(&mut p, &mut ahora, 48 * HORA, &mut paso);
    assert_eq!(llamadas.get(), 3);
}

#[test]
fn una_excepcion_no_mata_el_planificador() {
    let mut ahora = 0u64;
    let mut p = Planificador::new(ahora, 10, 1000);
    let n = Cell::new(0);
    let fallos = Cell::new(0);
    avanzar(&mut p, &mut ahora, 5000, |p, t| {
        p.turno(
            t,
            || -> ResultadoSpd<()> {
                n.set(n.get() + 1);
                panic!("boom")
            },
            |m| {
                assert_eq!(m, "COPIA");
                fallos.set(fallos.get() + 1)
            },
        )
    });
    assert!(n.get() >= 3);
    assert_eq!(fallos.get(), n.get());
}

#[test]
fn al_cambiar_de_dia_utc_vuelve_a_copiar() {
    // Prueba añadida: «una por día» es por día UTC.
    assert_eq!(dia_utc(0), "1970-01-01");
    let mut p = Planificador::new(0, 1, HORA);
    let n = Cell::new(0);
    let mut ahora = 0;
    avanzar(&mut p, &mut ahora, 30 * HORA, |p, t| {
        p.turno(
            t,
            || -> ResultadoSpd<()> {
                n.set(n.get() + 1);
                Ok(())
            },
            |_| {},
        )
    });
    assert_eq!(n.get(), 2);
}
