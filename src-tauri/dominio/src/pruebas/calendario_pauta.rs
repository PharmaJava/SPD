//! Traducción de `tests/calendario-pauta.test.ts`.

use crate::calendario_pauta::{
    avisos_pauta, dia_toca, pauta_vigente_en, tomas_del_periodo, unidades_totales, validar_pauta,
    MAX_UNIDADES_POR_TOMA,
};
use crate::tipos::{DosisMomento, PatronPauta, Pauta, TomaDia};

fn base() -> Pauta {
    Pauta {
        vigente_desde: "2026-01-01".into(),
        vigente_hasta: None,
        patron: PatronPauta::Diario,
        dias_semana: None,
        cada_n_dias: None,
        ciclo_on: None,
        ciclo_off: None,
        fecha_ancla: None,
        dosis: vec![dm(1, 1.0)],
    }
}
fn dm(momento_id: i64, unidades: f64) -> DosisMomento {
    DosisMomento {
        momento_id,
        unidades,
    }
}
fn s(x: &str) -> Option<String> {
    Some(x.to_string())
}
fn dias(p: &Pauta, d: &str, h: &str) -> Vec<String> {
    tomas_del_periodo(p, d, h)
        .unwrap()
        .into_iter()
        .map(|t| t.fecha)
        .collect()
}
fn dias_r(p: &Pauta, d: &str, h: &str) -> Result<Vec<String>, String> {
    tomas_del_periodo(p, d, h).map(|v| v.into_iter().map(|t| t.fecha).collect())
}
fn semana(ds: &[f64]) -> Pauta {
    Pauta {
        patron: PatronPauta::DiasSemana,
        dias_semana: Some(ds.to_vec()),
        ..base()
    }
}
fn cada(n: Option<f64>, ancla: Option<&str>) -> Pauta {
    Pauta {
        patron: PatronPauta::CadaNDias,
        cada_n_dias: n,
        fecha_ancla: ancla.map(String::from),
        ..base()
    }
}
fn ciclo(on: Option<f64>, off: Option<f64>, ancla: Option<&str>) -> Pauta {
    Pauta {
        patron: PatronPauta::Ciclo,
        ciclo_on: on,
        ciclo_off: off,
        fecha_ancla: ancla.map(String::from),
        ..base()
    }
}
fn v(xs: &[&str]) -> Vec<String> {
    xs.iter().map(|x| x.to_string()).collect()
}

// ---- diario / vigencia
#[test]
fn diario_toca_todos_los_dias_vigentes() {
    let p = base();
    assert!(dia_toca(&p, "2026-01-01").unwrap());
    assert!(dia_toca(&p, "2026-06-15").unwrap());
}
#[test]
fn antes_de_vigente_desde_no_toca() {
    assert!(!dia_toca(&base(), "2025-12-31").unwrap());
}
#[test]
fn vigente_hasta_es_inclusive() {
    let p = Pauta {
        vigente_hasta: s("2026-03-10"),
        ..base()
    };
    assert!(dia_toca(&p, "2026-03-10").unwrap());
    assert!(!dia_toca(&p, "2026-03-11").unwrap());
}
#[test]
fn vigente_hasta_null_indefinida() {
    assert!(dia_toca(
        &Pauta {
            vigente_hasta: None,
            ..base()
        },
        "2040-01-01"
    )
    .unwrap());
}
#[test]
fn fecha_invalida_lanza() {
    assert!(dia_toca(&base(), "2026-02-30").is_err());
    assert!(dia_toca(&base(), "26-1-1").is_err());
}

// ---- dias_semana
#[test]
fn lunes_1_y_domingo_7() {
    let lun = semana(&[1.0]);
    assert!(dia_toca(&lun, "2026-01-05").unwrap());
    assert!(!dia_toca(&lun, "2026-01-11").unwrap());
    let dom = semana(&[7.0]);
    assert!(dia_toca(&dom, "2026-01-11").unwrap());
    assert!(!dia_toca(&dom, "2026-01-05").unwrap());
}
#[test]
fn dias_semana_varios_dias() {
    let p = semana(&[1.0, 3.0, 5.0]);
    assert_eq!(
        dias(&p, "2026-01-05", "2026-01-11"),
        v(&["2026-01-05", "2026-01-07", "2026-01-09"])
    );
}
#[test]
fn dias_semana_vacio_lanza_y_valida() {
    let p = semana(&[]);
    assert!(dia_toca(&p, "2026-01-05").is_err());
    assert!(!validar_pauta(&p).is_empty());
}
#[test]
fn dias_semana_con_0_u_8_es_invalido() {
    assert!(!validar_pauta(&semana(&[0.0])).is_empty());
    assert!(!validar_pauta(&semana(&[8.0])).is_empty());
}

// ---- cada_n_dias
#[test]
fn cada_3_dias_el_dia_ancla_toca() {
    let p = cada(Some(3.0), Some("2026-01-10"));
    assert!(dia_toca(&p, "2026-01-10").unwrap());
    assert!(!dia_toca(&p, "2026-01-11").unwrap());
    assert!(dia_toca(&p, "2026-01-13").unwrap());
}
#[test]
fn cada_3_dias_con_ancla_en_el_pasado() {
    let p = cada(Some(3.0), Some("2025-12-30"));
    assert_eq!(
        dias(&p, "2026-01-01", "2026-01-10"),
        v(&["2026-01-02", "2026-01-05", "2026-01-08"])
    );
}
#[test]
fn cada_3_dias_con_ancla_en_el_futuro_se_extiende_hacia_atras() {
    let p = cada(Some(3.0), Some("2026-01-10"));
    assert_eq!(
        dias(&p, "2026-01-01", "2026-01-10"),
        v(&["2026-01-01", "2026-01-04", "2026-01-07", "2026-01-10"])
    );
}
#[test]
fn cada_n_dias_y_ciclo_sin_ancla_no_son_validos() {
    let c = Pauta {
        vigente_desde: "2026-02-01".into(),
        ..cada(Some(2.0), None)
    };
    assert!(validar_pauta(&c).iter().any(|x| x.contains("fechaAncla")));
    let e = dias_r(&c, "2026-02-01", "2026-02-06").unwrap_err();
    assert!(e.contains("fechaAncla") || e.contains("no válida"));
    assert!(dia_toca(&c, "2026-02-01")
        .unwrap_err()
        .contains("fechaAncla"));
    let y = ciclo(Some(2.0), Some(1.0), None);
    assert!(validar_pauta(&y).iter().any(|x| x.contains("fechaAncla")));
    assert!(dia_toca(&y, "2026-01-01")
        .unwrap_err()
        .contains("fechaAncla"));
    assert_eq!(
        validar_pauta(&Pauta {
            fecha_ancla: s("2026-02-01"),
            ..c
        }),
        Vec::<String>::new()
    );
}
#[test]
fn cada_n_dias_0_o_sin_valor_es_invalido() {
    assert!(!validar_pauta(&cada(Some(0.0), None)).is_empty());
    assert!(!validar_pauta(&cada(None, None)).is_empty());
    assert!(dia_toca(&cada(None, None), "2026-01-01").is_err());
}
#[test]
fn cada_1_dia_equivale_a_diario() {
    assert_eq!(
        dias(
            &cada(Some(1.0), Some("2026-01-01")),
            "2026-01-01",
            "2026-01-05"
        )
        .len(),
        5
    );
}

// ---- ciclo
#[test]
fn ciclo_21_7_durante_60_dias() {
    let p = ciclo(Some(21.0), Some(7.0), Some("2026-01-01"));
    let t = dias(&p, "2026-01-01", "2026-03-01"); // 60 días
    assert_eq!(t.len(), 21 + 21 + 4); // 1-21 on, 22-28 off, 29-49 on, 50-56 off, 57-60 on
    assert!(dia_toca(&p, "2026-01-21").unwrap());
    assert!(!dia_toca(&p, "2026-01-22").unwrap());
    assert!(!dia_toca(&p, "2026-01-28").unwrap());
    assert!(dia_toca(&p, "2026-01-29").unwrap());
    assert!(dia_toca(&p, "2026-02-18").unwrap());
    assert!(!dia_toca(&p, "2026-02-19").unwrap());
}
#[test]
fn ciclo_con_ancla_distinta_de_vigente_desde() {
    let p = ciclo(Some(2.0), Some(1.0), Some("2026-01-03"));
    assert_eq!(
        dias(&p, "2026-01-01", "2026-01-08"),
        v(&[
            "2026-01-01",
            "2026-01-03",
            "2026-01-04",
            "2026-01-06",
            "2026-01-07"
        ])
    );
}
#[test]
fn ciclo_con_ciclo_off_0_es_diario_ciclo_on_0_invalido() {
    assert_eq!(
        dias(
            &ciclo(Some(3.0), Some(0.0), Some("2026-01-01")),
            "2026-01-01",
            "2026-01-09"
        )
        .len(),
        9
    );
    assert!(!validar_pauta(&ciclo(Some(0.0), Some(7.0), None)).is_empty());
    assert!(!validar_pauta(&ciclo(Some(3.0), None, None)).is_empty());
}

// ---- si_precisa
#[test]
fn si_precisa_nunca_toca() {
    let p = Pauta {
        patron: PatronPauta::SiPrecisa,
        ..base()
    };
    assert!(!dia_toca(&p, "2026-05-05").unwrap());
    assert_eq!(
        tomas_del_periodo(&p, "2026-05-01", "2026-05-10").unwrap(),
        Vec::<TomaDia>::new()
    );
    assert_eq!(validar_pauta(&p), Vec::<String>::new());
}

// ---- calendario: año, bisiesto, cambio de hora
#[test]
fn cruce_de_ano() {
    assert_eq!(
        dias(&base(), "2026-12-30", "2027-01-02"),
        v(&["2026-12-30", "2026-12-31", "2027-01-01", "2027-01-02"])
    );
}
#[test]
fn bisiesto_29_feb_2028_existe_2027_no() {
    let p = Pauta {
        vigente_desde: "2028-01-01".into(),
        ..base()
    };
    assert_eq!(
        dias(&p, "2028-02-28", "2028-03-01"),
        v(&["2028-02-28", "2028-02-29", "2028-03-01"])
    );
    assert!(dia_toca(&base(), "2027-02-29").is_err());
}
#[test]
fn cada_7_dias_a_traves_del_29_feb_2028() {
    let p = Pauta {
        vigente_desde: "2028-02-01".into(),
        ..cada(Some(7.0), Some("2028-02-01"))
    };
    assert_eq!(
        dias(&p, "2028-02-01", "2028-03-14"),
        v(&[
            "2028-02-01",
            "2028-02-08",
            "2028-02-15",
            "2028-02-22",
            "2028-02-29",
            "2028-03-07",
            "2028-03-14"
        ])
    );
}
#[test]
fn cambio_de_hora_no_altera_el_conteo() {
    let p = base();
    assert_eq!(dias(&p, "2026-03-28", "2026-03-30").len(), 3);
    assert_eq!(dias(&p, "2026-10-24", "2026-10-26").len(), 3);
    let c = Pauta {
        vigente_desde: "2026-03-27".into(),
        ..cada(Some(2.0), Some("2026-03-27"))
    };
    assert_eq!(
        dias(&c, "2026-03-27", "2026-04-02"),
        v(&["2026-03-27", "2026-03-29", "2026-03-31", "2026-04-02"])
    );
}
#[test]
fn semana_de_un_ano_a_otro_conserva_lunes_1() {
    let p = semana(&[1.0]); // 2026-12-28 es lunes
    assert_eq!(
        dias(&p, "2026-12-28", "2027-01-04"),
        v(&["2026-12-28", "2027-01-04"])
    );
}

// ---- tomasDelPeriodo
#[test]
fn tomas_ordenadas_por_fecha_y_momento_id() {
    let p = Pauta {
        dosis: vec![dm(3, 1.0), dm(1, 0.5)],
        ..base()
    };
    let t = |f: &str, m: i64, u: f64| TomaDia {
        fecha: f.into(),
        momento_id: m,
        unidades: u,
    };
    assert_eq!(
        tomas_del_periodo(&p, "2026-01-01", "2026-01-02").unwrap(),
        vec![
            t("2026-01-01", 1, 0.5),
            t("2026-01-01", 3, 1.0),
            t("2026-01-02", 1, 0.5),
            t("2026-01-02", 3, 1.0)
        ]
    );
}
#[test]
fn rango_invertido_lanza() {
    assert!(tomas_del_periodo(&base(), "2026-01-10", "2026-01-01")
        .unwrap_err()
        .contains("invertido"));
}
#[test]
fn rango_invertido_por_un_solo_dia_tambien_lanza() {
    assert!(tomas_del_periodo(&base(), "2026-01-10", "2026-01-09").is_err());
}
#[test]
fn un_solo_dia_es_valido() {
    assert_eq!(
        tomas_del_periodo(&base(), "2026-01-10", "2026-01-10")
            .unwrap()
            .len(),
        1
    );
}
#[test]
fn tope_de_366_dias() {
    assert_eq!(
        tomas_del_periodo(&base(), "2026-01-01", "2026-12-31")
            .unwrap()
            .len(),
        365
    );
    let p = Pauta {
        vigente_desde: "2028-01-01".into(),
        ..base()
    };
    assert_eq!(
        tomas_del_periodo(&p, "2028-01-01", "2028-12-31")
            .unwrap()
            .len(),
        366
    );
    assert!(tomas_del_periodo(&base(), "2026-01-01", "2027-01-02")
        .unwrap_err()
        .contains("366"));
}
#[test]
fn periodo_parcialmente_fuera_de_vigencia() {
    let p = Pauta {
        vigente_desde: "2026-01-03".into(),
        vigente_hasta: s("2026-01-05"),
        ..base()
    };
    assert_eq!(
        dias(&p, "2026-01-01", "2026-01-10"),
        v(&["2026-01-03", "2026-01-04", "2026-01-05"])
    );
}
#[test]
fn pauta_invalida_lanza_en_tomas_del_periodo() {
    let p = Pauta {
        dosis: vec![],
        ..base()
    };
    assert!(tomas_del_periodo(&p, "2026-01-01", "2026-01-02")
        .unwrap_err()
        .contains("no válida"));
}

// ---- validarPauta
#[test]
fn pauta_valida_sin_errores() {
    assert_eq!(validar_pauta(&base()), Vec::<String>::new());
}
#[test]
fn dosis_vacia() {
    assert!(validar_pauta(&Pauta {
        dosis: vec![],
        ..base()
    })
    .iter()
    .any(|x| x.contains("dosis")));
}
#[test]
fn unidades_0_y_negativas() {
    assert!(!validar_pauta(&Pauta {
        dosis: vec![dm(1, 0.0)],
        ..base()
    })
    .is_empty());
    assert!(!validar_pauta(&Pauta {
        dosis: vec![dm(1, -1.0)],
        ..base()
    })
    .is_empty());
}
#[test]
fn unidades_no_multiplo_de_0_25() {
    assert!(!validar_pauta(&Pauta {
        dosis: vec![dm(1, 0.3)],
        ..base()
    })
    .is_empty());
    assert_eq!(
        validar_pauta(&Pauta {
            dosis: vec![dm(1, 0.25), dm(2, 1.75)],
            ..base()
        }),
        Vec::<String>::new()
    );
}
#[test]
fn momento_id_repetido() {
    assert!(validar_pauta(&Pauta {
        dosis: vec![dm(1, 1.0), dm(1, 1.0)],
        ..base()
    })
    .iter()
    .any(|x| x.contains("repetido")));
}
#[test]
fn fechas_invalidas_y_vigente_hasta_anterior() {
    assert!(!validar_pauta(&Pauta {
        vigente_desde: "2026-13-01".into(),
        ..base()
    })
    .is_empty());
    assert!(!validar_pauta(&Pauta {
        vigente_hasta: s("mañana"),
        ..base()
    })
    .is_empty());
    assert!(!validar_pauta(&Pauta {
        fecha_ancla: s("2026-02-30"),
        ..base()
    })
    .is_empty());
    assert!(validar_pauta(&Pauta {
        vigente_desde: "2026-05-02".into(),
        vigente_hasta: s("2026-05-01"),
        ..base()
    })
    .iter()
    .any(|x| x.contains("anterior")));
    assert_eq!(
        validar_pauta(&Pauta {
            vigente_desde: "2026-05-01".into(),
            vigente_hasta: s("2026-05-01"),
            ..base()
        }),
        Vec::<String>::new()
    );
}

// ---- avisos
#[test]
fn aviso_semanal_con_un_solo_dia() {
    let a = avisos_pauta(&semana(&[3.0]), Some("metotrexato"));
    assert!(a.iter().any(|x| x.contains("SEMANAL")
        && x.contains("no se prepara a diario")
        && x.contains("metotrexato")));
}
#[test]
fn aviso_semanal_con_cada_7_dias_no_con_cada_6() {
    assert!(avisos_pauta(&cada(Some(7.0), None), None)
        .iter()
        .any(|x| x.contains("SEMANAL")));
    assert!(avisos_pauta(&cada(Some(14.0), None), None)
        .iter()
        .any(|x| x.contains("SEMANAL")));
    assert_eq!(avisos_pauta(&cada(Some(6.0), None), None).len(), 0);
}
#[test]
fn sin_aviso_semanal_con_2_dias_a_la_semana_o_diario() {
    assert_eq!(avisos_pauta(&semana(&[1.0, 4.0]), None).len(), 0);
    assert_eq!(avisos_pauta(&base(), None).len(), 0);
}
#[test]
fn aviso_de_fracciones() {
    assert!(avisos_pauta(
        &Pauta {
            dosis: vec![dm(1, 0.5)],
            ..base()
        },
        None
    )
    .iter()
    .any(|x| x.contains("divisible")));
    assert_eq!(
        avisos_pauta(
            &Pauta {
                dosis: vec![dm(1, 2.0)],
                ..base()
            },
            None
        )
        .len(),
        0
    );
}
#[test]
fn aviso_de_ciclo() {
    assert!(avisos_pauta(&ciclo(Some(21.0), Some(7.0), None), None)
        .iter()
        .any(|x| x.contains("ciclos")));
}

// ---- unidadesTotales
#[test]
fn unidades_totales_enteras() {
    let p = Pauta {
        dosis: vec![dm(1, 1.0), dm(2, 2.0)],
        ..base()
    };
    assert_eq!(
        unidades_totales(&p, "2026-01-01", "2026-01-14").unwrap(),
        42.0
    );
}
#[test]
fn fracciones_0_5_y_0_25_sin_error_de_coma_flotante() {
    let p = Pauta {
        dosis: vec![dm(1, 0.25), dm(2, 0.5), dm(3, 1.75)],
        ..base()
    };
    assert_eq!(
        unidades_totales(&p, "2026-01-01", "2026-01-30").unwrap(),
        30.0 * 2.5
    );
    assert_eq!(
        unidades_totales(
            &Pauta {
                dosis: vec![dm(1, 0.25)],
                ..base()
            },
            "2026-01-01",
            "2026-01-03"
        )
        .unwrap(),
        0.75
    );
}
#[test]
fn unidades_totales_con_cada_3_dias_y_si_precisa() {
    assert_eq!(
        unidades_totales(
            &cada(Some(3.0), Some("2026-01-01")),
            "2026-01-01",
            "2026-01-10"
        )
        .unwrap(),
        4.0
    );
    let sp = Pauta {
        patron: PatronPauta::SiPrecisa,
        ..base()
    };
    assert_eq!(
        unidades_totales(&sp, "2026-01-01", "2026-01-10").unwrap(),
        0.0
    );
}

// ---- pautaVigenteEn (identidad, como `assert.equal` sobre objetos)
fn mismo(a: Option<&Pauta>, b: Option<&Pauta>) -> bool {
    match (a, b) {
        (None, None) => true,
        (Some(x), Some(y)) => std::ptr::eq(x, y),
        _ => false,
    }
}
#[test]
fn pauta_vigente_en_elige_la_version_mas_reciente() {
    let v1 = Pauta {
        vigente_desde: "2026-01-01".into(),
        vigente_hasta: s("2026-03-31"),
        ..base()
    };
    let v2 = Pauta {
        vigente_desde: "2026-04-01".into(),
        ..base()
    };
    let l = [v1, v2];
    assert!(mismo(
        pauta_vigente_en(&l, "2026-03-31").unwrap(),
        Some(&l[0])
    ));
    let l2 = [l[1].clone(), l[0].clone()];
    assert!(mismo(
        pauta_vigente_en(&l2, "2026-04-01").unwrap(),
        Some(&l2[0])
    ));
}
#[test]
fn pauta_vigente_en_ninguna_null() {
    let v1 = Pauta {
        vigente_desde: "2026-02-01".into(),
        vigente_hasta: s("2026-02-10"),
        ..base()
    };
    let l = [v1];
    assert!(pauta_vigente_en(&l, "2026-01-31").unwrap().is_none());
    assert!(pauta_vigente_en(&l, "2026-02-11").unwrap().is_none());
    assert!(pauta_vigente_en(&[], "2026-02-05").unwrap().is_none());
}
#[test]
fn pauta_vigente_en_con_versiones_solapadas_gana_la_mas_reciente() {
    let vieja = Pauta {
        vigente_desde: "2026-01-01".into(),
        ..base()
    }; // indefinida, olvidó cerrarse
    let nueva = Pauta {
        vigente_desde: "2026-03-01".into(),
        vigente_hasta: s("2026-03-31"),
        ..base()
    };
    let l = [vieja, nueva];
    assert!(mismo(
        pauta_vigente_en(&l, "2026-03-15").unwrap(),
        Some(&l[1])
    ));
    assert!(mismo(
        pauta_vigente_en(&l, "2026-04-15").unwrap(),
        Some(&l[0])
    ));
}

// ── Añadida en la migración: el TS no probaba el tope de unidades por toma (una mutación que lo subía a 1000
// no hacía fallar ninguna prueba). Regla de seguridad: un número de unidades desorbitado se señala.
#[test]
fn tope_de_unidades_por_toma() {
    let mut p = base();
    p.dosis = vec![dm(1, MAX_UNIDADES_POR_TOMA)];
    assert!(validar_pauta(&p).is_empty(), "el tope mismo es válido");
    p.dosis = vec![dm(1, MAX_UNIDADES_POR_TOMA + 0.25)];
    let e = validar_pauta(&p);
    assert_eq!(e.len(), 1);
    assert!(e[0].contains("supera el máximo razonable (10)"), "{e:?}");
}
