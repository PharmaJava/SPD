//! «Añadir otra caja durante la preparación» (2.4): corregir las unidades reales de la caja que se acaba, registrar la
//! nueva con las mismas comprobaciones de siempre y rehacer el reparto del borrador. Datos inventados.
//!
//! En `montar`: metformina (trat. 1, desayuno y cena: 14 unidades en 7 días) con la caja MET1 (28, cad. 2028-05-31).
use serde_json::Value;

use super::*;
use crate::clinica::envases;
use crate::contexto_pruebas::ContextoPruebas;
use crate::contrato::{EntradaEnvaseParams, EstadoEnvase, RolUsuario};
use crate::preparacion::{tarjeta, vistas};

const MET1: i64 = 1;

fn caja_nueva(t: &ContextoPruebas, lote: &str, caducidad: &str) -> i64 {
    let r = ok(envases::registrar_envase(
        t,
        &EntradaEnvaseParams {
            paciente_id: 1.0,
            tratamiento_id: Some(1.0),
            cn: "654321".into(),
            lote: Some(lote.into()),
            caducidad: Some(caducidad.into()),
            numero_serie: None,
            lectura_datamatrix: None,
            unidades: Some(28.0),
            confirmar_duplicado: None,
        },
        None,
    ));
    assert!(r.ok, "{:?}", r.bloqueos);
    r.envase_id.unwrap()
}

fn ultima_auditoria(t: &ContextoPruebas, entidad: &str) -> (String, Value, Value, String) {
    t.bd.query_row(
        "SELECT accion, antes, despues, motivo FROM auditoria WHERE entidad = ? ORDER BY id DESC LIMIT 1",
        [entidad],
        |r| {
            Ok((
                r.get::<_, String>(0)?,
                serde_json::from_str(&r.get::<_, String>(1)?).unwrap(),
                serde_json::from_str(&r.get::<_, String>(2)?).unwrap(),
                r.get::<_, String>(3)?,
            ))
        },
    )
    .unwrap()
}

/// Unidades del reparto guardado por caja (tratamiento 1).
fn guardado_por_caja(t: &ContextoPruebas, pid: i64) -> Vec<(i64, f64)> {
    let mut s = t
        .bd
        .prepare("SELECT envase_id, SUM(unidades) FROM preparacion_linea WHERE preparacion_id = ? AND tratamiento_id = 1 GROUP BY envase_id ORDER BY envase_id")
        .unwrap();
    s.query_map([pid], |r| Ok((r.get(0)?, r.get(1)?)))
        .unwrap()
        .map(Result::unwrap)
        .collect()
}

#[test]
fn ajustar_unidades_deja_rastro_y_solo_baja() {
    let t = montar_f();
    let e = ok(envases::ajustar_unidades_envase(
        &t,
        MET1 as f64,
        5.0,
        Some("Se acabó a mitad del blíster: sólo quedaban 5"),
    ));
    assert_eq!(e.unidades_restantes, 5.0);
    assert_eq!(e.estado, EstadoEnvase::EnUso);
    let (accion, antes, despues, motivo) = ultima_auditoria(&t, "envase");
    assert_eq!(accion, "modificar");
    assert_eq!(antes["unidadesRestantes"], 28.0);
    assert_eq!(despues["unidadesRestantes"], 5.0);
    assert!(motivo.contains("sólo quedaban 5"), "{motivo}");
    // Nunca sube (ni vuelve a lo de antes), ni por debajo de 0, ni sin motivo.
    for u in [6.0, 28.0, 30.0, -1.0, 0.3] {
        let x = ko(envases::ajustar_unidades_envase(
            &t,
            MET1 as f64,
            u,
            Some("Recuento real"),
        ));
        assert_eq!(x.codigo, "VALIDACION", "{u}: {}", x.mensaje);
    }
    ko(envases::ajustar_unidades_envase(
        &t,
        MET1 as f64,
        4.0,
        Some("  "),
    ));
    assert_eq!(restantes(&t, MET1).0, 5.0);
    // Un administrativo no corrige cajas.
    usar(&t, RolUsuario::Administrativo);
    let x = ko(envases::ajustar_unidades_envase(
        &t,
        MET1 as f64,
        4.0,
        Some("Recuento real"),
    ));
    assert_eq!(x.codigo, "PERMISO");
    // Un técnico sí; a 0 la caja queda agotada y ya no se puede tocar.
    usar(&t, RolUsuario::Tecnico);
    let e = ok(envases::ajustar_unidades_envase(
        &t,
        MET1 as f64,
        0.0,
        Some("La caja estaba vacía"),
    ));
    assert_eq!(e.estado, EstadoEnvase::Agotado);
    assert_eq!(restantes(&t, MET1), (0.0, "agotado".to_string()));
    let (_, _, despues, _) = ultima_auditoria(&t, "envase");
    assert_eq!(despues["estado"], "agotado");
    ko(envases::ajustar_unidades_envase(
        &t,
        MET1 as f64,
        0.0,
        Some("Otra vez"),
    ));
}

#[test]
fn con_la_caja_corta_bloquea_y_con_otra_caja_reparte_con_los_dos_lotes() {
    let t = montar_f();
    ok(envases::ajustar_unidades_envase(
        &t,
        MET1 as f64,
        5.0,
        Some("Recuento real de la caja"),
    ));
    let e = json(&ok(ciclo::evaluar_preparacion(
        &t,
        Some(&params().evaluacion),
    )));
    assert!(codigos(&e, "bloqueos").contains(&"UNIDADES_INSUFICIENTES".to_string()));
    let nueva = caja_nueva(&t, "MET2-B", "2028-11-30");
    let e = json(&ok(ciclo::evaluar_preparacion(
        &t,
        Some(&params().evaluacion),
    )));
    assert!(
        !codigos(&e, "bloqueos").contains(&"UNIDADES_INSUFICIENTES".to_string()),
        "{e}"
    );
    // FEFO: primero la que caduca antes (MET1, sus 5 unidades) y el resto de la nueva.
    let mut por_caja: Vec<(i64, f64)> = Vec::new();
    for l in e["lineasReparto"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|l| l["tratamientoId"] == 1)
    {
        let id = l["envaseId"].as_i64().unwrap();
        match por_caja.iter_mut().find(|x| x.0 == id) {
            Some(x) => x.1 += l["unidades"].as_f64().unwrap(),
            None => por_caja.push((id, l["unidades"].as_f64().unwrap())),
        }
    }
    assert_eq!(por_caja, vec![(MET1, 5.0), (nueva, 9.0)]);
    let paso = e["pasosLlenado"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["tratamientoId"] == 1)
        .unwrap();
    assert_eq!(paso["lotes"].as_array().unwrap().len(), 2);
}

#[test]
fn rehacer_el_reparto_de_un_borrador_lo_audita_y_la_validacion_descuenta_de_las_dos_cajas() {
    let t = montar_f();
    // Tipo de tarjeta configurado (para la etiqueta de la tarjeta).
    let tipo = serde_json::json!({
        "nombre": "Tarjeta de prueba", "filas": 7, "columnas": 4,
        "rotulosTomas": ["DESAYUNO", "COMIDA", "CENA", "NOCHE"], "diasImpresos": false,
        "anchoTarjetaMm": 210, "altoTarjetaMm": 297,
        "zonaEtiqueta": {"xMm": 10, "yMm": 10, "anchoMm": 190, "altoMm": 88}, "loteMaterial": "TB-0001",
    });
    t.bd.run(
        "INSERT OR REPLACE INTO ajuste(clave, valor) VALUES ('tipo_blister', ?)",
        [tipo.to_string()],
    )
    .unwrap();
    let b = prep(&t);
    assert_eq!(guardado_por_caja(&t, b.id), vec![(MET1, 14.0)]);
    // Al llenar se ve que MET1 sólo tenía 5: se corrige y se añade otra caja.
    ok(envases::ajustar_unidades_envase(
        &t,
        MET1 as f64,
        5.0,
        Some("Recuento real de la caja"),
    ));
    let nueva = caja_nueva(&t, "MET2-B", "2028-11-30");
    // Sin motivo no se rehace.
    ko(ciclo::rehacer_reparto_borrador(&t, b.id as f64, None));
    let r = ok(ciclo::rehacer_reparto_borrador(
        &t,
        b.id as f64,
        Some("Se ha acabado la caja: otra caja de metformina"),
    ));
    assert_eq!(
        r.preparacion.estado,
        crate::contrato::EstadoPreparacion::Borrador
    );
    assert_eq!(guardado_por_caja(&t, b.id), vec![(MET1, 5.0), (nueva, 9.0)]);
    let (accion, antes, despues, motivo) = ultima_auditoria(&t, "preparacion");
    assert_eq!(accion, "modificar");
    assert!(motivo.contains("otra caja de metformina"), "{motivo}");
    let cajas_antes: Vec<i64> = antes["lineas"]
        .as_array()
        .unwrap()
        .iter()
        .map(|l| l["envaseId"].as_i64().unwrap())
        .collect();
    assert!(!cajas_antes.contains(&nueva));
    let cajas_despues: Vec<i64> = despues["lineas"]
        .as_array()
        .unwrap()
        .iter()
        .map(|l| l["envaseId"].as_i64().unwrap())
        .collect();
    assert!(cajas_despues.contains(&nueva) && cajas_despues.contains(&MET1));

    // Ya preparado, el reparto está congelado: ni se rehace ni se corrigen sus cajas.
    let p = ok(ciclo::marcar_preparada(&t, b.id as f64));
    assert_eq!(guardado_por_caja(&t, p.id), vec![(MET1, 5.0), (nueva, 9.0)]);
    let x = ko(ciclo::rehacer_reparto_borrador(
        &t,
        b.id as f64,
        Some("Otra vez"),
    ));
    assert_eq!(x.codigo, "ESTADO");
    assert!(x.mensaje.contains("anúlalo"), "{}", x.mensaje);
    let x = ko(envases::ajustar_unidades_envase(
        &t,
        nueva as f64,
        10.0,
        Some("Recuento"),
    ));
    assert_eq!(x.codigo, "ESTADO");

    // Etiqueta, hoja del paciente y etiqueta de la tarjeta: los dos lotes con su caducidad.
    let et = ok(vistas::vista_etiqueta(&t, b.id as f64, None)).html;
    let hoja = ok(vistas::vista_hoja_paciente(&t, b.id as f64)).html;
    let tar = ok(tarjeta::vista_etiqueta_tarjeta(
        &t,
        b.id as f64,
        "tarjeta_contenido",
        0.0,
    ))
    .html;
    // (La etiqueta de la tarjeta escribe la caducidad corta: MM/AA.)
    for (nombre, html, cads) in [
        ("etiqueta", &et, ["05/2028", "11/2028"]),
        ("hoja", &hoja, ["05/2028", "11/2028"]),
        ("tarjeta", &tar, ["05/28", "11/28"]),
    ] {
        for lote in ["MET1", "MET2-B"] {
            assert!(html.contains(lote), "{nombre} sin el lote {lote}: {html}");
        }
        for cad in cads {
            assert!(
                html.contains(cad),
                "{nombre} sin la caducidad {cad}: {html}"
            );
        }
    }

    // Validado: descuenta de las dos cajas (MET1 se agota) y sigue sin poder rehacerse.
    ok(ciclo::validar_preparacion(&t, b.id as f64, None));
    assert_eq!(restantes(&t, MET1), (0.0, "agotado".to_string()));
    assert_eq!(restantes(&t, nueva), (19.0, "en_uso".to_string()));
    assert_eq!(
        ko(ciclo::rehacer_reparto_borrador(
            &t,
            b.id as f64,
            Some("Otra vez")
        ))
        .codigo,
        "ESTADO"
    );
}

#[test]
fn rehacer_no_deja_un_borrador_sin_cajas_suficientes() {
    let t = montar_f();
    let b = prep(&t);
    ok(envases::ajustar_unidades_envase(
        &t,
        MET1 as f64,
        5.0,
        Some("Recuento real de la caja"),
    ));
    // Sin la caja nueva, el reparto no cuadra: se bloquea y el borrador se queda como estaba.
    let x = ko(ciclo::rehacer_reparto_borrador(
        &t,
        b.id as f64,
        Some("Se ha acabado la caja"),
    ));
    assert_eq!(x.codigo, "BLOQUEOS");
    assert!(x.mensaje.contains("faltan"), "{}", x.mensaje);
    assert_eq!(guardado_por_caja(&t, b.id), vec![(MET1, 14.0)]);
    // Un administrativo no puede.
    usar(&t, RolUsuario::Administrativo);
    assert_eq!(
        ko(ciclo::rehacer_reparto_borrador(
            &t,
            b.id as f64,
            Some("Se ha acabado la caja")
        ))
        .codigo,
        "PERMISO"
    );
}
