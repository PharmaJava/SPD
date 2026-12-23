//! Pruebas de `trazabilidad_lote` y `consulta_blisteres`. Datos inventados.
use crate::consulta_blisteres::*;
use crate::trazabilidad_lote::*;

#[test]
fn el_lote_es_obligatorio() {
    assert!(preparar_busqueda("   ", None).is_err());
    assert!(preparar_busqueda("--", None).is_err());
    assert!(preparar_busqueda(&"A".repeat(61), None).is_err());
    assert!(preparar_busqueda(&"A".repeat(60), None).is_ok());
}

#[test]
fn un_cn_que_no_se_entiende_se_rechaza() {
    assert!(preparar_busqueda("L1", Some("abc")).is_err());
    let b = preparar_busqueda("L1", Some(" ")).unwrap();
    assert_eq!(b.cn, None);
    let b = preparar_busqueda("L1", Some("712729")).unwrap();
    assert_eq!(b.cn.as_deref(), Some("712729"));
}

#[test]
fn casa_como_las_alertas_de_calidad() {
    let b = preparar_busqueda(" l-01 ", None).unwrap();
    assert!(casa(&b, "712729", "L1"));
    assert!(casa(&b, "600001", "L 001"));
    assert!(!casa(&b, "712729", "L10"));
    assert!(!casa(&b, "712729", "LO1"));
    let b = preparar_busqueda("L1", Some("712729")).unwrap();
    assert!(casa(&b, "712729", "L-1"));
    assert!(!casa(&b, "600001", "L-1"));
}

#[test]
fn por_defecto_la_consulta_no_trae_el_historico() {
    let c = normalizar_consulta(&FiltroBlisteres::default()).unwrap();
    assert_eq!(c.estados, vec!["borrador", "preparado", "validado"]);
    let c = normalizar_consulta(&FiltroBlisteres {
        incluir_historico: true,
        ..Default::default()
    })
    .unwrap();
    assert_eq!(c.estados.len(), 5);
}

#[test]
fn un_estado_concreto_manda_aunque_sea_historico() {
    let c = normalizar_consulta(&FiltroBlisteres {
        estado: Some("anulado".into()),
        ..Default::default()
    })
    .unwrap();
    assert_eq!(c.estados, vec!["anulado"]);
    assert!(normalizar_consulta(&FiltroBlisteres {
        estado: Some("roto".into()),
        ..Default::default()
    })
    .is_err());
}

#[test]
fn fechas_y_centro_se_comprueban() {
    let f = |d: &str, h: &str| FiltroBlisteres {
        desde: Some(d.into()),
        hasta: Some(h.into()),
        ..Default::default()
    };
    assert!(normalizar_consulta(&f("2026-11-01", "2026-11-30")).is_ok());
    assert!(normalizar_consulta(&f("2026-12-01", "2026-11-30")).is_err());
    assert!(normalizar_consulta(&f("01/11/2026", "2026-11-30")).is_err());
    assert!(normalizar_consulta(&f("2026-13-01", "")).is_err());
    assert!(normalizar_consulta(&FiltroBlisteres {
        centro_id: Some(-1),
        ..Default::default()
    })
    .is_err());
}

#[test]
fn paginacion_acotada() {
    let c = normalizar_consulta(&FiltroBlisteres {
        pagina: Some(3),
        por_pagina: Some(10),
        ..Default::default()
    })
    .unwrap();
    assert_eq!((c.pagina, c.por_pagina, c.desplazamiento), (3, 10, 20));
    let c = normalizar_consulta(&FiltroBlisteres {
        pagina: Some(-4),
        por_pagina: Some(100_000),
        ..Default::default()
    })
    .unwrap();
    assert_eq!((c.pagina, c.por_pagina), (1, MAX_POR_PAGINA));
    assert_eq!(paginas(0, 25), 1);
    assert_eq!(paginas(25, 25), 1);
    assert_eq!(paginas(26, 25), 2);
}

#[test]
fn texto_en_minusculas_y_orden_por_defecto() {
    let c = normalizar_consulta(&FiltroBlisteres {
        texto: Some("  ANA ".into()),
        ..Default::default()
    })
    .unwrap();
    assert_eq!(c.texto.as_deref(), Some("ana"));
    assert_eq!(c.orden, ColumnaOrden::FechaInicio);
    let o: ColumnaOrden = serde_json::from_str("\"fechaPreparacion\"").unwrap();
    assert_eq!(o, ColumnaOrden::FechaPreparacion);
    assert!(serde_json::from_str::<ColumnaOrden>("\"p.id; DROP\"").is_err());
}

#[test]
fn las_alertas_de_todos_los_lotes_y_las_de_un_lote_sin_cn_tambien_salen_al_buscar() {
    let con_cn = preparar_busqueda("L-01", Some("712729")).unwrap();
    let sin_cn = preparar_busqueda("L-01", None).unwrap();
    // (cn, lote) de la alerta, ¿con CN buscado?, ¿sin CN y con una caja de 712729 encontrada?, ¿sin CN ni cajas?
    for (cn, lote, a, b, c) in [
        (Some("712729"), Some("l1"), true, true, true),
        (None, Some("L 01"), true, true, true),
        (Some("712729"), None, true, true, false),
        (Some("600005"), Some("L1"), false, true, true),
        (Some("600005"), None, false, false, false),
        (Some("712729"), Some("L2"), false, false, false),
        (None, Some("L2"), false, false, false),
        (None, None, false, false, false),
    ] {
        assert_eq!(
            alerta_afecta(&con_cn, cn, lote, &["712729"]),
            a,
            "{cn:?} {lote:?} con CN"
        );
        assert_eq!(
            alerta_afecta(&sin_cn, cn, lote, &["712729"]),
            b,
            "{cn:?} {lote:?} sin CN"
        );
        assert_eq!(
            alerta_afecta(&sin_cn, cn, lote, &[]),
            c,
            "{cn:?} {lote:?} sin cajas"
        );
    }
}
