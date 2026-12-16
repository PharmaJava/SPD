//! `tests/clinica-preparacion-documentos.test.ts` y la parte de servicios de `tests/documento-sin-marca.test.ts`.

use spd_dominio::auditoria::sha256_hex;
use spd_dominio::documentos::{renderizar_documento, VARIABLES_DOCUMENTO};

use super::*;
use crate::contrato::{CalidadFirmante, FirmanteEntrada, VistaDocumento};
use crate::plantillas::plantillas_documentos;

const CODIGOS: [&str; 6] = [
    "autorizacion_terceros",
    "comunicacion_medico",
    "consentimiento_spd",
    "info_rgpd",
    "recibi_devolucion",
    "revocacion",
];

fn montar_docs(rol: Option<RolUsuario>, completo: bool) -> ContextoPruebas {
    let t = crear_contexto_pruebas(rol, FECHA_PRUEBAS);
    if completo {
        t.bd.exec("UPDATE farmacia SET telefono='955 000 000', direccion='Calle Sol 1', municipio='Sevilla', nif='B12345678', email='f@farmacia.test', rgpd_dpd='No designado' WHERE id=1").unwrap();
    }
    t.bd.exec(&format!(
        "INSERT INTO paciente(id,id_publico,nombre,apellido1,apellido2,dni_nie,fecha_nacimiento,direccion,municipio) VALUES (1,'aaaaaaaa-1111-4111-8111-111111111111','Ana','López','Pérez',{},'1940-03-04','Calle Luna 5','Sevilla')",
        if completo { "'12345678Z'" } else { "NULL" }
    ))
    .unwrap();
    t.bd.exec("INSERT INTO contacto(id,paciente_id,tipo,nombre,dni_nie,parentesco,telefono,autorizado_recoger) VALUES (1,1,'cuidador','Luis Gil','87654321X','hijo','600111222',1)").unwrap();
    t
}

pub fn rep() -> FirmanteEntrada {
    FirmanteEntrada {
        nombre: "Pedro López".into(),
        dni_nie: Some("11111111H".into()),
        calidad: CalidadFirmante::RepresentanteLegal,
        contacto_id: None,
    }
}

pub fn rep_con(contacto: f64) -> FirmanteEntrada {
    FirmanteEntrada {
        contacto_id: Some(contacto),
        ..rep()
    }
}

fn firmante(nombre: &str, calidad: CalidadFirmante) -> FirmanteEntrada {
    FirmanteEntrada {
        nombre: nombre.into(),
        dni_nie: None,
        calidad,
        contacto_id: None,
    }
}

pub fn vista(t: &ContextoPruebas, codigo: &str, f: Option<&FirmanteEntrada>) -> VistaDocumento {
    ok(documentos::vista_documento(t, codigo, 1.0, f))
}

pub fn registrar(t: &ContextoPruebas, codigo: &str, f: &FirmanteEntrada) -> i64 {
    ok(documentos::registrar_firmado(t, codigo, 1.0, Some(f), None)).id
}

#[test]
fn las_plantillas_embebidas_coinciden_con_plantillas_consentimientos_md() {
    let dir = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../plantillas/consentimientos"
    );
    let mut md: Vec<String> = std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .filter(|f| f.ends_with(".md"))
        .collect();
    md.sort();
    let p = plantillas_documentos();
    assert_eq!(
        p.iter().map(|x| x.codigo.to_string()).collect::<Vec<_>>(),
        md.iter().map(|f| f.replace(".md", "")).collect::<Vec<_>>()
    );
    for x in &p {
        let f = std::fs::read_to_string(format!("{dir}/{}.md", x.codigo))
            .unwrap()
            .replace("\r\n", "\n")
            .replace('\r', "\n");
        assert_eq!(x.cuerpo, f);
    }
}

#[test]
fn listar_las_6_plantillas_con_titulo_del_primer_encabezado_y_los_obligatorios_marcados() {
    let t = montar_docs(Some(RolUsuario::Farmaceutico), true);
    let l = ok(documentos::listar_plantillas(&t));
    assert_eq!(
        l.iter().map(|p| p.codigo.as_str()).collect::<Vec<_>>(),
        CODIGOS
    );
    assert!(l
        .iter()
        .all(|p| p.version == 1 && p.titulo.chars().count() > 5 && !p.titulo.starts_with('#')));
    assert_eq!(
        l.iter()
            .filter(|p| p.obligatorio_para_validar)
            .map(|p| p.codigo.as_str())
            .collect::<Vec<_>>(),
        ["consentimiento_spd", "info_rgpd"]
    );
}

#[test]
fn la_siembra_es_idempotente_y_deja_rastro_una_sola_vez() {
    let t = montar_docs(Some(RolUsuario::Farmaceutico), true);
    ok(documentos::listar_plantillas(&t));
    ok(documentos::listar_plantillas(&t));
    vista(&t, "revocacion", None);
    assert_eq!(cuenta(&t, "plantilla_documento"), 6);
    assert_eq!(
        t.auditadas
            .borrow()
            .iter()
            .filter(|a| a.entidad == "plantilla_documento")
            .count(),
        6
    );
}

#[test]
fn las_6_plantillas_se_renderizan_sin_llaves_sueltas_sin_marca_de_borrador_hash_de_64_hex() {
    let t = montar_docs(Some(RolUsuario::Farmaceutico), true);
    for c in CODIGOS {
        let f = if c == "autorizacion_terceros" {
            rep_con(1.0)
        } else {
            rep()
        };
        let v = vista(&t, c, Some(&f));
        assert!(!v.texto.contains("{{") && !v.texto.contains("}}"), "{c}");
        assert!(json(&v).get("esBorrador").is_none(), "{c}");
        assert!(!v.texto.to_lowercase().contains("borrador"), "{c}");
        assert!(
            v.hash.len() == 64
                && v.hash
                    .chars()
                    .all(|x| x.is_ascii_hexdigit() && !x.is_ascii_uppercase()),
            "{c}"
        );
        assert!(v.faltan.is_empty(), "{c}: {:?}", v.faltan);
    }
}

#[test]
fn consentimiento_datos_del_paciente_y_fecha_en_formato_espanol() {
    let t = montar_docs(Some(RolUsuario::Farmaceutico), true);
    let v = vista(&t, "consentimiento_spd", None);
    for s in [
        "Ana López Pérez",
        "12345678Z",
        "Farmacia de Prueba",
        "en calidad de paciente",
    ] {
        assert!(v.texto.contains(s), "{s}");
    }
    assert!(!v.texto.contains("<!--"));
    assert!(v.texto.contains("02/11/2026"));
}

#[test]
fn sin_dni_del_paciente_el_definitivo_se_bloquea_y_lo_dice() {
    let t = montar_docs(Some(RolUsuario::Farmaceutico), false);
    let v = vista(&t, "consentimiento_spd", None);
    assert!(!v.imprimible_definitivo);
    assert!(v.faltan.contains(&"paciente.dni_nie".to_string()));
    assert!(v.texto.contains("⟦paciente.dni_nie⟧"));
}

#[test]
fn info_rgpd_trae_a_completar_y_se_avisa_el_dpd_es_opcional_y_no_se_inventa() {
    let t = montar_docs(Some(RolUsuario::Farmaceutico), true);
    t.bd.exec("UPDATE farmacia SET rgpd_dpd = NULL").unwrap();
    let v = vista(&t, "info_rgpd", None);
    assert!(!v.faltan.contains(&"farmacia.rgpd_dpd".to_string()));
    assert!(v
        .texto
        .contains("la farmacia no ha designado delegado de protección de datos"));
    assert!(v
        .avisos
        .iter()
        .any(|a| a.contains("Falta completar en la plantilla")));
    assert!(!v.imprimible_definitivo);
}

#[test]
fn autorizacion_a_terceros_el_contacto_es_la_persona_autorizada_no_el_firmante() {
    let t = montar_docs(Some(RolUsuario::Farmaceutico), true);
    let v = vista(&t, "autorizacion_terceros", Some(&rep_con(1.0)));
    assert!(v.texto.contains("Luis Gil · DNI/NIE 87654321X"));
    assert!(v.texto.contains("hijo"));
    assert!(!v.texto.contains("DNI/NIE 87654321X · en calidad"));
    let sin = vista(&t, "autorizacion_terceros", Some(&rep()));
    assert!(sin.faltan.contains(&"autorizado.nombre".to_string()));
}

#[test]
fn un_contacto_de_otro_paciente_o_un_firmante_invalido_se_rechazan() {
    let t = montar_docs(Some(RolUsuario::Farmaceutico), true);
    t.bd.exec("INSERT INTO paciente(id,id_publico,nombre,apellido1) VALUES (2,'bbbbbbbb-2222-4222-8222-222222222222','O','P')").unwrap();
    t.bd.exec("INSERT INTO contacto(id,paciente_id,tipo,nombre) VALUES (9,2,'cuidador','Ajeno')")
        .unwrap();
    ko(documentos::vista_documento(
        &t,
        "autorizacion_terceros",
        1.0,
        Some(&rep_con(9.0)),
    ));
    // calidad «vecino»: la rechaza la deserialización del argumento.
    assert!(serde_json::from_value::<FirmanteEntrada>(
        serde_json::json!({ "nombre": "X", "calidad": "vecino" })
    )
    .is_err());
    ko(documentos::vista_documento(
        &t,
        "revocacion",
        1.0,
        Some(&firmante(" ", CalidadFirmante::Paciente)),
    ));
    assert_eq!(
        ko(documentos::vista_documento(&t, "no_existe", 1.0, None)).codigo,
        "NO_ENCONTRADO"
    );
    assert_eq!(
        ko(documentos::vista_documento(&t, "revocacion", 99.0, None)).codigo,
        "NO_ENCONTRADO"
    );
}

#[test]
fn revocacion_el_motivo_es_opcional_la_calidad_se_escribe_en_claro() {
    let t = montar_docs(Some(RolUsuario::Farmaceutico), true);
    let v = vista(&t, "revocacion", Some(&rep()));
    assert!(v.texto.contains("Motivo (opcional): no indicado"));
    assert!(v.texto.contains("Pedro López (representante legal)"));
}

#[test]
fn recibi_de_devolucion_lista_las_cajas_en_uso_y_las_desechadas_o_ninguno() {
    let t = montar_docs(Some(RolUsuario::Farmaceutico), true);
    assert!(vista(&t, "recibi_devolucion", Some(&rep()))
        .texto
        .contains("Ninguno"));
    t.bd.exec("INSERT INTO medicamento(cn,nombre) VALUES ('654321','Metformina Test')")
        .unwrap();
    t.bd.exec("INSERT INTO envase(paciente_id,cn,lote,caducidad,origen_lectura,unidades_inicio,unidades_restantes,recibido_por) VALUES (1,'654321','LOTE9','2028-05-31','manual',28,12,1)").unwrap();
    let v = vista(&t, "recibi_devolucion", Some(&rep()));
    assert!(
        v.texto
            .contains("- Metformina Test · CN 654321 · lote LOTE9 · cad. 31/05/2028 · 12 unidades"),
        "{}",
        v.texto
    );
}

#[test]
fn un_nombre_con_saltos_de_linea_o_llaves_no_puede_abrir_titulos_ni_variables_nuevas() {
    let t = montar_docs(Some(RolUsuario::Farmaceutico), true);
    let v = vista(
        &t,
        "revocacion",
        Some(&firmante(
            "Pedro\n# Falso {{motivo}}",
            CalidadFirmante::Paciente,
        )),
    );
    assert!(!v.texto.lines().any(|l| l.starts_with("# Falso")));
    assert!(v.avisos.iter().any(|a| a.contains("saltos de línea")));
    assert!(v.avisos.iter().any(|a| a.contains("neutralizado")));
}

#[test]
fn la_misma_vista_dos_veces_da_el_mismo_texto_y_el_mismo_hash() {
    let t = montar_docs(Some(RolUsuario::Farmaceutico), true);
    assert_eq!(
        vista(&t, "consentimiento_spd", Some(&rep())).hash,
        vista(&t, "consentimiento_spd", Some(&rep())).hash
    );
}

#[test]
fn registrar_guarda_el_texto_exacto_su_hash_y_quien_lo_registro() {
    let t = montar_docs(Some(RolUsuario::Farmaceutico), true);
    let v = vista(&t, "consentimiento_spd", Some(&rep()));
    let id = registrar(&t, "consentimiento_spd", &rep());
    let (texto, hash, firm, cal, por, idp, rev): (String, String, String, String, i64, String, Option<String>) = t
        .bd
        .query_row(
            "SELECT texto_impreso, hash_texto, firmante, firmante_calidad, registrado_por, id_publico, revocado_en FROM documento_firmado WHERE id = ?",
            [id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?)),
        )
        .unwrap();
    assert_eq!(texto, v.texto);
    assert_eq!(hash, v.hash);
    assert_eq!(hash, sha256_hex(&texto));
    assert_eq!(firm, "Pedro López");
    assert_eq!(cal, "representante_legal");
    assert_eq!(por, uid(&t, RolUsuario::Farmaceutico));
    assert!(idp.len() == 36 && idp.chars().all(|c| c.is_ascii_hexdigit() || c == '-'));
    assert_eq!(rev, None);
}

#[test]
fn registrar_una_firma_no_arrastra_ninguna_marca_de_borrador() {
    let t = montar_docs(Some(RolUsuario::Farmaceutico), true);
    registrar(&t, "consentimiento_spd", &rep());
    let au = t.auditadas.borrow();
    let a = au
        .iter()
        .find(|x| x.entidad == "documento_firmado")
        .unwrap();
    assert!(!a
        .motivo
        .clone()
        .unwrap_or_default()
        .to_lowercase()
        .contains("borrador"));
    let d = a.despues.clone().unwrap();
    assert!(d.get("borrador").is_none());
    assert_eq!(d["origen"], "firma");
    let texto: String =
        t.bd.query_row(
            "SELECT texto_impreso FROM documento_firmado ORDER BY id DESC LIMIT 1",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert!(!texto.to_lowercase().contains("borrador"));
}

#[test]
fn registrar_con_datos_que_faltan_se_rechaza() {
    let t = montar_docs(Some(RolUsuario::Farmaceutico), false);
    let f = ko(documentos::registrar_firmado(
        &t,
        "consentimiento_spd",
        1.0,
        Some(&firmante("Ana López Pérez", CalidadFirmante::Paciente)),
        None,
    ));
    assert_eq!(f.codigo, "DOCUMENTO_INCOMPLETO");
    assert_eq!(cuenta(&t, "documento_firmado"), 0);
    // calidad «otro»: la rechaza la deserialización; sin firmante, el servicio.
    assert!(serde_json::from_value::<FirmanteEntrada>(
        serde_json::json!({ "nombre": "X", "calidad": "otro" })
    )
    .is_err());
    ko(documentos::registrar_firmado(
        &t,
        "consentimiento_spd",
        1.0,
        None,
        None,
    ));
}

#[test]
fn estado_de_consentimientos_faltan_completo_tras_firmar_los_dos_revocado() {
    let t = montar_docs(Some(RolUsuario::Farmaceutico), true);
    assert_eq!(
        ok(documentos::estado_consentimientos_dto(&t, 1.0)).faltan,
        ["consentimiento_spd", "info_rgpd"]
    );
    registrar(&t, "consentimiento_spd", &rep());
    assert!(!ok(documentos::estado_consentimientos_dto(&t, 1.0)).completo);
    let info = registrar(&t, "info_rgpd", &rep());
    let e = ok(documentos::estado_consentimientos_dto(&t, 1.0));
    assert!(e.completo);
    let mut c: Vec<&str> = e.firmados.iter().map(|f| f.codigo.as_str()).collect();
    c.sort_unstable();
    assert_eq!(c, ["consentimiento_spd", "info_rgpd"]);
    assert_eq!(e.firmados[0].firmante, "Pedro López");
    assert!(e.firmados.iter().all(|f| !f.revocado));
    ok(documentos::revocar(
        &t,
        info as f64,
        "El paciente deja el servicio",
    ));
    let r = ok(documentos::estado_consentimientos_dto(&t, 1.0));
    assert_eq!(r.revocados, ["info_rgpd"]);
    assert!(!r.completo);
    let rev = r.firmados.iter().find(|f| f.codigo == "info_rgpd").unwrap();
    assert!(rev.revocado);
    assert_eq!(rev.id, info);
    assert!(
        !r.firmados
            .iter()
            .find(|f| f.codigo == "consentimiento_spd")
            .unwrap()
            .revocado
    );
}

#[test]
fn revocar_exige_motivo_no_se_repite_deja_rastro() {
    let t = montar_docs(Some(RolUsuario::Farmaceutico), true);
    let id = registrar(&t, "consentimiento_spd", &rep()) as f64;
    ko(documentos::revocar(&t, id, " "));
    assert_eq!(
        ko(documentos::revocar(&t, 999.0, "motivo válido")).codigo,
        "NO_ENCONTRADO"
    );
    ok(documentos::revocar(&t, id, "Baja del servicio"));
    assert_eq!(
        ko(documentos::revocar(&t, id, "otra vez")).codigo,
        "VALIDACION"
    );
    let (en, m): (Option<String>, String) =
        t.bd.query_row(
            "SELECT revocado_en, motivo_revocacion FROM documento_firmado WHERE id = ?",
            [id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap();
    assert_eq!(m, "Baja del servicio");
    assert!(en.is_some());
    assert!(t.auditadas.borrow().iter().any(|a| a.accion == "revocar"));
}

#[test]
fn consentimiento_desactualizado_plantilla_nueva_vigente_pide_volver_a_firmar() {
    let t = montar_docs(Some(RolUsuario::Farmaceutico), true);
    registrar(&t, "consentimiento_spd", &rep());
    registrar(&t, "info_rgpd", &rep());
    t.bd.exec("INSERT INTO plantilla_documento(codigo,version,titulo,cuerpo,vigente) VALUES ('info_rgpd',2,'Nueva','Texto {{documento.version}}',1)").unwrap();
    assert_eq!(
        ok(documentos::estado_consentimientos_dto(&t, 1.0)).desactualizados,
        ["info_rgpd"]
    );
    assert_eq!(vista(&t, "info_rgpd", Some(&rep())).texto, "Texto 2");
    assert_eq!(
        ok(documentos::listar_plantillas(&t))
            .iter()
            .find(|p| p.codigo == "info_rgpd")
            .unwrap()
            .version,
        2
    );
}

#[test]
fn sin_sesion_ningun_metodo_de_documentos_funciona() {
    let t = montar_docs(Some(RolUsuario::Farmaceutico), true);
    t.cambiar_usuario(None);
    assert_eq!(ko(documentos::listar_plantillas(&t)).codigo, "SIN_SESION");
    assert_eq!(
        ko(documentos::vista_documento(&t, "revocacion", 1.0, None)).codigo,
        "SIN_SESION"
    );
    assert_eq!(
        ko(documentos::registrar_firmado(
            &t,
            "revocacion",
            1.0,
            Some(&rep()),
            None
        ))
        .codigo,
        "SIN_SESION"
    );
    assert_eq!(ko(documentos::revocar(&t, 1.0, "x")).codigo, "SIN_SESION");
    assert_eq!(
        ko(documentos::estado_consentimientos_dto(&t, 1.0)).codigo,
        "SIN_SESION"
    );
}

#[test]
fn estado_consentimientos_de_un_paciente_inexistente_falla() {
    let t = montar_docs(Some(RolUsuario::Farmaceutico), true);
    assert_eq!(
        ko(documentos::estado_consentimientos_dto(&t, 99.0)).codigo,
        "NO_ENCONTRADO"
    );
}

#[test]
fn un_tecnico_puede_registrar_el_papel_firmado() {
    let t = montar_docs(Some(RolUsuario::Tecnico), true);
    let id = registrar(&t, "comunicacion_medico", &rep());
    let por: i64 =
        t.bd.query_row(
            "SELECT registrado_por FROM documento_firmado WHERE id = ?",
            [id],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(por, uid(&t, RolUsuario::Tecnico));
}

// ── documento-sin-marca.test.ts (la parte de plantillas y servicios) ──

#[test]
fn ninguna_plantilla_contiene_la_palabra_borrador() {
    for p in plantillas_documentos() {
        assert!(
            !p.cuerpo.to_lowercase().contains("borrador"),
            "{}",
            p.codigo
        );
    }
}

#[test]
fn el_texto_impreso_no_lleva_marca_aunque_una_plantilla_antigua_traiga_el_comentario_borrador() {
    let completos: serde_json::Map<String, Value> = VARIABLES_DOCUMENTO
        .iter()
        .map(|v| (v.to_string(), Value::String(format!("{v} ok"))))
        .collect();
    for p in plantillas_documentos() {
        let nueva = renderizar_documento(&p.cuerpo, &completos);
        let antigua = renderizar_documento(
            &format!(
                "<!-- BORRADOR v1 — revisar con un abogado -->\n{}",
                p.cuerpo
            ),
            &completos,
        );
        assert!(
            !nueva.texto.to_lowercase().contains("borrador"),
            "{}",
            p.codigo
        );
        assert_eq!(antigua.texto, nueva.texto, "{}", p.codigo);
        assert_eq!(antigua.hash, nueva.hash);
    }
}

#[test]
fn los_servicios_de_documentos_no_tienen_es_borrador() {
    let fuente = include_str!("../documentos.rs");
    assert!(!fuente.contains(&["es", "Borrador"].concat()));
    assert!(!fuente.contains(&["es_", "borrador"].concat()));
}
