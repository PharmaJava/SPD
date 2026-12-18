//! DNI/NIE: forma y letra de control (números inventados).

use crate::documento_identidad::*;

fn valido(s: &str) -> (TipoDocumento, String) {
    match comprobar_dni_nie(s) {
        ComprobacionDocumento::Valido { tipo, normalizado } => (tipo, normalizado),
        otro => panic!("{s}: se esperaba válido y sale {otro:?}"),
    }
}

#[test]
fn letras_de_control_de_la_tabla_publica() {
    assert_eq!(LETRAS_CONTROL.len(), 23);
    assert_eq!(letra_control(0), 'T');
    assert_eq!(letra_control(1), 'R');
    assert_eq!(letra_control(10), 'X');
    assert_eq!(letra_control(14), 'Z');
    assert_eq!(letra_control(19), 'L');
    assert_eq!(letra_control(22), 'E');
    assert_eq!(letra_control(23), 'T');
    assert_eq!(letra_control(12_345_678), 'Z');
}

#[test]
fn dni_valido_normalizado_con_ocho_cifras() {
    assert_eq!(
        valido("12345678Z"),
        (TipoDocumento::Dni, "12345678Z".into())
    );
    assert_eq!(
        valido(" 12.345.678-z "),
        (TipoDocumento::Dni, "12345678Z".into())
    );
    assert_eq!(
        valido("87654321X"),
        (TipoDocumento::Dni, "87654321X".into())
    );
    // Sin el cero de delante (como se escribe a veces): se completa.
    assert_eq!(valido("1234567L"), (TipoDocumento::Dni, "01234567L".into()));
    assert_eq!(valido("0T"), (TipoDocumento::Dni, "00000000T".into()));
}

#[test]
fn nie_valido_con_su_prefijo() {
    assert_eq!(
        valido("X1234567L"),
        (TipoDocumento::Nie, "X1234567L".into())
    );
    assert_eq!(
        valido("y-1234567-x"),
        (TipoDocumento::Nie, "Y1234567X".into())
    );
    assert_eq!(
        valido("Z1234567R"),
        (TipoDocumento::Nie, "Z1234567R".into())
    );
}

#[test]
fn letra_que_no_cuadra_se_rechaza_sin_decir_la_buena() {
    assert_eq!(
        comprobar_dni_nie("12345678A"),
        ComprobacionDocumento::LetraIncorrecta {
            tipo: TipoDocumento::Dni
        }
    );
    // Una cifra cambiada con la letra del original: también.
    assert_eq!(
        comprobar_dni_nie("12345679Z"),
        ComprobacionDocumento::LetraIncorrecta {
            tipo: TipoDocumento::Dni
        }
    );
    // El prefijo del NIE cuenta: X y Y con el mismo número no tienen la misma letra.
    assert_eq!(
        comprobar_dni_nie("Y1234567L"),
        ComprobacionDocumento::LetraIncorrecta {
            tipo: TipoDocumento::Nie
        }
    );
}

#[test]
fn formas_que_no_son_dni_ni_nie() {
    for s in [
        "123456789Z", // 9 cifras
        "12345678",   // sin letra
        "Z",          // sólo letra
        "X123456L",   // NIE con 6 cifras
        "X12345678L", // NIE con 8 cifras
        "AB1234567",  // pasaporte
        "1234567ZZ",  // dos letras
        "12345678Ñ",  // no ASCII
        "K1234567S",  // DNI especial: «otro documento»
        "12345678-",  // la letra es un signo (se quita y queda sin letra)
    ] {
        assert_eq!(
            comprobar_dni_nie(s),
            ComprobacionDocumento::FormatoIncorrecto,
            "{s}"
        );
    }
    assert_eq!(comprobar_dni_nie("   "), ComprobacionDocumento::Vacio);
    assert_eq!(comprobar_dni_nie(""), ComprobacionDocumento::Vacio);
}

#[test]
fn mismo_documento_aunque_se_escriba_distinto() {
    assert!(mismo_documento("12345678Z", "12.345.678-z"));
    assert!(mismo_documento("1234567L", "01234567L"));
    assert!(mismo_documento("x1234567l", "X1234567L"));
    assert!(!mismo_documento("12345678Z", "87654321X"));
    assert!(!mismo_documento("", ""));
    // Un documento extranjero se compara tal cual (normalizado).
    assert!(mismo_documento("ab 12345", "AB12345"));
}

#[test]
fn tipo_como_texto() {
    assert_eq!(TipoDocumento::Dni.como_str(), "dni");
    assert_eq!(TipoDocumento::Nie.como_str(), "nie");
    assert_eq!(TipoDocumento::Extranjero.como_str(), "extranjero");
}
