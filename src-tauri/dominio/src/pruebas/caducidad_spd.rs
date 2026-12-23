//! Traducción de `tests/caducidad-spd.test.ts`.

use crate::caducidad_spd::*;

fn base(dias_validez: f64) -> EntradaCaducidad {
    EntradaCaducidad {
        fecha_preparacion: "2026-11-02".into(),
        caducidades_lotes: vec!["2028-05-31".into()],
        validez_extendida_permitida: false,
        dias_validez,
        justificacion: None,
    }
}

#[test]
fn estandar_14_dias_naturales_contando_el_de_la_preparacion() {
    let r = calcular_caducidad_spd(&base(14.0));
    assert!(r.ok);
    assert_eq!(r.caducidad_spd.as_deref(), Some("2026-11-15"));
    assert_eq!(r.limitada_por, Some(LimitadaPor::Validez));
    assert!(!r.fuera_de_estandar);
}

#[test]
fn el_lote_que_antes_caduca_limita_al_spd() {
    let r = calcular_caducidad_spd(&EntradaCaducidad {
        caducidades_lotes: vec!["2028-05-31".into(), "2026-11-10".into()],
        ..base(14.0)
    });
    assert_eq!(r.caducidad_spd.as_deref(), Some("2026-11-10"));
    assert_eq!(r.limitada_por, Some(LimitadaPor::Lote));
}

#[test]
fn mas_de_14_dias_no_se_permite_si_el_ajuste_esta_apagado() {
    let r = calcular_caducidad_spd(&EntradaCaducidad {
        justificacion: Some("Paciente rural, recogida mensual".into()),
        ..base(30.0)
    });
    assert!(!r.ok);
    assert!(r.errores.join(" ").contains("no activada"));
}

#[test]
fn mas_de_14_dias_activado_exige_justificacion() {
    let r = calcular_caducidad_spd(&EntradaCaducidad {
        validez_extendida_permitida: true,
        justificacion: Some("corta".into()),
        ..base(30.0)
    });
    assert!(!r.ok);
    assert!(r.errores.join(" ").contains("justificación"));
}

#[test]
fn un_mes_con_ajuste_y_justificacion_vale_queda_marcado_como_desviacion() {
    let r = calcular_caducidad_spd(&EntradaCaducidad {
        validez_extendida_permitida: true,
        justificacion: Some("Paciente rural, recogida mensual".into()),
        ..base(30.0)
    });
    assert!(r.ok);
    assert_eq!(r.caducidad_spd.as_deref(), Some("2026-12-01"));
    assert!(r.fuera_de_estandar);
    assert!(r.avisos.join(" ").contains("desviación"));
}

#[test]
fn el_tope_absoluto_es_30_dias() {
    let r = calcular_caducidad_spd(&EntradaCaducidad {
        validez_extendida_permitida: true,
        justificacion: Some("x".repeat(20)),
        ..base(31.0)
    });
    assert!(!r.ok);
}

#[test]
fn lote_caducado_antes_de_preparar_fechas_y_dias_invalidos() {
    assert!(
        !calcular_caducidad_spd(&EntradaCaducidad {
            caducidades_lotes: vec!["2026-10-01".into()],
            ..base(14.0)
        })
        .ok
    );
    assert!(
        !calcular_caducidad_spd(&EntradaCaducidad {
            fecha_preparacion: "2026-13-40".into(),
            ..base(14.0)
        })
        .ok
    );
    assert!(!calcular_caducidad_spd(&base(0.0)).ok);
    assert!(
        !calcular_caducidad_spd(&EntradaCaducidad {
            caducidades_lotes: vec![],
            ..base(14.0)
        })
        .ok
    );
}

#[test]
fn cruce_de_ano_y_bisiesto() {
    let r = calcular_caducidad_spd(&EntradaCaducidad {
        fecha_preparacion: "2027-12-25".into(),
        ..base(14.0)
    });
    assert_eq!(r.caducidad_spd.as_deref(), Some("2028-01-07"));
    let r = calcular_caducidad_spd(&EntradaCaducidad {
        fecha_preparacion: "2028-02-20".into(),
        ..base(14.0)
    });
    assert_eq!(r.caducidad_spd.as_deref(), Some("2028-03-04"));
}

#[test]
fn el_periodo_debe_caber_en_la_caducidad() {
    assert!(periodo_cabe("2026-11-16", "2026-11-16"));
    // criterio estricto: preparado el 2-nov con validez 14, el 16-nov (15.º día) ya NO cabe
    let cad = calcular_caducidad_spd(&base(14.0)).caducidad_spd.unwrap();
    assert!(!periodo_cabe("2026-11-16", &cad));
    assert!(!periodo_cabe("2026-11-17", "2026-11-16"));
}

#[test]
fn solo_un_farmaceutico_o_el_titular_valida() {
    assert!(puede_validar(Rol::Farmaceutico));
    assert!(puede_validar(Rol::Titular));
    assert!(!puede_validar(Rol::Tecnico));
    assert!(!puede_validar(Rol::Administrativo));
}

#[test]
fn el_primer_dia_en_que_cabe_el_periodo_cabe_y_el_anterior_no() {
    for (fin, dias) in [
        ("2027-01-10", 14.0),
        ("2027-03-01", 7.0),
        ("2026-12-31", 30.0),
    ] {
        let d = primer_dia_preparacion(fin, dias).unwrap();
        let con = |prep: &str| {
            let mut e = base(dias);
            e.fecha_preparacion = prep.to_string();
            e.caducidades_lotes = vec!["2030-01-31".into()];
            if dias > 14.0 {
                e.validez_extendida_permitida = true;
                e.justificacion = Some("Estabilidad comprobada (prueba)".into());
            }
            calcular_caducidad_spd(&e).caducidad_spd.unwrap()
        };
        assert!(periodo_cabe(fin, &con(&d)), "{fin} {dias}: {d}");
        let antes = chrono::NaiveDate::parse_from_str(&d, "%Y-%m-%d")
            .unwrap()
            .pred_opt()
            .unwrap();
        assert!(
            !periodo_cabe(fin, &con(&antes.format("%Y-%m-%d").to_string())),
            "{fin} {dias}"
        );
    }
    assert_eq!(
        primer_dia_preparacion("2027-01-10", 14.0).as_deref(),
        Some("2026-12-28")
    );
}

#[test]
fn sin_fecha_o_validez_que_se_entiendan_no_se_propone_dia() {
    for (f, v) in [
        ("ayer", 14.0),
        ("2026-02-30", 14.0),
        ("2027-01-10", 0.0),
        ("2027-01-10", f64::NAN),
        ("2027-01-10", 2.5),
    ] {
        assert_eq!(primer_dia_preparacion(f, v), None, "{f} {v}");
    }
}
