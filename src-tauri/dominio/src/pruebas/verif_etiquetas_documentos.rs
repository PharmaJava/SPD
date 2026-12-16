//! Traducción de `tests/verif-etiquetas-documentos.test.ts` (verificación adversarial de etiquetas y documentos).
//!
//! - Las pruebas que el TS genera en un bucle (`for (const h of hostiles) test(...)`) son aquí UNA prueba con el
//!   bucle dentro: mismo número de `test(` en el fuente que de `#[test]`.
//! - El generador LCG (misma semilla) se crea en cada prueba: en Rust las pruebas no comparten estado ni orden.
//! - Las plantillas se cargan con `include_str!`.
//! - Lo imposible en Rust (`undefined`, sustitutos sueltos, una versión de texto en un `f64`…) se comprueba que no
//!   llega al dominio. `NaN`/`Infinity`, que no caben en JSON, se ponen en la estructura tipada.
use std::time::Instant;

use serde_json::{json, Map, Value};

use crate::auditoria::sha256_hex;
use crate::documentos::{
    estado_consentimientos, renderizar_documento, variables_de, ConsentimientoFirmado,
    OpcionesEstadoConsentimientos, PlantillaVigente, VARIABLES_DOCUMENTO, VARIABLES_OPCIONALES,
};
use crate::etiquetas::{
    ajustar_texto, escapar_html, filas_tabla_tomas, posiciones_plancha, renderizar_etiqueta,
    renderizar_plancha, resolver_variables, validar_plantilla, Plancha, Plantilla, TomaEntrada,
};
use crate::js::round_js;

// ───────────────────────── utilidades ─────────────────────────

struct Lcg(u32);
impl Lcg {
    fn nuevo() -> Self {
        Lcg(123456789)
    }
    fn azar(&mut self) -> f64 {
        self.0 = self.0.wrapping_mul(1664525).wrapping_add(1013904223);
        f64::from(self.0) / 4294967296.0
    }
    fn entre(&mut self, a: i64, b: i64) -> f64 {
        (a + (self.azar() * (b - a + 1) as f64).floor() as i64) as f64
    }
}

fn datos_ok() -> Value {
    json!({
        "farmacia": { "nombre": "Farmacia Mayor", "direccion": "C/ Real 1", "telefono": "600000000" },
        "paciente": { "nombre_completo": "Ana Pérez", "id_corto": "P-001" },
        "preparacion": { "id_publico": "SPD-AB12", "caducidad": "2026-12-01" },
        "periodo": { "inicio": "2026-11-01", "fin": "2026-11-28" },
        "prep": { "iniciales": "AB" },
        "val": { "iniciales": "CD" },
        "prescriptor": { "nombre": "Dr. X" },
        "aparte": [],
        "tomas": [
            { "fecha": "2026-11-01", "momentoNombre": "Desayuno",
              "medicamentos": [{ "nombre": "Metformina 850", "unidades": 1, "lote": "L123", "caducidad": "2027-05" }] },
        ],
        // Lo que espera la pauta (como lo pasa el servicio): sin esto la etiqueta no es imprimible.
        "unidadesEsperadas": 1,
    })
}

fn plantilla_base_v() -> Value {
    json!({
        "pagina": { "ancho_mm": 100, "alto_mm": 150 },
        "plancha": null,
        "margenes_mm": [3, 3, 3, 3],
        "fuente_base_pt": 7,
        "bloques": [
            { "tipo": "texto", "x": 0, "y": 0, "w": 94, "h": 8, "contenido": "{{farmacia.nombre}} · {{farmacia.telefono}}", "negrita": true },
            { "tipo": "texto", "x": 0, "y": 9, "w": 94, "h": 6, "contenido": "{{paciente.nombre_completo}}", "tam_pt": 10 },
            { "tipo": "tabla_tomas", "x": 0, "y": 16, "w": 94, "h": 80 },
            { "tipo": "aparte", "x": 0, "y": 98, "w": 70, "h": 20 },
            { "tipo": "codigo", "simbologia": "qrcode", "x": 74, "y": 98, "w": 20, "h": 20, "contenido": "{{preparacion.id_publico}}" },
            { "tipo": "texto", "x": 0, "y": 120, "w": 94, "h": 20,
              "contenido": "Del {{periodo.inicio}} al {{periodo.fin}} · Caduca {{preparacion.caducidad}} · Prep. {{prep.iniciales}} / Val. {{val.iniciales}}" },
        ],
    })
}

fn tipada(v: &Value) -> Plantilla {
    serde_json::from_value(v.clone()).expect("plantilla")
}
fn plantilla_base() -> Plantilla {
    tipada(&plantilla_base_v())
}

/// `{ ...a, ...b }`.
fn con(a: &Value, b: Value) -> Value {
    let mut r = a.clone();
    for (k, v) in b.as_object().unwrap() {
        r[k] = v.clone();
    }
    r
}

// ───────────────────────── etiquetas: inyección ─────────────────────────

#[test]
fn etiquetas_valor_hostil_no_abre_etiquetas() {
    let hostiles = [
        "<script>alert(1)</script>",
        "\"><img src=x onerror=alert(1)>",
        "'; DROP TABLE x;--",
        "</div><div class=\"b\">falso</div>",
        "{{farmacia.nombre}}",
        "⟦paciente.nombre_completo⟧",
        "línea1\nlínea2\r\nlínea3",
        "nul\u{0}byte",
        "\u{202E}evil\u{202C}",
        "&amp; &lt;b&gt;",
    ];
    let re_script = regex::Regex::new("(?i)<script").unwrap();
    let re_img = regex::Regex::new("(?i)<img").unwrap();
    let re_onerror = regex::Regex::new("(?i)onerror=").unwrap();
    let re_onerror_tag = regex::Regex::new("(?i)<[^>]*onerror=").unwrap();
    let re_div = regex::Regex::new(r"<div\b").unwrap();
    let re_codigo = regex::Regex::new(r#"data-codigo="[^"]*""#).unwrap();
    for h in hostiles {
        let mut d = datos_ok();
        d["paciente"]["nombre_completo"] = json!(h);
        d["farmacia"]["nombre"] = json!(h);
        d["tomas"][0]["medicamentos"][0]["nombre"] = json!(h);
        d["tomas"][0]["medicamentos"][0]["lote"] = json!(h);
        d["tomas"][0]["momentoNombre"] = json!(h);
        d["aparte"] = json!([h]);
        let mut pv = plantilla_base_v();
        pv["bloques"].as_array_mut().unwrap().push(json!({ "tipo": "texto", "x": 0, "y": 140.5, "w": 90, "h": 3, "contenido": "{{paciente.id_corto}}" }));
        let p = tipada(&pv);
        d["paciente"]["id_corto"] = json!(h);
        let r = renderizar_etiqueta(&p, &d);
        assert!(!r.html.is_empty(), "{h}");
        assert!(!re_script.is_match(&r.html), "script sin escapar: {h}");
        assert!(!re_img.is_match(&r.html), "img sin escapar: {h}");
        let sin_comillas = r.html.replace("&quot;", "").replace("&#39;", "");
        assert!(
            !re_onerror.is_match(&sin_comillas) || !re_onerror_tag.is_match(&r.html),
            "atributo inyectado: {h}"
        );
        // el número de <div que abre debe ser el estructural (1 etq + 1 por bloque)
        let divs = re_div.find_iter(&r.html).count();
        assert_eq!(
            divs,
            1 + p.bloques.len(),
            "divs={divs}: se inyectó un <div> ({h})"
        );
        assert!(re_codigo.is_match(&r.html));
    }
}

#[test]
fn etiquetas_valor_con_llaves_no_se_reevalua_ni_se_marca_como_faltante() {
    let mut d = datos_ok();
    d["paciente"]["nombre_completo"] = json!("{{farmacia.telefono}}");
    let r = renderizar_etiqueta(&plantilla_base(), &d);
    assert!(r.html.contains("{{farmacia.telefono}}"));
    assert!(!r.html.contains("600000000") || r.html.split("600000000").count() == 2);
    assert!(r.faltan.is_empty());
}

#[test]
fn etiquetas_resolver_variables_ruta_no_permitida_proto_constructor_faltan_y_marcador() {
    for ruta in [
        "__proto__",
        "constructor",
        "toString",
        "__proto__.x",
        "paciente.__proto__",
        "paciente.constructor",
    ] {
        let r = resolver_variables(
            &format!("a {{{{{ruta}}}}} b"),
            &json!({ "paciente": { "nombre_completo": "X" } }),
        );
        assert_eq!(r.faltan, [ruta]);
        assert!(r.texto.contains('⟦'));
    }
}

#[test]
fn etiquetas_ruta_permitida_con_datos_que_tienen_proto_propio_no_contamina() {
    let datos: Value = serde_json::from_str(
        r#"{"__proto__":{"nombre":"HACK"},"farmacia":{"__proto__":{"nombre":"HACK2"}}}"#,
    )
    .unwrap();
    let r = resolver_variables("{{farmacia.nombre}}", &datos);
    assert_eq!(r.faltan, ["farmacia.nombre"]);
    // `({}).nombre` sigue sin existir: en Rust no hay prototipos que contaminar.
}

#[test]
fn etiquetas_marcador_de_variable_desconocida_con_html_se_escapa() {
    let r = resolver_variables("{{<b>x</b>}}", &json!({}));
    assert!(!r.texto.contains("<b>"));
}

#[test]
fn etiquetas_valores_solo_espacio_vacios_null_objetos_y_booleanos_cuentan_como_faltantes() {
    // undefined = la clave no está; NaN e Infinity no caben en JSON (no llegan como dato).
    let mut casos: Vec<Value> = vec![
        json!(""),
        json!("   "),
        json!("\t\n"),
        Value::Null,
        json!({}),
        json!([]),
        json!(true),
    ];
    casos.push(Value::Null); // undefined
    for v in casos {
        let r = resolver_variables(
            "{{paciente.nombre_completo}}",
            &json!({ "paciente": { "nombre_completo": v } }),
        );
        assert_eq!(r.faltan, ["paciente.nombre_completo"], "{v}");
    }
    let r = resolver_variables("{{paciente.nombre_completo}}", &json!({ "paciente": {} }));
    assert_eq!(r.faltan, ["paciente.nombre_completo"], "ausente");
}

#[test]
fn etiquetas_valores_invisibles_cuentan_como_faltantes() {
    for v in [
        "\u{200B}",
        "\u{200B}\u{200B}",
        "\u{0}",
        "\u{202E}",
        " \u{200B} ",
        "\u{2060}",
    ] {
        let r = resolver_variables(
            "{{paciente.nombre_completo}}",
            &json!({ "paciente": { "nombre_completo": v } }),
        );
        assert_eq!(r.faltan, ["paciente.nombre_completo"], "{v:?}");
    }
}

#[test]
fn etiquetas_numero_0_es_un_valor_valido_nan_no() {
    assert!(resolver_variables(
        "{{paciente.id_corto}}",
        &json!({ "paciente": { "id_corto": 0 } })
    )
    .faltan
    .is_empty());
    // NaN no cabe en un `Value`: `Number::from_f64(NaN)` es None, así que llega como null y falta.
    assert!(serde_json::Number::from_f64(f64::NAN).is_none());
    assert_eq!(
        resolver_variables(
            "{{paciente.id_corto}}",
            &json!({ "paciente": { "id_corto": null } })
        )
        .faltan,
        ["paciente.id_corto"]
    );
}

#[test]
fn etiquetas_string_de_1_mb_no_revienta_no_recorta_no_cabe_no_imprimible() {
    let mut d = datos_ok();
    d["paciente"]["nombre_completo"] = json!("A".repeat(1_000_000));
    let t0 = Instant::now();
    let r = renderizar_etiqueta(&plantilla_base(), &d);
    let tope = if cfg!(debug_assertions) { 50_000 } else { 5000 };
    assert!(t0.elapsed().as_millis() < tope, "demasiado lento");
    assert!(!r.cabe);
    assert!(!r.imprimible);
    assert!(
        r.html.contains(&"A".repeat(1_000_000)),
        "texto recortado en silencio"
    );
}

#[test]
fn etiquetas_escapar_html_escapa_los_5_caracteres() {
    assert_eq!(escapar_html("<>&\"'"), "&lt;&gt;&amp;&quot;&#39;");
}

#[test]
fn etiquetas_el_css_permite_partir_palabras_largas() {
    let r = renderizar_etiqueta(&plantilla_base(), &datos_ok());
    let re = regex::Regex::new(
        r"overflow-wrap:\s*(anywhere|break-word)|word-break:\s*(break-all|break-word)",
    )
    .unwrap();
    assert!(re.is_match(&r.html));
}

// ───────────────────────── etiquetas: faltantes ─────────────────────────

#[test]
fn etiquetas_datos_completos_imprimible() {
    let r = renderizar_etiqueta(&plantilla_base(), &datos_ok());
    assert!(r.problemas.is_empty());
    assert!(r.imprimible);
}

#[test]
fn etiquetas_cada_variable_usada_ausente_faltan_marcador_y_no_imprimible() {
    let rutas = [
        "farmacia.nombre",
        "farmacia.telefono",
        "paciente.nombre_completo",
        "preparacion.id_publico",
        "periodo.inicio",
        "periodo.fin",
        "preparacion.caducidad",
        "prep.iniciales",
        "val.iniciales",
    ];
    for ruta in rutas {
        let mut d = datos_ok();
        let (a, b) = ruta.split_once('.').unwrap();
        d[a].as_object_mut().unwrap().remove(b);
        let r = renderizar_etiqueta(&plantilla_base(), &d);
        assert!(r.faltan.iter().any(|f| f == ruta), "{ruta}");
        assert!(!r.imprimible, "{ruta}");
        assert!(r.html.contains(&format!("⟦{ruta}⟧")), "{ruta}");
    }
}

#[test]
fn etiquetas_variable_fuera_de_lista_blanca_en_plantilla_plantilla_invalida() {
    let mut pv = plantilla_base_v();
    pv["bloques"][0]["contenido"] = json!("{{usuario.password}}");
    let r = renderizar_etiqueta(&tipada(&pv), &datos_ok());
    assert!(!r.imprimible);
    assert_eq!(r.html, "");
}

#[test]
fn etiquetas_sin_tomas_no_imprimible_tomas_no_array_no_imprimible() {
    let mut sin = datos_ok();
    sin.as_object_mut().unwrap().remove("tomas");
    assert!(
        !renderizar_etiqueta(&plantilla_base(), &sin).imprimible,
        "undefined"
    );
    for t in [json!([]), json!("x"), json!({}), Value::Null] {
        let r = renderizar_etiqueta(&plantilla_base(), &con(&datos_ok(), json!({ "tomas": t })));
        assert!(!r.imprimible, "{t}");
    }
}

#[test]
fn etiquetas_aparte_mal_formado_nunca_imprime_sin_avisar() {
    for a in [
        json!("paracetamol"),
        json!({ "0": "x" }),
        json!([{ "nombre": "Sintrom" }]),
        json!([42]),
    ] {
        let r = renderizar_etiqueta(&plantilla_base(), &con(&datos_ok(), json!({ "aparte": a })));
        assert!(!r.imprimible, "{a}");
    }
}

#[test]
fn etiquetas_aparte_valido_aparece_en_la_etiqueta() {
    let r = renderizar_etiqueta(
        &plantilla_base(),
        &con(
            &datos_ok(),
            json!({ "aparte": ["Sintrom 4 mg", "Insulina"] }),
        ),
    );
    assert!(r
        .html
        .contains("ADMINISTRAR APARTE: Sintrom 4 mg; Insulina"));
}

#[test]
fn etiquetas_tomas_lote_o_caducidad_ausentes_solo_espacio_invisibles_marcador_y_no_imprimible() {
    for mal in [
        Some(json!("")),
        Some(json!("   ")),
        Some(json!("\t")),
        Some(json!("\u{200B}")),
        None,
        Some(Value::Null),
    ] {
        for campo in ["lote", "caducidad"] {
            let mut d = datos_ok();
            let m = d["tomas"][0]["medicamentos"][0].as_object_mut().unwrap();
            match &mal {
                Some(v) => {
                    m.insert(campo.into(), v.clone());
                }
                None => {
                    m.remove(campo);
                }
            }
            let r = renderizar_etiqueta(&plantilla_base(), &d);
            assert!(!r.imprimible, "{campo}={mal:?}");
            assert!(
                r.html.contains(if campo == "lote" {
                    "⟦lote⟧"
                } else {
                    "⟦caducidad⟧"
                }),
                "{campo}={mal:?}"
            );
        }
    }
}

#[test]
fn etiquetas_tomas_nombre_unidades_fecha_momento_vacios_o_invalidos_no_se_imprimen_en_blanco() {
    let re = regex::Regex::new("×undefined|×NaN").unwrap();
    let casos: [(&str, Option<Value>); 6] = [
        ("nombre", Some(json!(""))),
        ("nombre", Some(json!("  "))),
        ("unidades", None),
        ("unidades", Some(Value::Null)), // NaN no cabe en JSON
        ("unidades", Some(json!(-1))),
        ("unidades", Some(json!(0))),
    ];
    for (campo, v) in casos {
        let mut d = datos_ok();
        let m = d["tomas"][0]["medicamentos"][0].as_object_mut().unwrap();
        match &v {
            Some(x) => {
                m.insert(campo.into(), x.clone());
            }
            None => {
                m.remove(campo);
            }
        }
        let r = renderizar_etiqueta(&plantilla_base(), &d);
        assert!(!r.imprimible, "{campo}={v:?}");
        assert!(!re.is_match(&r.html) || !r.imprimible);
    }
    for campo in ["fecha", "momentoNombre"] {
        let mut d = datos_ok();
        d["tomas"][0][campo] = json!("");
        assert!(
            !renderizar_etiqueta(&plantilla_base(), &d).imprimible,
            "{campo}"
        );
    }
}

#[test]
fn etiquetas_varios_lotes_del_mismo_medicamento_todos_visibles_ninguno_fusionado() {
    let tomas = json!([
        { "fecha": "2026-11-01", "momentoNombre": "Desayuno", "medicamentos": [
            { "nombre": "Metformina", "unidades": 1, "lote": "LOTE-A", "caducidad": "2027-01" },
            { "nombre": "Metformina", "unidades": 1, "lote": "LOTE-B", "caducidad": "2027-02" },
        ] },
        { "fecha": "2026-11-02", "momentoNombre": "Desayuno", "medicamentos": [
            { "nombre": "Metformina", "unidades": 2, "lote": "LOTE-C", "caducidad": "2027-03" },
        ] },
    ]);
    let r = renderizar_etiqueta(
        &plantilla_base(),
        &con(
            &datos_ok(),
            json!({ "tomas": tomas, "unidadesEsperadas": 4 }),
        ),
    );
    for l in [
        "LOTE-A", "LOTE-B", "LOTE-C", "2027-01", "2027-02", "2027-03",
    ] {
        assert!(r.html.contains(l), "{l}");
    }
    let t: Vec<TomaEntrada> = serde_json::from_value(tomas).unwrap();
    assert_eq!(filas_tabla_tomas(&t).len(), 3);
    assert!(r.imprimible, "{}", r.problemas.join("|"));
}

#[test]
fn etiquetas_un_solo_medicamento_sin_traza_entre_muchos_con_traza_marca_solo_la_fila_mala() {
    let mut d = datos_ok();
    d["tomas"][0]["medicamentos"]
        .as_array_mut()
        .unwrap()
        .push(json!({ "nombre": "Otro", "unidades": 1, "lote": "", "caducidad": "2027-01" }));
    let r = renderizar_etiqueta(&plantilla_base(), &d);
    assert!(!r.imprimible);
    assert!(r.faltan.iter().any(|f| f.contains("lote_caducidad")));
}

#[test]
fn etiquetas_tomas_con_estructura_rota_lanza_o_bloquea_nunca_imprime() {
    for t in [
        json!([null]),
        json!([{ "fecha": "x", "momentoNombre": "y" }]),
        json!([{ "fecha": "x", "momentoNombre": "y", "medicamentos": [null] }]),
    ] {
        let r = renderizar_etiqueta(&plantilla_base(), &con(&datos_ok(), json!({ "tomas": t })));
        assert!(!r.imprimible, "{t}");
    }
}

// ───────────────────────── etiquetas: ajuste y plantillas hostiles ─────────────────────────

#[test]
fn etiquetas_texto_que_no_cabe_a_6_pt_cabe_false_y_tamano_minimo() {
    let r = ajustar_texto(&"palabra ".repeat(500), 20.0, 5.0, 10.0, None);
    assert!(!r.cabe);
    assert_eq!(r.tam_pt, 6.0);
}

#[test]
fn etiquetas_el_texto_se_reduce_antes_de_rendirse() {
    let r = ajustar_texto(&"hola mundo ".repeat(8), 40.0, 14.0, 12.0, None);
    assert!(r.cabe);
    assert!(r.tam_pt < 12.0);
}

#[test]
fn etiquetas_entradas_degeneradas_nunca_devuelven_cabe_true() {
    let n = f64::NAN;
    for (a, h, t) in [
        (0.0, 5.0, 8.0),
        (-1.0, 5.0, 8.0),
        (5.0, 0.0, 8.0),
        (n, 5.0, 8.0),
        (5.0, n, 8.0),
        (5.0, 5.0, 0.0),
        (5.0, 5.0, n),
        (f64::INFINITY, 5.0, 8.0),
    ] {
        let r = ajustar_texto("x", a, h, t, None);
        // con ancho infinito el TS compara el resultado consigo mismo (no comprueba nada)
        let esperado = if a == f64::INFINITY { r.cabe } else { false };
        assert_eq!(r.cabe, esperado, "{a},{h},{t}");
    }
}

#[test]
fn etiquetas_tam_pt_gigante_no_cuelga_el_proceso() {
    let mut pv = plantilla_base_v();
    pv["bloques"][1]["tam_pt"] = json!(1e7);
    let t0 = Instant::now();
    let r = renderizar_etiqueta(&tipada(&pv), &datos_ok());
    assert!(t0.elapsed().as_millis() < 3000);
    assert!(!r.imprimible);
}

#[test]
fn etiquetas_fuente_base_pt_gigante_no_cuelga_el_proceso() {
    let t0 = Instant::now();
    let r = renderizar_etiqueta(
        &tipada(&con(&plantilla_base_v(), json!({ "fuente_base_pt": 1e7 }))),
        &datos_ok(),
    );
    assert!(t0.elapsed().as_millis() < 3000);
    assert!(!r.imprimible);
}

/// Una mutación de la plantilla: o sobre el JSON (tipos equivocados incluidos) o sobre la estructura tipada (NaN).
enum Mutacion {
    Json(fn(&mut Value)),
    Tipada(fn(&mut Plantilla)),
}

#[test]
fn etiquetas_plantillas_hostiles_rechaza() {
    use Mutacion::{Json as J, Tipada as T};
    let malas: Vec<(&str, Mutacion)> = vec![
        ("ancho negativo", J(|p| p["pagina"]["ancho_mm"] = json!(-5))),
        ("alto cero", J(|p| p["pagina"]["alto_mm"] = json!(0))),
        ("ancho NaN", T(|p| p.pagina.ancho_mm = f64::NAN)),
        ("alto Infinity", T(|p| p.pagina.alto_mm = f64::INFINITY)),
        (
            "ancho string",
            J(|p| p["pagina"]["ancho_mm"] = json!("100")),
        ),
        (
            "margenes negativos",
            J(|p| p["margenes_mm"] = json!([-1, 3, 3, 3])),
        ),
        (
            "margenes sin área",
            J(|p| p["margenes_mm"] = json!([80, 3, 80, 3])),
        ),
        (
            "margenes longitud",
            J(|p| p["margenes_mm"] = json!([3, 3, 3])),
        ),
        ("fuente 0", J(|p| p["fuente_base_pt"] = json!(0))),
        ("fuente string", J(|p| p["fuente_base_pt"] = json!("7"))),
        ("bloque w 0", J(|p| p["bloques"][0]["w"] = json!(0))),
        ("bloque h 0", J(|p| p["bloques"][0]["h"] = json!(0))),
        ("bloque w negativo", J(|p| p["bloques"][0]["w"] = json!(-4))),
        ("bloque x NaN", T(|p| p.bloques[0].x = f64::NAN)),
        ("bloque y string", J(|p| p["bloques"][0]["y"] = json!("0"))),
        (
            "bloque fuera por derecha",
            J(|p| p["bloques"][0]["x"] = json!(50)),
        ),
        (
            "bloque fuera por abajo",
            J(|p| p["bloques"][0]["y"] = json!(200)),
        ),
        (
            "tipo desconocido",
            J(|p| p["bloques"][0]["tipo"] = json!("script")),
        ),
        (
            "tipo __proto__",
            J(|p| p["bloques"][0]["tipo"] = json!("__proto__")),
        ),
        (
            "tam_pt negativo",
            J(|p| p["bloques"][0]["tam_pt"] = json!(-3)),
        ),
        ("tam_pt NaN", T(|p| p.bloques[0].tam_pt = Some(f64::NAN))),
        (
            "codigo sin simbologia",
            J(|p| {
                p["bloques"][4]
                    .as_object_mut()
                    .unwrap()
                    .remove("simbologia");
            }),
        ),
        (
            "codigo simbologia rara",
            J(|p| p["bloques"][4]["simbologia"] = json!("x\" onload=\"")),
        ),
        (
            "texto sin contenido",
            J(|p| p["bloques"][0]["contenido"] = json!("")),
        ),
        (
            "columna desconocida",
            J(|p| p["bloques"][2]["columnas"] = json!(["hack"])),
        ),
        ("bloques no lista", J(|p| p["bloques"] = json!({}))),
        (
            "orientacion rara",
            J(|p| p["pagina"]["orientacion"] = json!("diagonal")),
        ),
    ];
    for (nombre, f) in malas {
        match f {
            J(f) => {
                let mut p = plantilla_base_v();
                f(&mut p);
                assert!(
                    !validar_plantilla(&p).is_empty(),
                    "no detectó el fallo: {nombre}"
                );
                // Lo que no cabe en el tipo no llega a renderizar; lo que cabe, no se imprime.
                if let Ok(t) = serde_json::from_value::<Plantilla>(p) {
                    let r = renderizar_etiqueta(&t, &datos_ok());
                    assert!(!r.imprimible, "{nombre}");
                    assert_eq!(r.html, "", "{nombre}");
                }
            }
            T(f) => {
                let mut p = plantilla_base();
                f(&mut p);
                assert!(
                    !validar_plantilla(&serde_json::to_value(&p).unwrap()).is_empty(),
                    "no detectó el fallo: {nombre}"
                );
                let r = renderizar_etiqueta(&p, &datos_ok());
                assert!(!r.imprimible, "{nombre}");
                assert_eq!(r.html, "", "{nombre}");
            }
        }
    }
}

#[test]
fn etiquetas_no_objetos() {
    // undefined = null en Rust.
    for x in [Value::Null, json!(5), json!("x"), json!([])] {
        assert!(!validar_plantilla(&x).is_empty(), "{x}");
    }
}

#[test]
fn etiquetas_plantilla_valida_base_pasa_sin_errores() {
    assert!(validar_plantilla(&plantilla_base_v()).is_empty());
}

// ───────────────────────── etiquetas: planchas ─────────────────────────

fn r2(n: f64) -> f64 {
    round_js(n * 100.0) / 100.0
}

fn referencia_posiciones(p: &Plancha, todas: bool) -> Vec<(f64, f64, f64, f64)> {
    let mut out = Vec::new();
    let mut f = 1.0;
    while f <= p.filas {
        let mut c = 1.0;
        while c <= p.columnas {
            out.push((
                f,
                c,
                r2(p.margen_izq_mm + (c - 1.0) * p.paso_h_mm),
                r2(p.margen_sup_mm + (f - 1.0) * p.paso_v_mm),
            ));
            c += 1.0;
        }
        f += 1.0;
    }
    let saltar = if todas {
        0.0
    } else {
        p.primera_libre.unwrap_or(1.0) - 1.0
    };
    out.split_off((saltar as usize).min(out.len()))
}

fn posiciones(p: &Plancha, todas: bool) -> Vec<(f64, f64, f64, f64)> {
    posiciones_plancha(p, todas)
        .into_iter()
        .map(|x| (x.fila, x.columna, x.x_mm, x.y_mm))
        .collect()
}

fn plancha_azar(g: &mut Lcg) -> Plancha {
    let filas = g.entre(1, 12);
    let columnas = g.entre(1, 4);
    let ancho = g.entre(20, 90) + g.entre(0, 99) / 100.0;
    let alto = g.entre(10, 40) + g.entre(0, 99) / 100.0;
    let margen_sup_mm = g.entre(0, 10) + g.entre(0, 99) / 100.0;
    let margen_izq_mm = g.entre(0, 10) + g.entre(0, 99) / 100.0;
    let paso_h_mm = r2(ancho + g.entre(0, 5) + g.entre(0, 99) / 100.0);
    let paso_v_mm = r2(alto + g.entre(0, 3) + g.entre(0, 99) / 100.0);
    let primera = g.entre(1, (filas * columnas) as i64);
    Plancha {
        filas,
        columnas,
        ancho_etiqueta_mm: r2(ancho),
        alto_etiqueta_mm: r2(alto),
        margen_sup_mm,
        margen_izq_mm,
        paso_h_mm,
        paso_v_mm,
        primera_libre: Some(primera),
    }
}

#[test]
fn planchas_200_configuraciones_posiciones_iguales_a_la_implementacion_de_referencia() {
    let mut g = Lcg::nuevo();
    for _ in 0..200 {
        let p = plancha_azar(&mut g);
        assert_eq!(
            posiciones(&p, false),
            referencia_posiciones(&p, false),
            "{p:?}"
        );
        assert_eq!(posiciones(&p, true), referencia_posiciones(&p, true));
        // sin primera_libre = 1
        let q = Plancha {
            primera_libre: None,
            ..p.clone()
        };
        assert_eq!(
            posiciones(&q, false),
            referencia_posiciones(
                &Plancha {
                    primera_libre: Some(1.0),
                    ..p
                },
                false
            )
        );
    }
}

fn pl_a() -> Plancha {
    Plancha {
        filas: 7.0,
        columnas: 2.0,
        ancho_etiqueta_mm: 99.1,
        alto_etiqueta_mm: 38.1,
        margen_sup_mm: 15.1,
        margen_izq_mm: 4.65,
        paso_h_mm: 101.6,
        paso_v_mm: 38.1,
        primera_libre: None,
    }
}

#[test]
fn planchas_primera_libre_en_todos_los_valores_validos_de_la_plancha_7x2_de_la_documentacion() {
    for k in 1..=14 {
        let p = Plancha {
            primera_libre: Some(f64::from(k)),
            ..pl_a()
        };
        let pos = posiciones(&p, false);
        assert_eq!(pos.len(), (14 - k + 1) as usize);
        assert_eq!(pos[0], referencia_posiciones(&p, false)[0]);
        // la primera posición ocupada por k debe ser fila ceil(k/2), columna ((k-1)%2)+1
        assert_eq!(pos[0].0, (f64::from(k) / 2.0).ceil());
        assert_eq!(pos[0].1, f64::from((k - 1) % 2 + 1));
    }
}

fn plantilla_plancha(pl: &Plancha) -> Plantilla {
    tipada(&json!({
        "pagina": { "ancho_mm": pl.ancho_etiqueta_mm, "alto_mm": pl.alto_etiqueta_mm },
        "plancha": serde_json::to_value(pl).unwrap(), "margenes_mm": [1, 1, 1, 1], "fuente_base_pt": 7,
        "bloques": [{ "tipo": "texto", "x": 0, "y": 0, "w": pl.ancho_etiqueta_mm - 2.0, "h": pl.alto_etiqueta_mm - 2.0, "contenido": "{{paciente.id_corto}}" }],
    }))
}

fn id(i: usize) -> Value {
    json!({ "paciente": { "id_corto": format!("ID{i:03}") } })
}

#[test]
fn planchas_mas_etiquetas_que_huecos_varias_hojas_y_ninguna_etiqueta_perdida() {
    for primera in [1usize, 2, 7, 14] {
        for n in [1usize, 5, 14, 15, 28, 29, 45] {
            let pl = Plancha {
                primera_libre: Some(primera as f64),
                ..pl_a()
            };
            let lista: Vec<Value> = (0..n).map(id).collect();
            let r = renderizar_plancha(&plantilla_plancha(&pl), &lista, &pl);
            let huecos = 14 - primera + 1;
            let esperadas = if n <= huecos {
                1
            } else {
                1 + (n - huecos).div_ceil(14)
            };
            assert_eq!(r.hojas, esperadas, "primera={primera} n={n}");
            assert_eq!(r.etiquetas, n);
            for i in 0..n {
                assert!(r.html.contains(&format!("ID{i:03}")), "falta {i}");
            }
            assert_eq!(r.html.matches("class=\"etq\"").count(), n);
            assert!(r.imprimible, "{}", r.problemas.join("|"));
        }
    }
}

#[test]
fn planchas_la_primera_etiqueta_cae_en_el_hueco_primera_libre_y_las_demas_no_se_solapan() {
    let pl = Plancha {
        primera_libre: Some(5.0),
        ..pl_a()
    };
    let lista: Vec<Value> = (0..20)
        .map(|i| json!({ "paciente": { "id_corto": format!("X{i}") } }))
        .collect();
    let r = renderizar_plancha(&plantilla_plancha(&pl), &lista, &pl);
    let re = regex::Regex::new(r#"class="etq" style="left:([\d.]+)mm;top:([\d.]+)mm;"#).unwrap();
    let cajas: Vec<(f64, f64)> = re
        .captures_iter(&r.html)
        .map(|m| (m[1].parse().unwrap(), m[2].parse().unwrap()))
        .collect();
    assert_eq!(cajas.len(), 20);
    let rf = referencia_posiciones(&pl, false);
    assert_eq!(cajas[0], (rf[0].2, rf[0].3));
    let hoja1: std::collections::HashSet<String> = cajas[..10]
        .iter()
        .map(|c| format!("{},{}", c.0, c.1))
        .collect();
    assert_eq!(hoja1.len(), 10);
    // segunda hoja empieza en el hueco 1
    let rt = referencia_posiciones(&pl, true);
    assert_eq!(cajas[10], (rt[0].2, rt[0].3));
}

#[test]
fn planchas_lista_vacia_no_imprimible() {
    let r = renderizar_plancha(&plantilla_plancha(&pl_a()), &[], &pl_a());
    assert!(!r.imprimible);
}

#[test]
fn planchas_un_dato_faltante_en_una_etiqueta_bloquea_toda_la_plancha_y_se_senala_cual() {
    let lista = [
        json!({ "paciente": { "id_corto": "A" } }),
        json!({}),
        json!({ "paciente": { "id_corto": "C" } }),
    ];
    let r = renderizar_plancha(&plantilla_plancha(&pl_a()), &lista, &pl_a());
    assert!(!r.imprimible);
    assert!(r.problemas.iter().any(|p| p.starts_with("Etiqueta 2:")));
}

#[test]
fn planchas_plancha_invalida_rechazada() {
    let n = f64::NAN;
    let malas: Vec<(&str, Plancha)> = vec![
        (
            "primera_libre 0",
            Plancha {
                primera_libre: Some(0.0),
                ..pl_a()
            },
        ),
        (
            "primera_libre 15",
            Plancha {
                primera_libre: Some(15.0),
                ..pl_a()
            },
        ),
        (
            "primera_libre 1.5",
            Plancha {
                primera_libre: Some(1.5),
                ..pl_a()
            },
        ),
        (
            "primera_libre NaN",
            Plancha {
                primera_libre: Some(n),
                ..pl_a()
            },
        ),
        (
            "filas 0",
            Plancha {
                filas: 0.0,
                ..pl_a()
            },
        ),
        (
            "columnas -1",
            Plancha {
                columnas: -1.0,
                ..pl_a()
            },
        ),
        (
            "filas 2.5",
            Plancha {
                filas: 2.5,
                ..pl_a()
            },
        ),
        (
            "paso menor que etiqueta",
            Plancha {
                paso_h_mm: 50.0,
                ..pl_a()
            },
        ),
        (
            "no cabe en A4",
            Plancha {
                filas: 9.0,
                ..pl_a()
            },
        ),
        (
            "ancho NaN",
            Plancha {
                ancho_etiqueta_mm: n,
                ..pl_a()
            },
        ),
        (
            "margen negativo",
            Plancha {
                margen_sup_mm: -1.0,
                ..pl_a()
            },
        ),
    ];
    for (nombre, pl) in malas {
        let r = renderizar_plancha(
            &plantilla_plancha(&pl_a()),
            &[json!({ "paciente": { "id_corto": "A" } })],
            &pl,
        );
        assert!(!r.imprimible, "{nombre}");
        assert_eq!(r.html, "", "{nombre}");
    }
}

#[test]
fn planchas_tamano_de_etiqueta_de_la_plantilla_distinto_al_de_la_plancha_se_rechaza() {
    let pl = pl_a();
    let mut p = plantilla_plancha(&pl);
    p.pagina.ancho_mm = 50.0;
    p.bloques[0].w = 40.0;
    let r = renderizar_plancha(&p, &[json!({ "paciente": { "id_corto": "A" } })], &pl);
    assert!(!r.imprimible);
}

#[test]
fn planchas_valores_hostiles_en_plancha_no_inyectan_estructura() {
    let lista = [json!({ "paciente": { "id_corto": "</div></section><script>x</script>" } })];
    let r = renderizar_plancha(&plantilla_plancha(&pl_a()), &lista, &pl_a());
    assert!(!r.html.contains("<script>x"));
    assert_eq!(r.html.matches("<section").count(), 1);
}

// ───────────────────────── documentos ─────────────────────────

const PLANTILLAS: &[(&str, &str)] = &[
    (
        "autorizacion_terceros.md",
        include_str!("../../../../plantillas/consentimientos/autorizacion_terceros.md"),
    ),
    (
        "comunicacion_medico.md",
        include_str!("../../../../plantillas/consentimientos/comunicacion_medico.md"),
    ),
    (
        "consentimiento_spd.md",
        include_str!("../../../../plantillas/consentimientos/consentimiento_spd.md"),
    ),
    (
        "info_rgpd.md",
        include_str!("../../../../plantillas/consentimientos/info_rgpd.md"),
    ),
    (
        "recibi_devolucion.md",
        include_str!("../../../../plantillas/consentimientos/recibi_devolucion.md"),
    ),
    (
        "revocacion.md",
        include_str!("../../../../plantillas/consentimientos/revocacion.md"),
    ),
];

fn plantilla_doc(f: &str) -> &'static str {
    PLANTILLAS
        .iter()
        .find(|(n, _)| *n == f)
        .map(|(_, t)| *t)
        .expect("plantilla")
}

fn datos_completos() -> Map<String, Value> {
    VARIABLES_DOCUMENTO
        .iter()
        .map(|v| (v.to_string(), json!(format!("valor de {v}"))))
        .collect()
}

fn obj(v: Value) -> Map<String, Value> {
    v.as_object().cloned().expect("objeto")
}

#[test]
fn documentos_estan_las_6_plantillas() {
    let dir = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../plantillas/consentimientos"
    );
    let mut f: Vec<String> = std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .filter(|n| n.ends_with(".md"))
        .collect();
    f.sort();
    let nombres: Vec<&str> = PLANTILLAS.iter().map(|(n, _)| *n).collect();
    assert_eq!(f, nombres);
}

#[test]
fn documentos_plantilla_solo_variables_conocidas() {
    for (f, txt) in PLANTILLAS {
        for v in variables_de(txt) {
            assert!(
                VARIABLES_DOCUMENTO.contains(&v.as_str()),
                "{f}: variable desconocida {v}"
            );
        }
    }
}

#[test]
fn documentos_plantilla_con_datos_completos_no_deja_llaves_ni_marcador() {
    let re = regex::Regex::new("(?i)borrador").unwrap();
    for (f, txt) in PLANTILLAS {
        let r = renderizar_documento(txt, &datos_completos());
        assert!(
            !r.texto.contains("{{") && !r.texto.contains("}}"),
            "{f}: llaves"
        );
        assert!(!r.texto.contains('⟦'), "{f}");
        assert!(!r.texto.contains("<!--"), "{f}");
        assert!(r.faltan.is_empty(), "{f}");
        // 'esBorrador' in r: el struct no tiene ese campo.
        assert!(serde_json::to_value(&r)
            .unwrap()
            .get("esBorrador")
            .is_none());
        assert!(!re.is_match(&r.texto), "{f}");
        assert_eq!(r.hash, sha256_hex(&r.texto), "{f}");
    }
}

#[test]
fn documentos_plantilla_con_una_variable_menos_faltan_marcador_no_definitivo() {
    for (f, txt) in PLANTILLAS {
        for v in variables_de(txt) {
            if VARIABLES_OPCIONALES.contains(&v.as_str()) {
                continue;
            }
            let mut d = datos_completos();
            d.remove(&v);
            let r = renderizar_documento(txt, &d);
            assert_eq!(r.faltan, std::slice::from_ref(&v), "{f}");
            assert!(r.texto.contains(&format!("⟦{v}⟧")), "{f}: {v}");
            assert!(!r.imprimible_definitivo, "{f}: {v}");
        }
    }
}

#[test]
fn documentos_plantilla_valores_en_blanco_invisibles_faltan() {
    for (f, txt) in PLANTILLAS {
        let vars = variables_de(txt);
        // `undefined` = la clave no está.
        for mal in [
            Some(json!("")),
            Some(json!("   ")),
            Some(Value::Null),
            None,
            Some(json!("\u{200B}")),
            Some(json!("\n\t")),
        ] {
            let mut d = datos_completos();
            match &mal {
                Some(v) => {
                    d.insert("firmante.nombre".into(), v.clone());
                }
                None => {
                    d.remove("firmante.nombre");
                }
            }
            let r = renderizar_documento(txt, &d);
            if vars.iter().any(|v| v == "firmante.nombre") {
                assert_eq!(r.faltan, ["firmante.nombre"], "{f}: {mal:?}");
            }
        }
    }
}

#[test]
fn documentos_revocacion_motivo_opcional_vacio_no_indicado_y_no_bloquea() {
    let mut d = datos_completos();
    d.insert("motivo".into(), json!("  "));
    let r = renderizar_documento(plantilla_doc("revocacion.md"), &d);
    assert!(r.texto.contains("Motivo (opcional): no indicado"));
    assert!(!r.faltan.iter().any(|f| f == "motivo"));
}

#[test]
fn documentos_info_rgpd_a_completar_impide_el_definitivo() {
    let r = renderizar_documento(plantilla_doc("info_rgpd.md"), &datos_completos());
    assert!(!r.imprimible_definitivo);
    assert!(r.sin_completar.len() >= 2);
}

// ── valores hostiles ──

const P: &str = "Hola {{paciente.nombre_completo}}, firma {{firmante.nombre}}.";
fn dd(a: Value) -> Map<String, Value> {
    obj(json!({ "paciente.nombre_completo": a, "firmante.nombre": "B" }))
}

#[test]
fn documentos_llaves_en_un_valor_no_se_reevaluan() {
    for v in [
        "{{firmante.nombre}}",
        "{{{firmante.nombre}}}",
        "{{{{x}}}}",
        "}}}",
        "{{{",
        "}}{{",
        "{{ {{ }} }}",
        "{{",
        "}}",
    ] {
        let r = renderizar_documento(P, &dd(json!(v)));
        assert!(
            !r.texto.contains("{{") && !r.texto.contains("}}"),
            "{v} => {}",
            r.texto
        );
        assert!(r.faltan.is_empty());
        assert!(!r.avisos.is_empty(), "debe avisar de la neutralización");
    }
}

#[test]
fn documentos_saltos_de_linea_no_abren_parrafos() {
    let r = renderizar_documento(
        P,
        &dd(json!("Ana\n\n# Título falso\r\n---\u{2028}x\u{2029}y")),
    );
    let linea = r.texto.split('\n').next().unwrap();
    assert!(
        linea.contains("Ana") && linea.contains("Título falso") && linea.contains("x y"),
        "{linea}"
    );
    assert_eq!(r.texto.split('\n').count(), 1);
}

#[test]
fn documentos_bloque_tabla_conserva_saltos_pero_no_u2028() {
    let r = renderizar_documento(
        "{{tabla_envases_devueltos}}",
        &obj(json!({ "tabla_envases_devueltos": "a\nb\u{2028}c\r\nd" })),
    );
    assert_eq!(r.texto, "a\nb c\nd");
}

#[test]
fn documentos_objetos_arrays_booleanos_nan_infinity_no_se_imprimen() {
    // NaN e ±Infinity no caben en un `Value`: llegan como null.
    assert!(serde_json::Number::from_f64(f64::INFINITY).is_none());
    let re = regex::Regex::new(r"\[object|true|false|NaN|Infinity|a,b").unwrap();
    for v in [
        json!({}),
        json!([]),
        json!(["a", "b"]),
        json!(true),
        json!(false),
        Value::Null,
    ] {
        let r = renderizar_documento(P, &dd(v.clone()));
        assert!(
            !re.is_match(r.texto.split(',').next().unwrap()),
            "{v} => {}",
            r.texto
        );
        assert_eq!(r.faltan, ["paciente.nombre_completo"], "{v}");
    }
}

#[test]
fn documentos_numero_0_es_valor_valido() {
    let r = renderizar_documento(
        "{{documento.version}}",
        &obj(json!({ "documento.version": 0 })),
    );
    assert_eq!(r.texto, "0");
    assert!(r.faltan.is_empty());
}

#[test]
fn documentos_valor_largo_avisa_y_bloquea_el_definitivo() {
    let r = renderizar_documento(P, &dd(json!("x".repeat(5000))));
    assert!(r.avisos.iter().any(|a| a.contains("recortado")));
    assert!(!r.imprimible_definitivo);
}

#[test]
fn documentos_tabla_larga_recortada_tambien_bloquea() {
    let r = renderizar_documento(
        "{{tabla_envases_devueltos}}",
        &obj(json!({ "tabla_envases_devueltos": "línea\n".repeat(1000) })),
    );
    assert!(!r.imprimible_definitivo);
}

#[test]
fn documentos_recorte_no_parte_un_par_sustituto() {
    let r = renderizar_documento(
        "{{motivo}}",
        &obj(json!({ "motivo": format!("{}😀b", "a".repeat(299)) })),
    );
    // Un `String` de Rust siempre está bien formado; lo que se comprueba es que el emoji no salga a medias.
    assert!(!r.texto.contains('\u{FFFD}'));
    assert!(r.texto.ends_with('😀') || !r.texto.contains('😀'));
}

#[test]
fn documentos_surrogates_sueltos_imposibles_en_rust() {
    // 'x\uD800y' no cabe en un String: UTF-16 con un sustituto suelto no se puede convertir.
    assert!(String::from_utf16(&[0x78, 0xD800, 0x79]).is_err());
    let a = renderizar_documento("{{motivo}}", &obj(json!({ "motivo": "x\u{FFFD}y" })));
    assert_eq!(a.hash, sha256_hex(&a.texto));
}

#[test]
fn documentos_1_mb_no_revienta_y_avisa() {
    let t0 = Instant::now();
    let r = renderizar_documento(P, &dd(json!("é".repeat(1_000_000))));
    let tope = if cfg!(debug_assertions) { 50_000 } else { 5000 };
    assert!(t0.elapsed().as_millis() < tope);
    assert!(!r.avisos.is_empty());
    assert!(!r.imprimible_definitivo);
}

#[test]
fn documentos_prototype_pollution_datos_con_proto_constructor_no_se_usan() {
    let datos: Map<String, Value> = serde_json::from_str(
        r#"{"__proto__":"HACK","constructor":"HACK","paciente.nombre_completo":"Ok"}"#,
    )
    .unwrap();
    let r = renderizar_documento(
        "{{__proto__}} {{constructor}} {{toString}} {{paciente.nombre_completo}}",
        &datos,
    );
    assert!(r.faltan.iter().any(|f| f == "toString"));
    let vacio = renderizar_documento(
        "{{__proto__}}{{constructor}}{{hasOwnProperty}}",
        &Map::new(),
    );
    assert_eq!(vacio.faltan, ["__proto__", "constructor", "hasOwnProperty"]);
}

#[test]
fn documentos_null_bytes_y_bidi_conservan_el_hash() {
    let r = renderizar_documento("{{motivo}}", &obj(json!({ "motivo": "a\u{0}b\u{202E}c" })));
    assert_eq!(r.hash.len(), 64);
}

#[test]
fn documentos_llaves_sueltas_en_la_plantilla_no_pasan_por_imprimible() {
    for p in [
        "Hola {{}} x",
        "Hola {{ }} x",
        "Hola {{ x",
        "Hola }} x",
        "a {{b{c}} d",
    ] {
        let r = renderizar_documento(p, &Map::new());
        if r.texto.contains("{{") || r.texto.contains("}}") {
            assert!(!r.imprimible_definitivo, "{p}");
        }
    }
}

#[test]
fn documentos_a_completar_sin_cerrar_o_minusculas_bloquea() {
    for p in [
        "x [A COMPLETAR sin cerrar",
        "x [a completar]",
        "x [A  COMPLETAR]",
    ] {
        assert!(
            !renderizar_documento(p, &Map::new()).imprimible_definitivo,
            "{p}"
        );
    }
}

#[test]
fn documentos_valor_con_a_completar_bloquea() {
    assert!(
        !renderizar_documento("{{motivo}}", &obj(json!({ "motivo": "[A COMPLETAR]" })))
            .imprimible_definitivo
    );
}

#[test]
fn documentos_comentario_borrador_no_se_imprime_ni_marca() {
    let r = renderizar_documento("<!-- borrador v1 -->\nHola", &Map::new());
    assert!(serde_json::to_value(&r)
        .unwrap()
        .get("esBorrador")
        .is_none());
    assert_eq!(r.texto, "Hola");
    assert_eq!(
        renderizar_documento("Hola BORRADOR", &Map::new()).texto,
        "Hola BORRADOR"
    );
}

#[test]
fn documentos_variables_dentro_de_comentarios_no_faltan() {
    let r = renderizar_documento("<!-- {{farmacia.nombre}} -->\nHola", &Map::new());
    assert!(r.faltan.is_empty());
}

#[test]
fn documentos_comentario_sin_cerrar_no_es_definitivo() {
    let r = renderizar_documento(
        "Hola\n<!-- BORRADOR sin cerrar {{farmacia.nombre}}",
        &Map::new(),
    );
    assert!(!r.imprimible_definitivo);
}

#[test]
fn documentos_valor_con_inicio_de_comentario_no_se_trata_como_comentario() {
    let r = renderizar_documento("{{motivo}} fin", &obj(json!({ "motivo": "<!-- x" })));
    assert!(r.texto.ends_with(" fin"));
}

#[test]
fn documentos_hash_estable_y_sensible_a_un_caracter() {
    let base = datos_completos();
    let p = "# T\n{{farmacia.nombre}} · {{paciente.nombre_completo}}";
    let a = renderizar_documento(p, &base);
    let b = renderizar_documento(p, &base);
    assert_eq!(a.hash, b.hash);
    for campo in ["farmacia.nombre", "paciente.nombre_completo"] {
        let t = base[campo].as_str().unwrap().to_string();
        let mut sin_ultimo = t.clone();
        sin_ultimo.pop();
        for m in [
            format!("{t}."),
            sin_ultimo,
            t.replacen('a', "á", 1),
            format!(" {t}x"),
        ] {
            let mut c = base.clone();
            c.insert(campo.into(), json!(m.clone()));
            assert_ne!(renderizar_documento(p, &c).hash, a.hash, "{campo} -> {m}");
        }
    }
    assert_ne!(renderizar_documento(&format!("{p} "), &base).hash, a.hash);
    assert_ne!(
        renderizar_documento(&p.replacen('#', "##", 1), &base).hash,
        a.hash
    );
}

// ── estadoConsentimientos ──

fn f(codigo: &str, version: f64, rev: Option<&str>) -> ConsentimientoFirmado {
    ConsentimientoFirmado {
        codigo: codigo.into(),
        version,
        revocado_en: rev.map(String::from),
        origen: None,
    }
}
fn vg(codigo: &str, version: f64) -> PlantillaVigente {
    PlantillaVigente {
        codigo: codigo.into(),
        version,
    }
}
fn vig() -> Vec<PlantillaVigente> {
    vec![vg("consentimiento_spd", 2.0), vg("info_rgpd", 1.0)]
}
fn req() -> Vec<String> {
    vec!["consentimiento_spd".into(), "info_rgpd".into()]
}
fn estado(
    fs: &[ConsentimientoFirmado],
    v: &[PlantillaVigente],
    r: &[String],
) -> crate::documentos::EstadoConsentimientos {
    estado_consentimientos(fs, v, r, &OpcionesEstadoConsentimientos::default())
}

#[test]
fn consentimientos_completo() {
    assert!(
        estado(
            &[
                f("consentimiento_spd", 2.0, None),
                f("info_rgpd", 1.0, None)
            ],
            &vig(),
            &req()
        )
        .completo
    );
}

#[test]
fn consentimientos_nada_firmado() {
    let e = estado(&[], &vig(), &req());
    assert_eq!(e.faltan, req());
    assert!(!e.completo);
}

#[test]
fn consentimientos_version_antigua_desactualizado() {
    let e = estado(
        &[
            f("consentimiento_spd", 1.0, None),
            f("info_rgpd", 1.0, None),
        ],
        &vig(),
        &req(),
    );
    assert_eq!(e.desactualizados, ["consentimiento_spd"]);
    assert!(!e.completo);
}

#[test]
fn consentimientos_revocado_revocados() {
    let e = estado(
        &[
            f("consentimiento_spd", 2.0, Some("2026-01-01")),
            f("info_rgpd", 1.0, None),
        ],
        &vig(),
        &req(),
    );
    assert_eq!(e.revocados, ["consentimiento_spd"]);
    assert!(!e.completo);
}

#[test]
fn consentimientos_revocado_y_refirmado_misma_version_vigente() {
    let e = estado(
        &[
            f("consentimiento_spd", 2.0, Some("2026-01-01")),
            f("consentimiento_spd", 2.0, None),
            f("info_rgpd", 1.0, None),
        ],
        &vig(),
        &req(),
    );
    assert!(e.completo);
}

#[test]
fn consentimientos_v1_revocada_v2_refirmada_vigente_y_al_reves_revocado() {
    let a = estado(
        &[
            f("consentimiento_spd", 1.0, Some("x")),
            f("consentimiento_spd", 2.0, None),
            f("info_rgpd", 1.0, None),
        ],
        &vig(),
        &req(),
    );
    assert!(a.completo);
    let b = estado(
        &[
            f("consentimiento_spd", 1.0, None),
            f("consentimiento_spd", 2.0, Some("x")),
            f("info_rgpd", 1.0, None),
        ],
        &vig(),
        &req(),
    );
    assert_eq!(b.revocados, ["consentimiento_spd"]);
}

#[test]
fn consentimientos_duplicados_identicos_no_cambian_nada() {
    let x = f("info_rgpd", 1.0, None);
    let e = estado(
        &[x.clone(), x.clone(), x, f("consentimiento_spd", 2.0, None)],
        &vig(),
        &req(),
    );
    assert!(e.completo);
}

#[test]
fn consentimientos_sin_plantilla_vigente_falta() {
    let e = estado(
        &[
            f("consentimiento_spd", 2.0, None),
            f("info_rgpd", 1.0, None),
        ],
        &[vg("info_rgpd", 1.0)],
        &req(),
    );
    assert_eq!(e.faltan, ["consentimiento_spd"]);
}

#[test]
fn consentimientos_versiones_raras_nunca_dan_completo() {
    for v in [f64::NAN, -1.0] {
        assert!(
            !estado(
                &[f("consentimiento_spd", v, None), f("info_rgpd", 1.0, None)],
                &vig(),
                &req()
            )
            .completo,
            "{v}"
        );
    }
    // '2', undefined y null no caben en `version: f64`: no llegan al dominio.
    for v in [json!("2"), Value::Null] {
        assert!(
            serde_json::from_value::<ConsentimientoFirmado>(
                json!({ "codigo": "consentimiento_spd", "version": v })
            )
            .is_err(),
            "{v}"
        );
    }
    assert!(serde_json::from_value::<ConsentimientoFirmado>(
        json!({ "codigo": "consentimiento_spd" })
    )
    .is_err());
}

#[test]
fn consentimientos_plantillas_vigentes_duplicadas_manda_la_mayor() {
    let e = estado(
        &[f("info_rgpd", 1.0, None)],
        &[vg("info_rgpd", 1.0), vg("info_rgpd", 3.0)],
        &["info_rgpd".into()],
    );
    assert!(!e.completo);
}

#[test]
fn consentimientos_requeridos_vacio_completo_y_codigos_repetidos_no_duplican() {
    assert!(estado(&[], &[], &[]).completo);
    assert_eq!(
        estado(&[], &vig(), &["info_rgpd".into(), "info_rgpd".into()]).faltan,
        ["info_rgpd"]
    );
}

#[test]
fn consentimientos_revocado_en_blanco_no_cuenta_como_revocado() {
    assert!(
        estado(
            &[f("info_rgpd", 1.0, Some(""))],
            &vig(),
            &["info_rgpd".into()]
        )
        .completo
    );
}

#[test]
fn consentimientos_codigo_no_requerido_no_afecta() {
    assert!(
        estado(
            &[f("otro", 1.0, Some("x")), f("info_rgpd", 1.0, None)],
            &vig(),
            &["info_rgpd".into()]
        )
        .completo
    );
}
