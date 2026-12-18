//! Tarjeta semanal: disposición guardada en cada preparación, regla de los días impresos al preparar, material de
//! la tarjeta anotado y etiquetas de la tarjeta (cabecera y contenido). Datos inventados.

use super::*;
use crate::contrato::VistaTarjeta;
use crate::preparacion::tarjeta;
use serde_json::json;

use RolUsuario::*;

/// Tarjeta de 4 columnas (las 4 tomas de las pruebas) con o sin Lun … Dom impresos.
fn poner_tipo(t: &ContextoPruebas, dias_impresos: bool, lote: &str) {
    let v = json!({
        "nombre": "Standard", "filas": 7, "columnas": 4,
        "rotulosTomas": ["DESAYUNO", "COMIDA", "CENA", "NOCHE"], "diasImpresos": dias_impresos,
        "anchoTarjetaMm": 210, "altoTarjetaMm": 297,
        "zonaEtiqueta": {"xMm": 10, "yMm": 10, "anchoMm": 190, "altoMm": 88}, "loteMaterial": lote,
    });
    t.bd.run(
        "INSERT OR REPLACE INTO ajuste(clave, valor) VALUES ('tipo_blister', ?)",
        [v.to_string()],
    )
    .unwrap();
}

fn ajuste(t: &ContextoPruebas, clave: &str, valor: &str) {
    t.bd.run(
        "INSERT OR REPLACE INTO ajuste(clave, valor) VALUES (?, ?)",
        [clave, valor],
    )
    .unwrap();
}

fn eval(t: &ContextoPruebas) -> Value {
    json(&ok(ciclo::evaluar_preparacion(
        t,
        Some(&params().evaluacion),
    )))
}

fn vista(t: &ContextoPruebas, id: i64, plantilla: &str, indice: usize) -> VistaTarjeta {
    ok(tarjeta::vista_etiqueta_tarjeta(
        t,
        id as f64,
        plantilla,
        indice as f64,
    ))
}

fn primera_fila(v: &Value) -> Value {
    v["mapas"][0]["filas"][0].clone()
}

#[test]
fn la_disposicion_que_guarda_ajustes_llega_a_la_preparacion() {
    let t = montar_f();
    // DESDE es martes: «empieza en el primer día» pone el martes en la primera fila.
    assert_eq!(primera_fila(&eval(&t))["fecha"], DESDE);
    // Ajustes guarda «inicio_dia» (snake_case): con días fijos la primera fila es el lunes, vacío.
    ajuste(&t, "inicio_dia", "convencional");
    let e = eval(&t);
    assert_eq!(primera_fila(&e)["diaSemana"], 1, "{}", primera_fila(&e));
    // De martes a lunes caben en una tarjeta: el lunes siguiente va en la fila «Lun».
    assert_eq!(primera_fila(&e)["fecha"], "2026-11-09");
    assert_eq!(e["mapas"].as_array().unwrap().len(), 1);
}

#[test]
fn una_preparacion_conserva_su_disposicion_aunque_cambien_los_ajustes() {
    let t = montar_f();
    ajuste(&t, "inicio_dia", "convencional");
    let val = validada(&t);
    let guardada: String =
        t.bd.query_row(
            "SELECT disposicion FROM preparacion WHERE id = ?",
            [val.id],
            |r| r.get(0),
        )
        .unwrap();
    assert!(guardada.contains("convencional"), "{guardada}");
    // Se cambia la disposición DESPUÉS: el mapa de la preparación ya llenada no cambia.
    ajuste(&t, "inicio_dia", "cronologico");
    let ev = json(&ok(ciclo::obtener_preparacion(&t, val.id as f64)));
    let fila = &ev["evaluacion"]["mapas"][0]["filas"][0];
    assert_eq!(fila["diaSemana"], 1, "{fila}");
    assert_ne!(fila["fecha"], DESDE);
}

#[test]
fn una_preparacion_anterior_sin_disposicion_guardada_usa_la_de_entonces() {
    let t = montar_f();
    let val = validada(&t);
    // Como una preparación de la versión anterior: sin disposición guardada. Entonces la de Ajustes no llegaba
    // (siempre el primer día) y así se llenó el cartón.
    t.bd.run(
        "UPDATE preparacion SET disposicion = NULL WHERE id = ?",
        [val.id],
    )
    .unwrap();
    ajuste(&t, "inicio_dia", "convencional");
    let ev = json(&ok(ciclo::obtener_preparacion(&t, val.id as f64)));
    assert_eq!(ev["evaluacion"]["mapas"][0]["filas"][0]["fecha"], DESDE);
}

#[test]
fn con_dias_impresos_y_primer_dia_no_se_prepara() {
    let t = montar_f();
    // El ajuste se pone a mano (Ajustes no deja guardarlo): la preparación lo para igual.
    poner_tipo(&t, true, "TB-0001");
    let e = eval(&t);
    assert_eq!(e["validable"], false);
    assert!(
        codigos(&e, "bloqueos").contains(&"DISPOSICION_INVALIDA".to_string()),
        "{:?}",
        codigos(&e, "bloqueos")
    );
    assert!(textos(&e, "bloqueos").iter().any(|b| b.contains("Lun")));
    let x = ko(ciclo::crear_preparacion(&t, Some(&params())));
    assert_eq!(x.codigo, "BLOQUEOS");
    // Girada, tampoco.
    ajuste(&t, "inicio_dia", "convencional");
    ajuste(&t, "rotar_180", "true");
    assert_eq!(eval(&t)["validable"], false);
    // Días fijos y sin giro: se prepara.
    ajuste(&t, "rotar_180", "false");
    assert_eq!(eval(&t)["validable"], true);
    // Sin días impresos, cualquier disposición vale.
    poner_tipo(&t, false, "TB-0001");
    ajuste(&t, "inicio_dia", "cronologico");
    assert_eq!(eval(&t)["validable"], true);
}

#[test]
fn al_crear_se_anota_el_tipo_y_el_lote_de_la_tarjeta() {
    let t = montar_f();
    ajuste(&t, "inicio_dia", "convencional");
    poner_tipo(&t, true, "TB-0001");
    let b = prep(&t);
    let (tipo, lote): (Option<String>, Option<String>) =
        t.bd.query_row(
            "SELECT blister_tipo, blister_lote FROM preparacion WHERE id = ?",
            [b.id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap();
    assert_eq!(
        (tipo.as_deref(), lote.as_deref()),
        (Some("Standard"), Some("TB-0001"))
    );
    // Cambiar de lote después no reescribe la preparación (es la foto de lo usado).
    poner_tipo(&t, true, "TB-0002");
    let lote2: Option<String> =
        t.bd.query_row(
            "SELECT blister_lote FROM preparacion WHERE id = ?",
            [b.id],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(lote2.as_deref(), Some("TB-0001"));
    // Sin lote en Ajustes se guarda vacío (NULL), no un texto inventado.
    poner_tipo(&t, true, "");
    let otra = prep_con(&t, &con("2026-11-10", 5.0));
    let sin: Option<String> =
        t.bd.query_row(
            "SELECT blister_lote FROM preparacion WHERE id = ?",
            [otra.id],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(sin, None);
}

fn montar_tarjeta() -> ContextoPruebas {
    let t = montar_f();
    ajuste(&t, "inicio_dia", "convencional");
    poner_tipo(&t, true, "TB-0001");
    t.bd.exec("UPDATE paciente SET cip_autonomico = 'ZZZZ000000000000' WHERE id = 1")
        .unwrap();
    t
}

#[test]
fn etiqueta_de_tarjeta_sin_tipo_configurado_no_se_hace() {
    let t = montar_f();
    let val = validada(&t);
    let x = ko(tarjeta::vista_etiqueta_tarjeta(
        &t,
        val.id as f64,
        "tarjeta_cabecera",
        0.0,
    ));
    assert_eq!(x.codigo, "SIN_TIPO_BLISTER");
}

#[test]
fn cabecera_de_tarjeta_validada_con_sus_datos() {
    let t = montar_tarjeta();
    let val = validada(&t);
    let v = vista(&t, val.id, "tarjeta_cabecera", 0);
    assert!(v.imprimible, "{:?} {:?}", v.problemas, v.faltan);
    assert_eq!((v.tarjetas, v.indice), (1, 0));
    assert_eq!((v.ancho_mm, v.alto_mm), (190.0, 88.0));
    for s in [
        "López Pérez, Ana",
        "ZZZZ000000000000",
        "955 000 000",
        "TB-0001",
        "Standard",
        &format!("ID Blíster: {}<", val.id),
    ] {
        assert!(v.html.contains(s), "falta «{s}»");
    }
    assert!(v.html.contains("Si precisa (SP)"));
    assert!(!v.html.contains("12345678Z"), "el DNI no sale");
    // El validador es quien validó (el farmacéutico de las pruebas).
    let val_nombre: String =
        t.bd.query_row(
            "SELECT u.nombre FROM preparacion p JOIN usuario u ON u.id = p.validado_por WHERE p.id = ?",
            [val.id],
            |r| r.get(0),
        )
        .unwrap();
    assert!(v
        .html
        .contains(&spd_dominio::etiquetas::escapar_html(&val_nombre)));
    // Una sola tarjeta: no hay una segunda.
    let x = ko(tarjeta::vista_etiqueta_tarjeta(
        &t,
        val.id as f64,
        "tarjeta_cabecera",
        1.0,
    ));
    assert!(x.mensaje.contains("1 tarjeta:"), "{}", x.mensaje);
    ko(tarjeta::vista_etiqueta_tarjeta(
        &t,
        val.id as f64,
        "no_existe",
        0.0,
    ));
}

#[test]
fn tarjeta_sanitaria_sin_cip_dice_no_consta() {
    let t = montar_f();
    ajuste(&t, "inicio_dia", "convencional");
    poner_tipo(&t, true, "TB-0001");
    let val = validada(&t);
    let v = vista(&t, val.id, "tarjeta_cabecera", 0);
    assert!(v.html.contains("no consta"));
}

#[test]
fn contenido_de_tarjeta_con_lotes_posologia_y_apariencia() {
    let t = montar_tarjeta();
    let val = validada(&t);
    // Tarjeta 1: martes a domingo (6 días). Metformina 1-0-1-0, enalapril 1-0-0-0.
    let v = vista(&t, val.id, "tarjeta_contenido", 0);
    assert!(v.imprimible, "{:?} {:?}", v.problemas, v.faltan);
    for s in [
        "MET1", "ENA1", "1-0-1-0", "1-0-0-0", "05/28", "12/27", "oblongo",
    ] {
        assert!(v.html.contains(s), "falta «{s}»");
    }
    // En A4, lo mismo y a tamaño de folio.
    let a4 = vista(&t, val.id, "contenido_a4", 0);
    assert!(a4.imprimible, "{:?}", a4.problemas);
    assert_eq!((a4.ancho_mm, a4.alto_mm), (210.0, 297.0));
}

#[test]
fn contenido_con_apariencia_sin_confirmar_lo_dice_y_no_la_inventa() {
    let t = montar_tarjeta();
    // Sin confirmar no se puede preparar; aquí la confirmación se retira después de validar.
    let val = validada(&t);
    t.bd.exec("UPDATE medicamento SET descripcion_estado = 'propuesta' WHERE cn = '654321'")
        .unwrap();
    let v = vista(&t, val.id, "tarjeta_contenido", 0);
    assert!(v.html.contains("sin confirmar"));
    assert!(!v.html.contains("oblongo"));
    assert!(
        v.avisos
            .iter()
            .any(|a| a.contains("Apariencia sin confirmar")),
        "{:?}",
        v.avisos
    );
}

#[test]
fn borrador_lleva_marca_de_agua_y_no_es_imprimible() {
    let t = montar_tarjeta();
    let b = prep(&t);
    let v = vista(&t, b.id, "tarjeta_contenido", 0);
    assert!(!v.imprimible);
    assert!(v.html.contains("marca-agua\">SIN VALIDAR"));
}

#[test]
fn preparacion_sin_material_anotado_no_imprime_la_cabecera() {
    let t = montar_tarjeta();
    let val = validada(&t);
    t.bd.run(
        "UPDATE preparacion SET blister_tipo = NULL, blister_lote = NULL WHERE id = ?",
        [val.id],
    )
    .unwrap();
    let v = vista(&t, val.id, "tarjeta_cabecera", 0);
    assert!(!v.imprimible);
    assert!(
        v.problemas.iter().any(|p| p.contains("tipo de tarjeta")),
        "{:?}",
        v.problemas
    );
}

#[test]
fn alerta_de_calidad_sobre_una_caja_bloquea_la_etiqueta_de_tarjeta() {
    let t = montar_tarjeta();
    let val = validada(&t);
    t.bd.exec(
        "INSERT INTO alerta_calidad(referencia, cn, lote) VALUES ('R_99/2026','654321','MET1')",
    )
    .unwrap();
    let v = vista(&t, val.id, "tarjeta_contenido", 0);
    assert!(!v.imprimible);
}

#[test]
fn ver_la_etiqueta_de_tarjeta_queda_auditado_y_pide_sesion() {
    let t = montar_tarjeta();
    let val = validada(&t);
    let antes = cuenta(&t, "auditoria");
    vista(&t, val.id, "tarjeta_contenido", 0);
    assert_eq!(cuenta(&t, "auditoria"), antes + 1);
    usar(&t, Tecnico);
    vista(&t, val.id, "tarjeta_contenido", 0);
}

#[test]
fn el_logo_de_la_farmacia_sale_en_la_cabecera_si_es_una_imagen_valida() {
    let t = montar_tarjeta();
    let val = validada(&t);
    let mut png = vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
    png.extend_from_slice(&[0; 16]);
    t.bd.run("UPDATE farmacia SET logo = ? WHERE id = 1", [png])
        .unwrap();
    let v = vista(&t, val.id, "tarjeta_cabecera", 0);
    assert!(v.html.contains("data:image/png;base64,"));
    // Lo que no es PNG ni JPEG no se dibuja.
    t.bd.run(
        "UPDATE farmacia SET logo = ? WHERE id = 1",
        [b"GIF89a....".to_vec()],
    )
    .unwrap();
    let v = vista(&t, val.id, "tarjeta_cabecera", 0);
    assert!(!v.html.contains("data:image"));
}

#[test]
fn un_borrador_se_sigue_repartiendo_con_su_disposicion() {
    let t = montar_f();
    ajuste(&t, "inicio_dia", "convencional");
    let b = prep(&t);
    ajuste(&t, "inicio_dia", "cronologico");
    let ev = json(&ok(ciclo::obtener_preparacion(&t, b.id as f64)));
    assert_eq!(ev["evaluacion"]["mapas"][0]["filas"][0]["diaSemana"], 1);
    // Y al marcarla preparada y validarla, igual.
    let p = ok(ciclo::marcar_preparada(&t, b.id as f64));
    let v = ok(ciclo::validar_preparacion(&t, p.id as f64, None));
    let ev = json(&ok(ciclo::obtener_preparacion(&t, v.id as f64)));
    assert_eq!(ev["evaluacion"]["mapas"][0]["filas"][0]["diaSemana"], 1);
}

#[test]
fn el_medicamento_saltado_sale_fuera_de_blister_con_asterisco_y_el_motivo() {
    use crate::contrato::{OmisionPreparacion, OpcionesMarcarPreparada, OpcionesValidacion};
    let t = montar_tarjeta();
    let b = prep(&t);
    let o = OpcionesMarcarPreparada {
        omisiones: Some(vec![OmisionPreparacion {
            tratamiento_id: 2,
            motivo: "Sin existencias, se entrega aparte".into(),
        }]),
        ..Default::default()
    };
    ok(ciclo::marcar_preparada_con(&t, b.id as f64, Some(&o)));
    let acepta = OpcionesValidacion {
        confirmar_alergias: None,
        validador_id: None,
        aceptar_omisiones: Some(true),
    };
    ok(ciclo::validar_preparacion(&t, b.id as f64, Some(&acepta)));
    let v = vista(&t, b.id, "tarjeta_cabecera", 0);
    assert!(
        v.html.contains("No va en el blíster: Sin existencias"),
        "{}",
        v.html
    );
    assert!(v.html.contains("(*)"), "{}", v.html);
}
