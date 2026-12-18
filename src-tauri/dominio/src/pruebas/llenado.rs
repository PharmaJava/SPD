//! Llenado por medicamento: completar un medicamento da por puestas EXACTAMENTE las tomas de la pauta del periodo,
//! con el lote del reparto. Datos inventados.
use std::collections::HashMap;

use serde_json::json;

use crate::calendario_pauta::tomas_del_periodo;
use crate::llenado::*;
use crate::preparacion::{evaluar_preparacion, ResultadoPreparacion};
use crate::tipos::Pauta;

const INICIO: &str = "2026-11-02";

fn pauta_a() -> serde_json::Value {
    // 1 en el desayuno y ½ en la cena, a diario.
    json!({ "vigenteDesde": INICIO, "patron": "diario", "dosis": [{ "momentoId": 1, "unidades": 1 }, { "momentoId": 3, "unidades": 0.5 }] })
}
fn pauta_b() -> serde_json::Value {
    json!({ "vigenteDesde": INICIO, "patron": "dias_semana", "diasSemana": [1, 4], "dosis": [{ "momentoId": 2, "unidades": 2 }] })
}

fn evaluar(dias: i64, cajas_a: serde_json::Value) -> ResultadoPreparacion {
    let e = json!({
        "desde": INICIO, "dias": dias, "fechaPreparacion": INICIO,
        "momentos": [{ "id": 1, "nombre": "Desayuno", "orden": 1 }, { "id": 2, "nombre": "Comida", "orden": 2 }, { "id": 3, "nombre": "Cena", "orden": 3 }],
        "tratamientos": [
            { "tratamientoId": 1, "nombre": "Inventadol 500 mg", "versiones": [pauta_a()], "envases": cajas_a },
            { "tratamientoId": 2, "nombre": "Otrozol 5 mg", "versiones": [pauta_b()],
              "envases": [{ "id": 21, "tratamientoId": 2, "cn": "700002", "lote": "B-1", "caducidad": "2027-12-31", "unidadesRestantes": 30, "estado": "en_uso" }] },
        ],
        "rolValida": "farmaceutico", "consentimiento": true,
    });
    let r = evaluar_preparacion(&serde_json::from_value(e).unwrap());
    assert!(r.validable, "{:?}", r.bloqueos);
    r
}

fn cn_de(id: i64) -> Option<String> {
    Some(if id < 20 { "700001" } else { "700002" }.to_string())
}

fn caja_a(id: i64, lote: &str, u: f64) -> serde_json::Value {
    json!({ "id": id, "tratamientoId": 1, "cn": "700001", "lote": lote, "caducidad": "2027-06-30", "unidadesRestantes": u, "estado": "en_uso" })
}

#[test]
fn completar_un_medicamento_cubre_exactamente_las_tomas_de_su_pauta() {
    let r = evaluar(14, json!([caja_a(11, "A-1", 60.0)]));
    let pasos = pasos_por_medicamento(&r, &cn_de).unwrap();
    assert_eq!(pasos.len(), 2);
    for (paso, pauta) in pasos.iter().zip([pauta_a(), pauta_b()]) {
        let p: Pauta = serde_json::from_value(pauta).unwrap();
        let tomas = tomas_del_periodo(&p, INICIO, "2026-11-15").unwrap();
        // Por (día, momento), la suma de lo que se pone es lo que pide la pauta: ni una toma de más ni de menos.
        let mut puesto: HashMap<(String, i64), f64> = HashMap::new();
        for c in &paso.celdas {
            *puesto.entry((c.fecha.clone(), c.momento_id)).or_default() += c.unidades;
        }
        assert_eq!(puesto.len(), tomas.len(), "{}", paso.nombre);
        for t in &tomas {
            assert_eq!(puesto[&(t.fecha.clone(), t.momento_id)], t.unidades);
        }
        // Y cada celda es la del mapa para ese día y momento.
        for c in &paso.celdas {
            let u =
                crate::disposicion_blister::ubicar_toma(&r.mapas, &c.fecha, c.momento_id).unwrap();
            assert_eq!(
                (u.mapa.indice, u.celda.fila, u.celda.columna),
                (c.mapa, c.fila, c.columna)
            );
        }
        // Las claves que se dan por hechas son una por celda.
        assert_eq!(claves_del_paso(paso).len(), tomas.len());
    }
    assert_eq!(pasos[0].resumen, "1 × 14 · 0,5 × 14");
    assert_eq!(pasos[1].resumen, "2 × 4");
    assert_eq!(pasos[0].unidades_total, 21.0);
    // 14 días: dos tarjetas semanales.
    let mapas: std::collections::HashSet<usize> = pasos[0].celdas.iter().map(|c| c.mapa).collect();
    assert_eq!(mapas.len(), 2);
}

#[test]
fn con_dos_cajas_cada_celda_lleva_el_lote_del_reparto() {
    // La primera caja sólo tiene 4 unidades: el resto sale de la segunda.
    let r = evaluar(7, json!([caja_a(11, "A-1", 4.0), caja_a(12, "A-2", 30.0)]));
    let pasos = pasos_por_medicamento(&r, &cn_de).unwrap();
    let p = &pasos[0];
    assert_eq!(p.lotes.len(), 2);
    for c in &p.celdas {
        let l = r
            .lineas_reparto
            .iter()
            .find(|l| {
                l.fecha == c.fecha && l.momento_id == c.momento_id && l.envase_id == c.envase_id
            })
            .unwrap();
        assert_eq!(l.lote, c.lote);
        assert_eq!(l.unidades, c.unidades);
    }
    let del_primero: f64 = p
        .celdas
        .iter()
        .filter(|c| c.envase_id == 11)
        .map(|c| c.unidades)
        .sum();
    assert_eq!(del_primero, 4.0);
    assert_eq!(
        p.lotes.iter().map(|l| l.cn.as_str()).collect::<Vec<_>>(),
        ["700001", "700001"]
    );
}

#[test]
fn la_caja_escaneada_se_comprueba_por_cn_lote_y_caducidad() {
    let r = evaluar(7, json!([caja_a(11, "A-1", 30.0)]));
    let pasos = pasos_por_medicamento(&r, &cn_de).unwrap();
    let leida = |cn: Option<&str>, lote: Option<&str>, cad: Option<&str>| CajaLeida {
        cn: cn.map(str::to_string),
        lote: lote.map(str::to_string),
        caducidad: cad.map(str::to_string),
    };
    assert_eq!(
        comprobar_caja_escaneada(
            &pasos[0],
            &leida(Some("700001"), Some("a1"), Some("2027-06-30"))
        ),
        Ok(11)
    );
    for l in [
        leida(Some("700002"), Some("A-1"), Some("2027-06-30")), // otro medicamento
        leida(Some("700001"), Some("A-2"), Some("2027-06-30")), // otro lote
        leida(Some("700001"), Some("A-1"), Some("2027-07-31")), // otra caducidad
        leida(None, Some("A-1"), Some("2027-06-30")),
        leida(Some("700001"), None, Some("2027-06-30")),
        leida(Some("700001"), Some("A-1"), None),
    ] {
        assert!(comprobar_caja_escaneada(&pasos[0], &l).is_err(), "{l:?}");
    }
    // La caja de un medicamento no vale para otro.
    assert!(comprobar_caja_escaneada(
        &pasos[1],
        &leida(Some("700001"), Some("A-1"), Some("2027-06-30"))
    )
    .is_err());
}

#[test]
fn cantidades_como_se_leen_en_la_mesa() {
    assert_eq!(cantidad_corta(2.0), "2");
    assert_eq!(cantidad_corta(0.5), "½");
    assert_eq!(cantidad_corta(1.5), "1½");
    assert_eq!(cantidad_corta(0.25), "¼");
    assert_eq!(cantidad_corta(2.75), "2¾");
    assert_eq!(cantidad_corta(0.3), "0,3");
}

#[test]
fn el_indicador_nulo_no_hace_nada_y_no_falla() {
    let mut i = IndicadorNulo;
    assert!(i.iluminar(&[]).is_ok());
    assert!(i.apagar().is_ok());
}

#[test]
fn prerrevision_cada_alveolo_suma_exactamente_la_pauta_de_todos_los_medicamentos() {
    // Con un tercer medicamento de ½ en la cena: la cena del día lleva ½ + ½ = 1 y la comida de lunes y jueves, 2.
    let e = json!({
        "desde": INICIO, "dias": 14, "fechaPreparacion": INICIO,
        "momentos": [{ "id": 1, "nombre": "Desayuno", "orden": 1 }, { "id": 2, "nombre": "Comida", "orden": 2 }, { "id": 3, "nombre": "Cena", "orden": 3 }],
        "tratamientos": [
            { "tratamientoId": 1, "nombre": "Inventadol 500 mg", "versiones": [pauta_a()], "envases": [caja_a(11, "A-1", 4.0), caja_a(12, "A-2", 60.0)] },
            { "tratamientoId": 2, "nombre": "Otrozol 5 mg", "versiones": [pauta_b()],
              "envases": [{ "id": 21, "tratamientoId": 2, "cn": "700002", "lote": "B-1", "caducidad": "2027-12-31", "unidadesRestantes": 30, "estado": "en_uso" }] },
            { "tratamientoId": 3, "nombre": "Terciol 10 mg",
              "versiones": [{ "vigenteDesde": INICIO, "patron": "diario", "dosis": [{ "momentoId": 3, "unidades": 0.5 }] }],
              "envases": [{ "id": 31, "tratamientoId": 3, "cn": "700003", "lote": "C-1", "caducidad": "2027-12-31", "unidadesRestantes": 30, "estado": "en_uso" }] },
        ],
        "rolValida": "farmaceutico", "consentimiento": true,
    });
    let r = evaluar_preparacion(&serde_json::from_value(e).unwrap());
    assert!(r.validable, "{:?}", r.bloqueos);
    let totales = totales_por_alveolo(&r).unwrap();
    // Lo esperado se calcula de las PAUTAS (no del reparto): suma de tomas de todos los medicamentos por día y momento.
    let mut esperado: HashMap<(String, i64), f64> = HashMap::new();
    for pauta in [
        pauta_a(),
        pauta_b(),
        json!({ "vigenteDesde": INICIO, "patron": "diario", "dosis": [{ "momentoId": 3, "unidades": 0.5 }] }),
    ] {
        let p: Pauta = serde_json::from_value(pauta).unwrap();
        for t in tomas_del_periodo(&p, INICIO, "2026-11-15").unwrap() {
            *esperado.entry((t.fecha.clone(), t.momento_id)).or_default() += t.unidades;
        }
    }
    assert_eq!(totales.len(), esperado.len());
    for ((fecha, momento), u) in &esperado {
        let c = crate::disposicion_blister::ubicar_toma(&r.mapas, fecha, *momento).unwrap();
        let t = totales
            .iter()
            .find(|t| (t.mapa, t.fila, t.columna) == (c.mapa.indice, c.celda.fila, c.celda.columna))
            .unwrap();
        assert_eq!(t.unidades, *u, "{fecha} {momento}");
        assert_eq!(t.cantidad, cantidad_corta(*u));
    }
    let cena = totales.iter().filter(|t| t.cantidad == "1").count();
    assert!(cena >= 14, "las cenas (½ + ½) suman 1");
    assert!(totales.iter().any(|t| t.cantidad == "2"));
    // Dos semanas: totales en los dos blísteres.
    assert!(totales.iter().any(|t| t.mapa == 0) && totales.iter().any(|t| t.mapa == 1));
}
