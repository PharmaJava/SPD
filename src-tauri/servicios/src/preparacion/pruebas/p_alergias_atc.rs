//! Alergias por grupo ATC a través de la base: la carga de la preparación lee el ATC CONFIRMADO de los medicamentos
//! (cajas en uso y CN preferente) y las alergias vigentes con grupo, y el dominio bloquea o avisa.

use super::*;
use crate::contrato::RolUsuario;

fn eval(t: &ContextoPruebas, p: &CrearPreparacionParams) -> Value {
    json(&ok(ciclo::evaluar_preparacion(t, Some(&p.evaluacion))))
}

fn alergia_grupo(t: &ContextoPruebas, d: &str, prefijo: Option<&str>, vigente: i64) {
    t.bd.run(
        "INSERT INTO salud_dato(paciente_id, tipo, descripcion, vigente, registrado_por, atc_prefijo) VALUES (1,'alergia',?,?,?,?)",
        rusqlite::params![d, vigente, uid(t, RolUsuario::Farmaceutico), prefijo],
    )
    .unwrap();
}

fn atc(t: &ContextoPruebas, cn: &str, codigo: &str, estado: &str) {
    t.bd.run(
        "UPDATE medicamento SET atc = ?, atc_origen = 'manual', atc_estado = ? WHERE cn = ?",
        rusqlite::params![codigo, estado, cn],
    )
    .unwrap();
}

fn avisos_de(e: &Value, codigo: &str) -> Vec<String> {
    e["avisos"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|a| a["codigo"] == codigo)
        .map(|a| a["texto"].as_str().unwrap().to_string())
        .collect()
}

#[test]
fn una_alergia_de_grupo_con_el_atc_confirmado_avisa_y_bloquea_la_validacion_hasta_confirmar() {
    let t = montar_f();
    atc(&t, "654321", "A10BA02", "confirmada");
    atc(&t, "123456", "C09AA02", "confirmada");
    // El nombre no coincide con nada: sólo el grupo puede detectarlo.
    alergia_grupo(&t, "IECA (tos)", Some("C09A"), 1);
    let e = eval(&t, &params());
    let posibles = avisos_de(&e, "POSIBLE_ALERGIA");
    assert_eq!(posibles.len(), 1, "{e}");
    assert!(posibles[0].contains("C09A"), "{}", posibles[0]);
    assert!(posibles[0].contains("Enalapril"), "{}", posibles[0]);
    assert!(codigos(&e, "bloqueos").contains(&"ALERGIA_SIN_CONFIRMAR".to_string()));
    assert!(avisos_de(&e, "ALERGIA_GRUPO_NO_COMPROBABLE").is_empty());
    let mut conf = params();
    conf.evaluacion.confirmar_alergias = Some(true);
    let c = eval(&t, &conf);
    assert!(!codigos(&c, "bloqueos").contains(&"ALERGIA_SIN_CONFIRMAR".to_string()));
    // El aviso sigue a la vista aunque se haya confirmado.
    assert_eq!(avisos_de(&c, "POSIBLE_ALERGIA").len(), 1);
}

#[test]
fn un_grupo_que_no_es_prefijo_del_atc_no_coincide() {
    let t = montar_f();
    atc(&t, "654321", "A10BA02", "confirmada");
    atc(&t, "123456", "C09AA02", "confirmada");
    alergia_grupo(&t, "Antagonistas del calcio", Some("C08"), 1);
    let e = eval(&t, &params());
    assert!(avisos_de(&e, "POSIBLE_ALERGIA").is_empty(), "{e}");
    assert!(!codigos(&e, "bloqueos").contains(&"ALERGIA_SIN_CONFIRMAR".to_string()));
    assert!(avisos_de(&e, "ALERGIA_GRUPO_NO_COMPROBABLE").is_empty());
}

#[test]
fn un_atc_sin_confirmar_no_cuenta_y_se_avisa_de_que_no_se_puede_comprobar() {
    let t = montar_f();
    atc(&t, "654321", "A10BA02", "confirmada");
    // Propuesto por CIMA o escrito a mano, pero nadie lo ha confirmado: no se usa.
    atc(&t, "123456", "C09AA02", "propuesta");
    alergia_grupo(&t, "IECA", Some("C09A"), 1);
    let e = eval(&t, &params());
    assert!(avisos_de(&e, "POSIBLE_ALERGIA").is_empty(), "{e}");
    let nc = avisos_de(&e, "ALERGIA_GRUPO_NO_COMPROBABLE");
    assert_eq!(nc.len(), 1, "{e}");
    assert!(nc[0].contains("Enalapril"), "{}", nc[0]);
    assert!(!nc[0].contains("Metformina"), "{}", nc[0]);
}

#[test]
fn sin_alergias_de_grupo_no_hay_aviso_de_no_comprobable_aunque_falte_el_atc() {
    let t = montar_f();
    alergia_grupo(&t, "Penicilinas", None, 1);
    let e = eval(&t, &params());
    assert!(
        avisos_de(&e, "ALERGIA_GRUPO_NO_COMPROBABLE").is_empty(),
        "{e}"
    );
}

#[test]
fn una_alergia_de_grupo_no_vigente_no_cuenta() {
    let t = montar_f();
    atc(&t, "123456", "C09AA02", "confirmada");
    alergia_grupo(&t, "IECA", Some("C09"), 0);
    let e = eval(&t, &params());
    assert!(avisos_de(&e, "POSIBLE_ALERGIA").is_empty(), "{e}");
    assert!(
        avisos_de(&e, "ALERGIA_GRUPO_NO_COMPROBABLE").is_empty(),
        "{e}"
    );
}

#[test]
fn el_atc_de_la_caja_en_uso_cuenta_aunque_no_sea_el_cn_preferente() {
    let t = montar_f();
    atc(&t, "654321", "A10BA02", "confirmada");
    atc(&t, "123456", "C09AA02", "confirmada");
    // Otra presentación en custodia para la metformina, con un ATC que sí está en el grupo.
    t.bd.run(
        "INSERT INTO medicamento(cn,nombre,atc,atc_origen,atc_estado) VALUES ('777777','Otro Test 1 mg','J01CA04','manual','confirmada')",
        [],
    )
    .unwrap();
    envase(&t, "777777", Some(1), "OTR1", "2028-01-31", 28.0);
    alergia_grupo(&t, "Penicilinas", Some("J01C"), 1);
    let e = eval(&t, &params());
    let posibles = avisos_de(&e, "POSIBLE_ALERGIA");
    assert_eq!(posibles.len(), 1, "{e}");
    assert!(posibles[0].contains("J01C"), "{}", posibles[0]);
    assert!(codigos(&e, "bloqueos").contains(&"ALERGIA_SIN_CONFIRMAR".to_string()));
}
