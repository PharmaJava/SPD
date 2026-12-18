//! Corrección de un blíster validado (2.4): quién y cuándo, qué pasa con el original (anulado, enlazado, sin más
//! cambios), con las unidades (devueltas sólo si no se entregó) y con los documentos de los dos blísteres.
//! Datos inventados.

use super::*;
use crate::contrato::{EntregaEntrada, FiltroBlisteres, OpcionesCorreccion, RelacionRecoge};
use crate::preparacion::{correccion, entrega, flujo, tarjeta};

use RolUsuario::*;

const MOTIVO: &str = "Alvéolo del jueves con la dosis cambiada";

fn op(motivo: &str, retirada: Option<bool>) -> OpcionesCorreccion {
    OpcionesCorreccion {
        motivo: motivo.into(),
        confirmar_retirada: retirada,
    }
}

fn corregir(t: &ContextoPruebas, id: i64, o: &OpcionesCorreccion) -> ResultadoSpd<PreparacionDto> {
    correccion::corregir_preparacion(t, id as f64, Some(o))
}

fn entregar(t: &ContextoPruebas, id: i64) {
    ok(entrega::registrar_entrega(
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
    ));
}

/// La fila entera de una preparación (todas las columnas) como JSON, para comparar antes y después.
fn fila(t: &ContextoPruebas, id: i64) -> serde_json::Map<String, Value> {
    let mut st =
        t.bd.prepare("SELECT * FROM preparacion WHERE id = ?")
            .unwrap();
    let nombres: Vec<String> = st.column_names().map(|s| s.to_string()).collect();
    st.query_row([id], |r| {
        let mut m = serde_json::Map::new();
        for (i, n) in nombres.iter().enumerate() {
            let v: rusqlite::types::Value = r.get(i)?;
            m.insert(
                n.clone(),
                match v {
                    rusqlite::types::Value::Null => Value::Null,
                    rusqlite::types::Value::Integer(x) => serde_json::json!(x),
                    rusqlite::types::Value::Real(x) => serde_json::json!(x),
                    rusqlite::types::Value::Text(x) => serde_json::json!(x),
                    rusqlite::types::Value::Blob(x) => serde_json::json!(x.len()),
                },
            );
        }
        Ok(m)
    })
    .unwrap()
}

/// Lo que el blíster tiene «dentro» (líneas, aparte, omisiones, sustituciones, comprobaciones y entregas).
fn contenido(t: &ContextoPruebas, id: i64) -> Vec<i64> {
    [
        "preparacion_linea",
        "preparacion_aparte",
        "preparacion_omision",
        "preparacion_sustitucion",
        "preparacion_verificacion",
        "entrega",
    ]
    .iter()
    .map(|tabla| {
        t.bd.query_row(
            &format!("SELECT count(*) FROM {tabla} WHERE preparacion_id = ?"),
            [id],
            |r| r.get(0),
        )
        .unwrap()
    })
    .collect()
}

/// Original, nuevo, motivo, estado del original, retirada confirmada, unidades devueltas, quién y rol.
type FilaCorreccion = (i64, i64, String, String, i64, i64, i64, String);

fn correcciones(t: &ContextoPruebas) -> Vec<FilaCorreccion> {
    let mut st = t
        .bd
        .prepare("SELECT original_id, nueva_id, motivo, estado_original, retirada_confirmada, unidades_devueltas, registrado_por, rol FROM preparacion_correccion ORDER BY id")
        .unwrap();
    st.query_map([], |r| {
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
    .collect()
}

/// Al anular el original, cambian su estado y los datos de la anulación (cuándo y por qué). Nada más.
fn solo_cambia_el_estado(
    antes: &serde_json::Map<String, Value>,
    despues: &serde_json::Map<String, Value>,
) {
    for (k, v) in antes {
        if ["estado", "anulado_en", "motivo_anulacion"].contains(&k.as_str()) {
            continue;
        }
        assert_eq!(despues.get(k), Some(v), "el original no cambia «{k}»");
    }
    assert_eq!(despues["estado"], "anulado");
    assert!(despues["anulado_en"].is_string());
    assert!(despues["motivo_anulacion"]
        .as_str()
        .unwrap()
        .contains(MOTIVO));
}

#[test]
fn corregir_un_validado_anula_el_original_devuelve_unidades_y_crea_el_borrador_enlazado() {
    let t = montar_f();
    let v = validada(&t);
    assert_eq!((restantes(&t, 1).0, restantes(&t, 2).0), (14.0, 23.0));
    let antes = fila(&t, v.id);
    let dentro = contenido(&t, v.id);
    t.auditadas.borrow_mut().clear();

    let n = ok(corregir(&t, v.id, &op(MOTIVO, None)));
    // El nuevo: borrador del mismo paciente y periodo, que corrige al original.
    assert_ne!(n.id, v.id);
    assert_eq!(json(&n.estado), "borrador");
    assert_eq!(
        (n.paciente_id, n.fecha_inicio.as_str(), n.fecha_fin.as_str()),
        (v.paciente_id, v.fecha_inicio.as_str(), v.fecha_fin.as_str())
    );
    assert_eq!(n.corrige_a, Some(v.id));
    assert_eq!(
        n.corrige_a_id_publico.as_deref(),
        Some(v.id_publico.as_str())
    );
    assert_eq!(n.validado_por, None);
    // El original: anulado y enlazado, con lo demás intacto (también lo que tiene dentro).
    solo_cambia_el_estado(&antes, &fila(&t, v.id));
    assert_eq!(contenido(&t, v.id), dentro);
    let o = ok(ciclo::obtener_preparacion(&t, v.id as f64)).preparacion;
    assert_eq!(o.corregido_por, Some(n.id));
    assert_eq!(
        o.corregido_por_id_publico.as_deref(),
        Some(n.id_publico.as_str())
    );
    // Las unidades del original vuelven a las cajas (el blíster físico se deshace en la farmacia).
    assert_eq!((restantes(&t, 1).0, restantes(&t, 2).0), (28.0, 30.0));
    assert_eq!(
        correcciones(&t),
        [(
            v.id,
            n.id,
            MOTIVO.to_string(),
            "validado".to_string(),
            0,
            1,
            uid(&t, Farmaceutico),
            "farmaceutico".to_string()
        )]
    );
    // Auditado: la corrección en el original y en el historial del paciente, la anulación, la devolución caja a caja
    // y el borrador nuevo con su enlace.
    let au = t.auditadas.borrow();
    let de = |accion: &str, entidad: &str| {
        au.iter()
            .filter(|a| a.accion == accion && a.entidad == entidad)
            .cloned()
            .collect::<Vec<_>>()
    };
    let c = de("corregir", "preparacion");
    assert_eq!(c.len(), 1);
    assert_eq!(c[0].entidad_id.as_deref(), Some(v.id.to_string().as_str()));
    assert_eq!(c[0].motivo.as_deref(), Some(MOTIVO));
    let d = c[0].despues.clone().unwrap();
    assert_eq!(d["sustituidoPor"], n.id);
    assert_eq!(d["unidadesDevueltas"], true);
    assert_eq!(d["entregado"], false);
    assert_eq!(de("corregir", "paciente").len(), 1);
    assert_eq!(de("anular", "preparacion").len(), 1);
    assert_eq!(de("modificar", "envase").len(), 2);
    let crear = de("crear", "preparacion");
    assert_eq!(crear.len(), 1);
    assert_eq!(crear[0].despues.as_ref().unwrap()["corrigeA"], v.id);
}

#[test]
fn el_nuevo_pasa_por_todo_el_ciclo_y_su_validacion_descuenta_las_unidades() {
    let t = montar_f();
    let v = validada(&t);
    let n = ok(corregir(&t, v.id, &op(MOTIVO, None)));
    // No hay atajos: sin preparar no se valida.
    assert_eq!(
        ko(ciclo::validar_preparacion(&t, n.id as f64, None)).codigo,
        "ESTADO"
    );
    ok(ciclo::marcar_preparada(&t, n.id as f64));
    let val = ok(ciclo::validar_preparacion(&t, n.id as f64, None));
    assert_eq!(json(&val.estado), "validado");
    assert_eq!(val.corrige_a, Some(v.id));
    assert_eq!((restantes(&t, 1).0, restantes(&t, 2).0), (14.0, 23.0));
    // Y se puede entregar; el original, no.
    entregar(&t, n.id);
    let f = ko(entrega::registrar_entrega(
        &t,
        v.id as f64,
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
    ));
    assert_eq!(f.codigo, "ESTADO");
}

#[test]
fn un_entregado_exige_confirmar_la_retirada_y_no_devuelve_unidades() {
    let t = montar_f();
    let v = validada(&t);
    entregar(&t, v.id);
    let antes = fila(&t, v.id);
    let f = ko(corregir(&t, v.id, &op(MOTIVO, None)));
    assert_eq!(f.codigo, "RETIRADA_SIN_CONFIRMAR");
    assert!(f.mensaje.contains("ya se entregó"));
    assert_eq!(fila(&t, v.id), antes, "sin confirmar no se toca nada");
    assert_eq!(cuenta(&t, "preparacion"), 1);
    assert_eq!(
        ko(corregir(&t, v.id, &op(MOTIVO, Some(false)))).codigo,
        "RETIRADA_SIN_CONFIRMAR"
    );

    let n = ok(corregir(&t, v.id, &op(MOTIVO, Some(true))));
    solo_cambia_el_estado(&antes, &fila(&t, v.id));
    assert!(fila(&t, v.id)["motivo_anulacion"]
        .as_str()
        .unwrap()
        .contains("retirado"));
    // Entregado: lo que se recoge no vuelve a las cajas.
    assert_eq!((restantes(&t, 1).0, restantes(&t, 2).0), (14.0, 23.0));
    assert_eq!(
        correcciones(&t)[0].3.as_str(),
        "entregado",
        "en el registro consta que estaba entregado"
    );
    assert_eq!((correcciones(&t)[0].4, correcciones(&t)[0].5), (1, 0));
    // La entrega del original sigue ahí (no se borra).
    assert_eq!(contenido(&t, v.id)[5], 1);
    assert_eq!(n.corrige_a, Some(v.id));
    let au = t.auditadas.borrow();
    let c = au
        .iter()
        .find(|a| a.accion == "corregir" && a.entidad == "preparacion")
        .unwrap();
    let d = c.despues.clone().unwrap();
    assert_eq!(
        (
            d["entregado"].clone(),
            d["retiradaConfirmada"].clone(),
            d["unidadesDevueltas"].clone()
        ),
        (
            serde_json::json!(true),
            serde_json::json!(true),
            serde_json::json!(false)
        )
    );
    assert!(au
        .iter()
        .any(|a| a.accion == "corregir" && a.entidad == "paciente"));
}

#[test]
fn solo_farmaceutico_o_titular_y_con_motivo() {
    let t = montar_f();
    let v = validada(&t);
    let antes = fila(&t, v.id);
    for rol in [Tecnico, Administrativo] {
        usar(&t, rol);
        let f = ko(corregir(&t, v.id, &op(MOTIVO, None)));
        assert_eq!(f.codigo, "PERMISO", "{rol:?}");
    }
    usar(&t, Farmaceutico);
    for m in ["", "   ", "mal"] {
        assert_eq!(ko(corregir(&t, v.id, &op(m, None))).codigo, "VALIDACION");
    }
    assert_eq!(
        ko(correccion::corregir_preparacion(&t, v.id as f64, None)).codigo,
        "VALIDACION"
    );
    assert_eq!(fila(&t, v.id), antes);
    assert_eq!(cuenta(&t, "preparacion_correccion"), 0);
    assert_eq!((restantes(&t, 1).0, restantes(&t, 2).0), (14.0, 23.0));
    usar(&t, Titular);
    let n = ok(corregir(&t, v.id, &op(MOTIVO, None)));
    assert_eq!(correcciones(&t)[0].7, "titular");
    assert_eq!(correcciones(&t)[0].6, uid(&t, Titular));
    assert_eq!(n.corrige_a, Some(v.id));
}

#[test]
fn ni_borrador_ni_preparado_ni_anulado() {
    let t = montar_f();
    let b = prep(&t);
    assert_eq!(ko(corregir(&t, b.id, &op(MOTIVO, None))).codigo, "ESTADO");
    let p = ok(ciclo::marcar_preparada(&t, b.id as f64));
    assert_eq!(ko(corregir(&t, p.id, &op(MOTIVO, None))).codigo, "ESTADO");
    ok(ciclo::anular_preparacion(
        &t,
        p.id as f64,
        "Se repite el blíster",
    ));
    let f = ko(corregir(&t, p.id, &op(MOTIVO, None)));
    assert_eq!(f.codigo, "ESTADO");
    assert!(f.mensaje.contains("anulado"));
    assert_eq!(cuenta(&t, "preparacion"), 1);
    assert_eq!(cuenta(&t, "preparacion_correccion"), 0);
}

#[test]
fn una_sola_correccion_vigente_y_otra_si_la_primera_se_anula() {
    let t = montar_f();
    let v = validada(&t);
    let n = ok(corregir(&t, v.id, &op(MOTIVO, None)));
    let f = ko(corregir(&t, v.id, &op("Otra corrección distinta", None)));
    assert_eq!(f.codigo, "CORRECCION_VIGENTE");
    // La corrección se anula (borrador): el original sigue anulado y se puede empezar otra, sin volver a anularlo
    // ni devolver otra vez las unidades.
    ok(ciclo::anular_preparacion(
        &t,
        n.id as f64,
        "Empezada por error",
    ));
    let antes = fila(&t, v.id);
    t.auditadas.borrow_mut().clear();
    let n2 = ok(corregir(
        &t,
        v.id,
        &op("Segunda corrección del blíster", None),
    ));
    assert_eq!(n2.corrige_a, Some(v.id));
    assert_eq!(
        fila(&t, v.id),
        antes,
        "el original ya estaba anulado: no cambia"
    );
    assert_eq!((restantes(&t, 1).0, restantes(&t, 2).0), (28.0, 30.0));
    assert!(!t
        .auditadas
        .borrow()
        .iter()
        .any(|a| a.accion == "anular" || a.entidad == "envase"));
    let r = correcciones(&t);
    assert_eq!(r.len(), 2);
    assert_eq!((r[1].3.as_str(), r[1].5), ("anulado", 0));
    // El enlace del original apunta a la corrección vigente.
    let o = ok(ciclo::obtener_preparacion(&t, v.id as f64)).preparacion;
    assert_eq!(o.corregido_por, Some(n2.id));
    // Y una corrección validada también se puede corregir (otra cadena).
    ok(ciclo::marcar_preparada(&t, n2.id as f64));
    ok(ciclo::validar_preparacion(&t, n2.id as f64, None));
    let n3 = ok(corregir(&t, n2.id, &op("Tercera vuelta del blíster", None)));
    assert_eq!(n3.corrige_a, Some(n2.id));
}

#[test]
fn si_el_borrador_nuevo_no_se_puede_guardar_no_cambia_nada() {
    let t = montar_f();
    let v = validada(&t);
    let antes = fila(&t, v.id);
    t.bd.exec("UPDATE medicamento SET descripcion_estado='propuesta' WHERE cn = '654321'")
        .unwrap();
    t.auditadas.borrow_mut().clear();
    let f = ko(corregir(&t, v.id, &op(MOTIVO, None)));
    assert_eq!(f.codigo, "BLOQUEOS");
    assert!(f.mensaje.contains("no se ha tocado"), "{}", f.mensaje);
    assert!(f.mensaje.contains("descripción física"), "{}", f.mensaje);
    assert_eq!(fila(&t, v.id), antes);
    assert_eq!((restantes(&t, 1).0, restantes(&t, 2).0), (14.0, 23.0));
    assert_eq!(cuenta(&t, "preparacion"), 1);
    assert_eq!(cuenta(&t, "preparacion_correccion"), 0);
}

#[test]
fn etiqueta_y_hoja_dicen_corrige_y_las_del_original_salen_anuladas_y_sustituidas() {
    let t = montar_f();
    let v = validada(&t);
    let antes = ok(vistas::vista_etiqueta(&t, v.id as f64, None));
    assert!(antes.imprimible);
    assert!(!antes.html.contains("Corrige al blíster"));
    let n = ok(corregir(&t, v.id, &op(MOTIVO, None)));
    ok(ciclo::marcar_preparada(&t, n.id as f64));
    ok(ciclo::validar_preparacion(&t, n.id as f64, None));
    let codigo_original = spd_dominio::correccion_blister::codigo_blister(&v.id_publico);
    let codigo_nuevo = spd_dominio::correccion_blister::codigo_blister(&n.id_publico);

    let e = ok(vistas::vista_etiqueta(&t, n.id as f64, None));
    assert!(e.imprimible, "{:?}", e.problemas);
    assert!(e
        .html
        .contains(&format!("Corrige al blíster {codigo_original}")));
    let h = ok(vistas::vista_hoja_paciente(&t, n.id as f64));
    assert!(h.imprimible, "{:?}", h.problemas);
    assert!(h
        .html
        .contains(&format!("Corrige al blíster {codigo_original}")));

    for vista in [
        ok(vistas::vista_etiqueta(&t, v.id as f64, None)),
        ok(vistas::vista_hoja_paciente(&t, v.id as f64)),
    ] {
        assert!(!vista.imprimible);
        assert!(vista.html.contains("ANULADA · SUSTITUIDA"));
        assert!(
            vista.problemas[0].contains(&codigo_nuevo) && vista.problemas[0].contains("anulada"),
            "{:?}",
            vista.problemas
        );
    }
    let h = ok(vistas::vista_hoja_paciente(&t, v.id as f64));
    assert!(h
        .html
        .contains(&format!("Sustituido por el blíster {codigo_nuevo}")));
}

#[test]
fn la_etiqueta_de_la_tarjeta_dice_corrige_y_la_del_original_no_se_imprime() {
    let t = montar_f();
    let v = serde_json::json!({
        "nombre": "Standard", "filas": 7, "columnas": 4,
        "rotulosTomas": ["DESAYUNO", "COMIDA", "CENA", "NOCHE"], "diasImpresos": false,
        "anchoTarjetaMm": 210, "altoTarjetaMm": 297,
        "zonaEtiqueta": {"xMm": 10, "yMm": 10, "anchoMm": 190, "altoMm": 88}, "loteMaterial": "TB-1",
    });
    t.bd.run(
        "INSERT OR REPLACE INTO ajuste(clave, valor) VALUES ('tipo_blister', ?)",
        [v.to_string()],
    )
    .unwrap();
    let o = validada(&t);
    let n = ok(corregir(&t, o.id, &op(MOTIVO, None)));
    ok(ciclo::marcar_preparada(&t, n.id as f64));
    ok(ciclo::validar_preparacion(&t, n.id as f64, None));
    for plantilla in ["tarjeta_cabecera", "tarjeta_contenido"] {
        let x = ok(tarjeta::vista_etiqueta_tarjeta(
            &t,
            n.id as f64,
            plantilla,
            0.0,
        ));
        assert!(x.imprimible, "{plantilla}: {:?}", x.problemas);
        assert!(
            x.html
                .contains(&format!("{} · Corrige al blíster {}", n.id, o.id)),
            "{plantilla}"
        );
        let y = ok(tarjeta::vista_etiqueta_tarjeta(
            &t,
            o.id as f64,
            plantilla,
            0.0,
        ));
        assert!(!y.imprimible);
        assert!(y.html.contains("ANULADA · SUSTITUIDA"));
        assert!(y.problemas[0].contains("la sustituye"));
    }
}

#[test]
fn las_listas_dicen_quien_corrige_a_quien() {
    let t = montar_f();
    let v = validada(&t);
    let n = ok(corregir(&t, v.id, &op(MOTIVO, None)));
    let p = ok(flujo::consultar_blisteres(
        &t,
        Some(&FiltroBlisteres {
            incluir_historico: true,
            ..Default::default()
        }),
    ));
    let de = |id: i64| p.filas.iter().find(|f| f.id == id).unwrap().clone();
    let (o, nu) = (de(v.id), de(n.id));
    assert_eq!((o.corregido_por, o.corrige_a), (Some(n.id), None));
    assert_eq!(
        o.corregido_por_id_publico.as_deref(),
        Some(n.id_publico.as_str())
    );
    assert_eq!((nu.corrige_a, nu.corregido_por), (Some(v.id), None));
    assert_eq!(
        nu.corrige_a_id_publico.as_deref(),
        Some(v.id_publico.as_str())
    );
    let l = ok(ciclo::listar_preparaciones(&t, None));
    let nl = l.iter().find(|x| x.id == n.id).unwrap();
    assert_eq!(
        nl.corrige_a_id_publico.as_deref(),
        Some(v.id_publico.as_str())
    );
    let ol = l.iter().find(|x| x.id == v.id).unwrap();
    assert_eq!(ol.corregido_por, Some(n.id));
    assert!(ol.motivo_anulacion.as_deref().unwrap().contains(MOTIVO));
}
