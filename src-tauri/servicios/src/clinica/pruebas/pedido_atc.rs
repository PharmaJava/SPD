//! «Qué cajas pedir» (`necesidadesPedido`), código ATC de los medicamentos (`guardarAtcMedicamento`,
//! `nombreGrupoAtc`) y alergias con grupo ATC (`guardarSalud`), a través de la base.

use serde_json::{json, Value};

use super::clinica_base::{consentir, crear_med as med, crear_paciente as pac, id};
use super::clinica_base_clinico::{caja, gp, pauta, trat};
use super::*;

// ───────────────────────────── Pedido ─────────────────────────────

/// Paciente con consentimiento y un tratamiento de metformina 1+1 diario con CN preferente 712729 (caja de 50).
fn paciente_con_trat(m: &Montaje, nombre: &str, extra_trat: Value) -> (i64, i64) {
    let p = pac(m, json!({ "nombre": nombre }));
    consentir(m, id(&p));
    let mut e = json!({ "cnPreferente": "712729" });
    for (k, v) in extra_trat.as_object().cloned().unwrap_or_default() {
        e[k] = v;
    }
    let t = trat(m, id(&p), e);
    bien(gp(m, id(&t), pauta(&[1, 3], json!({}))));
    (id(&p), id(&t))
}

fn pedido(m: &Montaje, dias: Value) -> Value {
    bien(m.api().llamar("necesidadesPedido", json!([dias])))
}

fn montaje_con_med() -> Montaje {
    let m = farma();
    med(&m, json!({}));
    m
}

#[test]
fn pedido_lo_que_falta_para_14_dias_cuadra_con_la_cobertura_y_se_agrupa_por_cn() {
    let m = montaje_con_med();
    let (p1, _) = paciente_con_trat(&m, "Ana", json!({}));
    let (p2, _) = paciente_con_trat(&m, "Berta", json!({}));
    bien(caja(&m, p1, json!({ "unidades": 10 })));
    bien(caja(&m, p2, json!({ "unidades": 20, "lote": "L2" })));
    let v = pedido(&m, Value::Null);
    assert_eq!(v["dias"], 14);
    assert_eq!(v["hoy"], "2026-11-02");
    assert_eq!(v["hasta"], "2026-11-15");
    let meds = v["medicamentos"].as_array().unwrap();
    assert_eq!(meds.len(), 1, "{v}");
    let l = &meds[0];
    assert_eq!(l["cn"], "712729");
    assert_eq!(l["nombre"], "Metformina Cinfa 850 mg");
    assert_eq!(l["unidadesEnvase"], 50);
    // 28 por paciente: faltan 18 + 8.
    assert_eq!(l["unidadesFaltan"], 26);
    // Una caja aproximada por paciente (cada uno tiene sus cajas en custodia).
    assert_eq!(l["cajasAprox"], 2);
    let ps = l["pacientes"].as_array().unwrap();
    assert_eq!(ps.len(), 2);
    let ana = ps.iter().find(|x| x["pacienteId"] == p1).unwrap();
    assert_eq!(ana["unidadesNecesarias"], 28);
    assert_eq!(ana["unidadesCubiertas"], 10);
    assert_eq!(ana["unidadesFaltan"], 18);
    // La cobertura es la misma que enseña la ficha: 10 unidades a 2 al día.
    assert_eq!(ana["coberturaDias"], 5);
    assert_eq!(ana["cajasEnUso"], 1);
    assert_eq!(ana["aparte"], false);
    let lt = bien(m.api().llamar("listarTratamientos", json!([p1])));
    assert_eq!(lt[0]["coberturaDias"], ana["coberturaDias"]);
    assert!(v["revisarAMano"].as_array().unwrap().is_empty());
    // El CSV lleva el medicamento y NO lleva datos de pacientes.
    let csv = v["csv"].as_str().unwrap();
    assert!(
        csv.contains("712729;Metformina Cinfa 850 mg;26;50;2"),
        "{csv}"
    );
    assert!(
        !csv.contains("Ana") && !csv.contains("Berta") && !csv.contains("López"),
        "{csv}"
    );
    // No escribe nada en la base.
    assert_eq!(m.n("SELECT count(*) FROM envase"), 2);
}

#[test]
fn pedido_si_las_cajas_cubren_los_dias_no_sale_nada_y_n_se_puede_cambiar() {
    let m = montaje_con_med();
    let (p1, _) = paciente_con_trat(&m, "Ana", json!({}));
    bien(caja(&m, p1, json!({ "unidades": 20 })));
    // 20 unidades a 2 al día: llegan para 7 días pero no para 14.
    assert!(pedido(&m, json!(7))["medicamentos"]
        .as_array()
        .unwrap()
        .is_empty());
    assert_eq!(
        pedido(&m, json!(14))["medicamentos"][0]["unidadesFaltan"],
        8
    );
    // El valor por defecto sale de Ajustes.
    m.bd()
        .exec("INSERT OR REPLACE INTO ajuste(clave, valor) VALUES ('dias_pedido', '10')")
        .unwrap();
    let v = pedido(&m, Value::Null);
    assert_eq!(v["dias"], 10);
    assert!(v["medicamentos"].as_array().unwrap().is_empty(), "{v}");
}

#[test]
fn pedido_dias_fuera_de_rango_o_con_decimales_se_rechazan_y_sin_sesion_tambien() {
    let m = montaje_con_med();
    for d in [json!(0), json!(91), json!(7.5), json!(-3)] {
        mal(
            m.api().llamar("necesidadesPedido", json!([d])),
            Some("VALIDACION"),
            Some("entre 1 y 90"),
        );
    }
    bien(m.api().llamar("necesidadesPedido", json!([1])));
    bien(m.api().llamar("necesidadesPedido", json!([90])));
    let s = montar(None);
    assert!(s.api().llamar("necesidadesPedido", json!([])).is_err());
}

#[test]
fn pedido_una_caja_que_caduca_antes_de_usarse_no_cuenta_y_se_dice_cuanto_se_pierde() {
    let m = montaje_con_med();
    let (p1, _) = paciente_con_trat(&m, "Ana", json!({}));
    bien(caja(
        &m,
        p1,
        json!({ "unidades": 100, "caducidad": "2026-11-06" }),
    ));
    let v = pedido(&m, json!(14));
    let a = &v["medicamentos"][0]["pacientes"][0];
    // Del 2 al 6 de noviembre: 5 días a 2 = 10 unidades usadas; las 90 restantes caducan sin usar.
    assert_eq!(a["unidadesCubiertas"], 10, "{v}");
    assert_eq!(a["unidadesFaltan"], 18);
    assert_eq!(a["unidadesCaducanSinUsar"], 90);
    assert_eq!(a["coberturaDias"], 5);
}

#[test]
fn pedido_si_precisa_va_aparte_para_revisar_a_mano() {
    let m = montaje_con_med();
    let p = pac(&m, json!({}));
    consentir(&m, id(&p));
    let t = trat(&m, id(&p), json!({ "cnPreferente": "712729" }));
    bien(gp(
        &m,
        id(&t),
        pauta(&[1], json!({ "patron": "si_precisa" })),
    ));
    let v = pedido(&m, json!(14));
    assert!(v["medicamentos"].as_array().unwrap().is_empty(), "{v}");
    let r = v["revisarAMano"].as_array().unwrap();
    assert_eq!(r.len(), 1);
    assert_eq!(r[0]["tratamientoId"], id(&t));
    assert!(r[0]["motivo"].as_str().unwrap().contains("si precisa"));
}

#[test]
fn pedido_sin_cn_preferente_se_agrupa_por_principio_activo_sin_cajas_y_con_aviso() {
    let m = montaje_con_med();
    let p = pac(&m, json!({}));
    consentir(&m, id(&p));
    let t = trat(&m, id(&p), json!({ "dosisTexto": "850 mg" }));
    bien(gp(&m, id(&t), pauta(&[1, 3], json!({}))));
    let v = pedido(&m, json!(14));
    let l = &v["medicamentos"][0];
    assert!(l["cn"].is_null(), "{v}");
    assert!(l["nombre"]
        .as_str()
        .unwrap()
        .contains("sin medicamento preferente"));
    assert!(l["cajasAprox"].is_null());
    assert_eq!(l["unidadesFaltan"], 28);
    assert!(v["avisos"].as_array().unwrap().iter().any(|a| a
        .as_str()
        .unwrap()
        .contains("cuántas unidades trae la caja")));
}

#[test]
fn pedido_pacientes_en_pausa_y_finalizados_no_entran_y_lo_que_va_aparte_se_mira_a_mano() {
    let m = montaje_con_med();
    let (p1, _) = paciente_con_trat(&m, "Ana", json!({}));
    let (p2, _) = paciente_con_trat(&m, "Berta", json!({}));
    let (_, t3) = paciente_con_trat(&m, "Carla", json!({}));
    let (p4, _) = paciente_con_trat(
        &m,
        "Dora",
        json!({ "emblistable": false, "motivoNoEmblistable": "Se da aparte" }),
    );
    m.bd()
        .run("UPDATE paciente SET estado = 'pausado' WHERE id = ?", [p2])
        .unwrap();
    bien(m.api().llamar(
        "finalizarTratamiento",
        json!([t3, "Retirado por su médico"]),
    ));
    let v = pedido(&m, json!(14));
    let ps: Vec<i64> = v["medicamentos"][0]["pacientes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|x| x["pacienteId"].as_i64().unwrap())
        .collect();
    assert_eq!(ps, [p1], "{v}");
    // Lo que va aparte con pauta no inventa cajas (podrían ser inhalaciones): se dice que hay que mirarlo.
    let a_mano = v["revisarAMano"].as_array().unwrap();
    assert_eq!(a_mano.len(), 1, "{v}");
    assert_eq!(a_mano[0]["pacienteId"], p4);
    assert!(a_mano[0]["motivo"]
        .as_str()
        .unwrap()
        .starts_with("Va aparte"));
    assert!(v["avisos"]
        .as_array()
        .unwrap()
        .iter()
        .any(|a| a.as_str().unwrap().contains("1 paciente en pausa")));
}

#[test]
fn pedido_una_pauta_con_fin_solo_pide_lo_que_queda_hasta_su_ultimo_dia() {
    let m = montaje_con_med();
    let (_, t) = paciente_con_trat(&m, "Ana", json!({}));
    let faltan = |m: &Montaje| {
        pedido(m, json!(14))["medicamentos"][0]["pacientes"][0]["unidadesFaltan"].clone()
    };
    let sin_fin = faltan(&m).as_f64().unwrap();
    // Mismas tomas, pero sólo cinco días contando hoy (2 de noviembre).
    m.bd()
        .run(
            "UPDATE pauta_version SET vigente_hasta = '2026-11-06' WHERE tratamiento_id = ?",
            [t],
        )
        .unwrap();
    assert_eq!(faltan(&m).as_f64().unwrap(), sin_fin * 5.0 / 14.0);
    // Acabada: no se pide nada.
    m.bd()
        .run("UPDATE pauta_version SET vigente_desde = '2026-10-01', vigente_hasta = '2026-11-01' WHERE tratamiento_id = ?", [t])
        .unwrap();
    let v = pedido(&m, json!(14));
    assert_eq!(
        (&v["medicamentos"], &v["revisarAMano"]),
        (&json!([]), &json!([]))
    );
}

// ───────────────────────────── Código ATC ─────────────────────────────

fn atc(m: &Montaje, e: Value, confirmar: bool) -> ResultadoSpd<Value> {
    m.api()
        .llamar("guardarAtcMedicamento", json!(["712729", e, confirmar]))
}

fn niveles_cima() -> Value {
    json!([
        { "codigo": "A10", "nombre": "FÁRMACOS USADOS EN DIABETES", "nivel": 2 },
        { "codigo": "A10B", "nombre": "HIPOGLUCEMIANTES, EXCL. INSULINAS", "nivel": 3 },
        { "codigo": "A10BA02", "nombre": "metformina", "nivel": 5 }
    ])
}

#[test]
fn atc_queda_propuesto_hasta_que_lo_confirma_un_farmaceutico_y_todo_se_audita() {
    let m = montaje_con_med();
    m.t.cambiar_usuario(Some(RolUsuario::Tecnico));
    let v = bien(atc(
        &m,
        json!({ "codigos": "a10ba02", "origen": "cima", "niveles": niveles_cima() }),
        false,
    ));
    assert_eq!(v["atc"], "A10BA02");
    assert_eq!(v["atcOrigen"], "cima");
    assert_eq!(v["atcEstado"], "propuesta");
    assert_eq!(v["atcNiveles"].as_array().unwrap().len(), 3);
    mal(
        atc(&m, json!({ "codigos": "A10BA02", "origen": "cima" }), true),
        Some("SIN_PERMISO"),
        None,
    );
    assert_eq!(
        m.texto("SELECT atc_estado FROM medicamento WHERE cn='712729'")
            .unwrap(),
        "propuesta"
    );
    m.t.cambiar_usuario(Some(RolUsuario::Farmaceutico));
    let c = bien(atc(
        &m,
        json!({ "codigos": "A10BA02", "origen": "cima", "niveles": niveles_cima() }),
        true,
    ));
    assert_eq!(c["atcEstado"], "confirmada");
    assert!(c["atcConfirmadoEn"].is_string());
    assert_eq!(
        m.n(
            "SELECT count(*) FROM medicamento WHERE cn='712729' AND atc_confirmado_por IS NOT NULL"
        ),
        1
    );
    // Guardar lo mismo no quita la confirmación.
    let igual = bien(atc(
        &m,
        json!({ "codigos": "A10BA02", "origen": "cima", "niveles": niveles_cima() }),
        false,
    ));
    assert_eq!(igual["atcEstado"], "confirmada");
    // Cambiar el código obliga a confirmar otra vez.
    let cambiado = bien(atc(
        &m,
        json!({ "codigos": "A10BA03", "origen": "manual" }),
        false,
    ));
    assert_eq!(cambiado["atcEstado"], "propuesta");
    assert_eq!(cambiado["atcOrigen"], "manual");
    assert!(cambiado["atcNiveles"].is_null());
    assert_eq!(
        m.n("SELECT count(*) FROM medicamento WHERE cn='712729' AND atc_confirmado_por IS NULL"),
        1
    );
    // Cambiar sólo la fuente también.
    bien(atc(
        &m,
        json!({ "codigos": "A10BA03", "origen": "manual" }),
        true,
    ));
    let otra_fuente = bien(atc(
        &m,
        json!({ "codigos": "A10BA03", "origen": "cima" }),
        false,
    ));
    assert_eq!(otra_fuente["atcEstado"], "propuesta");
    // Borrarlo deja «sin datos».
    let borrado = bien(atc(&m, json!({ "codigos": "", "origen": "manual" }), false));
    assert_eq!(borrado["atcEstado"], "sin_datos");
    assert!(borrado["atc"].is_null());
    let au = m.t.auditadas.borrow();
    let modificar: Vec<_> = au.iter().filter(|a| a.accion == "modificar_atc").collect();
    assert_eq!(modificar.len(), 7);
    assert!(modificar
        .iter()
        .all(|a| a.antes.is_some() && a.despues.is_some()));
    assert_eq!(au.iter().filter(|a| a.accion == "confirmar_atc").count(), 2);
}

#[test]
fn atc_errores_codigo_raro_origen_desconocido_niveles_ajenos_confirmar_vacio_y_cn_inexistente() {
    let m = montaje_con_med();
    mal(
        atc(&m, json!({ "codigos": "J01C4", "origen": "manual" }), false),
        Some("VALIDACION"),
        None,
    );
    mal(
        atc(&m, json!({ "codigos": "A10BA02", "origen": "ia" }), false),
        Some("VALIDACION"),
        None,
    );
    mal(
        atc(
            &m,
            json!({ "codigos": "A10BA02", "origen": "cima", "niveles": [{ "codigo": "J01", "nombre": "x", "nivel": 2 }] }),
            false,
        ),
        Some("VALIDACION"),
        Some("no corresponde"),
    );
    mal(
        atc(&m, json!({ "codigos": "", "origen": "manual" }), true),
        Some("VALIDACION"),
        Some("No hay código ATC"),
    );
    mal(
        m.api().llamar(
            "guardarAtcMedicamento",
            json!(["999999", { "codigos": "A10BA02", "origen": "manual" }, false]),
        ),
        Some("NO_ENCONTRADO"),
        None,
    );
    assert_eq!(
        m.texto("SELECT atc_estado FROM medicamento WHERE cn='712729'")
            .unwrap(),
        "sin_datos"
    );
    // Los niveles escritos a mano no se guardan como si vinieran de CIMA.
    let v = bien(atc(
        &m,
        json!({ "codigos": "A10BA02", "origen": "manual", "niveles": niveles_cima() }),
        false,
    ));
    assert!(v["atcNiveles"].is_null());
}

#[test]
fn nombre_de_grupo_solo_si_cima_lo_dio_en_algun_medicamento() {
    let m = montaje_con_med();
    assert!(bien(m.api().llamar("nombreGrupoAtc", json!(["A10B"]))).is_null());
    bien(atc(
        &m,
        json!({ "codigos": "A10BA02", "origen": "cima", "niveles": niveles_cima() }),
        false,
    ));
    let g = bien(m.api().llamar("nombreGrupoAtc", json!(["a10b"])));
    assert_eq!(g["codigo"], "A10B");
    assert_eq!(g["nombre"], "HIPOGLUCEMIANTES, EXCL. INSULINAS");
    assert_eq!(g["fuente"], "cima");
    assert_eq!(g["cn"], "712729");
    // Un grupo que CIMA no nombró: nada (no se inventa).
    assert!(bien(m.api().llamar("nombreGrupoAtc", json!(["A10BB"]))).is_null());
    mal(
        m.api().llamar("nombreGrupoAtc", json!(["10B"])),
        Some("VALIDACION"),
        None,
    );
}

// ───────────────────────────── Alergia con grupo ATC ─────────────────────────────

fn salud(m: &Montaje, v: Value) -> ResultadoSpd<Value> {
    m.api().llamar("guardarSalud", json!([v]))
}

#[test]
fn alergia_con_grupo_atc_se_normaliza_lleva_fuente_y_se_conserva_si_no_se_toca() {
    let m = montaje_con_med();
    let p = pac(&m, json!({}));
    let pid = id(&p);
    let a = bien(salud(
        &m,
        json!({ "pacienteId": pid, "tipo": "alergia", "descripcion": "Penicilinas", "vigente": true,
                "atcPrefijo": " j01c ", "atcGrupoNombre": "Betalactámicos, penicilinas" }),
    ));
    assert_eq!(a["atcPrefijo"], "J01C");
    assert_eq!(a["atcGrupoNombre"], "Betalactámicos, penicilinas");
    assert_eq!(a["atcGrupoFuente"], "farmaceutico");
    // Al editar sin mandar el grupo, se conserva.
    let e = bien(salud(
        &m,
        json!({ "id": id(&a), "pacienteId": pid, "tipo": "alergia", "descripcion": "Penicilinas (urticaria)", "vigente": true }),
    ));
    assert_eq!(e["atcPrefijo"], "J01C");
    assert_eq!(e["atcGrupoNombre"], "Betalactámicos, penicilinas");
    // Con null se quita.
    let q = bien(salud(
        &m,
        json!({ "id": id(&a), "pacienteId": pid, "tipo": "alergia", "descripcion": "Penicilinas", "vigente": true,
                "atcPrefijo": null }),
    ));
    assert!(q["atcPrefijo"].is_null());
    assert!(q["atcGrupoNombre"].is_null());
    let au = m.t.auditadas.borrow();
    let ult = au.iter().rev().find(|x| x.entidad == "salud_dato").unwrap();
    assert!(ult.antes.as_ref().unwrap().to_string().contains("J01C"));
}

#[test]
fn alergia_con_grupo_errores_tipo_prefijo_y_nombre_de_cima_que_no_dio_cima() {
    let m = montaje_con_med();
    let p = pac(&m, json!({}));
    let pid = id(&p);
    mal(
        salud(
            &m,
            json!({ "pacienteId": pid, "tipo": "diagnostico", "descripcion": "Diabetes", "vigente": true, "atcPrefijo": "A10" }),
        ),
        Some("VALIDACION"),
        Some("Sólo una alergia"),
    );
    for raro in ["J1", "J01C1", "01C", "J01CA4", "J01CA04X"] {
        mal(
            salud(
                &m,
                json!({ "pacienteId": pid, "tipo": "alergia", "descripcion": "x", "vigente": true, "atcPrefijo": raro }),
            ),
            Some("VALIDACION"),
            Some("no es un grupo ATC"),
        );
    }
    mal(
        salud(
            &m,
            json!({ "pacienteId": pid, "tipo": "alergia", "descripcion": "x", "vigente": true,
                    "atcPrefijo": "A10B", "atcGrupoNombre": "Inventado", "atcGrupoFuente": "cima" }),
        ),
        Some("VALIDACION"),
        Some("no es el que da CIMA"),
    );
    assert_eq!(m.n("SELECT count(*) FROM salud_dato"), 0);
    // Con el nombre que sí dio CIMA, vale y queda con su fuente.
    bien(atc(
        &m,
        json!({ "codigos": "A10BA02", "origen": "cima", "niveles": niveles_cima() }),
        false,
    ));
    let a = bien(salud(
        &m,
        json!({ "pacienteId": pid, "tipo": "alergia", "descripcion": "x", "vigente": true,
                "atcPrefijo": "A10B", "atcGrupoNombre": "HIPOGLUCEMIANTES, EXCL. INSULINAS", "atcGrupoFuente": "cima" }),
    ));
    assert_eq!(a["atcGrupoFuente"], "cima");
}

#[test]
fn la_lista_de_pacientes_ensena_el_grupo_de_la_alergia() {
    let m = montaje_con_med();
    let p = pac(&m, json!({}));
    bien(salud(
        &m,
        json!({ "pacienteId": id(&p), "tipo": "alergia", "descripcion": "Penicilinas", "vigente": true, "atcPrefijo": "J01C" }),
    ));
    let l = bien(m.api().llamar("listarPacientes", json!([])));
    let txt = l[0]["alergias"].to_string();
    assert!(txt.contains("Penicilinas (grupo ATC J01C)"), "{txt}");
}
