//! Traducción de `tests/preparacion.test.ts`.
//!
//! Las entradas se escriben como JSON (igual que los literales del TS) y se deserializan a `EntradaPreparacion`.
//! Lo que en el TS eran valores imposibles en Rust (`null` como entrada, `undefined` en un campo obligatorio, un
//! rol o una disposición desconocidos) se comprueba que NO llega al dominio: lo rechaza la deserialización.
use std::collections::{HashMap, HashSet};

use serde_json::{json, Value};

use crate::caducidad_spd::LimitadaPor;
use crate::calendario_pauta::{tomas_del_periodo, tomas_del_periodo_versiones};
use crate::disposicion_blister::ubicar_toma;
use crate::documentos::{
    estado_consentimientos, ConsentimientoFirmado, OpcionesEstadoConsentimientos, PlantillaVigente,
};
use crate::preparacion::{
    bloqueos_para_mostrar, evaluar_preparacion, Bloqueo, CodigoAviso, CodigoBloqueo,
    EntradaPreparacion, ResultadoPreparacion, UnidadesParaMostrar,
};
use crate::tipos::{Pauta, TomaDia};

// ───────────────────────── datos comunes (mismos que tests/integracion.test.ts) ─────────────────────────
const INICIO: &str = "2026-11-04"; // miércoles
const FIN_14: &str = "2026-11-17";
const PREPARACION: &str = "2026-11-04"; // el día de preparación cuenta como primer día de validez

fn momentos() -> Value {
    json!([
        { "id": 1, "nombre": "Desayuno", "orden": 1 },
        { "id": 2, "nombre": "Comida", "orden": 2 },
        { "id": 3, "nombre": "Cena", "orden": 3 },
    ])
}

fn sumar(f: &str, n: i64) -> String {
    let d = chrono::NaiveDate::parse_from_str(f, "%Y-%m-%d").unwrap() + chrono::Duration::days(n);
    d.format("%Y-%m-%d").to_string()
}

fn cuartos(xs: impl Iterator<Item = f64>) -> f64 {
    xs.map(|u| crate::js::round_js(u * 4.0)).sum::<f64>() / 4.0
}

fn codigos(r: &ResultadoPreparacion) -> Vec<&'static str> {
    r.bloqueos.iter().map(|b| b.codigo.as_str()).collect()
}

/// `{ ...a, ...b }` de JS sobre objetos JSON.
fn con(a: &Value, b: Value) -> Value {
    let mut r = a.clone();
    for (k, v) in b.as_object().expect("objeto").iter() {
        r[k] = v.clone();
    }
    r
}

fn caja(id: i64, trat: i64, lote: &str, cad: &str, u: f64) -> Value {
    json!({ "id": id, "tratamientoId": trat, "cn": "712729", "lote": lote, "caducidad": cad, "unidadesRestantes": u, "estado": "en_uso" })
}

fn pauta_metformina() -> Value {
    json!({ "vigenteDesde": INICIO, "patron": "diario", "dosis": [{ "momentoId": 1, "unidades": 1.5 }, { "momentoId": 3, "unidades": 1 }] })
}
fn pauta_alendronato() -> Value {
    json!({ "vigenteDesde": INICIO, "patron": "dias_semana", "diasSemana": [1], "dosis": [{ "momentoId": 1, "unidades": 1 }] })
}
fn pauta_ciclo() -> Value {
    json!({ "vigenteDesde": INICIO, "patron": "ciclo", "cicloOn": 5, "cicloOff": 2, "fechaAncla": INICIO, "dosis": [{ "momentoId": 3, "unidades": 1 }] })
}

fn p(v: Value) -> Pauta {
    serde_json::from_value(v).expect("pauta")
}

fn medicamentos_a() -> Vec<Value> {
    vec![
        json!({ "tratamientoId": 1, "nombre": "Metformina 850 mg", "versiones": [pauta_metformina()],
            "envases": [caja(11, 1, "M-A", "2027-02-28", 12.0), caja(12, 1, "M-B", "2026-12-31", 8.5), caja(13, 1, "M-C", "2028-01-31", 20.0)] }),
        json!({ "tratamientoId": 2, "nombre": "Alendronato 70 mg", "versiones": [pauta_alendronato()], "envases": [caja(21, 2, "AL1", "2027-11-30", 4.0)] }),
        json!({ "tratamientoId": 3, "nombre": "Ciclo 5+2", "versiones": [pauta_ciclo()], "envases": [caja(31, 3, "CI1", "2027-09-30", 30.0)] }),
    ]
}

/// Entrada completa y válida; `o` la modifica.
fn entrada(o: Value) -> Value {
    con(
        &json!({ "desde": INICIO, "dias": 14, "fechaPreparacion": PREPARACION, "momentos": momentos(),
            "tratamientos": medicamentos_a(), "rolValida": "farmaceutico", "consentimiento": true }),
        o,
    )
}
fn solo(t: Value, o: Value) -> Value {
    entrada(con(&json!({ "tratamientos": [t] }), o))
}

fn leer(v: &Value) -> Result<EntradaPreparacion, serde_json::Error> {
    serde_json::from_value(v.clone())
}

fn evaluar(v: Value) -> ResultadoPreparacion {
    evaluar_preparacion(&leer(&v).expect("entrada"))
}

fn bl(r: &ResultadoPreparacion) -> String {
    serde_json::to_string(&r.bloqueos).unwrap()
}

fn v1() -> Value {
    json!({ "vigenteDesde": INICIO, "vigenteHasta": "2026-11-10", "patron": "diario", "dosis": [{ "momentoId": 1, "unidades": 1 }] })
}
fn v2() -> Value {
    json!({ "vigenteDesde": "2026-11-11", "patron": "diario", "dosis": [{ "momentoId": 1, "unidades": 1 }, { "momentoId": 3, "unidades": 0.5 }] })
}

fn diario(u: f64) -> Value {
    json!({ "vigenteDesde": INICIO, "patron": "diario", "dosis": [{ "momentoId": 1, "unidades": u }] })
}

// ═════════════════════════ tomasDelPeriodoVersiones ═════════════════════════

#[test]
fn versiones_una_sola_version_equivale_a_tomas_del_periodo() {
    assert_eq!(
        tomas_del_periodo_versiones(&[p(pauta_metformina())], INICIO, FIN_14).unwrap(),
        tomas_del_periodo(&p(pauta_metformina()), INICIO, FIN_14).unwrap()
    );
}

#[test]
fn versiones_cambio_a_mitad_de_periodo_una_sola_pauta_por_dia_21_y_no_28() {
    let v1 = p(diario(1.0)); // sin vigenteHasta
    let v2 = p(
        json!({ "vigenteDesde": "2026-11-11", "patron": "diario", "dosis": [{ "momentoId": 1, "unidades": 2 }] }),
    );
    let t = tomas_del_periodo_versiones(&[v1, v2], INICIO, FIN_14).unwrap();
    assert_eq!(cuartos(t.iter().map(|x| x.unidades)), 21.0);
    assert_eq!(t.len(), 14); // sin duplicar días
    assert_eq!(t.iter().map(|x| &x.fecha).collect::<HashSet<_>>().len(), 14);
    assert!(t
        .iter()
        .filter(|x| x.fecha.as_str() < "2026-11-11")
        .all(|x| x.unidades == 1.0));
    assert!(t
        .iter()
        .filter(|x| x.fecha.as_str() >= "2026-11-11")
        .all(|x| x.unidades == 2.0));
}

#[test]
fn versiones_el_orden_de_la_lista_no_importa_manda_la_vigente_desde_mas_reciente() {
    let v1 = p(diario(1.0));
    let v2 = p(
        json!({ "vigenteDesde": "2026-11-11", "patron": "diario", "dosis": [{ "momentoId": 1, "unidades": 2 }] }),
    );
    assert_eq!(
        tomas_del_periodo_versiones(&[v2.clone(), v1.clone()], INICIO, FIN_14).unwrap(),
        tomas_del_periodo_versiones(&[v1, v2], INICIO, FIN_14).unwrap()
    );
}

#[test]
fn versiones_hueco_entre_versiones_sin_tomas_esos_dias() {
    let a = p(
        json!({ "vigenteDesde": INICIO, "vigenteHasta": "2026-11-06", "patron": "diario", "dosis": [{ "momentoId": 1, "unidades": 1 }] }),
    );
    let b = p(
        json!({ "vigenteDesde": "2026-11-09", "patron": "diario", "dosis": [{ "momentoId": 1, "unidades": 1 }] }),
    );
    let f: Vec<String> = tomas_del_periodo_versiones(&[a, b], INICIO, "2026-11-10")
        .unwrap()
        .into_iter()
        .map(|x| x.fecha)
        .collect();
    assert_eq!(
        f,
        [
            "2026-11-04",
            "2026-11-05",
            "2026-11-06",
            "2026-11-09",
            "2026-11-10"
        ]
    );
}

#[test]
fn versiones_sin_versiones_o_ninguna_vigente_devuelve_vacio() {
    assert_eq!(
        tomas_del_periodo_versiones(&[], INICIO, FIN_14).unwrap(),
        Vec::<TomaDia>::new()
    );
    let futura = p(
        json!({ "vigenteDesde": "2027-01-01", "patron": "diario", "dosis": [{ "momentoId": 1, "unidades": 1 }] }),
    );
    assert_eq!(
        tomas_del_periodo_versiones(&[futura], INICIO, FIN_14).unwrap(),
        Vec::<TomaDia>::new()
    );
}

#[test]
fn versiones_respeta_los_errores_existentes_rango_invertido_mas_de_366_dias_fechas_pauta_mala() {
    let v1 = [p(v1())];
    assert!(tomas_del_periodo_versiones(&v1, "2026-11-10", "2026-11-04")
        .unwrap_err()
        .contains("invertido"));
    assert!(tomas_del_periodo_versiones(&v1, "2026-01-01", "2027-01-02")
        .unwrap_err()
        .contains("máximo"));
    assert!(tomas_del_periodo_versiones(&[], "2026-01-01", "2026-12-31").is_ok()); // 365 días
    assert!(tomas_del_periodo_versiones(&v1, "2026-02-30", "2026-03-05")
        .unwrap_err()
        .contains("fecha"));
    let mala = p(
        json!({ "vigenteDesde": INICIO, "patron": "dias_semana", "dosis": [{ "momentoId": 1, "unidades": 1 }] }),
    );
    assert!(tomas_del_periodo_versiones(&[mala], INICIO, FIN_14)
        .unwrap_err()
        .contains("Pauta no válida"));
    // `tomasDelPeriodoVersiones('x')`: en Rust una lista que no es lista no llega (no deserializa).
    assert!(serde_json::from_value::<Vec<Pauta>>(json!("x")).is_err());
}

#[test]
fn versiones_si_precisa_nunca_toca_y_una_version_cambia_el_patron_a_mitad() {
    let a = p(
        json!({ "vigenteDesde": INICIO, "vigenteHasta": "2026-11-10", "patron": "si_precisa", "dosis": [{ "momentoId": 1, "unidades": 1 }] }),
    );
    let b = p(
        json!({ "vigenteDesde": "2026-11-11", "patron": "dias_semana", "diasSemana": [1], "dosis": [{ "momentoId": 1, "unidades": 1 }] }),
    );
    let f: Vec<String> = tomas_del_periodo_versiones(&[a, b], INICIO, FIN_14)
        .unwrap()
        .into_iter()
        .map(|x| x.fecha)
        .collect();
    assert_eq!(f, ["2026-11-16"]);
}

// ═════════════════════════ (a) escenario completo ═════════════════════════

#[test]
fn a_preparacion_completa_validable_47_unidades_mapas_caducidad_14_dias() {
    let r = evaluar(entrada(json!({})));
    assert!(r.validable, "{}", bl(&r));
    assert_eq!(r.bloqueos, Vec::<Bloqueo>::new());
    assert_eq!(r.unidades_esperadas, 47.0);
    assert_eq!(r.unidades_asignadas, 47.0);
    assert_eq!(r.mapas.len(), 2);
    assert_eq!(r.fin_periodo.as_deref(), Some(FIN_14));
    let c = r.caducidad_spd.as_ref().unwrap();
    assert!(c.ok);
    assert_eq!(c.caducidad_spd.as_deref(), Some("2026-11-17"));
    assert_eq!(c.limitada_por, Some(LimitadaPor::Validez));
    assert!(!c.fuera_de_estandar);
    assert!(r.aparte.is_empty());
    assert!(r.faltantes.is_empty());
}

#[test]
fn a_tomas_por_medicamento_35_2_y_10_unidades() {
    let r = evaluar(entrada(json!({})));
    let por = |id: i64| {
        cuartos(
            r.tomas
                .iter()
                .filter(|t| t.tratamiento_id == id)
                .map(|t| t.unidades),
        )
    };
    assert_eq!([por(1), por(2), por(3)], [35.0, 2.0, 10.0]);
    let f: Vec<&str> = r
        .tomas
        .iter()
        .filter(|t| t.tratamiento_id == 2)
        .map(|t| t.fecha.as_str())
        .collect();
    assert_eq!(f, ["2026-11-09", "2026-11-16"]);
    let por_linea = |id: i64| {
        cuartos(
            r.lineas_reparto
                .iter()
                .filter(|l| l.tratamiento_id == id)
                .map(|l| l.unidades),
        )
    };
    assert_eq!(
        [por_linea(1), por_linea(2), por_linea(3)],
        [35.0, 2.0, 10.0]
    );
}

#[test]
fn a_invariante_cada_toma_tiene_celda_en_el_mapa_en_los_dos_modos_de_inicio() {
    for inicio_dia in ["convencional", "cronologico"] {
        let r = evaluar(entrada(
            json!({ "disposicion": { "inicioDia": inicio_dia } }),
        ));
        assert!(r.validable, "{inicio_dia}: {}", bl(&r));
        for t in &r.tomas {
            assert!(
                ubicar_toma(&r.mapas, &t.fecha, t.momento_id).is_some(),
                "{inicio_dia}: {} m{}",
                t.fecha,
                t.momento_id
            );
        }
        let usadas = r
            .mapas
            .iter()
            .flat_map(|m| m.celdas.iter().filter(|c| c.usada))
            .count();
        assert_eq!(usadas, 14 * 3);
    }
}

#[test]
fn a_fefo_entre_tres_lotes_y_dos_tomas_con_dos_lotes_avisadas() {
    let r = evaluar(solo(medicamentos_a()[0].clone(), json!({})));
    let mut por_caja: HashMap<i64, f64> = HashMap::new();
    for l in &r.lineas_reparto {
        *por_caja.entry(l.envase_id).or_insert(0.0) += l.unidades;
    }
    assert_eq!(por_caja[&12], 8.5);
    assert_eq!(por_caja[&11], 12.0);
    assert_eq!(por_caja[&13], 14.5);
    assert_eq!(
        r.avisos
            .iter()
            .filter(|a| a.codigo == CodigoAviso::TomaDosLotes)
            .count(),
        2
    );
    assert!(r.validable);
}

#[test]
fn a_cada_linea_del_reparto_lleva_lote_y_caducidad_de_su_caja() {
    let r = evaluar(entrada(json!({})));
    let cajas: HashMap<i64, Value> = medicamentos_a()
        .iter()
        .flat_map(|t| t["envases"].as_array().unwrap().clone())
        .map(|e| (e["id"].as_i64().unwrap(), e))
        .collect();
    assert!(!r.lineas_reparto.is_empty());
    for l in &r.lineas_reparto {
        let c = &cajas[&l.envase_id];
        assert_eq!(l.lote, c["lote"].as_str().unwrap());
        assert_eq!(l.caducidad, c["caducidad"].as_str().unwrap());
    }
}

#[test]
fn a_avisos_de_pauta_semanal_y_fracciones_sin_repetirse() {
    let r = evaluar(entrada(json!({})));
    let textos: Vec<&str> = r
        .avisos
        .iter()
        .filter(|a| a.codigo == CodigoAviso::PautaAviso)
        .map(|a| a.texto.as_str())
        .collect();
    assert!(textos
        .iter()
        .any(|t| t.contains("Alendronato") && t.contains("PAUTA SEMANAL")));
    assert!(textos
        .iter()
        .any(|t| t.contains("Metformina") && t.contains("fracciones")));
    assert!(textos
        .iter()
        .any(|t| t.contains("Ciclo") && t.contains("ciclos")));
    assert_eq!(textos.iter().collect::<HashSet<_>>().len(), textos.len());
}

// ═════════════════════════ (b) cambio de pauta ═════════════════════════

#[test]
fn b_cambio_de_pauta_a_mitad_de_periodo_17_5_unidades_validable() {
    let t = json!({ "tratamientoId": 1, "nombre": "Cambio", "versiones": [v1(), v2()], "envases": [caja(1, 1, "X1", "2027-06-30", 20.0)] });
    let r = evaluar(solo(t, json!({})));
    assert_eq!(r.unidades_esperadas, 17.5);
    assert_eq!(r.unidades_asignadas, 17.5);
    assert_eq!(r.tomas.iter().filter(|x| x.momento_id == 3).count(), 7);
    assert!(r.validable, "{}", bl(&r));
}

#[test]
fn b_version_antigua_sin_vigente_hasta_la_suma_por_dias_cuadra_21_no_28() {
    let v2 = json!({ "vigenteDesde": "2026-11-11", "patron": "diario", "dosis": [{ "momentoId": 1, "unidades": 2 }] });
    let t = json!({ "tratamientoId": 1, "nombre": "Mínimo", "versiones": [diario(1.0), v2], "envases": [caja(1, 1, "X", "2027-06-30", 21.0)] });
    let r = evaluar(solo(t.clone(), json!({})));
    assert_eq!(r.unidades_esperadas, 21.0);
    assert_eq!(r.unidades_asignadas, 21.0);
    assert!(r.validable, "{}", bl(&r));
    // con 21 unidades justas; si se contara 28 faltarían 7
    let corta = evaluar(solo(
        con(
            &t,
            json!({ "envases": [caja(1, 1, "X", "2027-06-30", 20.0)] }),
        ),
        json!({}),
    ));
    assert_eq!(
        serde_json::to_value(&corta.faltantes).unwrap(),
        json!([{ "tratamientoId": 1, "nombre": "Mínimo", "faltan": 1.0 }])
    );
}

#[test]
fn b_una_pauta_invalida_en_una_version_que_se_usa_bloquea_sin_lanzar() {
    let mala = json!({ "vigenteDesde": "2026-11-11", "patron": "cada_n_dias", "dosis": [{ "momentoId": 1, "unidades": 1 }] });
    let t = json!({ "tratamientoId": 1, "nombre": "Mala", "versiones": [v1(), mala], "envases": [caja(1, 1, "X", "2027-06-30", 50.0)] });
    let r = evaluar(solo(t, json!({})));
    assert!(!r.validable);
    assert!(codigos(&r).contains(&"PAUTA_INVALIDA"));
    assert!(r
        .bloqueos
        .iter()
        .find(|b| b.codigo == CodigoBloqueo::PautaInvalida)
        .unwrap()
        .texto
        .contains("Mala"));
}

// ═════════════════════════ (c) caducidad de cajas ═════════════════════════

fn metformina_con_12_caducando() -> Value {
    let m = &medicamentos_a()[0];
    let envases: Vec<Value> = m["envases"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| {
            if e["id"] == 12 {
                con(e, json!({ "caducidad": "2026-11-10" }))
            } else {
                e.clone()
            }
        })
        .collect();
    con(m, json!({ "envases": envases }))
}

#[test]
fn c_caja_que_caduca_a_mitad_del_periodo_se_excluye_avisa_y_faltan_3() {
    let r = evaluar(solo(metformina_con_12_caducando(), json!({})));
    assert!(!r.lineas_reparto.iter().any(|l| l.envase_id == 12));
    assert!(r
        .avisos
        .iter()
        .any(|a| a.codigo == CodigoAviso::CajaExcluidaPorCaducidad && a.texto.contains("M-B")));
    assert!(!r.validable);
    assert_eq!(
        serde_json::to_value(&r.faltantes).unwrap(),
        json!([{ "tratamientoId": 1, "nombre": "Metformina 850 mg", "faltan": 3.0 }])
    );
    assert!(codigos(&r).contains(&"UNIDADES_INSUFICIENTES"));
}

#[test]
fn c_con_una_caja_mas_vuelve_a_ser_validable_y_el_lote_excluido_no_se_usa() {
    let m = metformina_con_12_caducando();
    let mut envases = m["envases"].as_array().unwrap().clone();
    envases.push(caja(14, 1, "M-D", "2027-05-31", 10.0));
    let r = evaluar(solo(con(&m, json!({ "envases": envases })), json!({})));
    assert!(r.validable, "{}", bl(&r));
    assert!(!r.lineas_reparto.iter().any(|l| l.lote == "M-B"));
    assert!(r
        .avisos
        .iter()
        .any(|a| a.codigo == CodigoAviso::CajaExcluidaPorCaducidad));
}

#[test]
fn c_caja_que_caduca_el_ultimo_dia_se_usa_y_limita_la_caducidad_del_spd() {
    let t = json!({ "tratamientoId": 1, "nombre": "Límite", "versiones": [diario(1.0)], "envases": [caja(1, 1, "LIM", FIN_14, 14.0)] });
    let r = evaluar(solo(t.clone(), json!({})));
    assert!(r.validable, "{}", bl(&r));
    assert_eq!(
        r.caducidad_spd.unwrap().caducidad_spd.as_deref(),
        Some(FIN_14)
    );
    // un día antes: la caja se excluye
    let r2 = evaluar(solo(
        con(
            &t,
            json!({ "envases": [caja(1, 1, "LIM", "2026-11-16", 14.0)] }),
        ),
        json!({}),
    ));
    assert!(!r2.validable);
    assert!(codigos(&r2).contains(&"UNIDADES_INSUFICIENTES"));
}

#[test]
fn c_la_caducidad_del_spd_la_limita_el_lote_que_antes_caduca_y_siempre_cabe_el_periodo() {
    let t = json!({ "tratamientoId": 1, "nombre": "Lote corto", "versiones": [diario(1.0)], "envases": [caja(1, 1, "CORTO", "2026-11-15", 10.0)] });
    // periodo de 10 días (4–13 nov): el lote (15-nov) caduca antes que preparación+14 (17-nov)
    let r = evaluar(solo(t.clone(), json!({ "dias": 10 })));
    let c = r.caducidad_spd.clone().unwrap();
    assert_eq!(c.limitada_por, Some(LimitadaPor::Lote));
    assert_eq!(c.caducidad_spd.as_deref(), Some("2026-11-15"));
    assert!(r.validable, "{}", bl(&r));
    // con lote lejano manda la validez
    let lejos = con(
        &t,
        json!({ "envases": [caja(1, 1, "LEJOS", "2027-11-15", 10.0)] }),
    );
    assert_eq!(
        evaluar(solo(lejos, json!({ "dias": 10 })))
            .caducidad_spd
            .unwrap()
            .limitada_por,
        Some(LimitadaPor::Validez)
    );
}

#[test]
fn c_un_lote_ya_caducado_antes_de_preparar_no_se_usa_queda_sin_unidades() {
    let t = con(
        &medicamentos_a()[1],
        json!({ "envases": [caja(21, 2, "VIEJO", "2026-10-01", 4.0)] }),
    );
    let r = evaluar(solo(t, json!({})));
    assert!(!r.validable);
    assert!(codigos(&r).contains(&"UNIDADES_INSUFICIENTES"));
}

// ═════════════════════════ (d) unidades, rol, consentimiento ═════════════════════════

#[test]
fn d_falta_de_unidades_bloquea_y_dice_cuantas() {
    let a = medicamentos_a();
    let m = &a[0];
    let envases: Vec<Value> = m["envases"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| {
            if e["id"] == 13 {
                con(e, json!({ "unidadesRestantes": 10 }))
            } else {
                e.clone()
            }
        })
        .collect();
    let corta = con(m, json!({ "envases": envases }));
    let r = evaluar(entrada(json!({ "tratamientos": [corta, a[1], a[2]] })));
    assert!(!r.validable);
    assert_eq!(
        serde_json::to_value(&r.faltantes).unwrap(),
        json!([{ "tratamientoId": 1, "nombre": "Metformina 850 mg", "faltan": 4.5 }])
    );
    let b = r
        .bloqueos
        .iter()
        .find(|x| x.codigo == CodigoBloqueo::UnidadesInsuficientes)
        .unwrap();
    assert!(b.texto.contains("Metformina 850 mg"));
    assert!(b.texto.contains("faltan 4.5"));
    assert_eq!(r.unidades_esperadas, 47.0);
    assert_eq!(r.unidades_asignadas, 42.5);
    assert!(codigos(&r).contains(&"UNIDADES_NO_CUADRAN"));
}

#[test]
fn d_unidades_justas_0_25_de_margen_en_cuartos_siguen_cuadrando() {
    let t = json!({ "tratamientoId": 1, "nombre": "Fraccionable",
        "versiones": [{ "vigenteDesde": INICIO, "patron": "diario", "dosis": [{ "momentoId": 1, "unidades": 0.25 }, { "momentoId": 3, "unidades": 0.75 }] }],
        "envases": [caja(1, 1, "Q1", "2027-06-30", 3.25), caja(2, 1, "Q2", "2027-09-30", 10.75)] });
    let r = evaluar(solo(t.clone(), json!({})));
    assert_eq!(r.unidades_esperadas, 14.0);
    assert_eq!(r.unidades_asignadas, 14.0);
    assert!(r.validable, "{}", bl(&r));
    let corta = evaluar(solo(
        con(
            &t,
            json!({ "envases": [caja(1, 1, "Q1", "2027-06-30", 3.25), caja(2, 1, "Q2", "2027-09-30", 10.5)] }),
        ),
        json!({}),
    ));
    assert_eq!(corta.faltantes[0].faltan, 0.25);
    assert!(!corta.validable);
}

#[test]
fn d_un_tecnico_no_puede_validar_aunque_todo_cuadre() {
    let r = evaluar(entrada(json!({ "rolValida": "tecnico" })));
    assert!(!r.validable);
    assert_eq!(codigos(&r), ["ROL_NO_PUEDE_VALIDAR"]);
}

#[test]
fn d_titular_y_farmaceutico_si_administrativo_y_rol_desconocido_no() {
    assert!(evaluar(entrada(json!({ "rolValida": "titular" }))).validable);
    assert!(evaluar(entrada(json!({ "rolValida": "farmaceutico" }))).validable);
    assert_eq!(
        codigos(&evaluar(entrada(json!({ "rolValida": "administrativo" })))),
        ["ROL_NO_PUEDE_VALIDAR"]
    );
    // `rolValida: undefined`: ausente.
    let mut sin_rol = entrada(json!({}));
    sin_rol.as_object_mut().unwrap().remove("rolValida");
    assert_eq!(codigos(&evaluar(sin_rol)), ["ROL_NO_PUEDE_VALIDAR"]);
    // un rol desconocido no llega al dominio
    assert!(leer(&entrada(json!({ "rolValida": "jefe" }))).is_err());
}

#[test]
fn d_sin_consentimiento_vigente_bloquea_booleano() {
    let r = evaluar(entrada(json!({ "consentimiento": false })));
    assert!(!r.validable);
    assert_eq!(codigos(&r), ["CONSENTIMIENTO_NO_VIGENTE"]);
}

#[test]
fn d_consentimiento_ausente_o_raro_cuenta_como_no_vigente() {
    let mut ausente = entrada(json!({}));
    ausente.as_object_mut().unwrap().remove("consentimiento");
    assert_eq!(
        codigos(&evaluar(ausente)),
        ["CONSENTIMIENTO_NO_VIGENTE"],
        "undefined"
    );
    for c in [
        json!(null),
        json!("si"),
        json!(1),
        json!({}),
        json!({ "completo": "si" }),
    ] {
        let r = evaluar(entrada(json!({ "consentimiento": c })));
        assert_eq!(codigos(&r), ["CONSENTIMIENTO_NO_VIGENTE"], "{c}");
    }
}

fn vig() -> Vec<PlantillaVigente> {
    vec![
        PlantillaVigente {
            codigo: "consentimiento_spd".into(),
            version: 2.0,
        },
        PlantillaVigente {
            codigo: "info_rgpd".into(),
            version: 1.0,
        },
    ]
}
fn req() -> Vec<String> {
    vec!["consentimiento_spd".into(), "info_rgpd".into()]
}
fn firmado(v: Value) -> ConsentimientoFirmado {
    serde_json::from_value(v).unwrap()
}
fn estado(firmados: Vec<Value>, exigir: Option<bool>) -> Value {
    let f: Vec<ConsentimientoFirmado> = firmados.into_iter().map(firmado).collect();
    serde_json::to_value(estado_consentimientos(
        &f,
        &vig(),
        &req(),
        &OpcionesEstadoConsentimientos { exigir },
    ))
    .unwrap()
}

#[test]
fn d_consentimientos_no_exigidos_por_la_farmacia_lo_pendiente_avisa_no_bloquea_exigidos_bloquea() {
    let exigido = estado(vec![], None); // por defecto se exige
    assert!(evaluar(entrada(json!({ "consentimiento": exigido })))
        .bloqueos
        .iter()
        .any(|b| b.codigo == CodigoBloqueo::ConsentimientoNoVigente));
    let libre = estado(vec![], Some(false));
    let r = evaluar(entrada(json!({ "consentimiento": libre })));
    assert!(
        !codigos(&r).contains(&"CONSENTIMIENTO_NO_VIGENTE"),
        "no bloquea"
    );
    assert!(r.validable);
    let aviso = r
        .avisos
        .iter()
        .find(|a| a.codigo == CodigoAviso::ConsentimientoNoExigido)
        .expect("sigue apareciendo, como información");
    assert!(aviso.texto.contains(
        "sin firmar: consentimiento del servicio, información sobre protección de datos"
    ));
    // Ningún aviso enseña una clave interna.
    assert!(!r.avisos.iter().any(|a| a.texto.contains('_')));
    assert!(aviso.texto.contains("asume su gestión fuera del programa"));
    // revocado o desactualizado también se relajan; un estado antiguo sin el campo `exigido` SIGUE bloqueando
    let revocado = estado(
        vec![
            json!({ "codigo": "consentimiento_spd", "version": 2, "revocadoEn": "2026-10-01" }),
            json!({ "codigo": "info_rgpd", "version": 1 }),
        ],
        Some(false),
    );
    assert!(evaluar(entrada(json!({ "consentimiento": revocado }))).validable);
    let antiguo = json!({ "completo": false, "faltan": ["consentimiento_spd"], "desactualizados": [], "revocados": [], "gestionados": [] });
    assert!(
        codigos(&evaluar(entrada(json!({ "consentimiento": antiguo }))))
            .contains(&"CONSENTIMIENTO_NO_VIGENTE")
    );
    // el booleano `false` sigue bloqueando siempre
    assert!(
        codigos(&evaluar(entrada(json!({ "consentimiento": false }))))
            .contains(&"CONSENTIMIENTO_NO_VIGENTE")
    );
}

#[test]
fn d_gestionado_sin_firma_individual_cuenta_como_vigente_valida_sin_aviso_de_consentimientos() {
    let e = estado(
        vec![
            json!({ "codigo": "consentimiento_spd", "version": 2, "origen": "gestionado_sin_firma" }),
            json!({ "codigo": "info_rgpd", "version": 1, "origen": "gestionado_sin_firma" }),
        ],
        None,
    );
    let r = evaluar(entrada(json!({ "consentimiento": e })));
    assert!(r.validable);
    assert!(!r
        .avisos
        .iter()
        .any(|a| a.codigo == CodigoAviso::ConsentimientoNoExigido));
}

#[test]
fn bloqueos_para_mostrar_faltan_n_unidades_y_no_coinciden_son_lo_mismo_una_sola_caja() {
    let t: Vec<Value> = medicamentos_a()
        .into_iter()
        .map(|x| {
            if x["tratamientoId"] == 1 {
                con(
                    &x,
                    json!({ "envases": [caja(11, 1, "M-A", "2027-02-28", 3.0)] }),
                )
            } else {
                x
            }
        })
        .collect();
    let r = evaluar(entrada(json!({ "tratamientos": t })));
    assert!(
        codigos(&r).contains(&"UNIDADES_INSUFICIENTES")
            && codigos(&r).contains(&"UNIDADES_NO_CUADRAN"),
        "el programa bloquea por las dos"
    );
    let visto = bloqueos_para_mostrar(&r.bloqueos, Some(&r.unidades()));
    assert!(visto
        .iter()
        .any(|b| b.codigo == CodigoBloqueo::UnidadesInsuficientes));
    assert!(
        !visto
            .iter()
            .any(|b| b.codigo == CodigoBloqueo::UnidadesNoCuadran),
        "no se repite"
    );
    assert_eq!(
        visto
            .iter()
            .filter(|b| b.codigo.as_str().starts_with("UNIDADES"))
            .count(),
        r.faltantes
            .iter()
            .map(|f| f.tratamiento_id)
            .collect::<HashSet<_>>()
            .len()
    );
}

#[test]
fn bloqueos_para_mostrar_si_la_diferencia_no_la_explica_lo_que_falta_no_coinciden_se_mantiene_texto_identico_se_junta(
) {
    let b = |c: CodigoBloqueo, t: &str| Bloqueo {
        codigo: c,
        texto: t.into(),
    };
    let bs = [
        b(CodigoBloqueo::UnidadesInsuficientes, "A: faltan 4 unidades"),
        b(CodigoBloqueo::UnidadesNoCuadran, "no cuadran"),
    ];
    let u = |e: f64, a: f64, f: Vec<f64>| UnidadesParaMostrar {
        unidades_esperadas: e,
        unidades_asignadas: a,
        faltantes: f,
    };
    assert_eq!(
        bloqueos_para_mostrar(&bs, Some(&u(10.0, 6.0, vec![4.0]))).len(),
        1
    );
    assert_eq!(
        bloqueos_para_mostrar(&bs, Some(&u(10.0, 3.0, vec![4.0]))).len(),
        2,
        "queda 3 sin explicar: otro problema"
    );
    assert_eq!(
        bloqueos_para_mostrar(&bs, None).len(),
        2,
        "sin datos de unidades no se oculta nada"
    );
    let rep = [
        b(CodigoBloqueo::RepartoError, "x"),
        b(CodigoBloqueo::RepartoError, "x"),
        b(CodigoBloqueo::RepartoError, "y"),
    ];
    assert_eq!(bloqueos_para_mostrar(&rep, None).len(), 2);
    assert_eq!(
        bloqueos_para_mostrar(
            &[b(CodigoBloqueo::UnidadesNoCuadran, "solo")],
            Some(&u(4.0, 4.0, vec![]))
        )
        .len(),
        1,
        "sin «faltan», «no coinciden» es el único aviso"
    );
}

#[test]
fn d_consentimiento_como_resultado_de_estado_consentimientos_completo_faltan_revocado_desactualizado(
) {
    let ok = estado(
        vec![
            json!({ "codigo": "consentimiento_spd", "version": 2 }),
            json!({ "codigo": "info_rgpd", "version": 1 }),
        ],
        None,
    );
    assert!(evaluar(entrada(json!({ "consentimiento": ok }))).validable);

    let falta = estado(vec![json!({ "codigo": "info_rgpd", "version": 1 })], None);
    let rf = evaluar(entrada(json!({ "consentimiento": falta })));
    assert_eq!(codigos(&rf), ["CONSENTIMIENTO_NO_VIGENTE"]);
    assert!(rf.bloqueos[0]
        .texto
        .contains("sin firmar: consentimiento del servicio"));

    let revocado = estado(
        vec![
            json!({ "codigo": "consentimiento_spd", "version": 2, "revocadoEn": "2026-10-01" }),
            json!({ "codigo": "info_rgpd", "version": 1 }),
        ],
        None,
    );
    assert!(
        evaluar(entrada(json!({ "consentimiento": revocado }))).bloqueos[0]
            .texto
            .contains("revocados")
    );

    let viejo = estado(
        vec![
            json!({ "codigo": "consentimiento_spd", "version": 1 }),
            json!({ "codigo": "info_rgpd", "version": 1 }),
        ],
        None,
    );
    assert!(
        evaluar(entrada(json!({ "consentimiento": viejo }))).bloqueos[0]
            .texto
            .contains("desactualizados")
    );
}

#[test]
fn d_varios_fallos_a_la_vez_se_acumulan_no_se_queda_en_el_primero() {
    let r = evaluar(entrada(
        json!({ "rolValida": "tecnico", "consentimiento": false }),
    ));
    let mut c = codigos(&r);
    c.sort();
    assert_eq!(c, ["CONSENTIMIENTO_NO_VIGENTE", "ROL_NO_PUEDE_VALIDAR"]);
}

// ═════════════════════════ momentos y celdas ═════════════════════════

#[test]
fn momento_inexistente_en_los_momentos_del_blister_bloquea_y_el_reparto_por_si_solo_no_lo_veria() {
    let t = json!({ "tratamientoId": 1, "nombre": "Fantasma", "versiones": [{ "vigenteDesde": INICIO, "patron": "diario", "dosis": [{ "momentoId": 99, "unidades": 1 }] }], "envases": [caja(1, 1, "Z1", "2027-06-30", 30.0)] });
    let r = evaluar(solo(t, json!({})));
    assert!(!r.validable);
    assert_eq!(codigos(&r), ["MOMENTO_INEXISTENTE"]);
    assert!(r.bloqueos[0].texto.contains("momento 99"));
    assert_eq!(r.unidades_asignadas, 14.0); // reparto y caducidad estaban «bien»
}

#[test]
fn momento_inexistente_se_dice_una_vez_por_momento_no_una_por_dia() {
    let t = json!({ "tratamientoId": 1, "nombre": "F", "versiones": [{ "vigenteDesde": INICIO, "patron": "diario", "dosis": [{ "momentoId": 98, "unidades": 1 }, { "momentoId": 99, "unidades": 1 }] }], "envases": [caja(1, 1, "Z", "2027-06-30", 40.0)] });
    assert_eq!(
        codigos(&evaluar(solo(t, json!({}))))
            .iter()
            .filter(|c| **c == "MOMENTO_INEXISTENTE")
            .count(),
        2
    );
}

#[test]
fn momentos_vacios_repetidos_o_mal_formados_bloquean_sin_lanzar() {
    assert!(codigos(&evaluar(entrada(json!({ "momentos": [] })))).contains(&"MOMENTOS_INVALIDOS"));
    let m0 = momentos()[0].clone();
    assert!(
        codigos(&evaluar(entrada(json!({ "momentos": [m0, m0] })))).contains(&"MOMENTOS_INVALIDOS")
    );
    assert!(codigos(&evaluar(entrada(json!({ "momentos": null })))).contains(&"MOMENTOS_INVALIDOS"));
    assert!(!evaluar(entrada(json!({ "momentos": [] }))).validable);
}

// ═════════════════════════ modo 30 días y periodo ═════════════════════════

fn larga(o: Value) -> Value {
    let tratamientos: Vec<Value> = medicamentos_a()
        .into_iter()
        .map(|m| {
            let envases: Vec<Value> = m["envases"]
                .as_array()
                .unwrap()
                .iter()
                .map(|e| con(e, json!({ "unidadesRestantes": e["unidadesRestantes"].as_f64().unwrap() * 2.0 + 4.0 })))
                .collect();
            con(&m, json!({ "envases": envases }))
        })
        .collect();
    entrada(con(&json!({ "dias": 28, "tratamientos": tratamientos }), o))
}

#[test]
fn periodo_de_28_dias_con_validez_de_14_no_cabe() {
    let r = evaluar(larga(json!({})));
    assert!(!r.validable);
    assert_eq!(codigos(&r), ["PERIODO_NO_CABE"]);
}

#[test]
fn modo_30_dias_sin_activar_el_ajuste_bloquea() {
    let r = evaluar(larga(json!({ "diasValidez": 30 })));
    assert!(!r.validable);
    assert!(codigos(&r).contains(&"VALIDEZ_EXTENDIDA_NO_ACTIVADA"));
}

#[test]
fn modo_30_dias_activado_pero_sin_justificacion_o_en_blanco_bloquea() {
    for justificacion in [json!(null), json!(""), json!("   "), json!("corta")] {
        let mut o = json!({ "diasValidez": 30, "validezExtendidaPermitida": true, "justificacion": justificacion });
        if justificacion.is_null() {
            o.as_object_mut().unwrap().remove("justificacion");
        }
        let r = evaluar(larga(o));
        assert!(!r.validable, "{justificacion}");
        assert!(
            codigos(&r).contains(&"JUSTIFICACION_FALTA"),
            "{justificacion}"
        );
    }
}

#[test]
fn modo_30_dias_activado_y_justificado_validable_fuera_de_estandar_4_blisteres() {
    let r = evaluar(larga(
        json!({ "diasValidez": 30, "validezExtendidaPermitida": true, "justificacion": "Paciente en residencia, reposición mensual coordinada." }),
    ));
    assert!(r.validable, "{}", bl(&r));
    let c = r.caducidad_spd.as_ref().unwrap();
    assert!(c.fuera_de_estandar);
    assert_eq!(c.caducidad_spd, Some(sumar(PREPARACION, 29))); // 30 días contando el de preparación
    assert_eq!(r.fin_periodo, Some(sumar(INICIO, 27)));
    assert_eq!(r.mapas.len(), 4);
    assert!(r
        .avisos
        .iter()
        .any(|a| a.codigo == CodigoAviso::ValidezFueraDeEstandar));
    assert_eq!(r.unidades_asignadas, r.unidades_esperadas);
}

#[test]
fn validez_de_mas_de_30_dias_bloquea_aunque_haya_justificacion() {
    let r = evaluar(larga(
        json!({ "diasValidez": 31, "validezExtendidaPermitida": true, "justificacion": "Justificación suficientemente larga." }),
    ));
    assert!(!r.validable);
    assert!(codigos(&r).contains(&"CADUCIDAD_INVALIDA"));
}

#[test]
fn g_periodo_de_10_dias_desde_un_miercoles_dos_mapas_y_validable() {
    let r = evaluar(entrada(json!({ "dias": 10 })));
    assert_eq!(r.mapas.len(), 2);
    assert_eq!(r.fin_periodo.as_deref(), Some("2026-11-13"));
    assert!(r.validable, "{}", bl(&r));
    let f: Vec<&str> = r
        .tomas
        .iter()
        .filter(|t| t.tratamiento_id == 2)
        .map(|t| t.fecha.as_str())
        .collect();
    assert_eq!(f, ["2026-11-09"]);
}

#[test]
fn preparacion_posterior_al_primer_dia_de_administracion_bloquea_el_mismo_dia_vale() {
    assert!(codigos(&evaluar(entrada(
        json!({ "fechaPreparacion": "2026-11-05" })
    )))
    .contains(&"PREPARACION_POSTERIOR_AL_INICIO"));
    let r = evaluar(entrada(json!({ "fechaPreparacion": INICIO, "dias": 14 })));
    assert_eq!(
        r.caducidad_spd.as_ref().unwrap().caducidad_spd,
        Some(sumar(INICIO, 13))
    );
    assert!(r.validable, "{}", bl(&r));
}

#[test]
fn criterio_estricto_de_14_dias_15_dias_de_periodo_con_validez_14_bloquea() {
    let r = evaluar(entrada(json!({ "fechaPreparacion": INICIO, "dias": 15 })));
    assert!(!r.validable);
    let b = r
        .bloqueos
        .iter()
        .find(|x| x.codigo == CodigoBloqueo::PeriodoNoCabe)
        .unwrap_or_else(|| panic!("{}", bl(&r)));
    assert!(b
        .texto
        .contains("14 días naturales contando el de la preparación"));
    // 14 días justos caben; prepararlo el día ANTES de empezar ya no cabe (el día de preparación cuenta)
    assert!(evaluar(entrada(json!({ "fechaPreparacion": INICIO, "dias": 14 }))).validable);
    assert!(codigos(&evaluar(entrada(
        json!({ "fechaPreparacion": sumar(INICIO, -1), "dias": 14 })
    )))
    .contains(&"PERIODO_NO_CABE"));
    assert!(
        evaluar(entrada(
            json!({ "fechaPreparacion": sumar(INICIO, -1), "dias": 13 })
        ))
        .validable
    );
}

// ═════════════════════════ medicación aparte, sin cajas, otros tratamientos ═════════════════════════

#[test]
fn medicacion_no_emblistable_no_entra_en_el_reparto_se_lista_aparte_y_avisa() {
    let aparte = json!({ "tratamientoId": 9, "nombre": "Jarabe X", "emblistable": false, "versiones": [pauta_metformina()], "envases": [] });
    let base = evaluar(entrada(json!({})));
    let mut ts = medicamentos_a();
    ts.push(aparte);
    let r = evaluar(entrada(json!({ "tratamientos": ts })));
    assert!(r.validable, "{}", bl(&r));
    assert_eq!(
        serde_json::to_value(&r.aparte).unwrap(),
        json!([{ "tratamientoId": 9, "nombre": "Jarabe X" }])
    );
    assert_eq!(r.unidades_esperadas, base.unidades_esperadas);
    assert!(!r.tomas.iter().any(|t| t.tratamiento_id == 9));
    assert!(!r.lineas_reparto.iter().any(|l| l.tratamiento_id == 9));
    assert!(r
        .avisos
        .iter()
        .any(|a| a.codigo == CodigoAviso::AparteNoEmblistable && a.texto.contains("Jarabe X")));
}

#[test]
fn medicacion_aparte_con_pauta_invalida_o_sin_cajas_no_bloquea_no_se_calcula() {
    let aparte = json!({ "tratamientoId": 9, "nombre": "Gotas", "emblistable": false, "versiones": [{ "vigenteDesde": "mal", "patron": "diario", "dosis": [] }], "envases": [] });
    let mut ts = medicamentos_a();
    ts.push(aparte);
    assert!(evaluar(entrada(json!({ "tratamientos": ts }))).validable);
}

#[test]
fn solo_medicacion_aparte_no_hay_nada_que_emblistar_no_es_validable() {
    let aparte = json!({ "tratamientoId": 9, "nombre": "Gotas", "emblistable": false, "versiones": [], "envases": [] });
    let r = evaluar(entrada(json!({ "tratamientos": [aparte] })));
    assert!(!r.validable);
    assert_eq!(codigos(&r), ["NADA_QUE_PREPARAR"]);
}

#[test]
fn lista_de_tratamientos_vacia_no_es_validable() {
    let r = evaluar(entrada(json!({ "tratamientos": [] })));
    assert!(!r.validable);
    assert!(codigos(&r).contains(&"NADA_QUE_PREPARAR"));
}

#[test]
fn tratamiento_sin_cajas_bloquea_y_dice_cuanto_falta() {
    let m = con(&medicamentos_a()[0], json!({ "envases": [] }));
    let r = evaluar(solo(m, json!({})));
    assert!(!r.validable);
    assert_eq!(
        serde_json::to_value(&r.faltantes).unwrap(),
        json!([{ "tratamientoId": 1, "nombre": "Metformina 850 mg", "faltan": 35.0 }])
    );
    assert!(codigos(&r).contains(&"UNIDADES_INSUFICIENTES"));
    assert!(codigos(&r).contains(&"SIN_LOTES_USADOS"));
    assert!(r.caducidad_spd.is_none());
}

#[test]
fn cajas_agotadas_devueltas_o_retiradas_no_cuentan() {
    let m = medicamentos_a()[1].clone();
    for estado in ["agotado", "devuelto", "retirado", "desechado"] {
        let e = con(&m["envases"][0], json!({ "estado": estado }));
        let r = evaluar(solo(con(&m, json!({ "envases": [e] })), json!({})));
        assert!(!r.validable, "{estado}");
        assert!(codigos(&r).contains(&"UNIDADES_INSUFICIENTES"), "{estado}");
    }
}

#[test]
fn una_caja_de_otro_tratamiento_nunca_se_usa_bloquea() {
    let m = medicamentos_a()[1].clone();
    let ajena = caja(77, 5, "AJENA", "2027-11-30", 50.0);
    let r = evaluar(solo(
        con(&m, json!({ "envases": [m["envases"][0], ajena] })),
        json!({}),
    ));
    assert!(!r.validable);
    assert!(codigos(&r).contains(&"ENVASE_DE_OTRO_TRATAMIENTO"));
    assert!(!r.lineas_reparto.iter().any(|l| l.envase_id == 77));
    // y si ella fuera la única, tampoco se usa
    let r2 = evaluar(solo(con(&m, json!({ "envases": [ajena] })), json!({})));
    assert!(!r2.lineas_reparto.iter().any(|l| l.envase_id == 77));
    assert!(!r2.validable);
}

#[test]
fn tratamiento_repetido_bloquea() {
    let m = medicamentos_a()[1].clone();
    let r = evaluar(entrada(json!({ "tratamientos": [m, m] })));
    assert!(codigos(&r).contains(&"TRATAMIENTO_REPETIDO"));
    assert!(!r.validable);
}

#[test]
fn pauta_si_precisa_sin_tomas_avisa_con_otras_tomas_no_bloquea() {
    let sp = json!({ "tratamientoId": 8, "nombre": "Rescate", "versiones": [{ "vigenteDesde": INICIO, "patron": "si_precisa", "dosis": [{ "momentoId": 1, "unidades": 1 }] }], "envases": [] });
    let mut ts = medicamentos_a();
    ts.push(sp);
    let r = evaluar(entrada(json!({ "tratamientos": ts })));
    assert!(r.validable, "{}", bl(&r));
    assert!(r
        .avisos
        .iter()
        .any(|a| a.codigo == CodigoAviso::SinTomasEnPeriodo && a.texto.contains("Rescate")));
}

#[test]
fn caja_con_unidades_invalidas_bloquea_con_reparto_error_y_las_unidades_no_cuadran() {
    let m = medicamentos_a()[1].clone();
    let r = evaluar(solo(
        con(
            &m,
            json!({ "envases": [caja(21, 2, "AL1", "2027-11-30", 4.3)] }),
        ),
        json!({}),
    ));
    assert!(!r.validable);
    assert!(codigos(&r).contains(&"REPARTO_ERROR"));
    assert!(codigos(&r).contains(&"UNIDADES_NO_CUADRAN"));
    assert_eq!(r.unidades_asignadas, 0.0);
}

#[test]
fn caja_en_uso_sin_unidades_se_ignora_con_aviso() {
    let m = medicamentos_a()[1].clone();
    let r = evaluar(solo(
        con(
            &m,
            json!({ "envases": [caja(20, 2, "VACIA", "2027-11-30", 0.0), m["envases"][0]] }),
        ),
        json!({}),
    ));
    assert!(r.validable, "{}", bl(&r));
    assert!(r
        .avisos
        .iter()
        .any(|a| a.codigo == CodigoAviso::CajaSinUnidades));
}

// ═════════════════════════ robustez: nunca lanza ═════════════════════════

#[test]
fn datos_invalidos_nunca_lanzan_devuelven_bloqueo() {
    let sin = |campo: &str| {
        let mut e = entrada(json!({}));
        e.as_object_mut().unwrap().remove(campo);
        e
    };
    let tratamiento_sin = |campo: &str| {
        let mut t = json!({ "tratamientoId": 1, "nombre": "x", "versiones": [pauta_metformina()], "envases": [] });
        t.as_object_mut().unwrap().remove(campo);
        entrada(json!({ "tratamientos": [t] }))
    };
    let malos: Vec<Value> = vec![
        json!(null),
        json!(5),
        json!("x"),
        json!({}),
        json!([]),
        entrada(json!({ "desde": "2026-02-30" })),
        sin("desde"),
        entrada(json!({ "dias": 0 })),
        entrada(json!({ "dias": 367 })),
        entrada(json!({ "dias": 1.5 })),
        sin("fechaPreparacion"),
        entrada(json!({ "fechaPreparacion": "ayer" })),
        sin("tratamientos"),
        entrada(json!({ "tratamientos": [null] })),
        tratamiento_sin("versiones"),
        tratamiento_sin("envases"),
        entrada(json!({ "disposicion": { "inicioDia": "raro" } })),
    ];
    for m in &malos {
        // O no llega al dominio (no deserializa), o llega y se bloquea.
        if let Ok(e) = leer(m) {
            let r = evaluar_preparacion(&e);
            let s = m.to_string();
            assert!(!r.validable, "{}", &s[..s.len().min(80)]);
            assert!(!r.bloqueos.is_empty());
        }
    }
    // `dias: NaN` y `diasValidez: NaN` no caben en JSON: se prueban con la estructura.
    let mut e = leer(&entrada(json!({}))).unwrap();
    e.dias = f64::NAN;
    assert!(!evaluar_preparacion(&e).validable);
    let mut e = leer(&entrada(json!({}))).unwrap();
    e.dias_validez = Some(f64::NAN);
    let r = evaluar_preparacion(&e);
    assert!(!r.validable);
    assert!(!r.bloqueos.is_empty());
}

#[test]
fn periodo_invalido_periodo_invalido_y_sin_fin_de_periodo() {
    let r = evaluar(entrada(json!({ "dias": 0 })));
    assert!(codigos(&r).contains(&"PERIODO_INVALIDO"));
    assert_eq!(r.fin_periodo, None);
    assert!(r.mapas.is_empty());
}

#[test]
fn fecha_de_preparacion_invalida_bloquea_y_no_calcula_caducidad() {
    let r = evaluar(entrada(json!({ "fechaPreparacion": "2026-13-01" })));
    assert!(codigos(&r).contains(&"FECHA_PREPARACION_INVALIDA"));
    assert!(r.caducidad_spd.is_none());
    assert!(!r.validable);
}

// ═════════════════════════ contrato de la salida ═════════════════════════

#[test]
fn validable_es_exactamente_sin_bloqueos() {
    for e in [
        entrada(json!({})),
        entrada(json!({ "rolValida": "tecnico" })),
        entrada(json!({ "consentimiento": false })),
        entrada(json!({ "dias": 0 })),
        entrada(json!({ "tratamientos": [] })),
    ] {
        let r = evaluar(e);
        assert_eq!(r.validable, r.bloqueos.is_empty());
    }
}

#[test]
fn los_bloqueos_y_avisos_tienen_codigo_y_texto_en_espanol_no_vacios() {
    let mut ts = medicamentos_a();
    ts.push(json!({ "tratamientoId": 9, "nombre": "Aparte", "emblistable": false, "versiones": [], "envases": [] }));
    let r = evaluar(entrada(
        json!({ "rolValida": "tecnico", "consentimiento": false, "tratamientos": ts }),
    ));
    let re = regex::Regex::new("^[A-Z_]+$").unwrap();
    for (codigo, texto) in r
        .bloqueos
        .iter()
        .map(|b| (b.codigo.as_str(), &b.texto))
        .chain(r.avisos.iter().map(|a| (a.codigo.as_str(), &a.texto)))
    {
        assert!(re.is_match(codigo));
        assert!(crate::js::longitud_js(crate::js::trim_js(texto)) > 10);
    }
    assert!(!r.avisos.is_empty());
}

#[test]
fn pura_no_muta_la_entrada_y_es_determinista() {
    let e = leer(&entrada(json!({}))).unwrap();
    let copia = e.clone();
    let r1 = evaluar_preparacion(&e);
    assert_eq!(e, copia);
    assert_eq!(evaluar_preparacion(&e), r1);
}

#[test]
fn las_tomas_devueltas_coinciden_con_las_de_la_pauta_toma_dia_y_llevan_su_tratamiento() {
    let r = evaluar(entrada(json!({})));
    let m: Vec<TomaDia> = r
        .tomas
        .iter()
        .filter(|t| t.tratamiento_id == 1)
        .map(|t| t.toma_dia())
        .collect();
    assert_eq!(
        m,
        tomas_del_periodo(&p(pauta_metformina()), INICIO, FIN_14).unwrap()
    );
}

// ── Alertas de calidad sobre cajas ya custodiadas ──
#[test]
fn una_alerta_de_calidad_sobre_una_caja_en_uso_la_excluye_del_reparto_y_bloquea_si_faltan_unidades()
{
    let base = json!({
        "desde": "2026-11-03", "dias": 7, "fechaPreparacion": "2026-11-02",
        "momentos": [{ "id": 1, "nombre": "Desayuno", "orden": 1 }],
        "rolValida": "farmaceutico", "consentimiento": true,
        "tratamientos": [{
            "tratamientoId": 1, "nombre": "Metformina",
            "versiones": [{ "vigenteDesde": "2026-01-01", "patron": "diario", "dosis": [{ "momentoId": 1, "unidades": 1 }] }],
            "envases": [{ "id": 10, "tratamientoId": 1, "cn": "712729", "lote": "L1", "caducidad": "2028-01-31", "unidadesRestantes": 30, "estado": "en_uso" }],
        }],
    });
    assert!(evaluar(base.clone()).validable);
    let r = evaluar(con(
        &base,
        json!({ "alertas": [{ "referencia": "R_99/2026", "cn": "712729", "lote": "L1" }] }),
    ));
    assert!(!r.validable);
    assert!(r
        .bloqueos
        .iter()
        .any(|b| b.codigo == CodigoBloqueo::UnidadesInsuficientes));
    assert!(r
        .avisos
        .iter()
        .map(|a| &a.texto)
        .chain(r.bloqueos.iter().map(|b| &b.texto))
        .any(|t| t.contains("R_99/2026")));
}

// ═════════════════════════ pruebas añadidas en el port (no están en preparacion.test.ts) ═════════════════════════
// Las reglas de alergias y de descripción física sólo se probaban en el TS desde las pruebas de servicios
// (clinica-preparacion, correcciones-funcionales): sin estas, quitar el bloqueo no hacía fallar ninguna prueba
// del dominio (comprobado con mutación).

#[test]
fn anadida_alergia_sin_confirmar_bloquea_confirmada_solo_avisa() {
    let t = con(
        &medicamentos_a()[0],
        json!({ "principioActivo": "metformina" }),
    );
    let r = evaluar(solo(
        t.clone(),
        json!({ "alergias": ["Alergia a la metformina"] }),
    ));
    assert!(!r.validable);
    assert!(codigos(&r).contains(&"ALERGIA_SIN_CONFIRMAR"));
    assert!(r
        .avisos
        .iter()
        .any(|a| a.codigo == CodigoAviso::PosibleAlergia));
    let ok = evaluar(solo(
        t.clone(),
        json!({ "alergias": ["Alergia a la metformina"], "alergiasConfirmadas": true }),
    ));
    assert!(ok.validable, "{}", bl(&ok));
    assert!(
        ok.avisos
            .iter()
            .any(|a| a.codigo == CodigoAviso::PosibleAlergia),
        "el aviso no se quita"
    );
    // otra alergia: nada
    assert!(evaluar(solo(t, json!({ "alergias": ["penicilina"] }))).validable);
}

#[test]
fn anadida_descripcion_fisica_sin_confirmar_o_ausente_bloquea() {
    let t = medicamentos_a()[1].clone();
    let sin = evaluar(solo(
        t.clone(),
        json!({ "medicamentos": [{ "cn": "712729", "nombre": "Alendronato", "descripcionConfirmada": false }] }),
    ));
    assert!(codigos(&sin).contains(&"DESCRIPCION_FISICA_SIN_CONFIRMAR"));
    let falta = evaluar(solo(t.clone(), json!({ "medicamentos": [] })));
    assert!(codigos(&falta).contains(&"DESCRIPCION_FISICA_SIN_CONFIRMAR"));
    assert!(falta
        .bloqueos
        .iter()
        .any(|b| b.texto.starts_with("CN 712729")));
    let ok = evaluar(solo(
        t,
        json!({ "medicamentos": [{ "cn": "712729", "nombre": "Alendronato", "descripcionConfirmada": true }] }),
    ));
    assert!(ok.validable, "{}", bl(&ok));
}

// ─── Alergias por grupo ATC (se cruzan con el ATC CONFIRMADO de los medicamentos del tratamiento) ───

fn con_atc(atc: Value) -> Value {
    con(
        &medicamentos_a()[0],
        json!({ "principioActivo": "metformina",
                "medicamentosAtc": [{ "cn": "712729", "nombre": "Metformina Ejemplo 850 mg", "atcConfirmado": atc }] }),
    )
}

#[test]
fn alergia_por_grupo_con_atc_confirmado_bloquea_igual_que_por_nombre() {
    let grupo =
        json!({ "alergiasGrupo": [{ "prefijo": "A10B", "descripcion": "Grupo de prueba" }] });
    let r = evaluar(solo(con_atc(json!(["A10BA02"])), grupo.clone()));
    assert!(!r.validable);
    assert!(codigos(&r).contains(&"ALERGIA_SIN_CONFIRMAR"), "{}", bl(&r));
    let aviso = r
        .avisos
        .iter()
        .find(|a| a.codigo == CodigoAviso::PosibleAlergia)
        .expect("aviso");
    assert!(
        aviso.texto.contains("A10B") && aviso.texto.contains("A10BA02"),
        "{}",
        aviso.texto
    );
    // confirmada por un farmacéutico: deja validar, el aviso sigue
    let ok = evaluar(solo(
        con_atc(json!(["A10BA02"])),
        con(&grupo, json!({ "alergiasConfirmadas": true })),
    ));
    assert!(ok.validable, "{}", bl(&ok));
    assert!(ok
        .avisos
        .iter()
        .any(|a| a.codigo == CodigoAviso::PosibleAlergia));
    // otro grupo: nada
    let otro = evaluar(solo(
        con_atc(json!(["A10BA02"])),
        json!({ "alergiasGrupo": [{ "prefijo": "J01C", "descripcion": "Otro" }] }),
    ));
    assert!(otro.validable, "{}", bl(&otro));
    assert!(!otro
        .avisos
        .iter()
        .any(|a| a.codigo == CodigoAviso::PosibleAlergia
            || a.codigo == CodigoAviso::AlergiaGrupoNoComprobable));
}

#[test]
fn alergia_por_grupo_sin_atc_confirmado_avisa_que_no_se_puede_comprobar() {
    let grupo =
        json!({ "alergiasGrupo": [{ "prefijo": "A10B", "descripcion": "Grupo de prueba" }] });
    for t in [
        con_atc(Value::Null),
        con_atc(json!([])),
        medicamentos_a()[0].clone(),
    ] {
        let r = evaluar(solo(t, grupo.clone()));
        let av: Vec<&String> = r
            .avisos
            .iter()
            .filter(|a| a.codigo == CodigoAviso::AlergiaGrupoNoComprobable)
            .map(|a| &a.texto)
            .collect();
        assert_eq!(av.len(), 1, "{:?}", r.avisos);
        assert!(av[0].contains("No se puede comprobar"));
        assert!(!r
            .avisos
            .iter()
            .any(|a| a.codigo == CodigoAviso::PosibleAlergia));
    }
    // sin alergias por grupo no se dice nada
    let r = evaluar(solo(con_atc(Value::Null), json!({})));
    assert!(!r
        .avisos
        .iter()
        .any(|a| a.codigo == CodigoAviso::AlergiaGrupoNoComprobable));
    assert_eq!(
        CodigoAviso::AlergiaGrupoNoComprobable.as_str(),
        "ALERGIA_GRUPO_NO_COMPROBABLE"
    );
}

#[test]
fn alergia_por_nombre_y_por_grupo_se_suman_en_el_bloqueo() {
    let r = evaluar(solo(
        con_atc(json!(["A10BA02"])),
        json!({ "alergias": ["metformina"], "alergiasGrupo": [{ "prefijo": "A10", "descripcion": "Grupo de prueba" }] }),
    ));
    let b = r
        .bloqueos
        .iter()
        .find(|b| b.codigo == CodigoBloqueo::AlergiaSinConfirmar)
        .expect("bloqueo");
    assert!(b.texto.contains("2 posibles alergias"), "{}", b.texto);
}

#[test]
fn el_aviso_de_periodo_solapado_no_ensena_estados_ni_numeros_internos() {
    for (estado, dice) in [
        ("borrador", "un blíster en borrador (AB12CD34)"),
        ("preparado", "un blíster preparado, sin validar, (AB12CD34)"),
        ("validado", "un blíster validado (AB12CD34)"),
        ("entregado", "un blíster ya entregado (AB12CD34)"),
    ] {
        let t = crate::preparacion::texto_periodo_solapado(
            estado,
            "AB12CD34",
            "28/12/2026",
            "03/01/2027",
        );
        assert!(
            t.contains(dice) && t.contains("del 28/12/2026 al 03/01/2027"),
            "{t}"
        );
        assert!(!t.contains("nº") && !t.contains("preparación"), "{t}");
    }
}

#[test]
fn todos_los_documentos_tienen_nombre_y_ninguno_ensena_su_codigo() {
    for c in crate::documentos::REQUERIDOS_PARA_VALIDAR_SPD
        .iter()
        .chain(crate::documentos_gestion::GESTIONABLES_SIN_FIRMA)
        .chain(&[
            "autorizacion_terceros",
            "recibi_devolucion",
            "revocacion",
            "otro_nuevo",
        ])
    {
        let n = crate::documentos_gestion::nombre_documento(c);
        assert!(
            !n.contains('_') && n != *c || *c == "revocacion",
            "{c} → {n}"
        );
    }
}
