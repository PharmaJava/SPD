//! Quién recoge el SPD: documento, relación, autorización, firma, historial y justificante (datos inventados).

use super::*;
use crate::contrato::{EntregaEntrada, RelacionRecoge};
use crate::preparacion::entrega;

/// PNG mínimo (sólo la cabecera y unos ceros): basta para la comprobación de la firma.
const FIRMA: &str = "data:image/png;base64,iVBORw0KGgoAAAAA";

fn base() -> EntregaEntrada {
    EntregaEntrada {
        entregado_a: "Ana López Pérez".into(),
        contacto_id: None,
        observaciones: None,
        relacion: Some(RelacionRecoge::Paciente),
        documento: Some("12345678Z".into()),
        documento_extranjero: None,
        firma_png: None,
        confirmar_no_autorizado: None,
    }
}

fn entregar(t: &ContextoPruebas, id: i64, e: &EntregaEntrada) -> ResultadoSpd<PreparacionDto> {
    ciclo::registrar_entrega(t, id as f64, Some(e))
}

/// Entregado a, documento, tipo, relación, no autorizado y firma de la (única) entrega.
type FilaEntrega = (
    String,
    Option<String>,
    Option<String>,
    String,
    i64,
    Option<Vec<u8>>,
);

fn fila_entrega(t: &ContextoPruebas) -> FilaEntrega {
    t.bd.query_row(
        "SELECT entregado_a, recoge_documento, recoge_tipo_documento, recoge_relacion, recoge_no_autorizado, firma FROM entrega",
        [],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?)),
    )
    .unwrap()
}

fn ajuste(t: &ContextoPruebas, clave: &str) {
    t.bd.run("INSERT INTO ajuste(clave, valor) VALUES (?, '1')", [clave])
        .unwrap();
}

#[test]
fn el_paciente_recoge_con_su_dni_y_queda_todo_anotado() {
    let t = montar_f();
    let v = validada(&t);
    let mut e = base();
    e.documento = Some("12.345.678-z".into());
    assert_eq!(json(&ok(entregar(&t, v.id, &e)))["estado"], "entregado");
    let (a, doc, tipo, rel, noaut, firma) = fila_entrega(&t);
    assert_eq!(a, "Ana López Pérez");
    assert_eq!(doc.as_deref(), Some("12345678Z"));
    assert_eq!(tipo.as_deref(), Some("dni"));
    assert_eq!(rel, "paciente");
    assert_eq!(noaut, 0);
    assert_eq!(firma, None);
}

#[test]
fn sin_relacion_o_sin_documento_no_se_entrega_y_no_deja_nada() {
    let t = montar_f();
    let v = validada(&t);
    let mut e = base();
    e.relacion = None;
    assert_eq!(ko(entregar(&t, v.id, &e)).codigo, "VALIDACION");
    let mut e = base();
    e.documento = None;
    assert_eq!(ko(entregar(&t, v.id, &e)).codigo, "RECOGE_SIN_DOCUMENTO");
    e.documento = Some("   ".into());
    assert_eq!(ko(entregar(&t, v.id, &e)).codigo, "RECOGE_SIN_DOCUMENTO");
    assert_eq!(cuenta(&t, "entrega"), 0);
    assert_eq!(
        json(&ok(ciclo::obtener_preparacion(&t, v.id as f64)).preparacion)["estado"],
        "validado"
    );
}

#[test]
fn la_farmacia_puede_permitir_que_el_paciente_recoja_sin_documento_pero_nadie_mas() {
    let t = montar_f();
    ajuste(&t, "entrega_documento_opcional_paciente");
    t.bd.exec("INSERT INTO contacto(id,paciente_id,tipo,nombre,autorizado_recoger) VALUES (2,1,'familiar','Marta Inventada',1)").unwrap();
    let v = validada(&t);
    let mut e = base();
    e.entregado_a = "Marta Inventada".into();
    e.relacion = None;
    e.contacto_id = Some(2.0);
    e.documento = None;
    assert_eq!(ko(entregar(&t, v.id, &e)).codigo, "RECOGE_SIN_DOCUMENTO");
    let mut e = base();
    e.documento = None;
    ok(entregar(&t, v.id, &e));
    let (_, doc, tipo, rel, ..) = fila_entrega(&t);
    assert_eq!((doc, tipo, rel.as_str()), (None, None, "paciente"));
}

#[test]
fn la_letra_del_dni_se_comprueba() {
    let t = montar_f();
    let v = validada(&t);
    let mut e = base();
    e.documento = Some("12345678A".into());
    let err = ko(entregar(&t, v.id, &e));
    assert_eq!(err.codigo, "DOCUMENTO_LETRA_INCORRECTA");
    e.documento = Some("PAS-123".into());
    assert_eq!(
        ko(entregar(&t, v.id, &e)).codigo,
        "DOCUMENTO_FORMATO_INCORRECTO"
    );
    assert_eq!(cuenta(&t, "entrega"), 0);
}

#[test]
fn documento_extranjero_solo_si_la_farmacia_lo_admite() {
    let t = montar_f();
    t.bd.exec("UPDATE paciente SET dni_nie = NULL WHERE id = 1")
        .unwrap();
    let v = validada(&t);
    let mut e = base();
    e.documento = Some("PAS-123".into());
    e.documento_extranjero = Some(true);
    assert_eq!(
        ko(entregar(&t, v.id, &e)).codigo,
        "DOCUMENTO_EXTRANJERO_NO_ADMITIDO"
    );
    ajuste(&t, "entrega_admite_documento_extranjero");
    ok(entregar(&t, v.id, &e));
    let (_, doc, tipo, ..) = fila_entrega(&t);
    assert_eq!(
        (doc.as_deref(), tipo.as_deref()),
        (Some("PAS123"), Some("extranjero"))
    );
}

#[test]
fn un_documento_distinto_del_de_la_ficha_no_se_entrega() {
    let t = montar_f();
    t.bd.exec("INSERT INTO contacto(id,paciente_id,tipo,nombre,dni_nie,autorizado_recoger) VALUES (2,1,'familiar','Marta Inventada','87654321X',1)").unwrap();
    let v = validada(&t);
    // El paciente (ficha: 12345678Z) con otro DNI válido.
    let mut e = base();
    e.documento = Some("87654321X".into());
    assert_eq!(ko(entregar(&t, v.id, &e)).codigo, "DOCUMENTO_NO_COINCIDE");
    // El contacto (ficha: 87654321X) con el DNI del paciente.
    let mut e = base();
    e.entregado_a = "Marta Inventada".into();
    e.relacion = None;
    e.contacto_id = Some(2.0);
    e.documento = Some("12345678Z".into());
    assert_eq!(ko(entregar(&t, v.id, &e)).codigo, "DOCUMENTO_NO_COINCIDE");
    // Con el suyo, sí; y la relación sale de su ficha (familiar).
    e.documento = Some("87654321x".into());
    ok(entregar(&t, v.id, &e));
    let (a, _, _, rel, noaut, _) = fila_entrega(&t);
    assert_eq!(
        (a.as_str(), rel.as_str(), noaut),
        ("Marta Inventada", "familiar", 0)
    );
}

#[test]
fn un_contacto_con_la_relacion_paciente_es_una_contradiccion() {
    let t = montar_f();
    t.bd.exec("INSERT INTO contacto(id,paciente_id,tipo,nombre,autorizado_recoger) VALUES (2,1,'familiar','Marta Inventada',1)").unwrap();
    let v = validada(&t);
    let mut e = base();
    e.contacto_id = Some(2.0);
    assert_eq!(ko(entregar(&t, v.id, &e)).codigo, "VALIDACION");
}

#[test]
fn quien_no_es_paciente_ni_autorizado_necesita_confirmacion_y_queda_marcado() {
    let t = montar_f();
    let v = validada(&t);
    let mut e = base();
    e.entregado_a = "Vecino Inventado".into();
    e.relacion = Some(RelacionRecoge::Otra);
    e.documento = Some("00000000T".into());
    let err = ko(entregar(&t, v.id, &e));
    assert_eq!(err.codigo, "RECOGE_NO_AUTORIZADO");
    assert!(err.mensaje.contains("Vecino Inventado"));
    assert_eq!(cuenta(&t, "entrega"), 0);
    e.confirmar_no_autorizado = Some(true);
    ok(entregar(&t, v.id, &e));
    let (_, _, _, rel, noaut, _) = fila_entrega(&t);
    assert_eq!((rel.as_str(), noaut), ("otra", 1));
    // Queda en la auditoría del blíster con su motivo.
    let a = t.auditadas.borrow();
    let d = a
        .iter()
        .find(|a| a.entidad == "preparacion" && a.accion == "entregar")
        .unwrap();
    assert!(d
        .motivo
        .as_deref()
        .unwrap_or("")
        .contains("no es el paciente ni un autorizado"));
}

#[test]
fn la_firma_se_guarda_en_la_base_y_una_firma_que_no_es_png_se_rechaza() {
    let t = montar_f();
    let v = validada(&t);
    let mut e = base();
    e.firma_png = Some("data:image/jpeg;base64,/9j/4AAQ".into());
    assert_eq!(ko(entregar(&t, v.id, &e)).codigo, "VALIDACION");
    e.firma_png = Some("data:image/png;base64,AAAAAAAAAAAA".into());
    assert_eq!(ko(entregar(&t, v.id, &e)).codigo, "VALIDACION");
    e.firma_png = Some("data:image/png;base64,¡no es base64!".into());
    assert_eq!(ko(entregar(&t, v.id, &e)).codigo, "VALIDACION");
    let enorme = format!(
        "data:image/png;base64,{}",
        "A".repeat(entrega::FIRMA_MAX_BYTES * 2)
    );
    e.firma_png = Some(enorme);
    assert_eq!(ko(entregar(&t, v.id, &e)).codigo, "VALIDACION");
    assert_eq!(cuenta(&t, "entrega"), 0);
    e.firma_png = Some(FIRMA.into());
    ok(entregar(&t, v.id, &e));
    let (.., firma) = fila_entrega(&t);
    assert_eq!(firma.unwrap()[..4], [0x89, b'P', b'N', b'G']);
    let dto = ok(entrega::obtener_entrega(&t, v.id as f64)).unwrap();
    assert!(dto.con_firma);
    assert_eq!(dto.documento_enmascarado.as_deref(), Some("******78Z"));
}

#[test]
fn la_entrega_sale_en_el_historial_del_paciente_sin_el_documento_completo() {
    let t = montar_f();
    let v = validada(&t);
    ok(entregar(&t, v.id, &base()));
    let a = t.auditadas.borrow();
    let pac = a
        .iter()
        .find(|a| a.entidad == "paciente" && a.accion == "entregar")
        .expect("la entrega queda en el historial del paciente");
    assert_eq!(pac.entidad_id.as_deref(), Some("1"));
    let d = pac.despues.as_ref().unwrap();
    assert_eq!(d["recoge"], "Ana López Pérez");
    assert_eq!(d["relacion"], "El propio paciente");
    assert_eq!(d["documento"], "******78Z");
    let prep = a
        .iter()
        .find(|a| a.entidad == "preparacion" && a.accion == "entregar")
        .unwrap();
    for x in [pac, prep] {
        let txt = serde_json::to_string(&x.despues).unwrap();
        assert!(!txt.contains("12345678Z"), "{txt}");
    }
}

#[test]
fn las_barreras_de_siempre_siguen_estado_y_alerta_de_calidad() {
    let t = montar_f();
    let p = preparada(&t);
    assert_eq!(ko(entregar(&t, p.id, &base())).codigo, "ESTADO");
    ok(validar(&t, p.id));
    t.bd.exec(
        "INSERT INTO alerta_calidad(referencia, cn, lote) VALUES ('R_77/2026','123456','ENA1')",
    )
    .unwrap();
    assert_eq!(ko(entregar(&t, p.id, &base())).codigo, "ALERTA_CALIDAD");
    assert_eq!(cuenta(&t, "entrega"), 0);
}

fn validar(t: &ContextoPruebas, id: i64) -> ResultadoSpd<PreparacionDto> {
    ciclo::validar_preparacion(t, id as f64, None)
}

#[test]
fn justificante_con_los_datos_de_quien_recoge_sin_marca_del_programa() {
    let t = montar_f();
    let v = validada(&t);
    assert_eq!(
        ko(entrega::vista_justificante_entrega(&t, v.id as f64)).codigo,
        "ESTADO"
    );
    let mut e = base();
    e.firma_png = Some(FIRMA.into());
    ok(entregar(&t, v.id, &e));
    let j = ok(entrega::vista_justificante_entrega(&t, v.id as f64));
    assert!(j.imprimible);
    assert!(j.html.contains("Ana López Pérez"));
    assert!(j.html.contains("El propio paciente"));
    assert!(j.html.contains("******78Z (DNI)"));
    assert!(
        !j.html.contains("12345678Z"),
        "el documento completo no se imprime"
    );
    assert!(j.html.contains(
        "<img alt=\"Firma de quien recoge\" src=\"data:image/png;base64,iVBORw0KGgoAAAAA\">"
    ));
    assert!(j.html.contains("Farmacia de Prueba"));
    // Regla 6: sin la marca del programa ni citas legales ni avisos de borrador.
    for prohibido in ["SPD", "borrador", "BORRADOR", "artículo", "Ley ", "RGPD"] {
        assert!(!j.html.contains(prohibido), "{prohibido}");
    }
    // Sin firma en pantalla queda el hueco para firmar en papel.
    let t = montar_f();
    let v = validada(&t);
    ok(entregar(&t, v.id, &base()));
    let j = ok(entrega::vista_justificante_entrega(&t, v.id as f64));
    assert!(j.html.contains("<div class=\"firma\"></div>"));
}
