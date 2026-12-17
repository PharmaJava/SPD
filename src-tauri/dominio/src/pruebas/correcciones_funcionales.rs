//! Partes de dominio de `tests/correcciones-funcionales.test.ts`: «1 (dominio)» y «4 (dominio)». La «17 (dominio)»
//! está en `aptitud_spd.rs`; las de servicios, en `spd-servicios` (clínica, preparación y sistema).
use std::collections::HashSet;

use serde_json::{json, Value};

use crate::calendario_pauta::{validar_pauta, MAX_UNIDADES_POR_TOMA};
use crate::entrada_envase::{
    validar_entrada_envase, ContextoEntrada, EntradaEnvase, MAX_UNIDADES_ENVASE,
};
use crate::preparacion::{evaluar_preparacion, EntradaPreparacion};
use crate::tipos::Pauta;

fn entrada(medicamentos: Option<Value>) -> EntradaPreparacion {
    let mut v = json!({
        "desde": "2026-11-03", "dias": 7, "fechaPreparacion": "2026-11-02",
        "momentos": [{ "id": 1, "nombre": "Desayuno", "orden": 1 }],
        "rolValida": "farmaceutico", "consentimiento": true,
        "tratamientos": [{ "tratamientoId": 1, "nombre": "Metformina",
            "versiones": [{ "vigenteDesde": "2026-01-01", "patron": "diario", "dosis": [{ "momentoId": 1, "unidades": 1 }] }],
            "envases": [{ "id": 1, "tratamientoId": 1, "cn": "654321", "lote": "L1", "caducidad": "2028-01-31", "unidadesRestantes": 28, "estado": "en_uso" }] }],
    });
    if let Some(m) = medicamentos {
        v["medicamentos"] = m;
    }
    serde_json::from_value(v).expect("entrada")
}

fn codigos(e: &EntradaPreparacion) -> Vec<String> {
    evaluar_preparacion(e)
        .bloqueos
        .iter()
        .map(|b| {
            serde_json::to_value(&b.codigo)
                .unwrap()
                .as_str()
                .unwrap()
                .to_string()
        })
        .collect()
}

#[test]
fn c1_dominio_todo_cn_usado_tiene_que_constar_como_confirmado_un_cn_ausente_de_la_lista_bloquea() {
    assert_eq!(
        codigos(&entrada(None)),
        Vec::<String>::new(),
        "sin lista no se comprueba (sólo pruebas)"
    );
    assert_eq!(
        codigos(&entrada(Some(
            json!([{ "cn": "654321", "nombre": "Metformina", "descripcionConfirmada": true }])
        ))),
        Vec::<String>::new()
    );
    assert_eq!(
        codigos(&entrada(Some(
            json!([{ "cn": "654321", "nombre": "Metformina", "descripcionConfirmada": false }])
        ))),
        ["DESCRIPCION_FISICA_SIN_CONFIRMAR"]
    );
    assert_eq!(
        codigos(&entrada(Some(json!([])))),
        ["DESCRIPCION_FISICA_SIN_CONFIRMAR"],
        "ante la duda, bloquea"
    );
}

#[test]
fn c4_dominio_el_tope_de_unidades_por_caja_y_por_toma() {
    let ctx = ContextoEntrada {
        cn_conocidos: HashSet::from(["712729".to_string()]),
        ..Default::default()
    };
    let caja = |unidades: f64| {
        validar_entrada_envase(
            &EntradaEnvase {
                cn: "712729".into(),
                lote: Some("L1".into()),
                caducidad: Some("2027-12-31".into()),
                unidades,
                hoy: "2026-11-02".into(),
                ..Default::default()
            },
            &ctx,
        )
        .unwrap()
    };
    assert!(caja(MAX_UNIDADES_ENVASE).ok);
    assert!(caja(MAX_UNIDADES_ENVASE + 1.0)
        .bloqueos
        .iter()
        .any(|b| b.codigo == "UNIDADES_EXCESIVAS"));
    let pauta = |unidades: f64| -> Pauta {
        serde_json::from_value(json!({ "vigenteDesde": "2026-01-01", "patron": "diario", "dosis": [{ "momentoId": 1, "unidades": unidades }] }))
            .unwrap()
    };
    assert_eq!(
        validar_pauta(&pauta(MAX_UNIDADES_POR_TOMA)),
        Vec::<String>::new()
    );
    assert!(validar_pauta(&pauta(MAX_UNIDADES_POR_TOMA + 0.25))
        .iter()
        .any(|x| x.contains("máximo razonable")));
    assert!(validar_pauta(&pauta(1000.0))
        .iter()
        .any(|x| x.contains("máximo razonable")));
    assert!(!validar_pauta(&pauta(0.0)).is_empty());
    assert!(!validar_pauta(&pauta(0.3)).is_empty());
}
