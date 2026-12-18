//! Pruebas del servidor de desarrollo: las de `tests/principal-dev-servidor.test.ts` que tocan el protocolo, más
//! que cada método llega al MISMO despacho que `invocar` y una vuelta completa por TCP.

use std::io::{Read, Write};
use std::net::TcpStream;
use std::sync::Arc;

use serde_json::{json, Value};
use spd_lib::comandos::invocar_en;

use super::*;

fn servidor() -> (ServidorDev, tempfile::TempDir) {
    let dir = tempfile::tempdir().unwrap();
    (ServidorDev::new(dir.path(), false).unwrap(), dir)
}

fn peticion(verbo: &str, url: &str) -> Peticion {
    Peticion {
        verbo: verbo.into(),
        url: url.into(),
        host: Some("127.0.0.1:5174".into()),
        origen: None,
        tipo_contenido: Some("application/json".into()),
    }
}

fn post(dev: &ServidorDev, metodo: &str, cuerpo: &str) -> Respuesta {
    dev.atender(
        &peticion("POST", &format!("/api/{metodo}")),
        &mut cuerpo.as_bytes(),
    )
}

fn llamar(dev: &ServidorDev, metodo: &str, args: Value) -> Value {
    let r = post(dev, metodo, &json!({ "args": args }).to_string());
    assert_eq!(r.estado, 200, "{metodo}: {:?}", r.cuerpo);
    r.json()
}

#[test]
fn host_local_como_la_regex_del_mjs() {
    for h in [
        "127.0.0.1",
        "localhost",
        "127.0.0.1:5174",
        "localhost:5173",
        "localhost:0",
    ] {
        assert!(host_local(h), "{h}");
    }
    for h in [
        "",
        "evil.example.com",
        "127.0.0.1.evil.com",
        "localhost.",
        "localhost:",
        "localhost:12a",
        "127.0.0.2",
        "LOCALHOST",
        "[::1]:5174",
        "localhost:5174:1",
        "localhost:5174\n",
    ] {
        assert!(!host_local(h), "{h:?}");
    }
}

#[test]
fn tipo_de_contenido_json_como_la_regex_del_mjs() {
    for t in [
        "application/json",
        "Application/JSON",
        "application/json; charset=utf-8",
        "application/json;charset=utf-8",
        "application/json  ;x",
    ] {
        assert!(es_json(Some(t)), "{t}");
    }
    for t in [
        "text/plain",
        "application/jsonx",
        "application/json-patch+json",
        " application/json",
        "application/js",
        "",
    ] {
        assert!(!es_json(Some(t)), "{t}");
    }
    assert!(!es_json(None));
}

#[test]
fn ruta_como_el_pathname_de_url() {
    let casos = [
        ("/api/estado", "/api/estado"),
        ("/api/estado?x=1#y", "/api/estado"),
        ("/api/../etc/passwd", "/etc/passwd"),
        ("/api/x/..", "/api/"),
        ("/api/./estado", "/api/estado"),
        ("/api/%2E%2e/api/estado", "/api/estado"),
        ("/api\\estado", "/api/estado"),
        ("/../../x", "/x"),
        ("http://127.0.0.1:5174/api/estado", "/api/estado"),
        ("/", "/"),
    ];
    for (url, ruta) in casos {
        assert_eq!(ruta_de(url).as_deref(), Some(ruta), "{url}");
    }
    assert_eq!(ruta_de("*"), None);
}

#[test]
fn host_no_local_403_sin_cors() {
    let (dev, _d) = servidor();
    for host in [
        None,
        Some("evil.example.com"),
        Some("127.0.0.1.nip.io:5174"),
    ] {
        let mut p = peticion("POST", "/api/codigoSvg");
        p.host = host.map(Into::into);
        p.origen = Some("http://localhost:5173".into());
        let r = dev.atender(&p, &mut &b"{\"args\":[\"x\",\"qrcode\"]}"[..]);
        assert_eq!(r.estado, 403, "{host:?}");
        assert_eq!(
            r.json(),
            json!({"ok": false, "error": "Host no permitido."})
        );
        assert_eq!(r.cabecera("Access-Control-Allow-Origin"), None);
    }
}

#[test]
fn origen_ajeno_403_y_vite_permitido() {
    let (dev, _d) = servidor();
    let con_origen = |o: &str| {
        let mut p = peticion("POST", "/api/codigoSvg");
        p.origen = Some(o.into());
        dev.atender(&p, &mut &b"{\"args\":[\"x\",\"qrcode\"]}"[..])
    };
    for o in [
        "http://evil.com",
        "http://localhost:5174",
        "null",
        "http://localhost:5173/",
    ] {
        let r = con_origen(o);
        assert_eq!(r.estado, 403, "{o}");
        assert_eq!(r.json()["error"], "Origen no permitido.");
        assert_eq!(r.cabecera("Access-Control-Allow-Origin"), None, "{o}");
    }
    for o in ORIGENES_PERMITIDOS {
        let r = con_origen(o);
        assert_eq!(r.estado, 200, "{o}");
        assert_eq!(r.cabecera("Access-Control-Allow-Origin"), Some(o));
        assert_eq!(r.cabecera("Vary"), Some("Origin"));
        assert_eq!(r.json()["ok"], true);
    }
}

#[test]
fn preflight_options_solo_para_origenes_permitidos() {
    let (dev, _d) = servidor();
    let mut p = peticion("OPTIONS", "/api/estado");
    p.origen = Some("http://localhost:5173".into());
    let r = dev.atender(&p, &mut std::io::empty());
    assert_eq!(r.estado, 204);
    assert_eq!(r.cuerpo, None);
    assert_eq!(
        r.cabecera("Access-Control-Allow-Origin"),
        Some("http://localhost:5173")
    );
    assert_eq!(
        r.cabecera("Access-Control-Allow-Methods"),
        Some("POST, GET, OPTIONS")
    );
    p.origen = Some("http://evil.com".into());
    assert_eq!(dev.atender(&p, &mut std::io::empty()).estado, 403);
}

#[test]
fn metodo_fuera_del_contrato_404() {
    let (dev, _d) = servidor();
    for m in [
        "rm",
        "constructor",
        "__proto__",
        "toString",
        "Estado",
        "actividad",
        "invocar",
    ] {
        let r = post(&dev, m, "{}");
        assert_eq!(r.estado, 404, "{m}");
        assert_eq!(
            r.json(),
            json!({"ok": false, "error": format!("Método «{m}» fuera del contrato."), "codigo": "METODO_DESCONOCIDO"})
        );
    }
}

#[test]
fn ruta_que_no_es_api_metodo_404() {
    let (dev, _d) = servidor();
    for ruta in [
        "/",
        "/api",
        "/api/",
        "/api/estado/x",
        "/api/../etc/passwd",
        "/otra",
        "/api/est-ado",
        "/api/%65stado",
    ] {
        let r = dev.atender(&peticion("POST", ruta), &mut &b"{}"[..]);
        assert_eq!(r.estado, 404, "{ruta}");
        assert_eq!(r.json()["ok"], false);
    }
}

#[test]
fn solo_post_y_solo_json() {
    let (dev, _d) = servidor();
    let g = dev.atender(&peticion("GET", "/api/estado"), &mut std::io::empty());
    assert_eq!(g.estado, 405);
    assert_eq!(g.cabecera("Allow"), Some("POST"));
    assert_eq!(g.json(), json!({"ok": false, "error": "Usa POST."}));
    for tipo in [
        Some("text/plain"),
        None,
        Some("application/x-www-form-urlencoded"),
    ] {
        let mut p = peticion("POST", "/api/estado");
        p.tipo_contenido = tipo.map(Into::into);
        let r = dev.atender(&p, &mut &b"{}"[..]);
        assert_eq!(r.estado, 415, "{tipo:?}");
        assert_eq!(r.json()["error"], "El cuerpo debe ser application/json.");
    }
}

#[test]
fn cuerpo_mal_formado_400() {
    let (dev, _d) = servidor();
    for (cuerpo, error) in [
        ("{roto", "JSON mal formado."),
        ("[1,2]", "El cuerpo debe ser un objeto {\"args\":[…]}."),
        ("\"x\"", "El cuerpo debe ser un objeto {\"args\":[…]}."),
        ("null", "El cuerpo debe ser un objeto {\"args\":[…]}."),
        ("{\"args\":5}", "«args» debe ser una lista."),
        ("{\"args\":{\"a\":1}}", "«args» debe ser una lista."),
        ("{\"args\":null}", "«args» debe ser una lista."),
    ] {
        let r = post(&dev, "estado", cuerpo);
        assert_eq!(r.estado, 400, "{cuerpo}");
        assert_eq!(r.json(), json!({"ok": false, "error": error}), "{cuerpo}");
    }
}

#[test]
fn cuerpo_vacio_o_sin_args_son_cero_argumentos() {
    let (dev, _d) = servidor();
    for cuerpo in ["", "  \n", "{}", "{\"otro\":1}"] {
        let r = post(&dev, "estado", cuerpo);
        assert_eq!(r.estado, 200, "{cuerpo:?}");
        assert_eq!(r.json()["ok"], true, "{cuerpo:?}");
    }
}

#[test]
fn cuerpo_demasiado_grande_413() {
    let (dev, _d) = servidor();
    let grande = format!("{{\"args\":[\"{}\"]}}", "a".repeat(MAX_CUERPO));
    let r = post(&dev, "codigoSvg", &grande);
    assert_eq!(r.estado, 413);
    assert_eq!(r.json()["error"], "Cuerpo demasiado grande.");
    // Justo en el límite sí se lee (y lo decide el método).
    let justo = format!("{{\"args\":[\"{}\"]}}", "a".repeat(MAX_CUERPO - 13));
    assert_eq!(justo.len(), MAX_CUERPO);
    assert_eq!(post(&dev, "codigoSvg", &justo).estado, 200);
}

#[test]
fn cabeceras_de_las_respuestas_json() {
    let (dev, _d) = servidor();
    let r = post(&dev, "estado", "{}");
    assert_eq!(
        r.cabecera("Content-Type"),
        Some("application/json; charset=utf-8")
    );
    assert_eq!(r.cabecera("Cache-Control"), Some("no-store"));
    assert_eq!(r.cabecera("X-Content-Type-Options"), Some("nosniff"));
    assert_eq!(r.cabecera("Access-Control-Allow-Origin"), None);
}

#[test]
fn cada_metodo_llega_al_mismo_despacho_que_invocar() {
    let (dev, _d) = servidor();
    // El mismo JSON que `invocar_en` para estos casos (con y sin efectos, con fallos de argumentos).
    let casos = [
        ("estado", json!([])),
        ("codigoSvg", json!(["SPD-1", "datamatrix"])),
        ("codigoSvg", json!(["x", "code128"])),
        ("consultarCima", json!(["abc"])),
        ("listarPacientes", json!([])),
        ("estado", json!([1, 2, 3, 4, 5, 6, 7, 8, 9])),
        ("obtenerPaciente", json!([])),
    ];
    for (m, args) in casos {
        let directo = invocar_en(&dev.estado, &json!(m), Some(&args));
        assert_eq!(llamar(&dev, m, args.clone()), directo, "{m} {args}");
    }
    // Primer uso de verdad: el estado cambia en el MISMO EstadoApp que ve `invocar_en`.
    assert_eq!(
        llamar(&dev, "estado", json!([]))["datos"]["inicializado"],
        false
    );
    let r = llamar(
        &dev,
        "primerUso",
        json!([{
            "farmacia": { "nombre": "Farmacia de pruebas", "titular": "Titular de pruebas", "municipio": "Sevilla" },
            "titular": { "nombre": "Titular de pruebas", "iniciales": "TP", "pin": "1234" },
            "contrasena": "una-frase-larga-de-pruebas-1",
            "momentos": [{ "nombre": "Desayuno", "hora": "08:00" }]
        }]),
    );
    assert_eq!(r["ok"], true, "{r}");
    let e = invocar_en(&dev.estado, &json!("estado"), None);
    assert_eq!(e["datos"]["inicializado"], true, "{e}");
}

#[test]
fn sin_tauri_escritorio_y_actualizador_no_implementados() {
    let (dev, _d) = servidor();
    for (m, args) in [
        ("listarImpresoras", json!([])),
        ("imprimirHtml", json!(["<p>x</p>", {}])),
        ("exportarPdf", json!(["<p>x</p>", "x.pdf"])),
        ("elegirCarpeta", json!(["Elige"])),
        ("copiarAlPortapapeles", json!(["x"])),
        ("guardarCsv", json!(["a;b", "x.csv"])),
        ("estadoActualizaciones", json!([])),
        ("listarVersiones", json!([])),
    ] {
        assert_eq!(
            llamar(&dev, m, args),
            json!({"ok": false, "error": "Función no disponible en esta versión.", "codigo": "NO_IMPLEMENTADO"}),
            "{m}"
        );
    }
    // Sin red, CIMA no se inventa nada: «no disponible».
    let r = llamar(&dev, "consultarCima", json!(["712729"]));
    assert_eq!(r["ok"], true);
    assert_eq!(r["datos"]["disponible"], false);
}

#[test]
fn salud_informa_de_los_modulos() {
    let (dev, d) = servidor();
    let r = dev.atender(&peticion("GET", "/salud"), &mut std::io::empty());
    assert_eq!(r.estado, 200);
    let j = r.json();
    assert_eq!(j["ok"], true);
    assert_eq!(j["datos"]["servidor"], "spd-dev");
    assert_eq!(j["datos"]["modulos"]["sistema"], Value::Null);
    assert!(j["datos"]["modulos"]["escritorio"].is_string());
    assert_eq!(
        j["datos"]["rutaDatos"],
        d.path().to_string_lossy().into_owned()
    );
}

#[test]
fn version_y_entorno() {
    assert!(version_programa().starts_with("2."));
    assert_eq!(puerto(None), Ok(PUERTO_POR_DEFECTO));
    assert_eq!(puerto(Some(String::new())), Ok(PUERTO_POR_DEFECTO));
    assert_eq!(puerto(Some("5181".into())), Ok(5181));
    assert!(puerto(Some("x".into())).is_err());
    let d = tempfile::tempdir().unwrap();
    let r = d.path().to_string_lossy().into_owned();
    assert_eq!(carpeta_datos(Some(r.clone())).unwrap(), d.path());
    let t = carpeta_datos(None).unwrap();
    assert!(
        t.is_dir()
            && t.file_name()
                .unwrap()
                .to_string_lossy()
                .starts_with("spd-dev-")
    );
    std::fs::remove_dir_all(t).unwrap();
}

/// Petición HTTP/1.1 cruda (para poder mandar el `Host` que se quiera).
fn crudo(dir: std::net::SocketAddr, texto: &str) -> String {
    let mut s = TcpStream::connect(dir).unwrap();
    s.write_all(texto.as_bytes()).unwrap();
    let mut r = String::new();
    s.read_to_string(&mut r).unwrap();
    r
}

#[test]
fn vuelta_completa_por_tcp_solo_en_127_0_0_1() {
    let (dev, _d) = servidor();
    let (srv, dir) = escuchar(0).unwrap();
    assert!(dir.ip().is_loopback() && dir.ip().to_string() == "127.0.0.1");
    let srv = Arc::new(srv);
    let hilo = {
        let srv = Arc::clone(&srv);
        std::thread::spawn(move || servir(&srv, Arc::new(dev)))
    };
    let cuerpo = r#"{"args":["SPD-1","qrcode"]}"#;
    let pedir = |host: &str, extra: &str| {
        crudo(
            dir,
            &format!(
                "POST /api/codigoSvg HTTP/1.1\r\nHost: {host}\r\nContent-Type: application/json\r\n{extra}Content-Length: {}\r\nConnection: close\r\n\r\n{cuerpo}",
                cuerpo.len()
            ),
        )
    };
    let bien = pedir(&format!("127.0.0.1:{}", dir.port()), "");
    assert!(bien.starts_with("HTTP/1.1 200"), "{bien}");
    let minus = bien.to_ascii_lowercase();
    assert!(
        minus.contains("content-type: application/json; charset=utf-8"),
        "{bien}"
    );
    assert!(!minus.contains("text/plain"), "{bien}");
    assert!(bien.contains(r#"{"ok":true,"datos":"<svg"#), "{bien}");

    let host_malo = pedir("evil.example.com", "");
    assert!(host_malo.starts_with("HTTP/1.1 403"), "{host_malo}");
    assert!(host_malo.contains("Host no permitido."));

    let origen_malo = pedir("localhost", "Origin: http://evil.com\r\n");
    assert!(origen_malo.starts_with("HTTP/1.1 403"), "{origen_malo}");
    assert!(!origen_malo
        .to_ascii_lowercase()
        .contains("access-control-allow-origin"));

    let vite = pedir("localhost:5173", "Origin: http://localhost:5173\r\n");
    assert!(vite.starts_with("HTTP/1.1 200"), "{vite}");
    assert!(vite
        .to_ascii_lowercase()
        .contains("access-control-allow-origin: http://localhost:5173"));

    srv.unblock();
    hilo.join().unwrap();
}
