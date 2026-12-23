//! Traducción de `tests/principal-seguridad.test.ts`.

use super::*;

const CONF: &str = include_str!("../tauri.conf.json");
const CAPACIDAD: &str = include_str!("../capabilities/default.json");
const LIB: &str = include_str!("lib.rs");

fn csp_tauri() -> String {
    let v: serde_json::Value = serde_json::from_str(CONF).unwrap();
    v["app"]["security"]["csp"].as_str().unwrap().to_string()
}

/// Directivas de una CSP como mapa nombre → fuentes.
fn directivas(csp: &str) -> std::collections::BTreeMap<String, String> {
    csp.split(';')
        .filter_map(|d| {
            let d = d.trim();
            let (n, f) = d.split_once(' ').unwrap_or((d, ""));
            (!n.is_empty()).then(|| (n.to_string(), f.trim().to_string()))
        })
        .collect()
}

#[test]
fn csp_de_la_interfaz_solo_self_sin_scripts_inline_ni_eval_ni_red() {
    let csp = csp_tauri();
    let d = directivas(&csp);
    assert_eq!(d["default-src"], "'self'");
    assert_eq!(d["script-src"], "'self'");
    assert!(!csp.contains("unsafe-eval") && !d["script-src"].contains("unsafe-inline"));
    assert!(d["img-src"].starts_with("'self' data:"));
    assert_eq!(d["object-src"], "'none'");
    assert_eq!(d["frame-ancestors"], "'none'");
    // `connect-src`: en Electron 'none'; en Tauri hace falta el canal de IPC; 'self' es la propia app (y la recarga
    // del servidor de desarrollo). Nada de internet.
    for f in d["connect-src"].split_whitespace() {
        assert!(
            ["'self'", "ipc:", "http://ipc.localhost"].contains(&f),
            "connect-src admite {f}"
        );
    }
    assert!(
        !csp.replace("http://ipc.localhost", "").contains("http"),
        "ningún origen remoto"
    );
}

#[test]
fn csp_de_tauri_frente_a_la_de_electron() {
    // Diferencias fijadas a propósito (si cambian, que sea una decisión).
    let t = directivas(&csp_tauri());
    let e = directivas(CSP_INTERFAZ_ELECTRON);
    let mut distintas: Vec<&str> = e
        .keys()
        .filter(|k| t.get(*k) != e.get(*k))
        .map(String::as_str)
        .collect();
    distintas.sort();
    assert_eq!(distintas, ["connect-src", "frame-src"]);
    assert!(
        !t.contains_key("frame-src"),
        "frame-src cae en default-src 'self': igual que en Electron"
    );
    assert_eq!(t.keys().filter(|k| !e.contains_key(*k)).count(), 0);
}

#[test]
fn csp_de_impresion_nada_de_scripts_ni_de_red() {
    assert!(CSP_IMPRESION.contains("default-src 'none'"));
    assert!(!CSP_IMPRESION.contains("script") && !CSP_IMPRESION.contains("http"));
}

#[test]
fn el_documento_a_imprimir_lleva_la_csp_delante_y_respeta_el_doctype() {
    let d = documento_con_csp("<p>x</p>");
    assert!(d.starts_with("<meta http-equiv=\"Content-Security-Policy\""));
    assert!(d.ends_with("<p>x</p>"));
    let d = documento_con_csp("  <!DOCTYPE html><html><body>x</body></html>");
    assert!(d.starts_with("  <!DOCTYPE html><meta http-equiv="), "{d}");
}

#[test]
fn es_url_interfaz_solo_la_pagina_propia() {
    let base = Url::parse("http://tauri.localhost/").unwrap();
    for u in [
        "http://tauri.localhost/",
        "http://tauri.localhost/#/pacientes/3",
        "http://tauri.localhost/?x=1",
        "http://tauri.localhost/index.html",
    ] {
        assert!(es_url_interfaz(u, &base), "{u}");
    }
    for x in [
        "https://evil.com/",
        "http://localhost:5173/",
        "https://tauri.localhost/",
        "http://tauri.localhost:8080/",
        "http://tauri.localhost.evil.com/",
        "http://u:p@tauri.localhost/",
        "file:///etc/passwd",
        "http://tauri.localhost/otra.html",
        "javascript:alert(1)",
        "data:text/html,<b>x</b>",
        "no es url",
        "",
    ] {
        assert!(!es_url_interfaz(x, &base), "{x}");
    }
    let dev = Url::parse("http://localhost:5173/").unwrap();
    assert!(es_url_interfaz("http://localhost:5173/#/x", &dev));
    assert!(!es_url_interfaz("http://localhost:5174/", &dev));
}

#[test]
fn ventanas_nuevas_se_deniegan_solo_los_enlaces_https_de_la_aemps_y_del_proyecto() {
    let u = "https://cima.aemps.es/cima/pdfs/ft/1/FT_1.pdf";
    assert_eq!(
        decidir_apertura(u),
        DecisionApertura::AbrirEnNavegador(u.into())
    );
    assert!(matches!(
        decidir_apertura("https://conveniodefarmacia.com"),
        DecisionApertura::AbrirEnNavegador(_)
    ));
    assert!(matches!(
        decidir_apertura("https://github.com/PharmaJava/SPD/releases/tag/v1.0.5"),
        DecisionApertura::AbrirEnNavegador(_)
    ));
    for x in [
        "https://evil.com",
        "http://cima.aemps.es/x",
        "file:///etc/passwd",
        "javascript:1",
        "https://aemps.es.evil.com/",
        "ms-msdt:/id",
        "",
        "https://u:p@cima.aemps.es/x",
        "https://github.com/PharmaJava/otro",
        "https://conveniodefarmacia.com:8443/",
    ] {
        assert_eq!(decidir_apertura(x), DecisionApertura::Denegar, "{x}");
    }
}

/// Traducción de «enlaces externos: sólo la web del autor y las releases del proyecto»
/// (`tests/principal-actualizaciones.test.ts`; prueba `seguridad-ventana`, por eso vive aquí).
#[test]
fn enlaces_externos_solo_la_web_del_autor_y_las_releases_del_proyecto() {
    assert!(url_proyecto("https://conveniodefarmacia.com").is_some());
    assert!(url_proyecto("https://paypal.me/boarding87").is_some());
    assert!(matches!(
        decidir_apertura("https://github.com/PharmaJava/SPD/releases/tag/v1.0.0"),
        DecisionApertura::AbrirEnNavegador(_)
    ));
    for u in [
        "https://github.com/otro/SPD/releases",
        "https://github.com/PharmaJava/SPD/issues",
        "https://conveniodefarmacia.com.evil.com",
        "http://conveniodefarmacia.com",
        "https://github.com/PharmaJava/SPD-malo/releases",
        "https://paypal.me/otro",
        "https://paypal.me/boarding87/50",
        "https://paypal.me/boarding87?x=1",
        "https://paypal.me.evil.com/boarding87",
        "https://www.paypal.com/donate",
    ] {
        assert_eq!(url_proyecto(u), None, "{u}");
    }
}

// ── Comprobaciones sobre la configuración: que la seguridad no se pierda en una edición ──

#[test]
fn la_ventana_principal_se_crea_endurecida_y_con_las_dimensiones_pedidas() {
    assert!(
        LIB.contains("ventana::endurecer("),
        "lib.rs debe endurecer la ventana principal"
    );
    let v: serde_json::Value = serde_json::from_str(CONF).unwrap();
    let w = &v["app"]["windows"][0];
    assert_eq!(w["label"], "principal");
    assert_eq!(
        w["create"], false,
        "la crea lib.rs, con la política de navegación"
    );
    assert_eq!(v["app"]["withGlobalTauri"], false);
    let src = include_str!("ventana.rs");
    for t in [
        ".on_navigation(",
        ".on_new_window(",
        "NewWindowResponse::Deny",
        "PermissionResponse::Deny",
        ".on_download(|_, _| false)",
        ".devtools(cfg!(debug_assertions))",
    ] {
        assert!(src.contains(t), "{t}");
    }
}

#[test]
fn un_solo_ejemplar_y_la_interfaz_solo_con_invocar_y_actividad() {
    assert!(LIB.contains("tauri_plugin_single_instance::init"));
    let c: serde_json::Value = serde_json::from_str(CAPACIDAD).unwrap();
    let propios: Vec<&str> = c["permissions"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|p| p.as_str())
        .filter(|p| !p.starts_with("core:"))
        .collect();
    assert_eq!(
        propios,
        ["allow-invocar", "allow-actividad"],
        "ningún plugin expuesto a la interfaz"
    );
}
