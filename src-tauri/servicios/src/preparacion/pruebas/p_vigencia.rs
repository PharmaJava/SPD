//! Un blíster ya hecho frente a la pauta de hoy: al abrir «Validar», al entregar (de uno en uno y por lotes) y en la
//! fila de la residencia. Datos inventados.

use super::p_flujo::{con_equivalente, omision, sustitucion};
use super::p_residencia::{lote, montar_residencia, pedir_entrega, recoge, validada_de};
use super::*;
use crate::clinica::tratamientos::finalizar_tratamiento;
use crate::contrato::{
    ComprobacionEntrega, EntregaEntrada, EstadoBlisterLote as E, OpcionesMarcarPreparada,
    OpcionesValidacion, RelacionRecoge,
};
use crate::preparacion::{entrega, residencia};

fn entregar(t: &ContextoPruebas, id: i64) -> ResultadoSpd<PreparacionDto> {
    ciclo::registrar_entrega(
        t,
        id as f64,
        Some(&EntregaEntrada {
            entregado_a: "Ana López Pérez".into(),
            contacto_id: None,
            observaciones: None,
            relacion: Some(RelacionRecoge::Paciente),
            documento: Some("12345678Z".into()),
            documento_extranjero: None,
            firma_png: None,
            confirmar_no_autorizado: None,
        }),
    )
}

fn comprobar(t: &ContextoPruebas, id: i64) -> ComprobacionEntrega {
    ok(entrega::comprobar_entrega(t, id as f64))
}

/// La pantalla (antes) y la entrega (al hacerla) dicen lo mismo, y no se entrega. Devuelve el mensaje.
fn no_se_entrega(t: &ContextoPruebas, id: i64, codigo: &str) -> String {
    let c = comprobar(t, id);
    assert!(!c.entregable);
    assert_eq!(json(&c)["impedimentos"][0]["codigo"], codigo);
    let e = ko(entregar(t, id));
    assert_eq!(e.codigo, codigo, "{}", e.mensaje);
    for i in &c.impedimentos {
        assert!(e.mensaje.contains(&i.texto), "{} / {}", e.mensaje, i.texto);
    }
    assert_eq!(cuenta(t, "entrega"), 0);
    let p = ok(ciclo::obtener_preparacion(t, id as f64)).preparacion;
    assert_eq!(json(&p)["estado"], "validado");
    e.mensaje
}

// ───────────────────────────── entrega ─────────────────────────────

#[test]
fn si_nada_ha_cambiado_se_entrega_aunque_las_cajas_ya_esten_descontadas() {
    let t = montar_f();
    let v = validada(&t);
    // La metformina se queda a 14 de 28 y ya no daría para… otra caja: no importa, se comparan tomas.
    t.bd.exec("UPDATE envase SET unidades_restantes = 0, estado = 'agotado' WHERE id = 1")
        .unwrap();
    // Una versión nueva de la pauta que manda lo mismo tampoco es un cambio.
    pauta(
        &t,
        1,
        &[(1, 1.0), (3, 1.0)],
        2,
        "2026-11-04",
        "diario",
        None,
    );
    let c = comprobar(&t, v.id);
    assert!(c.entregable && c.impedimentos.is_empty() && c.que_hacer.is_none());
    ok(entregar(&t, v.id));
}

#[test]
fn con_la_pauta_cambiada_tras_validar_no_se_entrega_y_se_dice_que_ha_cambiado() {
    let t = montar_f();
    let v = validada(&t);
    pauta(&t, 1, &[(1, 1.0)], 2, "2026-11-05", "diario", None);
    let m = no_se_entrega(&t, v.id, "PAUTA_CAMBIADA");
    assert!(
        m.contains("Metformina 850 mg: la pauta ha cambiado desde el 05/11/2026"),
        "{m}"
    );
    assert!(m.contains("Corregir este blíster"), "{m}");
    assert_eq!(json(&comprobar(&t, v.id))["salida"], "corregir");
}

#[test]
fn con_un_tratamiento_finalizado_tras_validar_no_se_entrega() {
    let t = montar_f();
    let v = validada(&t);
    ok(finalizar_tratamiento(
        &t,
        2.0,
        Some("Lo suspende su médica"),
    ));
    let m = no_se_entrega(&t, v.id, "PAUTA_CAMBIADA");
    assert!(
        m.contains("Enalapril 10 mg: ya no se toma desde el 03/11/2026"),
        "{m}"
    );
}

#[test]
fn un_medicamento_nuevo_tras_validar_tambien_frena_la_entrega() {
    let t = montar_f();
    let v = validada(&t);
    t.bd.exec("INSERT INTO tratamiento(id, paciente_id, principio_activo, dosis_texto, emblistable) VALUES (5,1,'Nuevazol','5 mg',1)").unwrap();
    // Sin pauta todavía no se sabe si va o no en estos días: ante la duda, no se entrega.
    let m = no_se_entrega(&t, v.id, "PAUTA_CAMBIADA");
    assert!(m.contains("Nuevazol"), "{m}");
    pauta(&t, 5, &[(1, 1.0)], 1, "2026-11-06", "diario", None);
    let m = no_se_entrega(&t, v.id, "PAUTA_CAMBIADA");
    assert!(
        m.contains("Nuevazol 5 mg: medicamento nuevo desde el 06/11/2026"),
        "{m}"
    );
    // Si empieza después de los días del blíster, no le afecta.
    t.bd.exec("UPDATE pauta_version SET vigente_desde = '2026-11-10' WHERE tratamiento_id = 5")
        .unwrap();
    ok(entregar(&t, v.id));
}

#[test]
fn lo_que_se_toma_aparte_tambien_cuenta_porque_sale_en_la_etiqueta() {
    let t = montar_f();
    t.bd.exec("INSERT INTO tratamiento(id, paciente_id, principio_activo, dosis_texto, emblistable, motivo_no_emblistable) VALUES (5,1,'Gotazol','1 mg/ml',0,'gotas')").unwrap();
    pauta_simple(&t, 5, &[(1, 1.0)]);
    let v = validada(&t);
    assert!(comprobar(&t, v.id).entregable);
    pauta(&t, 5, &[(1, 2.0)], 2, "2026-11-04", "diario", None);
    let m = no_se_entrega(&t, v.id, "PAUTA_CAMBIADA");
    assert!(
        m.contains("Gotazol 1 mg/ml (aparte)") && m.contains("04/11/2026"),
        "{m}"
    );
    // Y uno que aparece aparte después de validar.
    t.bd.exec("DELETE FROM pauta_dosis WHERE pauta_version_id IN (SELECT id FROM pauta_version WHERE tratamiento_id = 5 AND version = 2)").unwrap();
    t.bd.exec("DELETE FROM pauta_version WHERE tratamiento_id = 5 AND version = 2")
        .unwrap();
    assert!(comprobar(&t, v.id).entregable);
    t.bd.exec("INSERT INTO tratamiento(id, paciente_id, principio_activo, emblistable, motivo_no_emblistable) VALUES (6,1,'Jarabol',0,'jarabe')").unwrap();
    let m = no_se_entrega(&t, v.id, "PAUTA_CAMBIADA");
    assert!(m.contains("Jarabol: es nuevo y se toma aparte"), "{m}");
}

#[test]
fn cambiar_la_dosis_del_medicamento_en_su_ficha_frena_la_entrega() {
    let t = montar_f();
    let v = validada(&t);
    t.bd.exec("UPDATE tratamiento SET dosis_texto = '20 mg' WHERE id = 2")
        .unwrap();
    let m = no_se_entrega(&t, v.id, "PAUTA_CAMBIADA");
    assert!(
        m.contains("Enalapril 10 mg") && m.contains("Enalapril 20 mg"),
        "{m}"
    );
}

#[test]
fn lo_omitido_y_lo_sustituido_en_el_blister_no_es_un_cambio_de_pauta() {
    let t = montar_f();
    con_equivalente(&t);
    let b = prep(&t);
    ok(ciclo::marcar_preparada_con(
        &t,
        b.id as f64,
        Some(&OpcionesMarcarPreparada {
            omisiones: Some(vec![omision(2, "Suspendido por su médico")]),
            sustituciones: Some(vec![sustitucion()]),
            ..Default::default()
        }),
    ));
    ok(ciclo::validar_preparacion(
        &t,
        b.id as f64,
        Some(&OpcionesValidacion {
            aceptar_omisiones: Some(true),
            ..Default::default()
        }),
    ));
    let c = comprobar(&t, b.id);
    assert!(c.entregable, "{:?}", c.impedimentos);
    // Pero si cambia la pauta del sustituido, sí.
    pauta(
        &t,
        1,
        &[(1, 2.0), (3, 1.0)],
        2,
        "2026-11-03",
        "diario",
        None,
    );
    no_se_entrega(&t, b.id, "PAUTA_CAMBIADA");
}

#[test]
fn un_blister_caducado_o_de_un_paciente_que_no_esta_activo_no_se_entrega() {
    let t = montar_f();
    let v = validada(&t);
    // Caduca el 15 (14 días contando el 2): el 15 todavía vale.
    assert_eq!(json(&v)["caducidadSpd"], "2026-11-15");
    mover_reloj(&t, "2026-11-15T09:00:00Z");
    assert!(comprobar(&t, v.id).entregable);
    mover_reloj(&t, "2026-11-16T09:00:00Z");
    let m = no_se_entrega(&t, v.id, "SPD_CADUCADO");
    assert!(m.contains("15/11/2026"), "{m}");
    assert_eq!(json(&comprobar(&t, v.id))["salida"], "anular_y_preparar");
    mover_reloj(&t, "2026-11-02T10:00:00Z");
    for estado in ["baja", "fallecido", "pausado"] {
        t.bd.run("UPDATE paciente SET estado = ? WHERE id = 1", [estado])
            .unwrap();
        let m = no_se_entrega(&t, v.id, "PACIENTE_NO_ACTIVO");
        assert!(!m.contains("Corregir"), "{m}");
    }
}

#[test]
fn se_dice_antes_de_mirar_quien_recoge() {
    let t = montar_f();
    let v = validada(&t);
    ok(finalizar_tratamiento(
        &t,
        2.0,
        Some("Lo suspende su médica"),
    ));
    // Sin datos de quien recoge: lo que se dice es que ese blíster no se entrega, no que falta un DNI.
    assert_eq!(
        ko(ciclo::registrar_entrega(&t, v.id as f64, None)).codigo,
        "PAUTA_CAMBIADA"
    );
    // Cualquiera con sesión puede verlo; de un blíster que no está validado no hay nada que comprobar.
    usar(&t, RolUsuario::Administrativo);
    assert!(!comprobar(&t, v.id).entregable);
    usar(&t, RolUsuario::Farmaceutico);
    let otro = ok(ciclo::crear_preparacion(&t, Some(&con("2026-11-10", 3.0))));
    assert_eq!(
        ko(entrega::comprobar_entrega(&t, otro.id as f64)).codigo,
        "ESTADO"
    );
}

#[test]
fn un_blister_validado_con_una_version_anterior_se_comprueba_con_lo_que_se_guardaba() {
    let t = montar_f();
    t.bd.exec("INSERT INTO tratamiento(id, paciente_id, principio_activo, emblistable, motivo_no_emblistable) VALUES (5,1,'Gotazol',0,'gotas')").unwrap();
    pauta_simple(&t, 5, &[(1, 1.0)]);
    let v = validada(&t);
    // Como si lo hubiera validado la 2.4: no consta con qué nombre ni qué pauta tenía lo de aparte.
    t.bd.exec("DROP TRIGGER preparacion_pauta_sin_delete; DELETE FROM preparacion_pauta;")
        .unwrap();
    pauta(&t, 5, &[(1, 2.0)], 2, "2026-11-04", "diario", None);
    assert!(comprobar(&t, v.id).entregable);
    // Las tomas del blíster sí constan, y si algo de aparte deja de tomarse, también.
    pauta(&t, 2, &[(1, 2.0)], 2, "2026-11-04", "diario", None);
    let m = no_se_entrega(&t, v.id, "PAUTA_CAMBIADA");
    assert!(m.contains("Enalapril") && !m.contains("Gotazol"), "{m}");
    ok(finalizar_tratamiento(&t, 5.0, Some("Ya no las necesita")));
    assert!(no_se_entrega(&t, v.id, "PAUTA_CAMBIADA").contains("Gotazol"));
}

#[test]
fn la_residencia_no_da_por_listo_ni_entrega_un_blister_con_la_pauta_cambiada() {
    let t = montar_residencia();
    let ana = validada_de(&t, 1.0);
    let luis = validada_de(&t, 2.0);
    let fila = |t: &ContextoPruebas, id: i64| {
        lote(t)
            .grupos
            .iter()
            .flat_map(|g| g.filas.clone())
            .find(|f| f.paciente_id == id)
            .unwrap()
    };
    assert_eq!(fila(&t, 1).estado, E::Listo);
    ok(finalizar_tratamiento(
        &t,
        2.0,
        Some("Lo suspende su médica"),
    ));
    let f = fila(&t, 1);
    assert_eq!(f.estado, E::Bloqueado);
    assert!(f.motivos[0].contains("Enalapril"), "{:?}", f.motivos);
    assert!(
        f.motivos.last().unwrap().contains("Corregir este blíster"),
        "{:?}",
        f.motivos
    );
    assert_eq!(fila(&t, 2).estado, E::Listo);
    assert_eq!(lote(&t).resumen.listo, 1);
    let mut r = recoge("Recepción Inventada", "00000000T");
    r.confirmar_no_autorizado = Some(true);
    let res = ok(residencia::entregar_lote(
        &t,
        Some(&pedir_entrega(&[ana.id, luis.id], r)),
    ));
    assert_eq!(res.entregados.len(), 1);
    assert_eq!(res.entregados[0].paciente_id, 2);
    assert!(res.no_entregados[0].motivo.contains("Enalapril"));
    assert_eq!(cuenta(&t, "entrega"), 1);
}

// ───────────────────────────── validar ─────────────────────────────

/// Lo que se ve al abrir «Validar»: (bloqueos, contenido del mapa por alvéolo).
fn al_abrir(t: &ContextoPruebas, id: i64) -> Value {
    json(&ok(ciclo::obtener_preparacion(t, id as f64)).evaluacion)
}

fn unidades_en_mapa(ev: &Value, tratamiento: i64) -> f64 {
    ev["alveolos"]
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|a| a["contenido"].as_array().unwrap())
        .filter(|c| c["tratamientoId"] == tratamiento)
        .map(|c| c["unidades"].as_f64().unwrap())
        .sum()
}

#[test]
fn al_abrir_validar_con_la_pauta_cambiada_se_ve_lo_que_se_lleno_y_se_bloquea() {
    let t = montar_f();
    let p = preparada(&t);
    let antes = al_abrir(&t, p.id);
    assert_eq!(unidades_en_mapa(&antes, 1), 14.0);
    assert!(codigos(&antes, "bloqueos").is_empty());
    pauta(&t, 1, &[(1, 1.0)], 2, "2026-11-03", "diario", None);
    let ev = al_abrir(&t, p.id);
    // El mapa es el del blíster que hay en la mesa (14), no el de la pauta nueva (7).
    assert_eq!(unidades_en_mapa(&ev, 1), 14.0);
    assert_eq!(ev["validable"], false);
    assert_eq!(codigos(&ev, "bloqueos"), ["PREPARACION_DESACTUALIZADA"]);
    let texto = &textos(&ev, "bloqueos")[0];
    assert!(
        texto.contains("Metformina 850 mg") && texto.contains("anúlalo y vuelve a prepararlo"),
        "{texto}"
    );
    // Y al pulsar dice exactamente lo mismo.
    let e = ko(ciclo::validar_preparacion(&t, p.id as f64, None));
    assert_eq!(
        (e.codigo.as_str(), &e.mensaje),
        ("PREPARACION_DESACTUALIZADA", texto)
    );
}

#[test]
fn si_lo_que_cambia_son_las_cajas_tambien_se_ve_al_abrir() {
    let t = montar_f();
    let p = preparada(&t);
    // Una caja que se usó y ahora no da para todo: el motivo de las unidades se sigue viendo.
    t.bd.exec("UPDATE envase SET unidades_restantes = 5 WHERE id = 1")
        .unwrap();
    let ev = al_abrir(&t, p.id);
    let c = codigos(&ev, "bloqueos");
    assert_eq!(c[0], "PREPARACION_DESACTUALIZADA");
    assert!(c.contains(&"UNIDADES_INSUFICIENTES".to_string()), "{c:?}");
    assert_eq!(unidades_en_mapa(&ev, 1), 14.0);
}

#[test]
fn la_residencia_muestra_bloqueado_un_blister_preparado_con_la_pauta_vieja() {
    let t = montar_residencia();
    let p = preparada(&t);
    pauta(&t, 1, &[(1, 1.0)], 2, "2026-11-03", "diario", None);
    let l = lote(&t);
    let f = l
        .grupos
        .iter()
        .flat_map(|g| g.filas.iter())
        .find(|f| f.preparacion_id == Some(p.id))
        .unwrap();
    assert_eq!(f.estado, E::Bloqueado);
    assert!(f.motivos[0].contains("Metformina"), "{:?}", f.motivos);
}
