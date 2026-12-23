//! El llenado a medias: se guarda, se recupera diciendo quién y cuándo, y no se recupera a ciegas. Datos inventados.

use super::p_flujo::{con_equivalente, omision, sustitucion};
use super::*;
use crate::contrato::{
    AvanceLlenado, GuardarLlenadoParams, LlenadoEnCurso, LlenadoRecuperado, OpcionesCorreccion,
    PeticionLlenado,
};
use crate::preparacion::{correccion, llenado};

/// La evaluación de la pantalla y las claves de sus puestos en orden.
fn pantalla(t: &ContextoPruebas, p: &EvaluarPreparacionParams) -> (String, Vec<String>) {
    let ev = json(&ok(ciclo::evaluar_preparacion(t, Some(p))));
    puestos(&ev)
}

fn puestos(ev: &Value) -> (String, Vec<String>) {
    let mut claves: Vec<String> = Vec::new();
    for p in ev["pasosLlenado"].as_array().unwrap() {
        for c in p["celdas"].as_array().unwrap() {
            let k = format!(
                "{}:{}:{}:{}",
                c["mapa"], c["fila"], c["columna"], p["tratamientoId"]
            );
            if !claves.contains(&k) {
                claves.push(k);
            }
        }
    }
    (ev["huellaReparto"].as_str().unwrap().to_string(), claves)
}

fn avance(claves: &[String]) -> AvanceLlenado {
    AvanceLlenado {
        hechos: claves.to_vec(),
        ..Default::default()
    }
}

fn pedir(
    p: &EvaluarPreparacionParams,
    id: Option<i64>,
    huella: &str,
    a: AvanceLlenado,
) -> GuardarLlenadoParams {
    GuardarLlenadoParams {
        llenado_id: id.map(|x| x as f64),
        preparacion_id: None,
        evaluacion: Some(p.clone()),
        huella: huella.into(),
        avance: a,
    }
}

fn guardar(t: &ContextoPruebas, p: &GuardarLlenadoParams) -> ResultadoSpd<Option<LlenadoEnCurso>> {
    llenado::guardar_llenado(t, Some(p))
}

fn eval() -> EvaluarPreparacionParams {
    params().evaluacion
}

/// Llena `n` puestos del blíster de Ana y los guarda.
fn a_medias(t: &ContextoPruebas, n: usize) -> LlenadoEnCurso {
    let p = eval();
    let (h, k) = pantalla(t, &p);
    ok(guardar(t, &pedir(&p, None, &h, avance(&k[..n])))).unwrap()
}

fn volver(t: &ContextoPruebas) -> Option<LlenadoRecuperado> {
    ok(llenado::obtener_llenado(
        t,
        Some(&PeticionLlenado {
            paciente_id: Some(1.0),
            desde: Some(DESDE.into()),
            dias: Some(7.0),
            ..Default::default()
        }),
    ))
}

fn auditadas(t: &ContextoPruebas, accion: &str) -> usize {
    t.auditadas
        .borrow()
        .iter()
        .filter(|a| a.accion == accion)
        .count()
}

/// No se puede retomar, no salen marcas, y se dice `texto`.
fn no_recuperable(t: &ContextoPruebas, texto: &str) {
    let r = volver(t).expect("sigue habiendo un llenado a medias");
    assert!(!r.recuperable);
    assert!(r.avance.is_none() && r.evaluacion.is_none());
    assert!(
        r.motivos.iter().any(|m| m.contains(texto)),
        "{:?}",
        r.motivos
    );
    assert!(llenado::retomar_llenado(t, r.llenado.id as f64).is_err());
    // Sigue en la lista: el blíster físico está ahí.
    assert_eq!(ok(llenado::listar_llenados(t, None)).len(), 1);
}

#[test]
fn se_guarda_y_se_recupera_diciendo_quien_y_cuando() {
    let t = montar_f();
    let p = eval();
    let (h, k) = pantalla(&t, &p);
    assert_eq!(k.len(), 21);
    usar(&t, RolUsuario::Tecnico);
    let l = ok(guardar(&t, &pedir(&p, None, &h, avance(&k[..9])))).unwrap();
    assert_eq!((l.hechos, l.total), (9, 21));
    mover_reloj(&t, "2026-11-02T10:42:00Z");
    ok(guardar(&t, &pedir(&p, Some(l.id), &h, avance(&k[..10]))));
    // Otra persona, después de bloquear: todo está ahí.
    let tecnico: String =
        t.bd.query_row(
            "SELECT nombre FROM usuario WHERE id = ?",
            [uid(&t, RolUsuario::Tecnico)],
            |r| r.get(0),
        )
        .unwrap();
    usar(&t, RolUsuario::Farmaceutico);
    let r = volver(&t).unwrap();
    assert!(r.recuperable, "{:?}", r.motivos);
    assert_eq!(r.avance.unwrap().hechos, k[..10]);
    assert_eq!(r.llenado.guardado_por, tecnico);
    assert_eq!(r.llenado.guardado_en, "2026-11-02T10:42:00Z");
    assert_eq!((r.llenado.hechos, r.llenado.total), (10, 21));
    assert_eq!(puestos(&json(&r.evaluacion.unwrap())).0, h);
    assert_eq!(r.parametros.unwrap(), p);
    // Mirarlo y marcar alvéolos no llena el historial; retomarlo sí queda.
    assert_eq!(cuenta(&t, "llenado_en_curso"), 1);
    assert_eq!(auditadas(&t, "retomar_llenado"), 0);
    ok(llenado::retomar_llenado(&t, l.id as f64));
    assert_eq!(auditadas(&t, "retomar_llenado"), 1);
}

#[test]
fn sin_nada_puesto_no_hay_llenado_a_medias() {
    let t = montar_f();
    let p = eval();
    let (h, k) = pantalla(&t, &p);
    assert!(ok(guardar(&t, &pedir(&p, None, &h, avance(&[])))).is_none());
    assert_eq!(cuenta(&t, "llenado_en_curso"), 0);
    // Se marca uno y se desmarca: ya no hay nada que recuperar, y se puede volver a empezar sin arrastrar su id.
    let l = ok(guardar(&t, &pedir(&p, None, &h, avance(&k[..1])))).unwrap();
    ok(guardar(&t, &pedir(&p, Some(l.id), &h, avance(&[]))));
    assert!(volver(&t).is_none());
    assert!(ok(llenado::listar_llenados(&t, None)).is_empty());
    ok(guardar(&t, &pedir(&p, None, &h, avance(&k[..2]))));
    assert_eq!(volver(&t).unwrap().llenado.hechos, 2);
}

#[test]
fn no_se_pisa_un_llenado_que_la_pantalla_no_conoce() {
    let t = montar_f();
    let l = a_medias(&t, 9);
    let p = eval();
    let (h, k) = pantalla(&t, &p);
    // Una pantalla a cero que empieza otra vez: no.
    let e = ko(guardar(&t, &pedir(&p, None, &h, avance(&k[..1]))));
    assert_eq!(e.codigo, "LLENADO_EN_CURSO");
    assert!(e.mensaje.contains("9 de 21"), "{}", e.mensaje);
    assert_eq!(
        ko(guardar(&t, &pedir(&p, Some(l.id + 1), &h, avance(&k[..1])))).codigo,
        "LLENADO_EN_CURSO"
    );
    assert_eq!(volver(&t).unwrap().llenado.hechos, 9);
    // Marcas que no son de este reparto, tampoco.
    let e = ko(guardar(
        &t,
        &pedir(&p, Some(l.id), &h, avance(&["0:0:0:99".to_string()])),
    ));
    assert_eq!(e.codigo, "REPARTO_CAMBIADO");
    // Ni un administrativo.
    usar(&t, RolUsuario::Administrativo);
    assert_eq!(
        ko(guardar(&t, &pedir(&p, Some(l.id), &h, avance(&k[..1])))).codigo,
        "PERMISO"
    );
}

#[test]
fn con_la_pauta_cambiada_no_se_recupera_y_se_explica() {
    let t = montar_f();
    let l = a_medias(&t, 9);
    pauta(&t, 1, &[(1, 1.0)], 2, "2026-11-05", "diario", None);
    no_recuperable(
        &t,
        "Metformina 850 mg: la pauta ha cambiado desde el 05/11/2026",
    );
    // La pantalla que sigue abierta con el reparto viejo tampoco puede estrenar otro con él.
    let p = eval();
    let (h, k) = pantalla(&t, &p);
    ok(llenado::descartar_llenado(
        &t,
        l.id as f64,
        "Blíster vaciado",
    ));
    let vieja = "v1:vieja";
    assert_eq!(
        ko(guardar(&t, &pedir(&p, None, vieja, avance(&k[..1])))).codigo,
        "REPARTO_CAMBIADO"
    );
    ok(guardar(&t, &pedir(&p, None, &h, avance(&k[..1]))));
}

#[test]
fn con_otras_cajas_o_sin_poder_prepararse_tampoco_se_recupera() {
    let t = montar_f();
    a_medias(&t, 9);
    // La caja de enalapril se retira y entra otra.
    t.bd.exec("UPDATE envase SET estado = 'retirado' WHERE id = 2")
        .unwrap();
    let nueva = envase(&t, "123456", Some(2), "ENA2", "2027-12-31", 30.0);
    no_recuperable(&t, "Se llenaba con lote ENA1 y ahora toca lote ENA2");
    t.bd.run("DELETE FROM envase WHERE id = ?", [nueva])
        .unwrap();
    t.bd.exec("UPDATE envase SET estado = 'en_uso' WHERE id = 2")
        .unwrap();
    assert!(volver(&t).unwrap().recuperable);
    // El paciente ya no está activo, o el primer día ya ha pasado.
    t.bd.exec("UPDATE paciente SET estado = 'baja' WHERE id = 1")
        .unwrap();
    no_recuperable(&t, "baja");
    t.bd.exec("UPDATE paciente SET estado = 'activo' WHERE id = 1")
        .unwrap();
    mover_reloj(&t, "2026-11-04T09:00:00Z");
    no_recuperable(&t, "posterior al primer día");
    // Lo que sólo impide VALIDAR no impide seguir llenando.
    mover_reloj(&t, "2026-11-03T09:00:00Z");
    t.bd.exec("UPDATE documento_firmado SET revocado_en = '2026-11-03T08:00:00Z'")
        .unwrap();
    usar(&t, RolUsuario::Tecnico);
    assert!(volver(&t).unwrap().recuperable);
}

#[test]
fn las_omisiones_y_sustituciones_vuelven_con_el_llenado() {
    let t = montar_f();
    con_equivalente(&t);
    let mut p = eval();
    p.omisiones = Some(vec![omision(2, "Suspendido por su médico")]);
    p.sustituciones = Some(vec![sustitucion()]);
    let (h, k) = pantalla(&t, &p);
    assert_eq!(k.len(), 14);
    ok(guardar(&t, &pedir(&p, None, &h, avance(&k[..3]))));
    let r = volver(&t).unwrap();
    assert!(r.recuperable, "{:?}", r.motivos);
    assert_eq!(r.parametros.unwrap(), p);
    assert_eq!(
        json(&r.evaluacion.unwrap())["omitidos"][0]["tratamientoId"],
        2
    );
    // La sustitución la autorizó un farmacéutico: un técnico no puede retomarlo a su nombre.
    usar(&t, RolUsuario::Tecnico);
    no_recuperable(&t, "sólo lo puede retomar un farmacéutico");
}

#[test]
fn descartar_pide_motivo_cierra_y_queda_en_el_historial() {
    let t = montar_f();
    let l = a_medias(&t, 9);
    assert_eq!(
        ko(llenado::descartar_llenado(&t, l.id as f64, " no ")).codigo,
        "VALIDACION"
    );
    assert!(volver(&t).is_some());
    ok(llenado::descartar_llenado(
        &t,
        l.id as f64,
        "Blíster vaciado y tirado",
    ));
    assert!(volver(&t).is_none());
    assert_eq!(auditadas(&t, "descartar_llenado"), 1);
    let (cierre, motivo): (String, String) =
        t.bd.query_row(
            "SELECT cierre, motivo_cierre FROM llenado_en_curso",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap();
    assert_eq!(
        (cierre.as_str(), motivo.as_str()),
        ("descartado", "Blíster vaciado y tirado")
    );
    // Una pantalla que aún lo tenía abierto no lo resucita.
    let p = eval();
    let (h, k) = pantalla(&t, &p);
    assert_eq!(
        ko(guardar(&t, &pedir(&p, Some(l.id), &h, avance(&k[..10])))).codigo,
        "LLENADO_CERRADO"
    );
    assert_eq!(
        ko(llenado::descartar_llenado(&t, l.id as f64, "otra vez")).codigo,
        "LLENADO_CERRADO"
    );
}

fn cierre(t: &ContextoPruebas) -> Option<String> {
    t.bd.query_row(
        "SELECT cierre FROM llenado_en_curso ORDER BY id DESC LIMIT 1",
        [],
        |r| r.get(0),
    )
    .unwrap()
}

#[test]
fn marcar_preparado_cierra_el_llenado_y_anular_el_borrador_tambien() {
    let t = montar_f();
    a_medias(&t, 21);
    let b = prep(&t);
    // Al guardar el borrador lo marcado pasa a ser suyo; se recupera por él.
    let r = volver(&t).unwrap();
    assert!(r.recuperable, "{:?}", r.motivos);
    assert_eq!(r.llenado.preparacion_id, Some(b.id));
    let r = ok(llenado::obtener_llenado(
        &t,
        Some(&PeticionLlenado {
            preparacion_id: Some(b.id as f64),
            ..Default::default()
        }),
    ))
    .unwrap();
    assert!(r.recuperable && r.parametros.is_none());
    ok(ciclo::marcar_preparada(&t, b.id as f64));
    assert_eq!(cierre(&t).as_deref(), Some("preparado"));
    assert!(volver(&t).is_none());
    // Se anula y se vuelve a empezar: el nuevo no hereda ni un alvéolo.
    ok(ciclo::anular_preparacion(
        &t,
        b.id as f64,
        "Se ha caído al suelo",
    ));
    assert!(volver(&t).is_none());
    a_medias(&t, 3);
    let b2 = prep(&t);
    ok(ciclo::anular_preparacion(
        &t,
        b2.id as f64,
        "Se ha caído al suelo",
    ));
    assert_eq!(cierre(&t).as_deref(), Some("anulado"));
    assert!(ok(llenado::listar_llenados(&t, None)).is_empty());
}

#[test]
fn no_se_da_por_preparado_lo_que_se_lleno_con_otro_reparto() {
    let t = montar_f();
    a_medias(&t, 21);
    pauta(&t, 1, &[(1, 1.0)], 2, "2026-11-05", "diario", None);
    let b = prep(&t);
    let e = ko(ciclo::marcar_preparada(&t, b.id as f64));
    assert_eq!(e.codigo, "REPARTO_CAMBIADO");
    assert!(e.mensaje.contains("Metformina 850 mg"), "{}", e.mensaje);
    assert_eq!(cierre(&t), None);
    let p = ok(ciclo::obtener_preparacion(&t, b.id as f64)).preparacion;
    assert_eq!(json(&p)["estado"], "borrador");
}

#[test]
fn una_correccion_no_hereda_el_llenado_de_otro_blister() {
    let t = montar_f();
    let v = validada(&t);
    // Alguien dejó marcado (por la vía que sea) algo del mismo paciente y periodo.
    let uno = uid(&t, RolUsuario::Farmaceutico);
    let ev = json(&ok(ciclo::obtener_preparacion(&t, v.id as f64)).evaluacion);
    let (h, _) = puestos(&ev);
    t.bd.run(
        "INSERT INTO llenado_en_curso(paciente_id, fecha_inicio, dias, huella, reparto, parametros, avance, hechos, total, con_marcas, empezado_por, empezado_en, guardado_por, guardado_en)
         VALUES (1,?,7,?,'[]',?,'{\"hechos\":[\"0:0:0:1\"]}',1,21,1,?,'2026-11-02T09:00:00Z',?,'2026-11-02T09:00:00Z')",
        params![DESDE, h, serde_json::to_string(&eval()).unwrap(), uno, uno],
    )
    .unwrap();
    let n = ok(correccion::corregir_preparacion(
        &t,
        v.id as f64,
        Some(&OpcionesCorreccion {
            motivo: "Un alvéolo con la dosis cambiada".into(),
            confirmar_retirada: None,
        }),
    ));
    let r = ok(llenado::obtener_llenado(
        &t,
        Some(&PeticionLlenado {
            preparacion_id: Some(n.id as f64),
            ..Default::default()
        }),
    ))
    .unwrap();
    assert!(!r.recuperable);
    assert!(
        r.motivos[0].contains("no es de este borrador"),
        "{:?}",
        r.motivos
    );
    assert_eq!(
        ko(ciclo::marcar_preparada(&t, n.id as f64)).codigo,
        "LLENADO_EN_CURSO"
    );
}

#[test]
fn la_lista_dice_paciente_periodo_y_cuanto_falta() {
    let t = montar_f();
    a_medias(&t, 9);
    usar(&t, RolUsuario::Administrativo);
    let l = ok(llenado::listar_llenados(&t, None));
    assert_eq!(l.len(), 1);
    assert_eq!(l[0].paciente_nombre, "Ana López Pérez");
    assert_eq!(
        (l[0].desde.as_str(), l[0].hasta.as_str(), l[0].dias),
        (DESDE, "2026-11-09", 7)
    );
    assert_eq!(l[0].preparacion_id, None);
    assert_eq!(ok(llenado::listar_llenados(&t, Some(1.0))).len(), 1);
    assert!(ok(llenado::listar_llenados(&t, Some(2.0))).is_empty());
}
