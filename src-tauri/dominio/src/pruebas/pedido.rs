//! Lista de pedido (qué falta para cubrir N días). Datos inventados.
use serde_json::json;

use crate::pedido::*;
use crate::tipos::{Envase, EstadoEnvase, Pauta};

const HOY: &str = "2026-12-18";

fn pauta(v: serde_json::Value) -> Pauta {
    serde_json::from_value(v).unwrap()
}
fn diaria(u: f64) -> Pauta {
    pauta(
        json!({ "vigenteDesde": "2026-01-01", "patron": "diario", "dosis": [{ "momentoId": 1, "unidades": u }] }),
    )
}
fn caja(id: i64, cad: &str, u: f64) -> Envase {
    Envase {
        id,
        tratamiento_id: 1,
        cn: "600001".into(),
        lote: format!("L{id}"),
        caducidad: cad.into(),
        numero_serie: None,
        unidades_restantes: u,
        estado: EstadoEnvase::EnUso,
        paciente_id: None,
        aparte: None,
    }
}
fn calc(versiones: &[Pauta], envases: &[Envase], dias: i64) -> Necesidad {
    match necesidad_tratamiento(versiones, envases, HOY, dias).unwrap() {
        ResultadoNecesidad::Calculada(n) => n,
        otro => panic!("{otro:?}"),
    }
}

#[test]
fn sin_cajas_falta_todo_el_periodo() {
    let n = calc(&[diaria(2.0)], &[], 14);
    assert_eq!(
        (n.necesarias, n.cubiertas, n.faltan, n.dias_cubiertos),
        (28.0, 0.0, 28.0, 0)
    );
}

#[test]
fn con_cajas_suficientes_no_falta_nada() {
    let n = calc(&[diaria(1.0)], &[caja(1, "2028-01-31", 30.0)], 14);
    assert_eq!((n.faltan, n.cubiertas, n.dias_cubiertos), (0.0, 14.0, 14));
}

#[test]
fn falta_lo_justo_y_los_dias_cubiertos_son_como_la_cobertura() {
    let n = calc(&[diaria(1.0)], &[caja(1, "2028-01-31", 10.0)], 14);
    assert_eq!((n.faltan, n.dias_cubiertos), (4.0, 10));
    // fracciones: medio comprimido al día, 3,5 en la caja → 7 días
    let n = calc(&[diaria(0.5)], &[caja(1, "2028-01-31", 3.5)], 14);
    assert_eq!((n.necesarias, n.faltan, n.dias_cubiertos), (7.0, 3.5, 7));
}

#[test]
fn la_caja_que_caduca_antes_de_usarse_no_cubre() {
    // Caduca el 20: cubre los días 18, 19 y 20 y el resto se pierde.
    let n = calc(&[diaria(1.0)], &[caja(1, "2026-12-20", 30.0)], 14);
    assert_eq!(n.cubiertas, 3.0);
    assert_eq!(n.faltan, 11.0);
    assert_eq!(n.caducan_sin_usar, 27.0);
    assert_eq!(n.dias_cubiertos, 3);
    // Ya caducada hoy: no cuenta nada.
    let n = calc(&[diaria(1.0)], &[caja(1, "2026-12-17", 30.0)], 14);
    assert_eq!(
        (n.cubiertas, n.faltan, n.caducan_sin_usar),
        (0.0, 14.0, 30.0)
    );
}

#[test]
fn primero_la_que_caduca_antes() {
    // Con FEFO la que caduca el 25 se gasta antes y no se pierde nada.
    let n = calc(
        &[diaria(1.0)],
        &[caja(2, "2028-01-31", 10.0), caja(1, "2026-12-25", 8.0)],
        14,
    );
    assert_eq!((n.faltan, n.caducan_sin_usar), (0.0, 0.0));
}

#[test]
fn las_cajas_cerradas_o_vacias_no_cuentan() {
    let mut c = caja(1, "2028-01-31", 30.0);
    c.estado = EstadoEnvase::Agotado;
    let vacia = caja(2, "2028-01-31", 0.0);
    let n = calc(&[diaria(1.0)], &[c, vacia], 7);
    assert_eq!(n.faltan, 7.0);
}

#[test]
fn si_precisa_en_cualquier_dia_del_periodo_no_se_calcula() {
    let sp = pauta(
        json!({ "vigenteDesde": "2026-01-01", "patron": "si_precisa", "dosis": [{ "momentoId": 1, "unidades": 1 }] }),
    );
    assert_eq!(
        necesidad_tratamiento(&[sp], &[], HOY, 14).unwrap(),
        ResultadoNecesidad::SiPrecisa
    );
    // diaria hasta el 25 y «si precisa» después: tampoco
    let a = pauta(
        json!({ "vigenteDesde": "2026-01-01", "vigenteHasta": "2026-12-25", "patron": "diario", "dosis": [{ "momentoId": 1, "unidades": 1 }] }),
    );
    let b = pauta(
        json!({ "vigenteDesde": "2026-12-26", "patron": "si_precisa", "dosis": [{ "momentoId": 1, "unidades": 1 }] }),
    );
    assert_eq!(
        necesidad_tratamiento(&[a.clone(), b.clone()], &[], HOY, 14).unwrap(),
        ResultadoNecesidad::SiPrecisa
    );
    // si el cambio cae fuera del periodo, sí se calcula
    assert!(matches!(
        necesidad_tratamiento(&[a, b], &[], HOY, 7).unwrap(),
        ResultadoNecesidad::Calculada(_)
    ));
}

#[test]
fn sin_pauta_en_el_periodo_no_hace_falta_nada() {
    let futura = pauta(
        json!({ "vigenteDesde": "2027-03-01", "patron": "diario", "dosis": [{ "momentoId": 1, "unidades": 1 }] }),
    );
    assert_eq!(
        necesidad_tratamiento(&[futura], &[], HOY, 14).unwrap(),
        ResultadoNecesidad::SinPauta
    );
    assert_eq!(
        necesidad_tratamiento(&[], &[], HOY, 14).unwrap(),
        ResultadoNecesidad::SinPauta
    );
}

#[test]
fn cambio_de_pauta_dentro_del_periodo() {
    let a = pauta(
        json!({ "vigenteDesde": "2026-01-01", "vigenteHasta": "2026-12-24", "patron": "diario", "dosis": [{ "momentoId": 1, "unidades": 1 }] }),
    );
    let b = pauta(
        json!({ "vigenteDesde": "2026-12-25", "patron": "diario", "dosis": [{ "momentoId": 1, "unidades": 2 }] }),
    );
    // 7 días a 1 (18–24) + 7 días a 2 (25–31) = 21
    assert_eq!(calc(&[a, b], &[], 14).necesarias, 21.0);
}

#[test]
fn dias_de_la_semana() {
    // lunes y jueves; del vie 18-12 al jue 31-12: lunes 21 y 28, jueves 24 y 31
    let p = pauta(
        json!({ "vigenteDesde": "2026-01-01", "patron": "dias_semana", "diasSemana": [1, 4], "dosis": [{ "momentoId": 1, "unidades": 1 }] }),
    );
    assert_eq!(calc(&[p], &[], 14).necesarias, 4.0);
}

#[test]
fn entradas_imposibles_son_error() {
    assert!(necesidad_tratamiento(&[diaria(1.0)], &[], "2026-13-01", 14).is_err());
    assert!(necesidad_tratamiento(&[diaria(1.0)], &[], HOY, 0).is_err());
    assert!(necesidad_tratamiento(&[diaria(1.0)], &[], HOY, 367).is_err());
}

#[test]
fn cajas_aproximadas_hacia_arriba_y_sin_tamano_no_hay_cifra() {
    assert_eq!(cajas_aproximadas(28.0, Some(28.0)), Some(1));
    assert_eq!(cajas_aproximadas(29.0, Some(28.0)), Some(2));
    assert_eq!(cajas_aproximadas(0.5, Some(30.0)), Some(1));
    assert_eq!(cajas_aproximadas(0.0, Some(30.0)), Some(0));
    assert_eq!(cajas_aproximadas(10.0, None), None);
    assert_eq!(cajas_aproximadas(10.0, Some(0.0)), None);
    assert_eq!(cajas_aproximadas(10.0, Some(f64::NAN)), None);
    assert_eq!(cajas_aproximadas(f64::NAN, Some(10.0)), None);
}

#[test]
fn dias_validos_de_1_a_90_enteros() {
    assert!(dias_pedido_valido(1.0) && dias_pedido_valido(14.0) && dias_pedido_valido(90.0));
    for d in [0.0, 91.0, 7.5, -1.0, f64::NAN, f64::INFINITY] {
        assert!(!dias_pedido_valido(d), "{d}");
    }
    assert_eq!(DIAS_PEDIDO_POR_DEFECTO, 14.0);
}

#[test]
fn csv_solo_medicamento_con_punto_y_coma_y_formulas_neutralizadas() {
    let csv = csv_pedido(&[
        FilaCsvPedido {
            cn: Some("600001".into()),
            nombre: "Metformina Ejemplo 850 mg; 60 comp".into(),
            unidades_faltan: 12.5,
            unidades_envase: Some(60.0),
            cajas_aprox: Some(1),
        },
        FilaCsvPedido {
            cn: None,
            nombre: "=HIPERVINCULO(\"x\")".into(),
            unidades_faltan: 3.0,
            unidades_envase: None,
            cajas_aprox: None,
        },
    ]);
    let lineas: Vec<&str> = csv.split("\r\n").collect();
    assert_eq!(
        lineas[0],
        "\u{feff}CN;Medicamento;Unidades que faltan;Unidades por caja;Cajas aproximadas"
    );
    assert_eq!(
        lineas[1],
        "600001;\"Metformina Ejemplo 850 mg; 60 comp\";12,5;60;1"
    );
    assert_eq!(lineas[2], ";\"'=HIPERVINCULO(\"\"x\"\")\";3;;");
    assert_eq!(lineas[3], "");
    assert_eq!(numero_csv(0.25), "0,25");
    assert_eq!(numero_csv(2.0), "2");
}
