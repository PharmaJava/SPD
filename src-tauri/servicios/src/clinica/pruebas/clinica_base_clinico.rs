//! Traducción de `tests/clinica-base-clinico.test.ts` (tratamientos, pautas, cobertura, envases, alertas y panel).

use chrono::{DateTime, Utc};
use rusqlite::params;
use serde_json::{json, Value};

use super::clinica_base::{consentir, crear_med as med, crear_paciente as pac, id};
use super::*;

pub fn trat(m: &Montaje, paciente_id: i64, extra: Value) -> Value {
    let mut base =
        json!({ "pacienteId": paciente_id, "principioActivo": "metformina", "emblistable": true });
    for (k, v) in extra.as_object().cloned().unwrap_or_default() {
        base[k] = v;
    }
    bien(m.api().llamar("guardarTratamiento", json!([base])))
}

pub fn pauta(momentos: &[i64], extra: Value) -> Value {
    let dosis: Vec<Value> = momentos
        .iter()
        .map(|m| json!({ "momentoId": m, "unidades": 1 }))
        .collect();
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
    *m.t.reloj.borrow_mut() = DateTime::parse_from_rfc3339(iso)
        .unwrap()
        .with_timezone(&Utc);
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
    v["avisos"]
        .as_array()
        .unwrap()
        .iter()
        .map(|a| a.as_str().unwrap().to_string())
        .collect()
}

// ───────────────────────────── Tratamientos ─────────────────────────────

#[test]
fn el_catalogo_propone_el_principio_activo_y_la_dosis_solo_si_es_un_dato() {
    use crate::clinica::medicamentos::propuesta_tratamiento as pt;
    let p = |x: &str| pt(Some(x)).map(|p| (p.principio_activo, p.dosis_texto));
    let s = |a: &str, d: Option<&str>| Some((a.to_string(), d.map(String::from)));
    assert_eq!(
        p(
            r#"[{"nombre":"metformina","cantidad":850,"unidad":"mg"},{"nombre":"sitagliptina","cantidad":"50","unidad":"mg"}]"#
        ),
        s("metformina + sitagliptina", Some("850 mg + 50 mg"))
    );
    // Falta la cantidad de uno: no se propone media dosis.
    assert_eq!(
        p(r#"[{"nombre":"metformina","cantidad":850,"unidad":"mg"},{"nombre":"sitagliptina"}]"#),
        s("metformina + sitagliptina", None)
    );
    // Texto escrito a mano: va tal cual; la dosis no se saca de él.
    assert_eq!(
        p(r#"[{"nombre":"metformina 850 mg"}]"#),
        s("metformina 850 mg", None)
    );
    assert_eq!(p("  "), None);
    assert_eq!(p("[]"), None);
    assert_eq!(pt(None), None);
    // Guardar la ficha desde la pantalla (que devuelve el texto que vio) no pierde las partes del dato.
    let m = farma();
    med(&m, json!({}));
    m.bd().exec(r#"UPDATE medicamento SET principios_activos = '[{"nombre":"metformina","cantidad":"850","unidad":"mg"}]' WHERE cn = '712729'"#).unwrap();
    let visto = bien(m.api().llamar("obtenerMedicamento", json!(["712729"])));
    assert_eq!(visto["principiosActivos"], "metformina 850 mg");
    let r = bien(m.api().llamar("guardarMedicamento", json!([visto, false])));
    assert_eq!(
        r["propuestaTratamiento"],
        json!({ "principioActivo": "metformina", "dosisTexto": "850 mg" })
    );
}

#[test]
fn tratamiento_alta_validaciones_y_paciente_inexistente() {
    let m = farma();
    let p = pac(&m, json!({}));
    let t = trat(
        &m,
        id(&p),
        json!({ "dosisTexto": "850 mg", "indicacion": "Diabetes" }),
    );
    assert_eq!(t["pautaVigenteTexto"], "Sin pauta");
    assert_eq!(t["emblistable"], true);
    let g = |v: Value| m.api().llamar("guardarTratamiento", json!([v]));
    mal(
        g(json!({ "pacienteId": id(&p), "principioActivo": " ", "emblistable": true })),
        Some("VALIDACION"),
        Some("principio activo"),
    );
    mal(
        g(json!({ "pacienteId": 999, "principioActivo": "x", "emblistable": true })),
        Some("NO_ENCONTRADO"),
        None,
    );
    mal(
        g(json!({ "pacienteId": id(&p), "principioActivo": "x", "emblistable": false })),
        Some("VALIDACION"),
        Some("motivo"),
    );
    let ne = bien(g(
        json!({ "pacienteId": id(&p), "principioActivo": "insulina", "emblistable": false, "motivoNoEmblistable": "Inyectable" }),
    ));
    assert_eq!(ne["motivoNoEmblistable"], "Inyectable");
    mal(
        g(
            json!({ "pacienteId": id(&p), "principioActivo": "x", "emblistable": true, "cnPreferente": "999999" }),
        ),
        Some("VALIDACION"),
        Some("catálogo"),
    );
    mal(
        g(
            json!({ "pacienteId": id(&p), "principioActivo": "x", "emblistable": true, "cnPreferente": "zz" }),
        ),
        Some("VALIDACION"),
        Some("CN"),
    );
}

#[test]
fn tratamiento_un_medicamento_no_apto_no_se_marca_emblistable_modificar_y_no_cambiar_de_paciente() {
    let m = farma();
    let p = pac(&m, json!({}));
    let q = pac(&m, json!({ "nombre": "Luis" }));
    med(
        &m,
        json!({ "cn": "654321", "nombre": "Sintrom 4 mg", "principiosActivos": "acenocumarol", "formaFarmaceutica": "COMPRIMIDO" }),
    );
    let g = |v: Value| m.api().llamar("guardarTratamiento", json!([v]));
    mal(
        g(
            json!({ "pacienteId": id(&p), "principioActivo": "acenocumarol", "cnPreferente": "654321", "emblistable": true }),
        ),
        Some("VALIDACION"),
        Some("NO APTO"),
    );
    let ok = bien(g(
        json!({ "pacienteId": id(&p), "principioActivo": "acenocumarol", "cnPreferente": "654321", "emblistable": false, "motivoNoEmblistable": "Dosis según INR" }),
    ));
    assert_eq!(ok["medicamento"]["cn"], "654321");
    let t2 = bien(g(
        json!({ "id": id(&ok), "pacienteId": id(&p), "principioActivo": "acenocumarol", "emblistable": false, "motivoNoEmblistable": "INR", "notaFarmaceutico": "Aparte" }),
    ));
    assert_eq!(t2["notaFarmaceutico"], "Aparte");
    mal(
        g(
            json!({ "id": id(&ok), "pacienteId": id(&q), "principioActivo": "x", "emblistable": false, "motivoNoEmblistable": "y" }),
        ),
        Some("VALIDACION"),
        Some("otro paciente"),
    );
    assert_eq!(
        m.n(
            "SELECT count(*) FROM auditoria WHERE entidad = 'tratamiento' AND accion = 'modificar'"
        ),
        1
    );
    bien(
        m.api()
            .llamar("darDeBajaPaciente", json!([id(&q), "baja", "baja"])),
    );
    mal(
        g(json!({ "pacienteId": id(&q), "principioActivo": "x", "emblistable": true })),
        Some("VALIDACION"),
        Some("baja"),
    );
}

#[test]
fn pauta_v1_version_1_texto_legible_1_desayuno_1_cena_a_diario_y_auditoria() {
    let e = escenario();
    let l = bien(e.m.api().llamar("listarTratamientos", json!([id(&e.p)])));
    let tr = &l[0];
    assert_eq!(tr["pautaVigenteTexto"], "1 desayuno + 1 cena, a diario");
    assert_eq!(tr["pautas"].as_array().unwrap().len(), 1);
    assert_eq!(tr["pautas"][0]["version"], 1);
    assert_eq!(
        e.m.n(
            "SELECT count(*) FROM auditoria WHERE entidad = 'pauta_version' AND accion = 'crear'"
        ),
        1
    );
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
    let dosis_antes = filas(
        &e.m,
        "SELECT * FROM pauta_dosis ORDER BY pauta_version_id, momento_id",
    );
    let r = bien(gp(
        &e.m,
        id(&e.t),
        pauta(
            &[1, 2, 3],
            json!({ "vigenteDesde": "2026-11-10", "origen": "informe_medico", "origenDetalle": "Cardiología" }),
        ),
    ));
    assert_eq!(r["pautas"].as_array().unwrap().len(), 2);
    assert_eq!(r["pautas"][1]["version"], 2);
    assert_eq!(r["pautas"][0]["vigenteHasta"], "2026-11-09");
    assert_eq!(
        r["pautaVigenteTexto"], "1 desayuno + 1 cena, a diario",
        "v1 sigue vigente hasta el 10"
    );
    let despues = filas(&e.m, COLS_VERSION);
    assert_eq!(despues.len(), 2);
    // Nada del historial cambia salvo vigente_hasta de la anterior.
    assert_eq!(despues[0], antes[0]);
    let dosis_despues = filas(
        &e.m,
        "SELECT * FROM pauta_dosis ORDER BY pauta_version_id, momento_id",
    );
    assert_eq!(&dosis_despues[..dosis_antes.len()], &dosis_antes[..]);
    assert_eq!(
        e.m.n("SELECT count(*) FROM auditoria WHERE entidad = 'pauta_version'"),
        3
    );
}

#[test]
fn pauta_una_version_nueva_no_puede_empezar_antes_o_el_mismo_dia_que_otra_existente() {
    let e = escenario();
    mal(
        gp(
            &e.m,
            id(&e.t),
            pauta(&[1], json!({ "vigenteDesde": "2026-11-01" })),
        ),
        Some("VALIDACION"),
        Some("Ya existe una versión"),
    );
    mal(
        gp(
            &e.m,
            id(&e.t),
            pauta(&[1], json!({ "vigenteDesde": "2026-10-01" })),
        ),
        Some("VALIDACION"),
        Some("Ya existe una versión"),
    );
}

#[test]
fn pauta_semanal_lunes_1_desayuno_y_aviso_de_pauta_semanal_en_el_dto() {
    let e = escenario();
    let r = bien(gp(
        &e.m,
        id(&e.t),
        pauta(
            &[1],
            json!({ "vigenteDesde": "2026-11-02", "patron": "dias_semana", "diasSemana": [1] }),
        ),
    ));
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
    assert_eq!(
        txt(
            json!({ "patron": "dias_semana", "diasSemana": [1, 3, 5] }),
            "2026-11-02"
        ),
        "lunes, miércoles y viernes: 1 cena"
    );
    assert_eq!(
        txt(
            json!({ "patron": "cada_n_dias", "cadaNDias": 3, "fechaAncla": "2026-11-03" }),
            "2026-11-03"
        ),
        "1 cena, cada 3 días"
    );
    assert_eq!(
        txt(
            json!({ "patron": "ciclo", "cicloOn": 21, "cicloOff": 7, "fechaAncla": "2026-11-04" }),
            "2026-11-04"
        ),
        "1 cena, 21 días con toma y 7 de descanso"
    );
    assert_eq!(
        txt(
            json!({ "dosis": [{ "momentoId": 1, "unidades": 0.5 }] }),
            "2026-11-05"
        ),
        "0,5 desayuno, a diario"
    );
}

#[test]
fn pauta_los_errores_del_dominio_se_devuelven_con_su_texto_y_no_se_guarda_nada() {
    let e = escenario();
    let t = id(&e.t);
    let antes = e.m.n("SELECT count(*) FROM pauta_version");
    mal(
        gp(&e.m, t, pauta(&[], json!({ "vigenteDesde": "2026-12-01" }))),
        Some("VALIDACION"),
        Some("no tiene dosis"),
    );
    mal(
        gp(
            &e.m,
            t,
            pauta(
                &[1],
                json!({ "vigenteDesde": "2026-12-01", "patron": "dias_semana" }),
            ),
        ),
        Some("VALIDACION"),
        Some("diasSemana"),
    );
    mal(
        gp(
            &e.m,
            t,
            pauta(
                &[1],
                json!({ "vigenteDesde": "2026-12-01", "dosis": [{ "momentoId": 1, "unidades": 0.3 }] }),
            ),
        ),
        Some("VALIDACION"),
        Some("0,25"),
    );
    // Origen fuera de la lista: lo rechaza el tipo (ARGUMENTOS).
    mal(
        gp(
            &e.m,
            t,
            pauta(
                &[1],
                json!({ "vigenteDesde": "2026-12-01", "origen": "inventado" }),
            ),
        ),
        Some(COD_ARGUMENTOS),
        None,
    );
    mal(
        gp(&e.m, t, pauta(&[1], json!({ "vigenteDesde": "ayer" }))),
        Some("VALIDACION"),
        Some("fecha"),
    );
    mal(
        gp(
            &e.m,
            t,
            pauta(&[99], json!({ "vigenteDesde": "2026-12-01" })),
        ),
        Some("VALIDACION"),
        Some("no existe"),
    );
    mal(
        gp(&e.m, 999, pauta(&[1, 3], json!({}))),
        Some("NO_ENCONTRADO"),
        None,
    );
    assert_eq!(e.m.n("SELECT count(*) FROM pauta_version"), antes);
}

/// Una caja en uso metida directamente (para no depender de registrarEnvase).
pub fn caja_directa(
    m: &Montaje,
    paciente: i64,
    tratamiento: Option<i64>,
    cn: &str,
    lote: &str,
    caducidad: &str,
    unidades: f64,
) -> i64 {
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
    let envase = caja_directa(
        &e.m,
        id(&e.p),
        Some(id(&e.t)),
        "712729",
        "L1",
        "2027-12-31",
        30.0,
    );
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
    let r = bien(gp(
        &e.m,
        id(&e.t),
        pauta(&[1], json!({ "vigenteDesde": "2026-11-05" })),
    ));
    assert!(
        avisos(&r)
            .iter()
            .any(|a| a.contains("blíster") && a.contains("entregado")),
        "{:?}",
        avisos(&r)
    );
    assert_eq!(
        r["blisteresAfectados"][0]["idPublico"],
        "a1b2c3d4-0000-4000-8000-000000000001"
    );
}

#[test]
fn finalizar_tratamiento_motivo_obligatorio_no_se_repite_no_admite_pautas_y_se_oculta_por_defecto()
{
    let e = escenario();
    let t = id(&e.t);
    mal(
        e.m.api().llamar("finalizarTratamiento", json!([t, " "])),
        Some("VALIDACION"),
        Some("motivo"),
    );
    let f = bien(e.m.api().llamar(
        "finalizarTratamiento",
        json!([t, "Suspendido por el médico"]),
    ));
    assert_eq!(f["motivoFin"], "Suspendido por el médico");
    assert_eq!(f["finalizadoEn"], "2026-11-02T09:00:00Z");
    assert_eq!(f["coberturaDias"], Value::Null);
    mal(
        e.m.api()
            .llamar("finalizarTratamiento", json!([t, "otra vez"])),
        Some("VALIDACION"),
        Some("ya está finalizado"),
    );
    mal(
        gp(
            &e.m,
            t,
            pauta(&[1], json!({ "vigenteDesde": "2026-12-01" })),
        ),
        Some("VALIDACION"),
        Some("finalizado"),
    );
    assert_eq!(
        bien(e.m.api().llamar("listarTratamientos", json!([id(&e.p)])))
            .as_array()
            .unwrap()
            .len(),
        0
    );
    assert_eq!(
        bien(
            e.m.api()
                .llamar("listarTratamientos", json!([id(&e.p), true]))
        )
        .as_array()
        .unwrap()
        .len(),
        1
    );
    assert_eq!(e.m.n("SELECT count(*) FROM tratamiento"), 1);
    assert_eq!(
        e.m.n("SELECT count(*) FROM auditoria WHERE accion = 'finalizar'"),
        1
    );
}

#[test]
fn guardar_pauta_cada_n_dias_sin_ancla_hereda_la_fase_de_la_version_anterior_un_cambio_de_dosis_semanal_no_la_desplaza(
) {
    let e = escenario();
    let t = id(&e.t);
    bien(gp(
        &e.m,
        t,
        pauta(
            &[1],
            json!({ "vigenteDesde": "2026-11-02", "patron": "dias_semana", "diasSemana": [1] }),
        ),
    ));
    reloj(&e.m, "2026-11-02T09:00:00Z");
    bien(gp(
        &e.m,
        t,
        pauta(
            &[1],
            json!({ "vigenteDesde": "2026-11-03", "patron": "cada_n_dias", "cadaNDias": 7, "fechaAncla": "2026-11-02" }),
        ),
    ));
    let r = bien(gp(
        &e.m,
        t,
        pauta(
            &[1],
            json!({ "vigenteDesde": "2026-11-05", "patron": "cada_n_dias", "cadaNDias": 7, "dosis": [{ "momentoId": 1, "unidades": 2 }] }),
        ),
    ));
    let ps = r["pautas"].as_array().unwrap();
    assert_eq!(ps[ps.len() - 1]["fechaAncla"], "2026-11-02");
}

#[test]
fn guardar_pauta_cada_n_dias_sin_ancla_y_sin_version_anterior_que_heredar_se_rechaza() {
    let e = escenario();
    let t = id(&e.t);
    mal(
        gp(
            &e.m,
            t,
            pauta(
                &[1],
                json!({ "vigenteDesde": "2026-11-05", "patron": "cada_n_dias", "cadaNDias": 7 }),
            ),
        ),
        Some("VALIDACION"),
        Some("fechaAncla"),
    );
    mal(
        gp(
            &e.m,
            t,
            pauta(
                &[1],
                json!({ "vigenteDesde": "2026-11-05", "patron": "ciclo", "cicloOn": 5, "cicloOff": 2 }),
            ),
        ),
        Some("VALIDACION"),
        Some("fechaAncla"),
    );
}

#[test]
fn guardar_pauta_la_secuencia_se_rompe_respecto_a_la_ultima_toma_de_la_version_previa_se_rechaza() {
    let e = escenario();
    let t = id(&e.t);
    reloj(&e.m, "2026-11-02T09:00:00Z");
    bien(gp(
        &e.m,
        t,
        pauta(
            &[1],
            json!({ "vigenteDesde": "2026-11-02", "patron": "cada_n_dias", "cadaNDias": 7, "fechaAncla": "2026-11-02" }),
        ),
    ));
    let msg = mal(
        gp(
            &e.m,
            t,
            pauta(
                &[1],
                json!({ "vigenteDesde": "2026-11-05", "patron": "cada_n_dias", "cadaNDias": 7, "fechaAncla": "2026-11-05", "dosis": [{ "momentoId": 1, "unidades": 2 }] }),
            ),
        ),
        Some("VALIDACION"),
        None,
    );
    assert!(
        msg.to_lowercase().contains("secuencia") && msg.contains("se rompe"),
        "{msg}"
    );
    bien(gp(
        &e.m,
        t,
        pauta(
            &[1],
            json!({ "vigenteDesde": "2026-11-05", "patron": "cada_n_dias", "cadaNDias": 7, "fechaAncla": "2026-11-02", "dosis": [{ "momentoId": 1, "unidades": 2 }] }),
        ),
    ));
}

#[test]
fn guardar_pauta_una_pauta_temporal_que_cierra_la_indefinida_avisa_de_que_el_tratamiento_quedara_sin_pauta(
) {
    let e = escenario();
    let r = bien(gp(
        &e.m,
        id(&e.t),
        pauta(
            &[1],
            json!({ "vigenteDesde": "2026-11-04", "vigenteHasta": "2026-11-08", "dosis": [{ "momentoId": 1, "unidades": 2 }] }),
        ),
    ));
    assert!(
        avisos(&r)
            .iter()
            .any(|a| a.contains("SIN pauta") && a.contains("temporal")),
        "{:?}",
        avisos(&r)
    );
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
    e.m.bd()
        .run(
            "INSERT INTO pauta_dosis(pauta_version_id,momento_id,unidades) VALUES (?,1,1)",
            [v],
        )
        .unwrap();
    let l = bien(e.m.api().llamar("listarTratamientos", json!([id(&e.p)])));
    let p9 = l[0]["pautas"]
        .as_array()
        .unwrap()
        .iter()
        .find(|x| x["version"] == 9)
        .unwrap()
        .clone();
    assert_eq!(p9["fechaAncla"], "2026-12-01");
}

#[test]
fn una_pauta_corregida_el_mismo_dia_no_se_borra_queda_en_el_historial_con_su_motivo() {
    // Regla «el historial no se borra, se versiona» (correcciones-funcionales): corregir la v1 el mismo día.
    let e = escenario();
    let t = id(&e.t);
    mal(
        gp(
            &e.m,
            t,
            pauta(
                &[1],
                json!({ "vigenteDesde": "2026-11-01", "origen": "correccion" }),
            ),
        ),
        Some("VALIDACION"),
        Some("motivo"),
    );
    let r = bien(gp(
        &e.m,
        t,
        pauta(
            &[1],
            json!({ "vigenteDesde": "2026-11-01", "origen": "correccion", "origenDetalle": "Error al teclear" }),
        ),
    ));
    assert_eq!(r["pautas"].as_array().unwrap().len(), 2);
    assert_eq!(e.m.n("SELECT count(*) FROM pauta_version"), 2);
    assert_eq!(e.m.n("SELECT count(*) FROM pauta_dosis WHERE pauta_version_id = (SELECT min(id) FROM pauta_version)"), 2);
    assert_eq!(r["pautaVigenteTexto"], "1 desayuno, a diario");
    assert_eq!(e.m.n("SELECT count(*) FROM auditoria WHERE entidad = 'pauta_version' AND accion = 'modificar' AND motivo LIKE 'Corregida por la versión 2:%'"), 1);
}

// ───────────────────────────── Cobertura ─────────────────────────────

pub fn caja(m: &Montaje, paciente: i64, extra: Value) -> ResultadoSpd<Value> {
    let mut base = json!({ "pacienteId": paciente, "cn": "712729", "lote": "L1", "caducidad": "2027-12-31", "unidades": 30 });
    for (k, v) in extra.as_object().cloned().unwrap_or_default() {
        base[k] = v;
    }
    m.api().llamar("registrarEnvase", json!([base]))
}

fn primero(m: &Montaje, metodo: &str, args: Value) -> Value {
    bien(m.api().llamar(metodo, args))[0].clone()
}

fn codigos(v: &Value) -> Vec<String> {
    v.as_array()
        .unwrap()
        .iter()
        .map(|a| a["codigo"].as_str().unwrap().to_string())
        .collect()
}

#[test]
fn cobertura_30_unidades_a_2_al_dia_son_15_dias_sin_cajas_0_tras_registrar_la_caja_sube() {
    let e = escenario();
    let pid = id(&e.p);
    assert_eq!(
        primero(&e.m, "listarTratamientos", json!([pid]))["coberturaDias"],
        0
    );
    // Sin cajas, la lista dice lo mismo que la ficha: 0 días (antes salía null, «sin dato»).
    assert_eq!(
        primero(&e.m, "listarPacientes", json!([]))["coberturaDias"],
        0
    );
    bien(caja(&e.m, pid, json!({})));
    assert_eq!(
        primero(&e.m, "listarTratamientos", json!([pid]))["coberturaDias"],
        15
    );
    assert_eq!(
        primero(&e.m, "listarPacientes", json!([]))["coberturaDias"],
        15
    );
    bien(caja(&e.m, pid, json!({ "lote": "L2" })));
    assert_eq!(
        primero(&e.m, "listarPacientes", json!([]))["coberturaDias"],
        30
    );
}

#[test]
fn cobertura_una_caja_que_caduca_pronto_solo_cuenta_hasta_su_caducidad() {
    let e = escenario();
    bien(caja(
        &e.m,
        id(&e.p),
        json!({ "caducidad": "2026-11-12", "unidades": 100 }),
    ));
    assert_eq!(
        primero(&e.m, "listarTratamientos", json!([id(&e.p)]))["coberturaDias"],
        11
    );
}

#[test]
fn cobertura_de_un_paciente_minimo_de_sus_tratamientos_emblistables_con_cajas() {
    let e = escenario();
    let pid = id(&e.p);
    med(
        &e.m,
        json!({ "cn": "111111", "nombre": "Enalapril 10 mg", "principiosActivos": "enalapril" }),
    );
    let t2 = trat(&e.m, pid, json!({ "principioActivo": "enalapril" }));
    bien(gp(&e.m, id(&t2), pauta(&[1], json!({}))));
    bien(caja(&e.m, pid, json!({})));
    bien(caja(
        &e.m,
        pid,
        json!({ "cn": "111111", "lote": "E1", "unidades": 28 }),
    ));
    assert_eq!(
        primero(&e.m, "listarPacientes", json!([]))["coberturaDias"],
        15
    );
}

/// Fallo de la 2.0.0: un tratamiento con pauta y SIN cajas no contaba en la cobertura del paciente. La lista enseñaba
/// la del otro tratamiento (15 días) y «Hoy» decía «Pacientes sin cobertura: 0», mientras la ficha decía «Sin cobertura».
#[test]
fn un_tratamiento_sin_cajas_deja_al_paciente_sin_cobertura_en_lista_panel_y_ficha() {
    let e = escenario();
    let pid = id(&e.p);
    med(
        &e.m,
        json!({ "cn": "111111", "nombre": "Atorvastatina 20 mg", "principiosActivos": "atorvastatina" }),
    );
    let t2 = trat(&e.m, pid, json!({ "principioActivo": "atorvastatina" }));
    bien(gp(&e.m, id(&t2), pauta(&[1], json!({}))));
    bien(caja(&e.m, pid, json!({}))); // sólo el primer tratamiento tiene caja (15 días)
    let ficha = bien(e.m.api().llamar("listarTratamientos", json!([pid])));
    let sin_caja = ficha
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["id"] == t2["id"])
        .unwrap();
    assert_eq!(sin_caja["coberturaDias"], 0, "ficha");
    assert_eq!(
        primero(&e.m, "listarPacientes", json!([]))["coberturaDias"],
        0,
        "lista de pacientes"
    );
    let p = panel(&e.m);
    assert_eq!(p["cifras"]["pacientesSinCobertura"], 1, "panel «Hoy»");
    assert!(tarea(&p, "cobertura_baja")["texto"]
        .as_str()
        .unwrap()
        .contains("0 días"));
}

#[test]
fn cobertura_pauta_de_dias_de_la_semana_se_simula_por_calendario() {
    let e = escenario();
    bien(gp(
        &e.m,
        id(&e.t),
        pauta(
            &[1],
            json!({ "vigenteDesde": "2026-11-02", "patron": "dias_semana", "diasSemana": [1] }),
        ),
    ));
    bien(caja(&e.m, id(&e.p), json!({ "unidades": 3 })));
    assert_eq!(
        primero(&e.m, "listarTratamientos", json!([id(&e.p)]))["coberturaDias"],
        21
    );
}

#[test]
fn la_simulacion_dia_a_dia_coincide_con_dias_de_cobertura_en_una_pauta_diaria() {
    use spd_dominio::tipos::{DosisMomento, Envase, EstadoEnvase, PatronPauta, Pauta};
    let env = |id, lote: &str, cad: &str, u| Envase {
        id,
        tratamiento_id: 1,
        cn: "712729".into(),
        lote: lote.into(),
        caducidad: cad.into(),
        numero_serie: None,
        unidades_restantes: u,
        estado: EstadoEnvase::EnUso,
        paciente_id: None,
        aparte: None,
    };
    let envases = vec![
        env(1, "A", "2026-11-20", 10.0),
        env(2, "B", "2027-06-30", 21.0),
    ];
    let diaria = Pauta {
        vigente_desde: "2026-11-01".into(),
        vigente_hasta: None,
        patron: PatronPauta::Diario,
        dias_semana: None,
        cada_n_dias: None,
        ciclo_on: None,
        ciclo_off: None,
        fecha_ancla: None,
        dosis: vec![
            DosisMomento {
                momento_id: 1,
                unidades: 1.0,
            },
            DosisMomento {
                momento_id: 3,
                unidades: 0.5,
            },
        ],
    };
    let ciclo = Pauta {
        patron: PatronPauta::Ciclo,
        ciclo_on: Some(5.0),
        ciclo_off: Some(0.0),
        fecha_ancla: Some("2026-11-01".into()),
        ..diaria.clone()
    };
    let d = super::super::cobertura::dias_cobertura;
    assert_eq!(
        d(&[ciclo], &envases, "2026-11-02"),
        d(std::slice::from_ref(&diaria), &envases, "2026-11-02")
    );
    assert!(d(&[diaria], &envases, "2026-11-02").unwrap().unwrap() > 10);
}

// ───────────────────────────── Envases ─────────────────────────────

#[test]
fn comprobar_una_entrada_no_guarda_nada_y_ensena_bloqueos_y_avisos() {
    let e = escenario();
    let r = bien(e.m.api().llamar("comprobarEntradaEnvase", json!([{ "pacienteId": id(&e.p), "cn": "712729", "lote": "L1", "caducidad": "12/2027", "unidades": 30 }])));
    assert_eq!(r["ok"], true);
    assert_eq!(r["normalizado"]["caducidad"], "2027-12-31");
    assert_eq!(r["medicamentoNombre"], "Metformina Cinfa 850 mg");
    assert!(codigos(&r["atencion"]).contains(&"DESCRIPCION_SIN_CONFIRMAR".to_string()));
    assert_eq!(e.m.n("SELECT count(*) FROM envase"), 0);
    assert_eq!(
        e.m.n("SELECT count(*) FROM auditoria WHERE entidad = 'envase'"),
        0
    );
}

#[test]
fn bloqueos_falta_lote_falta_caducidad_caducada_cn_invalido_cn_fuera_del_catalogo_y_unidades() {
    let e = escenario();
    let pid = id(&e.p);
    let cod = |extra: Value| -> Vec<String> {
        let mut b = json!({ "pacienteId": pid, "cn": "712729", "lote": "L1", "caducidad": "2027-12-31", "unidades": 30 });
        for (k, v) in extra.as_object().cloned().unwrap() {
            b[k] = v;
        }
        codigos(&bien(e.m.api().llamar("comprobarEntradaEnvase", json!([b])))["bloqueos"])
    };
    assert_eq!(cod(json!({ "lote": "" })), vec!["FALTA_LOTE"]);
    assert_eq!(cod(json!({ "caducidad": "" })), vec!["FALTA_CADUCIDAD"]);
    assert_eq!(cod(json!({ "caducidad": "2026-10-01" })), vec!["CADUCADO"]);
    assert!(cod(json!({ "cn": "12" })).contains(&"CN_INVALIDO".to_string()));
    assert_eq!(cod(json!({ "cn": "999999" })), vec!["CN_NO_EN_CATALOGO"]);
    assert_eq!(cod(json!({ "unidades": 0 })), vec!["UNIDADES_INVALIDAS"]);
    assert_eq!(
        cod(json!({ "unidades": 1.1 })),
        vec!["UNIDADES_NO_MULTIPLO"]
    );
    let sin = bien(e.m.api().llamar("comprobarEntradaEnvase", json!([{ "pacienteId": pid, "cn": "999999", "lote": "L", "caducidad": "2027-12-31", "unidades": 1 }])));
    assert!(
        !codigos(&sin["atencion"]).contains(&"CN_DESCONOCIDO".to_string()),
        "no se duplica el aviso con el bloqueo"
    );
}

#[test]
fn registrar_guarda_la_caja_en_uso_asociada_a_su_tratamiento_auditada_y_con_quien_la_recibio() {
    let e = escenario();
    let r = bien(caja(&e.m, id(&e.p), json!({})));
    assert_eq!(r["ok"], true);
    assert!(r["envaseId"].as_i64().is_some());
    assert_eq!(
        e.m.texto("SELECT estado FROM envase").as_deref(),
        Some("en_uso")
    );
    assert_eq!(e.m.n("SELECT tratamiento_id FROM envase"), id(&e.t));
    assert_eq!(
        e.m.n("SELECT CAST(unidades_inicio AS INTEGER) FROM envase"),
        30
    );
    assert_eq!(
        e.m.n("SELECT CAST(unidades_restantes AS INTEGER) FROM envase"),
        30
    );
    assert_eq!(
        e.m.texto("SELECT origen_lectura FROM envase").as_deref(),
        Some("manual")
    );
    assert!(e.m.n("SELECT recibido_por FROM envase") > 0);
    assert!(codigos(&r["info"]).contains(&"TRATAMIENTO_ASOCIADO".to_string()));
    assert_eq!(
        e.m.n("SELECT count(*) FROM auditoria WHERE entidad = 'envase' AND accion = 'crear'"),
        1
    );
}

#[test]
fn registrar_con_bloqueos_no_guarda_nada_y_devuelve_ok_false_no_es_un_fallo_del_servicio() {
    let e = escenario();
    let r = bien(caja(&e.m, id(&e.p), json!({ "lote": "" })));
    assert_eq!(r["ok"], false);
    assert!(r.get("envaseId").is_none());
    assert_eq!(e.m.n("SELECT count(*) FROM envase"), 0);
}

#[test]
fn unidades_por_defecto_si_faltan_se_toman_del_catalogo_y_se_dice_sin_dato_bloquea() {
    let e = escenario();
    let pid = id(&e.p);
    let r = bien(e.m.api().llamar(
        "registrarEnvase",
        json!([{ "pacienteId": pid, "cn": "712729", "lote": "L1", "caducidad": "2027-12-31" }]),
    ));
    assert_eq!(r["ok"], true);
    assert_eq!(r["normalizado"]["unidades"], 50);
    assert!(codigos(&r["info"]).contains(&"UNIDADES_POR_DEFECTO".to_string()));
    assert_eq!(
        e.m.n("SELECT CAST(unidades_inicio AS INTEGER) FROM envase"),
        50
    );
    med(
        &e.m,
        json!({ "cn": "222222", "nombre": "Sin unidades", "principiosActivos": "x", "unidadesEnvase": null }),
    );
    let s = bien(e.m.api().llamar(
        "registrarEnvase",
        json!([{ "pacienteId": pid, "cn": "222222", "lote": "L1", "caducidad": "2027-12-31" }]),
    ));
    assert_eq!(s["ok"], false);
    assert_eq!(s["bloqueos"][0]["codigo"], "UNIDADES_INVALIDAS");
}

#[test]
fn numero_de_serie_repetido_bloqueo_el_unique_de_la_base_lo_respalda() {
    let e = escenario();
    let pid = id(&e.p);
    assert_eq!(
        bien(caja(&e.m, pid, json!({ "numeroSerie": "S1" })))["ok"],
        true
    );
    let r = bien(caja(
        &e.m,
        pid,
        json!({ "numeroSerie": "S1", "lote": "L2" }),
    ));
    assert_eq!(r["ok"], false);
    assert_eq!(r["bloqueos"][0]["codigo"], "SERIE_REPETIDA");
    assert_eq!(e.m.n("SELECT count(*) FROM envase"), 1);
    let err = e.m.bd().run(
        "INSERT INTO envase(paciente_id,cn,lote,caducidad,numero_serie,origen_lectura,unidades_inicio,unidades_restantes,recibido_por) VALUES (?,?,?,?,?,?,?,?,?)",
        params![pid, "712729", "X", "2027-01-01", "S1", "manual", 1, 1, 1],
    );
    assert!(err.unwrap_err().mensaje.contains("UNIQUE"));
}

#[test]
fn datamatrix_real_se_lee_cn_lote_caducidad_y_serie_la_caja_queda_como_datamatrix() {
    use spd_dominio::gs1::{digito_control_gs1, GS};
    let e = escenario();
    let g13 = format!("847000712729{}", digito_control_gs1("847000712729"));
    let lectura = format!("010{g13}17270430") + &format!("10LOT123{GS}21SER99");
    let r = bien(e.m.api().llamar(
        "registrarEnvase",
        json!([{ "pacienteId": id(&e.p), "cn": "", "lecturaDatamatrix": lectura, "unidades": 30 }]),
    ));
    assert_eq!(r["ok"], true, "{r}");
    let n = &r["normalizado"];
    assert_eq!(
        json!([
            n["cn"],
            n["lote"],
            n["caducidad"],
            n["numeroSerie"],
            n["origenLectura"]
        ]),
        json!(["712729", "LOT123", "2027-04-30", "SER99", "datamatrix"])
    );
    assert_eq!(
        e.m.texto("SELECT gtin FROM envase"),
        Some(format!("0{g13}"))
    );
    assert_eq!(
        e.m.texto("SELECT datamatrix_crudo FROM envase"),
        Some(lectura)
    );
}

#[test]
fn asociacion_con_dos_tratamientos_posibles_no_adivina_queda_sin_asociar_y_lo_dice() {
    let e = escenario();
    trat(
        &e.m,
        id(&e.p),
        json!({ "principioActivo": "Metformina 500 mg" }),
    );
    let r = bien(caja(&e.m, id(&e.p), json!({})));
    assert_eq!(r["ok"], true);
    assert!(codigos(&r["info"]).contains(&"TRATAMIENTO_AMBIGUO".to_string()));
    assert_eq!(
        e.m.n("SELECT count(*) FROM envase WHERE tratamiento_id IS NULL"),
        1
    );
}

#[test]
fn asociacion_sin_coincidencia_queda_sin_asociar_una_combinacion_no_se_asocia_a_un_componente() {
    let e = escenario();
    med(
        &e.m,
        json!({ "cn": "333333", "nombre": "Tramadol/Paracetamol", "principiosActivos": json!([{ "nombre": "tramadol" }, { "nombre": "paracetamol" }]).to_string() }),
    );
    trat(&e.m, id(&e.p), json!({ "principioActivo": "paracetamol" }));
    let r = bien(caja(
        &e.m,
        id(&e.p),
        json!({ "cn": "333333", "lote": "Z", "unidades": 20 }),
    ));
    assert!(codigos(&r["info"]).contains(&"TRATAMIENTO_NO_ASOCIADO".to_string()));
    assert_eq!(
        e.m.n("SELECT count(*) FROM envase WHERE cn = '333333' AND tratamiento_id IS NULL"),
        1
    );
}

#[test]
fn asociacion_explicita_valida_que_el_tratamiento_sea_del_paciente_y_este_activo() {
    let e = escenario();
    let otro = pac(&e.m, json!({ "nombre": "Luis" }));
    mal(
        caja(&e.m, id(&otro), json!({ "tratamientoId": id(&e.t) })),
        Some("VALIDACION"),
        Some("otro paciente"),
    );
    mal(
        caja(&e.m, id(&e.p), json!({ "tratamientoId": 999 })),
        Some("VALIDACION"),
        Some("no existe"),
    );
    bien(
        e.m.api()
            .llamar("finalizarTratamiento", json!([id(&e.t), "Fin"])),
    );
    mal(
        caja(&e.m, id(&e.p), json!({ "tratamientoId": id(&e.t) })),
        Some("VALIDACION"),
        Some("finalizado"),
    );
}

#[test]
fn no_se_registran_cajas_de_un_paciente_de_baja_o_inexistente() {
    let e = escenario();
    mal(caja(&e.m, 999, json!({})), Some("NO_ENCONTRADO"), None);
    bien(
        e.m.api()
            .llamar("darDeBajaPaciente", json!([id(&e.p), "baja", "baja"])),
    );
    mal(
        caja(&e.m, id(&e.p), json!({})),
        Some("VALIDACION"),
        Some("baja"),
    );
}

#[test]
fn cerrar_un_envase_motivo_y_estado_validos_una_sola_vez_auditado_y_deja_de_contar_en_la_cobertura()
{
    let e = escenario();
    let r = bien(caja(&e.m, id(&e.p), json!({})));
    let env = r["envaseId"].as_i64().unwrap();
    let c = |est: &str, mot: &str| e.m.api().llamar("cerrarEnvase", json!([env, est, mot]));
    mal(c("retirado", " "), Some("VALIDACION"), Some("motivo"));
    // 'agotado' no es un estado de cierre: lo rechaza el tipo (ARGUMENTOS).
    mal(c("agotado", "x"), Some(COD_ARGUMENTOS), None);
    mal(
        e.m.api()
            .llamar("cerrarEnvase", json!([999, "retirado", "x"])),
        Some("NO_ENCONTRADO"),
        None,
    );
    assert_eq!(
        bien(c("devuelto", "Devuelto al paciente"))["estado"],
        "devuelto"
    );
    assert_eq!(
        e.m.texto("SELECT motivo_cierre FROM envase").as_deref(),
        Some("Devuelto al paciente")
    );
    mal(
        c("retirado", "otra"),
        Some("VALIDACION"),
        Some("ya está cerrado"),
    );
    assert_eq!(
        e.m.n("SELECT count(*) FROM auditoria WHERE entidad = 'envase' AND accion = 'cerrar'"),
        1
    );
    // Cerrada la única caja, el paciente se queda sin cobertura (0 días, como su ficha).
    assert_eq!(
        primero(&e.m, "listarPacientes", json!([]))["coberturaDias"],
        0
    );
}

#[test]
fn listar_envases_solo_en_uso_por_defecto_con_cerrados_todos_con_nombre_del_medicamento() {
    let e = escenario();
    let pid = id(&e.p);
    let a = bien(caja(&e.m, pid, json!({})));
    bien(caja(
        &e.m,
        pid,
        json!({ "lote": "L2", "caducidad": "2027-01-31" }),
    ));
    bien(
        e.m.api()
            .llamar("cerrarEnvase", json!([a["envaseId"], "desechado", "Roto"])),
    );
    let vivos = bien(e.m.api().llamar("listarEnvases", json!([pid])));
    assert_eq!(vivos.as_array().unwrap().len(), 1);
    assert_eq!(vivos[0]["medicamentoNombre"], "Metformina Cinfa 850 mg");
    assert_eq!(
        bien(e.m.api().llamar("listarEnvases", json!([pid, true])))
            .as_array()
            .unwrap()
            .len(),
        2
    );
    mal(
        e.m.api().llamar("listarEnvases", json!([999])),
        Some("NO_ENCONTRADO"),
        None,
    );
}

#[test]
fn fichas_incompletas_solo_las_que_estan_en_uso_y_sin_confirmar() {
    let e = escenario();
    bien(caja(&e.m, id(&e.p), json!({})));
    med(
        &e.m,
        json!({ "cn": "444444", "nombre": "Sin uso", "principiosActivos": "x" }),
    );
    let f: Vec<Value> = bien(e.m.api().llamar("fichasIncompletas", json!([])))
        .as_array()
        .unwrap()
        .iter()
        .map(|x| x["cn"].clone())
        .collect();
    assert_eq!(f, vec![json!("712729")]);
    bien(e.m.api().llamar("guardarMedicamento", json!([{ "cn": "712729", "nombre": "Metformina Cinfa 850 mg", "color": "blanco", "forma": "redondo" }, true])));
    assert_eq!(
        bien(e.m.api().llamar("fichasIncompletas", json!([]))),
        json!([])
    );
}

// ───────────────────────────── Alertas de calidad ─────────────────────────────

fn alerta(m: &Montaje, a: Value) -> ResultadoSpd<Value> {
    m.api().llamar("importarAlertaCalidad", json!([a]))
}

fn preparacion(m: &Montaje, pid: i64, estado: &str, inicio: &str, fin: &str) -> i64 {
    m.bd()
        .run(
            "INSERT INTO preparacion(id_publico,paciente_id,fecha_inicio,fecha_fin,caducidad_spd,validez_dias,estado) VALUES (?,?,?,?,?,14,?)",
            params![super::super::pacientes::uuid_v4().unwrap(), pid, inicio, fin, "2027-01-10", estado],
        )
        .unwrap()
        .ultimo_id
}

#[test]
fn alerta_de_calidad_se_guarda_no_se_duplica_valida_sus_datos_y_no_retira_nada_sola() {
    let e = escenario();
    let r = bien(caja(&e.m, id(&e.p), json!({})));
    let t1 = bien(alerta(
        &e.m,
        json!({ "referencia": "R_21/2026", "cn": "712729.3", "lote": " l1 ", "fecha": "2026-10-30", "descripcion": "Defecto", "url": "https://www.aemps.gob.es/x" }),
    ));
    assert_eq!(e.m.n("SELECT count(*) FROM alerta_calidad"), 1);
    assert_eq!(
        e.m.texto("SELECT cn FROM alerta_calidad").as_deref(),
        Some("712729")
    );
    assert_eq!(t1["envasesARetirar"], json!([r["envaseId"]]));
    assert_eq!(
        e.m.texto("SELECT estado FROM envase").as_deref(),
        Some("en_uso")
    );
    bien(alerta(
        &e.m,
        json!({ "referencia": "R_21/2026", "cn": "712729", "lote": "l1" }),
    ));
    assert_eq!(e.m.n("SELECT count(*) FROM alerta_calidad"), 1);
    mal(
        alerta(&e.m, json!({ "referencia": "", "cn": "712729" })),
        Some("VALIDACION"),
        None,
    );
    mal(
        alerta(&e.m, json!({ "referencia": "R", "cn": "12" })),
        Some("VALIDACION"),
        Some("no es válido"),
    );
    mal(
        alerta(&e.m, json!({ "referencia": "R" })),
        Some("VALIDACION"),
        Some("CN o un lote"),
    );
    mal(
        alerta(
            &e.m,
            json!({ "referencia": "R", "lote": "L", "fecha": "hoy" }),
        ),
        Some("VALIDACION"),
        Some("fecha"),
    );
    mal(
        alerta(
            &e.m,
            json!({ "referencia": "R", "lote": "L", "url": "ftp://x" }),
        ),
        Some("VALIDACION"),
        Some("http"),
    );
    assert_eq!(e.m.n("SELECT count(*) FROM auditoria WHERE entidad = 'alerta_calidad' AND accion = 'importar'"), 1);
}

#[test]
fn trazabilidad_inversa_con_datos_reales_envases_preparaciones_entregas_y_pacientes_a_avisar() {
    let e = escenario();
    let otro = pac(&e.m, json!({ "nombre": "Luis" }));
    trat(&e.m, id(&otro), json!({}));
    let e1 = bien(caja(&e.m, id(&e.p), json!({})))["envaseId"]
        .as_i64()
        .unwrap();
    let e2 = bien(caja(&e.m, id(&otro), json!({ "lote": "L9" })))["envaseId"]
        .as_i64()
        .unwrap();
    let v1 = e.m.n("SELECT id FROM pauta_version");
    let crear = |pid: i64, estado: &str, env: i64| {
        let p = preparacion(&e.m, pid, estado, "2026-11-02", "2026-11-08");
        e.m.bd()
            .run(
                "INSERT INTO preparacion_linea(preparacion_id,tratamiento_id,pauta_version_id,envase_id,fecha,momento_id,unidades) VALUES (?,?,?,?,?,?,1)",
                params![p, id(&e.t), v1, env, "2026-11-03", 1],
            )
            .unwrap();
        p
    };
    let entregada = crear(id(&e.p), "entregado", e1);
    e.m.bd().run("INSERT INTO entrega(preparacion_id,entregado_a,entregado_por,entregado_en) VALUES (?, 'Ana', 1, '2026-11-02T10:00:00Z')", [entregada]).unwrap();
    let borrador = crear(id(&otro), "borrador", e2);
    let tz = bien(alerta(&e.m, json!({ "referencia": "R_9", "cn": "712729" })));
    assert_eq!(tz["envases"].as_array().unwrap().len(), 2);
    let prep = |pid: i64| {
        tz["preparaciones"]
            .as_array()
            .unwrap()
            .iter()
            .find(|x| x["preparacionId"] == pid)
            .unwrap()
            .clone()
    };
    assert_eq!(prep(entregada)["actuacion"], "avisar_paciente_entregado");
    assert_eq!(prep(borrador)["actuacion"], "rehacer_blister_no_entregado");
    assert_eq!(tz["pacientesAAvisar"], json!([id(&e.p)]));
    assert_eq!(tz["envasesARetirar"].as_array().unwrap().len(), 2);
    let ids = |v: &Value| {
        v["envases"]
            .as_array()
            .unwrap()
            .iter()
            .map(|x| x["id"].as_i64().unwrap())
            .collect::<Vec<_>>()
    };
    assert_eq!(
        ids(&bien(alerta(
            &e.m,
            json!({ "referencia": "R_10", "cn": "712729", "lote": "L9" })
        ))),
        vec![e2]
    );
    assert_eq!(
        ids(&bien(alerta(
            &e.m,
            json!({ "referencia": "R_11", "lote": "l1" })
        ))),
        vec![e1]
    );
}

#[test]
fn una_alerta_importada_bloquea_despues_la_entrada_de_ese_lote() {
    let e = escenario();
    bien(alerta(
        &e.m,
        json!({ "referencia": "R_5/2026", "cn": "712729", "lote": "LMALO" }),
    ));
    let r = bien(caja(&e.m, id(&e.p), json!({ "lote": "lmalo" })));
    assert_eq!(r["ok"], false);
    assert!(codigos(&r["bloqueos"]).contains(&"LOTE_CON_ALERTA".to_string()));
}

#[test]
fn import_alerta_calidad_una_caja_aparte_sin_lineas_de_preparacion_avisa_a_su_paciente_el_lote_se_cruza_normalizado(
) {
    let e = escenario();
    let ap = trat(
        &e.m,
        id(&e.p),
        json!({ "principioActivo": "insulina", "emblistable": false, "motivoNoEmblistable": "nevera" }),
    );
    bien(caja(
        &e.m,
        id(&e.p),
        json!({ "lote": "INS-01", "unidades": 3 }),
    ));
    e.m.bd()
        .run(
            "UPDATE envase SET tratamiento_id = ? WHERE lote = ?",
            params![id(&ap), "INS-01"],
        )
        .unwrap();
    let tr = bien(alerta(
        &e.m,
        json!({ "referencia": "R_INS", "lote": "ins 1" }),
    ));
    assert_eq!(tr["pacientesAAvisar"], json!([id(&e.p)]));
    assert_eq!(tr["envasesAparte"].as_array().unwrap().len(), 1);
}

// ───────────────────────────── Panel «Hoy» ─────────────────────────────

fn panel(m: &Montaje) -> Value {
    bien(m.api().llamar("panelHoy", json!([])))
}

fn tarea<'a>(p: &'a Value, tipo: &str) -> &'a Value {
    p["tareas"]
        .as_array()
        .unwrap()
        .iter()
        .find(|x| x["tipo"] == tipo)
        .unwrap_or_else(|| panic!("sin tarea {tipo}: {p}"))
}

fn caja_vieja(m: &Montaje, pid: i64) {
    m.bd()
        .run(
            "INSERT INTO envase(paciente_id,cn,lote,caducidad,origen_lectura,unidades_inicio,unidades_restantes,recibido_por) VALUES (?,'712729','VIEJO','2026-10-20','manual',10,10,1)",
            [pid],
        )
        .unwrap();
}

/// Elige como carpeta de copias una carpeta temporal con una copia (cabecera de SPD) por cada fecha `AAAAMMDD-HHMMSS`.
fn carpeta_de_copias(m: &Montaje, copias: &[&str]) -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    for f in copias {
        let mut b = crate::copias::MAGIA_COPIA.to_vec();
        b.extend_from_slice(&crate::copias::VERSION_COPIA.to_le_bytes());
        b.extend_from_slice(&[0; 16]);
        std::fs::write(dir.path().join(format!("spd-{f}.datos")), b).unwrap();
    }
    m.bd()
        .run(
            "INSERT OR REPLACE INTO ajuste(clave,valor) VALUES ('carpeta_copias', ?)",
            [dir.path().display().to_string()],
        )
        .unwrap();
    dir
}

fn tipos(p: &Value) -> Vec<String> {
    p["tareas"]
        .as_array()
        .unwrap()
        .iter()
        .map(|x| x["tipo"].as_str().unwrap().to_string())
        .collect()
}

#[test]
fn panel_vacio_sin_tareas_y_con_cifras_a_cero() {
    let m = farma();
    let _c = carpeta_de_copias(&m, &["20261102-080000"]);
    let p = panel(&m);
    assert_eq!(p["fecha"], "2026-11-02");
    assert_eq!(p["tareas"], json!([]));
    assert_eq!(
        p["cifras"],
        json!({ "pacientesActivos": 0, "preparacionesPendientes": 0, "cajasQueCaducan": 0, "pacientesSinCobertura": 0, "fichasIncompletas": 0 })
    );
    assert_eq!(p["copias"]["atrasada"], false);
}

#[test]
fn panel_paciente_sin_consentimiento_bloqueo_con_consentimiento_desaparece() {
    let m = farma();
    let a = pac(&m, json!({}));
    let p = panel(&m);
    let t = tarea(&p, "sin_consentimiento");
    assert_eq!(t["gravedad"], "bloqueo");
    assert_eq!(t["pacienteId"], a["id"]);
    assert!(t["texto"].as_str().unwrap().contains("Ana López Ruiz"));
    consentir(&m, id(&a));
    let p = panel(&m);
    assert!(!p["tareas"]
        .as_array()
        .unwrap()
        .iter()
        .any(|x| x["tipo"] == "sin_consentimiento"));
    assert_eq!(p["cifras"]["pacientesActivos"], 1);
}

#[test]
fn panel_cajas_caducadas_bloqueo_que_caducan_en_60_dias_atencion_y_lejanas_nada() {
    let e = escenario();
    bien(caja(
        &e.m,
        id(&e.p),
        json!({ "lote": "LEJOS", "caducidad": "2027-12-31" }),
    ));
    bien(caja(
        &e.m,
        id(&e.p),
        json!({ "lote": "PRONTO", "caducidad": "2026-12-20" }),
    ));
    caja_vieja(&e.m, id(&e.p));
    let p = panel(&e.m);
    let cad = tarea(&p, "caja_caducada");
    let pro = tarea(&p, "caja_caduca");
    assert_eq!(cad["gravedad"], "bloqueo");
    assert!(cad["texto"].as_str().unwrap().contains("VIEJO"));
    assert_eq!(pro["gravedad"], "atencion");
    assert!(pro["texto"].as_str().unwrap().contains("PRONTO"));
    assert!(!p["tareas"].to_string().contains("LEJOS"));
    assert_eq!(p["cifras"]["cajasQueCaducan"], 2);
}

#[test]
fn panel_cobertura_menor_de_7_dias_atencion_y_cuenta_en_las_cifras() {
    let e = escenario();
    bien(caja(&e.m, id(&e.p), json!({ "unidades": 10 })));
    let p = panel(&e.m);
    let t = tarea(&p, "cobertura_baja");
    assert_eq!(t["gravedad"], "atencion");
    assert!(t["texto"].as_str().unwrap().contains("5 días"));
    assert_eq!(p["cifras"]["pacientesSinCobertura"], 1);
}

#[test]
fn panel_preparaciones_en_borrador_preparadas_y_validadas_sin_entregar_las_entregadas_no() {
    let e = escenario();
    for (estado, ini) in [
        ("borrador", "2026-11-03"),
        ("validado", "2026-11-04"),
        ("preparado", "2026-11-05"),
        ("entregado", "2026-11-06"),
        ("anulado", "2026-11-07"),
    ] {
        preparacion(&e.m, id(&e.p), estado, ini, "2026-12-31");
    }
    let p = panel(&e.m);
    let mut tipos: Vec<String> = p["tareas"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|x| x["tipo"].as_str())
        .filter(|t| t.starts_with("preparacion"))
        .map(str::to_string)
        .collect();
    tipos.sort();
    assert_eq!(
        tipos,
        vec![
            "preparacion_borrador",
            "preparacion_preparada",
            "preparacion_validada"
        ]
    );
    assert_eq!(p["cifras"]["preparacionesPendientes"], 3);
}

// Agenda (hoy es 02/11/2026).

fn fila<'a>(p: &'a Value, pid: i64) -> Option<&'a Value> {
    p["agenda"]
        .as_array()
        .unwrap()
        .iter()
        .find(|f| f["pacienteId"] == pid)
}

#[test]
fn agenda_quien_nunca_ha_tenido_blister_sale_como_primero() {
    let e = escenario();
    let p = panel(&e.m);
    let f = fila(&p, id(&e.p)).unwrap();
    assert_eq!(f["situacion"], "primero");
    assert_eq!(f["paciente"], "Ana López Ruiz");
    assert_eq!(f["desdeSugerido"], Value::Null);
    assert_eq!(f["faltaConsentimiento"], false);
}

#[test]
fn agenda_el_siguiente_empieza_al_acabar_el_ultimo_y_los_anulados_no_cuentan() {
    let e = escenario();
    let pid = id(&e.p);
    preparacion(&e.m, pid, "entregado", "2026-10-26", "2026-11-04");
    preparacion(&e.m, pid, "anulado", "2026-11-05", "2026-12-31");
    let p = panel(&e.m);
    let f = fila(&p, pid).unwrap();
    assert_eq!(f["situacion"], "pronto");
    assert_eq!(f["ultimoFin"], "2026-11-04");
    assert_eq!(f["desdeSugerido"], "2026-11-05");
    assert_eq!(f["sinEntregar"], false);
    // Lo mismo que se propone al preparar.
    let s = bien(e.m.api().llamar("sugerirInicio", json!([pid])));
    assert_eq!(s["desdeSugerido"], "2026-11-05");
    assert_eq!(s["ultimoFin"], "2026-11-04");
}

#[test]
fn agenda_un_blister_hecho_sin_entregar_cuenta_para_la_fecha_pero_se_dice() {
    let e = escenario();
    let pid = id(&e.p);
    preparacion(&e.m, pid, "entregado", "2026-10-26", "2026-11-01");
    preparacion(&e.m, pid, "validado", "2026-11-02", "2026-11-08");
    let p = panel(&e.m);
    let f = fila(&p, pid).unwrap();
    assert_eq!(f["ultimoFin"], "2026-11-08");
    assert_eq!(f["sinEntregar"], true);
}

#[test]
fn agenda_si_se_acabo_lo_dice_y_propone_hoy() {
    let e = escenario();
    preparacion(&e.m, id(&e.p), "entregado", "2026-10-19", "2026-10-25");
    let p = panel(&e.m);
    let f = fila(&p, id(&e.p)).unwrap();
    assert_eq!(f["situacion"], "acabado");
    assert_eq!(f["desdeSugerido"], "2026-11-02");
}

#[test]
fn agenda_solo_pacientes_en_servicio_con_algo_que_emblistar_y_dice_si_falta_el_consentimiento() {
    let e = escenario();
    // Sin tratamiento: no hay nada que prepararle.
    let sin = pac(&e.m, json!({ "nombre": "Blas", "dniNie": "" }));
    let p = panel(&e.m);
    assert!(fila(&p, id(&sin)).is_none());
    e.m.bd()
        .run(
            "UPDATE documento_firmado SET revocado_en = '2026-11-01'",
            [],
        )
        .unwrap();
    assert_eq!(
        fila(&panel(&e.m), id(&e.p)).unwrap()["faltaConsentimiento"],
        true
    );
    // Pausado: no sale.
    e.m.bd()
        .run(
            "UPDATE paciente SET estado = 'pausado' WHERE id = ?",
            [id(&e.p)],
        )
        .unwrap();
    assert!(fila(&panel(&e.m), id(&e.p)).is_none());
}

#[test]
fn sugerir_inicio_de_un_paciente_que_no_existe_es_un_error() {
    let m = farma();
    assert!(m.api().llamar("sugerirInicio", json!([999])).is_err());
}

#[test]
fn panel_ficha_de_medicamento_en_uso_sin_confirmar_y_revision_vencida() {
    let e = escenario();
    e.m.bd()
        .run(
            "UPDATE paciente SET proxima_revision = '2026-10-01' WHERE id = ?",
            [id(&e.p)],
        )
        .unwrap();
    bien(caja(&e.m, id(&e.p), json!({})));
    let p = panel(&e.m);
    assert!(tarea(&p, "ficha_incompleta")["texto"]
        .as_str()
        .unwrap()
        .contains("Metformina"));
    assert_eq!(p["cifras"]["fichasIncompletas"], 1);
    let r = tarea(&p, "revision_vencida");
    assert_eq!(r["gravedad"], "info");
    assert_eq!(r["pacienteId"], e.p["id"]);
    assert!(r["texto"].as_str().unwrap().contains("01/10/2026"));
}

#[test]
fn panel_copia_atrasada_solo_si_la_ultima_copia_de_la_carpeta_es_de_hace_mas_de_30_dias() {
    let m = farma();
    // Un `ultima_copia` en los ajustes (lo que leía el TS y nadie escribía) no cuenta: mandan los ficheros.
    m.bd()
        .run(
            "INSERT INTO ajuste(clave,valor) VALUES ('ultima_copia','2026-11-01T08:00:00Z')",
            [],
        )
        .unwrap();
    let c = carpeta_de_copias(&m, &["20261003-080000"]);
    let p = panel(&m);
    assert_eq!(p["copias"]["atrasada"], false);
    assert_eq!(p["copias"]["total"], 1);
    assert_eq!(p["tareas"].as_array().unwrap().len(), 0);
    std::fs::remove_file(c.path().join("spd-20261003-080000.datos")).unwrap();
    let _c = carpeta_de_copias(&m, &["20261002-080000"]);
    let p = panel(&m);
    assert_eq!(p["copias"]["atrasada"], true);
    assert_eq!(tipos(&p), ["copia_atrasada"]);
    assert_eq!(p["tareas"][0]["gravedad"], "atencion");
    assert!(p["tareas"][0]["texto"]
        .as_str()
        .unwrap()
        .contains("02/10/2026"));
}

#[test]
fn panel_sin_carpeta_de_copias_es_un_bloqueo_que_lleva_a_elegirla() {
    let m = farma();
    let p = panel(&m);
    assert_eq!(tipos(&p), ["sin_carpeta_copias"]);
    let t = &p["tareas"][0];
    assert_eq!(t["gravedad"], "bloqueo");
    assert_eq!(t["accion"], "elegirCarpetaCopias");
    assert!(t.get("pacienteId").is_none());
    assert_eq!(
        t["texto"],
        "No se está haciendo ninguna copia de seguridad: elige una carpeta de copias (mejor un disco externo o un USB) en Ajustes → Copias de seguridad."
    );
    assert_eq!(p["copias"]["carpeta"], Value::Null);
    assert_eq!(p["copias"]["atrasada"], true);
    // Una carpeta vacía o en blanco en los ajustes es lo mismo que no tenerla.
    m.bd()
        .run(
            "INSERT INTO ajuste(clave,valor) VALUES ('carpeta_copias','  ')",
            [],
        )
        .unwrap();
    assert_eq!(tipos(&panel(&m)), ["sin_carpeta_copias"]);
}

#[test]
fn panel_sin_carpeta_de_copias_va_antes_que_los_demas_bloqueos() {
    let m = farma();
    pac(&m, json!({}));
    let p = panel(&m);
    assert_eq!(tipos(&p), ["sin_carpeta_copias", "sin_consentimiento"]);
}

#[test]
fn panel_con_carpeta_y_sin_ninguna_copia_avisa() {
    let m = farma();
    let c = carpeta_de_copias(&m, &[]);
    // Un fichero con nombre de copia pero sin la cabecera de SPD no cuenta como copia.
    std::fs::write(
        c.path().join("spd-20261102-080000.datos"),
        b"no es una copia",
    )
    .unwrap();
    let p = panel(&m);
    assert_eq!(tipos(&p), ["sin_copias"]);
    let t = &p["tareas"][0];
    assert_eq!(t["gravedad"], "atencion");
    assert_eq!(t["accion"], "crearCopia");
    assert_eq!(
        t["texto"],
        "Todavía no se ha hecho ninguna copia de seguridad."
    );
    assert_eq!(p["copias"]["total"], 0);
    // Una carpeta que no existe (un USB desconectado) tampoco tiene copias: el aviso sigue.
    m.bd()
        .run(
            "UPDATE ajuste SET valor = ? WHERE clave = 'carpeta_copias'",
            [c.path().join("no-existe").display().to_string()],
        )
        .unwrap();
    assert_eq!(tipos(&panel(&m)), ["sin_copias"]);
}

#[test]
fn panel_con_carpeta_y_copia_reciente_no_dice_nada_de_copias() {
    let m = farma();
    let _c = carpeta_de_copias(&m, &["20261101-200000"]);
    let p = panel(&m);
    assert_eq!(p["tareas"], json!([]));
    assert_eq!(p["copias"]["atrasada"], false);
    assert_eq!(p["copias"]["ultima"], "2026-11-01T20:00:00.000Z");
}

#[test]
fn panel_alerta_de_calidad_que_afecta_a_cajas_en_custodia_bloqueo_con_paciente() {
    let e = escenario();
    bien(caja(&e.m, id(&e.p), json!({ "lote": "LMALO" })));
    bien(alerta(
        &e.m,
        json!({ "referencia": "R_77/2026", "cn": "712729", "lote": "LMALO" }),
    ));
    let p = panel(&e.m);
    let t = tarea(&p, "alerta_calidad");
    assert_eq!(t["gravedad"], "bloqueo");
    assert_eq!(t["pacienteId"], e.p["id"]);
    assert!(t["texto"].as_str().unwrap().contains("R_77/2026"));
}

#[test]
fn panel_ordenado_por_gravedad_bloqueo_atencion_info() {
    let e = escenario();
    e.m.bd()
        .run(
            "UPDATE paciente SET proxima_revision = '2026-10-01' WHERE id = ?",
            [id(&e.p)],
        )
        .unwrap();
    bien(caja(
        &e.m,
        id(&e.p),
        json!({ "unidades": 4, "lote": "PRONTO", "caducidad": "2026-12-01" }),
    ));
    caja_vieja(&e.m, id(&e.p));
    pac(&e.m, json!({ "nombre": "Luis" }));
    let rango = |g: &str| match g {
        "bloqueo" => 0,
        "atencion" => 1,
        _ => 2,
    };
    let g: Vec<String> = panel(&e.m)["tareas"]
        .as_array()
        .unwrap()
        .iter()
        .map(|x| x["gravedad"].as_str().unwrap().to_string())
        .collect();
    assert!(g.len() >= 5);
    let mut ord = g.clone();
    ord.sort_by_key(|x| rango(x));
    assert_eq!(g, ord);
    assert!(["bloqueo", "atencion", "info"]
        .iter()
        .all(|x| g.iter().any(|y| y == x)));
}

#[test]
fn asignar_una_caja_a_un_tratamiento_que_no_corresponde_bloquea_tratamiento_no_coincide() {
    let e = escenario();
    med(
        &e.m,
        json!({ "cn": "555555", "nombre": "Enalapril 10 mg", "principiosActivos": "enalapril" }),
    );
    let t2 = trat(&e.m, id(&e.p), json!({ "principioActivo": "enalapril" }));
    let c = bien(caja(&e.m, id(&e.p), json!({ "tratamientoId": id(&t2) })));
    assert_eq!(c["ok"], false);
    assert!(codigos(&c["bloqueos"]).contains(&"TRATAMIENTO_NO_COINCIDE".to_string()));
    let r = bien(e.m.api().llamar("comprobarEntradaEnvase", json!([{ "pacienteId": id(&e.p), "cn": "712729", "lote": "L", "caducidad": "2027-12-31", "unidades": 5, "tratamientoId": id(&t2) }])));
    assert!(codigos(&r["bloqueos"]).contains(&"TRATAMIENTO_NO_COINCIDE".to_string()));
    assert_eq!(e.m.n("SELECT count(*) FROM envase"), 0);
    assert_eq!(
        bien(caja(
            &e.m,
            id(&e.p),
            json!({ "cn": "555555", "tratamientoId": id(&t2) })
        ))["ok"],
        true
    );
}

#[test]
fn envase_dto_caducada_y_caduca_pronto_segun_la_fecha_de_hoy() {
    let e = escenario();
    bien(caja(&e.m, id(&e.p), json!({ "lote": "LEJOS" })));
    bien(caja(
        &e.m,
        id(&e.p),
        json!({ "lote": "PRONTO", "caducidad": "2026-12-20" }),
    ));
    caja_vieja(&e.m, id(&e.p));
    let l = bien(e.m.api().llamar("listarEnvases", json!([id(&e.p)])));
    let f = |lote: &str| {
        let x = l
            .as_array()
            .unwrap()
            .iter()
            .find(|x| x["lote"] == lote)
            .unwrap();
        json!([x["caducada"], x["caducaPronto"]])
    };
    assert_eq!(f("LEJOS"), json!([false, false]));
    assert_eq!(f("PRONTO"), json!([false, true]));
    assert_eq!(f("VIEJO"), json!([true, false]));
}
