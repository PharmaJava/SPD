//! Traducción de `tests/etiquetas.test.ts` (mismas aserciones; una prueba por cada `test(...)`).

use regex::Regex;
use serde_json::{json, Value};

use crate::etiquetas::*;

fn plancha_base() -> Plancha {
    Plancha {
        filas: 7.0,
        columnas: 2.0,
        ancho_etiqueta_mm: 99.1,
        alto_etiqueta_mm: 38.1,
        margen_sup_mm: 15.1,
        margen_izq_mm: 4.65,
        paso_h_mm: 101.6,
        paso_v_mm: 38.1,
        primera_libre: Some(1.0),
    }
}

fn con_primera(p: f64) -> Plancha {
    Plancha {
        primera_libre: Some(p),
        ..plancha_base()
    }
}

fn datos() -> Value {
    json!({
        "farmacia": { "nombre": "Farmacia Ñandú", "telefono": "954 000 000", "direccion": "C/ Sierpes 1" },
        "paciente": { "nombre_completo": "María Peña Núñez", "id_corto": "MPN-01" },
        "preparacion": { "id_publico": "SPD-8F3K", "caducidad": "2026-12-01" },
        "periodo": { "inicio": "2026-11-02", "fin": "2026-11-29" },
        "prep": { "iniciales": "AB" }, "val": { "iniciales": "CD" },
        "tomas": [{ "fecha": "2026-11-02", "momentoNombre": "Desayuno", "medicamentos": [{ "nombre": "Enalapril 5 mg", "unidades": 1, "lote": "L123", "caducidad": "2027-05" }] }],
        "aparte": ["Insulina"],
        // Lo que espera la pauta (como lo pasa el servicio): sin esto la etiqueta no es imprimible.
        "unidadesEsperadas": 1,
    })
}

/// `{ ...DATOS, clave: valor }`.
fn datos_con(clave: &str, valor: Value) -> Value {
    let mut d = datos();
    d[clave] = valor;
    d
}

fn texto(x: f64, y: f64, w: f64, h: f64, c: &str) -> Bloque {
    Bloque {
        contenido: Some(c.into()),
        ..Bloque::nuevo(TipoBloque::Texto, x, y, w, h)
    }
}

fn plantilla() -> Plantilla {
    Plantilla {
        pagina: Pagina {
            ancho_mm: 100.0,
            alto_mm: 150.0,
            orientacion: Some(Orientacion::Vertical),
        },
        plancha: None,
        margenes_mm: [3.0, 3.0, 3.0, 3.0],
        fuente_base_pt: 7.0,
        formato_es: None,
        exigir_descripcion: None,
        fecha_corta: None,
        bloques: vec![
            Bloque {
                negrita: Some(true),
                ..texto(0.0, 0.0, 94.0, 8.0, "{{farmacia.nombre}} · {{farmacia.telefono}}")
            },
            Bloque {
                tam_pt: Some(10.0),
                ..texto(0.0, 9.0, 94.0, 6.0, "{{paciente.nombre_completo}}")
            },
            Bloque {
                columnas: Some(
                    ["medicamento", "descripcion", "momentos", "lote_caducidad"]
                        .map(String::from)
                        .to_vec(),
                ),
                ..Bloque::nuevo(TipoBloque::TablaTomas, 0.0, 16.0, 94.0, 80.0)
            },
            Bloque::nuevo(TipoBloque::Aparte, 0.0, 98.0, 70.0, 20.0),
            Bloque {
                simbologia: Some(Simbologia::Qrcode),
                contenido: Some("{{preparacion.id_publico}}".into()),
                ..Bloque::nuevo(TipoBloque::Codigo, 74.0, 98.0, 20.0, 20.0)
            },
            texto(
                0.0,
                120.0,
                94.0,
                20.0,
                "Del {{periodo.inicio}} al {{periodo.fin}} · Caduca {{preparacion.caducidad}} · Prep. {{prep.iniciales}} / Val. {{val.iniciales}}",
            ),
        ],
    }
}

fn plantilla_plancha() -> Plantilla {
    Plantilla {
        pagina: Pagina {
            ancho_mm: 99.1,
            alto_mm: 38.1,
            orientacion: None,
        },
        plancha: Some(plancha_base()),
        margenes_mm: [1.0, 1.0, 1.0, 1.0],
        fuente_base_pt: 7.0,
        formato_es: None,
        exigir_descripcion: None,
        fecha_corta: None,
        bloques: vec![texto(0.0, 0.0, 97.0, 10.0, "{{paciente.nombre_completo}}")],
    }
}

fn v(p: &Plantilla) -> Value {
    serde_json::to_value(p).unwrap()
}

fn re(patron: &str) -> Regex {
    Regex::new(patron).unwrap()
}

fn algun(lista: &[String], patron: &str) -> bool {
    let r = re(patron);
    lista.iter().any(|x| r.is_match(x))
}

fn pos(fila: f64, columna: f64, x_mm: f64, y_mm: f64) -> PosicionPlancha {
    PosicionPlancha {
        fila,
        columna,
        x_mm,
        y_mm,
    }
}

// ── plancha ──────────────────────────────────────────────

#[test]
fn plancha_2x7_14_posiciones_y_coordenadas_exactas() {
    let p = posiciones_plancha(&plancha_base(), false);
    assert_eq!(p.len(), 14);
    assert_eq!(p[0], pos(1.0, 1.0, 4.65, 15.1));
    assert_eq!(p[1], pos(1.0, 2.0, 106.25, 15.1));
    assert_eq!(p[2], pos(2.0, 1.0, 4.65, 53.2));
    assert_eq!(p[13], pos(7.0, 2.0, 106.25, 243.7));
}

#[test]
fn plancha_el_orden_es_por_filas() {
    let p = posiciones_plancha(&plancha_base(), false);
    let pares: Vec<(f64, f64)> = p[..4].iter().map(|x| (x.fila, x.columna)).collect();
    assert_eq!(pares, vec![(1.0, 1.0), (1.0, 2.0), (2.0, 1.0), (2.0, 2.0)]);
}

#[test]
fn primera_libre_salta_los_huecos_ya_usados() {
    let p = posiciones_plancha(&con_primera(4.0), false);
    assert_eq!(p.len(), 11);
    assert_eq!((p[0].fila, p[0].columna), (2.0, 2.0));
}

#[test]
fn primera_libre_en_el_ultimo_hueco_deja_uno() {
    let p = posiciones_plancha(&con_primera(14.0), false);
    assert_eq!(p.len(), 1);
    assert_eq!((p[0].fila, p[0].columna), (7.0, 2.0));
}

#[test]
fn todas_true_ignora_primera_libre() {
    assert_eq!(posiciones_plancha(&con_primera(10.0), true).len(), 14);
}

#[test]
fn sin_primera_libre_se_empieza_en_el_hueco_1() {
    let sin = Plancha {
        primera_libre: None,
        ..plancha_base()
    };
    assert_eq!(posiciones_plancha(&sin, false).len(), 14);
}

#[test]
fn renderizar_plancha_una_etiqueta_en_el_hueco_primera_libre() {
    // La plantilla de plancha no tiene bloque de tomas: no se comprueban unidades (no se pasan).
    let mut d = datos();
    d.as_object_mut().unwrap().remove("unidadesEsperadas");
    let r = renderizar_plancha(&plantilla_plancha(), &[d], &con_primera(3.0));
    assert_eq!(r.hojas, 1);
    assert_eq!(r.etiquetas, 1);
    assert!(re(r"left:4\.65mm;top:53\.2mm;").is_match(&r.html));
    assert!(!re(r"left:4\.65mm;top:15\.1mm").is_match(&r.html));
    assert!(r.imprimible);
}

#[test]
fn renderizar_plancha_pagina_en_hojas_14_huecos_1a_con_primera_libre_13() {
    let lista = vec![datos(); 4];
    let r = renderizar_plancha(&plantilla_plancha(), &lista, &con_primera(13.0));
    // la 1ª hoja admite 2; las otras 2 pasan a la hoja siguiente, desde el hueco 1
    assert_eq!(r.hojas, 2);
    let hojas: Vec<&str> = r.html.split("<section class=\"hoja\">").skip(1).collect();
    assert_eq!(hojas[0].split("class=\"etq\"").count() - 1, 2);
    assert_eq!(hojas[1].split("class=\"etq\"").count() - 1, 2);
    assert!(re(r"left:4\.65mm;top:15\.1mm").is_match(hojas[1]));
}

#[test]
fn renderizar_plancha_mas_de_14_etiquetas_2_hojas() {
    let r = renderizar_plancha(&plantilla_plancha(), &vec![datos(); 15], &plancha_base());
    assert_eq!(r.hojas, 2);
    assert_eq!(r.etiquetas, 15);
}

#[test]
fn renderizar_plancha_page_a4() {
    let r = renderizar_plancha(&plantilla_plancha(), &[datos()], &plancha_base());
    assert!(re(r"@page\{size:210mm 297mm;margin:0\}").is_match(&r.html));
}

#[test]
fn renderizar_plancha_una_etiqueta_con_dato_faltante_bloquea_toda_la_plancha() {
    let r = renderizar_plancha(
        &plantilla_plancha(),
        &[datos(), datos_con("paciente", json!({}))],
        &plancha_base(),
    );
    assert!(!r.imprimible);
    assert_eq!(r.faltan, vec!["paciente.nombre_completo"]);
    assert!(r.problemas.iter().any(|p| p.starts_with("Etiqueta 2:")));
}

#[test]
fn renderizar_plancha_lista_vacia_no_es_imprimible() {
    let r = renderizar_plancha(&plantilla_plancha(), &[], &plancha_base());
    assert!(!r.imprimible);
    assert_eq!(r.hojas, 0);
}

#[test]
fn renderizar_plancha_plancha_que_no_cabe_en_a4_se_rechaza() {
    let p = Plancha {
        filas: 8.0,
        ..plancha_base()
    };
    let r = renderizar_plancha(&plantilla_plancha(), &[datos()], &p);
    assert!(!r.imprimible);
    assert!(algun(&r.problemas, "no caben en A4"));
}

// ── validación ───────────────────────────────────────────

#[test]
fn plantilla_de_ejemplo_del_doc_07_es_valida_y_sin_solapes() {
    assert_eq!(validar_plantilla(&v(&plantilla())), Vec::<String>::new());
    assert_eq!(avisos_plantilla(&v(&plantilla())), Vec::<String>::new());
}

#[test]
fn validar_no_es_objeto() {
    assert!(!validar_plantilla(&Value::Null).is_empty());
    assert!(!validar_plantilla(&json!("x")).is_empty());
    assert!(!validar_plantilla(&json!([])).is_empty());
}

#[test]
fn validar_dimensiones_menores_o_iguales_a_0() {
    let mut p = plantilla();
    p.pagina.ancho_mm = 0.0;
    assert!(algun(&validar_plantilla(&v(&p)), "ancho_mm"));
    let mut q = plantilla();
    q.pagina.alto_mm = -5.0;
    assert!(algun(&validar_plantilla(&v(&q)), "alto_mm"));
}

#[test]
fn validar_fuente_base_invalida() {
    let mut p = plantilla();
    p.fuente_base_pt = 0.0;
    assert!(algun(&validar_plantilla(&v(&p)), "fuente_base_pt"));
}

#[test]
fn validar_margenes_que_no_dejan_area_util() {
    let mut p = plantilla();
    p.margenes_mm = [3.0, 50.0, 3.0, 50.0];
    assert!(algun(&validar_plantilla(&v(&p)), "área útil"));
}

#[test]
fn validar_margenes_mal_formados() {
    let mut p = v(&plantilla());
    p["margenes_mm"] = json!([3, 3]);
    assert!(algun(&validar_plantilla(&p), "margenes_mm"));
}

#[test]
fn validar_bloque_fuera_de_la_pagina_por_la_derecha() {
    let mut p = plantilla();
    p.bloques[0].w = 95.0;
    assert!(algun(&validar_plantilla(&v(&p)), "derecha"));
}

#[test]
fn validar_bloque_fuera_de_la_pagina_por_abajo() {
    let mut p = plantilla();
    p.bloques[5].h = 25.0;
    assert!(algun(&validar_plantilla(&v(&p)), "abajo"));
}

#[test]
fn validar_bloque_que_justo_llega_al_borde_es_valido() {
    let mut p = plantilla();
    p.bloques[5].h = 24.0;
    assert_eq!(validar_plantilla(&v(&p)), Vec::<String>::new());
}

#[test]
fn validar_tipo_de_bloque_desconocido() {
    let mut p = v(&plantilla());
    p["bloques"][0]["tipo"] = json!("imagen");
    assert!(algun(&validar_plantilla(&p), "tipo desconocido"));
}

#[test]
fn validar_variable_desconocida() {
    let mut p = plantilla();
    p.bloques[0].contenido = Some("{{paciente.dni}}".into());
    assert!(algun(
        &validar_plantilla(&v(&p)),
        r"variable desconocida «paciente\.dni»"
    ));
}

#[test]
fn validar_bloque_de_texto_sin_contenido() {
    let mut p = plantilla();
    p.bloques[0].contenido = None;
    assert!(algun(&validar_plantilla(&v(&p)), "falta contenido"));
}

#[test]
fn validar_simbologia_desconocida() {
    let mut p = v(&plantilla());
    p["bloques"][4]["simbologia"] = json!("pdf417");
    assert!(algun(&validar_plantilla(&p), "simbología"));
}

#[test]
fn validar_columna_de_tabla_desconocida() {
    let mut p = plantilla();
    p.bloques[2].columnas = Some(vec!["medicamento".into(), "precio".into()]);
    assert!(algun(
        &validar_plantilla(&v(&p)),
        "columna desconocida «precio»"
    ));
}

#[test]
fn validar_w_h_menores_o_iguales_a_0_y_x_y_negativos() {
    let mut p = plantilla();
    p.bloques[0].w = 0.0;
    p.bloques[1].x = -1.0;
    let e = validar_plantilla(&v(&p));
    assert!(algun(&e, "w debe"));
    assert!(algun(&e, "x debe"));
}

#[test]
fn validar_bloques_no_es_lista() {
    let mut p = v(&plantilla());
    p["bloques"] = json!("no");
    assert!(algun(&validar_plantilla(&p), "bloques"));
}

#[test]
fn validar_plancha_que_no_cabe_en_a4_alto() {
    let mut p = plantilla_plancha();
    p.plancha = Some(Plancha {
        filas: 8.0,
        ..plancha_base()
    });
    assert!(algun(
        &validar_plantilla(&v(&p)),
        r"alto 319\.9? mm|alto 3\d\d(\.\d+)? mm"
    ));
}

#[test]
fn validar_plancha_que_no_cabe_en_a4_ancho() {
    let mut p = plantilla_plancha();
    p.plancha = Some(Plancha {
        columnas: 3.0,
        ..plancha_base()
    });
    assert!(validar_plantilla(&v(&p))
        .iter()
        .any(|e| e.contains("ancho") && e.contains("no caben en A4")));
}

#[test]
fn validar_plancha_de_ejemplo_del_doc_07_cabe() {
    assert_eq!(
        validar_plantilla(&v(&plantilla_plancha())),
        Vec::<String>::new()
    );
}

#[test]
fn validar_primera_libre_fuera_de_rango() {
    let mut p = plantilla_plancha();
    p.plancha = Some(con_primera(15.0));
    assert!(algun(&validar_plantilla(&v(&p)), "primera_libre"));
    p.plancha = Some(con_primera(0.0));
    assert!(algun(&validar_plantilla(&v(&p)), "primera_libre"));
}

#[test]
fn validar_paso_menor_que_la_etiqueta_solape() {
    let mut p = plantilla_plancha();
    p.plancha = Some(Plancha {
        paso_v_mm: 30.0,
        ..plancha_base()
    });
    assert!(algun(&validar_plantilla(&v(&p)), "paso_v_mm"));
}

#[test]
fn validar_tamano_de_pagina_distinto_del_de_la_etiqueta_de_plancha() {
    let mut p = plantilla_plancha();
    p.pagina = Pagina {
        ancho_mm: 80.0,
        alto_mm: 38.1,
        orientacion: None,
    };
    assert!(algun(&validar_plantilla(&v(&p)), "no coincide"));
}

#[test]
fn avisos_bloques_solapados() {
    let mut p = plantilla();
    p.bloques[1].y = 5.0;
    assert!(algun(&avisos_plantilla(&v(&p)), "1 y 2"));
}

#[test]
fn renderizar_plantilla_invalida_no_genera_html_ni_es_imprimible() {
    let mut p = plantilla();
    p.pagina.ancho_mm = 0.0;
    let r = renderizar_etiqueta(&p, &datos());
    assert_eq!(r.html, "");
    assert!(!r.imprimible);
    assert!(!r.problemas.is_empty());
}

// ── variables ────────────────────────────────────────────

#[test]
fn resolver_sustituye_variables_con_ruta_de_puntos() {
    let r = resolver_variables(
        "Hola {{paciente.nombre_completo}} ({{ paciente.id_corto }})",
        &datos(),
    );
    assert_eq!(r.texto, "Hola María Peña Núñez (MPN-01)");
    assert_eq!(r.faltan, Vec::<String>::new());
}

#[test]
fn resolver_variable_sin_valor_deja_marcador_y_se_lista_en_faltan() {
    let r = resolver_variables("Dr. {{prescriptor.nombre}}", &datos());
    assert_eq!(r.texto, "Dr. ⟦prescriptor.nombre⟧");
    assert_eq!(r.faltan, vec!["prescriptor.nombre"]);
}

#[test]
fn resolver_valor_vacio_o_en_blanco_cuenta_como_faltante() {
    let r = resolver_variables(
        "{{paciente.id_corto}}",
        &json!({ "paciente": { "id_corto": "   " } }),
    );
    assert_eq!(r.faltan, vec!["paciente.id_corto"]);
    let r2 = resolver_variables(
        "{{paciente.id_corto}}",
        &json!({ "paciente": { "id_corto": null } }),
    );
    assert_eq!(r2.faltan, vec!["paciente.id_corto"]);
}

#[test]
fn resolver_variable_fuera_de_la_lista_blanca_no_se_resuelve_aunque_haya_dato() {
    let r = resolver_variables(
        "{{paciente.dni}}",
        &json!({ "paciente": { "dni": "12345678Z" } }),
    );
    assert_eq!(r.faltan, vec!["paciente.dni"]);
    assert!(!r.texto.contains("12345678Z"));
}

#[test]
fn resolver_no_sigue_prototipos_constructor_proto() {
    let r = resolver_variables("{{farmacia.constructor}}", &datos());
    assert_eq!(r.faltan, vec!["farmacia.constructor"]);
}

#[test]
fn resolver_faltante_repetido_se_lista_una_vez() {
    let r = resolver_variables("{{val.iniciales}} {{val.iniciales}}", &json!({}));
    assert_eq!(r.faltan, vec!["val.iniciales"]);
}

#[test]
fn resolver_escapa_html_del_valor() {
    let r = resolver_variables(
        "{{paciente.nombre_completo}}",
        &json!({ "paciente": { "nombre_completo": "O'Brien <b>&\"x\"" } }),
    );
    assert_eq!(r.texto, "O&#39;Brien &lt;b&gt;&amp;&quot;x&quot;");
    assert!(!r.texto.contains("<b>"));
}

#[test]
fn resolver_valor_numerico_se_imprime() {
    let r = resolver_variables(
        "{{paciente.id_corto}}",
        &json!({ "paciente": { "id_corto": 42 } }),
    );
    assert_eq!(r.texto, "42");
}

#[test]
fn resolver_conserva_n_y_tildes() {
    let r = resolver_variables("{{farmacia.nombre}}", &datos());
    assert_eq!(r.texto, "Farmacia Ñandú");
}

#[test]
fn variables_permitidas_incluye_las_del_doc_07() {
    for x in [
        "farmacia.nombre",
        "paciente.nombre_completo",
        "preparacion.id_publico",
        "periodo.inicio",
        "prep.iniciales",
    ] {
        assert!(VARIABLES_PERMITIDAS.contains(&x), "{x}");
    }
}

#[test]
fn escapar_html_los_cinco_caracteres() {
    assert_eq!(escapar_html("&<>\"'"), "&amp;&lt;&gt;&quot;&#39;");
}

// ── ajustar texto ────────────────────────────────────────

#[test]
fn ajustar_texto_corto_cabe_sin_reducir() {
    assert_eq!(
        ajustar_texto("Hola", 50.0, 10.0, 8.0, None),
        AjusteTexto {
            tam_pt: 8.0,
            cabe: true,
            lineas: 1
        }
    );
}

#[test]
fn ajustar_reduce_la_letra_cuando_hace_falta() {
    let t = "x".repeat(60);
    let r = ajustar_texto(&t, 50.0, 6.0, 12.0, None);
    assert!(r.cabe);
    assert!(r.tam_pt < 12.0 && r.tam_pt >= 6.0);
}

#[test]
fn ajustar_no_cabe_ni_al_minimo_cabe_false_y_no_se_recorta() {
    let t = "palabra ".repeat(200);
    let r = ajustar_texto(&t, 30.0, 5.0, 10.0, None);
    assert!(!r.cabe);
    assert_eq!(r.tam_pt, 6.0);
    assert!(r.lineas > 5);
}

#[test]
fn ajustar_respeta_el_minimo_configurable() {
    let r = ajustar_texto(&"palabra ".repeat(200), 30.0, 5.0, 10.0, Some(8.0));
    assert_eq!(r.tam_pt, 8.0);
    assert!(!r.cabe);
}

#[test]
fn ajustar_saltos_de_linea_cuentan() {
    assert_eq!(ajustar_texto("a\nb\nc", 50.0, 50.0, 8.0, None).lineas, 3);
}

#[test]
fn ajustar_palabra_mas_larga_que_la_linea_se_parte_en_varias_lineas() {
    let r = ajustar_texto(&"x".repeat(100), 20.0, 100.0, 10.0, None);
    assert!(r.lineas > 1);
}

#[test]
fn ajustar_dimensiones_invalidas_no_cabe() {
    assert!(!ajustar_texto("a", 0.0, 10.0, 8.0, None).cabe);
    assert!(!ajustar_texto("a", 10.0, -1.0, 8.0, None).cabe);
}

#[test]
fn ajustar_unicode_cuenta_caracteres_no_bytes() {
    let a = ajustar_texto("ñññññññññññ", 100.0, 50.0, 8.0, None);
    let b = ajustar_texto("nnnnnnnnnnn", 100.0, 50.0, 8.0, None);
    assert_eq!(a, b);
}

// ── render de etiqueta ───────────────────────────────────

#[test]
fn renderizar_datos_completos_imprimible_y_page_con_el_tamano_correcto() {
    let r = renderizar_etiqueta(&plantilla(), &datos());
    assert!(r.imprimible);
    assert!(r.cabe);
    assert_eq!(r.faltan, Vec::<String>::new());
    assert!(re(r"@page\{size:100mm 150mm;margin:0\}").is_match(&r.html));
    assert!(r.html.contains("Farmacia Ñandú · 954 000 000"));
}

#[test]
fn renderizar_posiciones_absolutas_desplazadas_por_el_margen() {
    let r = renderizar_etiqueta(&plantilla(), &datos());
    assert!(r.html.contains("left:3mm;top:3mm;width:94mm;height:8mm"));
    assert!(r
        .html
        .contains("left:77mm;top:101mm;width:20mm;height:20mm"));
}

#[test]
fn renderizar_el_bloque_codigo_emite_div_data_codigo_con_la_simbologia() {
    let r = renderizar_etiqueta(&plantilla(), &datos());
    assert!(r
        .html
        .contains("data-codigo=\"SPD-8F3K\" data-simbologia=\"qrcode\""));
}

#[test]
fn renderizar_dato_faltante_no_imprimible_y_marcador_visible() {
    let r = renderizar_etiqueta(&plantilla(), &datos_con("prep", json!({})));
    assert!(!r.imprimible);
    assert_eq!(r.faltan, vec!["prep.iniciales"]);
    assert!(r.html.contains("⟦prep.iniciales⟧"));
}

#[test]
fn renderizar_nombre_malicioso_no_inyecta_html_en_ningun_sitio() {
    let malo = "O'Brien <img src=x onerror=alert(1)> & \"co\"";
    let mut d = datos();
    d["paciente"] = json!({ "nombre_completo": malo, "id_corto": "<b>" });
    d["preparacion"] = json!({ "id_publico": "\"><script>x</script>", "caducidad": "2026-12-01" });
    d["aparte"] = json!(["<i>aparte</i>"]);
    d["tomas"] = json!([{ "fecha": "<u>", "momentoNombre": "<s>", "medicamentos": [{ "nombre": "<script>", "unidades": 1, "lote": "<L>", "caducidad": "&" }] }]);
    let r = renderizar_etiqueta(&plantilla(), &d);
    assert!(!r.html.contains("<img"));
    assert!(!r.html.contains("<script>x"));
    assert!(!r.html.contains("<script>"));
    assert!(!r.html.contains("<i>aparte"));
    assert!(!r.html.contains("<u>"));
    assert!(!r.html.contains("<L>"));
    assert!(r
        .html
        .contains("O&#39;Brien &lt;img src=x onerror=alert(1)&gt; &amp; &quot;co&quot;"));
    assert!(r
        .html
        .contains("data-codigo=\"&quot;&gt;&lt;script&gt;x&lt;/script&gt;\""));
}

#[test]
fn renderizar_literales_de_la_plantilla_tambien_se_escapan() {
    let mut p = plantilla();
    p.bloques[0].contenido = Some("<b>Hola</b> {{farmacia.nombre}}".into());
    let r = renderizar_etiqueta(&p, &datos());
    assert!(!r.html.contains("<b>Hola"));
    assert!(r.html.contains("&lt;b&gt;Hola&lt;/b&gt;"));
}

#[test]
fn renderizar_texto_que_no_cabe_nunca_se_recorta_se_marca_y_bloquea() {
    let largo = "Aviso importante de conservación ".repeat(40);
    let mut p = plantilla();
    p.bloques[5].contenido = Some(format!("{largo}FINAL-NO-PERDER"));
    let r = renderizar_etiqueta(&p, &datos());
    assert!(!r.cabe);
    assert!(!r.imprimible);
    assert!(algun(&r.problemas, "bloque 6"));
    assert!(r.html.contains("FINAL-NO-PERDER"));
    assert!(r.html.contains("class=\"b nocabe\""));
}

#[test]
fn renderizar_la_letra_baja_de_tam_pt_pero_nunca_de_6_pt() {
    let mut p = plantilla();
    p.bloques[1].contenido = Some("Nombre larguísimo ".repeat(8));
    let r = renderizar_etiqueta(&p, &datos());
    let tam: Vec<f64> = re(r"font-size:([\d.]+)pt")
        .captures_iter(&r.html)
        .map(|c| c[1].parse().unwrap())
        .collect();
    assert!(tam.iter().all(|t| *t >= 6.0));
}

#[test]
fn renderizar_unicode_y_charset_utf_8() {
    let r = renderizar_etiqueta(&plantilla(), &datos());
    assert!(r.html.contains("<meta charset=\"utf-8\">"));
    assert!(r.html.contains("María Peña Núñez"));
}

#[test]
fn renderizar_medicamento_aparte_aparece_sin_aparte_el_bloque_queda_vacio_sin_error() {
    assert!(renderizar_etiqueta(&plantilla(), &datos())
        .html
        .contains("ADMINISTRAR APARTE: Insulina"));
    let r = renderizar_etiqueta(&plantilla(), &datos_con("aparte", json!([])));
    assert!(!r.html.contains("ADMINISTRAR APARTE"));
    assert!(r.imprimible);
}

#[test]
fn renderizar_sin_tomas_no_es_imprimible() {
    let r = renderizar_etiqueta(&plantilla(), &datos_con("tomas", json!([])));
    assert!(!r.imprimible);
    assert!(r.faltan.iter().any(|f| f == "tomas"));
}

#[test]
fn renderizar_toma_sin_lote_o_caducidad_bloquea_trazabilidad() {
    let d = datos_con(
        "tomas",
        json!([{ "fecha": "2026-11-02", "momentoNombre": "Cena", "medicamentos": [{ "nombre": "A", "unidades": 1, "lote": "", "caducidad": "2027-01" }] }]),
    );
    let r = renderizar_etiqueta(&plantilla(), &d);
    assert!(!r.imprimible);
    assert!(algun(&r.faltan, "lote_caducidad"));
    assert!(r.html.contains("⟦lote⟧"));
}

#[test]
fn renderizar_lote_y_caducidad_de_cada_medicamento_visibles() {
    let r = renderizar_etiqueta(&plantilla(), &datos());
    assert!(r.html.contains("Lote L123 · Cad 2027-05"));
}

// ── tabla de tomas ───────────────────────────────────────

fn med(nombre: &str, unidades: f64, lote: &str, caducidad: &str) -> MedicamentoToma {
    MedicamentoToma {
        nombre: nombre.into(),
        unidades,
        lote: lote.into(),
        caducidad: caducidad.into(),
        descripcion: None,
    }
}

fn toma(fecha: &str, momento: &str, medicamentos: Vec<MedicamentoToma>) -> TomaEntrada {
    TomaEntrada {
        fecha: fecha.into(),
        momento_nombre: momento.into(),
        medicamentos,
    }
}

#[test]
fn filas_tabla_tomas_lotes_multiples_del_mismo_medicamento_se_listan_todos() {
    let filas = filas_tabla_tomas(&[
        toma(
            "2026-11-02",
            "Desayuno",
            vec![
                med("Enalapril 5 mg", 1.0, "L1", "2027-01"),
                med("Enalapril 5 mg", 1.0, "L2", "2027-03"),
            ],
        ),
        toma(
            "2026-11-03",
            "Desayuno",
            vec![med("Enalapril 5 mg", 1.0, "L2", "2027-03")],
        ),
    ]);
    assert_eq!(filas.len(), 3);
    assert_eq!(
        filas.iter().map(|f| f.lote.as_str()).collect::<Vec<_>>(),
        vec!["L1", "L2", "L2"]
    );
    assert_eq!(
        filas
            .iter()
            .map(|f| f.caducidad.as_str())
            .collect::<Vec<_>>(),
        vec!["2027-01", "2027-03", "2027-03"]
    );
    assert!(filas.iter().all(|f| !f.falta_traza));
}

#[test]
fn filas_tabla_tomas_marca_la_falta_de_lote_o_caducidad() {
    let filas = filas_tabla_tomas(&[toma(
        "f",
        "m",
        vec![
            med("A", 1.0, " ", "2027-01"),
            med("B", 2.0, "L", ""),
            med("C", 1.0, "L", "2027-01"),
        ],
    )]);
    assert_eq!(
        filas.iter().map(|f| f.falta_traza).collect::<Vec<_>>(),
        vec![true, true, false]
    );
}

#[test]
fn filas_tabla_tomas_lista_vacia() {
    assert_eq!(filas_tabla_tomas(&[]), Vec::<FilaTomas>::new());
}

#[test]
fn filas_tabla_tomas_conserva_fecha_momento_y_unidades() {
    let f = filas_tabla_tomas(&[toma(
        "2026-11-02",
        "Almuerzo",
        vec![med("X", 0.5, "L", "2027-01")],
    )]);
    assert_eq!(
        f[0],
        FilaTomas {
            fecha: "2026-11-02".into(),
            momento: "Almuerzo".into(),
            medicamento: "X".into(),
            unidades: 0.5,
            lote: "L".into(),
            caducidad: "2027-01".into(),
            descripcion: None,
            falta_traza: false,
        }
    );
    // `deepEqual` del TS: la clave `descripcion` no existe en el objeto.
    assert!(serde_json::to_value(&f[0])
        .unwrap()
        .get("descripcion")
        .is_none());
}
