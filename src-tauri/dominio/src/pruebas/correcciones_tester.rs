//! Traducción de `tests/correcciones-tester.test.ts`.
//!
//! Fallos reportados por el tester clínico (cada prueba falla si se rompe la regla):
//! 1 fase de cada_n_dias/ciclo · 2 medicación «aparte» · 3 cruce de alertas normalizado ·
//! 4 huecos de pauta · 7 PRN emblistable · 9 criterio estricto de 14 días.
//!
//! Las entradas se escriben como JSON (igual que los literales del TS) y se deserializan.
use serde_json::{json, Value};

use crate::alertas_calidad::{
    clave_cn, clave_lote, envases_afectados, trazabilidad_inversa, AlertaCalidad,
    ContextoTrazabilidad,
};
use crate::calendario_pauta::{
    comprobar_continuidad_pauta, tomas_del_periodo_versiones, validar_pauta,
};
use crate::preparacion::{evaluar_preparacion, CodigoAviso, CodigoBloqueo, ResultadoPreparacion};
use crate::tipos::{Envase, Pauta};

/// `{ ...a, ...b }` de JS sobre objetos JSON.
fn con(a: &Value, b: Value) -> Value {
    let mut r = a.clone();
    for (k, v) in b.as_object().expect("objeto").iter() {
        r[k] = v.clone();
    }
    r
}

fn pauta(v: Value) -> Pauta {
    serde_json::from_value(v).expect("pauta")
}

fn envase(v: Value) -> Envase {
    serde_json::from_value(v).expect("envase")
}

fn alerta(v: Value) -> AlertaCalidad {
    serde_json::from_value(v).expect("alerta")
}

fn m() -> Value {
    json!([{ "id": 1, "nombre": "Desayuno", "orden": 1 }, { "id": 2, "nombre": "Cena", "orden": 2 }])
}

fn env(id: i64, cad: &str, u: f64, extra: Value) -> Value {
    con(
        &json!({ "id": id, "tratamientoId": 1, "cn": "123456", "lote": format!("L{id}"), "caducidad": cad, "unidadesRestantes": u, "estado": "en_uso" }),
        extra,
    )
}

fn base(o: Value) -> Value {
    con(
        &json!({ "desde": "2026-11-02", "dias": 14, "fechaPreparacion": "2026-11-02", "momentos": m(), "rolValida": "farmaceutico", "consentimiento": true }),
        o,
    )
}

fn evaluar(v: Value) -> ResultadoPreparacion {
    evaluar_preparacion(&serde_json::from_value(v).expect("entrada"))
}

fn dia() -> Value {
    json!({ "vigenteDesde": "2026-01-01", "patron": "diario", "dosis": [{ "momentoId": 1, "unidades": 1 }] })
}

fn cods(r: &ResultadoPreparacion) -> Vec<CodigoBloqueo> {
    r.bloqueos.iter().map(|b| b.codigo).collect()
}

fn bloqueos_json(r: &ResultadoPreparacion) -> String {
    serde_json::to_string(&r.bloqueos).unwrap()
}

fn texto_de(r: &ResultadoPreparacion, c: CodigoBloqueo) -> String {
    r.bloqueos
        .iter()
        .find(|b| b.codigo == c)
        .expect("bloqueo")
        .texto
        .clone()
}

// ───────── 1. fase de cada_n_dias / ciclo ─────────
#[test]
fn _1_cada_n_dias_y_ciclo_exigen_fecha_ancla() {
    let c = json!({ "vigenteDesde": "2026-11-05", "patron": "cada_n_dias", "cadaNDias": 7, "dosis": [{ "momentoId": 1, "unidades": 2 }] });
    assert!(validar_pauta(&pauta(c.clone()))
        .iter()
        .any(|e| e.contains("fechaAncla")));
    assert!(validar_pauta(&pauta(json!({ "vigenteDesde": "2026-11-05", "patron": "ciclo", "cicloOn": 5, "cicloOff": 2, "dosis": c["dosis"] })))
        .iter()
        .any(|e| e.contains("fechaAncla")));
    assert_eq!(
        validar_pauta(&pauta(con(&c, json!({ "fechaAncla": "2026-10-26" })))),
        Vec::<String>::new()
    );
}

#[test]
fn _1_metotrexato_semanal_una_version_nueva_con_otra_fase_se_detecta_con_la_ancla_heredada_no() {
    let a = pauta(
        json!({ "vigenteDesde": "2026-10-26", "vigenteHasta": "2026-11-04", "patron": "cada_n_dias", "cadaNDias": 7, "fechaAncla": "2026-10-26", "dosis": [{ "momentoId": 1, "unidades": 1 }] }),
    );
    let mal_b = json!({ "vigenteDesde": "2026-11-05", "patron": "cada_n_dias", "cadaNDias": 7, "fechaAncla": "2026-11-05", "dosis": [{ "momentoId": 1, "unidades": 2 }] });
    let errores =
        comprobar_continuidad_pauta(std::slice::from_ref(&a), &pauta(mal_b.clone())).unwrap();
    assert_eq!(errores.len(), 1);
    let re = regex::Regex::new(r"2026-11-02.*2026-11-05.*7 días").unwrap();
    assert!(re.is_match(&errores[0]), "{}", errores[0]);
    let buena_b = pauta(con(&mal_b, json!({ "fechaAncla": "2026-10-26" })));
    assert_eq!(
        comprobar_continuidad_pauta(std::slice::from_ref(&a), &buena_b).unwrap(),
        Vec::<String>::new()
    );
    let t: Vec<String> = tomas_del_periodo_versiones(&[a, buena_b], "2026-10-26", "2026-11-19")
        .unwrap()
        .iter()
        .map(|t| format!("{}x{}", t.fecha, t.unidades))
        .collect();
    assert_eq!(
        t,
        [
            "2026-10-26x1",
            "2026-11-02x1",
            "2026-11-09x2",
            "2026-11-16x2"
        ]
    );
}

#[test]
fn _1_pasar_de_diaria_a_semanal_no_es_una_rotura_un_ciclo_que_no_respeta_su_descanso_si() {
    let diaria = pauta(con(
        &dia(),
        json!({ "vigenteDesde": "2026-10-01", "vigenteHasta": "2026-11-01" }),
    ));
    let sem = pauta(con(
        &dia(),
        json!({ "vigenteDesde": "2026-11-02", "patron": "cada_n_dias", "cadaNDias": 7, "fechaAncla": "2026-11-02" }),
    ));
    assert_eq!(
        comprobar_continuidad_pauta(&[diaria], &sem).unwrap(),
        Vec::<String>::new()
    );
    let ciclo = json!({ "vigenteDesde": "2026-10-01", "vigenteHasta": "2026-10-05", "patron": "ciclo", "cicloOn": 5, "cicloOff": 3, "fechaAncla": "2026-10-01", "dosis": dia()["dosis"] });
    // última toma 5-oct; el nuevo ciclo (ancla 7-oct) tocaría ya el 7-oct: solo 1 día libre de los 3 de descanso
    let mut nuevo = con(
        &ciclo,
        json!({ "vigenteDesde": "2026-10-06", "fechaAncla": "2026-10-07" }),
    );
    nuevo.as_object_mut().unwrap().remove("vigenteHasta");
    let pc = pauta(ciclo);
    assert!(
        comprobar_continuidad_pauta(std::slice::from_ref(&pc), &pauta(nuevo.clone()))
            .unwrap()
            .iter()
            .any(|e| e.contains("descanso"))
    );
    let seguido = pauta(con(&nuevo, json!({ "fechaAncla": "2026-10-01" }))); // misma fase: descansa 6,7,8 y vuelve el 9
    assert_eq!(
        comprobar_continuidad_pauta(&[pc], &seguido).unwrap(),
        Vec::<String>::new()
    );
}

// ───────── 2. medicación «aparte» ─────────
fn aparte(envases: Vec<Value>, extra: Value) -> Value {
    let envases: Vec<Value> = envases
        .into_iter()
        .map(|e| con(&e, json!({ "tratamientoId": 2 })))
        .collect();
    con(
        &json!({ "tratamientoId": 2, "nombre": "Insulina", "emblistable": false, "versiones": [dia()], "envases": envases }),
        extra,
    )
}

fn emb() -> Value {
    json!({ "tratamientoId": 1, "nombre": "Crónico", "versiones": [dia()], "envases": [env(1, "2029-12-31", 100.0, json!({}))] })
}

#[test]
fn _2_aparte_con_caja_caducada_antes_del_fin_del_periodo_bloquea() {
    let r = evaluar(base(
        json!({ "tratamientos": [emb(), aparte(vec![env(9, "2026-10-01", 3.0, json!({}))], json!({}))] }),
    ));
    assert!(
        cods(&r).contains(&CodigoBloqueo::AparteCajaCaducada),
        "{}",
        bloqueos_json(&r)
    );
    assert!(!r.validable);
    assert!(evaluar(base(json!({ "tratamientos": [emb(), aparte(vec![env(9, "2027-12-31", 3.0, json!({}))], json!({}))] }))).validable);
}

#[test]
fn _2_aparte_con_alerta_de_calidad_en_su_caja_bloquea_cn_y_lote_normalizados() {
    let r = evaluar(base(json!({
        "tratamientos": [emb(), aparte(vec![env(9, "2027-12-31", 3.0, json!({ "lote": "INS-01" }))], json!({}))],
        "alertas": [{ "referencia": "R_I", "lote": "ins 1" }],
    })));
    assert!(
        cods(&r).contains(&CodigoBloqueo::AparteAlertaCalidad),
        "{}",
        bloqueos_json(&r)
    );
    assert!(texto_de(&r, CodigoBloqueo::AparteAlertaCalidad).contains("R_I"));
}

#[test]
fn _2_la_caducidad_de_la_medicacion_aparte_acota_la_caducidad_del_spd() {
    let r = evaluar(base(
        json!({ "tratamientos": [emb(), aparte(vec![env(9, "2026-11-20", 3.0, json!({}))], json!({}))] }),
    ));
    // 14 días: la caja (20-nov) no acota
    assert_eq!(
        r.caducidad_spd.unwrap().caducidad_spd.as_deref(),
        Some("2026-11-15")
    );
    let r2 = evaluar(base(
        json!({ "desde": "2026-11-02", "dias": 10, "tratamientos": [emb(), aparte(vec![env(9, "2026-11-12", 3.0, json!({}))], json!({}))] }),
    ));
    let c2 = r2.caducidad_spd.clone().unwrap();
    assert_eq!(c2.caducidad_spd.as_deref(), Some("2026-11-12"));
    assert_eq!(
        c2.limitada_por,
        Some(crate::caducidad_spd::LimitadaPor::Lote)
    );
    assert!(r2.validable, "{}", bloqueos_json(&r2));
}

#[test]
fn _2_trazabilidad_inversa_incluye_las_cajas_aparte_sin_depender_de_preparacion_linea() {
    let caja = envase(env(
        9,
        "2027-12-31",
        3.0,
        json!({ "lote": "INS1", "cn": "999999", "pacienteId": 7, "aparte": true }),
    ));
    let ctx = ContextoTrazabilidad {
        envases: vec![caja.clone()],
        lineas_preparacion: vec![],
        preparaciones: vec![],
        entregas: vec![],
    };
    let t = &trazabilidad_inversa(
        &[alerta(json!({ "referencia": "R_I", "lote": "INS1" }))],
        &ctx,
    )[0];
    assert_eq!(t.pacientes_a_avisar, [7]);
    assert_eq!(
        t.envases_aparte
            .iter()
            .map(|x| x.envase_id)
            .collect::<Vec<_>>(),
        [9]
    );
    assert_eq!(t.envases_a_retirar, [9]);
    // una caja emblistable sin líneas NO avisa a nadie
    let ctx2 = ContextoTrazabilidad {
        envases: vec![Envase {
            aparte: None,
            ..caja
        }],
        ..ctx
    };
    let t2 = &trazabilidad_inversa(
        &[alerta(json!({ "referencia": "R", "lote": "INS1" }))],
        &ctx2,
    )[0];
    assert_eq!(t2.pacientes_a_avisar, Vec::<i64>::new());
}

// ───────── 3. cruce de alertas normalizado ─────────
#[test]
fn _3_lote_separadores_espacios_ceros_iniciales_y_mayusculas_casan_l1_y_l10_no() {
    let n = |lote_caja: &str, lote_alerta: &str| {
        envases_afectados(
            &[envase(env(
                1,
                "2027-12-31",
                10.0,
                json!({ "lote": lote_caja }),
            ))],
            &[alerta(json!({ "referencia": "R", "lote": lote_alerta }))],
        )
        .afectados
        .len()
    };
    for l in ["L1", " l1 ", "L-1", "L01", "L 1", "l.001", "L/1"] {
        assert_eq!(n("L1", l), 1, "{l}");
        assert_eq!(n(l, "L1"), 1, "caja {l}");
    }
    for l in ["L10", "L11", "L100", "LO1", "LI"] {
        assert_eq!(n("L1", l), 0, "{l}");
    }
    assert_eq!(clave_lote(Some("AB-00-12")), "AB12");
}

#[test]
fn _3_cn_con_sin_ceros_iniciales_con_control_o_dentro_de_un_ean_casan_otro_cn_no() {
    let e = [envase(env(
        1,
        "2027-12-31",
        10.0,
        json!({ "cn": "012345" }),
    ))];
    let al = |cn: &str| [alerta(json!({ "referencia": "R", "cn": cn }))];
    for c in ["12345", "012345", "0123456", "C.N. 012345"] {
        assert_eq!(envases_afectados(&e, &al(c)).afectados.len(), 1, "{c}");
    }
    assert_eq!(
        envases_afectados(
            &[envase(env(1, "2027-12-31", 10.0, json!({ "cn": "12345" })))],
            &al("012345")
        )
        .afectados
        .len(),
        1
    );
    assert_eq!(envases_afectados(&e, &al("123456")).afectados.len(), 0);
    assert_eq!(clave_cn(Some("654321")), "654321");
}

#[test]
fn _3_alerta_por_cn_sin_ninguna_caja_en_el_sistema_aviso_informativo_con_cajas_no() {
    let ctx = |envases: Vec<Envase>| ContextoTrazabilidad {
        envases,
        lineas_preparacion: vec![],
        preparaciones: vec![],
        entregas: vec![],
    };
    let caja = || envase(env(1, "2027-12-31", 10.0, json!({})));
    let sin = &trazabilidad_inversa(
        &[alerta(json!({ "referencia": "R9", "cn": "777777" }))],
        &ctx(vec![caja()]),
    )[0];
    assert!(sin.sin_cajas_en_sistema);
    let re = regex::Regex::new("Informativo.*R9.*ninguna caja").unwrap();
    assert!(sin.avisos.iter().any(|a| re.is_match(a)));
    assert!(
        !trazabilidad_inversa(
            &[alerta(json!({ "referencia": "R9", "cn": "123456" }))],
            &ctx(vec![caja()])
        )[0]
        .sin_cajas_en_sistema
    );
    assert!(
        !trazabilidad_inversa(
            &[alerta(json!({ "referencia": "R9", "lote": "NOEXISTE" }))],
            &ctx(vec![caja()])
        )[0]
        .sin_cajas_en_sistema
    );
}

// ───────── 4. huecos de pauta ─────────
#[test]
fn _4_pauta_temporal_que_corta_la_cronica_hueco_interior_bloquea_hueco_al_final_avisa() {
    let cro = con(&dia(), json!({ "vigenteHasta": "2026-11-03" }));
    let tmp = json!({ "vigenteDesde": "2026-11-04", "vigenteHasta": "2026-11-08", "patron": "diario", "dosis": [{ "momentoId": 1, "unidades": 2 }] });
    let fin = evaluar(base(
        json!({ "tratamientos": [con(&emb(), json!({ "versiones": [cro, tmp] }))] }),
    ));
    assert!(fin.validable, "{}", bloqueos_json(&fin));
    let av = fin
        .avisos
        .iter()
        .find(|a| a.codigo == CodigoAviso::PautaSinCobertura)
        .expect("debe avisar");
    assert!(av.texto.contains("termina el 08/11/2026"), "{}", av.texto);
    assert!(av.texto.contains("09/11/2026 a 15/11/2026"), "{}", av.texto);
    // hueco entre dos versiones
    let hueco = evaluar(base(
        json!({ "tratamientos": [con(&emb(), json!({ "versiones": [con(&dia(), json!({ "vigenteHasta": "2026-11-05" })), con(&dia(), json!({ "vigenteDesde": "2026-11-09" }))] }))] }),
    ));
    assert!(
        cods(&hueco).contains(&CodigoBloqueo::PautaConHuecos),
        "{}",
        bloqueos_json(&hueco)
    );
    assert!(texto_de(&hueco, CodigoBloqueo::PautaConHuecos).contains("06/11/2026 a 08/11/2026"));
    // sin huecos: nada
    let ok = evaluar(base(
        json!({ "tratamientos": [con(&emb(), json!({ "versiones": [con(&dia(), json!({ "vigenteHasta": "2026-11-05" })), con(&dia(), json!({ "vigenteDesde": "2026-11-06" }))] }))] }),
    ));
    assert!(!ok
        .avisos
        .iter()
        .any(|a| a.codigo == CodigoAviso::PautaSinCobertura));
    assert!(!cods(&ok).contains(&CodigoBloqueo::PautaConHuecos));
}

// ───────── 7. PRN emblistable ─────────
#[test]
fn _7_si_precisa_marcado_emblistable_sale_siempre_como_a_demanda_con_sus_cajas_comprobadas() {
    let prn = json!({ "tratamientoId": 2, "nombre": "PRN", "versiones": [con(&dia(), json!({ "patron": "si_precisa" }))], "envases": [env(5, "2027-12-31", 10.0, json!({ "tratamientoId": 2 }))] });
    let r = evaluar(base(json!({ "tratamientos": [emb(), prn.clone()] })));
    assert!(r.validable, "{}", bloqueos_json(&r));
    assert_eq!(
        serde_json::to_value(&r.aparte).unwrap(),
        json!([{ "tratamientoId": 2, "nombre": "PRN", "ademanda": true }])
    );
    assert!(r.avisos.iter().any(|a| a.codigo == CodigoAviso::ADemanda));
    assert_eq!(r.tomas.iter().filter(|t| t.tratamiento_id == 2).count(), 0);
    let cad = evaluar(base(
        json!({ "tratamientos": [emb(), con(&prn, json!({ "envases": [env(5, "2026-10-01", 10.0, json!({ "tratamientoId": 2 }))] }))] }),
    ));
    assert!(cods(&cad).contains(&CodigoBloqueo::AparteCajaCaducada));
    assert_eq!(
        evaluar(base(json!({ "tratamientos": [emb()] })))
            .aparte
            .len(),
        0
    );
}

// ───────── 9. criterio estricto de 14 días ─────────
#[test]
fn _9_validez_14_son_14_dias_naturales_contando_el_de_la_preparacion_15_de_periodo_bloquea() {
    let t = json!([con(
        &emb(),
        json!({ "envases": [env(1, "2029-12-31", 100.0, json!({}))] })
    )]);
    let ok = evaluar(base(json!({ "tratamientos": t, "dias": 14 })));
    assert_eq!(
        ok.caducidad_spd.as_ref().unwrap().caducidad_spd.as_deref(),
        Some("2026-11-15")
    );
    assert!(ok.validable, "{}", bloqueos_json(&ok));
    let ko = evaluar(base(json!({ "tratamientos": t, "dias": 15 })));
    assert!(cods(&ko).contains(&CodigoBloqueo::PeriodoNoCabe));
    assert!(texto_de(&ko, CodigoBloqueo::PeriodoNoCabe)
        .contains("14 días naturales contando el de la preparación"));
}
