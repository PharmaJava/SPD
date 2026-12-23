//! Lo que se imprime de cómo se toma cada medicamento: instrucciones de la pauta (hoja del paciente), medicación aparte
//! (etiqueta y hoja) y nota del farmacéutico (interna, salvo lo que va aparte). Datos inventados.
use serde_json::json;

use super::*;
use crate::clinica::tratamientos::{guardar_pauta, listar_tratamientos};
use crate::contrato::{ElementoLeyenda, OpcionesValidacion, PautaDto, TratamientoDto};

fn nueva_pauta(t: &ContextoPruebas, trat: i64, desde: &str, extra: Value) -> TratamientoDto {
    let mut v = json!({ "vigenteDesde": desde, "patron": "diario", "origen": "receta", "dosis": [{ "momentoId": 1, "unidades": 1 }] });
    for (k, x) in extra.as_object().unwrap() {
        v[k] = x.clone();
    }
    let p: PautaDto = serde_json::from_value(v).unwrap();
    ok(guardar_pauta(t, trat as f64, &p))
}
fn hoja(t: &ContextoPruebas, id: i64) -> String {
    ok(vistas::vista_hoja_paciente(t, id as f64)).html
}
fn etiqueta(t: &ContextoPruebas, id: i64) -> String {
    ok(vistas::vista_etiqueta(t, id as f64, None)).html
}
fn evaluar(t: &ContextoPruebas) -> Value {
    json(&ok(ciclo::evaluar_preparacion(
        t,
        Some(&params().evaluacion),
    )))
}
fn de_la_leyenda(v: &Value, trat: i64) -> ElementoLeyenda {
    let l = v["leyenda"].as_array().unwrap();
    let x = l.iter().find(|x| x["tratamientoId"] == trat).unwrap();
    serde_json::from_value(x.clone()).unwrap()
}
fn aparte(t: &ContextoPruebas, nota: Option<&str>) {
    t.bd.run("INSERT INTO tratamiento(id, paciente_id, principio_activo, dosis_texto, emblistable, motivo_no_emblistable, nota_farmaceutico) VALUES (3,1,'Macrogol','13,8 g',0,'es un sobre',?)", [nota]).unwrap();
}

#[test]
fn las_instrucciones_salen_en_la_hoja_junto_a_su_medicamento_escapadas_y_con_la_pauta_de_esos_dias()
{
    let t = montar_f();
    nueva_pauta(
        &t,
        2,
        "2026-11-03",
        json!({ "instrucciones": "En ayunas,\n<b>30 min</b> antes" }),
    );
    let p = validada(&t);
    let h = hoja(&t, p.id);
    let fila = h
        .split("<tr>")
        .find(|f| f.contains("Enalapril 10 mg"))
        .expect("su fila");
    assert!(
        fila.contains("En ayunas,\n&lt;b&gt;30 min&lt;/b&gt; antes"),
        "{fila}"
    );
    let otra = h
        .split("<tr>")
        .find(|f| f.contains("Metformina 850 mg"))
        .unwrap();
    assert!(!otra.contains("data-instrucciones"), "{otra}");
    // Después cambian: la hoja de este blíster sigue diciendo las de la pauta con la que se hizo.
    nueva_pauta(
        &t,
        2,
        "2026-11-20",
        json!({ "instrucciones": "con la cena" }),
    );
    assert!(hoja(&t, p.id).contains("En ayunas,") && !hoja(&t, p.id).contains("con la cena"));
}

#[test]
fn si_las_instrucciones_cambian_a_mitad_del_blister_la_hoja_dice_las_dos_con_sus_fechas() {
    let t = montar_f();
    nueva_pauta(&t, 2, "2026-11-01", json!({ "instrucciones": "en ayunas" }));
    nueva_pauta(
        &t,
        2,
        "2026-11-06",
        json!({ "instrucciones": "con la cena" }),
    );
    let esperado = [
        "Del 03/11/2026 al 05/11/2026: en ayunas",
        "Del 06/11/2026 al 09/11/2026: con la cena",
    ];
    assert_eq!(de_la_leyenda(&evaluar(&t), 2).instrucciones, esperado);
    let p = validada(&t);
    for x in esperado {
        assert!(hoja(&t, p.id).contains(x), "{x}");
    }
}

#[test]
fn la_nota_de_lo_que_va_en_el_blister_es_interna_se_ve_al_preparar_y_no_en_los_papeles() {
    let t = montar_f();
    t.bd.exec("UPDATE tratamiento SET nota_farmaceutico = 'OJO: llamar a la hija' WHERE id = 2")
        .unwrap();
    assert_eq!(
        de_la_leyenda(&evaluar(&t), 2).nota.as_deref(),
        Some("OJO: llamar a la hija")
    );
    let p = validada(&t);
    assert!(!hoja(&t, p.id).contains("OJO"));
    assert!(!etiqueta(&t, p.id).contains("OJO"));
}

#[test]
fn lo_que_va_aparte_con_pauta_sale_en_los_papeles_no_en_el_blister_y_su_nota_si_se_imprime() {
    let t = montar_f();
    aparte(&t, Some("disolver bien"));
    let antes = evaluar(&t);
    nueva_pauta(
        &t,
        3,
        "2026-11-01",
        json!({ "vigenteHasta": "2026-11-20", "instrucciones": "sobres, en medio vaso de agua" }),
    );
    let ahora = evaluar(&t);
    // Ni una toma más en el blíster.
    for k in ["tomas", "lineasReparto", "unidadesEsperadas", "bloqueos"] {
        assert_eq!(antes[k], ahora[k], "{k}");
    }
    let esperado = "Macrogol 13,8 g: 1 desayuno, a diario (hasta el 20/11/2026) — sobres, en medio vaso de agua — disolver bien — no emblistable: es un sobre";
    assert_eq!(ahora["aparte"][0]["texto"], esperado);
    assert_eq!(de_la_leyenda(&ahora, 3).nota, None, "ya va en el texto");
    let p = validada(&t);
    assert!(hoja(&t, p.id).contains(esperado));
    assert!(etiqueta(&t, p.id).contains("sobres, en medio vaso de agua"));
    // La ficha lo dice igual; sin cobertura, porque no se prepara.
    let l = ok(listar_tratamientos(&t, 1.0, false));
    let x = l.iter().find(|x| x.id == 3).unwrap();
    assert_eq!(
        x.pauta_vigente_texto,
        "1 desayuno, a diario, hasta el 20/11/2026"
    );
    assert_eq!(
        x.instrucciones_vigentes.as_deref(),
        Some("sobres, en medio vaso de agua")
    );
    assert_eq!(x.cobertura_dias, None);
}

#[test]
fn aparte_sin_pauta_ni_nota_avisa_y_deja_preparar() {
    let t = montar_f();
    aparte(&t, None);
    let e = evaluar(&t);
    assert_eq!(e["bloqueos"], json!([]));
    assert!(codigos(&e, "avisos").contains(&"APARTE_SIN_POSOLOGIA".to_string()));
    let p = validada(&t);
    assert!(hoja(&t, p.id).contains("Macrogol 13,8 g — no emblistable: es un sobre"));
    // Con nota ya no avisa.
    t.bd.exec("UPDATE tratamiento SET nota_farmaceutico = '1 sobre al día' WHERE id = 3")
        .unwrap();
    let mut otra = params().evaluacion;
    otra.desde = "2026-11-10".into();
    let e = json(&ok(ciclo::evaluar_preparacion(&t, Some(&otra))));
    assert!(!codigos(&e, "avisos").contains(&"APARTE_SIN_POSOLOGIA".to_string()));
}

#[test]
fn la_pauta_acabada_de_lo_que_va_aparte_no_se_imprime_como_si_siguiera() {
    let t = montar_f();
    aparte(&t, None);
    nueva_pauta(&t, 3, "2026-10-20", json!({ "vigenteHasta": "2026-11-01" }));
    let e = evaluar(&t);
    assert_eq!(e["aparte"], json!([]));
    assert!(codigos(&e, "avisos").contains(&"PAUTA_TERMINADA".to_string()));
    let l = ok(listar_tratamientos(&t, 1.0, false));
    let x = l.iter().find(|x| x.id == 3).unwrap();
    assert_eq!(x.pauta_vigente_texto, "La pauta terminó el 01/11/2026");
    assert!(x.fin_pauta.as_ref().unwrap().terminada);
    let p = validada(&t);
    assert!(!hoja(&t, p.id).contains("Macrogol"));
}

#[test]
fn si_precisa_sin_dosis_sale_a_demanda_con_sus_instrucciones() {
    let t = montar_f();
    t.bd.exec("INSERT INTO tratamiento(id, paciente_id, principio_activo, emblistable) VALUES (4,1,'Paracetamol',1)").unwrap();
    nueva_pauta(
        &t,
        4,
        "2026-11-01",
        json!({ "patron": "si_precisa", "dosis": [], "instrucciones": "1 si hay dolor, máximo 3 al día" }),
    );
    let e = evaluar(&t);
    assert_eq!(
        e["aparte"][0]["texto"],
        "A DEMANDA: Paracetamol: si precisa — 1 si hay dolor, máximo 3 al día"
    );
    assert_eq!(e["bloqueos"], json!([]));
}

#[test]
fn la_pauta_con_fin_se_respeta_en_el_blister_en_la_cobertura_y_en_la_ficha() {
    let t = montar_f();
    // Antibiótico: 1 al día 5 días (3 a 7 de noviembre), con una caja de 5.
    t.bd.exec("INSERT INTO tratamiento(id, paciente_id, principio_activo, cn_preferente, emblistable) VALUES (5,1,'Antibiótico','123456',1)").unwrap();
    let r = nueva_pauta(&t, 5, "2026-11-03", json!({ "vigenteHasta": "2026-11-07" }));
    assert!(!r.fin_pauta.unwrap().cubierta, "todavía no hay caja");
    envase(&t, "123456", Some(5), "ANT1", "2027-12-31", 5.0);
    let e = evaluar(&t);
    assert_eq!(
        e["bloqueos"],
        json!([]),
        "la caja justa basta: no se piden unidades de más"
    );
    let dias: Vec<&str> = e["tomas"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|x| x["tratamientoId"] == 5)
        .map(|x| x["fecha"].as_str().unwrap())
        .collect();
    assert_eq!(
        dias,
        [
            "2026-11-03",
            "2026-11-04",
            "2026-11-05",
            "2026-11-06",
            "2026-11-07"
        ]
    );
    mover_reloj(&t, "2026-11-03T09:00:00Z");
    let ver = |t: &ContextoPruebas| {
        ok(listar_tratamientos(t, 1.0, false))
            .into_iter()
            .find(|x| x.id == 5)
            .unwrap()
    };
    let x = ver(&t);
    assert_eq!(
        x.pauta_vigente_texto,
        "1 desayuno, a diario, hasta el 07/11/2026"
    );
    assert!(
        x.fin_pauta.unwrap().cubierta,
        "llega hasta el final: no falta nada"
    );
    // Acabada: sigue abierto y se dice.
    mover_reloj(&t, "2026-11-08T09:00:00Z");
    let x = ver(&t);
    assert_eq!(x.pauta_vigente_texto, "La pauta terminó el 07/11/2026");
    assert!(x.finalizado_en.is_none() && x.cobertura_dias.is_none());
}

#[test]
fn al_validar_se_guardan_los_textos_que_ve_quien_valida_no_los_del_dia_que_se_preparo() {
    let t = montar_f();
    aparte(&t, Some("nota vieja"));
    envase(&t, "123456", Some(3), "MAC1", "2027-12-31", 20.0);
    let p = preparada(&t);
    // Mismas tomas, otras instrucciones; y se corrige la nota de lo que va aparte.
    nueva_pauta(&t, 2, "2026-11-03", json!({ "instrucciones": "en ayunas" }));
    t.bd.exec("UPDATE tratamiento SET nota_farmaceutico = 'nota buena' WHERE id = 3")
        .unwrap();
    ok(ciclo::validar_preparacion(
        &t,
        p.id as f64,
        None::<&OpcionesValidacion>,
    ));
    let h = hoja(&t, p.id);
    assert!(
        h.contains("en ayunas") && h.contains("nota buena") && !h.contains("nota vieja"),
        "{h}"
    );
    assert!(
        h.contains("lote MAC1"),
        "la caja de lo que va aparte no se pierde al validar"
    );
    let a: String =
        t.bd.query_row(
            "SELECT despues FROM auditoria WHERE accion = 'validar' AND entidad = 'preparacion'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    let a: Value = serde_json::from_str(&a).unwrap();
    assert!(
        a["textosActualizados"].to_string().contains("nota vieja"),
        "{a}"
    );
}
