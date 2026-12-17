//! Traducción de `tests/etiquetas-hoja.test.ts` (mismas aserciones; una prueba por cada `test(...)`).
//!
//! No se traduce la parte que probaba el antiguo `src/principal/impresion.ts` (`argumentosPdf`: el tamaño de página del
//! PDF en pulgadas). No es dominio: la impresión se rehace en la capa Tauri y su prueba irá allí.

use regex::Regex;
use serde_json::{json, Value};

use crate::etiquetas::{
    renderizar_etiqueta, validar_plantilla, ModoTabla, ResultadoRender, TipoBloque, A4_ALTO_MM,
    A4_ANCHO_MM,
};
use crate::etiquetas_hoja::*;

// Datos ficticios
fn datos() -> Value {
    json!({
        "farmacia": { "nombre": "Farmacia de Prueba", "telefono": "000000000" }, "paciente": { "nombre_completo": "Paciente Ficticio" },
        "preparacion": { "id_publico": "ABC123", "caducidad": "2026-12-01" }, "periodo": { "inicio": "2026-11-01", "fin": "2026-11-14" },
        "prep": { "iniciales": "AA" }, "val": { "iniciales": "BB" }, "aparte": [],
        "tomas": [{ "fecha": "2026-11-01", "momentoNombre": "Desayuno", "medicamentos": [{ "nombre": "Medicamento Uno", "unidades": 1, "lote": "L1", "caducidad": "2028-05" }] }],
        "unidadesEsperadas": 1,
    })
}

fn cfg() -> ConfigImpresion {
    config_impresion_por_defecto()
}
fn con_modo(m: ModoImpresion) -> ConfigImpresion {
    ConfigImpresion { modo: m, ..cfg() }
}
fn con_rollo(ancho_mm: f64, alto_mm: f64) -> ConfigImpresion {
    ConfigImpresion {
        rollo: TamanoEtiqueta { ancho_mm, alto_mm },
        ..cfg()
    }
}
fn con_ajuste(escala_pct: f64, dx_mm: f64, dy_mm: f64) -> ConfigImpresion {
    ConfigImpresion {
        modo: ModoImpresion::Ajustable,
        ajustable: Ajuste {
            escala_pct,
            dx_mm,
            dy_mm,
        },
        ..cfg()
    }
}
fn hoja_con(r: &RejillaHoja, fila: f64, columna: f64) -> HojaImpresion {
    HojaImpresion {
        rejilla: r.clone(),
        primera_libre: PosicionLibre { fila, columna },
    }
}
fn etiqueta_para(ancho: f64, alto: f64) -> ResultadoRender {
    renderizar_etiqueta(&plantilla_para_tamano(ancho, alto), &datos())
}
fn pl(fila: f64, columna: f64) -> PosicionLibre {
    PosicionLibre { fila, columna }
}
fn v<T: serde::Serialize>(x: &T) -> Value {
    serde_json::to_value(x).unwrap()
}
/// `{ ...objeto, clave: valor }` sobre el JSON.
fn con(x: &Value, clave: &str, valor: Value) -> Value {
    let mut y = x.clone();
    y[clave] = valor;
    y
}
fn re(patron: &str) -> Regex {
    Regex::new(patron).unwrap()
}
fn cuenta(html: &str, patron: &str) -> usize {
    re(patron).find_iter(html).count()
}
fn algun(lista: &[String], patron: &str) -> bool {
    let r = re(patron);
    lista.iter().any(|x| r.is_match(x))
}

#[test]
fn las_plantillas_de_hoja_son_validas_caben_en_el_folio_y_no_llevan_marcas_comerciales() {
    let ps = plantillas_hoja();
    assert_eq!(
        ps.iter().map(|p| p.nombre.as_str()).collect::<Vec<_>>(),
        vec![
            "3×7 · 63,5×38,1 mm",
            "2×7 · 99,1×38,1 mm",
            "2×4 · 99,1×67,7 mm",
            "3×8 · 70×36 mm"
        ]
    );
    let marcas = re(r"(?i)avery|apli|herma|zweckform|dymo|brother");
    for p in &ps {
        assert_eq!(
            validar_rejilla(&v(&p.rejilla)),
            Vec::<String>::new(),
            "{}",
            p.nombre
        );
        assert!(!marcas.is_match(&p.nombre));
    }
}

#[test]
fn validar_rejilla_rechaza_lo_que_no_cabe_en_el_a4_y_lo_absurdo() {
    let r = v(&plantillas_hoja()[0].rejilla);
    assert!(algun(
        &validar_rejilla(&con(&r, "columnas", json!(4))),
        "no cabe en el folio.*ancho"
    ));
    assert!(algun(
        &validar_rejilla(&con(&r, "filas", json!(8))),
        "no cabe en el folio.*alto"
    ));
    assert!(!validar_rejilla(&con(&r, "margenIzqMm", json!(20))).is_empty());
    assert!(!validar_rejilla(&con(&r, "anchoMm", json!(0))).is_empty());
    assert!(!validar_rejilla(&con(&r, "columnas", json!(2.5))).is_empty());
    assert!(!validar_rejilla(&con(&r, "separacionVMm", json!(-1))).is_empty());
    assert!(!validar_rejilla(&con(&r, "filas", json!(f64::NAN))).is_empty());
    assert!(!validar_rejilla(&Value::Null).is_empty());
    // justo al límite sí cabe (3×70 = 210)
    let r3 = v(&plantillas_hoja()[3].rejilla);
    assert_eq!(validar_rejilla(&r3), Vec::<String>::new());
    assert!(!validar_rejilla(&con(&r3, "margenIzqMm", json!(0.5))).is_empty());
}

#[test]
fn posiciones_de_la_rejilla_3x7_en_mm() {
    let p = posiciones_hoja(&plantillas_hoja()[0].rejilla);
    let pos = |fila, columna, x_mm, y_mm| PosicionHoja {
        fila,
        columna,
        x_mm,
        y_mm,
    };
    assert_eq!(p.len(), 21);
    assert_eq!(p[0], pos(1.0, 1.0, 7.2, 15.15));
    assert_eq!(p[1], pos(1.0, 2.0, 73.2, 15.15)); // 7,2 + 63,5 + 2,5
    assert_eq!(p[3], pos(2.0, 1.0, 7.2, 53.25)); // 15,15 + 38,1
    assert_eq!(p[20], pos(7.0, 3.0, 139.2, 243.75));
}

#[test]
fn reparto_en_hojas_respeta_la_primera_libre_y_pasa_a_una_hoja_nueva_desde_el_hueco_1() {
    let r = plantillas_hoja()[0].rejilla.clone(); // 21 huecos
    let pares = |h: &[PosicionHoja]| h.iter().map(|x| (x.fila, x.columna)).collect::<Vec<_>>();
    let a = repartir_en_hojas(&r, &pl(7.0, 2.0), 4.0); // quedan 2 en la primera (7,2 y 7,3)
    assert_eq!(a.hojas.len(), 2);
    assert_eq!(pares(&a.hojas[0]), vec![(7.0, 2.0), (7.0, 3.0)]);
    assert_eq!(pares(&a.hojas[1]), vec![(1.0, 1.0), (1.0, 2.0)]);
    assert_eq!(a.siguiente, pl(1.0, 3.0));
    let b = repartir_en_hojas(&r, &pl(1.0, 1.0), 21.0); // hoja justa: la siguiente empieza en una hoja nueva
    assert_eq!(b.hojas.len(), 1);
    assert_eq!(b.siguiente, pl(1.0, 1.0));
    assert_eq!(
        siguiente_posicion_libre(&r, &pl(2.0, 3.0), 1.0),
        pl(3.0, 1.0)
    );
    assert_eq!(
        siguiente_posicion_libre(&r, &pl(1.0, 1.0), 0.0),
        pl(1.0, 1.0)
    );
    assert_eq!(libres_desde(&r, &pl(7.0, 3.0)), 1.0);
    assert_eq!(libres_desde(&r, &pl(1.0, 1.0)), huecos_por_hoja(&r));
    assert_eq!(repartir_en_hojas(&r, &pl(1.0, 1.0), 0.0).hojas.len(), 0);
}

#[test]
fn configuracion_validar_y_normalizar_lo_corrupto_vuelve_a_valores_seguros() {
    let d = config_impresion_por_defecto();
    let dv = v(&d);
    assert_eq!(validar_config_impresion(&dv), Vec::<String>::new());
    assert!(!validar_config_impresion(&con(&dv, "modo", json!("otro"))).is_empty());
    assert!(!validar_config_impresion(&con(
        &dv,
        "ajustable",
        json!({ "escalaPct": 24, "dxMm": 0, "dyMm": 0 })
    ))
    .is_empty());
    assert!(!validar_config_impresion(&con(
        &dv,
        "hoja",
        con(
            &dv["hoja"],
            "primeraLibre",
            json!({ "fila": 8, "columna": 1 })
        )
    ))
    .is_empty());
    assert!(
        !validar_config_impresion(&con(&dv, "rollo", json!({ "anchoMm": 5, "altoMm": 40 })))
            .is_empty()
    );
    // `undefined` no existe en JSON: su equivalente por el puente es null.
    assert_eq!(normalizar_config_impresion(&Value::Null), d);
    assert_eq!(normalizar_config_impresion(&json!("basura")), d);
    let hoja = con(
        &v(&plantillas_hoja()[2].rejilla),
        "primeraLibre",
        json!({ "fila": 9, "columna": 1 }),
    );
    let n = normalizar_config_impresion(&json!({
        "modo": "hoja", "rollo": { "anchoMm": 60, "altoMm": 40 }, "hoja": hoja,
        "ajustable": { "escalaPct": 500, "dxMm": 0, "dyMm": 0 },
    }));
    assert_eq!(n.modo, ModoImpresion::Hoja);
    assert_eq!(
        n.rollo,
        TamanoEtiqueta {
            ancho_mm: 60.0,
            alto_mm: 40.0
        }
    );
    assert_eq!(n.hoja.rejilla.columnas, 2.0);
    assert_eq!(n.hoja.primera_libre, pl(1.0, 1.0)); // la fila 9 no existe en 2×4
    assert_eq!(n.ajustable, d.ajustable);
}

#[test]
fn escala_25_200_desplazamiento_acotado() {
    for e in [25.0, 100.0, 200.0] {
        assert_eq!(
            validar_ajustable(&json!({ "escalaPct": e, "dxMm": 0, "dyMm": 0 })),
            Vec::<String>::new()
        );
    }
    for e in [json!(24.9), json!(201), json!(f64::NAN), json!("100")] {
        assert!(
            !validar_ajustable(&json!({ "escalaPct": e, "dxMm": 0, "dyMm": 0 })).is_empty(),
            "{e}"
        );
    }
    assert!(!validar_ajustable(&json!({ "escalaPct": 100, "dxMm": 101, "dyMm": 0 })).is_empty());
    assert_eq!(
        validar_rollo(&json!({ "anchoMm": 100, "altoMm": 150 })),
        Vec::<String>::new()
    );
    assert!(!validar_rollo(&json!({ "anchoMm": 301, "altoMm": 150 })).is_empty());
}

#[test]
fn modo_a_rollo_una_etiqueta_por_copia_pagina_del_tamano_del_rollo() {
    let e = etiqueta_para(100.0, 150.0);
    assert!(e.imprimible);
    let c = componer_impresion(
        &e.html,
        &con_modo(ModoImpresion::Rollo),
        ModoImpresion::Rollo,
        3.0,
    );
    assert_eq!(c.problemas, Vec::<String>::new());
    assert_eq!(c.paginas, 3);
    assert_eq!(c.etiquetas, 3);
    assert_eq!((c.ancho_mm, c.alto_mm), (100.0, 150.0));
    assert!(c.html.contains("@page{size:100mm 150mm;margin:0}"));
    assert_eq!(cuenta(&c.html, r#"<section class="pg">"#), 3);
    // (argumentosPdf: capa de impresión, no dominio; ver cabecera del fichero)
    // rollo de otro tamaño: la etiqueta se compone para ese espacio y se acepta
    let e2 = etiqueta_para(60.0, 40.0);
    let c2 = componer_impresion(
        &e2.html,
        &ConfigImpresion {
            modo: ModoImpresion::Rollo,
            ..con_rollo(60.0, 40.0)
        },
        ModoImpresion::Rollo,
        1.0,
    );
    assert_eq!(c2.problemas, Vec::<String>::new());
    assert_eq!((c2.ancho_mm, c2.alto_mm), (60.0, 40.0));
}

#[test]
fn una_etiqueta_que_no_tiene_el_tamano_de_su_rollo_o_de_su_celda_no_se_coloca() {
    let e = etiqueta_para(100.0, 150.0);
    let r = componer_impresion(&e.html, &con_rollo(60.0, 40.0), ModoImpresion::Rollo, 1.0);
    assert_eq!(r.html, "");
    assert!(algun(&r.problemas, "no tiene el tamaño del rollo"));
    let h = componer_impresion(&e.html, &cfg(), ModoImpresion::Hoja, 1.0);
    assert_eq!(h.html, "");
    assert!(algun(
        &h.problemas,
        "no tiene el tamaño de la etiqueta de la hoja"
    ));
}

#[test]
fn modo_b_hoja_las_etiquetas_van_en_las_posiciones_calculadas_en_mm_saltando_las_usadas() {
    let r = plantillas_hoja()[0].rejilla.clone();
    let e = etiqueta_para(r.ancho_mm, r.alto_mm);
    let config = ConfigImpresion {
        modo: ModoImpresion::Hoja,
        hoja: hoja_con(&r, 2.0, 3.0),
        ..cfg()
    };
    let c = componer_impresion(&e.html, &config, ModoImpresion::Hoja, 3.0);
    assert_eq!(c.problemas, Vec::<String>::new());
    assert_eq!((c.ancho_mm, c.alto_mm), (A4_ANCHO_MM, A4_ALTO_MM));
    assert!(c.html.contains("@page{size:210mm 297mm;margin:0}"));
    let celdas: Vec<Vec<f64>> = re(r#"<div class="cel" data-fila="(\d+)" data-columna="(\d+)" style="left:([\d.]+)mm;top:([\d.]+)mm;width:([\d.]+)mm;height:([\d.]+)mm">"#)
        .captures_iter(&c.html)
        .map(|m| (1..=6).map(|i| m[i].parse().unwrap()).collect())
        .collect();
    assert_eq!(
        celdas,
        vec![
            vec![2.0, 3.0, 139.2, 53.25, 63.5, 38.1],
            vec![3.0, 1.0, 7.2, 91.35, 63.5, 38.1],
            vec![3.0, 2.0, 73.2, 91.35, 63.5, 38.1]
        ]
    );
    assert_eq!(c.siguiente, Some(pl(3.0, 3.0)));
    // las posiciones usadas (fila 1 y fila 2, columnas 1-2) no llevan etiqueta
    assert!(!celdas
        .iter()
        .any(|x| x[0] == 1.0 || (x[0] == 2.0 && x[1] < 3.0)));
    // más copias que huecos: segunda hoja
    let d = componer_impresion(&e.html, &config, ModoImpresion::Hoja, 21.0);
    assert_eq!(d.paginas, 2);
    assert_eq!(cuenta(&d.html, r#"<div class="cel""#), 21);
    assert_eq!(d.etiquetas, 21);
}

#[test]
fn modo_b_copias_fuera_de_rango_o_rejilla_que_no_cabe_no_se_genera_nada() {
    let r = plantillas_hoja()[0].rejilla.clone();
    let e = etiqueta_para(r.ancho_mm, r.alto_mm);
    let hoja = con_modo(ModoImpresion::Hoja);
    assert_eq!(
        componer_impresion(&e.html, &hoja, ModoImpresion::Hoja, 0.0).html,
        ""
    );
    assert_eq!(
        componer_impresion(&e.html, &hoja, ModoImpresion::Hoja, 101.0).html,
        ""
    );
    assert_eq!(
        componer_impresion(&e.html, &hoja, ModoImpresion::Hoja, 1.5).html,
        ""
    );
    let mala = ConfigImpresion {
        modo: ModoImpresion::Hoja,
        hoja: hoja_con(
            &RejillaHoja {
                columnas: 4.0,
                ..r.clone()
            },
            1.0,
            1.0,
        ),
        ..cfg()
    };
    assert_eq!(
        componer_impresion(&e.html, &mala, ModoImpresion::Hoja, 1.0).html,
        ""
    );
}

#[test]
fn modo_c_ajustable_escala_y_desplazamiento_en_la_pagina_a4() {
    let e = etiqueta_para(100.0, 150.0);
    let c = componer_impresion(
        &e.html,
        &con_ajuste(50.0, 12.5, 8.0),
        ModoImpresion::Ajustable,
        1.0,
    );
    assert_eq!(c.problemas, Vec::<String>::new());
    assert!(
        re(r"left:12.5mm;top:8mm;width:100mm;height:150mm;transform:scale\(0.5\)")
            .is_match(&c.html)
    );
    assert_eq!((c.ancho_mm, c.alto_mm), (210.0, 297.0));
    assert_eq!(c.paginas, 1);
    assert!(algun(&c.avisos, "Escala del 50 %"));
    let grande = componer_impresion(
        &e.html,
        &con_ajuste(100.0, 0.0, 0.0),
        ModoImpresion::Ajustable,
        1.0,
    );
    assert_eq!(grande.avisos, Vec::<String>::new());
}

#[test]
fn modo_c_si_la_etiqueta_se_saldria_de_la_hoja_no_se_imprime() {
    let e = etiqueta_para(100.0, 150.0);
    let a = |escala, dx, dy| {
        componer_impresion(
            &e.html,
            &con_ajuste(escala, dx, dy),
            ModoImpresion::Ajustable,
            1.0,
        )
    };
    assert!(!algun(&a(200.0, 0.0, 0.0).problemas, "derecha")); // 200 mm de ancho cabe; 300 mm de alto no
    assert!(algun(&a(200.0, 11.0, 0.0).problemas, "derecha"));
    assert!(algun(&a(200.0, 0.0, 0.0).problemas, "abajo"));
    assert!(algun(&a(150.0, 61.0, 0.0).problemas, "derecha"));
    assert!(algun(&a(100.0, -1.0, 0.0).problemas, "izquierda"));
    assert!(algun(&a(100.0, 0.0, -1.0).problemas, "arriba"));
    assert_eq!(a(150.0, 61.0, 0.0).html, "");
    assert_eq!(a(140.0, 70.0, 87.0).problemas, Vec::<String>::new()); // 70+140 = 210 y 87+210 = 297: justo
    assert!(algun(&a(100.0, 101.0, 0.0).problemas, "desplazamiento"));
    assert_eq!(a(24.0, 0.0, 0.0).html, "");
}

#[test]
fn la_marca_de_agua_de_un_borrador_pasa_a_todos_los_modos() {
    let e = etiqueta_para(100.0, 150.0);
    let con_marca = e
        .html
        .replacen(
            "</head>",
            "<style>.marca-agua{position:fixed}</style></head>",
            1,
        )
        .replacen(
            "</body>",
            "<div class=\"marca-agua\">SIN VALIDAR</div></body>",
            1,
        );
    let p = partes_documento(&con_marca).unwrap();
    assert_eq!(
        p.marca.as_deref(),
        Some("<div class=\"marca-agua\">SIN VALIDAR</div>")
    );
    assert!(!p.etiqueta.contains("marca-agua"));
    for m in [ModoImpresion::Rollo, ModoImpresion::Ajustable] {
        let c = componer_impresion(&con_marca, &cfg(), m, 1.0);
        assert_eq!(cuenta(&c.html, r#"class="marca-agua""#), 1, "{m:?}");
    }
}

#[test]
fn hoja_de_prueba_sin_datos_del_tamano_de_la_impresion_real_y_con_la_rejilla_marcada() {
    let r = plantillas_hoja()[0].rejilla.clone();
    let h = hoja_de_prueba(
        &ConfigImpresion {
            modo: ModoImpresion::Hoja,
            hoja: hoja_con(&r, 1.0, 3.0),
            ..cfg()
        },
        ModoImpresion::Hoja,
    );
    assert_eq!(h.problemas, Vec::<String>::new());
    assert_eq!((h.ancho_mm, h.alto_mm), (210.0, 297.0));
    assert_eq!(cuenta(&h.html, r#"class="r( u)?" style="left"#), 21);
    assert_eq!(cuenta(&h.html, " · usada"), 2);
    assert!(h.html.contains("1,3 · primera libre"));
    assert!(h
        .html
        .contains("left:7.2mm;top:15.15mm;width:63.5mm;height:38.1mm"));
    let rollo = hoja_de_prueba(&con_rollo(60.0, 40.0), ModoImpresion::Rollo);
    assert_eq!((rollo.ancho_mm, rollo.alto_mm), (60.0, 40.0));
    assert!(rollo.html.contains("Prueba · 60×40 mm"));
    let aj = hoja_de_prueba(&con_ajuste(80.0, 5.0, 6.0), ModoImpresion::Ajustable);
    assert!(aj.html.contains("left:5mm;top:6mm;width:80mm;height:120mm"));
    assert!(aj.html.contains("Escala 80 % · X 5 mm · Y 6 mm"));
    assert_eq!(
        hoja_de_prueba(&con_ajuste(200.0, 0.0, 0.0), ModoImpresion::Ajustable).html,
        ""
    );
    let mala = ConfigImpresion {
        hoja: hoja_con(
            &RejillaHoja {
                columnas: 4.0,
                ..r.clone()
            },
            1.0,
            1.0,
        ),
        ..cfg()
    };
    assert_eq!(hoja_de_prueba(&mala, ModoImpresion::Hoja).html, "");
    let sin_datos = re("Paciente|Farmacia");
    for x in [&h, &rollo, &aj] {
        assert!(!sin_datos.is_match(&x.html));
    }
}

#[test]
fn tamano_de_etiqueta_que_se_pide_al_servicio_segun_el_modo() {
    let t = |a, b| TamanoEtiqueta {
        ancho_mm: a,
        alto_mm: b,
    };
    assert_eq!(
        tamano_de_etiqueta(&con_rollo(62.0, 29.0), ModoImpresion::Rollo),
        t(62.0, 29.0)
    );
    assert_eq!(
        tamano_de_etiqueta(&cfg(), ModoImpresion::Hoja),
        t(63.5, 38.1)
    );
    assert_eq!(
        tamano_de_etiqueta(&cfg(), ModoImpresion::Ajustable),
        t(100.0, 150.0)
    );
}

#[test]
fn plantilla_para_otro_tamano_valida_codigo_cuadrado_y_el_estandar_no_cambia() {
    // serde_json escribe 94.0 como «94.0»: contiene «"w":94» igual que el JSON de TS.
    assert!(serde_json::to_string(&plantilla_para_tamano(100.0, 150.0))
        .unwrap()
        .contains("\"w\":94"));
    for (w, h) in [
        (63.5, 38.1),
        (99.1, 67.7),
        (70.0, 36.0),
        (60.0, 40.0),
        (150.0, 100.0),
    ] {
        let p = plantilla_para_tamano(w, h);
        assert_eq!(validar_plantilla(&v(&p)), Vec::<String>::new(), "{w}×{h}");
        let cod = p
            .bloques
            .iter()
            .find(|b| b.tipo == TipoBloque::Codigo)
            .unwrap();
        assert_eq!(cod.w, cod.h);
        assert!(p
            .bloques
            .iter()
            .any(|b| b.tipo == TipoBloque::TablaTomas && b.modo == Some(ModoTabla::Auto)));
    }
}

#[test]
fn una_etiqueta_que_no_cabe_en_una_celda_pequena_no_es_imprimible() {
    let tomas: Vec<Value> = (1..=14)
        .map(|i| {
            json!({ "fecha": format!("2026-11-{i:02}"), "momentoNombre": "Desayuno",
                "medicamentos": [{ "nombre": "Medicamento Con Nombre Largo 850 mg", "unidades": 1, "lote": "LOTE-123", "caducidad": "2028-05" }] })
        })
        .collect();
    let mut muchas = datos();
    muchas["tomas"] = json!(tomas);
    muchas["unidadesEsperadas"] = json!(14);
    let r = renderizar_etiqueta(&plantilla_para_tamano(63.5, 38.1), &muchas);
    assert!(!r.imprimible);
    assert!(algun(&r.problemas, "no cabe"));
}

// ── Añadida en la migración: en el TS, una rejilla sin huecos o un número de copias infinito dejaban
// `repartirEnHojas` en un bucle infinito. Ahora termina y no reparte nada.
#[test]
fn reparto_sin_huecos_o_con_copias_infinitas_termina_sin_hojas() {
    let mut vacia = plantillas_hoja()[0].rejilla.clone();
    vacia.columnas = 0.0;
    assert_eq!(repartir_en_hojas(&vacia, &pl(1.0, 1.0), 3.0).hojas.len(), 0);
    let r = plantillas_hoja()[0].rejilla.clone();
    assert_eq!(
        repartir_en_hojas(&r, &pl(1.0, 1.0), f64::INFINITY)
            .hojas
            .len(),
        0
    );
}
