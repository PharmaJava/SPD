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
    let bloqueada = Envoltura {
        base: &m.t,
        bloqueada: true,
        auditoria_rota: false,
    };
    let api = Api {
        ctx: &bloqueada,
        listado: &m.listado,
    };
    let e = api.llamar("listarCentros", json!([])).unwrap_err();
    assert_eq!(e.codigo, "BLOQUEADO");
}

#[test]
fn una_escritura_es_atomica_si_la_auditoria_falla_no_queda_nada_guardado_transaccion() {
    let m = farma();
    let rota = Envoltura {
        base: &m.t,
        bloqueada: false,
        auditoria_rota: true,
    };
    let api = Api {
        ctx: &rota,
        listado: &m.listado,
    };
    assert!(api
        .llamar("guardarPaciente", json!([datos(json!({}))]))
        .is_err());
    assert_eq!(m.n("SELECT count(*) FROM paciente"), 0);
    assert!(api
        .llamar("guardarCentro", json!([{ "nombre": "Residencia" }]))
        .is_err());
    assert_eq!(m.n("SELECT count(*) FROM centro"), 0);
}

#[test]
fn persistir_se_pide_tras_cada_escritura_correcta_y_no_tras_un_fallo() {
    let m = farma();
    let antes = m.t.persistencias();
    crear_paciente(&m, json!({}));
    assert!(m.t.persistencias() > antes);
    let p2 = m.t.persistencias();
    mal(
        m.api().llamar(
            "guardarPaciente",
            json!([datos(json!({ "nombre": "", "apellido1": "X" }))]),
        ),
        None,
        None,
    );
    assert_eq!(m.t.persistencias(), p2);
}

// ───────────────────────────── Pacientes ─────────────────────────────

#[test]
fn crear_paciente_uuid_publico_alta_de_hoy_estado_activo_y_revision_semestral_por_defecto() {
    let m = farma();
    let p = crear_paciente(
        &m,
        json!({ "dniNie": " 12.345.678-z ", "sexo": "M", "fechaNacimiento": "1940-05-17" }),
    );
    let u = p["idPublico"].as_str().unwrap();
    let b = u.as_bytes();
    assert_eq!(u.len(), 36);
    assert!(
        u.chars()
            .all(|c| c == '-' || c.is_ascii_digit() || ('a'..='f').contains(&c)),
        "{u}"
    );
    assert_eq!(
        (b[8], b[13], b[14], b[18], b[23]),
        (b'-', b'-', b'4', b'-', b'-')
    );
    assert!(matches!(b[19], b'8' | b'9' | b'a' | b'b'));
    assert_eq!(p["altaEn"], "2026-11-02");
    assert_eq!(p["estado"], "activo");
    assert_eq!(p["proximaRevision"], "2027-05-02");
    assert_eq!(p["dniNie"], "12345678Z");
    assert_eq!(
        m.n("SELECT count(*) FROM auditoria WHERE entidad = 'paciente'"),
        1
    );
    assert_eq!(
        m.texto("SELECT accion FROM auditoria WHERE entidad = 'paciente'")
            .as_deref(),
        Some("crear")
    );
}

#[test]
fn nombre_y_primer_apellido_son_obligatorios() {
    let m = farma();
    mal(
        m.api()
            .llamar("guardarPaciente", json!([datos(json!({ "nombre": "  " }))])),
        Some("VALIDACION"),
        Some("nombre"),
    );
    mal(
        m.api().llamar(
            "guardarPaciente",
            json!([datos(json!({ "apellido1": "" }))]),
        ),
        Some("VALIDACION"),
        Some("primer apellido"),
    );
    assert_eq!(m.n("SELECT count(*) FROM paciente"), 0);
}

#[test]
fn el_dni_nie_solo_se_normaliza_la_letra_de_control_no_se_valida() {
    let m = farma();
    assert_eq!(
        crear_paciente(&m, json!({ "dniNie": "00000000-a" }))["dniNie"],
        "00000000A"
    );
    assert_eq!(
        crear_paciente(&m, json!({ "nombre": "Luis", "dniNie": "x-1234567-l" }))["dniNie"],
        "X1234567L"
    );
}

#[test]
fn no_se_permite_repetir_un_dni_nie_ni_al_editar_pero_si_editar_al_mismo_paciente() {
    let m = farma();
    let a = crear_paciente(&m, json!({ "dniNie": "11111111H" }));
    mal(
        m.api().llamar(
            "guardarPaciente",
            json!([datos(
                json!({ "nombre": "Otra", "apellido1": "X", "dniNie": "11111111h" })
            )]),
        ),
        Some("VALIDACION"),
        Some("Ya existe"),
    );
    let b = crear_paciente(&m, json!({ "nombre": "Luis", "dniNie": "22222222J" }));
    mal(
        m.api().llamar(
            "guardarPaciente",
            json!([datos(
                json!({ "id": id(&b), "nombre": "Luis", "dniNie": "11111111H" })
            )]),
        ),
        Some("VALIDACION"),
        Some("otro paciente"),
    );
    let a2 = bien(m.api().llamar(
        "guardarPaciente",
        json!([datos(
            json!({ "id": id(&a), "dniNie": "11111111H", "telefono": "600" })
        )]),
    ));
    assert_eq!(a2["telefono"], "600");
}

#[test]
fn validaciones_fecha_de_nacimiento_sexo_correo_centro_y_revision() {
    let m = farma();
    let g = |e: Value| m.api().llamar("guardarPaciente", json!([datos(e)]));
    mal(
        g(json!({ "fechaNacimiento": "2027-01-01" })),
        Some("VALIDACION"),
        Some("futura"),
    );
    mal(
        g(json!({ "fechaNacimiento": "1940-02-31" })),
        Some("VALIDACION"),
        Some("no es válida"),
    );
    // En Rust el sexo es un enum: un valor fuera de la lista no llega al servicio (ARGUMENTOS, no VALIDACION).
    mal(g(json!({ "sexo": "Z" })), Some(COD_ARGUMENTOS), None);
    mal(
        g(json!({ "email": "sin-arroba" })),
        Some("VALIDACION"),
        Some("correo"),
    );
    mal(
        g(json!({ "centroId": 999 })),
        Some("VALIDACION"),
        Some("centro"),
    );
    mal(
        g(json!({ "proximaRevision": "mañana" })),
        Some("VALIDACION"),
        Some("revisión"),
    );
}

#[test]
fn editar_un_paciente_audita_antes_y_despues_un_id_inexistente_falla() {
    let m = farma();
    let p = crear_paciente(&m, json!({}));
    bien(m.api().llamar("guardarPaciente", json!([datos(json!({ "id": id(&p), "nombre": "Ana María", "necesitaBraille": true, "letraGrande": true }))])));
    let antes: Value = serde_json::from_str(
        &m.texto("SELECT antes FROM auditoria WHERE accion = 'modificar' AND entidad = 'paciente'")
            .unwrap(),
    )
    .unwrap();
    let despues: Value = serde_json::from_str(
        &m.texto(
            "SELECT despues FROM auditoria WHERE accion = 'modificar' AND entidad = 'paciente'",
        )
        .unwrap(),
    )
    .unwrap();
    assert_eq!(antes["nombre"], "Ana");
    assert_eq!(despues["nombre"], "Ana María");
    assert_eq!(despues["necesitaBraille"], true);
    mal(
        m.api().llamar(
            "guardarPaciente",
            json!([datos(json!({ "id": 777, "nombre": "X", "apellido1": "Y" }))]),
        ),
        Some("NO_ENCONTRADO"),
        None,
    );
}

#[test]
fn abrir_la_ficha_obtener_paciente_audita_ver_un_id_inexistente_no_deja_rastro() {
    let m = farma();
    let p = crear_paciente(&m, json!({}));
    let antes = m.n("SELECT count(*) FROM auditoria WHERE accion = 'ver'");
    let dto = bien(m.api().llamar("obtenerPaciente", json!([id(&p)])));
    assert_eq!(dto["id"], p["id"]);
    assert_eq!(
        m.texto("SELECT entidad FROM auditoria WHERE accion = 'ver' ORDER BY id DESC")
            .as_deref(),
        Some("paciente")
    );
    assert_eq!(
        m.texto("SELECT entidad_id FROM auditoria WHERE accion = 'ver' ORDER BY id DESC"),
        Some(id(&p).to_string())
    );
    assert_eq!(
        m.n("SELECT count(*) FROM auditoria WHERE accion = 'ver'"),
        antes + 1
    );
    mal(
        m.api().llamar("obtenerPaciente", json!([999])),
        Some("NO_ENCONTRADO"),
        None,
    );
    assert_eq!(
        m.n("SELECT count(*) FROM auditoria WHERE accion = 'ver'"),
        antes + 1
    );
}

#[test]
fn baja_guarda_estado_motivo_y_fecha_no_borra_nada_el_motivo_es_obligatorio() {
    let m = farma();
    let p = crear_paciente(&m, json!({}));
    bien(m.api().llamar("guardarSalud", json!([{ "pacienteId": id(&p), "tipo": "alergia", "descripcion": "Penicilina", "vigente": true }])));
    mal(
        m.api()
            .llamar("darDeBajaPaciente", json!([id(&p), "  ", "baja"])),
        Some("VALIDACION"),
        Some("motivo"),
    );
    let b = bien(m.api().llamar(
        "darDeBajaPaciente",
        json!([id(&p), "Ingreso en residencia", "baja"]),
    ));
    assert_eq!(b["estado"], "baja");
    assert_eq!(b["motivoEstado"], "Ingreso en residencia");
    assert_eq!(b["bajaEn"], "2026-11-02");
    assert_eq!(m.n("SELECT count(*) FROM paciente"), 1);
    assert_eq!(m.n("SELECT count(*) FROM salud_dato"), 1);
    mal(
        m.api()
            .llamar("darDeBajaPaciente", json!([id(&p), "otra vez", "baja"])),
        Some("VALIDACION"),
        Some("ya está"),
    );
    // 'activo' no es un estado de baja: en Rust lo rechaza el tipo (ARGUMENTOS).
    mal(
        m.api()
            .llamar("darDeBajaPaciente", json!([id(&p), "x", "activo"])),
        Some(COD_ARGUMENTOS),
        None,
    );
    assert_eq!(m.n("SELECT count(*) FROM auditoria WHERE accion = 'baja' AND motivo = 'Ingreso en residencia'"), 1);
}

#[test]
fn pausado_no_pone_fecha_de_baja_reactivar_devuelve_al_servicio_y_queda_auditado() {
    let m = farma();
    let p = crear_paciente(&m, json!({}));
    let pa = bien(m.api().llamar(
        "darDeBajaPaciente",
        json!([id(&p), "Vacaciones", "pausado"]),
    ));
    assert_eq!(pa["estado"], "pausado");
    assert_eq!(pa["bajaEn"], Value::Null);
    bien(m.api().llamar(
        "darDeBajaPaciente",
        json!([id(&p), "Fin del servicio", "baja"]),
    ));
    let re = bien(m.api().llamar(
        "guardarPaciente",
        json!([datos(json!({ "id": id(&p), "estado": "activo" }))]),
    ));
    assert_eq!(re["estado"], "activo");
    assert_eq!(re["bajaEn"], Value::Null);
    assert_eq!(
        m.n("SELECT count(*) FROM auditoria WHERE accion = 'reactivar'"),
        1
    );
}

#[test]
fn inyeccion_sql_el_texto_del_usuario_se_guarda_literal_y_nunca_se_ejecuta() {
    let m = farma();
    let veneno = "Robert'); DROP TABLE paciente;-- ";
    let p = crear_paciente(&m, json!({ "nombre": veneno, "notas": "' OR 1=1 --" }));
    assert_eq!(p["nombre"], veneno.trim());
    assert_eq!(p["notas"], "' OR 1=1 --");
    crear_paciente(&m, json!({ "nombre": "Luis", "apellido1": "Pérez" }));
    assert_eq!(
        bien(
            m.api()
                .llamar("listarPacientes", json!([{ "texto": "' OR 1=1 --" }]))
        )
        .as_array()
        .unwrap()
        .len(),
        0
    );
    assert_eq!(
        bien(m.api().llamar(
            "listarPacientes",
            json!([{ "texto": "x'; DELETE FROM paciente; --" }])
        ))
        .as_array()
        .unwrap()
        .len(),
        0
    );
    assert_eq!(m.n("SELECT count(*) FROM paciente"), 2);
    let c = bien(m.api().llamar(
        "guardarCentro",
        json!([{ "nombre": "Centro'); DROP TABLE centro;--" }]),
    ));
    assert!(c["nombre"].as_str().unwrap().contains("DROP TABLE"));
    assert_eq!(
        bien(m.api().llamar("listarCentros", json!([])))
            .as_array()
            .unwrap()
            .len(),
        1
    );
}

fn lista(m: &Montaje, filtro: Value) -> Vec<Value> {
    bien(m.api().llamar("listarPacientes", json!([filtro])))
        .as_array()
        .unwrap()
        .clone()
}

#[test]
fn lista_resumen_con_alergias_vigentes_consentimiento_spd_vigente_y_nombre_completo() {
    let m = farma();
    let a = crear_paciente(&m, json!({}));
    let b = crear_paciente(
        &m,
        json!({ "nombre": "Luis", "apellido1": "Pérez", "apellido2": null }),
    );
    for (tipo, d, v) in [
        ("alergia", "Penicilina", true),
        ("alergia", "Látex", false),
        ("diagnostico", "Diabetes", true),
    ] {
        bien(m.api().llamar(
            "guardarSalud",
            json!([{ "pacienteId": id(&a), "tipo": tipo, "descripcion": d, "vigente": v }]),
        ));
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
    m.bd()
        .run(
            "UPDATE documento_firmado SET revocado_en = '2026-10-20T10:00:00Z' WHERE id = ?",
            [doc],
        )
        .unwrap();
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
    crear_paciente(
        &m,
        json!({ "nombre": "José Ángel", "apellido1": "Muñoz", "apellido2": "Gómez", "dniNie": "33333333P", "cipAutonomico": "ABCD1234567890" }),
    );
    crear_paciente(
        &m,
        json!({ "nombre": "Marta", "apellido1": "Sanz", "dniNie": "44444444A" }),
    );
    let q = |t: &str| -> Vec<String> {
        lista(&m, json!({ "texto": t }))
            .iter()
            .map(|x| x["nombreCompleto"].as_str().unwrap().to_string())
            .collect()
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
    let c = bien(
        m.api()
            .llamar("guardarCentro", json!([{ "nombre": "Residencia Sol" }])),
    );
    let a = crear_paciente(
        &m,
        json!({ "nombre": "Ana", "centroId": id(&c), "habitacion": "12" }),
    );
    let b = crear_paciente(&m, json!({ "nombre": "Bea", "apellido1": "Zapata" }));
    let d = crear_paciente(&m, json!({ "nombre": "Dani", "apellido1": "Yuste" }));
    bien(
        m.api()
            .llamar("darDeBajaPaciente", json!([id(&b), "Fallece", "fallecido"])),
    );
    bien(
        m.api()
            .llamar("darDeBajaPaciente", json!([id(&d), "Pausa", "pausado"])),
    );
    let mut ids: Vec<i64> = lista(&m, Value::Null).iter().map(id).collect();
    ids.sort();
    let mut esperado = vec![id(&a), id(&d)];
    esperado.sort();
    assert_eq!(ids, esperado);
    assert_eq!(lista(&m, json!({ "estado": "todos" })).len(), 3);
    assert_eq!(
        lista(&m, json!({ "estado": "fallecido" }))
            .iter()
            .map(id)
            .collect::<Vec<_>>(),
        vec![id(&b)]
    );
    let por_centro: Vec<Value> = lista(&m, json!({ "centroId": id(&c) }))
        .iter()
        .map(|x| json!([x["id"], x["centro"], x["habitacion"]]))
        .collect();
    assert_eq!(por_centro, vec![json!([id(&a), "Residencia Sol", "12"])]);
    // Estado fuera de la lista: lo rechaza el tipo (ARGUMENTOS).
    mal(
        m.api()
            .llamar("listarPacientes", json!([{ "estado": "otro" }])),
        Some(COD_ARGUMENTOS),
        None,
    );
}

#[test]
fn la_lista_sale_ordenada_por_apellidos_y_nombre() {
    let m = farma();
    for (n, a) in [("Zoe", "Alonso"), ("Ana", "Alonso"), ("Luis", "Bravo")] {
        crear_paciente(
            &m,
            json!({ "nombre": n, "apellido1": a, "apellido2": null }),
        );
    }
    let nombres: Vec<Value> = lista(&m, Value::Null)
        .iter()
        .map(|x| x["nombreCompleto"].clone())
        .collect();
    assert_eq!(
        nombres,
        vec![
            json!("Ana Alonso"),
            json!("Zoe Alonso"),
            json!("Luis Bravo")
        ]
    );
}

// ───────────────────────────── Centros ─────────────────────────────

#[test]
fn centros_crear_modificar_listar_ordenado_y_validar_el_nombre() {
    let m = farma();
    mal(
        m.api().llamar("guardarCentro", json!([{ "nombre": " " }])),
        Some("VALIDACION"),
        None,
    );
    let b = bien(m.api().llamar(
        "guardarCentro",
        json!([{ "nombre": "Beta", "telefono": "911" }]),
    ));
    bien(
        m.api()
            .llamar("guardarCentro", json!([{ "nombre": "Alfa" }])),
    );
    let b2 = bien(m.api().llamar(
        "guardarCentro",
        json!([{ "id": id(&b), "nombre": "Beta II", "telefono": "922", "contacto": "Marta" }]),
    ));
    assert_eq!(b2["nombre"], "Beta II");
    let nombres: Vec<Value> = bien(m.api().llamar("listarCentros", json!([])))
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["nombre"].clone())
        .collect();
    assert_eq!(nombres, vec![json!("Alfa"), json!("Beta II")]);
    mal(
        m.api()
            .llamar("guardarCentro", json!([{ "id": 99, "nombre": "X" }])),
        Some("NO_ENCONTRADO"),
        None,
    );
    assert_eq!(
        m.n("SELECT count(*) FROM auditoria WHERE entidad = 'centro'"),
        3
    );
}

// ───────────────────────────── Medicamentos ─────────────────────────────

use crate::contrato::RolUsuario as Rol;

pub fn crear_med(m: &Montaje, extra: Value) -> Value {
    let mut base = json!({ "cn": "712729", "nombre": "Metformina Cinfa 850 mg", "principiosActivos": "metformina 850 mg", "formaFarmaceutica": "COMPRIMIDO RECUBIERTO CON PELICULA", "unidadesEnvase": 50 });
    for (k, v) in extra.as_object().cloned().unwrap_or_default() {
        base[k] = v;
    }
    bien(m.api().llamar("guardarMedicamento", json!([base])))
}

fn gm(m: &Montaje, v: Value) -> ResultadoSpd<Value> {
    m.api().llamar("guardarMedicamento", json!([v]))
}

fn gm_confirmar(m: &Montaje, v: Value) -> ResultadoSpd<Value> {
    m.api().llamar("guardarMedicamento", json!([v, true]))
}

fn cns(v: Value) -> Vec<String> {
    v.as_array()
        .unwrap()
        .iter()
        .map(|x| x["cn"].as_str().unwrap().to_string())
        .collect()
}

#[test]
fn medicamento_el_cn_se_normaliza_a_6_digitos_y_no_se_valida_el_digito_de_control() {
    let m = farma();
    let med = crear_med(&m, json!({ "cn": "712729.9" }));
    assert_eq!(med["cn"], "712729");
    let e = bien(
        m.api()
            .llamar("obtenerMedicamento", json!(["C.N. 712729-3"])),
    );
    assert_eq!(e["nombre"], "Metformina Cinfa 850 mg");
    mal(
        gm(&m, json!({ "cn": "12345", "nombre": "X" })),
        Some("VALIDACION"),
        Some("código nacional"),
    );
    mal(
        gm(&m, json!({ "cn": "abcdef", "nombre": "X" })),
        Some("VALIDACION"),
        None,
    );
    mal(
        m.api().llamar("obtenerMedicamento", json!(["xx"])),
        Some("VALIDACION"),
        None,
    );
    assert_eq!(
        bien(m.api().llamar("obtenerMedicamento", json!(["999999"]))),
        Value::Null
    );
}

#[test]
fn medicamento_el_nombre_es_obligatorio_y_se_validan_unidades_y_direcciones() {
    let m = farma();
    mal(
        gm(&m, json!({ "cn": "712729", "nombre": " " })),
        Some("VALIDACION"),
        None,
    );
    mal(
        gm(
            &m,
            json!({ "cn": "712729", "nombre": "X", "unidadesEnvase": 0 }),
        ),
        Some("VALIDACION"),
        Some("unidades"),
    );
    mal(
        gm(
            &m,
            json!({ "cn": "712729", "nombre": "X", "unidadesEnvase": 10.3 }),
        ),
        Some("VALIDACION"),
        Some("unidades"),
    );
    mal(
        gm(
            &m,
            json!({ "cn": "712729", "nombre": "X", "urlFichaTecnica": "javascript:alert(1)" }),
        ),
        Some("VALIDACION"),
        Some("http"),
    );
    let ok = crear_med(
        &m,
        json!({ "urlFichaTecnica": "https://cima.aemps.es/cima/dochtml/ft/12345/FT_12345.html", "receta": true }),
    );
    assert_eq!(ok["receta"], true);
    assert_eq!(ok["creadoManual"], true);
}

#[test]
fn aptitud_para_spd_el_motor_la_propone_apto_no_apto_por_principio_activo_y_por_forma() {
    let m = farma();
    assert_eq!(crear_med(&m, json!({}))["spdAptitud"], "apto");
    let s = crear_med(
        &m,
        json!({ "cn": "654321", "nombre": "Sintrom 4 mg", "principiosActivos": "acenocumarol 4 mg", "formaFarmaceutica": "COMPRIMIDO" }),
    );
    assert_eq!(s["spdAptitud"], "no_apto");
    assert!(s["spdMotivo"].as_str().unwrap().contains("INR"));
    let e = crear_med(
        &m,
        json!({ "cn": "111111", "nombre": "Algo efervescente", "formaFarmaceutica": "COMPRIMIDO EFERVESCENTE", "principiosActivos": "paracetamol" }),
    );
    assert_eq!(e["spdAptitud"], "no_apto");
    let d = crear_med(
        &m,
        json!({ "cn": "222222", "nombre": "Medicamento nuevo", "principiosActivos": "principiofantasia", "formaFarmaceutica": "COMPRIMIDO" }),
    );
    assert_eq!(d["spdAptitud"], Value::Null); // ante la duda NO adivina
}

#[test]
fn principios_activos_se_guardan_estructurados_y_se_devuelven_como_texto() {
    let m = farma();
    crear_med(&m, json!({}));
    let raw: Value = serde_json::from_str(
        &m.texto("SELECT principios_activos FROM medicamento WHERE cn = '712729'")
            .unwrap(),
    )
    .unwrap();
    assert_eq!(raw, json!([{ "nombre": "metformina 850 mg" }]));
    assert_eq!(
        bien(m.api().llamar("obtenerMedicamento", json!(["712729"])))["principiosActivos"],
        "metformina 850 mg"
    );
    let nuevo = json!([{ "nombre": "metformina", "cantidad": 850, "unidad": "mg" }, { "nombre": "sitagliptina", "cantidad": 50, "unidad": "mg" }]).to_string();
    m.bd()
        .run(
            "UPDATE medicamento SET principios_activos = ? WHERE cn = '712729'",
            [nuevo],
        )
        .unwrap();
    assert_eq!(
        bien(m.api().llamar("obtenerMedicamento", json!(["712729"])))["principiosActivos"],
        "metformina 850 mg + sitagliptina 50 mg"
    );
}

#[test]
fn confirmar_la_descripcion_el_tecnico_no_puede_sin_permiso_y_no_se_escribe_nada() {
    let m = montar(Some(Rol::Tecnico));
    mal(
        gm_confirmar(
            &m,
            json!({ "cn": "712729", "nombre": "Metformina", "color": "blanco", "forma": "redondo" }),
        ),
        Some("SIN_PERMISO"),
        None,
    );
    assert_eq!(m.n("SELECT count(*) FROM medicamento"), 0);
    let admin = montar(Some(Rol::Administrativo));
    mal(
        gm_confirmar(
            &admin,
            json!({ "cn": "712729", "nombre": "Metformina", "color": "blanco" }),
        ),
        Some("SIN_PERMISO"),
        None,
    );
}

#[test]
fn confirmar_la_descripcion_farmaceutico_y_titular_si_queda_quien_y_cuando() {
    for rol in [Rol::Farmaceutico, Rol::Titular] {
        let m = montar(Some(rol));
        let r = bien(gm_confirmar(
            &m,
            json!({ "cn": "712729", "nombre": "Metformina", "color": "Blanco", "forma": "Redondo" }),
        ));
        assert_eq!(r["descripcionEstado"], "confirmada");
        assert_eq!(
            m.n("SELECT descripcion_confirmada_por FROM medicamento"),
            m.t.id_de(rol)
        );
        assert_eq!(
            m.texto("SELECT descripcion_confirmada_en FROM medicamento")
                .as_deref(),
            Some("2026-11-02T09:00:00Z")
        );
        assert_eq!(m.n("SELECT count(*) FROM auditoria WHERE accion = 'confirmar_descripcion' AND entidad = 'medicamento'"), 1);
    }
}

#[test]
fn la_ficha_pasa_sin_datos_propuesta_confirmada_y_vuelve_a_propuesta_si_se_cambia() {
    let m = farma();
    assert_eq!(
        bien(gm(&m, json!({ "cn": "712729", "nombre": "Metformina" })))["descripcionEstado"],
        "sin_datos"
    );
    assert_eq!(
        bien(gm(
            &m,
            json!({ "cn": "712729", "nombre": "Metformina", "color": "blanco" })
        ))["descripcionEstado"],
        "propuesta"
    );
    assert_eq!(
        bien(gm_confirmar(
            &m,
            json!({ "cn": "712729", "nombre": "Metformina", "color": "blanco", "forma": "redondo" })
        ))["descripcionEstado"],
        "confirmada"
    );
    let tec = montar(Some(Rol::Tecnico));
    assert_eq!(
        bien(gm(
            &tec,
            json!({ "cn": "712729", "nombre": "Metformina", "color": "blanco" })
        ))["descripcionEstado"],
        "propuesta"
    );
    assert_eq!(
        bien(gm(
            &m,
            json!({ "cn": "712729", "nombre": "Metformina Cinfa", "laboratorio": "Cinfa" })
        ))["descripcionEstado"],
        "confirmada"
    );
    let e = bien(gm(
        &m,
        json!({ "cn": "712729", "nombre": "Metformina Cinfa", "color": "azul" }),
    ));
    assert_eq!(
        e["descripcionEstado"], "propuesta",
        "cambiar el color obliga a confirmar otra vez"
    );
    assert_eq!(
        e["forma"], "redondo",
        "el resto de campos se conserva (edición parcial)"
    );
}

#[test]
fn un_tecnico_puede_editar_una_ficha_confirmada_pero_al_cambiar_el_aspecto_deja_de_estar_confirmada(
) {
    let m = farma();
    bien(gm_confirmar(
        &m,
        json!({ "cn": "712729", "nombre": "Metformina", "color": "blanco", "forma": "redondo" }),
    ));
    m.t.cambiar_usuario(Some(Rol::Tecnico));
    let r = bien(gm(
        &m,
        json!({ "cn": "712729", "nombre": "Metformina", "forma": "ovalado" }),
    ));
    assert_eq!(r["descripcionEstado"], "propuesta");
    assert_eq!(
        m.n("SELECT count(*) FROM medicamento WHERE descripcion_confirmada_por IS NULL"),
        1
    );
}

#[test]
fn confirmar_sin_descripcion_que_confirmar_es_un_error() {
    let m = farma();
    mal(
        gm_confirmar(&m, json!({ "cn": "712729", "nombre": "Metformina" })),
        Some("VALIDACION"),
        Some("No hay descripción"),
    );
}

#[test]
fn vocabulario_cerrado_colores_y_formas_fuera_de_la_lista_se_rechazan_se_guarda_en_canonico() {
    let m = farma();
    mal(
        gm(
            &m,
            json!({ "cn": "712729", "nombre": "X", "color": "brillante mágico" }),
        ),
        Some("VALIDACION"),
        Some("Color no reconocido"),
    );
    mal(
        gm(
            &m,
            json!({ "cn": "712729", "nombre": "X", "color": "rojo extraño" }),
        ),
        Some("VALIDACION"),
        Some("Color"),
    );
    mal(
        gm(
            &m,
            json!({ "cn": "712729", "nombre": "X", "color": "<script>" }),
        ),
        Some("VALIDACION"),
        None,
    );
    mal(
        gm(
            &m,
            json!({ "cn": "712729", "nombre": "X", "forma": "estrellado" }),
        ),
        Some("VALIDACION"),
        Some("Forma no reconocida"),
    );
    let r = bien(gm(
        &m,
        json!({ "cn": "712729", "nombre": "X", "color": "MARRON", "forma": "Redondo" }),
    ));
    assert_eq!(r["color"], "marrón");
    assert_eq!(r["forma"], "redondo");
    let n = bien(gm(
        &m,
        json!({ "cn": "712729", "nombre": "X", "color": "Blanco y Azul", "forma": "Redondo, Biconvexo" }),
    ));
    assert_eq!(n["color"], "blanco, azul");
    assert_eq!(n["forma"], "redondo, biconvexo");
    assert_eq!(
        bien(gm(
            &m,
            json!({ "cn": "712729", "nombre": "X", "color": null, "forma": null })
        ))["color"],
        Value::Null
    );
}

#[test]
fn el_texto_libre_de_la_descripcion_propone_color_forma_y_marcas_sin_confirmar() {
    let m = farma();
    let r = bien(gm(
        &m,
        json!({ "cn": "712729", "nombre": "Metformina", "descripcionFisica": "Comprimidos recubiertos blancos, redondos, biconvexos, marcados con \"M 500\"" }),
    ));
    assert_eq!(r["color"], "blanco");
    assert!(r["forma"].as_str().unwrap().contains("redondo"));
    assert_eq!(r["descripcionEstado"], "propuesta");
    assert!(r["marcasGrabado"].as_str().unwrap_or("").contains("M 500"));
}

#[test]
fn aptitud_solo_un_farmaceutico_titular_la_fija_con_motivo_y_el_motor_ya_no_la_pisa() {
    let m = farma();
    crear_med(
        &m,
        json!({ "cn": "654321", "nombre": "Sintrom 4 mg", "principiosActivos": "acenocumarol", "formaFarmaceutica": "COMPRIMIDO" }),
    );
    m.t.cambiar_usuario(Some(Rol::Tecnico));
    mal(
        gm(
            &m,
            json!({ "cn": "654321", "nombre": "Sintrom 4 mg", "spdAptitud": "apto", "spdMotivo": "estable" }),
        ),
        Some("SIN_PERMISO"),
        None,
    );
    m.t.cambiar_usuario(Some(Rol::Farmaceutico));
    mal(
        gm(
            &m,
            json!({ "cn": "654321", "nombre": "Sintrom 4 mg", "spdAptitud": "apto" }),
        ),
        Some("VALIDACION"),
        Some("motivo"),
    );
    let r = bien(gm(
        &m,
        json!({ "cn": "654321", "nombre": "Sintrom 4 mg", "spdAptitud": "precaucion", "spdMotivo": "INR estable 2 años, valorado por el médico" }),
    ));
    assert_eq!(r["spdAptitud"], "precaucion");
    let otra = bien(gm(
        &m,
        json!({ "cn": "654321", "nombre": "Sintrom 4 mg (cambio de nombre)" }),
    ));
    assert_eq!(
        otra["spdAptitud"], "precaucion",
        "la decisión del farmacéutico manda sobre el motor"
    );
    assert_eq!(
        m.n(
            "SELECT count(*) FROM medicamento WHERE cn = '654321' AND spd_decidido_por IS NOT NULL"
        ),
        1
    );
    assert_eq!(
        m.n("SELECT count(*) FROM auditoria WHERE accion = 'fijar_aptitud'"),
        1
    );
    // Aptitud fuera de la lista: en Rust la rechaza el tipo (ARGUMENTOS, no VALIDACION).
    mal(
        gm(
            &m,
            json!({ "cn": "654321", "nombre": "X", "spdAptitud": "genial", "spdMotivo": "x" }),
        ),
        Some(COD_ARGUMENTOS),
        None,
    );
}

#[test]
fn reenviar_el_dto_completo_ida_y_vuelta_no_cuenta_como_decision_del_farmaceutico() {
    let m = montar(Some(Rol::Tecnico));
    let mut med = crear_med(&m, json!({}));
    med["nombre"] = json!("Metformina Cinfa 850 mg EFG");
    assert_eq!(bien(gm(&m, med))["spdAptitud"], "apto");
    assert_eq!(
        m.n("SELECT count(*) FROM medicamento WHERE spd_decidido_por IS NULL"),
        1
    );
}

#[test]
fn buscar_medicamentos_por_nombre_sin_tildes_por_cn_en_cualquier_formato_y_por_principio_activo() {
    let m = farma();
    crear_med(&m, json!({}));
    crear_med(
        &m,
        json!({ "cn": "654321", "nombre": "Nolotil 575 mg", "principiosActivos": "metamizol", "laboratorio": "Boehringer" }),
    );
    let b = |t: &str| cns(bien(m.api().llamar("buscarMedicamentos", json!([t]))));
    assert_eq!(b("METFORMINA"), vec!["712729"]);
    assert_eq!(b("nolotil"), vec!["654321"]);
    assert_eq!(b("metamizol"), vec!["654321"]);
    assert_eq!(b("boehringer"), vec!["654321"]);
    assert_eq!(b("654321"), vec!["654321"]);
    assert_eq!(b("C.N. 654321.8"), vec!["654321"]);
    assert!(b("zzz").is_empty());
    assert_eq!(b("").len(), 2);
}

#[test]
fn guardar_medicamento_es_atomico_si_la_auditoria_falla_no_queda_la_ficha() {
    let m = farma();
    let rota = Envoltura {
        base: &m.t,
        bloqueada: false,
        auditoria_rota: true,
    };
    let api = Api {
        ctx: &rota,
        listado: &m.listado,
    };
    assert!(api.llamar("guardarMedicamento", json!([{ "cn": "712729", "nombre": "Metformina", "color": "blanco", "forma": "redondo" }, true])).is_err());
    assert_eq!(m.n("SELECT count(*) FROM medicamento"), 0);
}

#[test]
fn inyeccion_sql_en_medicamentos_se_guarda_literal() {
    // Parte de medicamentos de «inyección SQL: el texto del usuario se guarda literal y nunca se ejecuta».
    let m = farma();
    let r = crear_med(
        &m,
        json!({ "nombre": "Nolotil' OR '1'='1", "cn": "654321" }),
    );
    assert_eq!(r["nombre"], "Nolotil' OR '1'='1");
    assert!(cns(bien(
        m.api().llamar("buscarMedicamentos", json!(["' OR 1=1 --"]))
    ))
    .is_empty());
}

// ───────────────────────────── Sesión, seguridad, contactos y salud ─────────────────────────────

fn pauta_simple() -> Value {
    json!({ "vigenteDesde": "2026-11-01", "patron": "diario", "origen": "receta", "dosis": [{ "momentoId": 1, "unidades": 1 }, { "momentoId": 3, "unidades": 1 }] })
}

#[test]
fn sin_sesion_todos_los_metodos_fallan_con_inicia_sesion_sin_sesion_y_no_tocan_la_base() {
    let m = montar(None);
    let llamadas: Vec<(&str, Value)> = vec![
        ("panelHoy", json!([])),
        ("listarPacientes", json!([])),
        ("obtenerPaciente", json!([1])),
        (
            "guardarPaciente",
            json!([{ "nombre": "A", "apellido1": "B", "necesitaBraille": false, "letraGrande": false }]),
        ),
        ("darDeBajaPaciente", json!([1, "x", "baja"])),
        ("listarCentros", json!([])),
        ("guardarCentro", json!([{ "nombre": "C" }])),
        ("listarContactos", json!([1])),
        (
            "guardarContacto",
            json!([{ "pacienteId": 1, "tipo": "otro", "nombre": "X", "autorizadoRecoger": false }]),
        ),
        ("listarSalud", json!([1])),
        (
            "guardarSalud",
            json!([{ "pacienteId": 1, "tipo": "otro", "descripcion": "x", "vigente": true }]),
        ),
        ("buscarMedicamentos", json!(["a"])),
        ("obtenerMedicamento", json!(["712729"])),
        (
            "guardarMedicamento",
            json!([{ "cn": "712729", "nombre": "X" }]),
        ),
        ("analizarFichaTecnica", json!(["blanco"])),
        ("fichasIncompletas", json!([])),
        ("listarTratamientos", json!([1])),
        (
            "guardarTratamiento",
            json!([{ "pacienteId": 1, "principioActivo": "x", "emblistable": true }]),
        ),
        ("guardarPauta", json!([1, pauta_simple()])),
        ("finalizarTratamiento", json!([1, "x"])),
        ("listarEnvases", json!([1])),
        (
            "comprobarEntradaEnvase",
            json!([{ "pacienteId": 1, "cn": "712729", "unidades": 1 }]),
        ),
        (
            "registrarEnvase",
            json!([{ "pacienteId": 1, "cn": "712729", "unidades": 1 }]),
        ),
        ("cerrarEnvase", json!([1, "retirado", "x"])),
        (
            "importarAlertaCalidad",
            json!([{ "referencia": "R_1", "cn": "712729" }]),
        ),
    ];
    assert_eq!(llamadas.len(), 25);
    for (nombre, args) in llamadas {
        let e = m.api().llamar(nombre, args).expect_err(nombre);
        assert_eq!(e.codigo, "SIN_SESION", "{nombre}");
        assert!(e.mensaje.contains("Inicia sesión"), "{nombre}");
    }
    assert_eq!(m.n("SELECT count(*) FROM paciente"), 0);
    assert_eq!(m.n("SELECT count(*) FROM auditoria"), 0);
}

#[test]
fn los_dto_no_sacan_contrasenas_ni_pin_hash_clave_en_ningun_caso() {
    let m = farma();
    let p = crear_paciente(&m, json!({}));
    let todo = json!([
        bien(m.api().llamar("obtenerPaciente", json!([id(&p)]))),
        bien(
            m.api()
                .llamar("listarPacientes", json!([{ "estado": "todos" }]))
        ),
        bien(m.api().llamar("panelHoy", json!([])))
    ])
    .to_string()
    .to_lowercase();
    for prohibido in ["hash_clave", "hashclave", "contrase", "\"pin\""] {
        assert!(!todo.contains(prohibido), "{prohibido}");
    }
}

#[test]
fn la_cadena_de_auditoria_sigue_siendo_valida_tras_muchas_escrituras() {
    let m = farma();
    let p = crear_paciente(&m, json!({}));
    crear_med(&m, json!({}));
    let t = bien(m.api().llamar(
        "guardarTratamiento",
        json!([{ "pacienteId": id(&p), "principioActivo": "metformina", "emblistable": true }]),
    ));
    bien(
        m.api()
            .llamar("guardarPauta", json!([id(&t), pauta_simple()])),
    );
    bien(m.api().llamar("registrarEnvase", json!([{ "pacienteId": id(&p), "cn": "712729", "lote": "L1", "caducidad": "2027-12-31", "unidades": 50 }])));
    let entradas = crate::contexto::leer_auditoria(m.bd()).unwrap();
    assert!(entradas.len() >= 5);
    assert!(spd_dominio::auditoria::verificar_cadena(&entradas).ok);
}

#[test]
fn contactos_alta_edicion_tipo_y_paciente_validos_y_no_se_edita_el_de_otro_paciente() {
    let m = farma();
    let a = crear_paciente(&m, json!({}));
    let b = crear_paciente(&m, json!({ "nombre": "Luis" }));
    let g = |v: Value| m.api().llamar("guardarContacto", json!([v]));
    let c = bien(g(
        json!({ "pacienteId": id(&a), "tipo": "cuidador", "nombre": "Rosa", "dniNie": "55.555.555-b", "telefono": "600", "autorizadoRecoger": true }),
    ));
    assert_eq!(c["dniNie"], "55555555B");
    assert_eq!(c["autorizadoRecoger"], true);
    mal(
        g(
            json!({ "pacienteId": id(&a), "tipo": "vecino", "nombre": "X", "autorizadoRecoger": false }),
        ),
        Some("VALIDACION"),
        Some("Tipo"),
    );
    mal(
        g(json!({ "pacienteId": 999, "tipo": "otro", "nombre": "X", "autorizadoRecoger": false })),
        Some("NO_ENCONTRADO"),
        None,
    );
    mal(
        g(
            json!({ "pacienteId": id(&a), "tipo": "otro", "nombre": "", "autorizadoRecoger": false }),
        ),
        Some("VALIDACION"),
        None,
    );
    mal(
        g(
            json!({ "pacienteId": id(&a), "tipo": "otro", "nombre": "X", "email": "no", "autorizadoRecoger": false }),
        ),
        Some("VALIDACION"),
        Some("correo"),
    );
    mal(
        g(
            json!({ "id": id(&c), "pacienteId": id(&b), "tipo": "cuidador", "nombre": "Rosa", "autorizadoRecoger": false }),
        ),
        Some("VALIDACION"),
        Some("otro paciente"),
    );
    let c2 = bien(g(
        json!({ "id": id(&c), "pacienteId": id(&a), "tipo": "familiar", "nombre": "Rosa M.", "autorizadoRecoger": false }),
    ));
    assert_eq!(c2["tipo"], "familiar");
    let n = |pid: i64| {
        bien(m.api().llamar("listarContactos", json!([pid])))
            .as_array()
            .unwrap()
            .len()
    };
    assert_eq!(n(id(&a)), 1);
    assert_eq!(n(id(&b)), 0);
    m.bd()
        .run(
            "UPDATE contacto SET baja_en = '2026-11-01' WHERE id = ?",
            [id(&c)],
        )
        .unwrap();
    assert_eq!(n(id(&a)), 0);
}

#[test]
fn datos_de_salud_alta_con_quien_y_cuando_validacion_edicion_y_la_lectura_queda_auditada() {
    let m = montar(Some(Rol::Tecnico));
    let a = crear_paciente(&m, json!({}));
    let g = |v: Value| m.api().llamar("guardarSalud", json!([v]));
    let s = bien(g(
        json!({ "pacienteId": id(&a), "tipo": "peso", "descripcion": "Peso", "valor": "68 kg", "fecha": "2026-10-30", "vigente": true }),
    ));
    assert_eq!(
        m.texto(&format!(
            "SELECT registrado_en FROM salud_dato WHERE id = {}",
            id(&s)
        ))
        .as_deref(),
        Some("2026-11-02T09:00:00Z")
    );
    assert_eq!(
        m.n(&format!(
            "SELECT registrado_por FROM salud_dato WHERE id = {}",
            id(&s)
        )),
        m.t.id_de(Rol::Tecnico)
    );
    mal(
        g(json!({ "pacienteId": id(&a), "tipo": "raro", "descripcion": "x", "vigente": true })),
        Some("VALIDACION"),
        Some("Tipo"),
    );
    mal(
        g(json!({ "pacienteId": id(&a), "tipo": "otro", "descripcion": " ", "vigente": true })),
        Some("VALIDACION"),
        None,
    );
    mal(
        g(
            json!({ "pacienteId": id(&a), "tipo": "otro", "descripcion": "x", "fecha": "30/10/2026", "vigente": true }),
        ),
        Some("VALIDACION"),
        Some("fecha"),
    );
    let s2 = bien(g(
        json!({ "id": id(&s), "pacienteId": id(&a), "tipo": "peso", "descripcion": "Peso", "valor": "66 kg", "vigente": false }),
    ));
    assert_eq!(s2["vigente"], false);
    assert_eq!(
        bien(m.api().llamar("listarSalud", json!([id(&a)])))
            .as_array()
            .unwrap()
            .len(),
        1
    );
    assert_eq!(
        m.n("SELECT count(*) FROM auditoria WHERE accion = 'ver' AND entidad = 'salud_dato'"),
        1
    );
    mal(
        g(
            json!({ "id": 999, "pacienteId": id(&a), "tipo": "otro", "descripcion": "x", "vigente": true }),
        ),
        Some("NO_ENCONTRADO"),
        None,
    );
}

#[test]
fn analizar_ficha_tecnica_propone_descripcion_y_aptitud_sin_guardar_nada() {
    let m = farma();
    let r = bien(m.api().llamar(
        "analizarFichaTecnica",
        json!([
            "Comprimidos redondos, blancos, ranurados",
            "Metformina Cinfa 850 mg",
            "COMPRIMIDO"
        ]),
    ));
    assert_eq!(r["descripcion"]["colores"], json!(["blanco"]));
    assert_eq!(r["descripcion"]["forma"], "redondo");
    assert_eq!(r["descripcion"]["ranuraDivisible"], "desconocido");
    assert_eq!(r["aptitud"]["decidePor"], "motor");
    let e = bien(m.api().llamar(
        "analizarFichaTecnica",
        json!(["", "Algo", "COMPRIMIDO EFERVESCENTE"]),
    ));
    assert!(e["descripcion"]["avisos"]
        .as_array()
        .unwrap()
        .iter()
        .any(|x| x.as_str().unwrap().contains("sin descripción")));
    assert_eq!(e["aptitud"]["estado"], "no_apto");
    // Un número en vez de texto: lo rechaza el tipo (ARGUMENTOS).
    mal(
        m.api().llamar("analizarFichaTecnica", json!([123])),
        Some(COD_ARGUMENTOS),
        None,
    );
    assert_eq!(m.n("SELECT count(*) FROM medicamento"), 0);
}
