//! Quién recoge el SPD: nombre, documento, autorización (datos inventados).

use crate::documento_identidad::TipoDocumento;
use crate::recogida::*;

fn base<'a>() -> DatosRecogida<'a> {
    DatosRecogida {
        nombre: "Ana López Pérez",
        documento: Some("12345678Z"),
        documento_extranjero: false,
        relacion: RelacionRecoge::Paciente,
        contacto_autorizado: false,
        documento_en_ficha: None,
        confirmar_no_autorizado: false,
    }
}

const ESTRICTA: PoliticaRecogida = PoliticaRecogida {
    documento_opcional_si_paciente: false,
    admite_documento_extranjero: false,
};
const FLEXIBLE: PoliticaRecogida = PoliticaRecogida {
    documento_opcional_si_paciente: true,
    admite_documento_extranjero: true,
};

fn codigo(r: Result<RecogidaValida, ProblemaRecogida>) -> &'static str {
    match r {
        Ok(_) => "OK",
        Err(p) => p.codigo,
    }
}

#[test]
fn la_politica_por_defecto_es_la_estricta() {
    assert_eq!(PoliticaRecogida::default(), ESTRICTA);
}

#[test]
fn el_paciente_con_su_dni_recoge_y_se_guarda_normalizado() {
    let mut d = base();
    d.documento = Some("12.345.678-z");
    let r = comprobar_recogida(&d, ESTRICTA).unwrap();
    assert_eq!(r.nombre, "Ana López Pérez");
    assert_eq!(r.documento.as_deref(), Some("12345678Z"));
    assert_eq!(r.tipo_documento, Some(TipoDocumento::Dni));
    assert_eq!(r.relacion, RelacionRecoge::Paciente);
    assert!(!r.no_autorizado);
}

#[test]
fn sin_nombre_no() {
    let mut d = base();
    d.nombre = "   ";
    assert_eq!(
        codigo(comprobar_recogida(&d, FLEXIBLE)),
        "RECOGE_SIN_NOMBRE"
    );
}

#[test]
fn el_documento_es_obligatorio_salvo_paciente_y_farmacia_que_lo_permite() {
    let mut d = base();
    d.documento = None;
    assert_eq!(
        codigo(comprobar_recogida(&d, ESTRICTA)),
        "RECOGE_SIN_DOCUMENTO"
    );
    d.documento = Some("  ");
    assert_eq!(
        codigo(comprobar_recogida(&d, ESTRICTA)),
        "RECOGE_SIN_DOCUMENTO"
    );
    // La farmacia lo permite y recoge el propio paciente: vale, sin documento.
    let r = comprobar_recogida(&d, FLEXIBLE).unwrap();
    assert_eq!(r.documento, None);
    assert_eq!(r.tipo_documento, None);
    // Sólo el paciente: un familiar sigue necesitándolo aunque la farmacia lo permita para el paciente.
    d.relacion = RelacionRecoge::Familiar;
    d.contacto_autorizado = true;
    assert_eq!(
        codigo(comprobar_recogida(&d, FLEXIBLE)),
        "RECOGE_SIN_DOCUMENTO"
    );
}

#[test]
fn letra_incorrecta_y_formato_incorrecto_se_rechazan() {
    let mut d = base();
    d.documento = Some("12345678A");
    let e = comprobar_recogida(&d, FLEXIBLE).unwrap_err();
    assert_eq!(e.codigo, "DOCUMENTO_LETRA_INCORRECTA");
    assert!(e.texto.contains("DNI"), "{}", e.texto);
    // No dice cuál sería la letra buena.
    assert!(!e.texto.contains('Z'), "{}", e.texto);
    d.documento = Some("X1234567A");
    assert!(comprobar_recogida(&d, FLEXIBLE)
        .unwrap_err()
        .texto
        .contains("NIE"));
    d.documento = Some("AB123456");
    let e = comprobar_recogida(&d, ESTRICTA).unwrap_err();
    assert_eq!(e.codigo, "DOCUMENTO_FORMATO_INCORRECTO");
    assert!(!e.texto.contains("extranjero"));
    // Si la farmacia admite documentos extranjeros, se le dice cómo.
    assert!(comprobar_recogida(&d, FLEXIBLE)
        .unwrap_err()
        .texto
        .contains("extranjero"));
}

#[test]
fn documento_extranjero_solo_si_la_farmacia_lo_admite_y_sin_validar() {
    let mut d = base();
    d.documento = Some("ab 123 456");
    d.documento_extranjero = true;
    assert_eq!(
        codigo(comprobar_recogida(&d, ESTRICTA)),
        "DOCUMENTO_EXTRANJERO_NO_ADMITIDO"
    );
    let r = comprobar_recogida(&d, FLEXIBLE).unwrap();
    assert_eq!(r.documento.as_deref(), Some("AB123456"));
    assert_eq!(r.tipo_documento, Some(TipoDocumento::Extranjero));
}

#[test]
fn documento_distinto_del_de_la_ficha_bloquea() {
    let mut d = base();
    d.documento_en_ficha = Some("87654321X");
    assert_eq!(
        codigo(comprobar_recogida(&d, ESTRICTA)),
        "DOCUMENTO_NO_COINCIDE"
    );
    // Escrito de otra forma, pero el mismo: vale.
    d.documento_en_ficha = Some("12.345.678-Z");
    assert_eq!(codigo(comprobar_recogida(&d, ESTRICTA)), "OK");
    // Ficha sin documento: no hay con qué comparar.
    d.documento_en_ficha = Some("  ");
    assert_eq!(codigo(comprobar_recogida(&d, ESTRICTA)), "OK");
    // También para un contacto, y lo dice.
    let mut c = base();
    c.relacion = RelacionRecoge::Familiar;
    c.contacto_autorizado = true;
    c.documento_en_ficha = Some("87654321X");
    let e = comprobar_recogida(&c, ESTRICTA).unwrap_err();
    assert_eq!(e.codigo, "DOCUMENTO_NO_COINCIDE");
    assert!(e.texto.contains("contacto"), "{}", e.texto);
}

#[test]
fn quien_no_es_paciente_ni_autorizado_necesita_confirmacion() {
    let mut d = base();
    d.nombre = "Persona Inventada";
    d.relacion = RelacionRecoge::Otra;
    let e = comprobar_recogida(&d, ESTRICTA).unwrap_err();
    assert_eq!(e.codigo, "RECOGE_NO_AUTORIZADO");
    assert!(e.texto.contains("Persona Inventada"));
    d.confirmar_no_autorizado = true;
    let r = comprobar_recogida(&d, ESTRICTA).unwrap();
    assert!(r.no_autorizado);
    // Un autorizado no lo necesita y no queda marcado.
    d.confirmar_no_autorizado = false;
    d.contacto_autorizado = true;
    let r = comprobar_recogida(&d, ESTRICTA).unwrap();
    assert!(!r.no_autorizado);
    // La residencia, sin ser contacto autorizado, también lo necesita.
    d.contacto_autorizado = false;
    d.relacion = RelacionRecoge::Residencia;
    assert_eq!(
        codigo(comprobar_recogida(&d, ESTRICTA)),
        "RECOGE_NO_AUTORIZADO"
    );
}

#[test]
fn relacion_propuesta_segun_el_tipo_de_contacto() {
    assert_eq!(relacion_de_contacto("familiar"), RelacionRecoge::Familiar);
    assert_eq!(relacion_de_contacto("cuidador"), RelacionRecoge::Cuidador);
    assert_eq!(relacion_de_contacto("centro"), RelacionRecoge::Residencia);
    assert_eq!(
        relacion_de_contacto("representante_legal"),
        RelacionRecoge::Otra
    );
    assert_eq!(
        relacion_de_contacto("medico_cabecera"),
        RelacionRecoge::Otra
    );
    for r in RELACIONES {
        assert!(!r.etiqueta().is_empty());
        let j = serde_json::to_value(r).unwrap();
        assert_eq!(j, r.como_str());
    }
}

#[test]
fn documento_enmascarado_solo_deja_ver_el_final() {
    assert_eq!(documento_enmascarado("12345678Z"), "******78Z");
    assert_eq!(documento_enmascarado("x1234567l"), "******67L");
    assert_eq!(documento_enmascarado("AB"), "***");
}
