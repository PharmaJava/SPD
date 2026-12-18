//! Traducción de `tests/cima.test.ts` (mismas aserciones, respuestas simuladas).

use std::time::Duration;

use serde_json::{json, Value};

use super::http_simulado::{redir, resp, ClienteSimulado, Simulada};
use crate::cima::*;
use crate::contrato::{DescripcionEstado, RespuestaCima};
use crate::http::{ClienteHttp, ErrorHttp};

fn ficha() -> Value {
    json!({
        "nregistro": "65432", "nombre": "METFORMINA CINFA 850 mg COMPRIMIDOS RECUBIERTOS CON PELICULA EFG", "labtitular": "LABORATORIOS CINFA",
        "formaFarmaceutica": { "id": 1, "nombre": "COMPRIMIDO RECUBIERTO CON PELÍCULA" }, "receta": true, "comerc": true, "psum": false, "triangulo": false, "conduc": false,
        "cpresc": "Con receta médica",
        "principiosActivos": [{ "nombre": "METFORMINA HIDROCLORURO", "cantidad": "850", "unidad": "mg" }],
        "presentaciones": [{ "cn": "654321", "nombre": "METFORMINA CINFA 850 mg COMPRIMIDOS RECUBIERTOS CON PELICULA EFG, 50 comprimidos", "comerc": true }, { "cn": "654322", "nombre": "X, 100 comprimidos" }],
        "docs": [{ "tipo": 1, "url": "https://cima.aemps.es/cima/pdfs/ft/65432/FT_65432.pdf" }, { "tipo": 2, "url": "https://cima.aemps.es/cima/pdfs/p/65432/P_65432.pdf" }],
    })
}

const SECCION3: &str = "<p>Comprimidos recubiertos con película, blancos, redondos, biconvexos, con ranura en una cara y grabado &quot;M 850&quot;.</p>";

fn con(f: Value, cambios: Value) -> Value {
    let mut f = f;
    for (k, v) in cambios.as_object().unwrap() {
        f[k] = v.clone();
    }
    f
}

fn sin_espera(_: Duration) {}

fn opciones() -> OpcionesCima<'static> {
    OpcionesCima {
        tiempo: Duration::from_millis(TIEMPO_LIMITE_CIMA_MS),
        esperar: &sin_espera,
    }
}

/// Simulador por ruta: `medicamento` y `seccion` (404 si no se da).
fn simular(
    medicamento: impl Fn() -> Simulada + Send + Sync + 'static,
    seccion: Option<Box<dyn Fn() -> Simulada + Send + Sync>>,
) -> ClienteSimulado {
    ClienteSimulado::new(move |url, _| {
        if url.contains("/medicamento?") {
            medicamento()
        } else if url.contains("docSegmentado") {
            seccion
                .as_ref()
                .map(|s| s())
                .unwrap_or_else(|| resp(404, ""))
        } else {
            panic!("ruta inesperada {url}")
        }
    })
}

fn consultar(c: &ClienteSimulado, cn: &str) -> RespuestaCima {
    consultar_cima(&json!(cn), Some(c as &dyn ClienteHttp), &opciones()).unwrap()
}

fn cima_con(
    medicamento: impl Fn() -> Simulada + Send + Sync + 'static,
    seccion: Option<Box<dyn Fn() -> Simulada + Send + Sync>>,
) -> (ClienteSimulado, RespuestaCima) {
    let c = simular(medicamento, seccion);
    let r = consultar(&c, "654321");
    (c, r)
}

fn seccion(s: &'static str) -> Option<Box<dyn Fn() -> Simulada + Send + Sync>> {
    Some(Box::new(move || resp(200, s)))
}

fn json_ok(v: Value) -> impl Fn() -> Simulada + Send + Sync + 'static {
    let s = v.to_string();
    move || resp(200, s.clone())
}

fn aviso(r: &RespuestaCima) -> &str {
    r.aviso.as_deref().unwrap_or("")
}

#[test]
fn exito_completo_ficha_y_seccion_3_propuesta_de_descripcion_y_aptitud() {
    let (s, r) = cima_con(json_ok(ficha()), seccion(SECCION3));
    assert!(r.disponible);
    let m = r.medicamento.as_ref().unwrap();
    assert_eq!(m.cn, "654321");
    assert_eq!(m.nregistro.as_deref(), Some("65432"));
    assert!(m
        .principios_activos
        .as_deref()
        .unwrap()
        .contains("METFORMINA HIDROCLORURO 850 mg"));
    assert_eq!(m.unidades_envase, Some(50.0));
    assert_eq!(m.receta, Some(true));
    assert_eq!(m.descripcion_estado, DescripcionEstado::Propuesta);
    assert!(r
        .descripcion
        .as_ref()
        .unwrap()
        .colores
        .contains(&"blanco".to_string()));
    assert_eq!(
        m.ranurado, None,
        "la divisibilidad la marca el farmacéutico"
    );
    assert_eq!(
        m.spd_aptitud, None,
        "la aptitud propuesta no se aplica sola"
    );
    assert_eq!(
        m.url_ficha_tecnica.as_deref(),
        Some("https://cima.aemps.es/cima/pdfs/ft/65432/FT_65432.pdf")
    );
    let u = s.urls();
    assert_eq!(u.len(), 2);
    assert!(u[0].ends_with("medicamento?cn=654321"));
    assert!(u[1].contains("nregistro=65432") && u[1].contains("seccion=3"));
}

#[test]
fn a_cima_solo_viaja_el_cn_la_url_no_lleva_nada_mas() {
    let (s, _) = cima_con(json_ok(ficha()), seccion(SECCION3));
    assert_eq!(
        s.urls()[0],
        "https://cima.aemps.es/cima/rest/medicamento?cn=654321"
    );
    // Añadido: ninguna cabecera salvo Accept.
    for p in s.pedidas.lock().unwrap().iter() {
        assert_eq!(p.cabeceras.keys().collect::<Vec<_>>(), vec!["Accept"]);
    }
}

#[test]
fn cn_de_7_cifras_se_descarta_el_digito_de_control_sin_validarlo() {
    let s = simular(json_ok(ficha()), seccion(SECCION3));
    let r = consultar(&s, "6543219");
    assert!(r.disponible);
    assert!(s.urls()[0].ends_with("cn=654321"));
}

#[test]
fn cn_no_valido_fallo_sin_llamar_a_la_red() {
    let s = ClienteSimulado::new(|_, _| resp(200, "{}"));
    for cn in [
        json!(""),
        json!("12345"),
        json!("12345678"),
        json!("abcdef"),
        json!("65 4321"),
        json!("654321; DROP"),
        Value::Null,
        json!(654321),
    ] {
        let r = consultar_cima(&cn, Some(&s as &dyn ClienteHttp), &opciones());
        assert_eq!(r.unwrap_err().codigo, "CN_NO_VALIDO", "{cn}");
    }
    assert_eq!(s.urls().len(), 0);
}

#[test]
fn e404_disponible_false_con_aviso() {
    let (_, r) = cima_con(|| resp(404, "not found"), None);
    assert!(!r.disponible);
    assert!(aviso(&r).to_lowercase().contains("no tiene"));
}

#[test]
fn e204_sin_cuerpo_y_200_vacio_no_son_exito() {
    for (st, c) in [(204, ""), (200, ""), (200, "   \n")] {
        let (_, r) = cima_con(move || resp(st, c), None);
        assert!(!r.disponible);
    }
}

#[test]
fn e200_con_objeto_vacio_o_sin_nombre_no_es_exito() {
    for c in [
        "{}",
        "{\"nregistro\":\"1\"}",
        "{\"nombre\":\"\"}",
        "{\"nombre\":\"   \"}",
        "{\"nombre\":5}",
    ] {
        let (_, r) = cima_con(move || resp(200, c), None);
        assert!(!r.disponible, "{c}");
    }
}

#[test]
fn json_invalido_disponible_false() {
    let (_, r) = cima_con(|| resp(200, "{\"nombre\": "), None);
    assert!(!r.disponible);
    assert!(aviso(&r).contains("no es JSON"));
}

#[test]
fn respuesta_html_pagina_de_error_disponible_false() {
    let (_, r) = cima_con(
        || {
            resp(
                200,
                "<!doctype html><html><body>Mantenimiento</body></html>",
            )
        },
        None,
    );
    assert!(!r.disponible);
}

#[test]
fn json_que_no_es_objeto_disponible_false() {
    for c in [
        "[]",
        "[{\"nombre\":\"X\"}]",
        "5",
        "null",
        "\"hola\"",
        "true",
    ] {
        let (_, r) = cima_con(move || resp(200, c), None);
        assert!(!r.disponible, "{c}");
    }
}

#[test]
fn tiempo_agotado_disponible_false_y_sin_reintento() {
    // El transporte real aplica el tiempo límite (probado en `http_real`); aquí, el fallo de tiempo que devuelve.
    let s = ClienteSimulado::new(|_, _| Simulada::Falla(ErrorHttp::Tiempo));
    let r = consultar(&s, "654321");
    assert!(!r.disponible);
    assert!(aviso(&r).contains("a tiempo"));
    assert_eq!(s.urls().len(), 1);
}

#[test]
fn el_cuerpo_que_se_cuelga_tambien_agota_el_tiempo() {
    let s = ClienteSimulado::new(|_, _| Simulada::CuerpoColgado(200));
    let r = consultar(&s, "654321");
    assert!(!r.disponible);
    assert!(aviso(&r).contains("a tiempo"));
}

#[test]
fn error_de_red_un_unico_reintento_y_luego_disponible_false() {
    let s = ClienteSimulado::new(|_, _| Simulada::Falla(ErrorHttp::Red("fetch failed".into())));
    let r = consultar(&s, "654321");
    assert!(!r.disponible);
    assert!(aviso(&r).contains("conexión"));
    assert_eq!(s.urls().len(), 2);
}

#[test]
fn error_de_red_que_se_recupera_en_el_reintento() {
    let f = ficha().to_string();
    let s = ClienteSimulado::new(move |url, n| {
        if url.contains("docSegmentado") {
            return resp(200, SECCION3);
        }
        if n == 0 {
            Simulada::Falla(ErrorHttp::Red("fetch failed".into()))
        } else {
            resp(200, f.clone())
        }
    });
    assert!(consultar(&s, "654321").disponible);
}

#[test]
fn e5xx_se_reintenta_una_vez() {
    let s = ClienteSimulado::new(|_, _| resp(503, "x"));
    assert!(!consultar(&s, "654321").disponible);
    assert_eq!(s.urls().len(), 2);
}

#[test]
fn otros_codigos_disponible_false_sin_reintento() {
    // El TS prueba [403, 429, 301, 400] con UNA llamada, pero su doble ignora `redirect: 'error'`: con el fetch
    // real un 301 es un error de red. El 301 se prueba aparte, con la semántica real (ver la doc de `cima.rs`).
    for st in [403, 429, 400] {
        let s = ClienteSimulado::new(move |_, _| resp(st, ""));
        let r = consultar(&s, "654321");
        assert!(!r.disponible, "{st}");
        assert_eq!(
            aviso(&r),
            format!("CIMA respondió con el estado {st}: no se usa.")
        );
        assert_eq!(s.urls().len(), 1);
    }
}

/// `redirect: 'error'` del TS: una redirección es un error de red (fetch rechaza). Se reintenta UNA vez, nunca se
/// sigue (ni siquiera a otra dirección de la AEMPS) y se da el aviso de «sin conexión».
#[test]
fn redireccion_es_error_de_red_un_reintento_aviso_de_conexion_y_no_se_sigue() {
    for st in [301, 302, 303, 307, 308] {
        let s = ClienteSimulado::new(move |_, _| {
            redir(st, "https://cima.aemps.es/cima/rest/medicamento?cn=111111")
        });
        let r = consultar(&s, "654321");
        assert!(!r.disponible, "{st}");
        assert_eq!(
            aviso(&r),
            "No hay conexión con CIMA ahora mismo. Se puede dar de alta el medicamento a mano.",
            "{st}"
        );
        assert_eq!(
            s.urls(),
            [
                "https://cima.aemps.es/cima/rest/medicamento?cn=654321",
                "https://cima.aemps.es/cima/rest/medicamento?cn=654321"
            ],
            "{st}"
        );
    }
    // Si el reintento responde bien, vale (como un error de red pasajero).
    let f = ficha().to_string();
    let s = ClienteSimulado::new(move |url, n| {
        if url.contains("docSegmentado") {
            resp(200, SECCION3)
        } else if n == 0 {
            redir(302, "https://evil.com/")
        } else {
            resp(200, f.clone())
        }
    });
    assert!(consultar(&s, "654321").disponible);
    assert!(!s.urls().iter().any(|u| u.contains("evil")));
}

/// Una redirección en la sección 3 tampoco se sigue: la ficha vale y se avisa de que no se pudo descargar.
#[test]
fn redireccion_en_la_seccion_3_no_se_sigue() {
    let (s, r) = cima_con(
        json_ok(ficha()),
        Some(Box::new(|| redir(302, "https://evil.com/s3"))),
    );
    assert!(r.disponible);
    assert!(aviso(&r).contains("No se pudo descargar la sección 3"));
    assert!(!s.urls().iter().any(|u| u.contains("evil")));
    assert_eq!(
        s.urls()
            .iter()
            .filter(|u| u.contains("docSegmentado"))
            .count(),
        2
    );
}

#[test]
fn respuesta_enorme_se_rechaza() {
    let grande = format!("{{\"nombre\":\"{}\"}}", "a".repeat(2_100_000));
    let (_, r) = cima_con(move || resp(200, grande.clone()), None);
    assert!(!r.disponible);
}

#[test]
fn la_ficha_no_incluye_el_cn_pedido_se_descarta() {
    let otra = con(
        ficha(),
        json!({ "presentaciones": [{ "cn": "111111", "nombre": "Otro, 30 comprimidos" }] }),
    );
    let (_, r) = cima_con(json_ok(otra), None);
    assert!(!r.disponible);
    assert!(aviso(&r).contains("no incluye"));
}

#[test]
fn el_campo_cn_de_las_presentaciones_se_compara_por_los_6_primeros_digitos() {
    let f = con(
        ficha(),
        json!({ "presentaciones": [{ "cn": "6543219", "nombre": "X, 28 comprimidos" }] }),
    );
    let (_, r) = cima_con(json_ok(f), seccion(SECCION3));
    assert!(r.disponible);
}

#[test]
fn sin_presentaciones_se_acepta_pero_se_avisa() {
    let mut f = ficha();
    f.as_object_mut().unwrap().remove("presentaciones");
    let (_, r) = cima_con(json_ok(f), seccion(SECCION3));
    assert!(r.disponible);
    assert!(aviso(&r).to_lowercase().contains("no se pudo comprobar"));
}

#[test]
fn campos_con_tipos_raros_se_ignoran_no_rompen() {
    let rara = json!({ "nombre": "FARMACO RARO 5 mg", "nregistro": { "x": 1 }, "labtitular": 42, "pactivos": ["a"], "formaFarmaceutica": 7, "receta": "si", "comerc": "no",
        "docs": "nada", "presentaciones": [null, 5, "x", { "cn": 654321 }], "psum": "true" });
    let (_, r) = cima_con(json_ok(rara), None);
    // «presentaciones» con elementos que no son objetos con cn válido: ninguno es el CN → se descarta
    assert!(!r.disponible);
}

#[test]
fn campos_con_tipos_raros_sin_presentaciones_valores_nulos() {
    let rara = json!({ "nombre": "FARMACO RARO 5 mg", "nregistro": { "x": 1 }, "labtitular": 42, "pactivos": ["a"], "formaFarmaceutica": 7, "receta": "si", "docs": "nada", "psum": "true" });
    let (_, r) = cima_con(json_ok(rara), None);
    assert!(r.disponible);
    let m = r.medicamento.unwrap();
    assert_eq!(m.nregistro, None);
    assert_eq!(m.laboratorio, None);
    assert_eq!(m.receta, None);
    assert_eq!(m.forma_farmaceutica, None);
    assert_eq!(m.url_ficha_tecnica, None);
}

#[test]
fn nombres_con_html_se_conservan_como_texto_acotado_y_sin_control() {
    let largo = "X".repeat(5000);
    let f = con(
        ficha(),
        json!({ "nombre": format!("<img src=x onerror=alert(1)>\u{0}\u{7} {largo}"), "labtitular": format!("<script>alert(1)</script>{largo}") }),
    );
    let (_, r) = cima_con(json_ok(f), seccion(SECCION3));
    assert!(r.disponible);
    let m = r.medicamento.unwrap();
    assert!(m.nombre.encode_utf16().count() <= 300);
    assert!(m.laboratorio.unwrap().encode_utf16().count() <= 200);
    assert!(!m.nombre.chars().any(|c| c <= '\u{8}'));
}

#[test]
fn enlaces_solo_https_de_aemps_es() {
    let mala = con(
        ficha(),
        json!({ "docs": [{ "tipo": 1, "url": "javascript:alert(1)" }, { "tipo": 2, "url": "https://evil.com/p.pdf" }] }),
    );
    let (_, r) = cima_con(json_ok(mala), seccion(SECCION3));
    let m = r.medicamento.unwrap();
    assert_eq!(m.url_ficha_tecnica, None);
    assert_eq!(m.url_prospecto, None);
}

#[test]
fn url_aemps_casos() {
    assert_eq!(
        url_aemps(Some(&json!("https://cima.aemps.es/x"))).as_deref(),
        Some("https://cima.aemps.es/x")
    );
    assert_eq!(
        url_aemps(Some(&json!("https://www.aemps.gob.es/y"))).as_deref(),
        Some("https://www.aemps.gob.es/y")
    );
    for u in [
        json!("http://cima.aemps.es/x"),
        json!("https://aemps.es.evil.com/x"),
        json!("https://evilaemps.es/x"),
        json!("https://user:pw@cima.aemps.es/x"),
        json!("ftp://aemps.es"),
        json!(""),
        json!("no-url"),
        Value::Null,
        json!(5),
        json!(format!("https://cima.aemps.es/{}", "a".repeat(700))),
    ] {
        assert_eq!(url_aemps(Some(&u)), None, "{u}");
    }
}

#[test]
fn sin_seccion_3_la_ficha_vale_pero_se_avisa() {
    let (_, r) = cima_con(json_ok(ficha()), Some(Box::new(|| resp(404, ""))));
    assert!(r.disponible);
    assert_eq!(
        r.medicamento.as_ref().unwrap().descripcion_estado,
        DescripcionEstado::SinDatos
    );
    assert!(aviso(&r).contains("sección 3"));
}

#[test]
fn seccion_3_que_falla_por_red_la_ficha_vale() {
    let (_, r) = cima_con(
        json_ok(ficha()),
        Some(Box::new(|| Simulada::Falla(ErrorHttp::Red("x".into())))),
    );
    assert!(r.disponible);
    assert!(aviso(&r).contains("sección 3"));
}

#[test]
fn seccion_3_en_json() {
    for c in [
        json!({ "contenido": SECCION3 }).to_string(),
        json!([{ "contenido": SECCION3 }]).to_string(),
    ] {
        let (_, r) = cima_con(
            json_ok(ficha()),
            Some(Box::new(move || resp(200, c.clone()))),
        );
        assert_eq!(
            r.medicamento.unwrap().descripcion_estado,
            DescripcionEstado::Propuesta
        );
    }
}

#[test]
fn seccion_3_sin_informacion_de_aspecto_no_se_inventa_nada() {
    let (_, r) = cima_con(
        json_ok(ficha()),
        seccion("<p>Comprimidos para administración oral.</p>"),
    );
    let m = r.medicamento.unwrap();
    assert_eq!(m.descripcion_estado, DescripcionEstado::SinDatos);
    assert_eq!(m.color, None);
}

#[test]
fn seccion_3_con_html_hostil_solo_texto() {
    let (_, r) = cima_con(
        json_ok(ficha()),
        seccion(
            "<script>alert(1)</script><p>Comprimidos blancos, redondos.</p><img src=x onerror=1>",
        ),
    );
    let d = r.descripcion.unwrap();
    assert!(!d.texto_original.contains('<') && !d.texto_original.contains("alert"));
    assert!(d.colores.contains(&"blanco".to_string()));
}

#[test]
fn aptitud_forma_efervescente_se_propone_no_apto_sin_aplicarlo() {
    let f = con(
        ficha(),
        json!({ "nombre": "ALGO EFERVESCENTE 500 mg", "formaFarmaceutica": { "nombre": "COMPRIMIDO EFERVESCENTE" } }),
    );
    let (_, r) = cima_con(json_ok(f), None);
    let v = serde_json::to_value(&r).unwrap();
    assert!(v["aptitud"].is_object() && v["aptitud"]["estado"] != "apto");
    assert_eq!(r.medicamento.unwrap().spd_aptitud, None);
}

#[test]
fn aptitud_desconocida_null_nunca_apto_por_defecto() {
    let f = con(
        ficha(),
        json!({ "nombre": "MEDICAMENTOXYZ 3 mg", "formaFarmaceutica": { "nombre": "COMPRIMIDO" }, "principiosActivos": [{ "nombre": "XYZINA" }] }),
    );
    let (_, r) = cima_con(json_ok(f), None);
    let v = serde_json::to_value(&r).unwrap();
    assert_eq!(v["aptitud"], Value::Null);
}

#[test]
fn avisos_no_comercializado_suministro_triangulo_conduccion_sin_cpresc() {
    let mut f = con(
        ficha(),
        json!({ "comerc": false, "psum": true, "triangulo": true, "conduc": true, "presentaciones": [{ "cn": "654321", "nombre": "X, 30 comprimidos", "comerc": false }] }),
    );
    f.as_object_mut().unwrap().remove("cpresc");
    let (_, r) = cima_con(json_ok(f), None);
    let av = aviso(&r);
    for t in [
        "NO comercializada",
        "suministro",
        "triángulo negro",
        "conducir",
        "estupefaciente o psicótropo",
    ] {
        assert!(av.contains(t), "{t}");
    }
}

#[test]
fn estupefaciente_psicotropo_se_leen_de_las_condiciones_de_prescripcion() {
    let (_, e) = cima_con(
        json_ok(con(
            ficha(),
            json!({ "cpresc": "Medicamento sujeto a prescripción especial. Estupefaciente" }),
        )),
        None,
    );
    assert!(e.medicamento.unwrap().estupefaciente);
    let (_, p) = cima_con(
        json_ok(con(
            ficha(),
            json!({ "cpresc": "Receta. Psicótropo (Lista IV)" }),
        )),
        None,
    );
    assert!(p.medicamento.unwrap().psicotropo);
    let (_, n) = cima_con(json_ok(ficha()), None);
    assert!(!n.medicamento.unwrap().estupefaciente);
}

#[test]
fn nregistro_con_caracteres_raros_no_se_usa_en_la_url() {
    let f = con(ficha(), json!({ "nregistro": "1&seccion=9/../../x" }));
    let s = simular(json_ok(f), None);
    let r = consultar(&s, "654321");
    assert!(r.disponible);
    assert_eq!(s.urls().len(), 1);
    assert!(aviso(&r).contains("registro"));
}

#[test]
fn nunca_lanza_aunque_no_haya_cliente() {
    // En el TS: «nunca lanza aunque el fetch devuelva basura». En Rust el tipo impide la basura; queda el caso de
    // un equipo sin cliente HTTP.
    let r = consultar_cima(&json!("654321"), None, &opciones()).unwrap();
    assert!(!r.disponible);
    assert_eq!(aviso(&r), "Este equipo no puede consultar CIMA.");
}

#[test]
fn unidades_de_presentacion_solo_si_es_inequivoco() {
    assert_eq!(
        unidades_de_presentacion(Some("Algo 5 mg, 30 comprimidos")),
        Some(30.0)
    );
    assert_eq!(
        unidades_de_presentacion(Some("Algo 5 mg, 2 blísteres de 14 comprimidos")),
        None
    );
    assert_eq!(
        unidades_de_presentacion(Some("Algo 5 mg comprimidos")),
        None
    );
    assert_eq!(unidades_de_presentacion(None), None);
}

#[test]
fn utilidades() {
    assert_eq!(
        texto_seguro(Some(&json!("  a\u{0}  b \n c ")), 50).as_deref(),
        Some("a b c")
    );
    assert_eq!(texto_seguro(Some(&json!(5)), 10), None);
    assert_eq!(texto_seguro(Some(&json!("   ")), 10), None);
    assert_eq!(
        texto_seguro(Some(&json!("abcdefghij")), 5).as_deref(),
        Some("abcd…")
    );
    assert_eq!(
        html_a_texto("<p>A&nbsp;&amp;&#233;</p><script>x()</script>B"),
        "A &é\nB"
    );
    assert_eq!(
        normalizar_cn_cima(&json!(" 654321 ")).as_deref(),
        Some("654321")
    );
    assert_eq!(texto_seccion3("<p></p>"), None);
    assert_eq!(texto_seccion3("{roto"), None);
    assert_eq!(TIEMPO_LIMITE_CIMA_MS, 8000);
}

/// Añadida: `<style>` antes que `<script>` sin cerrar, y entidades numéricas con prefijo (como la regex de JS).
#[test]
fn html_a_texto_bloques_y_entidades_como_js() {
    assert_eq!(html_a_texto("a<style>x<script>y</style>b"), "a b");
    assert_eq!(html_a_texto("a<script>sin cierre b"), "a sin cierre b");
    assert_eq!(html_a_texto("&#1a;&#xe9;&bogus;&AMP;"), "é&bogus;&");
}

/// Añadida: `i` de JS sin `u` pliega «Í» con «í» pero NO «ſ» con «s» (ni «K» de Kelvin con «k»). La crate regex
/// con `(?i)` sí los plegaba: «30 bliſteres» salía como envase ambiguo y `<ſcript>` como bloque de script.
#[test]
fn mayusculas_como_js_sin_u() {
    // Lo que JS pliega: mayúsculas ASCII y vocales acentuadas.
    for cola in [
        "30 BLISTERES",
        "30 Blísteres",
        "30 BLÍSTERES",
        "30 ENVASES",
        "30 Viales",
        "30 X",
    ] {
        assert_eq!(
            unidades_de_presentacion(Some(&format!("Algo, {cola}"))),
            None,
            "{cola}"
        );
    }
    // Lo que JS NO pliega: «ſ» larga y «K» de Kelvin no son «s»/«k» (resultado verificado con Node).
    assert_eq!(
        unidades_de_presentacion(Some("Algo, 30 bliſteres")),
        Some(30.0)
    );
    assert_eq!(
        unidades_de_presentacion(Some("Algo, 30 enva\u{17f}es")),
        Some(30.0)
    );
    assert_eq!(html_a_texto("<\u{17f}cript>x()</\u{17f}cript>B"), "x() B");
    assert_eq!(html_a_texto("<SCRIPT>x()</script >B"), "B");
    assert_eq!(html_a_texto("a<BR/>b</LI>c</H2>d"), "a\nb\nc\nd");
    assert_eq!(html_a_texto("&\u{212a}amp;&AMP;&#X41;"), "&\u{212a}amp;&A");
}

/// DUDA para el farmacéutico, copiada tal cual del TS (no se cambia): la regex del TS es `blisteres?`, que exige
/// «blistere…»; «30 blister» o «30 blíster» en singular NO se reconocen como envase y cuentan como 30 unidades.
#[test]
fn duda_blister_en_singular_cuenta_como_unidades_como_en_el_ts() {
    assert_eq!(
        unidades_de_presentacion(Some("Algo, 30 blister")),
        Some(30.0)
    );
    assert_eq!(
        unidades_de_presentacion(Some("Algo, 30 blíster")),
        Some(30.0)
    );
    assert_eq!(unidades_de_presentacion(Some("Algo, 3 blisteres")), None);
}

// ─── Código ATC (`atcs` de /medicamento). Forma tomada de la documentación pública y de un cliente publicado, no de
// una respuesta real: por eso todo se valida y se queda en PROPUESTA. Nombres de grupo inventados. ───

#[test]
fn atc_de_cima_sale_como_propuesta_con_sus_niveles_y_el_mas_especifico() {
    let f = con(
        ficha(),
        json!({ "atcs": [
            { "codigo": "A", "nombre": "Nivel uno de prueba", "nivel": 1 },
            { "codigo": "A10", "nombre": "Nivel dos de prueba", "nivel": 2 },
            { "codigo": "A10B", "nombre": "Nivel tres de prueba", "nivel": 3 },
            { "codigo": "A10BA", "nombre": "Nivel cuatro de prueba", "nivel": 4 },
            { "codigo": "A10BA02", "nombre": "Nivel cinco de prueba", "nivel": 5 },
        ] }),
    );
    let (_, r) = cima_con(json_ok(f), seccion(SECCION3));
    let m = r.medicamento.clone().unwrap();
    assert_eq!(m.atc.as_deref(), Some("A10BA02"));
    assert_eq!(m.atc_origen.as_deref(), Some("cima"));
    assert_eq!(
        m.atc_estado,
        DescripcionEstado::Propuesta,
        "lo confirma el farmacéutico"
    );
    let n = m.atc_niveles.unwrap();
    assert_eq!(n.len(), 5);
    assert_eq!(n[2].codigo, "A10B");
    assert_eq!(n[2].nombre.as_deref(), Some("Nivel tres de prueba"));
    assert_eq!(n[2].nivel, Some(3.0));
    assert!(!aviso(&r).contains("ATC"), "{}", aviso(&r));
}

#[test]
fn sin_atcs_o_vacio_se_dice_y_no_hay_atc() {
    for f in [
        ficha(),
        con(ficha(), json!({ "atcs": [] })),
        con(ficha(), json!({ "atcs": null })),
    ] {
        let (_, r) = cima_con(json_ok(f), seccion(SECCION3));
        let m = r.medicamento.as_ref().unwrap();
        assert_eq!(m.atc, None);
        assert_eq!(m.atc_estado, DescripcionEstado::SinDatos);
        assert!(aviso(&r).contains("no da el código ATC"), "{}", aviso(&r));
    }
}

#[test]
fn atcs_raros_no_se_toman_como_dato() {
    let (_, r) = cima_con(
        json_ok(con(ficha(), json!({ "atcs": "A10BA02" }))),
        seccion(SECCION3),
    );
    assert_eq!(r.medicamento.as_ref().unwrap().atc, None);
    assert!(aviso(&r).contains("formato que no se entiende"));

    let raros = json!({ "atcs": [
        { "codigo": "PENICILINA", "nombre": "x" }, { "codigo": 123 }, "J01", { "nombre": "sin código" },
        { "codigo": "j01ca04", "nombre": "Código en minúsculas", "nivel": 9 },
    ] });
    let (_, r) = cima_con(json_ok(con(ficha(), raros)), seccion(SECCION3));
    let m = r.medicamento.as_ref().unwrap();
    assert_eq!(m.atc.as_deref(), Some("J01CA04"));
    assert_eq!(
        m.atc_niveles.as_ref().unwrap()[0].nivel,
        None,
        "nivel fuera de 1…5"
    );
    assert!(aviso(&r).contains("4 código(s) ATC"), "{}", aviso(&r));

    let (_, r) = cima_con(
        json_ok(con(
            ficha(),
            json!({ "atcs": [{ "codigo": "X" }, { "codigo": "11" }] }),
        )),
        seccion(SECCION3),
    );
    // «X» tiene forma de nivel 1; «11» no.
    assert_eq!(r.medicamento.as_ref().unwrap().atc.as_deref(), Some("X"));
    let (_, r) = cima_con(
        json_ok(con(ficha(), json!({ "atcs": [{ "codigo": "11" }] }))),
        seccion(SECCION3),
    );
    assert_eq!(r.medicamento.as_ref().unwrap().atc, None);
    assert!(aviso(&r).contains("no da un código ATC utilizable"));
}

#[test]
fn dos_principios_dos_codigos_especificos() {
    let f = con(
        ficha(),
        json!({ "atcs": [ { "codigo": "J01CR", "nivel": 4 }, { "codigo": "J01CR02", "nivel": 5 }, { "codigo": "J01CA04", "nivel": 5 } ] }),
    );
    let (_, r) = cima_con(json_ok(f), seccion(SECCION3));
    assert_eq!(
        r.medicamento.unwrap().atc.as_deref(),
        Some("J01CR02,J01CA04")
    );
}
