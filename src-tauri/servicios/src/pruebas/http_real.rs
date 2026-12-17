//! Pruebas del transporte real ([`ClienteReqwest`]) contra un servidor HTTP local (sin salir a internet): no sigue
//! redirecciones (equivale al `redirect: 'error'`/`'manual'` del TS), no añade cabeceras y aplica el tiempo límite a
//! la petición entera, cuerpo incluido. Traduce «el fetch no sigue redirecciones» de `tests/cima.test.ts`.

use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

use crate::http::{leer_todo, ClienteHttp, ClienteReqwest, ErrorHttp, ErrorLectura};

/// Servidor de una sola conexión: devuelve la URL base y un canal con las líneas de la petición recibida.
/// `responder` escribe la respuesta (o se queda colgado).
fn servidor(
    responder: impl FnOnce(&mut TcpStream) + Send + 'static,
) -> (String, mpsc::Receiver<Vec<String>>) {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", l.local_addr().unwrap());
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        let (mut s, _) = l.accept().unwrap();
        let mut lineas = Vec::new();
        let mut r = BufReader::new(s.try_clone().unwrap());
        loop {
            let mut x = String::new();
            if r.read_line(&mut x).unwrap_or(0) == 0 || x == "\r\n" {
                break;
            }
            lineas.push(x.trim_end().to_string());
        }
        let _ = tx.send(lineas);
        responder(&mut s);
        // Se mantiene abierta un rato para que una segunda petición (si la hubiera) no encuentre la conexión cerrada.
        thread::sleep(Duration::from_millis(300));
    });
    (base, rx)
}

fn cliente() -> &'static ClienteReqwest {
    ClienteReqwest::compartido().unwrap()
}

#[test]
fn no_sigue_redirecciones_devuelve_el_3xx_con_su_location() {
    for st in [301, 302, 303, 307, 308] {
        let (base, rx) = servidor(move |s| {
            let _ = write!(
                s,
                "HTTP/1.1 {st} Redirige\r\nLocation: http://127.0.0.1:1/otro\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
            );
        });
        let r = cliente()
            .get(
                &format!("{base}/x"),
                &[("Accept", "application/json")],
                Duration::from_secs(5),
            )
            .unwrap();
        assert_eq!(r.estado(), st);
        assert_eq!(
            r.cabecera("location").as_deref(),
            Some("http://127.0.0.1:1/otro")
        );
        assert_eq!(rx.recv().unwrap()[0], "GET /x HTTP/1.1");
    }
}

#[test]
fn solo_viajan_las_cabeceras_pedidas_y_el_host() {
    let (base, rx) = servidor(|s| {
        let _ = write!(
            s,
            "HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok"
        );
    });
    let mut r = cliente()
        .get(
            &format!("{base}/medicamento?cn=654321"),
            &[("Accept", "text/plain"), ("User-Agent", "SPD-actualizador")],
            Duration::from_secs(5),
        )
        .unwrap();
    assert_eq!(leer_todo(r.as_mut(), 10).unwrap(), b"ok");
    let lineas = rx.recv().unwrap();
    assert_eq!(lineas[0], "GET /medicamento?cn=654321 HTTP/1.1");
    let mut nombres: Vec<String> = lineas[1..]
        .iter()
        .map(|l| l.split(':').next().unwrap().to_ascii_lowercase())
        .collect();
    nombres.sort();
    assert_eq!(nombres, ["accept", "host", "user-agent"], "{lineas:?}");
    assert!(
        lineas.contains(&"user-agent: SPD-actualizador".to_string()),
        "{lineas:?}"
    );
}

#[test]
fn el_tiempo_limite_corta_una_respuesta_que_no_llega() {
    let (base, _rx) = servidor(|_| thread::sleep(Duration::from_secs(3)));
    let t = Instant::now();
    let r = cliente().get(&format!("{base}/"), &[], Duration::from_millis(300));
    assert!(matches!(r, Err(ErrorHttp::Tiempo)), "{:?}", r.err());
    assert!(t.elapsed() < Duration::from_secs(2));
}

#[test]
fn el_tiempo_limite_corta_tambien_la_lectura_del_cuerpo() {
    let (base, _rx) = servidor(|s| {
        let _ = write!(s, "HTTP/1.1 200 OK\r\nContent-Length: 100\r\n\r\nabc");
        let _ = s.flush();
        thread::sleep(Duration::from_secs(3));
    });
    let t = Instant::now();
    let mut r = cliente()
        .get(&format!("{base}/"), &[], Duration::from_millis(500))
        .unwrap();
    assert_eq!(leer_todo(r.as_mut(), 1000), Err(ErrorLectura::Tiempo));
    assert!(t.elapsed() < Duration::from_secs(2));
}

#[test]
fn sin_servidor_es_error_de_red_con_detalle() {
    // Puerto 1 de localhost: conexión rechazada.
    let r = cliente().get("http://127.0.0.1:1/", &[], Duration::from_secs(5));
    match r {
        Err(ErrorHttp::Red(d)) => assert!(!d.is_empty()),
        otro => panic!("{:?}", otro.err()),
    }
}

#[test]
fn el_tope_de_tamano_corta_la_lectura() {
    let (base, _rx) = servidor(|s| {
        let _ = write!(
            s,
            "HTTP/1.1 200 OK\r\nContent-Length: 5000\r\nConnection: close\r\n\r\n"
        );
        let _ = s.write_all(&[b'a'; 5000]);
    });
    let mut r = cliente()
        .get(&format!("{base}/"), &[], Duration::from_secs(5))
        .unwrap();
    assert_eq!(leer_todo(r.as_mut(), 1000), Err(ErrorLectura::Grande));
}
