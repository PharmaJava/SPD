//! Casos límite de la revisión de calidad de la 2.0 (fechas raras, cantidades extremas, textos con acentos y
//! emoji, CN con espacios, DataMatrix con separadores y espacios del lector). Datos inventados.
use chrono::NaiveDate;

use crate::caducidad_spd::{calcular_caducidad_spd, EntradaCaducidad, LimitadaPor};
use crate::calendario_pauta::{tomas_del_periodo, unidades_totales, validar_pauta};
use crate::consumo_envases::{repartir_unidades, OpcionesReparto};
use crate::entrada_envase::{
    parsear_caducidad, validar_entrada_envase, ContextoEntrada, EntradaEnvase,
};
use crate::gs1::{digito_control_gs1, normalizar_cn, parsear_gs1, OpcionesGS1, GS};
use crate::tipos::{DosisMomento, PatronPauta, Pauta};

use super::consumo_envases::caja;

// ───────────────────────── DataMatrix ─────────────────────────

fn op() -> OpcionesGS1 {
    OpcionesGS1 {
        hoy: NaiveDate::from_ymd_opt(2026, 12, 17),
        separadores: None,
    }
}
fn gtin() -> String {
    let base = "0847000654321";
    format!("{base}{}", digito_control_gs1(base))
}

/// Muchos lectores en modo teclado añaden un sufijo (Tab, espacio, Intro) o un espacio delante. El GS1 no admite
/// espacios en sus campos (juego de caracteres 82), así que no pueden ser parte del lote ni del nº de serie: con
/// ellos pegados, el lote guardado no casaba con una alerta de calidad y el nº de serie con otro escaneo.
#[test]
fn datamatrix_con_espacios_o_tabulador_del_lector_alrededor() {
    let dm = format!(
        "01{}17281231{}",
        gtin(),
        format_args!("10LOTE7{GS}21SERIE01")
    );
    for envuelto in [
        format!("{dm}\t"),
        format!("{dm} "),
        format!(" {dm}"),
        format!("{dm}\r\n"),
        format!("\t{dm} \r"),
    ] {
        let r = parsear_gs1(&envuelto, &op());
        assert!(r.errores.is_empty(), "{envuelto:?}: {:?}", r.errores);
        assert_eq!(r.cn.as_deref(), Some("654321"), "{envuelto:?}");
        assert_eq!(r.lote.as_deref(), Some("LOTE7"), "{envuelto:?}");
        assert_eq!(r.serie.as_deref(), Some("SERIE01"), "{envuelto:?}");
    }
    // Con el lote al final, el espacio del sufijo tampoco se queda en el lote.
    let r = parsear_gs1(
        &format!(
            "01{}17281231{}",
            gtin(),
            format_args!("21SERIE01{GS}10LOTE7 ")
        ),
        &op(),
    );
    assert_eq!(r.lote.as_deref(), Some("LOTE7"));
}

#[test]
fn datamatrix_con_separadores_raros_configurados() {
    // Texto de varios caracteres («<GS>»), el «^]» de algunos teclados y un carácter Unicode.
    for sep in ["<GS>", "^]", "¦", "␝"] {
        let o = OpcionesGS1 {
            separadores: Some(vec![sep.to_string()]),
            ..op()
        };
        let r = parsear_gs1(
            &format!(
                "01{}17281231{}",
                gtin(),
                format_args!("10LOTE7{sep}21SERIE01")
            ),
            &o,
        );
        assert!(!r.ambiguo, "{sep}");
        assert_eq!(r.lote.as_deref(), Some("LOTE7"), "{sep}");
        assert_eq!(r.serie.as_deref(), Some("SERIE01"), "{sep}");
    }
    // Varios GS seguidos y un GS final (FNC1 sobrante): no cambian nada.
    let r = parsear_gs1(
        &format!(
            "{GS}01{}17281231{}",
            gtin(),
            format_args!("10LOTE7{GS}{GS}21SERIE01{GS}")
        ),
        &op(),
    );
    assert!(!r.ambiguo);
    assert_eq!(r.lote.as_deref(), Some("LOTE7"));
    assert_eq!(r.serie.as_deref(), Some("SERIE01"));
    // Sin separador configurado, el carácter extraño NO se toma por GS: no se adivina (ambigua o error).
    let r = parsear_gs1(&format!("01{}1728123110LOTE7~21SERIE01", gtin()), &op());
    assert!(r.ambiguo || r.lote.as_deref() != Some("LOTE7"));
}

#[test]
fn datamatrix_caducidad_29_de_febrero_y_dia_00() {
    let r = parsear_gs1(&format!("01{}1728022910L1", gtin()), &op());
    assert_eq!(r.caducidad.as_deref(), Some("2028-02-29"));
    // 2027 no es bisiesto: 29/02/2027 no existe y no se adivina.
    let r = parsear_gs1(&format!("01{}1727022910L1", gtin()), &op());
    assert!(r.caducidad.is_none());
    // Día 00 en febrero bisiesto = 29.
    let r = parsear_gs1(&format!("01{}1728020010L1", gtin()), &op());
    assert_eq!(r.caducidad.as_deref(), Some("2028-02-29"));
}

// ───────────────────────── Código nacional ─────────────────────────

#[test]
fn cn_con_espacios_puntos_y_espacios_unicode() {
    for (entrada, esperado) in [
        ("654 321", Some("654321")),
        (" 654321 ", Some("654321")),
        ("654\u{a0}321.4", Some("654321")),
        ("C.N.: 654 321-4", Some("654321")),
        ("8 470006 543214", Some("654321")),
        ("\t654321\n", Some("654321")),
        ("", None),
        ("   ", None),
        ("65432", None),
        ("6543210000", None),
        ("６５４３２１", None), // cifras de ancho completo: no son las del CN, no se adivina
    ] {
        assert_eq!(normalizar_cn(entrada).as_deref(), esperado, "{entrada:?}");
    }
}

// ───────────────────────── Calendario ─────────────────────────

fn pauta(patron: PatronPauta) -> Pauta {
    Pauta {
        vigente_desde: "2020-01-01".into(),
        vigente_hasta: None,
        patron,
        dias_semana: None,
        cada_n_dias: None,
        ciclo_on: None,
        ciclo_off: None,
        fecha_ancla: None,
        dosis: vec![DosisMomento {
            momento_id: 1,
            unidades: 1.0,
        }],
    }
}
fn fechas(p: &Pauta, d: &str, h: &str) -> Vec<String> {
    tomas_del_periodo(p, d, h)
        .unwrap()
        .into_iter()
        .map(|t| t.fecha)
        .collect()
}

#[test]
fn cada_n_dias_cruza_el_ano_y_el_29_de_febrero() {
    let p = Pauta {
        cada_n_dias: Some(2.0),
        fecha_ancla: Some("2027-12-30".into()),
        ..pauta(PatronPauta::CadaNDias)
    };
    assert_eq!(
        fechas(&p, "2027-12-28", "2028-01-03"),
        ["2027-12-28", "2027-12-30", "2028-01-01", "2028-01-03"]
    );
    assert_eq!(
        fechas(&p, "2028-02-26", "2028-03-02"),
        ["2028-02-26", "2028-02-28", "2028-03-01"]
    );
    // Cada 3 días alrededor del 29 de febrero: el 29 cuenta como un día más.
    let p3 = Pauta {
        cada_n_dias: Some(3.0),
        fecha_ancla: Some("2028-02-26".into()),
        ..pauta(PatronPauta::CadaNDias)
    };
    assert_eq!(
        fechas(&p3, "2028-02-26", "2028-03-05"),
        ["2028-02-26", "2028-02-29", "2028-03-03"]
    );
}

#[test]
fn dias_de_la_semana_en_fin_de_ano_y_en_cambio_de_hora() {
    // Lunes y jueves. 2026-12-28 es lunes; 2027-01-04 también.
    let p = Pauta {
        dias_semana: Some(vec![1.0, 4.0]),
        ..pauta(PatronPauta::DiasSemana)
    };
    assert_eq!(
        fechas(&p, "2026-12-27", "2027-01-04"),
        ["2026-12-28", "2026-12-31", "2027-01-04"]
    );
    // Domingo de cambio de hora (verano 2027-03-28 y otoño 2027-10-31): una sola toma, ni cero ni dos.
    let domingo = Pauta {
        dias_semana: Some(vec![7.0]),
        ..pauta(PatronPauta::DiasSemana)
    };
    assert_eq!(fechas(&domingo, "2027-03-27", "2027-03-29"), ["2027-03-28"]);
    assert_eq!(fechas(&domingo, "2027-10-30", "2027-11-01"), ["2027-10-31"]);
}

#[test]
fn ciclo_21_7_que_cruza_el_ano() {
    let p = Pauta {
        ciclo_on: Some(21.0),
        ciclo_off: Some(7.0),
        fecha_ancla: Some("2026-12-20".into()),
        ..pauta(PatronPauta::Ciclo)
    };
    let f = fechas(&p, "2026-12-20", "2027-01-24");
    assert_eq!(f.len(), 21 + 8); // 21 de toma, 7 de descanso y vuelta a empezar el 17-01
    assert_eq!(f[20], "2027-01-09");
    assert_eq!(f[21], "2027-01-17");
}

#[test]
fn medias_y_cuartos_de_pastilla_en_un_periodo_largo_suman_exacto() {
    let p = Pauta {
        dosis: vec![
            DosisMomento {
                momento_id: 1,
                unidades: 0.25,
            },
            DosisMomento {
                momento_id: 3,
                unidades: 0.5,
            },
        ],
        vigente_desde: "2027-12-01".into(),
        ..pauta(PatronPauta::Diario)
    };
    // 2027-12-01 … 2028-11-30: 366 días (con el 29 de febrero) × 0,75.
    assert_eq!(
        unidades_totales(&p, "2027-12-01", "2028-11-30").unwrap(),
        274.5
    );
}

#[test]
fn cero_unidades_o_cantidades_enormes_en_una_toma_no_se_aceptan() {
    for u in [0.0, -1.0, 1e9, f64::MAX, f64::INFINITY, f64::NAN, 0.1] {
        let p = Pauta {
            dosis: vec![DosisMomento {
                momento_id: 1,
                unidades: u,
            }],
            ..pauta(PatronPauta::Diario)
        };
        assert!(!validar_pauta(&p).is_empty(), "{u}");
        assert!(
            tomas_del_periodo(&p, "2027-01-01", "2027-01-07").is_err(),
            "{u}"
        );
    }
    // cada_n_dias enorme: válido (no toca nunca salvo la ancla), sin desbordar.
    let p = Pauta {
        cada_n_dias: Some(1e15),
        fecha_ancla: Some("2027-01-03".into()),
        ..pauta(PatronPauta::CadaNDias)
    };
    assert_eq!(fechas(&p, "2027-01-01", "2027-01-07"), ["2027-01-03"]);
}

// ───────────────────────── Caducidades ─────────────────────────

#[test]
fn caducidad_del_spd_que_cruza_el_ano_o_el_29_de_febrero() {
    let base = |prep: &str, lote: &str| EntradaCaducidad {
        caducidades_lotes: vec![lote.into()],
        fecha_preparacion: prep.into(),
        dias_validez: 14.0,
        validez_extendida_permitida: false,
        justificacion: None,
    };
    let r = calcular_caducidad_spd(&base("2026-12-25", "2030-01-31"));
    assert_eq!(r.caducidad_spd.as_deref(), Some("2027-01-07"));
    let r = calcular_caducidad_spd(&base("2028-02-20", "2030-01-31"));
    assert_eq!(r.caducidad_spd.as_deref(), Some("2028-03-04"));
    // El lote caduca el 29 de febrero: limita el SPD a ese día.
    let r = calcular_caducidad_spd(&base("2028-02-20", "2028-02-29"));
    assert_eq!(r.caducidad_spd.as_deref(), Some("2028-02-29"));
    assert_eq!(r.limitada_por, Some(LimitadaPor::Lote));
}

#[test]
fn caducidad_tecleada_mes_y_ano_con_bisiesto() {
    assert_eq!(parsear_caducidad("02/28").as_deref(), Some("2028-02-29"));
    assert_eq!(parsear_caducidad("2/2027").as_deref(), Some("2027-02-28"));
    assert_eq!(
        parsear_caducidad(" 12 / 2027 ").as_deref(),
        Some("2027-12-31")
    );
    assert_eq!(parsear_caducidad("2027-02-29"), None);
    assert_eq!(parsear_caducidad("29/02/2028"), None); // DD/MM/AAAA no se adivina
    assert_eq!(parsear_caducidad("13/2028"), None);
    assert_eq!(parsear_caducidad("00/2028"), None);
}

// ───────────────────────── Cajas ─────────────────────────

#[test]
fn reparto_con_cero_unidades_o_cantidades_enormes() {
    let op = OpcionesReparto {
        fecha_preparacion: "2026-12-28".into(),
        fecha_fin_periodo: "2027-01-10".into(),
        alertas: None,
    };
    let cajas = vec![caja(1, "L1", "2028-01-31", 28.0)];
    let r = repartir_unidades(&cajas, 0.0, &op);
    assert!(r.ok && r.asignaciones.is_empty() && r.faltan == 0.0);
    let r = repartir_unidades(&cajas, 1e9, &op);
    assert!(!r.ok);
    assert_eq!(r.faltan, 1e9 - 28.0);
    for raro in [f64::NAN, f64::INFINITY, -3.0] {
        let r = repartir_unidades(&cajas, raro, &op);
        assert!(!r.ok, "{raro}");
    }
    // Caja que caduca el 31-12, a mitad de un periodo que cruza el año: no se usa.
    let r = repartir_unidades(&[caja(1, "L1", "2026-12-31", 28.0)], 7.0, &op);
    assert!(!r.ok);
}

fn entrada(lote: &str, unidades: f64) -> EntradaEnvase {
    EntradaEnvase {
        cn: "654321".into(),
        lote: Some(lote.into()),
        caducidad: Some("12/2028".into()),
        unidades,
        hoy: "2026-12-17".into(),
        ..Default::default()
    }
}

#[test]
fn lote_con_acentos_o_emoji_se_guarda_tal_cual_y_sin_romper_nada() {
    for lote in ["LÓTE-Ñ1", "L😀1", "ÄB 12"] {
        let r = validar_entrada_envase(&entrada(lote, 28.0), &ContextoEntrada::default()).unwrap();
        assert!(r.ok, "{lote}: {:?}", r.bloqueos);
        assert_eq!(r.envase_normalizado.unwrap().lote, lote);
    }
    // Sólo emoji/signos: no es un lote (no tiene letras ni cifras).
    let r = validar_entrada_envase(&entrada("😀", 28.0), &ContextoEntrada::default()).unwrap();
    assert!(!r.ok);
}

#[test]
fn caja_con_cero_unidades_o_cantidades_enormes_bloquea() {
    for u in [0.0, -1.0, 10_000.0, 1e12, f64::NAN, f64::INFINITY] {
        let r = validar_entrada_envase(&entrada("L1", u), &ContextoEntrada::default()).unwrap();
        assert!(!r.ok, "{u}");
    }
    let r = validar_entrada_envase(&entrada("L1", 9999.0), &ContextoEntrada::default()).unwrap();
    assert!(r.ok);
}
