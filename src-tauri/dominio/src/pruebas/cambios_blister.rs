//! Pruebas de `cambios_blister` (omitir, sustituir, reutilizar datos) y de su efecto en `evaluar_preparacion`.
//! Datos inventados.
use serde_json::{json, Value};

use crate::caducidad_spd::Rol;
use crate::cambios_blister::*;
use crate::preparacion::{evaluar_preparacion, CodigoAviso, CodigoBloqueo, ResultadoPreparacion};

const INICIO: &str = "2026-11-02";

fn pa(nombre: &str, cantidad: &str, unidad: &str) -> PrincipioDosis {
    PrincipioDosis {
        nombre: nombre.into(),
        cantidad: Some(cantidad.into()),
        unidad: Some(unidad.into()),
    }
}

fn med(cn: &str, pas: Vec<PrincipioDosis>, forma: &str, desc: Option<&str>) -> DatosEquivalencia {
    DatosEquivalencia {
        cn: cn.into(),
        nombre: format!("Medicamento Inventado {cn}"),
        principios: Some(pas),
        forma: Some(forma.into()),
        descripcion: desc.map(str::to_string),
    }
}

fn original() -> DatosEquivalencia {
    med(
        "700001",
        vec![pa("Inventadol", "500", "mg")],
        "Comprimido",
        Some("comprimido blanco, redondo"),
    )
}

// ───────────── equivalencia ─────────────

#[test]
fn mismo_principio_dosis_y_forma_es_equivalente_sin_cambio_de_apariencia() {
    let s = med(
        "700002",
        vec![pa("INVENTADOL", "500,0", "MG")],
        "comprimido",
        Some("Comprimido blanco, redondo"),
    );
    let e = comparar_equivalencia(&original(), &s);
    assert!(e.equivalente, "{:?}", e.motivos);
    assert!(!e.apariencia_cambia);
}

#[test]
fn otra_dosis_no_es_equivalente() {
    let s = med(
        "700002",
        vec![pa("Inventadol", "1000", "mg")],
        "Comprimido",
        None,
    );
    let e = comparar_equivalencia(&original(), &s);
    assert!(!e.equivalente);
    assert!(e.motivos[0].contains("dosis"));
}

#[test]
fn otra_unidad_no_es_equivalente() {
    let s = med(
        "700002",
        vec![pa("Inventadol", "500", "g")],
        "Comprimido",
        None,
    );
    assert!(!comparar_equivalencia(&original(), &s).equivalente);
}

#[test]
fn otro_principio_no_es_equivalente() {
    let s = med(
        "700002",
        vec![pa("Otrozol", "500", "mg")],
        "Comprimido",
        None,
    );
    assert!(!comparar_equivalencia(&original(), &s).equivalente);
}

#[test]
fn combinacion_frente_a_monofarmaco_no_es_equivalente() {
    let s = med(
        "700002",
        vec![pa("Inventadol", "500", "mg"), pa("Otrozol", "5", "mg")],
        "Comprimido",
        None,
    );
    assert!(!comparar_equivalencia(&original(), &s).equivalente);
}

#[test]
fn otra_forma_no_es_equivalente() {
    let s = med(
        "700002",
        vec![pa("Inventadol", "500", "mg")],
        "Cápsula dura",
        None,
    );
    let e = comparar_equivalencia(&original(), &s);
    assert!(!e.equivalente);
    assert!(e.motivos.iter().any(|m| m.contains("forma")));
}

#[test]
fn sin_dosis_en_el_catalogo_no_se_puede_comprobar_y_no_es_equivalente() {
    let mut s = med(
        "700002",
        vec![pa("Inventadol", "500", "mg")],
        "Comprimido",
        None,
    );
    s.principios = Some(vec![PrincipioDosis {
        nombre: "Inventadol".into(),
        cantidad: None,
        unidad: None,
    }]);
    let e = comparar_equivalencia(&original(), &s);
    assert!(!e.equivalente);
    assert!(e.motivos[0].contains("no se puede comprobar"));
}

#[test]
fn sin_principios_o_sin_forma_no_se_puede_comprobar() {
    let mut s = med("700002", vec![], "Comprimido", None);
    assert!(!comparar_equivalencia(&original(), &s).equivalente);
    s.principios = None;
    assert!(!comparar_equivalencia(&original(), &s).equivalente);
    let mut s2 = med(
        "700002",
        vec![pa("Inventadol", "500", "mg")],
        "Comprimido",
        None,
    );
    s2.forma = None;
    assert!(!comparar_equivalencia(&original(), &s2).equivalente);
    s2.forma = Some("  ".into());
    assert!(!comparar_equivalencia(&original(), &s2).equivalente);
}

#[test]
fn el_mismo_cn_no_es_una_sustitucion() {
    assert!(!comparar_equivalencia(&original(), &original()).equivalente);
}

#[test]
fn la_apariencia_cambia_si_la_descripcion_difiere_o_no_se_sabe() {
    let mut s = med(
        "700002",
        vec![pa("Inventadol", "500", "mg")],
        "Comprimido",
        Some("comprimido amarillo, oblongo"),
    );
    assert!(comparar_equivalencia(&original(), &s).apariencia_cambia);
    s.descripcion = None;
    assert!(comparar_equivalencia(&original(), &s).apariencia_cambia);
    let mut o = original();
    o.descripcion = None;
    s.descripcion = Some("comprimido blanco, redondo".into());
    assert!(comparar_equivalencia(&o, &s).apariencia_cambia);
}

fn sustitucion(rol: Option<Rol>, motivo: &str, confirmada: bool) -> SustitucionPreparacion {
    SustitucionPreparacion {
        tratamiento_id: 1,
        original: original(),
        sustituto: med(
            "700002",
            vec![pa("Inventadol", "500", "mg")],
            "Comprimido",
            Some("comprimido amarillo, oblongo"),
        ),
        motivo: motivo.into(),
        rol_autoriza: rol,
        descripcion_confirmada: confirmada,
    }
}

#[test]
fn sustituir_exige_farmaceutico_motivo_y_confirmar_apariencia() {
    let ok = sustitucion(
        Some(Rol::Farmaceutico),
        "sin existencias del habitual",
        true,
    );
    assert!(problemas_sustitucion(&ok).1.is_empty());
    assert!(
        problemas_sustitucion(&sustitucion(Some(Rol::Titular), "sin existencias", true))
            .1
            .is_empty()
    );
    for rol in [None, Some(Rol::Tecnico), Some(Rol::Administrativo)] {
        let p = problemas_sustitucion(&sustitucion(rol, "sin existencias", true)).1;
        assert!(p.iter().any(|x| x.contains("farmacéutico")), "{rol:?}");
    }
    let p = problemas_sustitucion(&sustitucion(Some(Rol::Farmaceutico), "  sin ", true)).1;
    assert!(p.iter().any(|x| x.contains("motivo")));
    let p = problemas_sustitucion(&sustitucion(
        Some(Rol::Farmaceutico),
        "sin existencias",
        false,
    ))
    .1;
    assert!(p.iter().any(|x| x.contains("descripción física")));
}

#[test]
fn motivo_valido_cuenta_caracteres_sin_espacios_a_los_lados() {
    assert!(motivo_valido("12345"));
    assert!(motivo_valido("  ñoñoñ "));
    assert!(!motivo_valido("1234"));
    assert!(!motivo_valido("   1234   "));
}

// ───────────── reutilizar ─────────────

fn caja_r() -> CajaReutilizable {
    CajaReutilizable {
        envase_id: 5,
        lote: "LT-INV-1".into(),
        caducidad: "2027-06-30".into(),
        numero_serie: Some("SERIE1".into()),
        estado: "en_uso".into(),
        unidades_restantes: 10.0,
        en_reparto: true,
    }
}

#[test]
fn reutilizar_sin_confirmar_bloquea() {
    assert!(comprobar_reutilizacion(&caja_r(), "2026-11-01", false).is_err());
    assert!(comprobar_reutilizacion(&caja_r(), "2026-11-01", true).is_ok());
}

#[test]
fn reutilizar_una_caja_sin_unidades_cerrada_caducada_o_ajena_bloquea() {
    let mut c = caja_r();
    c.unidades_restantes = 0.0;
    assert!(comprobar_reutilizacion(&c, "2026-11-01", true)
        .unwrap_err()
        .contains("unidades"));
    let mut c = caja_r();
    c.estado = "agotado".into();
    assert!(comprobar_reutilizacion(&c, "2026-11-01", true)
        .unwrap_err()
        .contains("custodia"));
    let mut c = caja_r();
    c.caducidad = "2026-10-31".into();
    assert!(comprobar_reutilizacion(&c, "2026-11-01", true)
        .unwrap_err()
        .contains("caducó"));
    // el mismo día de caducidad aún vale
    c.caducidad = "2026-11-01".into();
    assert!(comprobar_reutilizacion(&c, "2026-11-01", true).is_ok());
    let mut c = caja_r();
    c.en_reparto = false;
    assert!(comprobar_reutilizacion(&c, "2026-11-01", true)
        .unwrap_err()
        .contains("no es la que toca"));
}

#[test]
fn origen_de_verificacion_en_texto() {
    assert_eq!(OrigenVerificacion::Lector.como_str(), "lector");
    assert_eq!(
        OrigenVerificacion::DatosReutilizados.como_str(),
        "datos_reutilizados"
    );
    assert_eq!(
        serde_json::to_value(OrigenVerificacion::DatosReutilizados).unwrap(),
        json!("datos_reutilizados")
    );
}

// ───────────── en la evaluación ─────────────

fn caja(id: i64, trat: i64, cn: &str, lote: &str, u: f64) -> Value {
    json!({ "id": id, "tratamientoId": trat, "cn": cn, "lote": lote, "caducidad": "2027-12-31", "unidadesRestantes": u, "estado": "en_uso" })
}

fn diario() -> Value {
    json!({ "vigenteDesde": INICIO, "patron": "diario", "dosis": [{ "momentoId": 1, "unidades": 1 }] })
}

fn entrada(extra: Value) -> Value {
    let mut v = json!({
        "desde": INICIO, "dias": 7, "fechaPreparacion": "2026-11-01",
        "momentos": [{ "id": 1, "nombre": "Desayuno", "orden": 1 }],
        "tratamientos": [
            { "tratamientoId": 1, "nombre": "Inventadol 500 mg", "versiones": [diario()],
              "envases": [caja(11, 1, "700001", "A1", 3.0), caja(12, 1, "700002", "B1", 30.0)] },
            { "tratamientoId": 2, "nombre": "Otrozol 5 mg", "versiones": [diario()], "envases": [] },
        ],
        "rolValida": "farmaceutico", "consentimiento": true,
    });
    for (k, x) in extra.as_object().unwrap() {
        v[k] = x.clone();
    }
    v
}

fn evaluar(v: Value) -> ResultadoPreparacion {
    evaluar_preparacion(&serde_json::from_value(v).unwrap())
}

fn codigos(r: &ResultadoPreparacion) -> Vec<&'static str> {
    r.bloqueos.iter().map(|b| b.codigo.as_str()).collect()
}

#[test]
fn sin_omitir_falta_el_medicamento_sin_cajas() {
    let r = evaluar(entrada(json!({})));
    assert!(codigos(&r).contains(&"UNIDADES_INSUFICIENTES"));
}

#[test]
fn omitir_quita_el_medicamento_del_blister_y_exige_aceptarlo_al_validar() {
    let r = evaluar(entrada(json!({
        "omisiones": [{ "tratamientoId": 2, "motivo": "sin existencias, se entrega aparte" }]
    })));
    assert_eq!(codigos(&r), vec!["OMISION_SIN_ACEPTAR"]);
    assert_eq!(r.omitidos.len(), 1);
    assert_eq!(r.omitidos[0].nombre, "Otrozol 5 mg");
    assert!(r.lineas_reparto.iter().all(|l| l.tratamiento_id == 1));
    assert!(r.tomas.iter().all(|t| t.tratamiento_id == 1));
    assert!(r
        .avisos
        .iter()
        .any(|a| a.codigo == CodigoAviso::MedicamentoOmitido));
    let ok = evaluar(entrada(json!({
        "omisiones": [{ "tratamientoId": 2, "motivo": "sin existencias, se entrega aparte" }],
        "omisionesAceptadas": true,
    })));
    assert!(ok.validable, "{:?}", ok.bloqueos);
    assert_eq!(ok.unidades_esperadas, 7.0);
    // el resultado lleva la lista (para la etiqueta y la validación)
    let j = serde_json::to_value(&ok).unwrap();
    assert_eq!(j["omitidos"][0]["tratamientoId"], json!(2));
}

#[test]
fn omitir_sin_motivo_bloquea() {
    let r = evaluar(entrada(json!({
        "omisiones": [{ "tratamientoId": 2, "motivo": "no" }], "omisionesAceptadas": true
    })));
    assert!(codigos(&r).contains(&"OMISION_INVALIDA"));
    assert!(r.omitidos.is_empty());
}

#[test]
fn omitir_un_tratamiento_que_no_esta_bloquea() {
    let r = evaluar(entrada(json!({
        "omisiones": [{ "tratamientoId": 2, "motivo": "sin existencias" }, { "tratamientoId": 99, "motivo": "no existe aquí" }],
        "omisionesAceptadas": true,
    })));
    assert!(codigos(&r).contains(&"OMISION_INVALIDA"));
}

#[test]
fn omitir_todo_deja_el_blister_vacio_y_bloquea() {
    let r = evaluar(entrada(json!({
        "omisiones": [{ "tratamientoId": 1, "motivo": "sin existencias" }, { "tratamientoId": 2, "motivo": "sin existencias" }],
        "omisionesAceptadas": true,
    })));
    assert!(codigos(&r).contains(&"NADA_QUE_PREPARAR"));
}

fn sust(rol: &str, confirmada: bool, dosis_sust: &str) -> Value {
    json!([{
        "tratamientoId": 1,
        "original": { "cn": "700001", "nombre": "Inventadol Uno", "principios": [{ "nombre": "Inventadol", "cantidad": "500", "unidad": "mg" }], "forma": "Comprimido", "descripcion": "comprimido blanco" },
        "sustituto": { "cn": "700002", "nombre": "Inventadol Dos", "principios": [{ "nombre": "Inventadol", "cantidad": dosis_sust, "unidad": "mg" }], "forma": "Comprimido", "descripcion": "comprimido rosa" },
        "motivo": "sin existencias del habitual", "rolAutoriza": rol, "descripcionConfirmada": confirmada,
    }])
}

fn con_otrozol_omitido(extra: Value) -> Value {
    let mut e = entrada(json!({
        "omisiones": [{ "tratamientoId": 2, "motivo": "sin existencias" }], "omisionesAceptadas": true
    }));
    for (k, x) in extra.as_object().unwrap() {
        e[k] = x.clone();
    }
    e
}

#[test]
fn sin_sustitucion_el_reparto_mezcla_las_cajas_del_tratamiento() {
    let r = evaluar(con_otrozol_omitido(json!({})));
    assert!(r.validable, "{:?}", r.bloqueos);
    let cajas: std::collections::HashSet<i64> =
        r.lineas_reparto.iter().map(|l| l.envase_id).collect();
    assert_eq!(cajas.len(), 2);
}

#[test]
fn sustitucion_valida_usa_solo_las_cajas_del_sustituto() {
    let r = evaluar(con_otrozol_omitido(
        json!({ "sustituciones": sust("farmaceutico", true, "500") }),
    ));
    assert!(r.validable, "{:?}", r.bloqueos);
    assert!(r.lineas_reparto.iter().all(|l| l.envase_id == 12));
    assert_eq!(r.sustituciones.len(), 1);
    assert_eq!(r.sustituciones[0].cn_original, "700001");
    assert!(r.sustituciones[0].apariencia_cambia);
    assert!(r
        .avisos
        .iter()
        .any(|a| a.codigo == CodigoAviso::MedicamentoSustituido));
}

#[test]
fn sustitucion_no_equivalente_sin_permiso_o_sin_confirmar_bloquea() {
    for s in [
        sust("farmaceutico", true, "1000"),
        sust("tecnico", true, "500"),
        sust("farmaceutico", false, "500"),
    ] {
        let r = evaluar(con_otrozol_omitido(json!({ "sustituciones": s })));
        assert!(
            r.bloqueos
                .iter()
                .any(|b| b.codigo == CodigoBloqueo::SustitucionInvalida),
            "{:?}",
            r.bloqueos
        );
        assert!(r.sustituciones.is_empty());
    }
}

#[test]
fn sustitucion_de_un_tratamiento_que_no_esta_bloquea() {
    let mut s = sust("farmaceutico", true, "500");
    s[0]["tratamientoId"] = json!(77);
    let r = evaluar(con_otrozol_omitido(json!({ "sustituciones": s })));
    assert!(codigos(&r).contains(&"SUSTITUCION_INVALIDA"));
}

#[test]
fn una_entrada_sin_cambios_no_serializa_listas_vacias() {
    let r = evaluar(con_otrozol_omitido(json!({})));
    let j = serde_json::to_value(&r).unwrap();
    assert!(j.get("sustituciones").is_none());
}
