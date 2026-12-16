//! Traducción de `tests/clinica-base.test.ts` (sesión, seguridad, pacientes, centros, contactos, salud, medicamentos).

use rusqlite::params;
use serde_json::{json, Value};

use super::*;

pub fn crear_paciente(m: &Montaje, extra: Value) -> Value {
    let mut base = json!({ "nombre": "Ana", "apellido1": "López", "apellido2": "Ruiz", "necesitaBraille": false, "letraGrande": false });
    for (k, v) in extra.as_object().cloned().unwrap_or_default() {
        base[k] = v;
    }
    bien(m.api().llamar("guardarPaciente", json!([base])))
}

/// Datos mínimos de paciente con `extra` encima.
pub fn datos(extra: Value) -> Value {
    let mut base = json!({ "nombre": "Ana", "apellido1": "López", "necesitaBraille": false, "letraGrande": false });
    for (k, v) in extra.as_object().cloned().unwrap_or_default() {
        base[k] = v;
    }
    base
}

pub fn id(v: &Value) -> i64 {
    v["id"].as_i64().expect("id")
}

pub fn consentir(m: &Montaje, pid: i64) -> i64 {
    let bd = m.bd();
    let pl: i64 = match bd.query_row(
        "SELECT id FROM plantilla_documento WHERE codigo = 'consentimiento_spd'",
        [],
        |r| r.get(0),
    ) {
        Ok(id) => id,
        Err(_) => bd
            .run("INSERT INTO plantilla_documento(codigo,version,titulo,cuerpo) VALUES ('consentimiento_spd',1,'Consentimiento SPD','texto')", [])
            .unwrap()
            .ultimo_id,
    };
    bd.run(
        "INSERT INTO documento_firmado(id_publico,paciente_id,plantilla_id,firmante,firmante_calidad,firmado_en,texto_impreso,hash_texto,registrado_por) VALUES (?,?,?,?,?,?,?,?,?)",
        params![super::super::pacientes::uuid_v4().unwrap(), pid, pl, "Ana", "paciente", "2026-10-01T10:00:00Z", "texto", "hash", 1],
    )
    .unwrap()
    .ultimo_id
}

// ───────────────────────────── Sesión y permisos ─────────────────────────────

#[test]
fn si_el_programa_esta_bloqueado_la_base_lanza_el_fallo_es_legible_y_no_se_propaga_la_excepcion() {
    let m = farma();
    let bloqueada = Envoltura { base: &m.t, bloqueada: true, auditoria_rota: false };
    let api = Api { ctx: &bloqueada, listado: &m.listado };
    let e = api.llamar("listarCentros", json!([])).unwrap_err();
    assert_eq!(e.codigo, "BLOQUEADO");
}

#[test]
fn una_escritura_es_atomica_si_la_auditoria_falla_no_queda_nada_guardado_transaccion() {
    let m = farma();
    let rota = Envoltura { base: &m.t, bloqueada: false, auditoria_rota: true };
    let api = Api { ctx: &rota, listado: &m.listado };
    assert!(api.llamar("guardarPaciente", json!([datos(json!({}))])).is_err());
    assert_eq!(m.n("SELECT count(*) FROM paciente"), 0);
    assert!(api.llamar("guardarCentro", json!([{ "nombre": "Residencia" }])).is_err());
    assert_eq!(m.n("SELECT count(*) FROM centro"), 0);
}

#[test]
fn persistir_se_pide_tras_cada_escritura_correcta_y_no_tras_un_fallo() {
    let m = farma();
    let antes = m.t.persistencias();
    crear_paciente(&m, json!({}));
    assert!(m.t.persistencias() > antes);
    let p2 = m.t.persistencias();
    mal(m.api().llamar("guardarPaciente", json!([datos(json!({ "nombre": "", "apellido1": "X" }))])), None, None);
    assert_eq!(m.t.persistencias(), p2);
}

// ───────────────────────────── Pacientes ─────────────────────────────

#[test]
fn crear_paciente_uuid_publico_alta_de_hoy_estado_activo_y_revision_semestral_por_defecto() {
    let m = farma();
    let p = crear_paciente(&m, json!({ "dniNie": " 12.345.678-z ", "sexo": "M", "fechaNacimiento": "1940-05-17" }));
    let u = p["idPublico"].as_str().unwrap();
    let b = u.as_bytes();
    assert_eq!(u.len(), 36);
    assert!(u.chars().all(|c| c == '-' || c.is_ascii_digit() || ('a'..='f').contains(&c)), "{u}");
    assert_eq!((b[8], b[13], b[14], b[18], b[23]), (b'-', b'-', b'4', b'-', b'-'));
    assert!(matches!(b[19], b'8' | b'9' | b'a' | b'b'));
    assert_eq!(p["altaEn"], "2026-11-02");
    assert_eq!(p["estado"], "activo");
    assert_eq!(p["proximaRevision"], "2027-05-02");
    assert_eq!(p["dniNie"], "12345678Z");
    assert_eq!(m.n("SELECT count(*) FROM auditoria WHERE entidad = 'paciente'"), 1);
    assert_eq!(m.texto("SELECT accion FROM auditoria WHERE entidad = 'paciente'").as_deref(), Some("crear"));
}

#[test]
fn nombre_y_primer_apellido_son_obligatorios() {
    let m = farma();
    mal(m.api().llamar("guardarPaciente", json!([datos(json!({ "nombre": "  " }))])), Some("VALIDACION"), Some("nombre"));
    mal(m.api().llamar("guardarPaciente", json!([datos(json!({ "apellido1": "" }))])), Some("VALIDACION"), Some("primer apellido"));
    assert_eq!(m.n("SELECT count(*) FROM paciente"), 0);
}

#[test]
fn el_dni_nie_solo_se_normaliza_la_letra_de_control_no_se_valida() {
    let m = farma();
    assert_eq!(crear_paciente(&m, json!({ "dniNie": "00000000-a" }))["dniNie"], "00000000A");
    assert_eq!(crear_paciente(&m, json!({ "nombre": "Luis", "dniNie": "x-1234567-l" }))["dniNie"], "X1234567L");
}

#[test]
fn no_se_permite_repetir_un_dni_nie_ni_al_editar_pero_si_editar_al_mismo_paciente() {
    let m = farma();
    let a = crear_paciente(&m, json!({ "dniNie": "11111111H" }));
    mal(m.api().llamar("guardarPaciente", json!([datos(json!({ "nombre": "Otra", "apellido1": "X", "dniNie": "11111111h" }))])), Some("VALIDACION"), Some("Ya existe"));
    let b = crear_paciente(&m, json!({ "nombre": "Luis", "dniNie": "22222222J" }));
    mal(m.api().llamar("guardarPaciente", json!([datos(json!({ "id": id(&b), "nombre": "Luis", "dniNie": "11111111H" }))])), Some("VALIDACION"), Some("otro paciente"));
    let a2 = bien(m.api().llamar("guardarPaciente", json!([datos(json!({ "id": id(&a), "dniNie": "11111111H", "telefono": "600" }))])));
    assert_eq!(a2["telefono"], "600");
}

#[test]
fn validaciones_fecha_de_nacimiento_sexo_correo_centro_y_revision() {
    let m = farma();
    let g = |e: Value| m.api().llamar("guardarPaciente", json!([datos(e)]));
    mal(g(json!({ "fechaNacimiento": "2027-01-01" })), Some("VALIDACION"), Some("futura"));
    mal(g(json!({ "fechaNacimiento": "1940-02-31" })), Some("VALIDACION"), Some("no es válida"));
    // En Rust el sexo es un enum: un valor fuera de la lista no llega al servicio (ARGUMENTOS, no VALIDACION).
    mal(g(json!({ "sexo": "Z" })), Some(COD_ARGUMENTOS), None);
    mal(g(json!({ "email": "sin-arroba" })), Some("VALIDACION"), Some("correo"));
    mal(g(json!({ "centroId": 999 })), Some("VALIDACION"), Some("centro"));
    mal(g(json!({ "proximaRevision": "mañana" })), Some("VALIDACION"), Some("revisión"));
}

#[test]
fn editar_un_paciente_audita_antes_y_despues_un_id_inexistente_falla() {
    let m = farma();
    let p = crear_paciente(&m, json!({}));
    bien(m.api().llamar("guardarPaciente", json!([datos(json!({ "id": id(&p), "nombre": "Ana María", "necesitaBraille": true, "letraGrande": true }))])));
    let antes: Value = serde_json::from_str(&m.texto("SELECT antes FROM auditoria WHERE accion = 'modificar' AND entidad = 'paciente'").unwrap()).unwrap();
    let despues: Value = serde_json::from_str(&m.texto("SELECT despues FROM auditoria WHERE accion = 'modificar' AND entidad = 'paciente'").unwrap()).unwrap();
    assert_eq!(antes["nombre"], "Ana");
    assert_eq!(despues["nombre"], "Ana María");
    assert_eq!(despues["necesitaBraille"], true);
    mal(m.api().llamar("guardarPaciente", json!([datos(json!({ "id": 777, "nombre": "X", "apellido1": "Y" }))])), Some("NO_ENCONTRADO"), None);
}

#[test]
fn abrir_la_ficha_obtener_paciente_audita_ver_un_id_inexistente_no_deja_rastro() {
    let m = farma();
    let p = crear_paciente(&m, json!({}));
    let antes = m.n("SELECT count(*) FROM auditoria WHERE accion = 'ver'");
    let dto = bien(m.api().llamar("obtenerPaciente", json!([id(&p)])));
    assert_eq!(dto["id"], p["id"]);
    assert_eq!(m.texto("SELECT entidad FROM auditoria WHERE accion = 'ver' ORDER BY id DESC").as_deref(), Some("paciente"));
    assert_eq!(m.texto("SELECT entidad_id FROM auditoria WHERE accion = 'ver' ORDER BY id DESC"), Some(id(&p).to_string()));
    assert_eq!(m.n("SELECT count(*) FROM auditoria WHERE accion = 'ver'"), antes + 1);
    mal(m.api().llamar("obtenerPaciente", json!([999])), Some("NO_ENCONTRADO"), None);
    assert_eq!(m.n("SELECT count(*) FROM auditoria WHERE accion = 'ver'"), antes + 1);
}

#[test]
fn baja_guarda_estado_motivo_y_fecha_no_borra_nada_el_motivo_es_obligatorio() {
    let m = farma();
    let p = crear_paciente(&m, json!({}));
    bien(m.api().llamar("guardarSalud", json!([{ "pacienteId": id(&p), "tipo": "alergia", "descripcion": "Penicilina", "vigente": true }])));
    mal(m.api().llamar("darDeBajaPaciente", json!([id(&p), "  ", "baja"])), Some("VALIDACION"), Some("motivo"));
    let b = bien(m.api().llamar("darDeBajaPaciente", json!([id(&p), "Ingreso en residencia", "baja"])));
    assert_eq!(b["estado"], "baja");
    assert_eq!(b["motivoEstado"], "Ingreso en residencia");
    assert_eq!(b["bajaEn"], "2026-11-02");
    assert_eq!(m.n("SELECT count(*) FROM paciente"), 1);
    assert_eq!(m.n("SELECT count(*) FROM salud_dato"), 1);
    mal(m.api().llamar("darDeBajaPaciente", json!([id(&p), "otra vez", "baja"])), Some("VALIDACION"), Some("ya está"));
    // 'activo' no es un estado de baja: en Rust lo rechaza el tipo (ARGUMENTOS).
    mal(m.api().llamar("darDeBajaPaciente", json!([id(&p), "x", "activo"])), Some(COD_ARGUMENTOS), None);
    assert_eq!(m.n("SELECT count(*) FROM auditoria WHERE accion = 'baja' AND motivo = 'Ingreso en residencia'"), 1);
}

#[test]
fn pausado_no_pone_fecha_de_baja_reactivar_devuelve_al_servicio_y_queda_auditado() {
    let m = farma();
    let p = crear_paciente(&m, json!({}));
    let pa = bien(m.api().llamar("darDeBajaPaciente", json!([id(&p), "Vacaciones", "pausado"])));
    assert_eq!(pa["estado"], "pausado");
    assert_eq!(pa["bajaEn"], Value::Null);
    bien(m.api().llamar("darDeBajaPaciente", json!([id(&p), "Fin del servicio", "baja"])));
    let re = bien(m.api().llamar("guardarPaciente", json!([datos(json!({ "id": id(&p), "estado": "activo" }))])));
    assert_eq!(re["estado"], "activo");
    assert_eq!(re["bajaEn"], Value::Null);
    assert_eq!(m.n("SELECT count(*) FROM auditoria WHERE accion = 'reactivar'"), 1);
}

#[test]
fn inyeccion_sql_el_texto_del_usuario_se_guarda_literal_y_nunca_se_ejecuta() {
    let m = farma();
    let veneno = "Robert'); DROP TABLE paciente;-- ";
    let p = crear_paciente(&m, json!({ "nombre": veneno, "notas": "' OR 1=1 --" }));
    assert_eq!(p["nombre"], veneno.trim());
    assert_eq!(p["notas"], "' OR 1=1 --");
    crear_paciente(&m, json!({ "nombre": "Luis", "apellido1": "Pérez" }));
    assert_eq!(bien(m.api().llamar("listarPacientes", json!([{ "texto": "' OR 1=1 --" }]))).as_array().unwrap().len(), 0);
    assert_eq!(bien(m.api().llamar("listarPacientes", json!([{ "texto": "x'; DELETE FROM paciente; --" }]))).as_array().unwrap().len(), 0);
    assert_eq!(m.n("SELECT count(*) FROM paciente"), 2);
    let c = bien(m.api().llamar("guardarCentro", json!([{ "nombre": "Centro'); DROP TABLE centro;--" }])));
    assert!(c["nombre"].as_str().unwrap().contains("DROP TABLE"));
    assert_eq!(bien(m.api().llamar("listarCentros", json!([]))).as_array().unwrap().len(), 1);
}

fn lista(m: &Montaje, filtro: Value) -> Vec<Value> {
    bien(m.api().llamar("listarPacientes", json!([filtro]))).as_array().unwrap().clone()
}

#[test]
fn lista_resumen_con_alergias_vigentes_consentimiento_spd_vigente_y_nombre_completo() {
    let m = farma();
    let a = crear_paciente(&m, json!({}));
    let b = crear_paciente(&m, json!({ "nombre": "Luis", "apellido1": "Pérez", "apellido2": null }));
    for (tipo, d, v) in [("alergia", "Penicilina", true), ("alergia", "Látex", false), ("diagnostico", "Diabetes", true)] {
        bien(m.api().llamar("guardarSalud", json!([{ "pacienteId": id(&a), "tipo": tipo, "descripcion": d, "vigente": v }])));
    }
    consentir(&m, id(&a));
    let l = lista(&m, Value::Null);
    let ra = l.iter().find(|x| x["id"] == a["id"]).unwrap();
    let rb = l.iter().find(|x| x["id"] == b["id"]).unwrap();
    assert_eq!(ra["alergias"], json!(["Penicilina"]));
    assert_eq!(ra["consentimientoSpd"], true);
    assert_eq!(rb["consentimientoSpd"], false);
    assert_eq!(rb["alergias"], json!([]));
    assert_eq!(ra["nombreCompleto"], "Ana López Ruiz");
    assert_eq!(rb["nombreCompleto"], "Luis Pérez");
    assert_eq!(ra["coberturaDias"], Value::Null);
}

#[test]
fn el_consentimiento_revocado_o_de_otra_plantilla_no_cuenta() {
    let m = farma();
    let a = crear_paciente(&m, json!({}));
    let doc = consentir(&m, id(&a));
    assert_eq!(lista(&m, Value::Null)[0]["consentimientoSpd"], true);
    m.bd().run("UPDATE documento_firmado SET revocado_en = '2026-10-20T10:00:00Z' WHERE id = ?", [doc]).unwrap();
    assert_eq!(lista(&m, Value::Null)[0]["consentimientoSpd"], false);
    let pl = m.bd().run("INSERT INTO plantilla_documento(codigo,version,titulo,cuerpo) VALUES ('info_rgpd',1,'RGPD','x')", []).unwrap().ultimo_id;
    m.bd()
        .run(
            "INSERT INTO documento_firmado(id_publico,paciente_id,plantilla_id,firmante,firmante_calidad,firmado_en,texto_impreso,hash_texto,registrado_por) VALUES (?,?,?,?,?,?,?,?,?)",
            params!["otro-uuid", id(&a), pl, "Ana", "paciente", "2026-10-01T10:00:00Z", "t", "h", 1],
        )
        .unwrap();
    assert_eq!(lista(&m, Value::Null)[0]["consentimientoSpd"], false);
}

#[test]
fn busqueda_sin_tildes_ni_mayusculas_por_nombre_apellidos_dni_y_cip() {
    let m = farma();
    crear_paciente(&m, json!({ "nombre": "José Ángel", "apellido1": "Muñoz", "apellido2": "Gómez", "dniNie": "33333333P", "cipAutonomico": "ABCD1234567890" }));
    crear_paciente(&m, json!({ "nombre": "Marta", "apellido1": "Sanz", "dniNie": "44444444A" }));
    let q = |t: &str| -> Vec<String> {
        lista(&m, json!({ "texto": t })).iter().map(|x| x["nombreCompleto"].as_str().unwrap().to_string()).collect()
    };
    let jose = vec!["José Ángel Muñoz Gómez".to_string()];
    assert_eq!(q("jose angel"), jose);
    assert_eq!(q("MUNOZ"), jose);
    assert_eq!(q("gomez munoz"), jose);
    assert_eq!(q("33.333.333-p"), jose);
    assert_eq!(q("abcd1234"), jose);
    assert_eq!(q("sanz"), vec!["Marta Sanz Ruiz".to_string()]);
    assert!(q("inexistente").is_empty());
    assert_eq!(q("").len(), 2);
}

#[test]
fn filtros_de_la_lista_por_defecto_solo_en_servicio_todos_estado_y_centro() {
    let m = farma();
    let c = bien(m.api().llamar("guardarCentro", json!([{ "nombre": "Residencia Sol" }])));
    let a = crear_paciente(&m, json!({ "nombre": "Ana", "centroId": id(&c), "habitacion": "12" }));
    let b = crear_paciente(&m, json!({ "nombre": "Bea", "apellido1": "Zapata" }));
    let d = crear_paciente(&m, json!({ "nombre": "Dani", "apellido1": "Yuste" }));
    bien(m.api().llamar("darDeBajaPaciente", json!([id(&b), "Fallece", "fallecido"])));
    bien(m.api().llamar("darDeBajaPaciente", json!([id(&d), "Pausa", "pausado"])));
    let mut ids: Vec<i64> = lista(&m, Value::Null).iter().map(id).collect();
    ids.sort();
    let mut esperado = vec![id(&a), id(&d)];
    esperado.sort();
    assert_eq!(ids, esperado);
    assert_eq!(lista(&m, json!({ "estado": "todos" })).len(), 3);
    assert_eq!(lista(&m, json!({ "estado": "fallecido" })).iter().map(id).collect::<Vec<_>>(), vec![id(&b)]);
    let por_centro: Vec<Value> = lista(&m, json!({ "centroId": id(&c) }))
        .iter()
        .map(|x| json!([x["id"], x["centro"], x["habitacion"]]))
        .collect();
    assert_eq!(por_centro, vec![json!([id(&a), "Residencia Sol", "12"])]);
    // Estado fuera de la lista: lo rechaza el tipo (ARGUMENTOS).
    mal(m.api().llamar("listarPacientes", json!([{ "estado": "otro" }])), Some(COD_ARGUMENTOS), None);
}

#[test]
fn la_lista_sale_ordenada_por_apellidos_y_nombre() {
    let m = farma();
    for (n, a) in [("Zoe", "Alonso"), ("Ana", "Alonso"), ("Luis", "Bravo")] {
        crear_paciente(&m, json!({ "nombre": n, "apellido1": a, "apellido2": null }));
    }
    let nombres: Vec<Value> = lista(&m, Value::Null).iter().map(|x| x["nombreCompleto"].clone()).collect();
    assert_eq!(nombres, vec![json!("Ana Alonso"), json!("Zoe Alonso"), json!("Luis Bravo")]);
}

// ───────────────────────────── Centros ─────────────────────────────

#[test]
fn centros_crear_modificar_listar_ordenado_y_validar_el_nombre() {
    let m = farma();
    mal(m.api().llamar("guardarCentro", json!([{ "nombre": " " }])), Some("VALIDACION"), None);
    let b = bien(m.api().llamar("guardarCentro", json!([{ "nombre": "Beta", "telefono": "911" }])));
    bien(m.api().llamar("guardarCentro", json!([{ "nombre": "Alfa" }])));
    let b2 = bien(m.api().llamar("guardarCentro", json!([{ "id": id(&b), "nombre": "Beta II", "telefono": "922", "contacto": "Marta" }])));
    assert_eq!(b2["nombre"], "Beta II");
    let nombres: Vec<Value> = bien(m.api().llamar("listarCentros", json!([]))).as_array().unwrap().iter().map(|c| c["nombre"].clone()).collect();
    assert_eq!(nombres, vec![json!("Alfa"), json!("Beta II")]);
    mal(m.api().llamar("guardarCentro", json!([{ "id": 99, "nombre": "X" }])), Some("NO_ENCONTRADO"), None);
    assert_eq!(m.n("SELECT count(*) FROM auditoria WHERE entidad = 'centro'"), 3);
}
