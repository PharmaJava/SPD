//! Traducción de `tests/clinica-base-clinico.test.ts` (tratamientos, pautas, cobertura, envases, alertas y panel).

use chrono::{DateTime, Utc};
use rusqlite::params;
use serde_json::{json, Value};

use super::clinica_base::{consentir, crear_med as med, crear_paciente as pac, id};
use super::*;

pub fn trat(m: &Montaje, paciente_id: i64, extra: Value) -> Value {
    let mut base = json!({ "pacienteId": paciente_id, "principioActivo": "metformina", "emblistable": true });
    for (k, v) in extra.as_object().cloned().unwrap_or_default() {
        base[k] = v;
    }
    bien(m.api().llamar("guardarTratamiento", json!([base])))
}

pub fn pauta(momentos: &[i64], extra: Value) -> Value {
    let dosis: Vec<Value> = momentos.iter().map(|m| json!({ "momentoId": m, "unidades": 1 })).collect();
    let mut base = json!({ "vigenteDesde": "2026-11-01", "patron": "diario", "origen": "receta", "dosis": dosis });
    for (k, v) in extra.as_object().cloned().unwrap_or_default() {
        base[k] = v;
    }
    base
}

pub fn gp(m: &Montaje, t: i64, p: Value) -> ResultadoSpd<Value> {
    m.api().llamar("guardarPauta", json!([t, p]))
}

pub fn reloj(m: &Montaje, iso: &str) {
    *m.t.reloj.borrow_mut() = DateTime::parse_from_rfc3339(iso).unwrap().with_timezone(&Utc);
}

pub struct Escenario {
    pub m: Montaje,
    pub p: Value,
    pub t: Value,
}

/// Paciente con consentimiento, tratamiento de metformina 1+1 diario y su pauta.
pub fn escenario() -> Escenario {
    let m = farma();
    let p = pac(&m, json!({}));
    consentir(&m, id(&p));
    med(&m, json!({}));
    let t = trat(&m, id(&p), json!({}));
    bien(gp(&m, id(&t), pauta(&[1, 3], json!({}))));
    Escenario { m, p, t }
}

fn avisos(v: &Value) -> Vec<String> {
    v["avisos"].as_array().unwrap().iter().map(|a| a.as_str().unwrap().to_string()).collect()
}

// ───────────────────────────── Tratamientos ─────────────────────────────

#[test]
fn tratamiento_alta_validaciones_y_paciente_inexistente() {
    let m = farma();
    let p = pac(&m, json!({}));
    let t = trat(&m, id(&p), json!({ "dosisTexto": "850 mg", "indicacion": "Diabetes" }));
    assert_eq!(t["pautaVigenteTexto"], "Sin pauta");
    assert_eq!(t["emblistable"], true);
    let g = |v: Value| m.api().llamar("guardarTratamiento", json!([v]));
    mal(g(json!({ "pacienteId": id(&p), "principioActivo": " ", "emblistable": true })), Some("VALIDACION"), Some("principio activo"));
    mal(g(json!({ "pacienteId": 999, "principioActivo": "x", "emblistable": true })), Some("NO_ENCONTRADO"), None);
    mal(g(json!({ "pacienteId": id(&p), "principioActivo": "x", "emblistable": false })), Some("VALIDACION"), Some("motivo"));
    let ne = bien(g(json!({ "pacienteId": id(&p), "principioActivo": "insulina", "emblistable": false, "motivoNoEmblistable": "Inyectable" })));
    assert_eq!(ne["motivoNoEmblistable"], "Inyectable");
    mal(g(json!({ "pacienteId": id(&p), "principioActivo": "x", "emblistable": true, "cnPreferente": "999999" })), Some("VALIDACION"), Some("catálogo"));
    mal(g(json!({ "pacienteId": id(&p), "principioActivo": "x", "emblistable": true, "cnPreferente": "zz" })), Some("VALIDACION"), Some("CN"));
}

#[test]
fn tratamiento_un_medicamento_no_apto_no_se_marca_emblistable_modificar_y_no_cambiar_de_paciente() {
    let m = farma();
    let p = pac(&m, json!({}));
    let q = pac(&m, json!({ "nombre": "Luis" }));
    med(&m, json!({ "cn": "654321", "nombre": "Sintrom 4 mg", "principiosActivos": "acenocumarol", "formaFarmaceutica": "COMPRIMIDO" }));
    let g = |v: Value| m.api().llamar("guardarTratamiento", json!([v]));
    mal(g(json!({ "pacienteId": id(&p), "principioActivo": "acenocumarol", "cnPreferente": "654321", "emblistable": true })), Some("VALIDACION"), Some("NO APTO"));
    let ok = bien(g(json!({ "pacienteId": id(&p), "principioActivo": "acenocumarol", "cnPreferente": "654321", "emblistable": false, "motivoNoEmblistable": "Dosis según INR" })));
    assert_eq!(ok["medicamento"]["cn"], "654321");
    let t2 = bien(g(json!({ "id": id(&ok), "pacienteId": id(&p), "principioActivo": "acenocumarol", "emblistable": false, "motivoNoEmblistable": "INR", "notaFarmaceutico": "Aparte" })));
    assert_eq!(t2["notaFarmaceutico"], "Aparte");
    mal(g(json!({ "id": id(&ok), "pacienteId": id(&q), "principioActivo": "x", "emblistable": false, "motivoNoEmblistable": "y" })), Some("VALIDACION"), Some("otro paciente"));
    assert_eq!(m.n("SELECT count(*) FROM auditoria WHERE entidad = 'tratamiento' AND accion = 'modificar'"), 1);
    bien(m.api().llamar("darDeBajaPaciente", json!([id(&q), "baja", "baja"])));
    mal(g(json!({ "pacienteId": id(&q), "principioActivo": "x", "emblistable": true })), Some("VALIDACION"), Some("baja"));
}

#[test]
fn pauta_v1_version_1_texto_legible_1_desayuno_1_cena_a_diario_y_auditoria() {
    let e = escenario();
    let l = bien(e.m.api().llamar("listarTratamientos", json!([id(&e.p)])));
    let tr = &l[0];
    assert_eq!(tr["pautaVigenteTexto"], "1 desayuno + 1 cena, a diario");
    assert_eq!(tr["pautas"].as_array().unwrap().len(), 1);
    assert_eq!(tr["pautas"][0]["version"], 1);
    assert_eq!(e.m.n("SELECT count(*) FROM auditoria WHERE entidad = 'pauta_version' AND accion = 'crear'"), 1);
}

const COLS_VERSION: &str = "SELECT id, tratamiento_id, version, vigente_desde, patron, dias_semana, cada_n_dias, ciclo_on, ciclo_off, fecha_ancla, instrucciones, origen, origen_detalle, creado_por, creado_en FROM pauta_version ORDER BY id";

fn filas(m: &Montaje, sql: &str) -> Vec<Vec<String>> {
    let mut st = m.bd().prepare(sql).unwrap();
    let n = st.column_count();
    st.query_map([], |r| {
        Ok((0..n)
            .map(|i| format!("{:?}", r.get_ref(i).unwrap()))
            .collect::<Vec<_>>())
    })
    .unwrap()
    .map(Result::unwrap)
    .collect()
}

#[test]
fn pauta_v2_version_1_cierra_la_anterior_el_dia_anterior_y_el_historial_queda_intacto() {
    let e = escenario();
    let antes = filas(&e.m, COLS_VERSION);
    let dosis_antes = filas(&e.m, "SELECT * FROM pauta_dosis ORDER BY pauta_version_id, momento_id");
    let r = bien(gp(&e.m, id(&e.t), pauta(&[1, 2, 3], json!({ "vigenteDesde": "2026-11-10", "origen": "informe_medico", "origenDetalle": "Cardiología" }))));
    assert_eq!(r["pautas"].as_array().unwrap().len(), 2);
    assert_eq!(r["pautas"][1]["version"], 2);
    assert_eq!(r["pautas"][0]["vigenteHasta"], "2026-11-09");
    assert_eq!(r["pautaVigenteTexto"], "1 desayuno + 1 cena, a diario", "v1 sigue vigente hasta el 10");
    let despues = filas(&e.m, COLS_VERSION);
    assert_eq!(despues.len(), 2);
    // Nada del historial cambia salvo vigente_hasta de la anterior.
    assert_eq!(despues[0], antes[0]);
    let dosis_despues = filas(&e.m, "SELECT * FROM pauta_dosis ORDER BY pauta_version_id, momento_id");
    assert_eq!(&dosis_despues[..dosis_antes.len()], &dosis_antes[..]);
    assert_eq!(e.m.n("SELECT count(*) FROM auditoria WHERE entidad = 'pauta_version'"), 3);
}

#[test]
fn pauta_una_version_nueva_no_puede_empezar_antes_o_el_mismo_dia_que_otra_existente() {
    let e = escenario();
    mal(gp(&e.m, id(&e.t), pauta(&[1], json!({ "vigenteDesde": "2026-11-01" }))), Some("VALIDACION"), Some("Ya existe una versión"));
    mal(gp(&e.m, id(&e.t), pauta(&[1], json!({ "vigenteDesde": "2026-10-01" }))), Some("VALIDACION"), Some("Ya existe una versión"));
}

#[test]
fn pauta_semanal_lunes_1_desayuno_y_aviso_de_pauta_semanal_en_el_dto() {
    let e = escenario();
    let r = bien(gp(&e.m, id(&e.t), pauta(&[1], json!({ "vigenteDesde": "2026-11-02", "patron": "dias_semana", "diasSemana": [1] }))));
    assert_eq!(r["pautaVigenteTexto"], "lunes: 1 desayuno");
    assert!(avisos(&r).iter().any(|a| a.contains("PAUTA SEMANAL")));
}

#[test]
fn pauta_textos_de_varios_dias_cada_n_dias_ciclo_y_fracciones() {
    let e = escenario();
    let txt = |extra: Value, desde: &str| -> Value {
        reloj(&e.m, &format!("{desde}T09:00:00Z"));
        let mut p = pauta(&[3], extra);
        p["vigenteDesde"] = json!(desde);
        bien(gp(&e.m, id(&e.t), p))["pautaVigenteTexto"].clone()
    };
    assert_eq!(txt(json!({ "patron": "dias_semana", "diasSemana": [1, 3, 5] }), "2026-11-02"), "lunes, miércoles y viernes: 1 cena");
    assert_eq!(txt(json!({ "patron": "cada_n_dias", "cadaNDias": 3, "fechaAncla": "2026-11-03" }), "2026-11-03"), "1 cena, cada 3 días");
    assert_eq!(txt(json!({ "patron": "ciclo", "cicloOn": 21, "cicloOff": 7, "fechaAncla": "2026-11-04" }), "2026-11-04"), "1 cena, 21 días con toma y 7 de descanso");
    assert_eq!(txt(json!({ "dosis": [{ "momentoId": 1, "unidades": 0.5 }] }), "2026-11-05"), "0,5 desayuno, a diario");
}

#[test]
fn pauta_los_errores_del_dominio_se_devuelven_con_su_texto_y_no_se_guarda_nada() {
    let e = escenario();
    let t = id(&e.t);
    let antes = e.m.n("SELECT count(*) FROM pauta_version");
    mal(gp(&e.m, t, pauta(&[], json!({ "vigenteDesde": "2026-12-01" }))), Some("VALIDACION"), Some("no tiene dosis"));
    mal(gp(&e.m, t, pauta(&[1], json!({ "vigenteDesde": "2026-12-01", "patron": "dias_semana" }))), Some("VALIDACION"), Some("diasSemana"));
    mal(gp(&e.m, t, pauta(&[1], json!({ "vigenteDesde": "2026-12-01", "dosis": [{ "momentoId": 1, "unidades": 0.3 }] }))), Some("VALIDACION"), Some("0,25"));
    // Origen fuera de la lista: lo rechaza el tipo (ARGUMENTOS).
    mal(gp(&e.m, t, pauta(&[1], json!({ "vigenteDesde": "2026-12-01", "origen": "inventado" }))), Some(COD_ARGUMENTOS), None);
    mal(gp(&e.m, t, pauta(&[1], json!({ "vigenteDesde": "ayer" }))), Some("VALIDACION"), Some("fecha"));
    mal(gp(&e.m, t, pauta(&[99], json!({ "vigenteDesde": "2026-12-01" }))), Some("VALIDACION"), Some("no existe"));
    mal(gp(&e.m, 999, pauta(&[1, 3], json!({}))), Some("NO_ENCONTRADO"), None);
    assert_eq!(e.m.n("SELECT count(*) FROM pauta_version"), antes);
}

/// Una caja en uso metida directamente (para no depender de registrarEnvase).
pub fn caja_directa(m: &Montaje, paciente: i64, tratamiento: Option<i64>, cn: &str, lote: &str, caducidad: &str, unidades: f64) -> i64 {
    m.bd()
        .run(
            "INSERT INTO envase(paciente_id,tratamiento_id,cn,lote,caducidad,origen_lectura,unidades_inicio,unidades_restantes,recibido_en,recibido_por,estado) VALUES (?,?,?,?,?,'manual',?,?,'2026-11-02T09:00:00Z',1,'en_uso')",
            params![paciente, tratamiento, cn, lote, caducidad, unidades, unidades],
        )
        .unwrap()
        .ultimo_id
}

#[test]
fn pauta_un_cambio_avisa_de_los_blisteres_ya_preparados_que_cubren_esas_fechas() {
    let e = escenario();
    let v1 = e.m.n("SELECT id FROM pauta_version");
    let envase = caja_directa(&e.m, id(&e.p), Some(id(&e.t)), "712729", "L1", "2027-12-31", 30.0);
    let prep = e.m.bd()
        .run(
            "INSERT INTO preparacion(id_publico,paciente_id,fecha_inicio,fecha_fin,caducidad_spd,validez_dias,estado) VALUES (?,?,?,?,?,14,'entregado')",
            params!["a1b2c3d4-0000-4000-8000-000000000001", id(&e.p), "2026-11-02", "2026-11-08", "2026-11-16"],
        )
        .unwrap()
        .ultimo_id;
    e.m.bd()
        .run(
            "INSERT INTO preparacion_linea(preparacion_id,tratamiento_id,pauta_version_id,envase_id,fecha,momento_id,unidades) VALUES (?,?,?,?,?,?,1)",
            params![prep, id(&e.t), v1, envase, "2026-11-05", 1],
        )
        .unwrap();
    let r = bien(gp(&e.m, id(&e.t), pauta(&[1], json!({ "vigenteDesde": "2026-11-05" }))));
    assert!(avisos(&r).iter().any(|a| a.contains("blíster") && a.contains("entregado")), "{:?}", avisos(&r));
    assert_eq!(r["blisteresAfectados"][0]["idPublico"], "a1b2c3d4-0000-4000-8000-000000000001");
}

#[test]
fn finalizar_tratamiento_motivo_obligatorio_no_se_repite_no_admite_pautas_y_se_oculta_por_defecto() {
    let e = escenario();
    let t = id(&e.t);
    mal(e.m.api().llamar("finalizarTratamiento", json!([t, " "])), Some("VALIDACION"), Some("motivo"));
    let f = bien(e.m.api().llamar("finalizarTratamiento", json!([t, "Suspendido por el médico"])));
    assert_eq!(f["motivoFin"], "Suspendido por el médico");
    assert_eq!(f["finalizadoEn"], "2026-11-02T09:00:00Z");
    assert_eq!(f["coberturaDias"], Value::Null);
    mal(e.m.api().llamar("finalizarTratamiento", json!([t, "otra vez"])), Some("VALIDACION"), Some("ya está finalizado"));
    mal(gp(&e.m, t, pauta(&[1], json!({ "vigenteDesde": "2026-12-01" }))), Some("VALIDACION"), Some("finalizado"));
    assert_eq!(bien(e.m.api().llamar("listarTratamientos", json!([id(&e.p)]))).as_array().unwrap().len(), 0);
    assert_eq!(bien(e.m.api().llamar("listarTratamientos", json!([id(&e.p), true]))).as_array().unwrap().len(), 1);
    assert_eq!(e.m.n("SELECT count(*) FROM tratamiento"), 1);
    assert_eq!(e.m.n("SELECT count(*) FROM auditoria WHERE accion = 'finalizar'"), 1);
}

#[test]
fn guardar_pauta_cada_n_dias_sin_ancla_hereda_la_fase_de_la_version_anterior_un_cambio_de_dosis_semanal_no_la_desplaza() {
    let e = escenario();
    let t = id(&e.t);
    bien(gp(&e.m, t, pauta(&[1], json!({ "vigenteDesde": "2026-11-02", "patron": "dias_semana", "diasSemana": [1] }))));
    reloj(&e.m, "2026-11-02T09:00:00Z");
    bien(gp(&e.m, t, pauta(&[1], json!({ "vigenteDesde": "2026-11-03", "patron": "cada_n_dias", "cadaNDias": 7, "fechaAncla": "2026-11-02" }))));
    let r = bien(gp(&e.m, t, pauta(&[1], json!({ "vigenteDesde": "2026-11-05", "patron": "cada_n_dias", "cadaNDias": 7, "dosis": [{ "momentoId": 1, "unidades": 2 }] }))));
    let ps = r["pautas"].as_array().unwrap();
    assert_eq!(ps[ps.len() - 1]["fechaAncla"], "2026-11-02");
}

#[test]
fn guardar_pauta_cada_n_dias_sin_ancla_y_sin_version_anterior_que_heredar_se_rechaza() {
    let e = escenario();
    let t = id(&e.t);
    mal(gp(&e.m, t, pauta(&[1], json!({ "vigenteDesde": "2026-11-05", "patron": "cada_n_dias", "cadaNDias": 7 }))), Some("VALIDACION"), Some("fechaAncla"));
    mal(gp(&e.m, t, pauta(&[1], json!({ "vigenteDesde": "2026-11-05", "patron": "ciclo", "cicloOn": 5, "cicloOff": 2 }))), Some("VALIDACION"), Some("fechaAncla"));
}

#[test]
fn guardar_pauta_la_secuencia_se_rompe_respecto_a_la_ultima_toma_de_la_version_previa_se_rechaza() {
    let e = escenario();
    let t = id(&e.t);
    reloj(&e.m, "2026-11-02T09:00:00Z");
    bien(gp(&e.m, t, pauta(&[1], json!({ "vigenteDesde": "2026-11-02", "patron": "cada_n_dias", "cadaNDias": 7, "fechaAncla": "2026-11-02" }))));
    let msg = mal(
        gp(&e.m, t, pauta(&[1], json!({ "vigenteDesde": "2026-11-05", "patron": "cada_n_dias", "cadaNDias": 7, "fechaAncla": "2026-11-05", "dosis": [{ "momentoId": 1, "unidades": 2 }] }))),
        Some("VALIDACION"),
        None,
    );
    assert!(msg.to_lowercase().contains("secuencia") && msg.contains("se rompe"), "{msg}");
    bien(gp(&e.m, t, pauta(&[1], json!({ "vigenteDesde": "2026-11-05", "patron": "cada_n_dias", "cadaNDias": 7, "fechaAncla": "2026-11-02", "dosis": [{ "momentoId": 1, "unidades": 2 }] }))));
}

#[test]
fn guardar_pauta_una_pauta_temporal_que_cierra_la_indefinida_avisa_de_que_el_tratamiento_quedara_sin_pauta() {
    let e = escenario();
    let r = bien(gp(&e.m, id(&e.t), pauta(&[1], json!({ "vigenteDesde": "2026-11-04", "vigenteHasta": "2026-11-08", "dosis": [{ "momentoId": 1, "unidades": 2 }] }))));
    assert!(avisos(&r).iter().any(|a| a.contains("SIN pauta") && a.contains("temporal")), "{:?}", avisos(&r));
}

#[test]
fn pautas_guardadas_sin_ancla_legado_su_fase_efectiva_sigue_siendo_vigente_desde() {
    let e = escenario();
    let v = e.m.bd()
        .run(
            "INSERT INTO pauta_version(tratamiento_id,version,vigente_desde,patron,cada_n_dias,origen,creado_por) VALUES (?,9,'2026-12-01','cada_n_dias',3,'receta',1)",
            [id(&e.t)],
        )
        .unwrap()
        .ultimo_id;
    e.m.bd().run("INSERT INTO pauta_dosis(pauta_version_id,momento_id,unidades) VALUES (?,1,1)", [v]).unwrap();
    let l = bien(e.m.api().llamar("listarTratamientos", json!([id(&e.p)])));
    let p9 = l[0]["pautas"].as_array().unwrap().iter().find(|x| x["version"] == 9).unwrap().clone();
    assert_eq!(p9["fechaAncla"], "2026-12-01");
}

#[test]
fn una_pauta_corregida_el_mismo_dia_no_se_borra_queda_en_el_historial_con_su_motivo() {
    // Regla «el historial no se borra, se versiona» (correcciones-funcionales): corregir la v1 el mismo día.
    let e = escenario();
    let t = id(&e.t);
    mal(gp(&e.m, t, pauta(&[1], json!({ "vigenteDesde": "2026-11-01", "origen": "correccion" }))), Some("VALIDACION"), Some("motivo"));
    let r = bien(gp(&e.m, t, pauta(&[1], json!({ "vigenteDesde": "2026-11-01", "origen": "correccion", "origenDetalle": "Error al teclear" }))));
    assert_eq!(r["pautas"].as_array().unwrap().len(), 2);
    assert_eq!(e.m.n("SELECT count(*) FROM pauta_version"), 2);
    assert_eq!(e.m.n("SELECT count(*) FROM pauta_dosis WHERE pauta_version_id = (SELECT min(id) FROM pauta_version)"), 2);
    assert_eq!(r["pautaVigenteTexto"], "1 desayuno, a diario");
    assert_eq!(e.m.n("SELECT count(*) FROM auditoria WHERE entidad = 'pauta_version' AND accion = 'modificar' AND motivo LIKE 'Corregida por la versión 2:%'"), 1);
}
