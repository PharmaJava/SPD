//! Traducción de `tests/clave-recuperacion.test.ts`.
use crate::clave_recuperacion::*;

fn clave() -> Vec<u8> {
    (0..32u32).map(|i| ((i * 37 + 11) & 255) as u8).collect()
}

#[test]
fn base32_vector_rfc_4648_foobar() {
    assert_eq!(a_base32(b"foobar"), "MZXW6YTBOI");
    assert_eq!(de_base32("MZXW6YTBOI").unwrap(), b"foobar");
}

#[test]
fn ida_y_vuelta_de_la_clave_de_recuperacion_con_espacios_y_minusculas() {
    let t = texto_recuperacion(&clave()).unwrap();
    let re = regex::Regex::new(r"^([A-Z2-7]{4}-){13}[A-Z2-7]{2}$").unwrap();
    assert!(re.is_match(&t), "{t}");
    assert_eq!(
        clave_desde_texto(&t.to_lowercase().replace('-', " ")).unwrap(),
        clave()
    );
}

#[test]
fn una_errata_se_detecta() {
    let t = texto_recuperacion(&clave()).unwrap();
    let primera = if t.starts_with('A') { 'B' } else { 'A' };
    let mala = format!("{primera}{}", &t[1..]);
    assert!(clave_desde_texto(&mala).unwrap_err().contains("errata"));
}

#[test]
fn longitud_y_caracter_invalidos() {
    assert!(clave_desde_texto("AAAA").unwrap_err().contains("longitud"));
    assert!(texto_recuperacion(&[0u8; 16])
        .unwrap_err()
        .contains("32 bytes"));
    assert!(de_base32("1!").unwrap_err().contains("no válido"));
}

#[test]
fn uri_de_autenticador_lleva_el_secreto_y_escapa_el_nombre() {
    let u = uri_autenticador(&clave(), "Farmacia López & Hnos");
    assert!(u.starts_with("otpauth://totp/SPD%20Farmacia%20L%C3%B3pez%20%26%20Hnos?"));
    assert!(u.contains(&format!("secret={}", a_base32(&clave()))));
}

// ── Comprobaciones añadidas del port (no están en el TS) ──

#[test]
fn separadores_tipograficos_e_invisibles_se_ignoran() {
    let t = texto_recuperacion(&clave()).unwrap();
    let raro = t.replace('-', "\u{2013}\u{200B}\u{00A0}");
    assert_eq!(clave_desde_texto(&raro).unwrap(), clave());
}

#[test]
fn uri_sin_farmacia_recorta_el_espacio() {
    assert!(uri_autenticador(&clave(), "").starts_with("otpauth://totp/SPD?secret="));
}
