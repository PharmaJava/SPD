//! «Añadir otra caja durante la preparación»: corregir las unidades reales de una caja y conservar del llenado sólo lo
//! que sigue igual tras rehacer el reparto. Datos inventados.
use serde_json::json;

use crate::llenado::{pasos_por_medicamento, PasoLlenado};
use crate::otra_caja::*;
use crate::preparacion::evaluar_preparacion;

const INICIO: &str = "2026-11-02";

fn caja(id: i64, lote: &str, cad: &str, u: f64) -> serde_json::Value {
    json!({ "id": id, "tratamientoId": 1, "cn": "700001", "lote": lote, "caducidad": cad, "unidadesRestantes": u, "estado": "en_uso" })
}

/// Una semana de «Inventadol» (1 en el desayuno) y «Otrozol» (1 en la cena, caja propia que no cambia).
fn pasos(cajas: serde_json::Value) -> Vec<PasoLlenado> {
    let e = json!({
        "desde": INICIO, "dias": 7, "fechaPreparacion": INICIO,
        "momentos": [{ "id": 1, "nombre": "Desayuno", "orden": 1 }, { "id": 3, "nombre": "Cena", "orden": 3 }],
        "tratamientos": [
            { "tratamientoId": 1, "nombre": "Inventadol 500 mg", "envases": cajas,
              "versiones": [{ "vigenteDesde": INICIO, "patron": "diario", "dosis": [{ "momentoId": 1, "unidades": 1 }] }] },
            { "tratamientoId": 2, "nombre": "Otrozol 5 mg",
              "versiones": [{ "vigenteDesde": INICIO, "patron": "diario", "dosis": [{ "momentoId": 3, "unidades": 1 }] }],
              "envases": [{ "id": 21, "tratamientoId": 2, "cn": "700002", "lote": "B-1", "caducidad": "2027-12-31", "unidadesRestantes": 30, "estado": "en_uso" }] },
        ],
        "rolValida": "farmaceutico", "consentimiento": true,
    });
    let r = evaluar_preparacion(&serde_json::from_value(e).unwrap());
    assert!(r.validable, "{:?}", r.bloqueos);
    pasos_por_medicamento(&r, &|id| {
        Some(if id < 20 { "700001" } else { "700002" }.into())
    })
    .unwrap()
}

fn clave(p: &PasoLlenado, i: usize) -> String {
    let c = &p.celdas[i];
    format!("{}:{}:{}:{}", c.mapa, c.fila, c.columna, p.tratamiento_id)
}

#[test]
fn el_ajuste_solo_baja_y_en_cuartos() {
    assert_eq!(
        validar_ajuste_unidades(10.0, 30.0, true, 3.0).unwrap(),
        AjusteUnidades {
            unidades_restantes: 3.0,
            agotada: false
        }
    );
    assert_eq!(
        validar_ajuste_unidades(10.0, 30.0, true, 2.5)
            .unwrap()
            .unidades_restantes,
        2.5
    );
    // A cero: la caja queda agotada.
    assert!(
        validar_ajuste_unidades(10.0, 30.0, true, 0.0)
            .unwrap()
            .agotada
    );
    // Nunca sube, ni por encima de lo registrado, ni igual (no hay nada que corregir).
    let sube = validar_ajuste_unidades(10.0, 30.0, true, 11.0).unwrap_err();
    assert!(sube.contains("a la baja"), "{sube}");
    let sobre_inicio = validar_ajuste_unidades(10.0, 30.0, true, 31.0).unwrap_err();
    assert!(
        sobre_inicio.contains("se registró con 30"),
        "{sobre_inicio}"
    );
    assert!(validar_ajuste_unidades(10.0, 30.0, true, 10.0)
        .unwrap_err()
        .contains("nada que corregir"));
    // Ni negativos, ni fracciones que no son cuartos, ni NaN, ni una caja cerrada.
    for mal in [-1.0, 0.3, f64::NAN, f64::INFINITY] {
        assert!(
            validar_ajuste_unidades(10.0, 30.0, true, mal).is_err(),
            "{mal}"
        );
    }
    assert!(validar_ajuste_unidades(10.0, 30.0, false, 3.0)
        .unwrap_err()
        .contains("no está en uso"));
}

#[test]
fn con_dos_cajas_se_conserva_lo_que_no_cambia_y_se_reabre_lo_que_cambia_de_lote() {
    // Antes: el programa creía que la caja 11 tenía 30. Se marcaron los 4 primeros desayunos y 2 cenas.
    let antes = pasos(json!([caja(11, "A-1", "2027-06-30", 30.0)]));
    let ina = &antes[0];
    let otro = &antes[1];
    assert_eq!(ina.lotes.len(), 1);
    let hechos: Vec<String> = (0..4)
        .map(|i| clave(ina, i))
        .chain((0..2).map(|i| clave(otro, i)))
        .collect();
    // Después: la caja 11 tenía de verdad 3 y se añade la 12 (misma caducidad): FEFO usa primero la de menos unidades.
    let despues = pasos(json!([
        caja(11, "A-1", "2027-06-30", 3.0),
        caja(12, "A-2", "2027-06-30", 30.0)
    ]));
    assert_eq!(
        despues[0]
            .lotes
            .iter()
            .map(|l| l.lote.as_str())
            .collect::<Vec<_>>(),
        ["A-1", "A-2"]
    );
    let c = conciliar_llenado(&antes, &despues, &hechos, &[]);
    // Los 3 primeros desayunos siguen con A-1 y las cenas no cambian: se conservan.
    let mut esperado: Vec<String> = (0..3).map(|i| clave(ina, i)).collect();
    esperado.extend((0..2).map(|i| clave(otro, i)));
    assert_eq!(c.hechos, esperado);
    // El cuarto desayuno ahora va con la caja nueva: vuelve a pendiente y se dice con qué caja.
    assert_eq!(c.reabiertos.len(), 1);
    let r = &c.reabiertos[0];
    assert_eq!(r.clave, clave(ina, 3));
    assert_eq!(r.nombre, "Inventadol 500 mg");
    assert_eq!(
        r.antes.iter().map(|x| x.lote.as_str()).collect::<Vec<_>>(),
        ["A-1"]
    );
    assert_eq!(
        r.ahora
            .iter()
            .map(|x| (x.envase_id, x.lote.as_str()))
            .collect::<Vec<_>>(),
        [(12, "A-2")]
    );
    assert_eq!(r.fecha, "2026-11-05");
}

#[test]
fn si_la_caja_nueva_caduca_antes_todo_lo_marcado_de_ese_medicamento_se_reabre() {
    let antes = pasos(json!([caja(11, "A-1", "2027-06-30", 30.0)]));
    let hechos: Vec<String> = (0..3).map(|i| clave(&antes[0], i)).collect();
    // FEFO: la nueva caduca antes y pasa delante; ninguno de los alvéolos hechos conserva su lote.
    let despues = pasos(json!([
        caja(11, "A-1", "2027-06-30", 3.0),
        caja(12, "A-2", "2027-03-31", 30.0)
    ]));
    let c = conciliar_llenado(&antes, &despues, &hechos, &[]);
    assert!(c.hechos.is_empty());
    assert_eq!(c.reabiertos.len(), 3);
    assert!(c
        .reabiertos
        .iter()
        .all(|r| r.ahora.iter().all(|x| x.lote == "A-2")));
}

#[test]
fn llenado_por_medicamento_las_lineas_de_otra_caja_se_descartan() {
    let antes = pasos(json!([caja(11, "A-1", "2027-06-30", 30.0)]));
    let ina = &antes[0];
    // Se completó el medicamento entero con la caja 11 (7 líneas) antes de ver que no llegaba.
    let lineas: Vec<String> = (0..7).map(|i| format!("{}:11", clave(ina, i))).collect();
    let hechos: Vec<String> = (0..7).map(|i| clave(ina, i)).collect();
    let despues = pasos(json!([
        caja(11, "A-1", "2027-06-30", 3.0),
        caja(12, "A-2", "2027-06-30", 30.0)
    ]));
    let c = conciliar_llenado(&antes, &despues, &hechos, &lineas);
    assert_eq!(c.lineas_hechas, lineas[..3].to_vec());
    assert_eq!(c.hechos, hechos[..3].to_vec());
    assert_eq!(c.reabiertos.len(), 4);
}

#[test]
fn ante_la_duda_se_reabre() {
    let antes = pasos(json!([caja(11, "A-1", "2027-06-30", 30.0)]));
    let hechos = vec![clave(&antes[0], 0), "basura".to_string()];
    // Sin pasos nuevos (el reparto no se pudo colocar en el mapa): nada se da por puesto.
    let c = conciliar_llenado(&antes, &[], &hechos, &["x:y".to_string()]);
    assert!(c.hechos.is_empty());
    assert!(c.lineas_hechas.is_empty());
    assert_eq!(c.reabiertos.len(), 3);
    // Sin pasos anteriores tampoco se puede comparar.
    let c = conciliar_llenado(&[], &antes, &hechos[..1], &[]);
    assert!(c.hechos.is_empty());
    // Y si nada cambia, todo se conserva.
    let c = conciliar_llenado(&antes, &antes, &hechos[..1], &[]);
    assert_eq!(c.hechos, hechos[..1].to_vec());
    assert!(c.reabiertos.is_empty());
}
