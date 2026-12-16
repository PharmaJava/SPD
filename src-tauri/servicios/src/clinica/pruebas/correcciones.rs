//! Partes de clínica base de `tests/correcciones-funcionales.test.ts` (2, 3, 4, 10, 11) y de
//! `tests/consentimientos-opcionales.test.ts` (panel «Hoy» y lista de pacientes con documento gestionado).

use rusqlite::params;
use serde_json::{json, Value};
use spd_dominio::calendario_pauta::pauta_vigente_en;
use spd_dominio::entrada_envase::MAX_UNIDADES_ENVASE;

use super::clinica_base::{crear_med, id};
use super::clinica_base_clinico::{gp, trat};
use super::*;
use crate::clinica::pautas::{cargar_pautas, pauta_a_dominio};

fn nuevo_pac(m: &Montaje, extra: Value) -> ResultadoSpd<Value> {
    let mut base = json!({ "nombre": "Ana", "apellido1": "López", "apellido2": "Ruiz", "necesitaBraille": false, "letraGrande": false });
    for (k, v) in extra.as_object().cloned().unwrap_or_default() {
        base[k] = v;
    }
    m.api().llamar("guardarPaciente", json!([base]))
}

struct ConEnvases {
    m: Montaje,
    p: Value,
    tr: Value,
}

fn con_envases() -> ConEnvases {
    let m = farma();
    let p = bien(nuevo_pac(&m, json!({})));
    crear_med(&m, json!({}));
    let tr = trat(&m, id(&p), json!({}));
    ConEnvases { m, p, tr }
}

impl ConEnvases {
    fn caja(&self, extra: Value) -> Value {
        let mut base = json!({ "pacienteId": id(&self.p), "cn": "712729", "lote": "L1", "caducidad": "2027-12-31", "unidades": 30 });
        for (k, v) in extra.as_object().cloned().unwrap_or_default() {
            base[k] = v;
        }
        bien(self.m.api().llamar("registrarEnvase", json!([base])))
    }
    fn cuenta(&self) -> i64 {
        self.m.n("SELECT count(*) FROM envase")
    }
}

fn tiene(v: &Value, campo: &str, codigo: &str) -> bool {
    v[campo]
        .as_array()
        .unwrap()
        .iter()
        .any(|a| a["codigo"] == codigo)
}

#[test]
fn c2_una_caja_identica_se_rechaza_sin_confirmacion_explicita_con_ella_se_admite_como_otra_caja() {
    let e = con_envases();
    let primera = e.caja(json!({}));
    assert!(primera["envaseId"].as_i64().is_some());
    let otra = bien(e.m.api().llamar("comprobarEntradaEnvase", json!([{ "pacienteId": id(&e.p), "cn": "712729", "lote": "L9", "caducidad": "2027-12-31", "unidades": 30 }])));
    assert!(!tiene(&otra, "atencion", "POSIBLE_DUPLICADO"));
    let c = bien(e.m.api().llamar("comprobarEntradaEnvase", json!([{ "pacienteId": id(&e.p), "cn": "712729", "lote": "L1", "caducidad": "2027-12-31", "unidades": 30 }])));
    assert_eq!(c["ok"], true);
    assert!(tiene(&c, "atencion", "POSIBLE_DUPLICADO"));
    let dup = e.caja(json!({}));
    assert_eq!(dup["ok"], false);
    assert!(dup.get("envaseId").is_none());
    assert!(dup["bloqueos"]
        .as_array()
        .unwrap()
        .iter()
        .any(|x| x["codigo"] == "POSIBLE_DUPLICADO"
            && (x["texto"].as_str().unwrap().contains("doble registro")
                || x["texto"].as_str().unwrap().contains("OTRA caja"))));
    assert_eq!(e.cuenta(), 1);
    let segunda = e.caja(json!({ "confirmarDuplicado": true }));
    assert_eq!(segunda["ok"], true);
    assert!(segunda["envaseId"].as_i64().is_some() && segunda["envaseId"] != primera["envaseId"]);
    assert_eq!(e.cuenta(), 2);
    let motivo =
        e.m.t
            .auditadas
            .borrow()
            .iter()
            .rev()
            .find(|a| a.entidad == "envase" && a.accion == "crear")
            .and_then(|a| a.motivo.clone())
            .unwrap_or_default();
    assert!(motivo.contains("otra caja física"));
    assert_eq!(e.caja(json!({ "unidades": 28 }))["ok"], true);
    assert_eq!(e.caja(json!({ "lote": "L2" }))["ok"], true);
    assert_eq!(e.caja(json!({ "caducidad": "2028-01-31" }))["ok"], true);
    assert_eq!(e.cuenta(), 5);
}

#[test]
fn c2_con_numeros_de_serie_distintos_son_cajas_distintas_una_caja_antigua_ya_cerrada_no_cuenta_como_duplicado(
) {
    let e = con_envases();
    assert_eq!(e.caja(json!({ "numeroSerie": "S1" }))["ok"], true);
    assert_eq!(
        e.caja(json!({ "numeroSerie": "S2" }))["ok"],
        true,
        "otro nº de serie: otra caja, sin duda"
    );
    assert_eq!(
        e.caja(json!({ "numeroSerie": "S1" }))["ok"],
        false,
        "mismo nº de serie: duplicado"
    );
    e.m.bd()
        .run(
            "UPDATE envase SET estado = 'agotado', recibido_en = '2026-09-01T10:00:00Z'",
            [],
        )
        .unwrap();
    assert_eq!(e.caja(json!({ "lote": "L7" }))["ok"], true);
    assert_eq!(e.caja(json!({ "lote": "L7" }))["ok"], false);
    e.m.bd().run("UPDATE envase SET estado = 'agotado', recibido_en = '2026-09-01T10:00:00Z' WHERE lote = 'L7'", []).unwrap();
    assert_eq!(e.caja(json!({ "lote": "L7" }))["ok"], true);
}

#[test]
fn c4_unidades_de_una_caja_enteras_mayor_que_1_y_hasta_9999_avisa_si_superan_el_formato_del_envase()
{
    let e = con_envases();
    for (u, codigo) in [
        (0.0, "UNIDADES_INVALIDAS"),
        (-5.0, "UNIDADES_INVALIDAS"),
        (0.5, "UNIDADES_NO_ENTERAS"),
        (10.25, "UNIDADES_NO_ENTERAS"),
        (0.3, "UNIDADES_NO_MULTIPLO"),
        (10000.0, "UNIDADES_EXCESIVAS"),
        (1_000_000.0, "UNIDADES_EXCESIVAS"),
    ] {
        let r = e.caja(json!({ "unidades": u, "lote": format!("X{u}") }));
        assert_eq!(r["ok"], false, "{u}");
        assert!(tiene(&r, "bloqueos", codigo), "{u}: {}", r["bloqueos"]);
    }
    assert_eq!(e.cuenta(), 0);
    assert_eq!(e.caja(json!({ "unidades": 1, "lote": "U1" }))["ok"], true);
    let grande = e.caja(json!({ "unidades": 60, "lote": "G60" }));
    assert_eq!(grande["ok"], true);
    assert!(grande["atencion"]
        .as_array()
        .unwrap()
        .iter()
        .any(|a| a["codigo"] == "UNIDADES_SUPERAN_FORMATO"
            && a["texto"].as_str().unwrap().contains("50")));
    assert!(!tiene(
        &e.caja(json!({ "unidades": 50, "lote": "G50" })),
        "atencion",
        "UNIDADES_SUPERAN_FORMATO"
    ));
    assert_eq!(
        e.caja(json!({ "unidades": MAX_UNIDADES_ENVASE, "lote": "TOPE" }))["ok"],
        true
    );
}

fn pauta1(u: f64, extra: Value) -> Value {
    let mut b = json!({ "vigenteDesde": "2026-11-01", "patron": "diario", "origen": "receta", "dosis": [{ "momentoId": 1, "unidades": u }] });
    for (k, v) in extra.as_object().cloned().unwrap_or_default() {
        b[k] = v;
    }
    b
}

#[test]
fn c4_guardar_pauta_rechaza_1000_comprimidos_por_toma_0_y_no_multiplos_de_0_25_acepta_10_y_0_25() {
    let e = con_envases();
    let t = id(&e.tr);
    for u in [1000.0, 11.0, 10.25, 0.0, -1.0, 0.3] {
        mal(
            gp(&e.m, t, pauta1(u, json!({}))),
            Some("VALIDACION"),
            Some("Pauta no válida"),
        );
    }
    assert_eq!(
        bien(gp(&e.m, t, pauta1(0.25, json!({}))))["pautas"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    assert_eq!(
        bien(gp(
            &e.m,
            t,
            pauta1(10.0, json!({ "vigenteDesde": "2026-11-05" }))
        ))["pautas"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
}

fn unidades_en(m: &Montaje, t: i64, dia: &str) -> Option<f64> {
    let dominio: Vec<_> = cargar_pautas(m.bd(), &[t])
        .unwrap()
        .remove(&t)
        .unwrap()
        .iter()
        .map(pauta_a_dominio)
        .collect();
    pauta_vigente_en(&dominio, dia)
        .unwrap()
        .map(|p| p.dosis[0].unidades)
}

#[test]
fn c3_una_pauta_erronea_del_mismo_dia_se_corrige_con_origen_correccion_la_sustituye_queda_en_el_historial_y_auditada(
) {
    let e = con_envases();
    let t = id(&e.tr);
    bien(gp(
        &e.m,
        t,
        pauta1(1.0, json!({ "vigenteDesde": "2026-10-01" })),
    ));
    bien(gp(&e.m, t, pauta1(8.0, json!({}))));
    let msg = mal(
        gp(&e.m, t, pauta1(1.0, json!({}))),
        Some("VALIDACION"),
        Some("Ya existe una versión"),
    );
    assert!(msg.contains("corrección"));
    mal(
        gp(&e.m, t, pauta1(1.0, json!({ "origen": "correccion" }))),
        Some("VALIDACION"),
        None,
    );
    mal(
        gp(
            &e.m,
            t,
            pauta1(
                1.0,
                json!({ "origen": "correccion", "origenDetalle": "ok" }),
            ),
        ),
        Some("VALIDACION"),
        None,
    );
    let r = bien(gp(
        &e.m,
        t,
        pauta1(
            1.0,
            json!({ "origen": "correccion", "origenDetalle": "Error al teclear: eran 1 comprimido, no 8" }),
        ),
    ));
    let ps = r["pautas"].as_array().unwrap();
    assert_eq!(ps.len(), 3, "el historial conserva las tres versiones");
    assert!(r["pautaVigenteTexto"]
        .as_str()
        .unwrap()
        .starts_with("1 desayuno"));
    assert_eq!(
        ps[1]["vigenteHasta"], "2026-11-01",
        "la errónea deja de aplicarse"
    );
    assert_eq!(ps[0]["vigenteHasta"], "2026-10-31");
    assert_eq!(ps[2]["origen"], "correccion");
    assert_eq!(ps[2]["vigenteHasta"], Value::Null);
    for dia in ["2026-11-01", "2026-11-02", "2026-12-30", "2026-10-15"] {
        assert_eq!(unidades_en(&e.m, t, dia), Some(1.0), "{dia}");
    }
    let aud = e.m.t.auditadas.borrow();
    let a = aud
        .iter()
        .find(|x| {
            x.entidad == "pauta_version"
                && x.motivo
                    .as_deref()
                    .is_some_and(|m| m.contains("Corregida por la versión 3"))
        })
        .unwrap();
    assert!(a.motivo.as_deref().unwrap().contains("Error al teclear"));
    assert_eq!(a.despues.as_ref().unwrap()["vigenteHasta"], "2026-11-01");
    assert!(aud.iter().any(|x| x.entidad == "pauta_version"
        && x.accion == "crear"
        && x.despues.as_ref().unwrap()["origen"] == "correccion"));
}

#[test]
fn c3_una_correccion_temporal_no_resucita_la_pauta_erronea_al_terminar_y_no_se_corrige_hacia_atras_una_version_posterior(
) {
    let e = con_envases();
    let t = id(&e.tr);
    bien(gp(&e.m, t, pauta1(8.0, json!({}))));
    bien(gp(
        &e.m,
        t,
        pauta1(
            2.0,
            json!({ "origen": "correccion", "origenDetalle": "Pauta corregida", "vigenteHasta": "2026-11-10" }),
        ),
    ));
    assert_eq!(unidades_en(&e.m, t, "2026-11-05"), Some(2.0));
    assert_eq!(
        unidades_en(&e.m, t, "2026-11-12"),
        None,
        "tras la temporal no vuelve la errónea"
    );
    let f = con_envases();
    let t = id(&f.tr);
    bien(gp(&f.m, t, pauta1(1.0, json!({}))));
    bien(gp(
        &f.m,
        t,
        pauta1(2.0, json!({ "vigenteDesde": "2026-11-10" })),
    ));
    mal(
        gp(
            &f.m,
            t,
            pauta1(
                3.0,
                json!({ "vigenteDesde": "2026-11-05", "origen": "correccion", "origenDetalle": "motivo válido" }),
            ),
        ),
        Some("VALIDACION"),
        Some("Ya existe una versión"),
    );
}

#[test]
fn c10_un_paciente_con_el_mismo_nombre_apellidos_y_fecha_de_nacimiento_avisa_y_no_bloquea() {
    let m = farma();
    let datos = json!({ "nombre": "María", "apellido1": "García", "apellido2": "Ruiz", "fechaNacimiento": "1950-05-05" });
    let con = |extra: Value| {
        let mut d = datos.clone();
        for (k, v) in extra.as_object().cloned().unwrap() {
            d[k] = v;
        }
        bien(nuevo_pac(&m, d))
    };
    let a = con(json!({}));
    assert!(a.get("avisos").is_none());
    let dup = con(json!({ "nombre": "MARIA", "apellido1": "garcia" }));
    assert_ne!(dup["id"], a["id"]);
    let aviso = dup["avisos"][0].as_str().unwrap_or("");
    assert!(
        aviso.starts_with("Posible paciente duplicado")
            && aviso.contains(&format!("nº {}", id(&a))),
        "{aviso}"
    );
    assert!(
        con(json!({ "fechaNacimiento": "1950-05-06" }))
            .get("avisos")
            .is_none(),
        "otra fecha: otra persona"
    );
    assert!(con(json!({ "apellido2": "Pérez" })).get("avisos").is_none());
    assert!(bien(nuevo_pac(
        &m,
        json!({ "nombre": "Sin", "apellido1": "Fecha" })
    ))
    .get("avisos")
    .is_none());
    assert!(
        bien(nuevo_pac(
            &m,
            json!({ "nombre": "Sin", "apellido1": "Fecha" })
        ))
        .get("avisos")
        .is_none(),
        "sin fecha no hay base para avisar"
    );
    let mut otra_vez = dup.clone();
    otra_vez["necesitaBraille"] = json!(false);
    otra_vez["letraGrande"] = json!(false);
    assert!(
        !bien(m.api().llamar("guardarPaciente", json!([otra_vez])))["avisos"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    let aud = m.t.auditadas.borrow();
    let creados: Vec<_> = aud
        .iter()
        .filter(|x| x.entidad == "paciente" && x.accion == "crear")
        .collect();
    assert!(creados[1]
        .motivo
        .as_deref()
        .unwrap_or("")
        .contains("duplicado"));
}

#[test]
fn c11_nacimiento_verosimil_dni_nie_con_formato_sin_validar_la_letra_cp_de_5_cifras() {
    let m = farma();
    for f in ["1850-01-01", "1899-12-31", "2026-11-03", "0001-01-01"] {
        mal(
            nuevo_pac(&m, json!({ "fechaNacimiento": f })),
            Some("VALIDACION"),
            None,
        );
    }
    assert_eq!(
        bien(nuevo_pac(
            &m,
            json!({ "fechaNacimiento": "1900-01-01", "nombre": "A1" })
        ))["fechaNacimiento"],
        "1900-01-01"
    );
    for dni in [
        "ABC",
        "1234567",
        "123456789",
        "12345678",
        "1234567Z",
        "X12345678",
        "W1234567A",
        "12.345.678-ZZ",
    ] {
        mal(
            nuevo_pac(&m, json!({ "dniNie": dni })),
            Some("VALIDACION"),
            Some("DNI/NIE"),
        );
    }
    assert_eq!(
        bien(nuevo_pac(
            &m,
            json!({ "dniNie": "12.345.678-z", "nombre": "D1" })
        ))["dniNie"],
        "12345678Z"
    );
    assert_eq!(
        bien(nuevo_pac(
            &m,
            json!({ "dniNie": "x1234567l", "nombre": "D2" })
        ))["dniNie"],
        "X1234567L"
    );
    assert_eq!(
        bien(nuevo_pac(
            &m,
            json!({ "dniNie": "12345678A", "nombre": "D3" })
        ))["dniNie"],
        "12345678A",
        "la letra de control NO se valida"
    );
    for cp in ["4100", "410011", "abcde", "41 001"] {
        mal(
            nuevo_pac(&m, json!({ "codigoPostal": cp })),
            Some("VALIDACION"),
            None,
        );
    }
    assert_eq!(
        bien(nuevo_pac(
            &m,
            json!({ "codigoPostal": "41001", "nombre": "C1" })
        ))["codigoPostal"],
        "41001"
    );
    let p = bien(nuevo_pac(&m, json!({ "nombre": "P" })));
    mal(m.api().llamar("guardarContacto", json!([{ "pacienteId": id(&p), "tipo": "familiar", "nombre": "Luis", "dniNie": "xx", "autorizadoRecoger": false }])), Some("VALIDACION"), None);
    bien(m.api().llamar("guardarContacto", json!([{ "pacienteId": id(&p), "tipo": "familiar", "nombre": "Luis", "dniNie": "87654321X", "autorizadoRecoger": false }])));
}

#[test]
fn c11_datos_de_salud_con_fecha_no_futura_y_valores_creibles_peso_funcion_renal() {
    let m = farma();
    let p = bien(nuevo_pac(&m, json!({})));
    let salud = |extra: Value| {
        let mut b =
            json!({ "pacienteId": id(&p), "tipo": "peso", "descripcion": "Peso", "vigente": true });
        for (k, v) in extra.as_object().cloned().unwrap() {
            b[k] = v;
        }
        m.api().llamar("guardarSalud", json!([b]))
    };
    mal(
        salud(json!({ "fecha": "2026-11-03" })),
        Some("VALIDACION"),
        None,
    );
    mal(
        salud(json!({ "fecha": "1850-01-01" })),
        Some("VALIDACION"),
        None,
    );
    assert_eq!(
        bien(salud(json!({ "fecha": "2026-11-02", "valor": "70 kg" })))["valor"],
        "70 kg"
    );
    for v in ["700", "0", "1000 kg", "mucho"] {
        mal(salud(json!({ "valor": v })), Some("VALIDACION"), None);
    }
    assert_eq!(bien(salud(json!({ "valor": "62,5" })))["valor"], "62,5");
    assert_eq!(bien(salud(json!({ "valor": "400" })))["valor"], "400");
    mal(
        salud(json!({ "tipo": "insuficiencia_renal", "descripcion": "FG", "valor": "900 mL/min" })),
        Some("VALIDACION"),
        None,
    );
    assert_eq!(
        bien(salud(
            json!({ "tipo": "insuficiencia_renal", "descripcion": "FG", "valor": "35 mL/min" })
        ))["valor"],
        "35 mL/min"
    );
    assert_eq!(
        bien(salud(
            json!({ "tipo": "insuficiencia_renal", "descripcion": "FG", "valor": "estadio 3b" })
        ))["valor"],
        "estadio 3b"
    );
    assert_eq!(
        bien(salud(
            json!({ "tipo": "alergia", "descripcion": "Penicilina", "valor": "cualquier texto" })
        ))["valor"],
        "cualquier texto"
    );
}

// ───────────── consentimientos-opcionales (partes de clínica base) ─────────────

fn ajustar(m: &Montaje, v: &str) {
    m.bd()
        .run("INSERT INTO ajuste(clave,valor) VALUES ('exigir_consentimientos',?) ON CONFLICT(clave) DO UPDATE SET valor = excluded.valor", [v])
        .unwrap();
}

fn plantilla_consentimiento(m: &Montaje) -> i64 {
    match m.bd().query_row("SELECT id FROM plantilla_documento WHERE codigo = 'consentimiento_spd'", [], |r| r.get(0)) {
        Ok(id) => id,
        Err(_) => m.bd().run("INSERT INTO plantilla_documento(codigo,version,titulo,cuerpo) VALUES ('consentimiento_spd',1,'C','t')", []).unwrap().ultimo_id,
    }
}

fn doc(m: &Montaje, id_publico: &str, pid: i64, gestion: bool) {
    let pl = plantilla_consentimiento(m);
    if gestion {
        m.bd().run(
            "INSERT INTO documento_firmado(id_publico,paciente_id,plantilla_id,firmante,firmante_calidad,firmado_en,texto_impreso,hash_texto,registrado_por,origen,motivo_gestion) VALUES (?,?,?,'sin firma individual','sin_firma','2026-11-02T09:00:00Z','t','h',1,'gestionado_sin_firma','Consentimiento recogido por el centro')",
            params![id_publico, pid, pl],
        ).unwrap();
    } else {
        m.bd().run(
            "INSERT INTO documento_firmado(id_publico,paciente_id,plantilla_id,firmante,firmante_calidad,firmado_en,texto_impreso,hash_texto,registrado_por) VALUES (?,?,?,'Beatriz','paciente','2026-10-01T10:00:00Z','t','h',1)",
            params![id_publico, pid, pl],
        ).unwrap();
    }
}

#[test]
fn panel_hoy_sin_consentimiento_es_bloqueo_si_se_exige_informacion_no_rojo_si_no_con_gestionado_no_sale(
) {
    let m = farma();
    let p1 = bien(nuevo_pac(&m, json!({})));
    for n in ["Beatriz", "Carlos", "Dani"] {
        bien(nuevo_pac(&m, json!({ "nombre": n })));
    }
    let sin = |m: &Montaje| -> Vec<Value> {
        bien(m.api().llamar("panelHoy", json!([])))["tareas"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|x| x["tipo"] == "sin_consentimiento")
            .cloned()
            .collect()
    };
    let t = sin(&m);
    assert!(t.len() >= 4 && t.iter().all(|x| x["gravedad"] == "bloqueo"));
    ajustar(&m, "0");
    let t = sin(&m);
    assert!(
        t.len() >= 4 && t.iter().all(|x| x["gravedad"] == "info"),
        "informativo, no bloqueo"
    );
    assert!(t[0]["texto"].as_str().unwrap().contains("no lo exige"));
    ajustar(&m, "1");
    doc(&m, "gest-1", id(&p1), true);
    assert!(!sin(&m).iter().any(|x| x["pacienteId"] == p1["id"]));
}

#[test]
fn lista_de_pacientes_se_distingue_firmado_de_gestionado_sin_firma() {
    let m = farma();
    let a = bien(nuevo_pac(&m, json!({})));
    let b = bien(nuevo_pac(&m, json!({ "nombre": "Beatriz" })));
    let c = bien(nuevo_pac(&m, json!({ "nombre": "Carlos" })));
    doc(&m, "firmado-real", id(&b), false);
    doc(&m, "gestionado", id(&a), true);
    let l = bien(
        m.api()
            .llamar("listarPacientes", json!([{ "estado": "todos" }])),
    );
    let de = |p: &Value| {
        let x = l
            .as_array()
            .unwrap()
            .iter()
            .find(|x| x["id"] == p["id"])
            .unwrap();
        json!([x["consentimientoSpd"], x["consentimientoGestionado"]])
    };
    assert_eq!(de(&a), json!([true, true]));
    assert_eq!(de(&b), json!([true, false]));
    assert_eq!(de(&c), json!([false, false]));
}
