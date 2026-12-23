//! Omitir y sustituir un medicamento, reutilizar los datos de una caja, buscar por lote, consulta de blísteres,
//! cola de revisión y llenado por medicamento (datos inventados).

use super::*;
use crate::contrato::{
    ColumnaOrden, EstadoPreparacion, FiltroBlisteres, OmisionPreparacion, OpcionesMarcarPreparada,
    OpcionesValidacion, OrigenVerificacion, PeticionBuscarLote, PeticionCola, PeticionUltimosDatos,
    SustitucionEntrada, VerificacionCaja,
};
use crate::preparacion::flujo;

pub(super) fn omision(tid: i64, motivo: &str) -> OmisionPreparacion {
    OmisionPreparacion {
        tratamiento_id: tid,
        motivo: motivo.into(),
    }
}

fn aceptar(si: bool) -> OpcionesValidacion {
    OpcionesValidacion {
        confirmar_alergias: None,
        validador_id: None,
        aceptar_omisiones: Some(si),
    }
}

fn marcar_con(t: &ContextoPruebas, id: i64, o: OpcionesMarcarPreparada) -> PreparacionDto {
    ok(ciclo::marcar_preparada_con(t, id as f64, Some(&o)))
}

fn auditadas(t: &ContextoPruebas, accion: &str, entidad: &str) -> Vec<Option<String>> {
    t.auditadas
        .borrow()
        .iter()
        .filter(|a| a.accion == accion && a.entidad == entidad)
        .map(|a| a.motivo.clone())
        .collect()
}

// ───────────────────────────── Omitir ─────────────────────────────

#[test]
fn medicamento_omitido_se_guarda_y_hay_que_aceptarlo_al_validar() {
    let t = montar_f();
    let b = prep(&t);
    let p = marcar_con(
        &t,
        b.id,
        OpcionesMarcarPreparada {
            omisiones: Some(vec![omision(
                2,
                "Suspendido por el médico hasta nueva analítica",
            )]),
            ..Default::default()
        },
    );
    assert_eq!(p.estado, EstadoPreparacion::Preparado);
    assert_eq!(auditadas(&t, "omitir", "preparacion").len(), 1);
    // Sin aceptarlo, no se valida.
    let e = ko(ciclo::validar_preparacion(&t, b.id as f64, None));
    assert!(
        e.mensaje.contains("aceptarlo expresamente"),
        "{}",
        e.mensaje
    );
    let e = ko(ciclo::validar_preparacion(
        &t,
        b.id as f64,
        Some(&aceptar(false)),
    ));
    assert!(!e.mensaje.is_empty());
    // Aceptado: valida, deja quién lo aceptó y sólo descuenta la metformina.
    let v = ok(ciclo::validar_preparacion(
        &t,
        b.id as f64,
        Some(&aceptar(true)),
    ));
    assert_eq!(v.estado, EstadoPreparacion::Validado);
    let (aceptada_por, motivo): (Option<i64>, String) =
        t.bd.query_row(
            "SELECT aceptada_por, motivo FROM preparacion_omision WHERE preparacion_id = ?",
            [b.id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap();
    assert_eq!(aceptada_por, Some(uid(&t, RolUsuario::Farmaceutico)));
    assert!(motivo.starts_with("Suspendido"));
    assert_eq!(restantes(&t, 2).0, 30.0, "el enalapril no se toca");
    assert_eq!(restantes(&t, 1).0, 28.0 - 14.0);
    // La instantánea del blíster validado lo enseña (para la etiqueta y la hoja).
    let o = ok(ciclo::obtener_preparacion(&t, b.id as f64));
    let ev = serde_json::to_value(&o.evaluacion).unwrap();
    assert_eq!(ev["omitidos"][0]["tratamientoId"], 2);
    let ley = o
        .evaluacion
        .leyenda
        .iter()
        .find(|l| l.tratamiento_id == 2)
        .expect("el omitido sigue en la leyenda");
    assert!(ley.omitido.as_deref().unwrap().starts_with("Suspendido"));
}

#[test]
fn el_medicamento_saltado_sale_con_asterisco_en_la_etiqueta_y_en_la_hoja() {
    use crate::preparacion::vistas;
    let t = montar_f();
    let b = prep(&t);
    marcar_con(
        &t,
        b.id,
        OpcionesMarcarPreparada {
            omisiones: Some(vec![omision(2, "Sin existencias, se entrega aparte")]),
            ..Default::default()
        },
    );
    ok(ciclo::validar_preparacion(
        &t,
        b.id as f64,
        Some(&aceptar(true)),
    ));
    let marca = spd_dominio::cambios_blister::MARCA_SALTADO;
    let et = ok(vistas::vista_etiqueta(&t, b.id as f64, None));
    assert!(et.html.contains(marca), "{}", et.html);
    assert!(et.html.contains("Sin existencias"), "{}", et.html);
    let hoja = ok(vistas::vista_hoja_paciente(&t, b.id as f64));
    assert!(hoja.html.contains(marca), "{}", hoja.html);
}

#[test]
fn omision_sin_motivo_suficiente_no_se_guarda() {
    let t = montar_f();
    let b = prep(&t);
    let e = ko(ciclo::marcar_preparada_con(
        &t,
        b.id as f64,
        Some(&OpcionesMarcarPreparada {
            omisiones: Some(vec![omision(2, "no")]),
            ..Default::default()
        }),
    ));
    assert!(!e.mensaje.is_empty());
    assert_eq!(cuenta(&t, "preparacion_omision"), 0);
    // El blíster sigue en borrador.
    let o = ok(ciclo::obtener_preparacion(&t, b.id as f64));
    assert_eq!(o.preparacion.estado, EstadoPreparacion::Borrador);
}

// ───────────────────────────── Sustituir ─────────────────────────────

/// Otra metformina 850 mg comprimido (CN 654322) con su caja asociada al tratamiento 1.
pub(super) fn con_equivalente(t: &ContextoPruebas) -> i64 {
    let f = uid(t, RolUsuario::Farmaceutico);
    let pa = r#"[{"nombre":"METFORMINA HIDROCLORURO","cantidad":"850","unidad":"mg"}]"#;
    t.bd.run(
        "UPDATE medicamento SET principios_activos = ?, forma_simplificada = 'COMPRIMIDO' WHERE cn = '654321'",
        [pa],
    )
    .unwrap();
    t.bd.run("INSERT INTO medicamento(cn,nombre,principios_activos,forma_simplificada,descripcion_fisica,descripcion_estado,descripcion_confirmada_por) VALUES ('654322','Metformina Otra 850 mg 50 comp',?,'COMPRIMIDO','comprimido blanco, redondo','confirmada',?)", rusqlite::params![pa, f]).unwrap();
    envase(t, "654322", Some(1), "OTR1", "2028-01-31", 50.0)
}

pub(super) fn sustitucion() -> SustitucionEntrada {
    SustitucionEntrada {
        tratamiento_id: 1,
        cn_sustituto: "654322".into(),
        motivo: "Falta de suministro de la habitual".into(),
        confirmar_descripcion: true,
    }
}

#[test]
fn sustitucion_por_un_tecnico_se_rechaza() {
    let t = montar_f();
    con_equivalente(&t);
    let b = prep(&t);
    usar(&t, RolUsuario::Tecnico);
    let e = ko(ciclo::marcar_preparada_con(
        &t,
        b.id as f64,
        Some(&OpcionesMarcarPreparada {
            sustituciones: Some(vec![sustitucion()]),
            ..Default::default()
        }),
    ));
    assert!(
        ["PERMISO", "BLOQUEOS"].contains(&e.codigo.as_str()),
        "{}",
        e.codigo
    );
    assert!(e.mensaje.contains("farmacéutico"), "{}", e.mensaje);
    assert_eq!(cuenta(&t, "preparacion_sustitucion"), 0);
}

#[test]
fn sustitucion_equivalente_usa_solo_las_cajas_del_sustituto() {
    let t = montar_f();
    let nueva = con_equivalente(&t);
    // Las opciones la enseñan como equivalente.
    let op = ok(flujo::opciones_sustitucion(&t, 1.0));
    assert_eq!(op.cn_referencia.as_deref(), Some("654321"));
    assert_eq!(op.opciones.len(), 1);
    assert!(
        op.opciones[0].equivalencia.equivalente,
        "{:?}",
        op.opciones[0]
    );
    let b = prep(&t);
    marcar_con(
        &t,
        b.id,
        OpcionesMarcarPreparada {
            sustituciones: Some(vec![sustitucion()]),
            ..Default::default()
        },
    );
    assert_eq!(auditadas(&t, "sustituir", "preparacion").len(), 1);
    ok(ciclo::validar_preparacion(&t, b.id as f64, None));
    assert_eq!(restantes(&t, nueva).0, 50.0 - 14.0);
    assert_eq!(restantes(&t, 1).0, 28.0, "la caja original no se usa");
}

#[test]
fn sustitucion_por_otro_principio_activo_se_bloquea() {
    let t = montar_f();
    con_equivalente(&t);
    t.bd.exec("UPDATE medicamento SET principios_activos = '[{\"nombre\":\"OTRO\",\"cantidad\":\"850\",\"unidad\":\"mg\"}]' WHERE cn = '654322'").unwrap();
    let op = ok(flujo::opciones_sustitucion(&t, 1.0));
    assert!(!op.opciones[0].equivalencia.equivalente);
    let b = prep(&t);
    let e = ko(ciclo::marcar_preparada_con(
        &t,
        b.id as f64,
        Some(&OpcionesMarcarPreparada {
            sustituciones: Some(vec![sustitucion()]),
            ..Default::default()
        }),
    ));
    assert!(!e.mensaje.is_empty());
    assert_eq!(cuenta(&t, "preparacion_sustitucion"), 0);
}

// ───────────────────────────── Cargar últimos datos ─────────────────────────────

fn reutilizar(envase_id: i64, confirmado: bool) -> OpcionesMarcarPreparada {
    OpcionesMarcarPreparada {
        verificaciones: Some(vec![VerificacionCaja {
            envase_id,
            origen: OrigenVerificacion::DatosReutilizados,
            confirmado,
        }]),
        ..Default::default()
    }
}

#[test]
fn ultimos_datos_de_una_caja_y_cuando_no_se_pueden_reutilizar() {
    let t = montar_f();
    // Sin blísteres anteriores no hay nada que cargar.
    let p = PeticionUltimosDatos {
        paciente_id: 1,
        cn: "123456".into(),
        envases_reparto: vec![2],
    };
    assert_eq!(ok(flujo::ultimos_datos_caja(&t, Some(&p))), None);
    let anterior = validada(&t);
    let u = ok(flujo::ultimos_datos_caja(&t, Some(&p))).unwrap();
    assert_eq!((u.envase_id, u.lote.as_str()), (2, "ENA1"));
    assert_eq!(u.usada_en, anterior.id_publico);
    assert_eq!(u.problema, None);
    // Si el reparto de este blíster no usa esa caja: no.
    let mut otra = p.clone();
    otra.envases_reparto = vec![];
    assert!(ok(flujo::ultimos_datos_caja(&t, Some(&otra)))
        .unwrap()
        .problema
        .is_some());
    // Agotada: no.
    t.bd.exec("UPDATE envase SET unidades_restantes = 0 WHERE id = 2")
        .unwrap();
    let u = ok(flujo::ultimos_datos_caja(&t, Some(&p))).unwrap();
    assert!(u.problema.unwrap().contains("unidades"));
}

#[test]
fn reutilizar_datos_exige_confirmacion_y_queda_auditado() {
    let t = montar_f();
    let b = prep_con(&t, &con(DESDE, 7.0));
    let e = ko(ciclo::marcar_preparada_con(
        &t,
        b.id as f64,
        Some(&reutilizar(2, false)),
    ));
    assert_eq!(e.codigo, "DATOS_REUTILIZADOS_NO_VALIDOS");
    // Una caja que no es de este blíster no se puede «comprobar».
    let ajena = envase(&t, "123456", Some(2), "ENA9", "2027-12-31", 30.0);
    t.bd.exec(&format!(
        "UPDATE envase SET estado = 'agotado', unidades_restantes = 0 WHERE id = {ajena}"
    ))
    .unwrap();
    let e = ko(ciclo::marcar_preparada_con(
        &t,
        b.id as f64,
        Some(&reutilizar(ajena, true)),
    ));
    assert_eq!(e.codigo, "CAJA_NO_DEL_BLISTER");
    marcar_con(&t, b.id, reutilizar(2, true));
    let origen: String = t
        .bd
        .query_row(
            "SELECT origen FROM preparacion_verificacion WHERE preparacion_id = ? AND envase_id = 2",
            [b.id],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(origen, "datos_reutilizados");
    let a = auditadas(&t, "comprobar_caja", "preparacion");
    assert_eq!(a.len(), 1);
    assert!(a[0].as_deref().unwrap().contains("reutiliz"), "{a:?}");
    // En la cola de revisión se ve que hubo datos reutilizados.
    let cola = ok(flujo::cola_revision(&t, None));
    assert_eq!(cola[0].blisteres[0].datos_reutilizados, 1);
}

#[test]
fn reutilizar_una_caja_caducada_se_bloquea() {
    let t = montar_f();
    let b = prep(&t);
    t.bd.exec("UPDATE envase SET caducidad = '2026-10-31' WHERE id = 2")
        .unwrap();
    // Lo para la propia evaluación (la caja caducada no entra en el reparto) o la comprobación de la caja.
    let e = ko(ciclo::marcar_preparada_con(
        &t,
        b.id as f64,
        Some(&reutilizar(2, true)),
    ));
    assert!(!e.mensaje.is_empty());
    assert_eq!(cuenta(&t, "preparacion_verificacion"), 0);
}

// ───────────────────────────── Buscar por lote ─────────────────────────────

#[test]
fn buscar_por_lote_encuentra_blisteres_y_cajas_y_queda_auditado() {
    let t = montar_f();
    let v = validada(&t);
    t.bd.exec("INSERT INTO alerta_calidad(referencia, cn, lote, descripcion) VALUES ('R_99/2026 (inventada)', '654321', 'MET-1', 'Prueba')").unwrap();
    // Con otra escritura del mismo lote (guion, minúsculas): casa igual.
    let r = ok(flujo::buscar_por_lote(
        &t,
        Some(&PeticionBuscarLote {
            lote: "met-01".into(),
            cn: Some("654321".into()),
        }),
    ));
    assert_eq!(r.blisteres.len(), 1);
    assert_eq!(r.blisteres[0].preparacion_id, v.id);
    assert_eq!(r.blisteres[0].paciente_nombre, "Ana López Pérez");
    assert_eq!(r.blisteres[0].unidades, 14.0);
    assert_eq!(r.cajas.len(), 1);
    assert_eq!(r.alertas.len(), 1);
    let a = auditadas(&t, "buscar", "lote");
    assert_eq!(a.len(), 1);
    assert!(a[0].as_deref().unwrap().contains("met-01"));
    // Otro CN: nada.
    let r = ok(flujo::buscar_por_lote(
        &t,
        Some(&PeticionBuscarLote {
            lote: "MET1".into(),
            cn: Some("123456".into()),
        }),
    ));
    assert!(r.blisteres.is_empty() && r.cajas.is_empty());
    // Sin lote: error (y no se audita una búsqueda que no se hizo).
    let e = ko(flujo::buscar_por_lote(
        &t,
        Some(&PeticionBuscarLote::default()),
    ));
    assert!(e.mensaje.contains("lote"));
    assert_eq!(auditadas(&t, "buscar", "lote").len(), 2);
}

// ───────────────────────────── Consulta y cola ─────────────────────────────

#[test]
fn consulta_de_blisteres_sin_historico_por_defecto_con_orden_y_paginas() {
    let t = montar_f();
    let a = validada(&t);
    ok(ciclo::anular_preparacion(
        &t,
        a.id as f64,
        "Error de prueba al preparar",
    ));
    let b = preparada(&t);
    let c = prep_con(&t, &con("2026-11-10", 6.0));
    let f = |x: FiltroBlisteres| ok(flujo::consultar_blisteres(&t, Some(&x)));
    let todo = f(FiltroBlisteres::default());
    assert_eq!(todo.total, 2, "sin el anulado");
    let ids: Vec<i64> = todo.filas.iter().map(|x| x.id).collect();
    assert_eq!(ids, [b.id, c.id], "por fecha de inicio ascendente");
    let hist = f(FiltroBlisteres {
        incluir_historico: true,
        ..Default::default()
    });
    assert_eq!(hist.total, 3);
    let desc = f(FiltroBlisteres {
        orden: Some(ColumnaOrden::FechaInicio),
        descendente: true,
        ..Default::default()
    });
    assert_eq!(desc.filas[0].id, c.id);
    let pag = f(FiltroBlisteres {
        incluir_historico: true,
        por_pagina: Some(2),
        pagina: Some(2),
        ..Default::default()
    });
    assert_eq!((pag.filas.len(), pag.paginas, pag.total), (1, 2, 3));
    let por_estado = f(FiltroBlisteres {
        estado: Some("anulado".into()),
        ..Default::default()
    });
    assert_eq!(por_estado.filas.len(), 1);
    assert_eq!(por_estado.filas[0].id, a.id);
    let texto = f(FiltroBlisteres {
        texto: Some("lópez".into()),
        ..Default::default()
    });
    assert_eq!(texto.total, 2);
    let nadie = f(FiltroBlisteres {
        texto: Some("100%_x".into()),
        ..Default::default()
    });
    assert_eq!(nadie.total, 0);
    let fechas = f(FiltroBlisteres {
        desde: Some("2026-11-12".into()),
        hasta: Some("2026-11-30".into()),
        ..Default::default()
    });
    assert_eq!(
        fechas.filas.iter().map(|x| x.id).collect::<Vec<_>>(),
        [c.id]
    );
    assert!(ko(flujo::consultar_blisteres(
        &t,
        Some(&FiltroBlisteres {
            desde: Some("2026-12-01".into()),
            hasta: Some("2026-11-01".into()),
            ..Default::default()
        })
    ))
    .mensaje
    .contains("posterior"));
}

#[test]
fn cola_de_revision_agrupa_los_preparados_por_paciente() {
    let t = montar_f();
    assert!(ok(flujo::cola_revision(&t, None)).is_empty());
    prep(&t); // borrador: no sale
    let t2 = montar_f();
    let p = preparada(&t2);
    let cola = ok(flujo::cola_revision(&t2, None));
    assert_eq!(cola.len(), 1);
    assert_eq!(cola[0].paciente_nombre, "Ana López Pérez");
    let b = &cola[0].blisteres[0];
    assert_eq!((b.preparacion_id, b.medicamentos, b.tarjetas), (p.id, 2, 1));
    let filtrada = ok(flujo::cola_revision(
        &t2,
        Some(&PeticionCola {
            texto: Some("nadie".into()),
            centro_id: None,
        }),
    ));
    assert!(filtrada.is_empty());
    assert!(ok(flujo::cola_revision(&t, None)).is_empty());
    // Validado: sale de la cola.
    ok(ciclo::validar_preparacion(&t2, p.id as f64, None));
    assert!(ok(flujo::cola_revision(&t2, None)).is_empty());
}

// ───────────────────────────── Llenado por medicamento ─────────────────────────────

#[test]
fn la_evaluacion_trae_los_pasos_de_llenado_con_los_lotes_del_reparto() {
    let t = montar_f();
    let ev = ok(ciclo::evaluar_preparacion(&t, Some(&params().evaluacion)));
    let v = serde_json::to_value(&ev).unwrap();
    let pasos = v["pasosLlenado"].as_array().expect("pasos");
    assert_eq!(pasos.len(), 2);
    let met = pasos.iter().find(|p| p["tratamientoId"] == 1).unwrap();
    assert_eq!(met["resumen"], "1 × 14");
    assert_eq!(met["celdas"].as_array().unwrap().len(), 14);
    assert_eq!(met["lotes"][0]["lote"], "MET1");
    assert_eq!(met["lotes"][0]["cn"], "654321");
    // Cada celda del paso es exactamente una línea del reparto (mismo día, momento, caja y unidades).
    let lineas = v["lineasReparto"].as_array().unwrap();
    for c in met["celdas"].as_array().unwrap() {
        assert!(lineas.iter().any(|l| l["fecha"] == c["fecha"]
            && l["momentoId"] == c["momentoId"]
            && l["envaseId"] == c["envaseId"]
            && l["unidades"] == c["unidades"]));
    }
    // Prerrevisión: el desayuno lleva metformina + enalapril (2) y la cena sólo metformina (1), los 7 días.
    let tot = v["totalesAlveolo"].as_array().expect("totales");
    assert_eq!(tot.len(), 14);
    assert_eq!(tot.iter().filter(|t| t["cantidad"] == "2").count(), 7);
    assert_eq!(tot.iter().filter(|t| t["cantidad"] == "1").count(), 7);
}
