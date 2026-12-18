//! `tests/clinica-preparacion.test.ts`: etiqueta y hoja del paciente.

use super::*;
use crate::contrato::{EntregaEntrada, TamanoMm, VistaImprimible};

use RolUsuario::*;

fn etiqueta(t: &ContextoPruebas, id: i64) -> VistaImprimible {
    ok(vistas::vista_etiqueta(t, id as f64, None))
}

fn hoja(t: &ContextoPruebas, id: i64) -> VistaImprimible {
    ok(vistas::vista_hoja_paciente(t, id as f64))
}

#[test]
fn etiqueta_un_borrador_lleva_marca_sin_validar_y_no_es_imprimible() {
    let t = montar_f();
    let b = prep(&t);
    let v = etiqueta(&t, b.id);
    assert!(!v.imprimible);
    assert!(v.html.contains("marca-agua\">SIN VALIDAR"));
    assert!(v.problemas.iter().any(|p| p.contains("SIN VALIDAR")));
}

#[test]
fn etiqueta_validada_imprimible_con_qr_del_id_publico_y_trazabilidad() {
    let t = montar_f();
    let val = validada(&t);
    let v = etiqueta(&t, val.id);
    assert!(v.imprimible, "{}", v.problemas.join("; "));
    assert!(v.faltan.is_empty());
    assert!(v
        .html
        .contains(&format!("data-codigo=\"{}\"", val.id_publico)));
    assert!(v.html.contains("data-simbologia=\"qrcode\""));
    assert!(!v.html.contains("marca-agua\">"));
    assert!(v.html.contains("MET1") && v.html.contains("ENA1"));
    assert!(
        !v.html.contains("12345678Z"),
        "el DNI no sale en la etiqueta ni en el QR"
    );
    assert!(v.html.contains("Prep. FA / Val. FA"));
}

#[test]
fn etiqueta_sin_lote_en_una_caja_no_es_imprimible_y_lo_dice() {
    let t = montar_f();
    let val = validada(&t);
    t.bd.exec("PRAGMA ignore_check_constraints = ON").unwrap();
    t.bd.exec("UPDATE envase SET lote = '' WHERE id = 1")
        .unwrap();
    t.bd.exec("PRAGMA ignore_check_constraints = OFF").unwrap();
    let v = etiqueta(&t, val.id);
    assert!(!v.imprimible);
    assert!(
        v.faltan.iter().any(|f| f.contains("lote_caducidad")),
        "{:?}",
        v.faltan
    );
    let h = hoja(&t, val.id);
    assert!(!h.imprimible);
    assert!(h.faltan.iter().any(|f| f.contains("lote")));
}

#[test]
fn etiqueta_y_hoja_escapan_el_html_de_los_datos() {
    let t = montar_f();
    t.bd.exec("UPDATE paciente SET nombre = '<img src=x onerror=alert(1)>', apellido1 = 'O\"Brien' WHERE id = 1").unwrap();
    t.bd.exec("UPDATE tratamiento SET principio_activo = 'Metformina <b>', dosis_texto = '\"850\"' WHERE id = 1").unwrap();
    let val = validada(&t);
    for v in [etiqueta(&t, val.id), hoja(&t, val.id)] {
        assert!(!v.html.contains("<img src=x"));
        assert!(!v.html.contains("Metformina <b>"));
        assert!(v.html.contains("&lt;img src=x onerror=alert(1)&gt;"));
        assert!(v.html.contains("O&quot;Brien"));
    }
}

#[test]
fn etiqueta_sin_telefono_de_la_farmacia_no_se_bloquea_lleva_la_medicacion_aparte() {
    let t = montar_f();
    t.bd.exec("UPDATE farmacia SET telefono = NULL").unwrap();
    t.bd.exec("INSERT INTO tratamiento(id, paciente_id, principio_activo, dosis_texto, emblistable, nota_farmaceutico) VALUES (3,1,'Warfarina','5 mg',0,'Misma hora')").unwrap();
    pauta_simple(&t, 3, &[(3, 1.0)]);
    let val = validada(&t);
    let v = etiqueta(&t, val.id);
    assert!(v.imprimible, "{}", v.problemas.join("; "));
    assert!(v.html.contains("ADMINISTRAR APARTE: Warfarina 5 mg"));
}

#[test]
fn etiqueta_anulada_marca_anulada_y_no_se_imprime() {
    let t = montar_f();
    let val = validada(&t);
    ok(ciclo::anular_preparacion(
        &t,
        val.id as f64,
        "Error de lote",
    ));
    let v = etiqueta(&t, val.id);
    assert!(!v.imprimible);
    assert!(v.html.contains("marca-agua\">ANULADA"));
}

#[test]
fn etiqueta_y_hoja_una_alerta_posterior_sobre_una_caja_usada_las_hace_no_imprimibles() {
    let t = montar_f();
    let val = validada(&t);
    t.bd.exec("INSERT INTO alerta_calidad(referencia, lote) VALUES ('R_5/2026','ENA1')")
        .unwrap();
    for v in [etiqueta(&t, val.id), hoja(&t, val.id)] {
        assert!(!v.imprimible);
        assert!(v.problemas.iter().any(|p| p.contains("R_5/2026")));
    }
}

#[test]
fn etiqueta_de_14_dias_pasa_a_resumen_por_medicamento_y_sigue_siendo_imprimible() {
    let t = montar_f();
    t.bd.exec("UPDATE envase SET unidades_restantes = 60, unidades_inicio = 60 WHERE id IN (1,2)")
        .unwrap();
    let b = prep_con(&t, &con(DESDE, 13.0));
    let p = ok(ciclo::marcar_preparada(&t, b.id as f64));
    let val = ok(ciclo::validar_preparacion(&t, p.id as f64, None));
    let v = etiqueta(&t, val.id);
    assert!(v.html.contains("RESUMEN DEL PERIODO"));
    assert!(v.imprimible, "{}", v.problemas.join("; "));
}

#[test]
fn hoja_del_paciente_mapa_descripcion_lotes_caducidad_y_quien_preparo_valido() {
    let t = montar(Some(Tecnico), true);
    let p = preparada(&t);
    usar(&t, Farmaceutico);
    let val = ok(ciclo::validar_preparacion(&t, p.id as f64, None));
    let h = hoja(&t, val.id);
    assert!(h.imprimible, "{}", h.problemas.join("; "));
    for s in [
        "Plan de administración",
        "Martes 03/11",
        "<b>A</b> ×1",
        "Comprimido blanco",
        "Comprimido blanco, oblongo",
        "Lote MET1 · cad. 31/05/2028 · CN 654321",
        "Caduca el SPD:</b> 15/11/2026",
        "Preparado por:</b> Técnico Prueba (TE)",
        "Validado por:</b> Farma Prueba (FA)",
    ] {
        assert!(h.html.contains(s), "falta «{s}»");
    }
    assert!(h
        .html
        .contains(&format!("data-codigo=\"{}\"", val.id_publico)));
}

#[test]
fn hoja_del_paciente_borrador_con_marca_de_agua_validez_extendida_con_su_aviso() {
    let t = montar_f();
    t.bd.exec("INSERT INTO ajuste(clave,valor) VALUES ('validez_extendida_permitida','1')")
        .unwrap();
    let mut p = params();
    p.evaluacion.dias_validez = Some(20.0);
    p.evaluacion.justificacion = Some("Entrega quincenal".into());
    let b = prep_con(&t, &p);
    let h = hoja(&t, b.id);
    assert!(!h.imprimible);
    assert!(h.html.contains("marca-agua\">SIN VALIDAR"));
    assert!(h.html.contains("Validez de 20 días"));
}

#[test]
fn etiqueta_con_otro_tamano_se_compone_para_ese_espacio_y_no_recorta() {
    let t = montar_f();
    let val = validada(&t);
    let est = etiqueta(&t, val.id);
    assert!(est.html.contains("@page{size:100mm 150mm"));
    let g = ok(vistas::vista_etiqueta(
        &t,
        val.id as f64,
        Some(&TamanoMm {
            ancho_mm: 99.1,
            alto_mm: 67.7,
        }),
    ));
    assert!(g.html.contains("@page{size:99.1mm 67.7mm"));
    assert!(
        g.html
            .contains(&format!("data-codigo=\"{}\"", val.id_publico)),
        "el código a la hoja A4 sigue"
    );
    let diminuta = ok(vistas::vista_etiqueta(
        &t,
        val.id as f64,
        Some(&TamanoMm {
            ancho_mm: 30.0,
            alto_mm: 20.0,
        }),
    ));
    assert!(!diminuta.imprimible, "si no cabe, no es imprimible");
    assert_eq!(
        ko(vistas::vista_etiqueta(
            &t,
            val.id as f64,
            Some(&TamanoMm {
                ancho_mm: 5.0,
                alto_mm: 20.0
            })
        ))
        .codigo,
        "VALIDACION"
    );
    assert_eq!(
        ko(vistas::vista_etiqueta(
            &t,
            val.id as f64,
            Some(&TamanoMm {
                ancho_mm: f64::NAN,
                alto_mm: 20.0
            })
        ))
        .codigo,
        "VALIDACION"
    );
}

#[test]
fn etiqueta_entregada_sigue_siendo_imprimible() {
    let t = montar_f();
    let val = validada(&t);
    ok(ciclo::registrar_entrega(
        &t,
        val.id as f64,
        Some(&EntregaEntrada {
            entregado_a: "Ana".into(),
            contacto_id: None,
            observaciones: None,
            relacion: Some(crate::contrato::RelacionRecoge::Paciente),
            documento: Some("12345678Z".into()),
            documento_extranjero: None,
            firma_png: None,
            confirmar_no_autorizado: None,
        }),
    ));
    assert!(etiqueta(&t, val.id).imprimible);
}
