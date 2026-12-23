//! Partes de preparación y documentos de `tests/correcciones-funcionales.test.ts` (puntos 1, 6, 7, 9, 16, 17 y 20).

use super::p_documentos::{rep, rep_con};
use super::*;
use crate::contrato::{
    CalidadFirmante, FirmanteEntrada, OpcionesRegistroDocumento, OpcionesValidacion,
};

fn eval(t: &ContextoPruebas, p: &CrearPreparacionParams) -> Value {
    json(&ok(ciclo::evaluar_preparacion(t, Some(&p.evaluacion))))
}

fn desconfirmar(t: &ContextoPruebas) {
    t.bd.exec("UPDATE medicamento SET descripcion_estado='propuesta' WHERE cn = '654321'")
        .unwrap();
}

fn reconfirmar(t: &ContextoPruebas) {
    t.bd.exec("UPDATE medicamento SET descripcion_estado='confirmada' WHERE cn = '654321'")
        .unwrap();
}

fn todas_restantes(t: &ContextoPruebas) -> Vec<f64> {
    let mut st =
        t.bd.prepare("SELECT unidades_restantes FROM envase ORDER BY id")
            .unwrap();
    st.query_map([], |r| r.get(0))
        .unwrap()
        .map(|x| x.unwrap())
        .collect()
}

fn alergia(t: &ContextoPruebas, d: &str, vigente: i64) {
    t.bd.run(
        "INSERT INTO salud_dato(paciente_id, tipo, descripcion, vigente, registrado_por) VALUES (1,'alergia',?,?,?)",
        rusqlite::params![d, vigente, uid(t, RolUsuario::Farmaceutico)],
    )
    .unwrap();
}

#[test]
fn p1_con_la_descripcion_sin_confirmar_bloquea_y_no_se_guarda_ni_prepara_ni_valida() {
    let t = montar_f();
    assert_eq!(eval(&t, &params())["bloqueos"], serde_json::json!([]));
    desconfirmar(&t);
    let e = eval(&t, &params());
    assert_eq!(e["validable"], false);
    let b = e["bloqueos"]
        .as_array()
        .unwrap()
        .iter()
        .find(|b| b["codigo"] == "DESCRIPCION_FISICA_SIN_CONFIRMAR")
        .unwrap()
        .clone();
    let txt = b["texto"].as_str().unwrap();
    assert!(
        txt.contains("654321") && txt.contains("descripción física no está confirmada"),
        "{txt}"
    );
    let f = ko(ciclo::crear_preparacion(&t, Some(&params())));
    assert_eq!(f.codigo, "BLOQUEOS");
    assert!(f.mensaje.contains("descripción física"));
    assert_eq!(cuenta(&t, "preparacion"), 0);
    reconfirmar(&t);
    let b = prep(&t);
    desconfirmar(&t);
    let f = ko(ciclo::marcar_preparada(&t, b.id as f64));
    assert_eq!(f.codigo, "BLOQUEOS");
    assert!(f.mensaje.contains("descripción física"));
    reconfirmar(&t);
    let p = ok(ciclo::marcar_preparada(&t, b.id as f64));
    desconfirmar(&t);
    let f = ko(ciclo::validar_preparacion(&t, p.id as f64, None));
    assert_eq!(f.codigo, "BLOQUEOS");
    assert!(f.mensaje.contains("descripción física"));
    assert_eq!(todas_restantes(&t), [28.0, 30.0], "no se descuenta nada");
    reconfirmar(&t);
    assert_eq!(
        json(&ok(ciclo::validar_preparacion(&t, p.id as f64, None)))["estado"],
        "validado"
    );
}

#[test]
fn p1_confirmada_con_la_descripcion_en_blanco_tampoco_vale() {
    let t = montar_f();
    t.bd.exec("UPDATE medicamento SET descripcion_fisica = '   ' WHERE cn = '123456'")
        .unwrap();
    assert!(codigos(&eval(&t, &params()), "bloqueos")
        .contains(&"DESCRIPCION_FISICA_SIN_CONFIRMAR".to_string()));
    t.bd.exec("UPDATE tratamiento SET finalizado_en = '2026-11-01T00:00:00Z' WHERE id = 2")
        .unwrap();
    assert!(!codigos(&eval(&t, &params()), "bloqueos")
        .contains(&"DESCRIPCION_FISICA_SIN_CONFIRMAR".to_string()));
}

#[test]
fn p9_evaluar_avisa_o_bloquea_si_ya_hay_una_preparacion_vigente_del_mismo_periodo() {
    let t = montar_f();
    let b = prep(&t);
    let con_borrador = eval(&t, &params());
    assert!(codigos(&con_borrador, "avisos").contains(&"BORRADOR_SOLAPADO".to_string()));
    assert!(!codigos(&con_borrador, "bloqueos").contains(&"PERIODO_SOLAPADO".to_string()));
    let p = ok(ciclo::marcar_preparada(&t, b.id as f64));
    let e = eval(&t, &con("2026-11-05", 7.0));
    assert_eq!(e["validable"], false);
    let txt = e["bloqueos"]
        .as_array()
        .unwrap()
        .iter()
        .find(|x| x["codigo"] == "PERIODO_SOLAPADO")
        .unwrap()["texto"]
        .as_str()
        .unwrap()
        .to_string();
    assert!(
        txt.contains(&crate::preparacion::util::codigo_corto(&p.id_publico))
            && txt.contains("blíster preparado, sin validar")
            && !txt.contains("nº")
            && txt.contains("03/11/2026 al 09/11/2026"),
        "{txt}"
    );
    let f = ko(ciclo::crear_preparacion(&t, Some(&con("2026-11-05", 7.0))));
    assert_eq!(f.codigo, "PERIODO_SOLAPADO");
    assert!(f.mensaje.contains("solapa"));
    assert!(!codigos(&eval(&t, &con("2026-11-10", 3.0)), "bloqueos")
        .contains(&"PERIODO_SOLAPADO".to_string()));
    let propia = json(&ok(ciclo::obtener_preparacion(&t, p.id as f64)))["evaluacion"].clone();
    assert!(!codigos(&propia, "bloqueos").contains(&"PERIODO_SOLAPADO".to_string()));
    assert_eq!(
        json(&ok(ciclo::validar_preparacion(&t, p.id as f64, None)))["estado"],
        "validado"
    );
}

#[test]
fn p20_crear_preparacion_rechaza_una_fecha_de_preparacion_futura() {
    let t = montar_f();
    let mut futura = params();
    futura.evaluacion.fecha_preparacion = "2026-11-03".into();
    let f = ko(ciclo::crear_preparacion(&t, Some(&futura)));
    assert_eq!(f.codigo, "FECHA_PREPARACION_FUTURA");
    assert!(f.mensaje.contains("futura"));
    assert!(
        codigos(&eval(&t, &futura), "bloqueos").contains(&"FECHA_PREPARACION_FUTURA".to_string())
    );
    assert_eq!(cuenta(&t, "preparacion"), 0);
    assert_eq!(json(&prep(&t))["estado"], "borrador");
}

#[test]
fn p17_una_alergia_que_coincide_avisa_y_obliga_a_confirmacion_para_validar() {
    let t = montar(Some(RolUsuario::Tecnico), true);
    alergia(&t, "Alergia a la metformina", 1);
    let e = eval(&t, &params());
    let aviso = e["avisos"]
        .as_array()
        .unwrap()
        .iter()
        .find(|a| a["codigo"] == "POSIBLE_ALERGIA")
        .unwrap()["texto"]
        .as_str()
        .unwrap()
        .to_string();
    assert!(aviso.to_lowercase().contains("posible alergia"));
    assert!(aviso.contains("Metformina 850 mg"));
    assert!(codigos(&e, "bloqueos").contains(&"ALERGIA_SIN_CONFIRMAR".to_string()));
    let mut conf = params();
    conf.evaluacion.confirmar_alergias = Some(true);
    let b = prep_con(&t, &conf);
    assert!(
        codigos(&eval(&t, &conf), "bloqueos").contains(&"ALERGIA_SIN_CONFIRMAR".to_string()),
        "un técnico no confirma"
    );
    let p = ok(ciclo::marcar_preparada(&t, b.id as f64));
    usar(&t, RolUsuario::Farmaceutico);
    let f = ko(ciclo::validar_preparacion(&t, p.id as f64, None));
    assert_eq!(f.codigo, "BLOQUEOS");
    assert!(
        f.mensaje.contains("posible alergia sin confirmar"),
        "{}",
        f.mensaje
    );
    assert_eq!(todas_restantes(&t), [28.0, 30.0]);
    let o = OpcionesValidacion {
        confirmar_alergias: Some(true),
        validador_id: None,
        aceptar_omisiones: None,
    };
    assert_eq!(
        json(&ok(ciclo::validar_preparacion(&t, p.id as f64, Some(&o))))["estado"],
        "validado"
    );
    let au = t.auditadas.borrow();
    let m = au
        .iter()
        .find(|x| x.accion == "validar")
        .unwrap()
        .motivo
        .clone()
        .unwrap_or_default();
    assert!(m.contains("posible alergia revisada y confirmada por el farmacéutico"));
    assert!(m.contains("Metformina 850 mg"));
}

#[test]
fn p17_sin_coincidencia_no_hay_aviso_una_no_vigente_no_cuenta_el_aviso_permanece() {
    let t = montar_f();
    alergia(&t, "Penicilinas", 1);
    alergia(&t, "Metformina", 0);
    let e = eval(&t, &params());
    assert!(!codigos(&e, "avisos").contains(&"POSIBLE_ALERGIA".to_string()));
    assert!(!codigos(&e, "bloqueos").contains(&"ALERGIA_SIN_CONFIRMAR".to_string()));
    alergia(&t, "alérgico al ENALAPRIL", 1);
    let mut conf = params();
    conf.evaluacion.confirmar_alergias = Some(true);
    let c = eval(&t, &conf);
    assert!(c["avisos"]
        .as_array()
        .unwrap()
        .iter()
        .any(|a| a["codigo"] == "POSIBLE_ALERGIA"
            && a["texto"].as_str().unwrap().contains("Enalapril")));
    assert!(!codigos(&c, "bloqueos").contains(&"ALERGIA_SIN_CONFIRMAR".to_string()));
}

#[test]
fn p7_lo_que_falta_dice_de_que_entidad_es_y_el_error_de_registro_tambien() {
    let t = montar_f();
    t.bd.exec("DELETE FROM documento_firmado").unwrap();
    t.bd.exec("UPDATE paciente SET dni_nie = NULL, fecha_nacimiento = NULL WHERE id = 1")
        .unwrap();
    t.bd.exec("UPDATE farmacia SET nif = NULL WHERE id = 1")
        .unwrap();
    let sin_dni = FirmanteEntrada {
        nombre: "Pedro López".into(),
        dni_nie: None,
        calidad: CalidadFirmante::RepresentanteLegal,
        contacto_id: None,
    };
    let v = ok(documentos::vista_documento(
        &t,
        "consentimiento_spd",
        1.0,
        Some(&sin_dni),
    ));
    let det = v.faltan_detalle.clone().unwrap();
    let de = |r: &str| det.iter().find(|f| f.ruta == r).cloned().unwrap();
    assert_eq!(
        json(&de("paciente.dni_nie")),
        serde_json::json!({ "ruta": "paciente.dni_nie", "entidad": "paciente", "campo": "dni_nie", "etiqueta": "DNI/NIE del paciente" })
    );
    let info = ok(documentos::vista_documento(
        &t,
        "info_rgpd",
        1.0,
        Some(&rep()),
    ));
    assert_eq!(
        json(
            &info
                .faltan_detalle
                .unwrap()
                .iter()
                .find(|f| f.ruta == "farmacia.nif")
                .unwrap()
                .entidad
        ),
        "farmacia"
    );
    assert_eq!(json(&de("firmante.dni_nie").entidad), "firmante");
    assert_eq!(
        det.iter().map(|f| f.ruta.clone()).collect::<Vec<_>>(),
        v.faltan
    );
    let f = ko(documentos::registrar_firmado(
        &t,
        "consentimiento_spd",
        1.0,
        Some(&sin_dni),
        None,
    ));
    assert_eq!(f.codigo, "DOCUMENTO_INCOMPLETO");
    assert!(
        f.mensaje.contains("paciente: DNI/NIE del paciente"),
        "{}",
        f.mensaje
    );
    assert!(f.mensaje.contains("firmante: DNI/NIE del firmante"));
}

#[test]
fn p6_el_dpd_es_opcional_sin_el_no_impide_registrar_con_el_se_imprime() {
    let t = montar_f();
    t.bd.exec("DELETE FROM documento_firmado").unwrap();
    t.bd.exec("UPDATE farmacia SET rgpd_dpd = NULL WHERE id = 1")
        .unwrap();
    let v = ok(documentos::vista_documento(
        &t,
        "info_rgpd",
        1.0,
        Some(&rep()),
    ));
    assert!(!v.faltan.contains(&"farmacia.rgpd_dpd".to_string()));
    assert!(!v.texto.contains("⟦farmacia.rgpd_dpd⟧"));
    let norm = v.texto.split_whitespace().collect::<Vec<_>>().join(" ");
    assert!(norm.contains("Delegado/a de protección de datos: no designado (la farmacia no ha designado delegado de protección de datos; para consultas y para ejercer sus derechos, utilice el contacto indicado)"));
    assert!(
        ok(documentos::registrar_firmado(
            &t,
            "info_rgpd",
            1.0,
            Some(&rep()),
            None
        ))
        .id > 0
    );
    t.bd.exec("UPDATE farmacia SET rgpd_dpd = 'Ana DPD' WHERE id = 1")
        .unwrap();
    let con = ok(documentos::vista_documento(
        &t,
        "info_rgpd",
        1.0,
        Some(&rep()),
    ))
    .texto
    .split_whitespace()
    .collect::<Vec<_>>()
    .join(" ");
    assert!(con.contains("Delegado/a de protección de datos: Ana DPD."));
    t.bd.exec(
        "UPDATE farmacia SET rgpd_dpd = NULL, rgpd_contacto = NULL, email = NULL WHERE id = 1",
    )
    .unwrap();
    assert!(ok(documentos::vista_documento(
        &t,
        "info_rgpd",
        1.0,
        Some(&rep())
    ))
    .faltan
    .contains(&"farmacia.rgpd_contacto".to_string()));
}

#[test]
fn p16_una_segunda_firma_vigente_se_rechaza_sustituir_con_motivo_versiona() {
    let t = montar_f();
    t.bd.exec("DELETE FROM documento_firmado").unwrap();
    let reg = |f: &FirmanteEntrada, o: Option<&OpcionesRegistroDocumento>| {
        documentos::registrar_firmado(&t, "consentimiento_spd", 1.0, Some(f), o)
    };
    let primera = ok(reg(&rep(), None)).id;
    let f = ko(reg(&rep(), None));
    assert_eq!(f.codigo, "DOCUMENTO_YA_FIRMADO");
    assert!(f.mensaje.contains(&format!("nº {primera}")));
    let n = || -> i64 {
        t.bd.query_row("SELECT count(*) FROM documento_firmado d JOIN plantilla_documento p ON p.id = d.plantilla_id WHERE p.codigo = 'consentimiento_spd' AND d.paciente_id = 1 AND d.firmante <> 'Ana López Pérez'", [], |r| r.get(0)).unwrap()
    };
    assert_eq!(n(), 1);
    assert_eq!(
        ko(reg(
            &rep(),
            Some(&OpcionesRegistroDocumento {
                sustituir: Some(true),
                motivo: None
            })
        ))
        .codigo,
        "VALIDACION"
    );
    assert_eq!(
        ko(reg(
            &rep(),
            Some(&OpcionesRegistroDocumento {
                sustituir: Some(true),
                motivo: Some("no".into())
            })
        ))
        .codigo,
        "VALIDACION"
    );
    assert_eq!(n(), 1);
    let marta = FirmanteEntrada {
        nombre: "Marta López".into(),
        ..rep()
    };
    let segunda = ok(reg(
        &marta,
        Some(&OpcionesRegistroDocumento {
            sustituir: Some(true),
            motivo: Some("Cambia el representante legal".into()),
        }),
    ))
    .id;
    let (r1, m1): (Option<String>, Option<String>) =
        t.bd.query_row(
            "SELECT revocado_en, motivo_revocacion FROM documento_firmado WHERE id = ?",
            [primera],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap();
    let r2: Option<String> =
        t.bd.query_row(
            "SELECT revocado_en FROM documento_firmado WHERE id = ?",
            [segunda],
            |r| r.get(0),
        )
        .unwrap();
    assert!(r1.is_some());
    assert!(m1
        .unwrap_or_default()
        .contains("Sustituida por una firma nueva: Cambia el representante legal"));
    assert_eq!(r2, None);
    assert!(t.auditadas.borrow().iter().any(|a| a.accion == "revocar"
        && a.entidad == "documento_firmado"
        && a.entidad_id.as_deref() == Some(primera.to_string().as_str())));
    ok(documentos::revocar(&t, segunda as f64, "Baja del servicio"));
    assert!(ok(reg(&rep(), None)).id > segunda);
}

#[test]
fn p16_version_nueva_se_firma_sin_sustituir_autorizacion_por_persona_recibi_se_repite() {
    let t = montar_f();
    t.bd.exec("DELETE FROM documento_firmado").unwrap();
    let reg =
        |c: &str, f: &FirmanteEntrada| documentos::registrar_firmado(&t, c, 1.0, Some(f), None);
    ok(reg("info_rgpd", &rep()));
    t.bd.exec("INSERT INTO plantilla_documento(codigo,version,titulo,cuerpo,vigente) VALUES ('info_rgpd',2,'Nueva','Texto {{documento.version}}',1)").unwrap();
    assert!(
        ok(reg("info_rgpd", &rep())).id > 0,
        "versión 2: otra firma, no es un duplicado"
    );
    assert_eq!(ko(reg("info_rgpd", &rep())).codigo, "DOCUMENTO_YA_FIRMADO");
    t.bd.exec("INSERT INTO contacto(id, paciente_id, tipo, nombre, dni_nie, parentesco, telefono, autorizado_recoger) VALUES (1,1,'familiar','Luis Gil','87654321X','hijo','600111222',1)").unwrap();
    t.bd.exec("INSERT INTO contacto(id, paciente_id, tipo, nombre, dni_nie, parentesco, telefono, autorizado_recoger) VALUES (2,1,'familiar','Eva Gil','12312312A','hija','600111333',1)").unwrap();
    ok(reg("autorizacion_terceros", &rep_con(1.0)));
    ok(reg("autorizacion_terceros", &rep_con(2.0)));
    assert_eq!(
        ko(reg("autorizacion_terceros", &rep_con(1.0))).codigo,
        "DOCUMENTO_YA_FIRMADO"
    );
    ok(reg("recibi_devolucion", &rep()));
    ok(reg("recibi_devolucion", &rep()));
}
