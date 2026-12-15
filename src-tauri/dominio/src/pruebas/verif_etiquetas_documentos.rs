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
        assert!(!re_onerror.is_match(&sin_comillas) || !re_onerror_tag.is_match(&r.html), "atributo inyectado: {h}");
        // el número de <div que abre debe ser el estructural (1 etq + 1 por bloque)
        let divs = re_div.find_iter(&r.html).count();
        assert_eq!(divs, 1 + p.bloques.len(), "divs={divs}: se inyectó un <div> ({h})");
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
    for ruta in ["__proto__", "constructor", "toString", "__proto__.x", "paciente.__proto__", "paciente.constructor"] {
        let r = resolver_variables(&format!("a {{{{{ruta}}}}} b"), &json!({ "paciente": { "nombre_completo": "X" } }));
        assert_eq!(r.faltan, [ruta]);
        assert!(r.texto.contains('⟦'));
    }
}

#[test]
fn etiquetas_ruta_permitida_con_datos_que_tienen_proto_propio_no_contamina() {
    let datos: Value = serde_json::from_str(r#"{"__proto__":{"nombre":"HACK"},"farmacia":{"__proto__":{"nombre":"HACK2"}}}"#).unwrap();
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
    let mut casos: Vec<Value> = vec![json!(""), json!("   "), json!("\t\n"), Value::Null, json!({}), json!([]), json!(true)];
    casos.push(Value::Null); // undefined
    for v in casos {
        let r = resolver_variables("{{paciente.nombre_completo}}", &json!({ "paciente": { "nombre_completo": v } }));
        assert_eq!(r.faltan, ["paciente.nombre_completo"], "{v}");
    }
    let r = resolver_variables("{{paciente.nombre_completo}}", &json!({ "paciente": {} }));
    assert_eq!(r.faltan, ["paciente.nombre_completo"], "ausente");
}

#[test]
fn etiquetas_valores_invisibles_cuentan_como_faltantes() {
    for v in ["\u{200B}", "\u{200B}\u{200B}", "\u{0}", "\u{202E}", " \u{200B} ", "\u{2060}"] {
        let r = resolver_variables("{{paciente.nombre_completo}}", &json!({ "paciente": { "nombre_completo": v } }));
        assert_eq!(r.faltan, ["paciente.nombre_completo"], "{v:?}");
    }
}

#[test]
fn etiquetas_numero_0_es_un_valor_valido_nan_no() {
    assert!(resolver_variables("{{paciente.id_corto}}", &json!({ "paciente": { "id_corto": 0 } })).faltan.is_empty());
    // NaN no cabe en un `Value`: `Number::from_f64(NaN)` es None, así que llega como null y falta.
    assert!(serde_json::Number::from_f64(f64::NAN).is_none());
    assert_eq!(resolver_variables("{{paciente.id_corto}}", &json!({ "paciente": { "id_corto": null } })).faltan, ["paciente.id_corto"]);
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
    assert!(r.html.contains(&"A".repeat(1_000_000)), "texto recortado en silencio");
}

#[test]
fn etiquetas_escapar_html_escapa_los_5_caracteres() {
    assert_eq!(escapar_html("<>&\"'"), "&lt;&gt;&amp;&quot;&#39;");
}

#[test]
fn etiquetas_el_css_permite_partir_palabras_largas() {
    let r = renderizar_etiqueta(&plantilla_base(), &datos_ok());
    let re = regex::Regex::new(r"overflow-wrap:\s*(anywhere|break-word)|word-break:\s*(break-all|break-word)").unwrap();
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
    let rutas = ["farmacia.nombre", "farmacia.telefono", "paciente.nombre_completo", "preparacion.id_publico",
        "periodo.inicio", "periodo.fin", "preparacion.caducidad", "prep.iniciales", "val.iniciales"];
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
    assert!(!renderizar_etiqueta(&plantilla_base(), &sin).imprimible, "undefined");
    for t in [json!([]), json!("x"), json!({}), Value::Null] {
        let r = renderizar_etiqueta(&plantilla_base(), &con(&datos_ok(), json!({ "tomas": t })));
        assert!(!r.imprimible, "{t}");
    }
}

#[test]
fn etiquetas_aparte_mal_formado_nunca_imprime_sin_avisar() {
    for a in [json!("paracetamol"), json!({ "0": "x" }), json!([{ "nombre": "Sintrom" }]), json!([42])] {
        let r = renderizar_etiqueta(&plantilla_base(), &con(&datos_ok(), json!({ "aparte": a })));
        assert!(!r.imprimible, "{a}");
    }
}

#[test]
fn etiquetas_aparte_valido_aparece_en_la_etiqueta() {
    let r = renderizar_etiqueta(&plantilla_base(), &con(&datos_ok(), json!({ "aparte": ["Sintrom 4 mg", "Insulina"] })));
    assert!(r.html.contains("ADMINISTRAR APARTE: Sintrom 4 mg; Insulina"));
}

#[test]
fn etiquetas_tomas_lote_o_caducidad_ausentes_solo_espacio_invisibles_marcador_y_no_imprimible() {
    for mal in [Some(json!("")), Some(json!("   ")), Some(json!("\t")), Some(json!("\u{200B}")), None, Some(Value::Null)] {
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
            assert!(r.html.contains(if campo == "lote" { "⟦lote⟧" } else { "⟦caducidad⟧" }), "{campo}={mal:?}");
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
        assert!(!renderizar_etiqueta(&plantilla_base(), &d).imprimible, "{campo}");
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
    let r = renderizar_etiqueta(&plantilla_base(), &con(&datos_ok(), json!({ "tomas": tomas })));
    for l in ["LOTE-A", "LOTE-B", "LOTE-C", "2027-01", "2027-02", "2027-03"] {
        assert!(r.html.contains(l), "{l}");
    }
    let t: Vec<TomaEntrada> = serde_json::from_value(tomas).unwrap();
    assert_eq!(filas_tabla_tomas(&t).len(), 3);
    assert!(r.imprimible, "{}", r.problemas.join("|"));
}

#[test]
fn etiquetas_un_solo_medicamento_sin_traza_entre_muchos_con_traza_marca_solo_la_fila_mala() {
    let mut d = datos_ok();
    d["tomas"][0]["medicamentos"].as_array_mut().unwrap().push(json!({ "nombre": "Otro", "unidades": 1, "lote": "", "caducidad": "2027-01" }));
    let r = renderizar_etiqueta(&plantilla_base(), &d);
    assert!(!r.imprimible);
    assert!(r.faltan.iter().any(|f| f.contains("lote_caducidad")));
}

#[test]
fn etiquetas_tomas_con_estructura_rota_lanza_o_bloquea_nunca_imprime() {
    for t in [json!([null]), json!([{ "fecha": "x", "momentoNombre": "y" }]), json!([{ "fecha": "x", "momentoNombre": "y", "medicamentos": [null] }])] {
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
    for (a, h, t) in [(0.0, 5.0, 8.0), (-1.0, 5.0, 8.0), (5.0, 0.0, 8.0), (n, 5.0, 8.0), (5.0, n, 8.0), (5.0, 5.0, 0.0), (5.0, 5.0, n), (f64::INFINITY, 5.0, 8.0)] {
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
    let r = renderizar_etiqueta(&tipada(&con(&plantilla_base_v(), json!({ "fuente_base_pt": 1e7 }))), &datos_ok());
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
        ("ancho string", J(|p| p["pagina"]["ancho_mm"] = json!("100"))),
        ("margenes negativos", J(|p| p["margenes_mm"] = json!([-1, 3, 3, 3]))),
        ("margenes sin área", J(|p| p["margenes_mm"] = json!([80, 3, 80, 3]))),
        ("margenes longitud", J(|p| p["margenes_mm"] = json!([3, 3, 3]))),
        ("fuente 0", J(|p| p["fuente_base_pt"] = json!(0))),
        ("fuente string", J(|p| p["fuente_base_pt"] = json!("7"))),
        ("bloque w 0", J(|p| p["bloques"][0]["w"] = json!(0))),
        ("bloque h 0", J(|p| p["bloques"][0]["h"] = json!(0))),
        ("bloque w negativo", J(|p| p["bloques"][0]["w"] = json!(-4))),
        ("bloque x NaN", T(|p| p.bloques[0].x = f64::NAN)),
        ("bloque y string", J(|p| p["bloques"][0]["y"] = json!("0"))),
        ("bloque fuera por derecha", J(|p| p["bloques"][0]["x"] = json!(50))),
        ("bloque fuera por abajo", J(|p| p["bloques"][0]["y"] = json!(200))),
        ("tipo desconocido", J(|p| p["bloques"][0]["tipo"] = json!("script"))),
        ("tipo __proto__", J(|p| p["bloques"][0]["tipo"] = json!("__proto__"))),
        ("tam_pt negativo", J(|p| p["bloques"][0]["tam_pt"] = json!(-3))),
        ("tam_pt NaN", T(|p| p.bloques[0].tam_pt = Some(f64::NAN))),
        ("codigo sin simbologia", J(|p| {
            p["bloques"][4].as_object_mut().unwrap().remove("simbologia");
        })),
        ("codigo simbologia rara", J(|p| p["bloques"][4]["simbologia"] = json!("x\" onload=\""))),
        ("texto sin contenido", J(|p| p["bloques"][0]["contenido"] = json!(""))),
        ("columna desconocida", J(|p| p["bloques"][2]["columnas"] = json!(["hack"]))),
        ("bloques no lista", J(|p| p["bloques"] = json!({}))),
        ("orientacion rara", J(|p| p["pagina"]["orientacion"] = json!("diagonal"))),
    ];
    for (nombre, f) in malas {
        match f {
            J(f) => {
                let mut p = plantilla_base_v();
                f(&mut p);
                assert!(!validar_plantilla(&p).is_empty(), "no detectó el fallo: {nombre}");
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
                assert!(!validar_plantilla(&serde_json::to_value(&p).unwrap()).is_empty(), "no detectó el fallo: {nombre}");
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
            out.push((f, c, r2(p.margen_izq_mm + (c - 1.0) * p.paso_h_mm), r2(p.margen_sup_mm + (f - 1.0) * p.paso_v_mm)));
            c += 1.0;
        }
        f += 1.0;
    }
    let saltar = if todas { 0.0 } else { p.primera_libre.unwrap_or(1.0) - 1.0 };
    out.split_off((saltar as usize).min(out.len()))
}

fn posiciones(p: &Plancha, todas: bool) -> Vec<(f64, f64, f64, f64)> {
    posiciones_plancha(p, todas).into_iter().map(|x| (x.fila, x.columna, x.x_mm, x.y_mm)).collect()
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
        assert_eq!(posiciones(&p, false), referencia_posiciones(&p, false), "{p:?}");
        assert_eq!(posiciones(&p, true), referencia_posiciones(&p, true));
        // sin primera_libre = 1
        let q = Plancha { primera_libre: None, ..p.clone() };
        assert_eq!(posiciones(&q, false), referencia_posiciones(&Plancha { primera_libre: Some(1.0), ..p }, false));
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
        let p = Plancha { primera_libre: Some(f64::from(k)), ..pl_a() };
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
            let pl = Plancha { primera_libre: Some(primera as f64), ..pl_a() };
            let lista: Vec<Value> = (0..n).map(id).collect();
            let r = renderizar_plancha(&plantilla_plancha(&pl), &lista, &pl);
            let huecos = 14 - primera + 1;
            let esperadas = if n <= huecos { 1 } else { 1 + (n - huecos).div_ceil(14) };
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
    let pl = Plancha { primera_libre: Some(5.0), ..pl_a() };
    let lista: Vec<Value> = (0..20).map(|i| json!({ "paciente": { "id_corto": format!("X{i}") } })).collect();
    let r = renderizar_plancha(&plantilla_plancha(&pl), &lista, &pl);
    let re = regex::Regex::new(r#"class="etq" style="left:([\d.]+)mm;top:([\d.]+)mm;"#).unwrap();
    let cajas: Vec<(f64, f64)> = re.captures_iter(&r.html).map(|m| (m[1].parse().unwrap(), m[2].parse().unwrap())).collect();
    assert_eq!(cajas.len(), 20);
    let rf = referencia_posiciones(&pl, false);
    assert_eq!(cajas[0], (rf[0].2, rf[0].3));
    let hoja1: std::collections::HashSet<String> = cajas[..10].iter().map(|c| format!("{},{}", c.0, c.1)).collect();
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
    let lista = [json!({ "paciente": { "id_corto": "A" } }), json!({}), json!({ "paciente": { "id_corto": "C" } })];
    let r = renderizar_plancha(&plantilla_plancha(&pl_a()), &lista, &pl_a());
    assert!(!r.imprimible);
    assert!(r.problemas.iter().any(|p| p.starts_with("Etiqueta 2:")));
}

#[test]
fn planchas_plancha_invalida_rechazada() {
    let n = f64::NAN;
    let malas: Vec<(&str, Plancha)> = vec![
        ("primera_libre 0", Plancha { primera_libre: Some(0.0), ..pl_a() }),
        ("primera_libre 15", Plancha { primera_libre: Some(15.0), ..pl_a() }),
        ("primera_libre 1.5", Plancha { primera_libre: Some(1.5), ..pl_a() }),
        ("primera_libre NaN", Plancha { primera_libre: Some(n), ..pl_a() }),
        ("filas 0", Plancha { filas: 0.0, ..pl_a() }),
        ("columnas -1", Plancha { columnas: -1.0, ..pl_a() }),
        ("filas 2.5", Plancha { filas: 2.5, ..pl_a() }),
        ("paso menor que etiqueta", Plancha { paso_h_mm: 50.0, ..pl_a() }),
        ("no cabe en A4", Plancha { filas: 9.0, ..pl_a() }),
        ("ancho NaN", Plancha { ancho_etiqueta_mm: n, ..pl_a() }),
        ("margen negativo", Plancha { margen_sup_mm: -1.0, ..pl_a() }),
    ];
    for (nombre, pl) in malas {
        let r = renderizar_plancha(&plantilla_plancha(&pl_a()), &[json!({ "paciente": { "id_corto": "A" } })], &pl);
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
