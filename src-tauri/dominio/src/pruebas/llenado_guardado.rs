//! El llenado a medias: huella del reparto, marcas que se aceptan y qué ha cambiado. Datos inventados.
use serde_json::{json, Value};

use crate::llenado::{claves_del_paso, pasos_por_medicamento};
use crate::llenado_guardado::*;
use crate::preparacion::{evaluar_preparacion, ResultadoPreparacion};

const INICIO: &str = "2026-11-02";

fn caja(id: i64, t: i64, lote: &str, u: f64) -> Value {
    json!({ "id": id, "tratamientoId": t, "cn": "700001", "lote": lote, "caducidad": "2027-12-31", "unidadesRestantes": u, "estado": "en_uso" })
}

/// Una semana de «Inventadol» (`dosis` en el desayuno) y «Otrozol» (1 en la cena).
fn evaluar(cajas: Value, dosis: f64, otros: Value) -> ResultadoPreparacion {
    let mut e = json!({
        "desde": INICIO, "dias": 7, "fechaPreparacion": INICIO,
        "momentos": [{ "id": 1, "nombre": "Desayuno", "orden": 1 }, { "id": 3, "nombre": "Cena", "orden": 3 }],
        "tratamientos": [
            { "tratamientoId": 1, "nombre": "Inventadol 500 mg", "envases": cajas,
              "versiones": [{ "vigenteDesde": INICIO, "patron": "diario", "dosis": [{ "momentoId": 1, "unidades": dosis }] }] },
            { "tratamientoId": 2, "nombre": "Otrozol 5 mg", "envases": [caja(21, 2, "B-1", 30.0)],
              "versiones": [{ "vigenteDesde": INICIO, "patron": "diario", "dosis": [{ "momentoId": 3, "unidades": 1 }] }] },
        ],
        "rolValida": "farmaceutico", "consentimiento": true,
    });
    if let (Value::Object(e), Value::Object(o)) = (&mut e, otros) {
        e.extend(o);
    }
    evaluar_preparacion(&serde_json::from_value(e).unwrap())
}

fn nombre(id: i64) -> String {
    if id == 1 {
        "Inventadol 500 mg"
    } else {
        "Otrozol 5 mg"
    }
    .to_string()
}

fn momento(id: i64) -> String {
    if id == 1 { "Desayuno" } else { "Cena" }.to_string()
}

fn tareas(cajas: Value, dosis: f64) -> Vec<TareaLlenado> {
    tareas_de(&evaluar(cajas, dosis, json!({})), &nombre).unwrap()
}

fn normal() -> Vec<TareaLlenado> {
    tareas(json!([caja(11, 1, "A-1", 30.0)]), 1.0)
}

#[test]
fn las_tareas_son_las_mismas_que_marca_la_pantalla() {
    let r = evaluar(json!([caja(11, 1, "A-1", 30.0)]), 1.0, json!({}));
    let mut claves: Vec<String> = pasos_por_medicamento(&r, &|_| None)
        .unwrap()
        .iter()
        .flat_map(claves_del_paso)
        .collect();
    claves.sort();
    let t = normal();
    assert_eq!(t.len(), 14);
    assert_eq!(
        t.iter().map(|x| x.clave.clone()).collect::<Vec<_>>(),
        claves
    );
}

#[test]
fn la_huella_no_cambia_con_lo_que_no_afecta_a_lo_puesto() {
    let h = huella_reparto(&normal());
    assert!(h.starts_with("v1:"));
    // Quedan menos unidades en la caja (pero alcanzan), otra validez, otro rol: el reparto es el mismo.
    assert_eq!(
        h,
        huella_reparto(&tareas(json!([caja(11, 1, "A-1", 8.0)]), 1.0))
    );
    let otra = evaluar(
        json!([caja(11, 1, "A-1", 30.0)]),
        1.0,
        json!({ "diasValidez": 10, "rolValida": "tecnico" }),
    );
    assert_eq!(h, huella_reparto(&tareas_de(&otra, &nombre).unwrap()));
}

#[test]
fn la_huella_cambia_con_la_dosis_la_caja_el_lote_el_nombre_o_el_dia() {
    let h = huella_reparto(&normal());
    let distintas = [
        tareas(json!([caja(11, 1, "A-1", 30.0)]), 0.5),
        tareas(json!([caja(12, 1, "A-1", 30.0)]), 1.0),
        tareas(json!([caja(11, 1, "A-2", 30.0)]), 1.0),
        // Una toma pasa a salir de otra caja a mitad de semana.
        tareas(
            json!([caja(11, 1, "A-1", 3.0), caja(12, 1, "A-2", 30.0)]),
            1.0,
        ),
        {
            let mut t = normal();
            t[0].nombre = "Inventadol 1000 mg".into();
            t
        },
        {
            // El mismo alvéolo para otro día (disposición girada).
            let mut t = normal();
            t[0].fecha = "2026-11-08".into();
            t
        },
        {
            let mut t = normal();
            t[0].cajas[0].caducidad = "2027-06-30".into();
            t
        },
        {
            let mut t = normal();
            t.pop();
            t
        },
    ];
    for (i, t) in distintas.iter().enumerate() {
        assert_ne!(h, huella_reparto(t), "caso {i}");
        assert!(
            !explicar_cambios(&normal(), t, &momento).is_empty(),
            "caso {i}"
        );
    }
    // El orden en que llegan las tareas da igual.
    let mut alreves = normal();
    alreves.reverse();
    assert_eq!(h, huella_reparto(&alreves));
    assert!(explicar_cambios(&normal(), &alreves, &momento).is_empty());
}

fn avance(hechos: &[&str], lineas: &[&str]) -> AvanceLlenado {
    AvanceLlenado {
        hechos: hechos.iter().map(|s| s.to_string()).collect(),
        lineas_hechas: lineas.iter().map(|s| s.to_string()).collect(),
        ..Default::default()
    }
}

#[test]
fn solo_se_guardan_marcas_de_este_reparto() {
    let t = normal();
    let k = t[0].clave.clone();
    let linea = format!("{k}:{}", t[0].cajas[0].envase_id.unwrap());
    assert!(comprobar_avance(&t, &avance(&[&k], &[&linea])).is_ok());
    assert!(comprobar_avance(&t, &AvanceLlenado::default()).is_ok());
    // Un alvéolo que no existe, uno repetido, una línea de otra caja o una pila de otro blíster: no.
    for mal in [
        avance(&["0:99:0:1"], &[]),
        avance(&[&k, &k], &[]),
        avance(&[], &[&format!("{k}:999")]),
        avance(&[], &[&linea, &linea]),
        avance(&[], &[&k]),
        AvanceLlenado {
            pila: vec![PasoDeshacer {
                tratamiento_id: 1,
                lineas: vec![],
                claves: vec!["0:0:0:77".into()],
            }],
            ..Default::default()
        },
    ] {
        assert!(comprobar_avance(&t, &mal).is_err(), "{mal:?}");
    }
}

#[test]
fn con_solo_una_parte_de_una_toma_puesta_el_blister_ya_esta_a_medias() {
    assert!(!AvanceLlenado::default().con_marcas());
    assert!(avance(&["0:0:0:1"], &[]).con_marcas());
    assert!(avance(&[], &["0:0:0:1:11"]).con_marcas());
}

#[test]
fn se_explica_que_ha_cambiado() {
    let antes = normal();
    let dosis = explicar_cambios(
        &antes,
        &tareas(json!([caja(11, 1, "A-1", 30.0)]), 0.5),
        &momento,
    );
    assert_eq!(dosis.len(), 1);
    assert!(
        dosis[0].contains("Inventadol 500 mg: la pauta ha cambiado desde el 02/11/2026"),
        "{dosis:?}"
    );
    let cajas = explicar_cambios(
        &antes,
        &tareas(json!([caja(12, 1, "A-2", 30.0)]), 1.0),
        &momento,
    );
    assert_eq!(
        cajas,
        ["Inventadol 500 mg: han cambiado las cajas. Se llenaba con lote A-1 y ahora toca lote A-2."]
    );
    // Mismos medicamentos y cajas en otro sitio del blíster.
    let mut girado = normal();
    for t in &mut girado {
        t.clave = format!("9{}", t.clave);
    }
    let g = explicar_cambios(&antes, &girado, &momento);
    assert!(
        g.len() == 1 && g[0].contains("orden de los alvéolos"),
        "{g:?}"
    );
}

#[test]
fn una_toma_que_ninguna_caja_cubre_tambien_es_una_tarea() {
    let r = evaluar(json!([caja(11, 1, "A-1", 3.0)]), 1.0, json!({}));
    let t = tareas_de(&r, &nombre).unwrap();
    assert_eq!(t.len(), 14);
    assert_eq!(
        t.iter()
            .filter(|x| x.cajas.iter().any(|c| c.envase_id.is_none()))
            .count(),
        4
    );
}
