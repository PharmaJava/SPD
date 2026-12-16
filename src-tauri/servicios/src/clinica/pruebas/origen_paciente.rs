//! Traducción de `tests/origen-paciente-servicio.test.ts` (servicios de centros y origen del paciente).

use serde_json::{json, Value};

use super::clinica_base::id;
use super::*;

fn pac(m: &Montaje, extra: Value) -> ResultadoSpd<Value> {
    let mut base = json!({ "nombre": "Ana", "apellido1": "López", "necesitaBraille": false, "letraGrande": false });
    for (k, v) in extra.as_object().cloned().unwrap_or_default() {
        base[k] = v;
    }
    m.api().llamar("guardarPaciente", json!([base]))
}

fn centro(m: &Montaje, nombre: &str, tipo: &str) -> Value {
    bien(m.api().llamar(
        "obtenerOCrearCentro",
        json!([{ "nombre": nombre, "tipo": tipo }]),
    ))["centro"]
        .clone()
}

#[test]
fn el_check_de_tipo_del_esquema_coincide_con_los_tipos_del_dominio() {
    let sql = crate::bd::ESQUEMA_SQL;
    let i = sql
        .find("tipo       TEXT NOT NULL DEFAULT 'otro' CHECK (tipo IN")
        .expect("CHECK de centro");
    let resto = &sql[i..];
    let fin = resto.find("))").unwrap();
    let tipos: Vec<&str> = resto[..fin].split('\'').skip(3).step_by(2).collect();
    let dominio: Vec<&str> = spd_dominio::origen_paciente::TIPOS_CENTRO
        .iter()
        .map(|t| t.como_str())
        .collect();
    assert_eq!(tipos, dominio);
}

#[test]
fn base_nueva_la_base_rechaza_un_tipo_de_centro_inventado() {
    let m = farma();
    assert!(m
        .bd()
        .run("INSERT INTO centro(nombre,tipo) VALUES ('X','casa')", [])
        .unwrap_err()
        .mensaje
        .contains("CHECK"));
    assert_eq!(
        m.bd()
            .run("INSERT INTO centro(nombre) VALUES ('Y')", [])
            .unwrap()
            .cambios,
        1
    );
    assert_eq!(
        m.texto("SELECT tipo FROM centro WHERE nombre='Y'")
            .as_deref(),
        Some("otro")
    );
}

#[test]
fn centros_tipo_por_defecto_otro_tipo_invalido_rechazado_duplicados_por_mayusculas_tildes_espacios_rechazados(
) {
    let m = farma();
    let g = |v: Value| m.api().llamar("guardarCentro", json!([v]));
    let c = bien(g(
        json!({ "nombre": "Residencia San José", "tipo": "residencia_mayores" }),
    ));
    assert_eq!(c["tipo"], "residencia_mayores");
    assert_eq!(c["activo"], true);
    assert_eq!(bien(g(json!({ "nombre": "Hospital" })))["tipo"], "otro");
    // Tipo fuera de la lista: lo rechaza el tipo (ARGUMENTOS).
    mal(
        g(json!({ "nombre": "Casa", "tipo": "casa" })),
        Some(COD_ARGUMENTOS),
        None,
    );
    mal(
        g(json!({ "nombre": "  RESIDENCIA  san jose. " })),
        Some("VALIDACION"),
        Some("Ya existe"),
    );
    mal(g(json!({ "nombre": "..." })), Some("VALIDACION"), None);
    assert_eq!(
        bien(g(
            json!({ "id": id(&c), "nombre": "Residencia San José", "telefono": "911" })
        ))["telefono"],
        "911"
    );
    let h = bien(m.api().llamar("listarCentros", json!([])))
        .as_array()
        .unwrap()
        .iter()
        .find(|x| x["nombre"] == "Hospital")
        .unwrap()
        .clone();
    mal(
        g(json!({ "id": id(&h), "nombre": "residencia san jose" })),
        Some("VALIDACION"),
        Some("Ya existe"),
    );
}

#[test]
fn obtener_o_crear_centro_reutiliza_el_existente_el_tipo_registrado_manda_y_solo_crea_el_nuevo_auditado(
) {
    let m = farma();
    let o = |n: &str, t: &str| {
        m.api()
            .llamar("obtenerOCrearCentro", json!([{ "nombre": n, "tipo": t }]))
    };
    let a = bien(o("Residencia Sol", "residencia_mayores"));
    assert_eq!(a["creado"], true);
    let b = bien(o(" residencia   SOL ", "hospital"));
    assert_eq!(b["creado"], false);
    assert_eq!(b["centro"]["id"], a["centro"]["id"]);
    assert_eq!(b["centro"]["tipo"], "residencia_mayores");
    assert_eq!(m.n("SELECT count(*) FROM centro"), 1);
    assert_eq!(
        m.t.auditadas
            .borrow()
            .iter()
            .filter(|x| x.entidad == "centro" && x.accion == "crear")
            .count(),
        1
    );
    mal(o("X", "nada"), Some(COD_ARGUMENTOS), None);
    mal(o("  ", "otro"), Some("VALIDACION"), None);
}

#[test]
fn paciente_sin_centro_es_individual_con_centro_sale_origen_tipo_y_centro_en_la_lista_la_habitacion_solo_vale_con_centro(
) {
    let m = farma();
    let c = centro(&m, "Mente Sana", "salud_mental");
    let a = bien(pac(&m, json!({ "habitacion": "12" })));
    assert_eq!(a["centroId"], Value::Null);
    assert_eq!(a["habitacion"], Value::Null);
    let b = bien(pac(
        &m,
        json!({ "nombre": "Luis", "centroId": id(&c), "habitacion": "3B" }),
    ));
    assert_eq!(b["habitacion"], "3B");
    let l = bien(m.api().llamar("listarPacientes", json!([])));
    let f = |x: &Value| {
        l.as_array()
            .unwrap()
            .iter()
            .find(|y| y["id"] == x["id"])
            .unwrap()
            .clone()
    };
    let (ra, rb) = (f(&a), f(&b));
    assert_eq!(
        json!([ra["origen"], ra["centroTipo"], ra["centro"]]),
        json!(["individual", null, null])
    );
    assert_eq!(
        json!([rb["origen"], rb["centroTipo"], rb["centro"], rb["centroId"]]),
        json!(["centro", "salud_mental", "Mente Sana", id(&c)])
    );
}

#[test]
fn filtros_por_origen_y_por_tipo_de_centro_valores_no_validos_se_rechazan() {
    let m = farma();
    let r = centro(&m, "Sol", "residencia_mayores");
    let mm = centro(&m, "Mente", "salud_mental");
    bien(pac(&m, json!({ "nombre": "A" })));
    bien(pac(&m, json!({ "nombre": "B", "centroId": id(&r) })));
    bien(pac(&m, json!({ "nombre": "C", "centroId": id(&mm) })));
    let n = |f: Value| -> Vec<String> {
        let mut v: Vec<String> = bien(m.api().llamar("listarPacientes", json!([f])))
            .as_array()
            .unwrap()
            .iter()
            .map(|x| {
                x["nombreCompleto"]
                    .as_str()
                    .unwrap()
                    .split(' ')
                    .next()
                    .unwrap()
                    .to_string()
            })
            .collect();
        v.sort();
        v
    };
    assert_eq!(n(json!({ "origen": "individual" })), vec!["A"]);
    assert_eq!(n(json!({ "origen": "centro" })), vec!["B", "C"]);
    assert_eq!(n(json!({ "centroTipo": "residencia_mayores" })), vec!["B"]);
    assert_eq!(n(json!({ "centroId": id(&mm) })), vec!["C"]);
    assert!(n(json!({ "origen": "individual", "centroTipo": "hospital" })).is_empty());
    mal(
        m.api()
            .llamar("listarPacientes", json!([{ "origen": "otro" }])),
        Some(COD_ARGUMENTOS),
        None,
    );
    mal(
        m.api()
            .llamar("listarPacientes", json!([{ "centroTipo": "casa" }])),
        Some(COD_ARGUMENTOS),
        None,
    );
}

#[test]
fn centro_dado_de_baja_no_admite_pacientes_nuevos_pero_quien_ya_estaba_puede_seguir_editandose() {
    let m = farma();
    let c = centro(&m, "Cerrada", "otro");
    let p = bien(pac(&m, json!({ "centroId": id(&c) })));
    bien(m.api().llamar(
        "guardarCentro",
        json!([{ "id": id(&c), "nombre": "Cerrada", "activo": false }]),
    ));
    bien(pac(
        &m,
        json!({ "id": id(&p), "centroId": id(&c), "notas": "edición" }),
    ));
    mal(
        pac(&m, json!({ "nombre": "Otro", "centroId": id(&c) })),
        Some("VALIDACION"),
        Some("dado de baja"),
    );
    bien(pac(&m, json!({ "id": id(&p), "centroId": null })));
    mal(
        pac(&m, json!({ "id": id(&p), "centroId": id(&c) })),
        Some("VALIDACION"),
        Some("dado de baja"),
    );
    mal(
        pac(&m, json!({ "nombre": "Z", "centroId": 999 })),
        Some("VALIDACION"),
        Some("no existe"),
    );
}

#[test]
fn cambiar_el_origen_de_un_paciente_queda_auditado_antes_y_despues() {
    let m = farma();
    let c = centro(&m, "Sol", "residencia_mayores");
    let p = bien(pac(&m, json!({})));
    bien(pac(
        &m,
        json!({ "id": id(&p), "centroId": id(&c), "habitacion": "4" }),
    ));
    let aud = m.t.auditadas.borrow();
    let a = aud
        .iter()
        .rev()
        .find(|x| x.entidad == "paciente" && x.accion == "modificar")
        .unwrap();
    assert_eq!(a.antes.as_ref().unwrap()["centroId"], Value::Null);
    assert_eq!(a.despues.as_ref().unwrap()["centroId"], json!(id(&c)));
}

#[test]
fn resumen_de_origen_solo_pacientes_activos_individuales_por_tipo_y_por_centro() {
    let m = farma();
    let r = centro(&m, "Sol", "residencia_mayores");
    let mm = centro(&m, "Mente", "salud_mental");
    centro(&m, "Vacía", "hospital");
    for (n, c) in [
        ("A", None),
        ("A2", None),
        ("B", Some(&r)),
        ("B2", Some(&r)),
        ("C", Some(&mm)),
    ] {
        bien(pac(&m, json!({ "nombre": n, "centroId": c.map(id) })));
    }
    let baja = bien(pac(&m, json!({ "nombre": "D", "centroId": id(&r) })));
    bien(
        m.api()
            .llamar("darDeBajaPaciente", json!([id(&baja), "Traslado", "baja"])),
    );
    let res = bien(m.api().llamar("resumenOrigen", json!([])));
    assert_eq!(res["total"], 5);
    assert_eq!(res["individuales"], 2);
    let t = |x: &str| {
        res["porTipo"]
            .as_array()
            .unwrap()
            .iter()
            .find(|p| p["tipo"] == x)
            .unwrap()
            .clone()
    };
    assert_eq!(
        json!([
            t("residencia_mayores")["pacientes"],
            t("residencia_mayores")["centros"]
        ]),
        json!([2, 1])
    );
    assert_eq!(t("salud_mental")["pacientes"], 1);
    assert_eq!(t("hospital")["pacientes"], 0);
    assert_eq!(t("hospital")["centros"], 1);
    let por_centro: Vec<Value> = res["porCentro"]
        .as_array()
        .unwrap()
        .iter()
        .map(|x| json!([x["nombre"], x["pacientes"]]))
        .collect();
    assert_eq!(
        por_centro,
        vec![json!(["Sol", 2]), json!(["Mente", 1]), json!(["Vacía", 0])]
    );
}

#[test]
fn sin_sesion_los_metodos_nuevos_fallan() {
    let m = montar(None);
    mal(
        m.api().llamar("resumenOrigen", json!([])),
        Some("SIN_SESION"),
        None,
    );
    mal(
        m.api().llamar(
            "obtenerOCrearCentro",
            json!([{ "nombre": "X", "tipo": "otro" }]),
        ),
        Some("SIN_SESION"),
        None,
    );
}
