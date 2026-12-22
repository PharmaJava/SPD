//! Volver al servicio y revisión del tratamiento hecha (datos inventados).

use crate::caducidad_spd::Rol;
use crate::situacion_paciente::*;

const HOY: &str = "2026-11-02";

fn cod(r: Result<(), ProblemaSituacion>) -> &'static str {
    match r {
        Ok(()) => "OK",
        Err(p) => p.codigo,
    }
}

#[test]
fn de_pausado_y_de_baja_se_vuelve_y_de_activo_no_hay_nada_que_hacer() {
    assert_eq!(cod(comprobar_reactivacion("pausado", false)), "OK");
    assert_eq!(cod(comprobar_reactivacion("baja", false)), "OK");
    assert_eq!(cod(comprobar_reactivacion("activo", true)), "ESTADO");
    assert_eq!(cod(comprobar_reactivacion("otra cosa", true)), "ESTADO");
}

#[test]
fn un_fallecido_solo_vuelve_confirmando_que_fue_un_error() {
    assert_eq!(
        cod(comprobar_reactivacion("fallecido", false)),
        "FALLECIDO_SIN_CONFIRMAR"
    );
    assert_eq!(cod(comprobar_reactivacion("fallecido", true)), "OK");
}

#[test]
fn de_fallecido_no_se_pasa_a_baja_para_saltarse_la_confirmacion() {
    assert_eq!(cod(comprobar_salida("fallecido", "baja")), "ESTADO");
    assert_eq!(cod(comprobar_salida("fallecido", "pausado")), "ESTADO");
    assert_eq!(cod(comprobar_salida("pausado", "fallecido")), "OK");
    assert_eq!(cod(comprobar_salida("activo", "baja")), "OK");
    assert_eq!(cod(comprobar_salida("baja", "baja")), "VALIDACION");
}

#[test]
fn sumar_meses_cae_en_el_ultimo_dia_si_el_mes_es_mas_corto() {
    assert_eq!(sumar_meses("2026-08-31", 6).as_deref(), Some("2027-02-28"));
    assert_eq!(sumar_meses("2027-08-31", 6).as_deref(), Some("2028-02-29"));
    assert_eq!(sumar_meses("2026-11-02", 2).as_deref(), Some("2027-01-02"));
    assert_eq!(sumar_meses("2026-01-15", -1).as_deref(), Some("2025-12-15"));
    assert_eq!(sumar_meses("2026-02-30", 1), None);
    assert_eq!(sumar_meses("hoy", 1), None);
}

#[test]
fn se_propone_a_seis_meses() {
    assert_eq!(
        proponer_proxima_revision(HOY).as_deref(),
        Some("2027-05-02")
    );
}

#[test]
fn la_revision_la_hace_un_farmaceutico_o_el_titular() {
    let r = |rol| cod(comprobar_revision(rol, "activo", HOY, "2027-05-02"));
    assert_eq!(r(Rol::Farmaceutico), "OK");
    assert_eq!(r(Rol::Titular), "OK");
    assert_eq!(r(Rol::Tecnico), "PERMISO");
    assert_eq!(r(Rol::Administrativo), "PERMISO");
}

#[test]
fn la_proxima_revision_es_futura_y_verosimil() {
    let r = |f| {
        cod(comprobar_revision(
            Rol::Farmaceutico,
            "activo",
            HOY,
            f,
        ))
    };
    assert_eq!(r("2026-11-03"), "OK");
    assert_eq!(r("2026-11-02"), "VALIDACION", "hoy no es «la próxima»");
    assert_eq!(r("2026-10-01"), "VALIDACION");
    assert_eq!(r("2028-11-02"), "OK", "justo en el tope");
    assert_eq!(r("2028-11-03"), "VALIDACION");
    assert_eq!(r("2072-05-02"), "VALIDACION", "un dedazo en el año");
    assert_eq!(r("2027-02-30"), "VALIDACION");
    assert_eq!(r("mañana"), "VALIDACION");
    assert_eq!(r(""), "VALIDACION");
}

#[test]
fn se_revisa_a_quien_sigue_o_esta_en_pausa_no_a_quien_ya_no_esta() {
    let r = |e| {
        cod(comprobar_revision(
            Rol::Farmaceutico,
            e,
            HOY,
            "2027-05-02",
        ))
    };
    assert_eq!(r("pausado"), "OK");
    assert_eq!(r("baja"), "ESTADO");
    assert_eq!(r("fallecido"), "ESTADO");
}
