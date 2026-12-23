//! `tests/clinica-preparacion.test.ts`: evaluación, borrador, preparada, validación, entrega, anulación y consultas.

use super::*;
use crate::contrato::{
    EntregaEntrada, FiltroEstadoPreparacion, FiltroPreparaciones, OpcionesValidacion,
    RelacionRecoge,
};

use RolUsuario::*;

fn eval(t: &ContextoPruebas, p: &CrearPreparacionParams) -> Value {
    json(&ok(ciclo::evaluar_preparacion(t, Some(&p.evaluacion))))
}

/// Entrega al propio paciente (con el DNI de su ficha) o a un contacto (con un DNI inventado válido).
fn entrega(a: &str, contacto: Option<f64>, obs: Option<&str>) -> EntregaEntrada {
    EntregaEntrada {
        entregado_a: a.into(),
        contacto_id: contacto,
        observaciones: obs.map(str::to_string),
        relacion: contacto.is_none().then_some(RelacionRecoge::Paciente),
        documento: Some(
            if contacto.is_none() {
                "12345678Z"
            } else {
                "00000000T"
            }
            .into(),
        ),
        documento_extranjero: None,
        firma_png: None,
        confirmar_no_autorizado: None,
    }
}

fn validar(t: &ContextoPruebas, id: i64) -> ResultadoSpd<PreparacionDto> {
    ciclo::validar_preparacion(t, id as f64, None)
}

fn obtener_estado(t: &ContextoPruebas, id: i64) -> String {
    json(&ok(ciclo::obtener_preparacion(t, id as f64)).preparacion)["estado"]
        .as_str()
        .unwrap()
        .to_string()
}

// ───────────────────────── evaluación ─────────────────────────

#[test]
fn evaluar_sin_bloqueos_unidades_y_nombre_del_paciente() {
    let t = montar_f();
    let e = eval(&t, &params());
    assert_eq!(e["bloqueos"], serde_json::json!([]));
    assert_eq!(e["validable"], true);
    assert_eq!(e["unidadesEsperadas"], 21.0);
    assert_eq!(e["unidadesAsignadas"], 21.0);
    assert_eq!(e["paciente"]["nombreCompleto"], "Ana López Pérez");
    assert_eq!(e["caducidadSpd"]["caducidadSpd"], "2026-11-15");
}

#[test]
fn evaluar_leyenda_con_letra_color_y_abreviatura_distintos() {
    let t = montar_f();
    let l = eval(&t, &params())["leyenda"].clone();
    let campo = |k: &str| {
        l.as_array()
            .unwrap()
            .iter()
            .map(|x| x[k].as_str().unwrap().to_string())
            .collect::<Vec<_>>()
    };
    assert_eq!(campo("letra"), ["A", "B"]);
    assert_eq!(campo("color"), ["var(--med-1)", "var(--med-2)"]);
    assert_eq!(campo("abreviatura"), ["METF", "ENAL"]);
    assert_eq!(l[0]["nombre"], "Metformina 850 mg");
}

#[test]
fn evaluar_la_descripcion_fisica_solo_sale_si_esta_confirmada() {
    let t = montar_f();
    let l = eval(&t, &params())["leyenda"].clone();
    assert!(l[0]["descripcion"]
        .as_str()
        .unwrap()
        .contains("Comprimido blanco"));
    assert!(l[1]["descripcion"]
        .as_str()
        .unwrap()
        .contains("Comprimido blanco"));
    assert!(l[1]["descripcion"].as_str().unwrap().contains("E10"));
    t.bd.exec("UPDATE medicamento SET descripcion_estado='propuesta' WHERE cn='123456'")
        .unwrap();
    assert!(eval(&t, &params())["leyenda"][1]
        .get("descripcion")
        .is_none());
}

#[test]
fn evaluar_alveolos_resueltos_con_caja_y_lote() {
    let t = montar_f();
    let e = eval(&t, &params());
    assert_eq!(
        e["alveolos"].as_array().unwrap().len(),
        e["mapas"].as_array().unwrap().len() * 7 * 4
    );
    let celdas: Vec<&Value> = e["alveolos"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|a| a["fecha"] == DESDE && a["momentoId"] == 1)
        .collect();
    assert_eq!(celdas.len(), 1);
    let c: Vec<(i64, f64, String)> = celdas[0]["contenido"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| {
            (
                c["tratamientoId"].as_i64().unwrap(),
                c["unidades"].as_f64().unwrap(),
                c["lote"].as_str().unwrap().into(),
            )
        })
        .collect();
    assert_eq!(c, [(1, 1.0, "MET1".into()), (2, 1.0, "ENA1".into())]);
    assert!(celdas[0]["contenido"]
        .as_array()
        .unwrap()
        .iter()
        .all(|c| c["envaseId"].is_number()));
}

#[test]
fn evaluar_con_unidades_insuficientes_la_toma_sale_sin_caja_y_bloquea() {
    let t = montar_f();
    t.bd.exec("UPDATE envase SET unidades_restantes = 10 WHERE id = 1")
        .unwrap();
    let e = eval(&t, &params());
    assert_eq!(e["validable"], false);
    assert!(codigos(&e, "bloqueos").contains(&"UNIDADES_INSUFICIENTES".to_string()));
    let sin_caja = e["alveolos"]
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|a| a["contenido"].as_array().unwrap().clone())
        .filter(|c| c.get("envaseId").is_none())
        .count();
    assert_eq!(sin_caja, 4);
}

#[test]
fn evaluar_no_escribe_nada_ni_auditoria() {
    let t = montar_f();
    let antes = (
        cuenta(&t, "preparacion"),
        cuenta(&t, "auditoria"),
        t.persistencias(),
    );
    eval(&t, &params());
    assert_eq!(
        (
            cuenta(&t, "preparacion"),
            cuenta(&t, "auditoria"),
            t.persistencias()
        ),
        antes
    );
}

#[test]
fn evaluar_sin_sesion_falla_paciente_inexistente_falla_nunca_lanza() {
    let t = montar_f();
    t.cambiar_usuario(None);
    assert_eq!(
        ko(ciclo::evaluar_preparacion(&t, Some(&params().evaluacion))).codigo,
        "SIN_SESION"
    );
    usar(&t, Farmaceutico);
    let mut p = params();
    p.evaluacion.paciente_id = 99.0;
    assert_eq!(
        ko(ciclo::evaluar_preparacion(&t, Some(&p.evaluacion))).codigo,
        "NO_ENCONTRADO"
    );
    ko(ciclo::evaluar_preparacion(&t, None));
    let raro = eval(&t, &con("ayer", -3.0));
    assert_eq!(raro["validable"], false);
}

#[test]
fn evaluar_un_tecnico_ve_el_bloqueo_de_rol_sin_consentimiento_el_de_consentimiento() {
    let t = montar(Some(Tecnico), false);
    let c = codigos(&eval(&t, &params()), "bloqueos");
    assert!(c.contains(&"ROL_NO_PUEDE_VALIDAR".to_string()));
    assert!(c.contains(&"CONSENTIMIENTO_NO_VIGENTE".to_string()));
}

#[test]
fn evaluar_una_caja_sin_tratamiento_no_se_usa_y_se_avisa() {
    let t = montar_f();
    envase(&t, "654321", None, "HUERFANA", "2026-11-04", 28.0);
    let e = eval(&t, &params());
    assert!(textos(&e, "avisos")
        .iter()
        .any(|a| a.contains("no está asignada a ningún tratamiento")));
    assert!(e["lineasReparto"]
        .as_array()
        .unwrap()
        .iter()
        .all(|l| l["lote"] != "HUERFANA"));
}

#[test]
fn evaluar_medicacion_no_emblistable_va_aparte_con_el_texto_del_farmaceutico() {
    let t = montar_f();
    t.bd.exec("INSERT INTO tratamiento(id, paciente_id, principio_activo, dosis_texto, emblistable, nota_farmaceutico, motivo_no_emblistable) VALUES (3,1,'Warfarina','5 mg',0,'Tomar siempre a la misma hora','sensible a la luz')").unwrap();
    pauta_simple(&t, 3, &[(3, 1.0)]);
    let e = eval(&t, &params());
    assert_eq!(
        e["aparte"]
            .as_array()
            .unwrap()
            .iter()
            .map(|a| a["nombre"].clone())
            .collect::<Vec<_>>(),
        ["Warfarina 5 mg"]
    );
    assert_eq!(e["unidadesEsperadas"], 21.0);
    let b = prep(&t);
    let txt: String =
        t.bd.query_row(
            "SELECT texto FROM preparacion_aparte WHERE preparacion_id = ?",
            [b.id],
            |r| r.get(0),
        )
        .unwrap();
    assert!(txt.contains("Warfarina 5 mg: 1 cena, a diario"), "{txt}");
    assert!(txt.contains("misma hora"));
}

#[test]
fn evaluar_tratamiento_finalizado_no_entra_paciente_de_baja_bloquea_sin_pauta_bloquea() {
    let t = montar_f();
    t.bd.exec("UPDATE tratamiento SET finalizado_en='2026-10-30' WHERE id=2")
        .unwrap();
    assert_eq!(eval(&t, &params())["unidadesEsperadas"], 14.0);
    t.bd.exec("INSERT INTO tratamiento(id, paciente_id, principio_activo, emblistable) VALUES (4,1,'Sinpauta',1)").unwrap();
    let e = eval(&t, &params());
    assert!(e["bloqueos"]
        .as_array()
        .unwrap()
        .iter()
        .any(|b| b["codigo"] == "PAUTA_INVALIDA"
            && b["texto"].as_str().unwrap().contains("Sinpauta")));
    t.bd.exec("UPDATE paciente SET estado='baja' WHERE id=1")
        .unwrap();
    assert!(textos(&eval(&t, &params()), "bloqueos")
        .iter()
        .any(|b| b.contains("baja")));
}

#[test]
fn evaluar_pauta_mal_configurada_bloquea_dias_de_la_semana_vacios() {
    let t = montar_f();
    t.bd.exec("DELETE FROM pauta_dosis WHERE pauta_version_id IN (SELECT id FROM pauta_version WHERE tratamiento_id = 2)").unwrap();
    t.bd.exec("DELETE FROM pauta_version WHERE tratamiento_id = 2")
        .unwrap();
    pauta(&t, 2, &[(1, 1.0)], 1, "2026-01-01", "dias_semana", Some(""));
    assert!(codigos(&eval(&t, &params()), "bloqueos").contains(&"PAUTA_INVALIDA".to_string()));
}

#[test]
fn evaluar_una_caja_que_caduca_antes_del_fin_del_periodo_no_se_usa() {
    let t = montar_f();
    t.bd.exec("UPDATE envase SET caducidad='2026-11-05' WHERE id=1")
        .unwrap();
    let e = eval(&t, &params());
    assert_eq!(e["validable"], false);
    assert!(codigos(&e, "avisos").contains(&"CAJA_EXCLUIDA_POR_CADUCIDAD".to_string()));
}

#[test]
fn evaluar_ajustes_de_validez_y_de_disposicion() {
    let t = montar_f();
    t.bd.exec("INSERT INTO ajuste(clave,valor) VALUES ('dias_validez_spd','10')")
        .unwrap();
    assert_eq!(
        eval(&t, &params())["caducidadSpd"]["caducidadSpd"],
        "2026-11-11"
    );
    let mut p20 = params();
    p20.evaluacion.dias_validez = Some(20.0);
    p20.evaluacion.justificacion = Some("Residencia lejana, entrega quincenal".into());
    assert!(
        codigos(&eval(&t, &p20), "bloqueos").contains(&"VALIDEZ_EXTENDIDA_NO_ACTIVADA".to_string())
    );
    t.bd.exec("INSERT INTO ajuste(clave,valor) VALUES ('validez_extendida_permitida','true')")
        .unwrap();
    let ok20 = eval(&t, &p20);
    assert_eq!(ok20["validable"], true);
    assert_eq!(ok20["caducidadSpd"]["fueraDeEstandar"], true);
    t.bd.exec("INSERT INTO ajuste(clave,valor) VALUES ('inicioDia','cronologico')")
        .unwrap();
    assert_eq!(eval(&t, &params())["mapas"][0]["filas"][0]["fecha"], DESDE);
}

#[test]
fn evaluar_una_alerta_de_calidad_excluye_la_caja_afectada() {
    let t = montar_f();
    t.bd.exec(
        "INSERT INTO alerta_calidad(referencia, cn, lote) VALUES ('R_21/2026','654321','MET1')",
    )
    .unwrap();
    let e = eval(&t, &params());
    assert_eq!(e["validable"], false);
    assert!(textos(&e, "avisos")
        .iter()
        .any(|a| a.contains("alerta de calidad")));
}

// ───────────────────────── borrador ─────────────────────────

#[test]
fn crear_guarda_un_borrador_con_lineas_y_sin_descontar_unidades() {
    let t = montar_f();
    let b = prep(&t);
    assert_eq!(json(&b)["estado"], "borrador");
    let idp = b.id_publico.as_bytes();
    assert_eq!(idp.len(), 36);
    assert_eq!(idp[14], b'4');
    assert!(matches!(idp[19], b'8' | b'9' | b'a' | b'b'));
    assert_eq!(b.paciente_nombre, "Ana López Pérez");
    assert_eq!(b.fecha_fin, "2026-11-09");
    assert_eq!(b.caducidad_spd, "2026-11-15");
    assert_eq!(cuenta(&t, "preparacion_linea"), 21);
    assert_eq!(restantes(&t, 1).0, 28.0);
    assert_eq!(restantes(&t, 2).0, 30.0);
    assert!(t
        .auditadas
        .borrow()
        .iter()
        .any(|a| a.accion == "crear" && a.entidad == "preparacion"));
    assert!(t.persistencias() > 0);
}

#[test]
fn crear_con_bloqueos_de_datos_no_guarda_nada() {
    let t = montar_f();
    t.bd.exec("UPDATE envase SET unidades_restantes = 3 WHERE id = 1")
        .unwrap();
    let f = ko(ciclo::crear_preparacion(&t, Some(&params())));
    assert_eq!(f.codigo, "BLOQUEOS");
    assert!(f.mensaje.contains("faltan"), "{}", f.mensaje);
    assert_eq!(cuenta(&t, "preparacion"), 0);
}

#[test]
fn crear_el_rol_y_el_consentimiento_no_impiden_el_borrador() {
    let t = montar(Some(Tecnico), false);
    assert_eq!(json(&prep(&t))["estado"], "borrador");
}

#[test]
fn crear_un_administrativo_no_prepara() {
    let t = montar(Some(Administrativo), true);
    assert_eq!(
        ko(ciclo::crear_preparacion(&t, Some(&params()))).codigo,
        "PERMISO"
    );
    assert_eq!(ko(ciclo::marcar_preparada(&t, 1.0)).codigo, "PERMISO");
    assert_eq!(
        ko(ciclo::anular_preparacion(&t, 1.0, "por probar")).codigo,
        "PERMISO"
    );
}

#[test]
fn crear_temperatura_y_humedad_fuera_de_rango_dejan_nota_valores_absurdos_fallan() {
    let t = montar_f();
    let mut p = params();
    p.temperatura = Some(28.0);
    p.humedad = Some(70.0);
    p.observaciones = Some("Sala B".into());
    let b = prep_con(&t, &p);
    let o = b.observaciones.clone().unwrap_or_default();
    assert!(o.contains("Sala B"));
    assert!(o.contains("temperatura de la sala fuera de 15-25"));
    assert!(o.contains("humedad de la sala fuera de 40-60"));
    assert_eq!(b.temperatura, Some(28.0));
    let mut h = params();
    h.humedad = Some(500.0);
    ko(ciclo::crear_preparacion(&t, Some(&h)));
    // `temperatura: '20'` (texto) no llega al servicio: lo rechaza la deserialización del argumento.
    assert!(serde_json::from_value::<CrearPreparacionParams>(serde_json::json!({
        "pacienteId": 1, "desde": DESDE, "dias": 7, "fechaPreparacion": "2026-11-02", "temperatura": "20"
    }))
    .is_err());
}

#[test]
fn crear_validez_extendida_queda_marcada_con_su_justificacion() {
    let t = montar_f();
    t.bd.exec("INSERT INTO ajuste(clave,valor) VALUES ('validez_extendida_permitida','1')")
        .unwrap();
    let mut p = params();
    p.evaluacion.dias_validez = Some(20.0);
    p.evaluacion.justificacion = Some("Entrega quincenal a residencia".into());
    let b = prep_con(&t, &p);
    assert!(b.fuera_de_estandar);
    assert_eq!(b.validez_dias, 20);
    assert!(b
        .justificacion_validez
        .unwrap_or_default()
        .contains("quincenal"));
}

#[test]
fn solape_no_se_prepara_dos_veces_el_mismo_periodo_dos_borradores_si() {
    let t = montar_f();
    let a = prep(&t);
    prep(&t); // dos borradores no se pisan
    ok(ciclo::marcar_preparada(&t, a.id as f64));
    assert_eq!(
        ko(ciclo::crear_preparacion(&t, Some(&params()))).codigo,
        "PERIODO_SOLAPADO"
    );
    let siguiente = prep_con(&t, &con("2026-11-10", 6.0));
    assert_eq!(json(&siguiente)["estado"], "borrador");
}

// ───────────────────────── preparada ─────────────────────────

#[test]
fn marcar_preparada_pone_quien_y_cuando_solo_desde_borrador() {
    let t = montar(Some(Tecnico), true);
    let p = preparada(&t);
    assert_eq!(json(&p)["estado"], "preparado");
    assert_eq!(p.preparado_por.as_deref(), Some("Técnico Prueba"));
    assert_eq!(p.preparado_en.as_deref(), Some("2026-11-02T09:00:00Z"));
    assert_eq!(
        ko(ciclo::marcar_preparada(&t, p.id as f64)).codigo,
        "ESTADO"
    );
    assert_eq!(cuenta(&t, "preparacion_linea"), 21);
}

#[test]
fn marcar_preparada_recalcula_la_caducidad_con_la_fecha_real_de_preparacion() {
    let t = montar_f();
    let b = prep(&t);
    mover_reloj(&t, "2026-11-03T09:00:00Z");
    assert_eq!(
        ok(ciclo::marcar_preparada(&t, b.id as f64)).caducidad_spd,
        "2026-11-16"
    );
}

#[test]
fn marcar_preparada_pasado_el_primer_dia_de_administracion_no_se_puede() {
    let t = montar_f();
    let b = prep(&t);
    mover_reloj(&t, "2026-11-05T09:00:00Z");
    let e = ko(ciclo::marcar_preparada(&t, b.id as f64));
    assert!(
        e.mensaje.contains("posterior al primer día"),
        "{}",
        e.mensaje
    );
}

#[test]
fn marcar_preparada_si_desde_el_borrador_cambio_el_stock_no_avanza() {
    let t = montar_f();
    let b = prep(&t);
    t.bd.exec("UPDATE envase SET estado='retirado' WHERE id=1")
        .unwrap();
    assert_eq!(
        ko(ciclo::marcar_preparada(&t, b.id as f64)).codigo,
        "BLOQUEOS"
    );
    assert_eq!(obtener_estado(&t, b.id), "borrador");
}

// ───────────────────────── validar ─────────────────────────

#[test]
fn ciclo_completo_borrador_preparado_validado_entregado() {
    let t = montar_f();
    let b = prep(&t);
    let p = ok(ciclo::marcar_preparada(&t, b.id as f64));
    let v = ok(validar(&t, p.id));
    assert_eq!(json(&v)["estado"], "validado");
    assert_eq!(v.validado_por.as_deref(), Some("Farma Prueba"));
    assert_eq!(v.validado_en.as_deref(), Some("2026-11-02T09:00:00Z"));
    let e = ok(ciclo::registrar_entrega(
        &t,
        v.id as f64,
        Some(&entrega("Ana López Pérez", None, Some("Con prospectos"))),
    ));
    assert_eq!(json(&e)["estado"], "entregado");
    let (a, por): (String, i64) =
        t.bd.query_row(
            "SELECT entregado_a, entregado_por FROM entrega WHERE preparacion_id = ?",
            [b.id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap();
    assert_eq!(a, "Ana López Pérez");
    assert_eq!(por, uid(&t, Farmaceutico));
}

#[test]
fn validar_descuenta_las_unidades_de_las_cajas() {
    let t = montar_f();
    validada(&t);
    assert_eq!(restantes(&t, 1).0, 14.0);
    assert_eq!(restantes(&t, 2).0, 23.0);
    assert_eq!(restantes(&t, 1).1, "en_uso");
}

#[test]
fn validar_la_caja_que_llega_a_0_queda_agotada_y_cerrada() {
    let t = montar_f();
    t.bd.exec("UPDATE envase SET unidades_inicio = 14, unidades_restantes = 14 WHERE id = 1")
        .unwrap();
    validada(&t);
    let (u, e, cerrado, motivo): (f64, String, String, String) =
        t.bd.query_row(
            "SELECT unidades_restantes, estado, cerrado_en, motivo_cierre FROM envase WHERE id = 1",
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )
        .unwrap();
    assert_eq!(u, 0.0);
    assert_eq!(e, "agotado");
    assert_eq!(cerrado, "2026-11-02T09:00:00Z");
    assert!(motivo.contains("Agotado"));
}

#[test]
fn validar_un_tecnico_y_un_administrativo_no_validan_nada_cambia() {
    let t = montar(Some(Tecnico), true);
    let p = preparada(&t);
    assert_eq!(ko(validar(&t, p.id)).codigo, "ROL_NO_PUEDE_VALIDAR");
    usar(&t, Administrativo);
    assert_eq!(ko(validar(&t, p.id)).codigo, "ROL_NO_PUEDE_VALIDAR");
    assert_eq!(restantes(&t, 1).0, 28.0);
    assert_eq!(obtener_estado(&t, p.id), "preparado");
}

#[test]
fn validar_el_titular_tambien_puede_y_otra_persona_no_deja_nota_de_mismo_usuario() {
    let t = montar(Some(Tecnico), true);
    let p = preparada(&t);
    usar(&t, Titular);
    ok(validar(&t, p.id));
    let a = t.auditadas.borrow();
    let val = a.iter().find(|a| a.accion == "validar").unwrap();
    assert_eq!(val.motivo, None);
}

#[test]
fn validar_sin_consentimiento_no_se_valida() {
    let t = montar(Some(Farmaceutico), false);
    let p = preparada(&t);
    let f = ko(validar(&t, p.id));
    assert_eq!(f.codigo, "BLOQUEOS");
    assert!(
        f.mensaje.to_lowercase().contains("consentimientos"),
        "{}",
        f.mensaje
    );
    assert_eq!(restantes(&t, 1).0, 28.0);
}

#[test]
fn validar_un_consentimiento_revocado_despues_de_preparar_frena_la_validacion() {
    let t = montar_f();
    let p = preparada(&t);
    t.bd.exec("UPDATE documento_firmado SET revocado_en='2026-11-02T09:30:00Z', motivo_revocacion='baja' WHERE firmante='Ana López Pérez' AND plantilla_id = (SELECT id FROM plantilla_documento WHERE codigo = 'consentimiento_spd')").unwrap();
    assert!(ko(validar(&t, p.id)).mensaje.contains("revocados"));
}

#[test]
fn validar_un_consentimiento_desactualizado_frena_la_validacion() {
    let t = montar_f();
    let p = preparada(&t);
    t.bd.exec("INSERT INTO plantilla_documento(codigo, version, titulo, cuerpo, vigente) VALUES ('consentimiento_spd', 2, 'Nuevo', 'texto', 1)").unwrap();
    assert!(ko(validar(&t, p.id)).mensaje.contains("desactualizados"));
}

#[test]
fn validar_el_farmaceutico_que_preparo_puede_validar_y_queda_anotado() {
    let t = montar_f();
    let p = preparada(&t);
    ok(validar(&t, p.id));
    let a = t.auditadas.borrow();
    let val = a.iter().find(|a| a.accion == "validar").unwrap();
    assert!(val
        .motivo
        .clone()
        .unwrap_or_default()
        .contains("mismo usuario"));
    assert!(a
        .iter()
        .any(|a| a.accion == "modificar" && a.entidad == "envase"));
}

#[test]
fn validar_solo_se_valida_lo_preparado() {
    let t = montar_f();
    let b = prep(&t);
    assert_eq!(ko(validar(&t, b.id)).codigo, "ESTADO");
    ko(validar(&t, 999));
    assert_eq!(
        ko(ciclo::validar_preparacion(&t, 1.5, None)).codigo,
        "VALIDACION"
    );
}

#[test]
fn validar_dos_validaciones_seguidas_la_segunda_falla_y_se_descuenta_una_sola_vez() {
    let t = montar_f();
    let p = preparada(&t);
    let r = [validar(&t, p.id).is_ok(), validar(&t, p.id).is_ok()];
    assert_eq!(r.iter().filter(|x| **x).count(), 1);
    assert_eq!(restantes(&t, 1).0, 14.0);
    assert_eq!(restantes(&t, 2).0, 23.0);
}

#[test]
fn validar_si_la_pauta_cambio_despues_de_preparar_el_blister_ya_no_vale() {
    let t = montar_f();
    let p = preparada(&t);
    pauta(
        &t,
        1,
        &[(1, 1.0), (2, 1.0), (3, 1.0)],
        2,
        "2026-11-01",
        "diario",
        None,
    );
    let f = ko(validar(&t, p.id));
    assert!(
        ["PREPARACION_DESACTUALIZADA", "BLOQUEOS"].contains(&f.codigo.as_str()),
        "{}",
        f.codigo
    );
    assert_eq!(restantes(&t, 1).0, 28.0);
    assert_eq!(obtener_estado(&t, p.id), "preparado");
}

#[test]
fn validar_una_pauta_nueva_que_no_cambia_el_reparto_si_se_valida() {
    let t = montar_f();
    let p = preparada(&t);
    pauta(
        &t,
        1,
        &[(1, 1.0), (3, 1.0)],
        2,
        "2026-11-01",
        "diario",
        None,
    );
    assert_eq!(json(&ok(validar(&t, p.id)))["estado"], "validado");
}

#[test]
fn validar_un_cambio_de_pauta_con_menos_tomas_se_detecta_como_desactualizado() {
    let t = montar_f();
    let p = preparada(&t);
    pauta(&t, 1, &[(1, 1.0)], 2, "2026-11-01", "diario", None);
    assert_eq!(ko(validar(&t, p.id)).codigo, "PREPARACION_DESACTUALIZADA");
}

#[test]
fn validar_una_alerta_de_calidad_posterior_bloquea_la_validacion() {
    let t = montar_f();
    let p = preparada(&t);
    t.bd.exec(
        "INSERT INTO alerta_calidad(referencia, cn, lote) VALUES ('R_30/2026','654321','MET1')",
    )
    .unwrap();
    assert_eq!(ko(validar(&t, p.id)).codigo, "BLOQUEOS");
    assert_eq!(restantes(&t, 1).0, 28.0);
}

#[test]
fn validar_una_medicacion_nueva_sin_cajas_bloquea() {
    let t = montar_f();
    let p = preparada(&t);
    t.bd.exec("INSERT INTO tratamiento(id, paciente_id, principio_activo, emblistable) VALUES (5,1,'Nuevo',1)").unwrap();
    pauta_simple(&t, 5, &[(2, 1.0)]);
    // Se dice lo que ha pasado (un medicamento nuevo), no su consecuencia («faltan unidades»).
    let e = ko(validar(&t, p.id));
    assert_eq!(e.codigo, "PREPARACION_DESACTUALIZADA");
    assert!(
        e.mensaje.contains("Nuevo") && e.mensaje.contains("desde el 03/11/2026"),
        "{}",
        e.mensaje
    );
}

#[test]
fn validar_si_la_caja_ya_la_consumio_otra_preparacion_falla() {
    let t = montar_f();
    let p = preparada(&t);
    t.bd.exec("UPDATE envase SET unidades_restantes = 5 WHERE id = 1")
        .unwrap();
    assert_eq!(ko(validar(&t, p.id)).codigo, "BLOQUEOS");
}

#[test]
fn validar_paciente_dado_de_baja_tras_preparar_no_se_valida() {
    let t = montar_f();
    let p = preparada(&t);
    t.bd.exec("UPDATE paciente SET estado='fallecido' WHERE id=1")
        .unwrap();
    assert!(ko(validar(&t, p.id)).mensaje.contains("fallecido"));
}

#[test]
fn validar_es_una_transaccion_si_falla_a_mitad_no_queda_nada_a_medias() {
    let t = montar_f();
    let p = preparada(&t);
    t.bd.exec("CREATE TRIGGER fallo_forzado BEFORE UPDATE ON envase WHEN NEW.id = 2 BEGIN SELECT RAISE(ABORT, 'fallo forzado'); END;").unwrap();
    ko(validar(&t, p.id));
    assert_eq!(restantes(&t, 1).0, 28.0);
    assert_eq!(restantes(&t, 2).0, 30.0);
    assert_eq!(obtener_estado(&t, p.id), "preparado");
    let v: Option<i64> =
        t.bd.query_row(
            "SELECT validado_por FROM preparacion WHERE id = ?",
            [p.id],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(v, None);
    t.bd.exec("DROP TRIGGER fallo_forzado").unwrap();
    assert_eq!(json(&ok(validar(&t, p.id)))["estado"], "validado");
}

#[test]
fn validar_dos_lotes_en_la_misma_toma_se_reparten_y_se_descuentan_por_caja() {
    let t = montar_f();
    t.bd.exec("UPDATE envase SET unidades_restantes = 10, unidades_inicio = 10 WHERE id = 1")
        .unwrap();
    envase(&t, "654321", Some(1), "MET2", "2029-01-31", 28.0);
    validada(&t);
    assert_eq!((restantes(&t, 1).0, restantes(&t, 3).0), (0.0, 24.0));
    assert_eq!(restantes(&t, 1).1, "agotado");
}

#[test]
fn la_auditoria_registra_crear_preparar_validar_entregar_y_queda_encadenada() {
    let t = montar_f();
    let v = validada(&t);
    ok(ciclo::registrar_entrega(
        &t,
        v.id as f64,
        Some(&entrega("Ana", None, None)),
    ));
    let acciones: Vec<String> = t
        .auditadas
        .borrow()
        .iter()
        .filter(|a| a.entidad == "preparacion")
        .map(|a| a.accion.clone())
        .collect();
    assert_eq!(acciones, ["crear", "preparar", "validar", "entregar"]);
    let mut st =
        t.bd.prepare("SELECT hash, hash_previo FROM auditoria ORDER BY id")
            .unwrap();
    let filas: Vec<(String, String)> = st
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
        .unwrap()
        .map(|x| x.unwrap())
        .collect();
    for i in 1..filas.len() {
        assert_eq!(filas[i].1, filas[i - 1].0);
    }
}

// ───────────────────────── entrega ─────────────────────────

#[test]
fn entrega_solo_si_esta_validada_con_destinatario_una_sola_vez() {
    let t = montar_f();
    let p = preparada(&t);
    let id = p.id as f64;
    assert_eq!(
        ko(ciclo::registrar_entrega(
            &t,
            id,
            Some(&entrega("Ana", None, None))
        ))
        .codigo,
        "ESTADO"
    );
    ok(validar(&t, p.id));
    ko(ciclo::registrar_entrega(
        &t,
        id,
        Some(&entrega("  ", None, None)),
    ));
    ko(ciclo::registrar_entrega(&t, id, None));
    ok(ciclo::registrar_entrega(
        &t,
        id,
        Some(&entrega("Ana", None, None)),
    ));
    assert_eq!(
        ko(ciclo::registrar_entrega(
            &t,
            id,
            Some(&entrega("Ana", None, None))
        ))
        .codigo,
        "ESTADO"
    );
    assert_eq!(cuenta(&t, "entrega"), 1);
}

#[test]
fn entrega_a_un_contacto_debe_ser_del_paciente_y_estar_autorizado() {
    let t = montar_f();
    t.bd.exec("INSERT INTO paciente(id,id_publico,nombre,apellido1) VALUES (2,'bbbbbbbb-2222-4222-8222-222222222222','Otro','Paciente')").unwrap();
    t.bd.exec("INSERT INTO contacto(id,paciente_id,tipo,nombre,autorizado_recoger) VALUES (1,1,'cuidador','Luis',0)").unwrap();
    t.bd.exec("INSERT INTO contacto(id,paciente_id,tipo,nombre,autorizado_recoger) VALUES (2,1,'cuidador','Marta',1)").unwrap();
    t.bd.exec("INSERT INTO contacto(id,paciente_id,tipo,nombre) VALUES (3,2,'cuidador','Ajeno')")
        .unwrap();
    t.bd.exec(
        "INSERT INTO contacto(id,paciente_id,tipo,nombre) VALUES (4,1,'representante_legal','Rep')",
    )
    .unwrap();
    let v = validada(&t);
    let id = v.id as f64;
    assert_eq!(
        ko(ciclo::registrar_entrega(
            &t,
            id,
            Some(&entrega("Luis", Some(1.0), None))
        ))
        .codigo,
        "NO_AUTORIZADO"
    );
    ko(ciclo::registrar_entrega(
        &t,
        id,
        Some(&entrega("Ajeno", Some(3.0), None)),
    ));
    ok(ciclo::registrar_entrega(
        &t,
        id,
        Some(&entrega("Marta", Some(2.0), None)),
    ));
    let c: i64 =
        t.bd.query_row("SELECT contacto_id FROM entrega", [], |r| r.get(0))
            .unwrap();
    assert_eq!(c, 2);
    assert!(prep_con(&t, &con("2026-11-10", 6.0)).id > 0);
}

#[test]
fn entrega_un_representante_legal_puede_recoger_aunque_no_tenga_el_marcador() {
    let t = montar_f();
    t.bd.exec(
        "INSERT INTO contacto(id,paciente_id,tipo,nombre) VALUES (4,1,'representante_legal','Rep')",
    )
    .unwrap();
    let v = validada(&t);
    assert_eq!(
        json(&ok(ciclo::registrar_entrega(
            &t,
            v.id as f64,
            Some(&entrega("Rep", Some(4.0), None))
        )))["estado"],
        "entregado"
    );
}

#[test]
fn entrega_una_alerta_de_calidad_llegada_tras_validar_la_frena() {
    let t = montar_f();
    let v = validada(&t);
    t.bd.exec(
        "INSERT INTO alerta_calidad(referencia, cn, lote) VALUES ('R_77/2026','123456','ENA1')",
    )
    .unwrap();
    assert_eq!(
        ko(ciclo::registrar_entrega(
            &t,
            v.id as f64,
            Some(&entrega("Ana", None, None))
        ))
        .codigo,
        "ALERTA_CALIDAD"
    );
    assert_eq!(obtener_estado(&t, v.id), "validado");
}

// ───────────────────────── anulación ─────────────────────────

#[test]
fn anular_exige_motivo_un_borrador_no_devuelve_nada() {
    let t = montar_f();
    let b = prep(&t);
    let id = b.id as f64;
    ko(ciclo::anular_preparacion(&t, id, "x"));
    let a = ok(ciclo::anular_preparacion(&t, id, "Cambio de tratamiento"));
    assert_eq!(json(&a)["estado"], "anulado");
    assert_eq!(restantes(&t, 1).0, 28.0);
    let m: String =
        t.bd.query_row("SELECT motivo_anulacion FROM preparacion", [], |r| r.get(0))
            .unwrap();
    assert_eq!(m, "Cambio de tratamiento");
    assert_eq!(
        ko(ciclo::anular_preparacion(&t, id, "otra vez más")).codigo,
        "ESTADO"
    );
}

#[test]
fn anular_una_validada_devuelve_las_unidades_y_reabre_la_caja_agotada() {
    let t = montar_f();
    t.bd.exec("UPDATE envase SET unidades_inicio = 14, unidades_restantes = 14 WHERE id = 1")
        .unwrap();
    let v = validada(&t);
    assert_eq!(restantes(&t, 1).1, "agotado");
    let a = ok(ciclo::anular_preparacion(
        &t,
        v.id as f64,
        "Error al preparar",
    ));
    assert_eq!(restantes(&t, 1), (14.0, "en_uso".to_string()));
    assert_eq!(restantes(&t, 2).0, 30.0);
    assert!(a
        .observaciones
        .unwrap_or_default()
        .contains("unidades devueltas"));
    let c: Option<String> =
        t.bd.query_row("SELECT cerrado_en FROM envase WHERE id = 1", [], |r| {
            r.get(0)
        })
        .unwrap();
    assert_eq!(c, None);
}

#[test]
fn anular_una_entregada_no_devuelve_unidades_y_lo_dice() {
    let t = montar_f();
    let v = validada(&t);
    ok(ciclo::registrar_entrega(
        &t,
        v.id as f64,
        Some(&entrega("Ana", None, None)),
    ));
    let a = ok(ciclo::anular_preparacion(
        &t,
        v.id as f64,
        "Retirada por alerta",
    ));
    assert_eq!(restantes(&t, 1).0, 14.0);
    assert!(a
        .observaciones
        .unwrap_or_default()
        .contains("NO se devuelven"));
    let au = t.auditadas.borrow();
    assert!(au
        .iter()
        .find(|x| x.accion == "anular")
        .unwrap()
        .motivo
        .clone()
        .unwrap_or_default()
        .contains("NO devueltas"));
}

#[test]
fn anular_una_validada_solo_farmaceutico_o_titular() {
    let t = montar_f();
    let v = validada(&t);
    usar(&t, Tecnico);
    assert_eq!(
        ko(ciclo::anular_preparacion(&t, v.id as f64, "Lo anulo yo")).codigo,
        "PERMISO"
    );
    assert_eq!(restantes(&t, 1).0, 14.0);
    usar(&t, Farmaceutico);
    let b = prep_con(&t, &con("2026-11-10", 6.0));
    usar(&t, Tecnico);
    assert_eq!(
        json(&ok(ciclo::anular_preparacion(
            &t,
            b.id as f64,
            "Un borrador sí"
        )))["estado"],
        "anulado"
    );
}

#[test]
fn anular_no_devuelve_mas_de_lo_que_entro() {
    let t = montar_f();
    let v = validada(&t);
    t.bd.exec("UPDATE envase SET unidades_restantes = 28 WHERE id = 1")
        .unwrap();
    assert_eq!(
        ko(ciclo::anular_preparacion(&t, v.id as f64, "Datos raros")).codigo,
        "INCONSISTENCIA"
    );
    assert_eq!(obtener_estado(&t, v.id), "validado");
}

// ───────────────────────── consultas ─────────────────────────

#[test]
fn listar_filtra_por_paciente_y_estado_mas_reciente_primero() {
    let t = montar_f();
    let a = prep(&t);
    let b = prep_con(&t, &con("2026-11-10", 6.0));
    ok(ciclo::anular_preparacion(&t, a.id as f64, "No hacía falta"));
    let ids = |f: Option<FiltroPreparaciones>| {
        ok(ciclo::listar_preparaciones(&t, f.as_ref()))
            .iter()
            .map(|p| p.id)
            .collect::<Vec<_>>()
    };
    assert_eq!(ids(None), [b.id, a.id]);
    assert_eq!(
        ids(Some(FiltroPreparaciones {
            paciente_id: None,
            estado: Some(FiltroEstadoPreparacion::Anulado)
        })),
        [a.id]
    );
    assert!(ids(Some(FiltroPreparaciones {
        paciente_id: Some(99.0),
        estado: None
    }))
    .is_empty());
    assert_eq!(
        ids(Some(FiltroPreparaciones {
            paciente_id: None,
            estado: Some(FiltroEstadoPreparacion::Todas)
        }))
        .len(),
        2
    );
    // `estado: 'raro'` no llega al servicio: lo rechaza la deserialización.
    assert!(
        serde_json::from_value::<FiltroPreparaciones>(serde_json::json!({ "estado": "raro" }))
            .is_err()
    );
}

#[test]
fn obtener_en_vivo_mientras_es_borrador_instantanea_cuando_esta_validada() {
    let t = montar_f();
    let b = prep(&t);
    let vivo = json(&ok(ciclo::obtener_preparacion(&t, b.id as f64)));
    assert_eq!(vivo["evaluacion"]["validable"], true);
    let p = ok(ciclo::marcar_preparada(&t, b.id as f64));
    ok(validar(&t, p.id));
    let snap = json(&ok(ciclo::obtener_preparacion(&t, b.id as f64)));
    let e = &snap["evaluacion"];
    assert_eq!(e["bloqueos"].as_array().unwrap().len(), 0);
    assert_eq!(e["unidadesAsignadas"], 21.0);
    assert_eq!(
        e["caducidadSpd"]["caducidadSpd"],
        snap["preparacion"]["caducidadSpd"]
    );
    assert_eq!(
        e["leyenda"]
            .as_array()
            .unwrap()
            .iter()
            .map(|l| l["letra"].clone())
            .collect::<Vec<_>>(),
        ["A", "B"]
    );
    assert!(e["alveolos"]
        .as_array()
        .unwrap()
        .iter()
        .any(|a| !a["contenido"].as_array().unwrap().is_empty()));
}

#[test]
fn obtener_deja_rastro_de_lectura_inexistente_falla_sin_sesion_falla() {
    let t = montar_f();
    let b = prep(&t);
    ok(ciclo::obtener_preparacion(&t, b.id as f64));
    assert!(t
        .auditadas
        .borrow()
        .iter()
        .any(|a| a.accion == "ver" && a.entidad == "preparacion"));
    assert_eq!(
        ko(ciclo::obtener_preparacion(&t, 999.0)).codigo,
        "NO_ENCONTRADO"
    );
    t.cambiar_usuario(None);
    assert_eq!(
        ko(ciclo::obtener_preparacion(&t, b.id as f64)).codigo,
        "SIN_SESION"
    );
    assert_eq!(
        ko(ciclo::listar_preparaciones(&t, None)).codigo,
        "SIN_SESION"
    );
    assert_eq!(
        ko(ciclo::crear_preparacion(&t, Some(&params()))).codigo,
        "SIN_SESION"
    );
}

#[test]
fn cn_la_leyenda_lleva_el_cn_preferente_y_cada_linea_el_cn_de_la_caja() {
    let t = montar_f();
    let e = eval(&t, &params());
    assert_eq!(
        e["leyenda"]
            .as_array()
            .unwrap()
            .iter()
            .map(|l| l["cn"].clone())
            .collect::<Vec<_>>(),
        ["654321", "123456"]
    );
    assert!(e["lineasReparto"]
        .as_array()
        .unwrap()
        .iter()
        .all(|l| l["cn"]
            == if l["tratamientoId"] == 1 {
                "654321"
            } else {
                "123456"
            }));
    let v = validada(&t);
    let snap = json(&ok(ciclo::obtener_preparacion(&t, v.id as f64)))["evaluacion"].clone();
    assert_eq!(
        snap["leyenda"]
            .as_array()
            .unwrap()
            .iter()
            .map(|l| l["cn"].clone())
            .collect::<Vec<_>>(),
        ["654321", "123456"]
    );
    assert!(snap["lineasReparto"]
        .as_array()
        .unwrap()
        .iter()
        .all(|l| l["cn"].is_string()));
}

// ───────────── correcciones del tester clínico ─────────────

#[test]
fn aparte_una_caja_caducada_o_con_alerta_bloquea_su_lote_y_caducidad_salen_en_el_texto() {
    let t = montar_f();
    t.bd.exec("INSERT INTO tratamiento(id, paciente_id, principio_activo, dosis_texto, emblistable, motivo_no_emblistable) VALUES (3,1,'Insulina','100 UI',0,'nevera')").unwrap();
    t.bd.exec("INSERT INTO medicamento(cn,nombre,descripcion_estado) VALUES ('999999','Insulina Test','sin_datos')").unwrap();
    pauta_simple(&t, 3, &[(1, 1.0)]);
    let caja = envase(&t, "999999", Some(3), "INS-1", "2027-03-31", 3.0);
    let e = eval(&t, &params());
    assert_eq!(e["validable"], true, "{}", e["bloqueos"]);
    let b = prep(&t);
    let txt: String =
        t.bd.query_row(
            "SELECT texto FROM preparacion_aparte WHERE preparacion_id = ?",
            [b.id],
            |r| r.get(0),
        )
        .unwrap();
    assert!(txt.contains("lote INS-1, cad. 2027-03-31"), "{txt}");
    t.bd.run(
        "UPDATE envase SET caducidad = ? WHERE id = ?",
        params!["2026-11-05", caja],
    )
    .unwrap();
    assert!(codigos(&eval(&t, &params()), "bloqueos").contains(&"APARTE_CAJA_CADUCADA".to_string()));
    t.bd.run(
        "UPDATE envase SET caducidad = ? WHERE id = ?",
        params!["2027-03-31", caja],
    )
    .unwrap();
    t.bd.exec("INSERT INTO alerta_calidad(referencia, lote) VALUES ('R_INS','ins 1')")
        .unwrap();
    assert!(
        codigos(&eval(&t, &params()), "bloqueos").contains(&"APARTE_ALERTA_CALIDAD".to_string())
    );
}

#[test]
fn prn_marcado_emblistable_sale_como_a_demanda() {
    let t = montar_f();
    t.bd.exec("INSERT INTO tratamiento(id, paciente_id, principio_activo, dosis_texto, emblistable) VALUES (3,1,'Paracetamol','1 g',1)").unwrap();
    pauta(&t, 3, &[(1, 1.0)], 1, "2026-01-01", "si_precisa", None);
    let b = prep(&t);
    let txt: String =
        t.bd.query_row(
            "SELECT texto FROM preparacion_aparte WHERE preparacion_id = ? AND tratamiento_id = 3",
            [b.id],
            |r| r.get(0),
        )
        .unwrap();
    assert!(txt.starts_with("A DEMANDA: Paracetamol 1 g"), "{txt}");
}

#[test]
fn validar_con_opciones_vacias_es_igual_que_sin_opciones() {
    let t = montar_f();
    let p = preparada(&t);
    let v = ok(ciclo::validar_preparacion(
        &t,
        p.id as f64,
        Some(&OpcionesValidacion::default()),
    ));
    assert_eq!(json(&v)["estado"], "validado");
}

#[test]
fn entrega_sin_validar_la_frena_la_primera_barrera_y_no_deja_nada() {
    // Prueba añadida: el `UPDATE … WHERE estado = 'validado'` es una segunda barrera con el mismo código; sin esta
    // prueba, quitar la comprobación de estado no hacía fallar ninguna.
    let t = montar_f();
    let p = preparada(&t);
    let e = ko(ciclo::registrar_entrega(
        &t,
        p.id as f64,
        Some(&entrega("Ana", None, None)),
    ));
    assert_eq!(e.codigo, "ESTADO");
    assert!(
        e.mensaje
            .contains("Sólo se entrega una preparación validada (está «preparado»)"),
        "{}",
        e.mensaje
    );
    assert_eq!(cuenta(&t, "entrega"), 0);
}
