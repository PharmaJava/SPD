//! Traducción de `tests/entrada-envase.test.ts`.
use std::collections::HashSet;

use crate::entrada_envase::*;
use crate::gs1::{digito_control_gs1, GS};

const HOY: &str = "2026-10-28";

pub(super) fn gtin_de(cn: &str) -> String {
    let b = format!("0847000{cn}");
    let d = digito_control_gs1(&b);
    format!("{b}{d}")
}
fn dm(cn: &str, aammdd: &str, lote: &str, serie: Option<&str>) -> String {
    let mut s = format!("]d201{}17{aammdd}10{lote}", gtin_de(cn));
    if let Some(se) = serie {
        s.push_str(&format!("{GS}21{se}"));
    }
    s
}
fn conjunto(v: &[&str]) -> HashSet<String> {
    v.iter().map(|s| s.to_string()).collect()
}
fn ctx() -> ContextoEntrada {
    ContextoEntrada {
        cn_conocidos: conjunto(&["712729"]),
        ..Default::default()
    }
}
fn ent() -> EntradaEnvase {
    EntradaEnvase {
        cn: "712729".into(),
        lote: Some("AB12C".into()),
        caducidad: Some("2028-05-31".into()),
        unidades: 28.0,
        hoy: HOY.into(),
        ..Default::default()
    }
}
fn v(e: &EntradaEnvase, c: &ContextoEntrada) -> ResultadoEntrada {
    validar_entrada_envase(e, c).unwrap()
}
fn codigos(l: &[Aviso]) -> Vec<String> {
    l.iter().map(|a| a.codigo.clone()).collect()
}
fn tiene(l: &[Aviso], codigo: &str) -> bool {
    l.iter().any(|a| a.codigo == codigo)
}
fn alerta(cn: Option<&str>, lote: Option<&str>, referencia: &str) -> AlertaCalidad {
    AlertaCalidad {
        referencia: referencia.into(),
        cn: cn.map(Into::into),
        lote: lote.map(Into::into),
        ..Default::default()
    }
}
fn existente(cn: &str, serie: Option<&str>, lote: &str, estado: &str) -> EnvaseExistente {
    EnvaseExistente {
        cn: cn.into(),
        numero_serie: serie.map(Into::into),
        lote: lote.into(),
        estado: estado.into(),
    }
}
fn con_cad(c: Option<&str>) -> EntradaEnvase {
    EntradaEnvase {
        caducidad: c.map(Into::into),
        ..ent()
    }
}

#[test]
fn caja_sin_datamatrix_con_lote_y_caducidad_entrada_manual_correcta() {
    let r = v(&ent(), &ctx());
    assert!(r.ok);
    assert!(r.bloqueos.is_empty());
    assert!(r.atencion.is_empty());
    assert_eq!(
        r.envase_normalizado,
        Some(EnvaseNormalizado {
            cn: "712729".into(),
            lote: "AB12C".into(),
            caducidad: "2028-05-31".into(),
            numero_serie: None,
            origen_lectura: OrigenLectura::Manual,
            unidades: 28.0,
        })
    );
}

#[test]
fn cn_con_digito_de_control_guion_y_ean13_normalizan_al_mismo_cn() {
    let ean = gtin_de("712729")[1..].to_string();
    for cn in [
        "712729.3",
        "712729-3",
        "7127293",
        "C.N. 712729.3",
        ean.as_str(),
    ] {
        let r = v(
            &EntradaEnvase {
                cn: cn.into(),
                ..ent()
            },
            &ctx(),
        );
        assert_eq!(
            r.envase_normalizado.map(|n| n.cn).as_deref(),
            Some("712729"),
            "{cn}"
        );
    }
}

#[test]
fn bloqueo_falta_lote() {
    for lote in [None, Some(""), Some("   ")] {
        let r = v(
            &EntradaEnvase {
                lote: lote.map(Into::into),
                ..ent()
            },
            &ctx(),
        );
        assert!(!r.ok);
        assert!(tiene(&r.bloqueos, "FALTA_LOTE"));
        assert_eq!(r.envase_normalizado, None);
    }
}

#[test]
fn bloqueo_falta_caducidad() {
    for cad in [None, Some(""), Some("  ")] {
        let r = v(&con_cad(cad), &ctx());
        assert!(tiene(&r.bloqueos, "FALTA_CADUCIDAD"));
        assert!(!r.ok);
    }
}

#[test]
fn bloqueo_caducidad_invalida() {
    for cad in [
        "mañana",
        "2028-02-30",
        "13/2028",
        "00/28",
        "2028-13-01",
        "31/12/2028",
        "2028",
    ] {
        let r = v(&con_cad(Some(cad)), &ctx());
        assert!(tiene(&r.bloqueos, "CADUCIDAD_INVALIDA"), "{cad}");
    }
}

#[test]
fn mm_aaaa_y_mm_aa_ultimo_dia_del_mes_incluido_febrero_bisiesto() {
    assert_eq!(parsear_caducidad("05/2028").as_deref(), Some("2028-05-31"));
    assert_eq!(parsear_caducidad("02/2028").as_deref(), Some("2028-02-29")); // bisiesto
    assert_eq!(parsear_caducidad("02/2027").as_deref(), Some("2027-02-28"));
    assert_eq!(parsear_caducidad("02/2100").as_deref(), Some("2100-02-28")); // 2100 no es bisiesto
    assert_eq!(parsear_caducidad("11/27").as_deref(), Some("2027-11-30"));
    assert_eq!(parsear_caducidad("2/28").as_deref(), Some("2028-02-29"));
    assert_eq!(
        parsear_caducidad("2028-02-29").as_deref(),
        Some("2028-02-29")
    );
    assert_eq!(parsear_caducidad("2027-02-29"), None);
    let r = v(&con_cad(Some("02/2028")), &ctx());
    assert_eq!(
        r.envase_normalizado.map(|n| n.caducidad).as_deref(),
        Some("2028-02-29")
    );
    assert!(tiene(&r.info, "CADUCIDAD_FIN_DE_MES"));
}

#[test]
fn bloqueo_caducado_caduca_hoy_no_esta_caducado_pero_avisa() {
    let ayer = v(&con_cad(Some("2026-10-27")), &ctx());
    assert!(tiene(&ayer.bloqueos, "CADUCADO"));
    let hoy = v(&con_cad(Some(HOY)), &ctx());
    assert!(hoy.ok);
    assert!(tiene(&hoy.atencion, "CADUCA_PRONTO"));
}

#[test]
fn caducidad_mm_aaaa_del_mes_pasado_esta_caducada_la_del_mes_en_curso_no() {
    assert!(tiene(
        &v(&con_cad(Some("09/2026")), &ctx()).bloqueos,
        "CADUCADO"
    ));
    assert!(v(&con_cad(Some("10/2026")), &ctx()).ok);
}

#[test]
fn atencion_caduca_en_60_dias_o_menos_por_defecto() {
    // 2026-10-28 + 60 = 2026-12-27
    assert!(tiene(
        &v(&con_cad(Some("2026-12-27")), &ctx()).atencion,
        "CADUCA_PRONTO"
    ));
    assert!(!tiene(
        &v(&con_cad(Some("2026-12-28")), &ctx()).atencion,
        "CADUCA_PRONTO"
    ));
}

#[test]
fn atencion_dias_aviso_caducidad_configurable() {
    let c = ContextoEntrada {
        dias_aviso_caducidad: Some(10.0),
        ..ctx()
    };
    assert!(!tiene(
        &v(&con_cad(Some("2026-11-30")), &c).atencion,
        "CADUCA_PRONTO"
    ));
    assert!(tiene(
        &v(&con_cad(Some("2026-11-07")), &c).atencion,
        "CADUCA_PRONTO"
    ));
}

#[test]
fn atencion_caduca_antes_del_fin_previsto_del_periodo() {
    let c = ContextoEntrada {
        fin_previsto_periodo: Some("2029-01-01".into()),
        ..ctx()
    };
    assert!(tiene(
        &v(&con_cad(Some("2028-05-31")), &c).atencion,
        "CADUCA_ANTES_DEL_PERIODO"
    ));
    let igual = ContextoEntrada {
        fin_previsto_periodo: Some("2028-05-31".into()),
        ..ctx()
    };
    assert!(!tiene(
        &v(&ent(), &igual).atencion,
        "CADUCA_ANTES_DEL_PERIODO"
    ));
}

#[test]
fn bloqueo_lote_con_alerta_de_calidad_por_cn_y_lote() {
    let c = ContextoEntrada {
        alertas_calidad: vec![alerta(Some("712729"), Some("AB12C"), "R_21/2026")],
        ..ctx()
    };
    let r = v(&ent(), &c);
    assert!(!r.ok);
    assert!(tiene(&r.bloqueos, "LOTE_CON_ALERTA"));
    assert!(r
        .bloqueos
        .iter()
        .find(|b| b.codigo == "LOTE_CON_ALERTA")
        .unwrap()
        .texto
        .contains("R_21/2026"));
}

#[test]
fn alerta_de_cn_y_lote_no_bloquea_otro_lote_ni_otro_cn() {
    let c = ContextoEntrada {
        alertas_calidad: vec![
            alerta(Some("712729"), Some("ZZ99"), "R_1/2026"),
            alerta(Some("999999"), Some("AB12C"), "R_2/2026"),
        ],
        ..ctx()
    };
    assert!(v(&ent(), &c).ok);
}

#[test]
fn bloqueo_alerta_con_solo_lote_bloquea_ese_lote_en_cualquier_cn() {
    let c = ContextoEntrada {
        alertas_calidad: vec![alerta(None, Some("ab12c"), "R_9/2026")],
        ..ctx()
    };
    assert!(tiene(&v(&ent(), &c).bloqueos, "LOTE_CON_ALERTA"));
}

#[test]
fn bloqueo_alerta_de_cn_sin_lote_afecta_a_todos_los_lotes_de_ese_cn() {
    let c = ContextoEntrada {
        alertas_calidad: vec![alerta(Some("712729.3"), None, "R_3/2026")],
        ..ctx()
    };
    assert!(tiene(&v(&ent(), &c).bloqueos, "LOTE_CON_ALERTA"));
    assert!(
        v(
            &EntradaEnvase {
                cn: "111111".into(),
                ..ent()
            },
            &c
        )
        .ok
    );
}

#[test]
fn una_alerta_sin_cn_ni_lote_no_identifica_nada_y_no_bloquea() {
    let c = ContextoEntrada {
        alertas_calidad: vec![alerta(None, None, "R_0/2026")],
        ..ctx()
    };
    assert!(v(&ent(), &c).ok);
}

#[test]
fn bloqueo_n_de_serie_repetido_para_el_mismo_cn() {
    let c = ContextoEntrada {
        envases_existentes: vec![existente("712729", Some("S1"), "AB12C", "en_stock")],
        ..ctx()
    };
    let r = v(
        &EntradaEnvase {
            numero_serie: Some("S1".into()),
            ..ent()
        },
        &c,
    );
    assert!(tiene(&r.bloqueos, "SERIE_REPETIDA"));
}

#[test]
fn el_mismo_n_de_serie_con_otro_cn_no_bloquea() {
    let c = ContextoEntrada {
        envases_existentes: vec![existente("999999", Some("S1"), "X", "en_stock")],
        ..ctx()
    };
    assert!(
        v(
            &EntradaEnvase {
                numero_serie: Some("S1".into()),
                ..ent()
            },
            &c
        )
        .ok
    );
}

#[test]
fn sin_n_de_serie_no_hay_nada_que_comparar() {
    let c = ContextoEntrada {
        envases_existentes: vec![existente("712729", None, "AB12C", "en_stock")],
        ..ctx()
    };
    assert!(v(&ent(), &c).ok);
}

#[test]
fn serie_repetida_detectada_tambien_cuando_viene_del_datamatrix() {
    let c = ContextoEntrada {
        envases_existentes: vec![existente("712729", Some("SER1"), "L1", "devuelto")],
        ..ctx()
    };
    let e = EntradaEnvase {
        cn: String::new(),
        lote: None,
        caducidad: None,
        lectura_datamatrix: Some(dm("712729", "280531", "L1", Some("SER1"))),
        ..ent()
    };
    assert!(tiene(&v(&e, &c).bloqueos, "SERIE_REPETIDA"));
}

#[test]
fn bloqueo_cn_no_valido() {
    for cn in ["", "12345", "abc", "4006381333931"] {
        let r = v(
            &EntradaEnvase {
                cn: cn.into(),
                ..ent()
            },
            &ctx(),
        );
        assert!(tiene(&r.bloqueos, "CN_INVALIDO"), "{cn}");
    }
}

#[test]
fn bloqueo_unidades_menores_o_iguales_a_cero_nan_o_no_multiplo() {
    for u in [0.0, -1.0, f64::NAN, f64::INFINITY] {
        assert!(
            tiene(
                &v(
                    &EntradaEnvase {
                        unidades: u,
                        ..ent()
                    },
                    &ctx()
                )
                .bloqueos,
                "UNIDADES_INVALIDAS"
            ),
            "{u}"
        );
    }
    for u in [0.3, 28.1, 0.1] {
        assert!(
            tiene(
                &v(
                    &EntradaEnvase {
                        unidades: u,
                        ..ent()
                    },
                    &ctx()
                )
                .bloqueos,
                "UNIDADES_NO_MULTIPLO"
            ),
            "{u}"
        );
    }
}

#[test]
fn unidades_fraccionarias_validas() {
    for u in [0.25, 0.5, 28.75, 100.0] {
        assert!(
            v(
                &EntradaEnvase {
                    unidades: u,
                    ..ent()
                },
                &ctx()
            )
            .ok,
            "{u}"
        );
    }
}

#[test]
fn atencion_cn_distinto_del_ultimo_de_la_linea() {
    let c = ContextoEntrada {
        cn_ultimo_de_la_linea: Some("654321".into()),
        cn_conocidos: conjunto(&["712729", "654321"]),
        ..ctx()
    };
    let r = v(&ent(), &c);
    assert!(r.ok);
    assert!(tiene(&r.atencion, "CN_DISTINTO_DE_LA_LINEA"));
    let t = &r
        .atencion
        .iter()
        .find(|a| a.codigo == "CN_DISTINTO_DE_LA_LINEA")
        .unwrap()
        .texto;
    assert!(t.contains("descripción física"));
}

#[test]
fn mismo_cn_que_el_ultimo_de_la_linea_en_otra_forma_no_avisa() {
    let c = ContextoEntrada {
        cn_ultimo_de_la_linea: Some("712729.3".into()),
        ..ctx()
    };
    assert!(!tiene(&v(&ent(), &c).atencion, "CN_DISTINTO_DE_LA_LINEA"));
}

#[test]
fn atencion_cn_desconocido_en_el_catalogo_local() {
    let r = v(
        &EntradaEnvase {
            cn: "555555".into(),
            ..ent()
        },
        &ctx(),
    );
    assert!(r.ok);
    assert!(tiene(&r.atencion, "CN_DESCONOCIDO"));
}

#[test]
fn lote_con_espacios_se_normaliza_y_se_avisa() {
    let r = v(
        &EntradaEnvase {
            lote: Some("  AB  12C ".into()),
            ..ent()
        },
        &ctx(),
    );
    assert_eq!(
        r.envase_normalizado.map(|n| n.lote).as_deref(),
        Some("AB 12C")
    );
    assert!(tiene(&r.atencion, "LOTE_NORMALIZADO"));
}

#[test]
fn lote_en_minusculas_se_conserva_tal_cual_y_se_informa() {
    let r = v(
        &EntradaEnvase {
            lote: Some("ab12c".into()),
            ..ent()
        },
        &ctx(),
    );
    assert_eq!(
        r.envase_normalizado.as_ref().map(|n| n.lote.as_str()),
        Some("ab12c")
    );
    assert!(tiene(&r.info, "LOTE_CON_MINUSCULAS"));
    assert!(!tiene(&r.atencion, "LOTE_NORMALIZADO"));
}

#[test]
fn lote_ya_limpio_no_genera_avisos_de_normalizacion() {
    let r = v(
        &EntradaEnvase {
            lote: Some("Ab12C".into()),
            ..ent()
        },
        &ctx(),
    );
    assert_eq!(
        r.envase_normalizado.as_ref().map(|n| n.lote.as_str()),
        Some("Ab12C")
    );
    assert!(!tiene(&r.atencion, "LOTE_NORMALIZADO"));
}

#[test]
fn datamatrix_rellena_cn_lote_caducidad_y_serie_que_faltan() {
    let e = EntradaEnvase {
        cn: String::new(),
        lote: None,
        caducidad: None,
        lectura_datamatrix: Some(dm("712729", "280531", "LOTE7", Some("SER9"))),
        ..ent()
    };
    let r = v(&e, &ctx());
    assert!(r.ok);
    assert_eq!(
        r.envase_normalizado,
        Some(EnvaseNormalizado {
            cn: "712729".into(),
            lote: "LOTE7".into(),
            caducidad: "2028-05-31".into(),
            numero_serie: Some("SER9".into()),
            origen_lectura: OrigenLectura::Datamatrix,
            unidades: 28.0,
        })
    );
    assert!(r.atencion.is_empty());
}

#[test]
fn datamatrix_coherente_con_el_teclado_sin_avisos_de_contradiccion() {
    let e = EntradaEnvase {
        lote: Some("LOTE7".into()),
        caducidad: Some("31/05/2028"[3..].into()),
        lectura_datamatrix: Some(dm("712729", "280531", "LOTE7", None)),
        ..ent()
    };
    let r = v(&e, &ctx());
    assert!(r.ok);
    assert!(r.atencion.is_empty());
    assert_eq!(
        r.envase_normalizado.map(|n| n.origen_lectura),
        Some(OrigenLectura::Datamatrix)
    );
}

#[test]
fn codigo_contradictorio_con_el_teclado_gana_el_codigo_y_se_avisa() {
    let c = ContextoEntrada {
        cn_conocidos: conjunto(&["712729", "654321"]),
        ..ctx()
    };
    let e = EntradaEnvase {
        cn: "654321".into(),
        lote: Some("TECLADO".into()),
        caducidad: Some("2030-01-31".into()),
        lectura_datamatrix: Some(dm("712729", "280531", "LOTE7", None)),
        ..ent()
    };
    let r = v(&e, &c);
    assert!(r.ok);
    let n = r.envase_normalizado.clone().unwrap();
    assert_eq!(n.cn, "712729");
    assert_eq!(n.lote, "LOTE7");
    assert_eq!(n.caducidad, "2028-05-31");
    let cods = codigos(&r.atencion);
    assert!(cods.contains(&"CN_CONTRADICE_CODIGO".to_string()));
    assert!(cods.contains(&"LOTE_CONTRADICE_CODIGO".to_string()));
    assert!(cods.contains(&"CADUCIDAD_CONTRADICE_CODIGO".to_string()));
}

#[test]
fn n_de_serie_tecleado_que_contradice_al_codigo_gana_el_codigo_y_se_avisa() {
    let e = EntradaEnvase {
        numero_serie: Some("OTRA".into()),
        lectura_datamatrix: Some(dm("712729", "280531", "LOTE7", Some("SER9"))),
        ..ent()
    };
    let r = v(&e, &ctx());
    assert_eq!(
        r.envase_normalizado.and_then(|n| n.numero_serie).as_deref(),
        Some("SER9")
    );
    assert!(tiene(&r.atencion, "SERIE_CONTRADICE_CODIGO"));
}

#[test]
fn lectura_ambigua_error_pidiendo_confirmar_y_no_se_usa_ninguna_interpretacion() {
    let lectura = format!("01{}1728053110AB1221SER9", gtin_de("712729"));
    let e = EntradaEnvase {
        lote: None,
        caducidad: None,
        lectura_datamatrix: Some(lectura),
        ..ent()
    };
    let r = v(&e, &ctx());
    assert!(!r.ok);
    assert_eq!(codigos(&r.bloqueos), vec!["LECTURA_AMBIGUA".to_string()]);
    assert!(r.bloqueos[0].texto.to_lowercase().contains("confirma"));
    assert_eq!(r.envase_normalizado, None);
}

#[test]
fn lectura_ambigua_mas_lote_tecleado_correcto_sigue_bloqueando() {
    let lectura = format!("01{}1728053110AB1221SER9", gtin_de("712729"));
    let e = EntradaEnvase {
        lote: Some("AB12".into()),
        lectura_datamatrix: Some(lectura),
        ..ent()
    };
    let r = v(&e, &ctx());
    assert!(!r.ok);
    assert!(tiene(&r.bloqueos, "LECTURA_AMBIGUA"));
}

#[test]
fn datamatrix_ilegible_se_usa_la_entrada_manual_y_se_avisa() {
    let r = v(
        &EntradaEnvase {
            lectura_datamatrix: Some("basura".into()),
            ..ent()
        },
        &ctx(),
    );
    assert!(r.ok);
    assert!(tiene(&r.atencion, "LECTURA_NO_VALIDA"));
    assert_eq!(
        r.envase_normalizado.map(|n| n.origen_lectura),
        Some(OrigenLectura::Manual)
    );
}

#[test]
fn datamatrix_ilegible_y_sin_lote_ni_caducidad_tecleados_bloquea_las_dos_cosas() {
    let e = EntradaEnvase {
        lote: None,
        caducidad: None,
        lectura_datamatrix: Some("basura".into()),
        ..ent()
    };
    let mut c = codigos(&v(&e, &ctx()).bloqueos);
    c.sort();
    assert_eq!(
        c,
        vec!["FALTA_CADUCIDAD".to_string(), "FALTA_LOTE".to_string()]
    );
}

#[test]
fn datamatrix_caducado_bloquea_aunque_el_teclado_diga_otra_cosa() {
    let e = EntradaEnvase {
        caducidad: Some("2030-01-01".into()),
        lectura_datamatrix: Some(dm("712729", "260930", "L1", None)),
        ..ent()
    };
    assert!(tiene(&v(&e, &ctx()).bloqueos, "CADUCADO"));
}

#[test]
fn alerta_de_calidad_detectada_con_el_lote_que_viene_del_datamatrix() {
    let c = ContextoEntrada {
        alertas_calidad: vec![alerta(Some("712729"), Some("LOTE7"), "R_5/2026")],
        ..ctx()
    };
    let e = EntradaEnvase {
        lote: None,
        lectura_datamatrix: Some(dm("712729", "280531", "LOTE7", None)),
        ..ent()
    };
    assert!(tiene(&v(&e, &c).bloqueos, "LOTE_CON_ALERTA"));
}

#[test]
fn varios_bloqueos_a_la_vez_se_acumulan_todos() {
    let c = ContextoEntrada {
        alertas_calidad: vec![alerta(None, Some("AB12C"), "R_1/2026")],
        ..ctx()
    };
    let e = EntradaEnvase {
        caducidad: Some("2020-01-01".into()),
        unidades: 0.0,
        ..ent()
    };
    let mut cods = codigos(&v(&e, &c).bloqueos);
    cods.sort();
    assert_eq!(
        cods,
        vec!["CADUCADO", "LOTE_CON_ALERTA", "UNIDADES_INVALIDAS"]
    );
}

#[test]
fn hoy_invalido_es_un_error_de_programacion_no_un_resultado() {
    let r = validar_entrada_envase(
        &EntradaEnvase {
            hoy: "28/10/2026".into(),
            ..ent()
        },
        &ctx(),
    );
    assert_eq!(r, Err("«hoy» debe ser AAAA-MM-DD".to_string()));
}

// ── Añadida en la migración (seguridad del paciente): en el TS «02/0028» y «12/0099» se aceptaban sin ningún
// bloqueo ni aviso (la fecha salía como «28-02-29» y la comparación de texto no la veía caducada). Ahora bloquean.
#[test]
fn anio_de_cuatro_cifras_por_debajo_de_1000_bloquea() {
    for cad in ["02/0028", "12/0099", "1/0999"] {
        assert_eq!(parsear_caducidad(cad), None, "{cad}");
        let r = v(&con_cad(Some(cad)), &ctx());
        assert!(tiene(&r.bloqueos, "CADUCIDAD_INVALIDA"), "{cad}");
        assert!(!r.ok, "{cad}");
    }
    // Sigue entendiéndose un año de 4 cifras normal.
    assert_eq!(parsear_caducidad("02/2028").as_deref(), Some("2028-02-29"));
}
