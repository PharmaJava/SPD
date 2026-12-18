//! Texto legible GS1 con paréntesis (lo impreso debajo del DataMatrix), tecleado o pegado cuando el lector no lee el
//! código. Tiene que pasar por la MISMA validación que la lectura del DataMatrix y, ante cualquier duda, bloquear.
//!
//! Datos inventados. El GTIN de ejemplo es 0 + 847000 + CN 654321 + dígito de control (4).
use chrono::NaiveDate;

use crate::entrada_envase::{
    validar_entrada_envase, ContextoEntrada, EntradaEnvase, OrigenLectura,
};
use crate::gs1::*;

fn hoy() -> NaiveDate {
    NaiveDate::from_ymd_opt(2026, 12, 18).unwrap()
}
fn op() -> OpcionesGS1 {
    OpcionesGS1 {
        hoy: Some(hoy()),
        ..Default::default()
    }
}
const GTIN: &str = "08470006543214";
const TEXTO: &str = "(01)08470006543214(17)281231(10)MET26A(21)SERIE0001";

fn lee(t: &str) -> LecturaGS1 {
    parsear_gs1(t, &op())
}

/// Lectura buena: lo mismo que daría el DataMatrix con separadores.
fn es_la_buena(r: &LecturaGS1) {
    assert!(r.errores.is_empty(), "{:?}", r.errores);
    assert!(!r.ambiguo);
    assert_eq!(r.gtin.as_deref(), Some(GTIN));
    assert_eq!(r.cn.as_deref(), Some("654321"));
    assert_eq!(r.caducidad.as_deref(), Some("2028-12-31"));
    assert_eq!(r.lote.as_deref(), Some("MET26A"));
    assert_eq!(r.serie.as_deref(), Some("SERIE0001"));
}

#[test]
fn el_gtin_de_ejemplo_tiene_su_digito_de_control() {
    assert!(gtin_valido(GTIN));
    // El del enunciado, 08470006543210, NO cuadra: se rechaza igual que en el DataMatrix.
    assert!(!gtin_valido("08470006543210"));
}

#[test]
fn texto_legible_completo_da_lo_mismo_que_el_datamatrix() {
    let r = lee(TEXTO);
    es_la_buena(&r);
    let dm = lee(&format!("01{GTIN}1728123110MET26A{GS}21SERIE0001"));
    assert_eq!(r, dm, "misma lectura que el DataMatrix con separador");
}

#[test]
fn se_detecta_por_el_parentesis_inicial() {
    assert!(es_texto_legible_gs1(TEXTO));
    assert!(es_texto_legible_gs1("  \t(01)1"));
    assert!(!es_texto_legible_gs1(&format!("01{GTIN}")));
    assert!(!es_texto_legible_gs1("654321"));
    assert!(!es_texto_legible_gs1(""));
}

#[test]
fn admite_espacios_entre_bloques_y_alrededor_de_los_valores() {
    es_la_buena(&lee(
        "(01) 08470006543214 (17) 281231 (10) MET26A (21) SERIE0001",
    ));
    es_la_buena(&lee(
        "  (01)08470006543214   (17)281231\t(10)MET26A (21)SERIE0001 \r\n",
    ));
}

#[test]
fn admite_los_ai_en_cualquier_orden() {
    es_la_buena(&lee("(21)SERIE0001(10)MET26A(17)281231(01)08470006543214"));
    es_la_buena(&lee("(10)MET26A(01)08470006543214(21)SERIE0001(17)281231"));
}

#[test]
fn sin_serie_y_con_fabricacion_y_712() {
    let r = lee("(01)08470006543214(11)260101(17)281200(10)L1(712)6543210");
    assert!(r.errores.is_empty(), "{:?}", r.errores);
    assert_eq!(r.fabricacion.as_deref(), Some("2026-01-01"));
    assert_eq!(
        r.caducidad.as_deref(),
        Some("2028-12-31"),
        "día 00 = último del mes"
    );
    assert_eq!(r.lote.as_deref(), Some("L1"));
    assert_eq!(r.serie, None);
    assert_eq!(r.nhrn.as_deref(), Some("6543210"));
}

#[test]
fn el_lote_conserva_mayusculas_minusculas_y_signos() {
    let r = lee("(01)08470006543214(17)281231(10)ab-12/c.D(21)x");
    assert_eq!(r.lote.as_deref(), Some("ab-12/c.D"));
    assert_eq!(r.serie.as_deref(), Some("x"));
}

#[test]
fn un_lote_que_parece_otro_ai_no_es_ambiguo_con_parentesis() {
    // Sin separador, «10L2117…» admitiría varias lecturas; con paréntesis cada valor va en su sitio.
    let r = lee("(01)08470006543214(17)281231(10)L21SERIE(21)17280101");
    assert!(!r.ambiguo);
    assert_eq!(r.lote.as_deref(), Some("L21SERIE"));
    assert_eq!(r.serie.as_deref(), Some("17280101"));
}

#[test]
fn sigue_la_validacion_comun_faltan_caducidad_o_lote() {
    let r = lee("(01)08470006543214(10)L1");
    assert!(
        r.errores.iter().any(|e| e.contains("(17)")),
        "{:?}",
        r.errores
    );
    let r = lee("(01)08470006543214(17)281231");
    assert!(
        r.errores.iter().any(|e| e.contains("(10)")),
        "{:?}",
        r.errores
    );
    let r = lee("(17)281231(10)L1");
    assert!(r.gtin.is_none());
    assert!(
        r.errores.iter().any(|e| e.contains("GTIN")),
        "{:?}",
        r.errores
    );
}

#[test]
fn gtin_no_espanol_avisa_que_el_cn_hay_que_escribirlo() {
    let r = lee("(01)04006381333931(17)281231(10)L1");
    assert!(r.errores.is_empty());
    assert_eq!(r.cn, None);
    assert!(r.avisos.iter().any(|a| a.contains("no es español")));
}

/// Cada texto malformado se rechaza SIN lectura (sin GTIN, sin lote, sin caducidad) y con un motivo.
#[test]
fn malformado_bloquea_sin_dar_ningun_dato() {
    let malos: &[(&str, &str)] = &[
        ("(01)08470006543210(17)281231(10)L1", "dígito de control"),
        ("(01)0847000654321(17)281231(10)L1", "14 cifras"),
        ("(01)084700065432140(17)281231(10)L1", "14 cifras"),
        ("(01)0847000654321A(17)281231(10)L1", "14 cifras"),
        ("(01)08470006543214(17)281331(10)L1", "fecha válida"),
        ("(01)08470006543214(17)280230(10)L1", "fecha válida"),
        ("(01)08470006543214(17)2812(10)L1", "6 cifras"),
        ("(01)08470006543214(17)2812311(10)L1", "6 cifras"),
        ("(01)08470006543214(11)2601(17)281231(10)L1", "6 cifras"),
        ("(01)08470006543214(17)281231(10)MET 26A", "espacios"),
        ("(01)08470006543214(17)281231(10)", "no lleva valor"),
        (
            "(01)08470006543214(17)281231(10)   (21)S1",
            "no lleva valor",
        ),
        ("(01)08470006543214(17)281231(10)L1(99)X", "no lo conoce"),
        ("(01)08470006543214(17)281231(10)L1(240)X", "no lo conoce"),
        ("(01)08470006543214(17)281231(10)L1(10)L2", "dos veces"),
        (
            "(01)08470006543214(17)281231(01)08470006543214(10)L1",
            "dos veces",
        ),
        ("(01)08470006543214(17)281231(10)L1)", "paréntesis suelto"),
        ("(01)08470006543214(17)281231(10L1", "cierre"),
        ("(01)08470006543214(17)281231(10)L1(", "cierre"),
        ("(01)08470006543214(17)281231()L1", "no es un identificador"),
        (
            "(01)08470006543214(17)281231(1)L1",
            "no es un identificador",
        ),
        (
            "(01)08470006543214(17)281231(10000)L1",
            "no es un identificador",
        ),
        (
            "(01)08470006543214(17)281231(AB)L1",
            "no es un identificador",
        ),
        ("(01)08470006543214 17 281231(10)L1", "espacios"),
        (
            "(01)08470006543214(17)281231(10)ABCDEFGHIJKLMNOPQRSTU",
            "como mucho 20",
        ),
        (
            "(01)08470006543214(17)281231(10)L\u{1d}1",
            "caracteres raros",
        ),
        ("(01)08470006543214(17)281231(10)L\u{a0}1", "espacios"),
        ("(", "cierre"),
        ("()", "no es un identificador"),
    ];
    for (t, motivo) in malos {
        let r = lee(t);
        assert!(
            r.gtin.is_none() && r.lote.is_none() && r.caducidad.is_none() && r.cn.is_none(),
            "{t}: {r:?}"
        );
        assert_eq!(r.errores.len(), 1, "{t}: {:?}", r.errores);
        assert!(
            r.errores[0].contains(motivo),
            "{t}: «{}» no dice «{motivo}»",
            r.errores[0]
        );
    }
}

#[test]
fn el_lote_de_20_caracteres_si_cabe() {
    let r = lee("(01)08470006543214(17)281231(10)ABCDEFGHIJKLMNOPQRST");
    assert_eq!(r.lote.as_deref(), Some("ABCDEFGHIJKLMNOPQRST"));
}

#[test]
fn texto_legible_a_gs1_pone_un_separador_entre_cada_campo() {
    assert_eq!(
        texto_legible_a_gs1(" (10)L1 (01)08470006543214(17)281231", Some(hoy())).unwrap(),
        format!("10L1{GS}01{GTIN}{GS}17281231")
    );
    assert!(texto_legible_a_gs1("", Some(hoy())).is_err());
    assert!(texto_legible_a_gs1("   ", Some(hoy())).is_err());
}

#[test]
fn el_separador_del_lector_no_se_aplica_al_texto_escrito() {
    // Con «L» configurado como separador, el lote «L1» se rompería si se sustituyera.
    let r = parsear_gs1(
        TEXTO,
        &OpcionesGS1 {
            separadores: Some(vec!["M".to_string(), "(".to_string()]),
            hoy: Some(hoy()),
        },
    );
    es_la_buena(&r);
}

/// La entrada de envase del servidor vuelve a leer la lectura guardada: con el texto legible da lo mismo que el código.
#[test]
fn la_entrada_de_envase_acepta_el_texto_legible_como_lectura() {
    let ctx = ContextoEntrada {
        cn_conocidos: ["654321".to_string()].into_iter().collect(),
        ..Default::default()
    };
    let e = EntradaEnvase {
        cn: "654321".into(),
        lote: Some("MET26A".into()),
        caducidad: Some("2028-12-31".into()),
        numero_serie: Some("SERIE0001".into()),
        lectura_datamatrix: Some(TEXTO.into()),
        unidades: 30.0,
        hoy: "2026-12-18".into(),
    };
    let r = validar_entrada_envase(&e, &ctx).unwrap();
    assert!(r.ok, "{r:?}");
    let n = r.envase_normalizado.unwrap();
    assert_eq!(n.origen_lectura, OrigenLectura::Datamatrix);
    assert_eq!(n.lote, "MET26A");

    // Si lo tecleado contradice al texto, gana el código y se avisa (como con el DataMatrix).
    let e2 = EntradaEnvase {
        lote: Some("OTRO".into()),
        ..e.clone()
    };
    let r2 = validar_entrada_envase(&e2, &ctx).unwrap();
    assert_eq!(
        r2.envase_normalizado.as_ref().map(|n| n.lote.as_str()),
        Some("MET26A")
    );
    assert!(
        r2.atencion
            .iter()
            .chain(&r2.bloqueos)
            .any(|a| a.texto.contains("lote")),
        "{r2:?}"
    );

    // Un texto malformado no se usa como lectura: no sale «leído del código».
    let e3 = EntradaEnvase {
        lectura_datamatrix: Some("(01)08470006543214(17)281231(10)MET 26A".into()),
        ..e
    };
    let r3 = validar_entrada_envase(&e3, &ctx).unwrap();
    assert!(
        r3.atencion.iter().any(|a| a.codigo == "LECTURA_NO_VALIDA"),
        "{r3:?}"
    );
    assert_ne!(
        r3.envase_normalizado.map(|n| n.origen_lectura),
        Some(OrigenLectura::Datamatrix)
    );
}
