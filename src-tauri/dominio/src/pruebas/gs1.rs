//! Traducción de `tests/gs1.test.ts`.
use chrono::NaiveDate;

use crate::gs1::*;

fn hoy() -> NaiveDate {
    NaiveDate::from_ymd_opt(2026, 10, 28).unwrap()
}
fn op() -> OpcionesGS1 {
    OpcionesGS1 {
        hoy: Some(hoy()),
        ..Default::default()
    }
}
// GTIN-14 español con CN 712729: 0 + 847000 + 712729 + control
fn gtin() -> String {
    let base = "0847000712729";
    format!("{base}{}", digito_control_gs1(base))
}

#[test]
fn digito_de_control_gs1_con_un_gtin_13_conocido() {
    assert_eq!(digito_control_gs1("400638133393"), 1);
    assert!(gtin_valido("4006381333931"));
    assert!(!gtin_valido("4006381333932"));
}

#[test]
fn cn_desde_gtin_14_y_gtin_13_espanoles() {
    let g = gtin();
    assert_eq!(cn_desde_gtin(&g).as_deref(), Some("712729"));
    assert_eq!(cn_desde_gtin(&g[1..]).as_deref(), Some("712729"));
    assert_eq!(cn_desde_gtin("04006381333931"), None);
}

#[test]
fn lectura_completa_con_separadores_gs() {
    let r = parsear_gs1(
        &format!(
            "]d201{}17280531{}",
            gtin(),
            format_args!("10AB12C{GS}21SERIE0001")
        ),
        &op(),
    );
    assert_eq!(r.cn.as_deref(), Some("712729"));
    assert_eq!(r.caducidad.as_deref(), Some("2028-05-31"));
    assert_eq!(r.lote.as_deref(), Some("AB12C"));
    assert_eq!(r.serie.as_deref(), Some("SERIE0001"));
    assert!(!r.ambiguo);
    assert!(r.errores.is_empty());
}

#[test]
fn el_orden_de_los_campos_no_importa() {
    let r = parsear_gs1(&format!("01{}21XYZ987{GS}1727110010L-55", gtin()), &op());
    assert_eq!(r.serie.as_deref(), Some("XYZ987"));
    assert_eq!(r.caducidad.as_deref(), Some("2027-11-30")); // día 00 = último del mes
    assert_eq!(r.lote.as_deref(), Some("L-55"));
}

#[test]
fn sin_separador_entre_lote_y_serie_ambiguo_no_adivina() {
    let r = parsear_gs1(&format!("01{}1728053110AB1221SER9", gtin()), &op());
    assert!(r.ambiguo);
    assert!(r.candidatas.len() > 1);
    assert!(r.avisos.join(" ").contains("Confirma el lote"));
}

#[test]
fn separador_sustituto_configurado() {
    let o = OpcionesGS1 {
        hoy: Some(hoy()),
        separadores: Some(vec!["~".to_string()]),
    };
    let r = parsear_gs1(&format!("01{}1728053110AB12~21SER9", gtin()), &o);
    assert!(!r.ambiguo);
    assert_eq!(r.lote.as_deref(), Some("AB12"));
    assert_eq!(r.serie.as_deref(), Some("SER9"));
}

#[test]
fn gtin_con_digito_de_control_mal_error_no_lectura() {
    let g = gtin();
    let ultimo: u32 = g[g.len() - 1..].parse().unwrap();
    let malo = format!("{}{}", &g[..g.len() - 1], (ultimo + 1) % 10);
    let r = parsear_gs1(&format!("01{malo}1728053110AB{GS}21S"), &op());
    assert!(!r.errores.is_empty());
    assert_eq!(r.cn, None);
}

#[test]
fn falta_lote_se_dice() {
    let r = parsear_gs1(&format!("01{}17280531", gtin()), &op());
    assert!(r.errores.join(" ").contains("lote"));
}

#[test]
fn fecha_gs1_siglo_por_ventana_dia_00_y_fechas_imposibles() {
    let h = Some(hoy());
    assert_eq!(fecha_gs1("290200", h).as_deref(), Some("2029-02-28"));
    assert_eq!(fecha_gs1("280200", h).as_deref(), Some("2028-02-29"));
    assert_eq!(fecha_gs1("991231", h).as_deref(), Some("1999-12-31"));
    assert_eq!(fecha_gs1("281301", h), None);
    assert_eq!(fecha_gs1("280231", h), None);
}

#[test]
fn normalizar_cn_acepta_las_formas_habituales_y_no_valida_el_digito_del_cn() {
    assert_eq!(normalizar_cn("712729.3").as_deref(), Some("712729"));
    assert_eq!(normalizar_cn("C.N. 712729.9").as_deref(), Some("712729")); // control "malo" igualmente aceptado
    assert_eq!(normalizar_cn("712729").as_deref(), Some("712729"));
    assert_eq!(normalizar_cn(&gtin()).as_deref(), Some("712729"));
    assert_eq!(normalizar_cn("12345"), None);
}

#[test]
fn lectura_ambigua_no_se_adivina_el_lote_ni_la_serie() {
    let r = parsear_gs1(&format!("01{}1728053110AB1221SER9", gtin()), &op());
    assert!(r.ambiguo);
    assert_eq!(r.lote, None);
    assert_eq!(r.serie, None);
    assert_eq!(r.caducidad.as_deref(), Some("2028-05-31")); // lo que es igual en todas las candidatas sí se rellena
    assert_eq!(r.cn.as_deref(), Some("712729"));
}
