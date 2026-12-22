//! Agenda: a quién le toca blíster y desde cuándo.

use crate::agenda::*;

const HOY: &str = "2026-12-22";

fn plan(fin: Option<&str>) -> PlanAgenda {
    planificar(HOY, fin).unwrap()
}

#[test]
fn el_siguiente_blister_empieza_el_dia_despues_del_ultimo_sin_hueco_ni_solape() {
    let p = plan(Some("2026-12-27"));
    assert_eq!(p.desde_sugerido.as_deref(), Some("2026-12-28"));
    assert_eq!(p.dias, Some(6));
    assert_eq!(p.situacion, SituacionAgenda::Pronto);
    // Cambio de año.
    assert_eq!(
        plan(Some("2026-12-31")).desde_sugerido.as_deref(),
        Some("2027-01-01")
    );
}

#[test]
fn si_ya_se_acabo_propone_hoy_nunca_un_dia_pasado() {
    for fin in ["2026-12-21", "2026-12-10", "2025-01-01"] {
        let p = plan(Some(fin));
        assert_eq!(p.situacion, SituacionAgenda::Acabado, "{fin}");
        assert_eq!(p.desde_sugerido.as_deref(), Some(HOY), "{fin}");
    }
    assert_eq!(plan(Some("2026-12-21")).dias, Some(0));
    assert_eq!(plan(Some("2026-12-10")).dias, Some(-11));
}

#[test]
fn si_se_acaba_hoy_aun_tiene_blister_pero_le_toca_manana() {
    let p = plan(Some(HOY));
    assert_eq!(p.situacion, SituacionAgenda::Pronto);
    assert_eq!(p.dias, Some(1));
    assert_eq!(p.desde_sugerido.as_deref(), Some("2026-12-23"));
}

#[test]
fn el_limite_de_pronto_es_una_semana() {
    assert_eq!(
        plan(Some("2026-12-28")).situacion,
        SituacionAgenda::Pronto,
        "7 días"
    );
    assert_eq!(
        plan(Some("2026-12-29")).situacion,
        SituacionAgenda::MasAdelante,
        "8 días"
    );
}

#[test]
fn quien_nunca_ha_tenido_blister_sale_como_primero_y_sin_fecha_inventada() {
    let p = plan(None);
    assert_eq!(p.situacion, SituacionAgenda::Primero);
    assert_eq!(p.desde_sugerido, None);
    assert_eq!(p.dias, None);
}

#[test]
fn una_fecha_que_no_se_entiende_es_un_error_no_un_paciente_cubierto() {
    assert!(planificar(HOY, Some("null")).is_err());
    assert!(planificar(HOY, Some("2026-02-30")).is_err());
    assert!(planificar("", Some("2026-12-27")).is_err());
}

#[test]
fn orden_primero_quien_no_tiene_y_despues_a_quien_se_le_acaba_antes() {
    let mut l = [
        plan(Some("2027-02-01")),
        plan(None),
        plan(Some("2026-12-27")),
        plan(Some("2026-12-20")),
        plan(Some("2026-12-23")),
        plan(Some("2026-12-01")),
    ];
    l.sort_by_key(clave_orden);
    let fines: Vec<Option<&str>> = l.iter().map(|p| p.ultimo_fin.as_deref()).collect();
    assert_eq!(
        fines,
        [
            Some("2026-12-01"),
            Some("2026-12-20"),
            Some("2026-12-23"),
            Some("2026-12-27"),
            None,
            Some("2027-02-01")
        ]
    );
}
