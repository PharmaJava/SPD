//! Partes de preparación y documentos de `tests/consentimientos-opcionales.test.ts`.

use rusqlite::params;
use spd_dominio::auditoria::sha256_hex;

use super::p_documentos::rep;
use super::*;
use crate::contrato::{
    CalidadFirmante, FirmanteEntrada, OpcionesRegistroDocumento, PeticionGestionSinFirma,
};

const MOTIVO: &str = "Consentimiento recogido por el centro";

/// Centro 1 (Residencia Sol) con tres pacientes activos y uno de baja; paciente 10 individual; paciente 20 de otro
/// centro. Paciente 1 con tratamiento validable.
fn montar_c(rol: Option<RolUsuario>) -> ContextoPruebas {
    let t = crear_contexto_pruebas(rol, FECHA_PRUEBAS);
    let f = uid(&t, RolUsuario::Farmaceutico);
    let b = &t.bd;
    b.exec("UPDATE farmacia SET telefono='955 000 000', direccion='Calle Sol 1', municipio='Sevilla', nif='B12345678', email='f@farmacia.test', rgpd_dpd='No designado' WHERE id=1").unwrap();
    b.exec("INSERT INTO centro(id,nombre,nombre_norm,tipo) VALUES (1,'Residencia Sol','residencia sol','residencia_mayores'), (2,'Otra residencia','otra residencia','residencia_mayores')").unwrap();
    for (id, nombre, centro, estado) in [
        (1, "Ana", Some(1), "activo"),
        (2, "Beatriz", Some(1), "activo"),
        (3, "Carlos", Some(1), "activo"),
        (4, "Daniel", Some(1), "baja"),
        (10, "Elena", None, "activo"),
        (20, "Fermín", Some(2), "activo"),
    ] {
        b.run(
            "INSERT INTO paciente(id,id_publico,nombre,apellido1,dni_nie,fecha_nacimiento,direccion,municipio,centro_id,estado) VALUES (?,?,?,?,?,'1940-01-01','Calle Luna 2','Sevilla',?,?)",
            params![id, format!("aaaaaaaa-0000-4000-8000-0000000000{id:02}"), nombre, "Prueba", format!("1234567{id}Z"), centro, estado],
        )
        .unwrap();
    }
    b.run("INSERT INTO medicamento(cn,nombre,descripcion_fisica,descripcion_estado,descripcion_confirmada_por) VALUES ('654321','Metformina Test 850 mg 28 comp','comprimido blanco, oblongo','confirmada',?)", [f]).unwrap();
    b.exec("INSERT INTO tratamiento(id, paciente_id, principio_activo, dosis_texto, cn_preferente, emblistable) VALUES (1,1,'Metformina','850 mg','654321',1)").unwrap();
    pauta_simple(&t, 1, &[(1, 1.0)]);
    envase(&t, "654321", Some(1), "MET1", "2028-05-31", 28.0);
    ok(documentos::listar_plantillas(&t));
    t
}

fn ajustar(t: &ContextoPruebas, v: &str) {
    t.bd.run("INSERT INTO ajuste(clave,valor) VALUES ('exigir_consentimientos',?) ON CONFLICT(clave) DO UPDATE SET valor = excluded.valor", [v]).unwrap();
}

type FilaGestionada = (
    i64,
    String,
    String,
    String,
    i64,
    Option<String>,
    String,
    String,
);

fn gestionados(t: &ContextoPruebas) -> i64 {
    t.bd.query_row(
        "SELECT count(*) FROM documento_firmado WHERE origen = 'gestionado_sin_firma'",
        [],
        |r| r.get(0),
    )
    .unwrap()
}

fn pet(
    ids: Option<Vec<f64>>,
    centro: Option<f64>,
    codigos: &[&str],
    motivo: &str,
    simular: bool,
) -> PeticionGestionSinFirma {
    PeticionGestionSinFirma {
        paciente_ids: ids,
        centro_id: centro,
        codigos: codigos.iter().map(|s| s.to_string()).collect(),
        motivo: motivo.into(),
        simular: if simular { Some(true) } else { None },
    }
}

fn gestionar(
    t: &ContextoPruebas,
    p: &PeticionGestionSinFirma,
) -> ResultadoSpd<crate::contrato::ResultadoGestionSinFirma> {
    documentos::gestionar_sin_firma(t, Some(p))
}

fn estado(t: &ContextoPruebas, id: f64) -> crate::contrato::EstadoConsentimientosDto {
    ok(documentos::estado_consentimientos_dto(t, id))
}

#[test]
fn validar_con_el_ajuste_por_defecto_y_sin_consentimientos_bloquea() {
    let t = montar_c(Some(RolUsuario::Farmaceutico));
    let p = preparada(&t);
    assert!(ko(ciclo::validar_preparacion(&t, p.id as f64, None))
        .mensaje
        .to_lowercase()
        .contains("consentimientos"));
    assert_eq!(
        json(&ok(ciclo::obtener_preparacion(&t, p.id as f64)).preparacion)["estado"],
        "preparado"
    );
}

#[test]
fn validar_con_el_ajuste_desactivado_se_puede_validar_sin_consentimientos_y_lo_pendiente_sale_como_aviso(
) {
    let t = montar_c(Some(RolUsuario::Farmaceutico));
    ajustar(&t, "0");
    let e = json(&ok(ciclo::evaluar_preparacion(
        &t,
        Some(&params().evaluacion),
    )));
    assert!(!codigos(&e, "bloqueos").contains(&"CONSENTIMIENTO_NO_VIGENTE".to_string()));
    assert!(codigos(&e, "avisos").contains(&"CONSENTIMIENTO_NO_EXIGIDO".to_string()));
    let p = preparada(&t);
    assert_eq!(
        json(&ok(ciclo::validar_preparacion(&t, p.id as f64, None)))["estado"],
        "validado"
    );
}

#[test]
fn el_ajuste_solo_relaja_los_consentimientos_el_rol_y_la_alergia_siguen_bloqueando() {
    let t = montar_c(Some(RolUsuario::Tecnico));
    ajustar(&t, "0");
    let e = json(&ok(ciclo::evaluar_preparacion(
        &t,
        Some(&params().evaluacion),
    )));
    assert!(codigos(&e, "bloqueos").contains(&"ROL_NO_PUEDE_VALIDAR".to_string()));
    t.bd.run("INSERT INTO salud_dato(paciente_id,tipo,descripcion,vigente,registrado_por) VALUES (1,'alergia','metformina',1,?)", [uid(&t, RolUsuario::Farmaceutico)]).unwrap();
    usar(&t, RolUsuario::Farmaceutico);
    let e2 = json(&ok(ciclo::evaluar_preparacion(
        &t,
        Some(&params().evaluacion),
    )));
    assert!(codigos(&e2, "bloqueos").contains(&"ALERGIA_SIN_CONFIRMAR".to_string()));
}

#[test]
fn valores_raros_del_ajuste_exigen() {
    let t = montar_c(Some(RolUsuario::Farmaceutico));
    for v in ["", "quizá", "2", "SI", "1", "true"] {
        ajustar(&t, v);
        assert!(estado(&t, 1.0).exigido, "«{v}»");
    }
    for v in ["0", "false", "no", " NO "] {
        ajustar(&t, v);
        assert!(!estado(&t, 1.0).exigido, "«{v}»");
    }
}

#[test]
fn estado_consentimientos_con_la_exigencia_apagada_lo_pendiente_se_sigue_ensenando() {
    let t = montar_c(Some(RolUsuario::Farmaceutico));
    ajustar(&t, "0");
    let e = estado(&t, 1.0);
    assert!(!e.exigido);
    assert!(!e.completo);
    let mut f = e.faltan.clone();
    f.sort();
    assert_eq!(f, ["consentimiento_spd", "info_rgpd"]);
}

#[test]
fn un_paciente_registra_el_documento_como_gestionado_sin_firma_con_motivo_usuario_y_hash() {
    let t = montar_c(Some(RolUsuario::Farmaceutico));
    let r = ok(gestionar(
        &t,
        &pet(
            Some(vec![1.0]),
            None,
            &["consentimiento_spd", "info_rgpd"],
            &format!("  {MOTIVO}  "),
            false,
        ),
    ));
    assert!(!r.simulado);
    assert_eq!(
        (r.total_pacientes, r.total_registrados, r.total_saltados),
        (1, 2, 0)
    );
    let mut st = t.bd.prepare("SELECT paciente_id, firmante_calidad, firmante, motivo_gestion, registrado_por, revocado_en, texto_impreso, hash_texto FROM documento_firmado WHERE origen = 'gestionado_sin_firma' ORDER BY id").unwrap();
    let filas: Vec<FilaGestionada> = st
        .query_map([], |r| {
            Ok((
                r.get(0)?,
                r.get(1)?,
                r.get(2)?,
                r.get(3)?,
                r.get(4)?,
                r.get(5)?,
                r.get(6)?,
                r.get(7)?,
            ))
        })
        .unwrap()
        .map(|x| x.unwrap())
        .collect();
    assert_eq!(filas.len(), 2);
    for f in &filas {
        assert_eq!(f.0, 1);
        assert_eq!(f.1, "sin_firma");
        assert_eq!(f.2, "Sin firma individual");
        assert_eq!(f.3, MOTIVO);
        assert_eq!(f.4, uid(&t, RolUsuario::Farmaceutico));
        assert_eq!(f.5, None);
        assert!(f.6.starts_with("GESTIONADO SIN FIRMA INDIVIDUAL"));
        assert!(f.6.contains(MOTIVO));
        assert!(f.6.contains("No consta firma del paciente"));
        assert_eq!(f.7, sha256_hex(&f.6));
    }
    let e = estado(&t, 1.0);
    assert!(e.completo);
    let mut g = e.gestionados.clone();
    g.sort();
    assert_eq!(g, ["consentimiento_spd", "info_rgpd"]);
    assert!(e
        .firmados
        .iter()
        .all(|f| json(&f.origen) == "gestionado_sin_firma"
            && f.motivo_gestion.as_deref() == Some(MOTIVO)
            && f.registrado_por.as_deref() == Some("Farma Prueba")));
    let p = preparada(&t);
    assert_eq!(
        json(&ok(ciclo::validar_preparacion(&t, p.id as f64, None)))["estado"],
        "validado"
    );
}

#[test]
fn auditoria_cada_registro_queda_auditado_con_el_motivo_y_el_masivo_deja_un_resumen() {
    let t = montar_c(Some(RolUsuario::Farmaceutico));
    ok(gestionar(
        &t,
        &pet(None, Some(1.0), &["consentimiento_spd"], MOTIVO, false),
    ));
    let au = t.auditadas.borrow();
    let docs: Vec<_> = au
        .iter()
        .filter(|a| a.entidad == "documento_firmado")
        .collect();
    assert_eq!(docs.len(), 3, "uno por paciente activo del centro");
    for a in docs {
        assert_eq!(a.accion, "crear");
        assert!(a
            .motivo
            .clone()
            .unwrap_or_default()
            .contains("Gestionado sin firma individual: Consentimiento recogido por el centro"));
        let d = a.despues.clone().unwrap();
        assert_eq!(d["origen"], "gestionado_sin_firma");
        assert_eq!(d["centro"], "Residencia Sol");
        assert_eq!(d["hash"].as_str().unwrap().len(), 64);
    }
    let resumen: Vec<_> = au
        .iter()
        .filter(|a| a.entidad == "consentimiento")
        .collect();
    assert_eq!(resumen.len(), 1);
    assert_eq!(
        crate::contexto::json_js(resumen[0].despues.as_ref().unwrap()),
        r#"{"origen":"gestionado_sin_firma","centro":"Residencia Sol","pacientes":3,"documentos":["consentimiento_spd"],"registrados":3,"saltados":0}"#
    );
    let n: i64 = t.bd.query_row("SELECT count(*) FROM auditoria WHERE entidad IN ('documento_firmado','consentimiento')", [], |r| r.get(0)).unwrap();
    assert_eq!(n, 4);
}

#[test]
fn masivo_por_centro_solo_pacientes_activos_de_ese_centro() {
    let t = montar_c(Some(RolUsuario::Farmaceutico));
    let r = ok(gestionar(
        &t,
        &pet(
            None,
            Some(1.0),
            &["consentimiento_spd", "info_rgpd"],
            MOTIVO,
            false,
        ),
    ));
    assert_eq!(r.total_pacientes, 3);
    assert_eq!(
        r.pacientes.iter().map(|p| p.id).collect::<Vec<_>>(),
        [1, 2, 3]
    );
    assert_eq!(r.total_registrados, 6);
    for id in [4.0, 10.0, 20.0] {
        assert!(!estado(&t, id).completo, "paciente {id} no se toca");
    }
}

#[test]
fn masivo_quien_ya_tiene_el_documento_vigente_se_salta() {
    let t = montar_c(Some(RolUsuario::Farmaceutico));
    let pl: i64 =
        t.bd.query_row(
            "SELECT id FROM plantilla_documento WHERE codigo = 'consentimiento_spd'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    t.bd.run(
        "INSERT INTO documento_firmado(id_publico,paciente_id,plantilla_id,firmante,firmante_calidad,firmado_en,texto_impreso,hash_texto,registrado_por) VALUES ('firmado-real',2,?,'Beatriz Prueba','paciente','2026-10-01T10:00:00Z','texto firmado','h',?)",
        params![pl, uid(&t, RolUsuario::Farmaceutico)],
    )
    .unwrap();
    let r = ok(gestionar(
        &t,
        &pet(None, Some(1.0), &["consentimiento_spd"], MOTIVO, false),
    ));
    assert_eq!((r.total_registrados, r.total_saltados), (2, 1));
    assert_eq!(
        r.pacientes.iter().find(|p| p.id == 2).unwrap().saltados,
        ["consentimiento_spd"]
    );
    let n: i64 =
        t.bd.query_row(
            "SELECT count(*) FROM documento_firmado WHERE paciente_id = 2",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(n, 1);
    let antes = t.auditadas.borrow().len();
    let otra = ok(gestionar(
        &t,
        &pet(None, Some(1.0), &["consentimiento_spd"], MOTIVO, false),
    ));
    assert_eq!((otra.total_registrados, otra.total_saltados), (0, 3));
    assert_eq!(t.auditadas.borrow().len(), antes);
    assert_eq!(gestionados(&t), 2);
}

#[test]
fn simular_cuenta_lo_que_haria_sin_escribir_ni_auditar_ni_exigir_motivo() {
    let t = montar_c(Some(RolUsuario::Farmaceutico));
    let antes = t.auditadas.borrow().len();
    let r = ok(gestionar(
        &t,
        &pet(
            None,
            Some(1.0),
            &["consentimiento_spd", "info_rgpd"],
            "",
            true,
        ),
    ));
    assert!(r.simulado);
    assert_eq!((r.total_pacientes, r.total_registrados), (3, 6));
    assert_eq!(
        r.documentos
            .iter()
            .map(|d| d.codigo.as_str())
            .collect::<Vec<_>>(),
        ["consentimiento_spd", "info_rgpd"]
    );
    assert!(r
        .documentos
        .iter()
        .all(|d| d.titulo.chars().count() > 5 && d.version == 1));
    assert_eq!(gestionados(&t), 0);
    assert_eq!(t.auditadas.borrow().len(), antes);
}

#[test]
fn permisos_solo_titular_o_farmaceutico() {
    let t = montar_c(Some(RolUsuario::Tecnico));
    for rol in [RolUsuario::Tecnico, RolUsuario::Administrativo] {
        usar(&t, rol);
        assert_eq!(
            ko(gestionar(
                &t,
                &pet(
                    Some(vec![1.0]),
                    None,
                    &["consentimiento_spd"],
                    MOTIVO,
                    false
                )
            ))
            .codigo,
            "SIN_PERMISO"
        );
        assert_eq!(
            ko(gestionar(
                &t,
                &pet(None, Some(1.0), &["consentimiento_spd"], MOTIVO, true)
            ))
            .codigo,
            "SIN_PERMISO"
        );
    }
    assert_eq!(gestionados(&t), 0);
    for (rol, id) in [(RolUsuario::Titular, 2.0), (RolUsuario::Farmaceutico, 3.0)] {
        usar(&t, rol);
        assert_eq!(
            ok(gestionar(
                &t,
                &pet(Some(vec![id]), None, &["info_rgpd"], MOTIVO, false)
            ))
            .total_registrados,
            1
        );
    }
    t.cambiar_usuario(None);
    assert_eq!(
        ko(gestionar(
            &t,
            &pet(Some(vec![1.0]), None, &["info_rgpd"], MOTIVO, false)
        ))
        .codigo,
        "SIN_SESION"
    );
}

#[test]
fn validacion_motivo_obligatorio_documentos_gestionables_destino_claro_y_existente() {
    let t = montar_c(Some(RolUsuario::Farmaceutico));
    let base = |ids: Option<Vec<f64>>, centro: Option<f64>, codigos: &[&str], motivo: &str| {
        pet(ids, centro, codigos, motivo, false)
    };
    let k = |p: PeticionGestionSinFirma| ko(gestionar(&t, &p)).codigo;
    let uno = Some(vec![1.0]);
    assert_eq!(
        k(base(uno.clone(), None, &["consentimiento_spd"], "")),
        "VALIDACION"
    );
    assert_eq!(
        k(base(uno.clone(), None, &["consentimiento_spd"], "   ok  ")),
        "VALIDACION"
    );
    assert_eq!(
        k(base(
            uno.clone(),
            None,
            &["consentimiento_spd"],
            &"x".repeat(301)
        )),
        "VALIDACION"
    );
    for c in [
        "recibi_devolucion",
        "revocacion",
        "autorizacion_terceros",
        "inventado",
    ] {
        assert_eq!(k(base(uno.clone(), None, &[c], MOTIVO)), "VALIDACION");
    }
    assert_eq!(k(base(uno.clone(), None, &[], MOTIVO)), "VALIDACION");
    assert_eq!(
        k(base(Some(vec![]), None, &["consentimiento_spd"], MOTIVO)),
        "VALIDACION"
    );
    assert_eq!(
        k(base(Some(vec![1.5]), None, &["consentimiento_spd"], MOTIVO)),
        "VALIDACION"
    );
    assert_eq!(
        k(base(
            Some(vec![999.0]),
            None,
            &["consentimiento_spd"],
            MOTIVO
        )),
        "NO_ENCONTRADO"
    );
    assert_eq!(
        k(base(None, None, &["consentimiento_spd"], MOTIVO)),
        "VALIDACION"
    );
    assert_eq!(
        k(base(
            uno.clone(),
            Some(1.0),
            &["consentimiento_spd"],
            MOTIVO
        )),
        "VALIDACION"
    );
    assert_eq!(
        k(base(None, Some(77.0), &["consentimiento_spd"], MOTIVO)),
        "NO_ENCONTRADO"
    );
    t.bd.exec("INSERT INTO centro(id,nombre,nombre_norm) VALUES (3,'Vacío','vacio')")
        .unwrap();
    assert_eq!(
        k(base(None, Some(3.0), &["consentimiento_spd"], MOTIVO)),
        "VALIDACION"
    );
    assert_eq!(gestionados(&t), 0, "ningún intento inválido escribe nada");
}

#[test]
fn revocable_revocar_un_gestionado_lo_deja_sin_efecto_y_queda_auditado() {
    let t = montar_c(Some(RolUsuario::Farmaceutico));
    ok(gestionar(
        &t,
        &pet(
            Some(vec![1.0]),
            None,
            &["consentimiento_spd", "info_rgpd"],
            MOTIVO,
            false,
        ),
    ));
    let id = estado(&t, 1.0)
        .firmados
        .iter()
        .find(|f| f.codigo == "consentimiento_spd")
        .unwrap()
        .id as f64;
    assert_eq!(ko(documentos::revocar(&t, id, "")).codigo, "VALIDACION");
    ok(documentos::revocar(&t, id, "El centro ya no lo recoge"));
    let d = estado(&t, 1.0);
    assert!(!d.completo);
    assert_eq!(d.revocados, ["consentimiento_spd"]);
    assert!(t.auditadas.borrow().iter().any(|a| a.accion == "revocar"
        && a.entidad == "documento_firmado"
        && a.motivo.as_deref() == Some("El centro ya no lo recoge")));
    let otra = ok(gestionar(
        &t,
        &pet(
            Some(vec![1.0]),
            None,
            &["consentimiento_spd"],
            "Lo recoge de nuevo el centro",
            false,
        ),
    ));
    assert_eq!(otra.total_registrados, 1);
    let n: i64 = t.bd.query_row("SELECT count(*) FROM documento_firmado WHERE paciente_id = 1 AND origen = 'gestionado_sin_firma'", [], |r| r.get(0)).unwrap();
    assert_eq!(n, 3, "el historial conserva el revocado");
}

#[test]
fn de_gestionado_a_firma_real_exige_sustituir_con_motivo() {
    let t = montar_c(Some(RolUsuario::Farmaceutico));
    ok(gestionar(
        &t,
        &pet(
            Some(vec![1.0]),
            None,
            &["consentimiento_spd"],
            MOTIVO,
            false,
        ),
    ));
    let f = FirmanteEntrada {
        nombre: "Ana Prueba".into(),
        dni_nie: None,
        calidad: CalidadFirmante::Paciente,
        contacto_id: None,
    };
    let e = ko(documentos::registrar_firmado(
        &t,
        "consentimiento_spd",
        1.0,
        Some(&f),
        None,
    ));
    assert_eq!(e.codigo, "DOCUMENTO_YA_FIRMADO");
    assert!(e.mensaje.contains("gestionado sin firma individual"));
    let o = OpcionesRegistroDocumento {
        sustituir: Some(true),
        motivo: Some("Ha firmado el propio paciente".into()),
    };
    ok(documentos::registrar_firmado(
        &t,
        "consentimiento_spd",
        1.0,
        Some(&f),
        Some(&o),
    ));
    let d = estado(&t, 1.0);
    assert!(d.gestionados.is_empty());
    assert_eq!(
        json(
            &d.firmados
                .iter()
                .find(|f| f.codigo == "consentimiento_spd" && !f.revocado)
                .unwrap()
                .origen
        ),
        "firma"
    );
    assert_eq!(
        d.firmados
            .iter()
            .filter(|f| f.codigo == "consentimiento_spd")
            .count(),
        2
    );
    let _ = rep;
}

#[test]
fn restricciones_de_la_base_un_gestionado_exige_motivo_y_su_calidad() {
    let t = montar_c(Some(RolUsuario::Farmaceutico));
    let pl: i64 =
        t.bd.query_row(
            "SELECT id FROM plantilla_documento WHERE codigo = 'info_rgpd'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    let n = std::cell::Cell::new(0);
    let ins = |calidad: &str, origen: &str, motivo: Option<&str>| {
        n.set(n.get() + 1);
        t.bd.run(
            "INSERT INTO documento_firmado(id_publico,paciente_id,plantilla_id,firmante,firmante_calidad,firmado_en,texto_impreso,hash_texto,registrado_por,origen,motivo_gestion) VALUES (?,1,?,'x',?,'2026-11-02T10:00:00Z','t','h',?,?,?)",
            params![format!("u-{}", n.get()), pl, calidad, uid(&t, RolUsuario::Farmaceutico), origen, motivo],
        )
    };
    for (c, o, m) in [
        ("paciente", "gestionado_sin_firma", Some("motivo largo")),
        ("sin_firma", "gestionado_sin_firma", None),
        ("sin_firma", "gestionado_sin_firma", Some("  no ")),
        ("sin_firma", "firma", None),
        ("paciente", "otro", None),
    ] {
        let e = ins(c, o, m).unwrap_err();
        assert!(e.mensaje.contains("CHECK"), "{c}/{o}: {}", e.mensaje);
    }
    ins("sin_firma", "gestionado_sin_firma", Some("motivo largo")).unwrap();
    ins("paciente", "firma", None).unwrap();
}
