//! Mesa de luz: cuadrícula a tamaño real, celdas encendidas, espejo y validación de la cazoleta.

use serde_json::json;

use crate::mesa_luz::*;
use crate::tipo_blister::{tipo_blister_de_partida, validar_tipo_blister};

fn celda(fila: usize, columna: usize, cantidad: &str) -> CeldaIluminada {
    CeldaIluminada {
        fila,
        columna,
        cantidad: cantidad.into(),
    }
}

fn caz() -> Cazoleta {
    Cazoleta {
        x_mm: 15.0,
        y_mm: 110.0,
        ancho_alveolo_mm: 40.0,
        alto_alveolo_mm: 21.0,
        separacion_x_mm: 7.0,
        separacion_y_mm: 4.0,
    }
}

#[test]
fn la_cuadricula_mide_lo_que_dicen_los_alveolos_y_las_separaciones() {
    let d = dibujo_mesa(&caz(), 7, 4, &[]).unwrap();
    // 4 × 40 + 3 × 7 = 181; 7 × 21 + 6 × 4 = 171.
    assert_eq!((d.ancho_mm, d.alto_mm), (181.0, 171.0));
    assert_eq!(d.alveolos.len(), 28);
    assert_eq!(d.encendidos, 0);
    assert!(d
        .alveolos
        .iter()
        .all(|a| !a.encendido && a.cantidad.is_none()));
    // Fila a fila: la celda (2, 3) está en x = 3 × 47, y = 2 × 25.
    let a = &d.alveolos[2 * 4 + 3];
    assert_eq!((a.fila, a.columna, a.x_mm, a.y_mm), (2, 3, 141.0, 50.0));
    assert_eq!((a.ancho_mm, a.alto_mm), (40.0, 21.0));
}

#[test]
fn en_espejo_la_primera_columna_queda_a_la_derecha() {
    let d = dibujo_mesa(&caz(), 7, 4, &[]).unwrap();
    for a in &d.alveolos {
        let espejo = &d.alveolos[a.fila * 4 + (3 - a.columna)];
        assert_eq!(a.x_espejo_mm, espejo.x_mm, "{a:?}");
    }
    assert_eq!(d.alveolos[0].x_espejo_mm, 141.0);
}

#[test]
fn se_encienden_solo_las_celdas_del_paso_con_su_cantidad() {
    let d = dibujo_mesa(
        &caz(),
        7,
        4,
        &[celda(0, 0, "1"), celda(3, 2, "½"), celda(6, 3, " 1½ ")],
    )
    .unwrap();
    assert_eq!(d.encendidos, 3);
    let enc: Vec<(usize, usize, String)> = d
        .alveolos
        .iter()
        .filter(|a| a.encendido)
        .map(|a| (a.fila, a.columna, a.cantidad.clone().unwrap()))
        .collect();
    assert_eq!(
        enc,
        vec![(0, 0, "1".into()), (3, 2, "½".into()), (6, 3, "1½".into())]
    );
}

#[test]
fn una_celda_que_no_existe_repetida_o_sin_cantidad_no_enciende_nada() {
    for malas in [
        vec![celda(0, 0, "1"), celda(7, 0, "1")],
        vec![celda(0, 4, "1")],
        vec![celda(1, 1, "1"), celda(1, 1, "2")],
        vec![celda(1, 1, "  ")],
    ] {
        let e = dibujo_mesa(&caz(), 7, 4, &malas).unwrap_err();
        assert!(e.contains("no se ilumina nada"), "{e}");
    }
    assert!(dibujo_mesa(&caz(), 0, 4, &[]).is_err());
}

#[test]
fn la_cazoleta_se_valida_y_no_puede_salirse_de_la_tarjeta() {
    let ok = serde_json::to_value(caz()).unwrap();
    assert!(validar_cazoleta(&ok, 7.0, 4.0, Some(210.0), Some(297.0)).is_empty());
    // 110 + 171 = 281 cabe en 297; en una tarjeta de 280 mm de alto, no.
    let e = validar_cazoleta(&ok, 7.0, 4.0, Some(210.0), Some(280.0));
    assert!(e.iter().any(|m| m.contains("se salen")), "{e:?}");
    for (k, v) in [
        ("anchoAlveoloMm", json!(0)),
        ("altoAlveoloMm", json!("x")),
        ("separacionXMm", json!(-1)),
        ("xMm", json!(-0.5)),
    ] {
        let mut m = ok.clone();
        m[k] = v;
        assert!(
            !validar_cazoleta(&m, 7.0, 4.0, Some(210.0), Some(297.0)).is_empty(),
            "{k}"
        );
    }
    assert!(!validar_cazoleta(&json!(null), 7.0, 4.0, None, None).is_empty());
}

#[test]
fn el_tipo_de_partida_trae_cazoleta_y_una_mala_hace_invalido_el_tipo() {
    let t = tipo_blister_de_partida();
    assert_eq!(t.cazoleta, Some(cazoleta_de_partida()));
    let mut v = serde_json::to_value(&t).unwrap();
    assert!(validar_tipo_blister(&v).is_empty());
    v["cazoleta"]["anchoAlveoloMm"] = json!(200);
    assert!(!validar_tipo_blister(&v).is_empty());
    // Sin cazoleta, el tipo vale (no hay mesa de luz).
    v.as_object_mut().unwrap().remove("cazoleta");
    assert!(validar_tipo_blister(&v).is_empty());
}
