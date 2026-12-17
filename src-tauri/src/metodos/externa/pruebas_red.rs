//! Pruebas de la parte «red» del grupo externo a través de `invocar` (como `pruebas_externo.rs` del escritorio):
//! `codigoSvg`, `consultarCima` y los cuatro métodos del actualizador, con dobles de la red y del adaptador.

use std::io;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, Mutex, OnceLock, Weak};
use std::time::Duration;

use chrono::{DateTime, Utc};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use spd_dominio::actualizaciones::{PreferenciasActualizacion, URL_API_LISTA, URL_API_ULTIMA};
use spd_servicios::actualizador::{Decision, DepsActualizador};
use spd_servicios::almacen::OpcionesAlmacen;
use spd_servicios::error::{ErrorSpd, ResultadoSpd};
use spd_servicios::http::{ClienteHttp, ErrorHttp, RespuestaHttp};
use spd_servicios::llave::ParametrosKdf;

use super::*;
use crate::comandos::invocar_en;
use crate::estado::EstadoApp;

fn estado() -> (tempfile::TempDir, Arc<EstadoApp>) {
    let dir = tempfile::tempdir().unwrap();
    let mut op = OpcionesAlmacen::new(dir.path());
    op.kdf = ParametrosKdf { m: 64, t: 1, p: 1 };
    let reloj = || "2026-11-02T09:00:00Z".parse::<DateTime<Utc>>().unwrap();
    (dir, Arc::new(EstadoApp::con(op, "1.0.5", Box::new(reloj))))
}

fn llamar(e: &EstadoApp, metodo: &str, args: Value) -> Value {
    invocar_en(e, &json!(metodo), Some(&args))
}

// ───────────── Red simulada ─────────────

struct Respuesta(u16, Vec<u8>, usize);
impl RespuestaHttp for Respuesta {
    fn estado(&self) -> u16 {
        self.0
    }
    fn cabecera(&self, _n: &str) -> Option<String> {
        None
    }
    fn leer(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let n = buf.len().min(self.1.len() - self.2);
        buf[..n].copy_from_slice(&self.1[self.2..self.2 + n]);
        self.2 += n;
        Ok(n)
    }
}

type Ruta = Box<dyn Fn(&str) -> (u16, Vec<u8>) + Send + Sync>;

struct Red {
    rutas: Ruta,
    pedidas: Mutex<Vec<(String, Vec<String>)>>,
}

impl Red {
    fn new(rutas: impl Fn(&str) -> (u16, Vec<u8>) + Send + Sync + 'static) -> Arc<Red> {
        Arc::new(Red {
            rutas: Box::new(rutas),
            pedidas: Mutex::default(),
        })
    }
    fn urls(&self) -> Vec<String> {
        self.pedidas
            .lock()
            .unwrap()
            .iter()
            .map(|p| p.0.clone())
            .collect()
    }
}

impl ClienteHttp for Red {
    fn get(
        &self,
        url: &str,
        cabeceras: &[(&str, &str)],
        _t: Duration,
    ) -> Result<Box<dyn RespuestaHttp>, ErrorHttp> {
        self.pedidas.lock().unwrap().push((
            url.into(),
            cabeceras.iter().map(|(k, _)| k.to_string()).collect(),
        ));
        let (st, cuerpo) = (self.rutas)(url);
        Ok(Box::new(Respuesta(st, cuerpo, 0)))
    }
}

struct RedQueRevienta;
impl ClienteHttp for RedQueRevienta {
    fn get(
        &self,
        _u: &str,
        _c: &[(&str, &str)],
        _t: Duration,
    ) -> Result<Box<dyn RespuestaHttp>, ErrorHttp> {
        panic!("boom")
    }
}

// ───────────── codigoSvg ─────────────

#[test]
fn codigo_svg_responde_sin_plataforma() {
    let (_d, e) = estado();
    for s in ["qrcode", "datamatrix"] {
        let r = llamar(&e, "codigoSvg", json!(["https://ejemplo/hoja", s]));
        assert_eq!(r["ok"], true, "{r}");
        assert!(r["datos"].as_str().unwrap().starts_with("<svg"), "{r}");
    }
    assert_eq!(
        llamar(&e, "codigoSvg", json!(["x", "ean13"]))["codigo"],
        "CODIGO_SIMBOLOGIA"
    );
    assert_eq!(llamar(&e, "codigoSvg", json!([]))["codigo"], "CODIGO_VACIO");
    assert_eq!(
        llamar(&e, "codigoSvg", json!(["a\u{0}b", "qrcode"]))["codigo"],
        "CODIGO_CONTROL"
    );
}

// ───────────── consultarCima ─────────────

#[test]
fn consultar_cima_sin_cliente_no_disponible() {
    let (_d, e) = estado();
    assert_eq!(
        llamar(&e, "consultarCima", json!(["654321"])),
        json!({"ok": true, "datos": {"disponible": false, "aviso": "Este equipo no puede consultar CIMA."}})
    );
}

#[test]
fn consultar_cima_cn_no_valido_es_un_fallo_como_en_el_ts_y_no_sale_a_la_red() {
    let (_d, e) = estado();
    let red = Red::new(|_| (200, b"{}".to_vec()));
    e.externa().red.http = Some(red.clone());
    for a in [
        json!([]),
        json!(["12345"]),
        json!([654321]),
        json!(["65432a"]),
    ] {
        let r = llamar(&e, "consultarCima", a.clone());
        assert_eq!(r["ok"], false, "{a}");
        assert_eq!(r["codigo"], "CN_NO_VALIDO", "{a}");
    }
    assert!(red.urls().is_empty());
}

#[test]
fn consultar_cima_usa_el_cliente_y_solo_manda_el_cn() {
    let (_d, e) = estado();
    let red = Red::new(|_| (404, Vec::new()));
    e.externa().red.http = Some(red.clone());
    let r = llamar(&e, "consultarCima", json!(["6543210"]));
    assert_eq!(r["ok"], true);
    assert_eq!(r["datos"]["disponible"], false);
    assert_eq!(
        r["datos"]["aviso"],
        "CIMA no tiene ningún medicamento con ese código nacional (o no devolvió datos)."
    );
    assert_eq!(
        red.urls(),
        ["https://cima.aemps.es/cima/rest/medicamento?cn=654321"]
    );
    assert_eq!(red.pedidas.lock().unwrap()[0].1, ["Accept"]);
}

#[test]
fn consultar_cima_un_error_inesperado_es_no_disponible_con_su_mensaje() {
    let (_d, e) = estado();
    e.externa().red.http = Some(Arc::new(RedQueRevienta));
    assert_eq!(
        llamar(&e, "consultarCima", json!(["654321"])),
        json!({"ok": true, "datos": {"disponible": false, "aviso": "No se pudo consultar CIMA: boom"}})
    );
    // El grupo sigue respondiendo después (el cerrojo no queda envenenado ni cogido).
    assert_eq!(llamar(&e, "codigoSvg", json!(["x", "qrcode"]))["ok"], true);
}

// ───────────── Actualizador ─────────────

const INST: &[u8] = b"instalador-falso";

fn dl(n: &str) -> String {
    format!("https://github.com/PharmaJava/SPD/releases/download/v1.1.0/{n}")
}

fn release() -> Value {
    json!({ "tag_name": "v1.1.0", "name": "SPD 1.1.0", "body": "Mejoras", "published_at": "2026-10-01T00:00:00Z", "assets": [
        { "name": "SPD-1.1.0-x64-setup.exe", "browser_download_url": dl("SPD-1.1.0-x64-setup.exe"), "size": 16 },
        { "name": "SHA256SUMS.txt", "browser_download_url": dl("SHA256SUMS.txt"), "size": 80 }] })
}

fn github() -> Arc<Red> {
    Red::new(|url| {
        if url == URL_API_ULTIMA {
            (200, release().to_string().into_bytes())
        } else if url == URL_API_LISTA {
            (200, json!([release()]).to_string().into_bytes())
        } else if url == dl("SHA256SUMS.txt") {
            let s = format!(
                "{}  SPD-1.1.0-x64-setup.exe\n",
                hex::encode(Sha256::digest(INST))
            );
            (200, s.into_bytes())
        } else {
            (404, Vec::new())
        }
    })
}

/// «Diálogo abierto»: avisa por el primero y espera al segundo.
type Pausa = (Mutex<mpsc::Sender<()>>, Mutex<mpsc::Receiver<()>>);

/// Doble del adaptador. `preguntar` puede quedarse esperando (como un diálogo abierto) y comprueba los cerrojos.
struct DepsDoble {
    red: Arc<Red>,
    plataforma: &'static str,
    prefs: Mutex<Value>,
    preguntas: AtomicUsize,
    decision: Decision,
    /// Si está, `preguntar` avisa por `en_dialogo` y espera a `soltar`.
    pausa: Option<Pausa>,
    estado: OnceLock<Weak<EstadoApp>>,
    cerrojos_libres: Mutex<Option<bool>>,
}

impl DepsDoble {
    fn new(plataforma: &'static str) -> DepsDoble {
        DepsDoble {
            red: github(),
            plataforma,
            prefs: Mutex::new(Value::Null),
            preguntas: AtomicUsize::new(0),
            decision: Decision::Luego,
            pausa: None,
            estado: OnceLock::new(),
            cerrojos_libres: Mutex::new(None),
        }
    }
}

impl DepsActualizador for DepsDoble {
    fn http(&self) -> &dyn ClienteHttp {
        self.red.as_ref()
    }
    fn plataforma(&self) -> &str {
        self.plataforma
    }
    fn version_actual(&self) -> &str {
        "1.0.0"
    }
    fn leer_prefs(&self) -> Result<Value, String> {
        Ok(self.prefs.lock().unwrap().clone())
    }
    fn guardar_prefs(&self, p: &PreferenciasActualizacion) -> Result<(), String> {
        *self.prefs.lock().unwrap() = serde_json::to_value(p).unwrap();
        Ok(())
    }
    fn preguntar(&self, _a: &str, _n: &str, _notas: &str) -> Decision {
        self.preguntas.fetch_add(1, Ordering::SeqCst);
        if let Some(e) = self.estado.get().and_then(Weak::upgrade) {
            // Con el diálogo abierto, ni el grupo externo ni la base pueden estar cogidos.
            let libres = e.externa.try_lock().is_ok() && e.nucleo.try_lock().is_ok();
            *self.cerrojos_libres.lock().unwrap() = Some(libres);
        }
        if let Some((en_dialogo, soltar)) = &self.pausa {
            en_dialogo.lock().unwrap().send(()).unwrap();
            soltar.lock().unwrap().recv().unwrap();
        }
        self.decision
    }
    fn confirmar_cierre(&self, _v: &str) -> bool {
        false
    }
    fn copia_antes(&self, _v: &str) -> ResultadoSpd<Option<String>> {
        Err(ErrorSpd::simple("no se usa"))
    }
    fn crear_carpeta_temporal(&self) -> Result<std::path::PathBuf, String> {
        Err("no se usa".into())
    }
    fn abrir_escritura(&self, _r: &std::path::Path) -> Result<Box<dyn std::io::Write>, String> {
        Err("no se usa".into())
    }
    fn borrar_carpeta(&self, _r: &std::path::Path) {}
    fn cerrar_y_lanzar(&self, _r: &std::path::Path) -> Result<(), String> {
        Err("no se usa".into())
    }
}

fn con_deps(e: &Arc<EstadoApp>, d: DepsDoble) -> Arc<DepsDoble> {
    let d = Arc::new(d);
    d.estado.set(Arc::downgrade(e)).unwrap();
    e.externa().red.actualizador = Some(d.clone());
    d
}

const ACTUALIZADOR: [&str; 4] = [
    "estadoActualizaciones",
    "guardarPreferenciasActualizaciones",
    "buscarActualizaciones",
    "listarVersiones",
];

#[test]
fn sin_adaptador_el_actualizador_no_esta_disponible() {
    let (_d, e) = estado();
    for m in ACTUALIZADOR {
        assert_eq!(llamar(&e, m, json!([]))["codigo"], "NO_IMPLEMENTADO", "{m}");
    }
    comprobar_al_arrancar(&e); // sin adaptador: nada, y no lanza
}

#[test]
fn estado_y_preferencias_del_actualizador() {
    let (_d, e) = estado();
    let d = con_deps(&e, DepsDoble::new("win32"));
    assert_eq!(
        llamar(&e, "estadoActualizaciones", json!([])),
        json!({"ok": true, "datos": {"comprobarAlArrancar": true, "versionIgnorada": null, "ultimaComprobacion": null, "versionActual": "1.0.0"}})
    );
    let r = llamar(
        &e,
        "guardarPreferenciasActualizaciones",
        json!([{"comprobarAlArrancar": false, "versionIgnorada": "v1.1.0"}]),
    );
    assert_eq!(r["datos"]["comprobarAlArrancar"], false, "{r}");
    assert_eq!(r["datos"]["versionIgnorada"], "1.1.0");
    // Sin argumento o con un objeto vacío no se toca nada; `versionIgnorada: null` deja de ignorar.
    for a in [json!([]), json!([{}]), json!([null])] {
        let r = llamar(&e, "guardarPreferenciasActualizaciones", a.clone());
        assert_eq!(r["datos"]["versionIgnorada"], "1.1.0", "{a}");
        assert_eq!(r["datos"]["comprobarAlArrancar"], false, "{a}");
    }
    let r = llamar(
        &e,
        "guardarPreferenciasActualizaciones",
        json!([{"versionIgnorada": null}]),
    );
    assert_eq!(r["datos"]["versionIgnorada"], Value::Null);
    assert_eq!(d.prefs.lock().unwrap()["comprobarAlArrancar"], false);
    // Un tipo equivocado es ARGUMENTOS (contrato tipado; ver la doc de la capa de servicios).
    assert_eq!(
        llamar(
            &e,
            "guardarPreferenciasActualizaciones",
            json!([{"comprobarAlArrancar": "sí"}])
        )["codigo"],
        "ARGUMENTOS"
    );
    assert!(
        d.red.urls().is_empty(),
        "las preferencias no salen a la red"
    );
}

#[test]
fn buscar_desde_la_interfaz_es_manual_avisa_aunque_la_version_este_ignorada() {
    let (_d, e) = estado();
    let d = con_deps(&e, DepsDoble::new("win32"));
    *d.prefs.lock().unwrap() = json!({"comprobarAlArrancar": true, "versionIgnorada": "1.1.0"});
    let r = llamar(&e, "buscarActualizaciones", json!([]));
    assert_eq!(r["ok"], true, "{r}");
    assert_eq!(r["datos"]["estado"], "pospuesta");
    assert_eq!(
        r["datos"]["mensaje"],
        "De acuerdo: no se ha instalado nada."
    );
    assert_eq!(d.preguntas.load(Ordering::SeqCst), 1);
    // La de arranque (no manual) respeta la versión ignorada: ni pregunta.
    comprobar_al_arrancar(&e);
    assert_eq!(d.preguntas.load(Ordering::SeqCst), 1);
}

#[test]
fn buscar_fuera_de_windows_falla_con_plataforma_sin_red() {
    let (_d, e) = estado();
    let d = con_deps(&e, DepsDoble::new("linux"));
    assert_eq!(
        llamar(&e, "buscarActualizaciones", json!([])),
        json!({"ok": false, "error": "Las actualizaciones automáticas sólo están disponibles en Windows.", "codigo": "PLATAFORMA"})
    );
    assert!(d.red.urls().is_empty());
}

#[test]
fn listar_versiones_con_su_suma() {
    let (_d, e) = estado();
    con_deps(&e, DepsDoble::new("win32"));
    let r = llamar(&e, "listarVersiones", json!([]));
    assert_eq!(r["ok"], true, "{r}");
    assert_eq!(
        r["datos"][0]["instalador"]["sha256"],
        hex::encode(Sha256::digest(INST))
    );
}

#[test]
fn comprobar_al_arrancar_respeta_la_preferencia_y_nunca_lanza() {
    let (_d, e) = estado();
    let d = con_deps(&e, DepsDoble::new("win32"));
    *d.prefs.lock().unwrap() = json!({"comprobarAlArrancar": false});
    comprobar_al_arrancar(&e);
    assert!(d.red.urls().is_empty());
    *d.prefs.lock().unwrap() = json!({"comprobarAlArrancar": true});
    comprobar_al_arrancar(&e);
    assert_eq!(d.red.urls()[0], URL_API_ULTIMA);
    // Sin red: tampoco lanza ni enseña nada.
    let (_d2, e2) = estado();
    let mut sin = DepsDoble::new("win32");
    sin.red = Red::new(|_| (503, Vec::new()));
    con_deps(&e2, sin);
    comprobar_al_arrancar(&e2);
}

/// Con un diálogo abierto (o una descarga en curso), ni el grupo externo ni la base quedan bloqueados, y una segunda
/// búsqueda responde OCUPADO enseguida en vez de esperar.
#[test]
fn el_cerrojo_se_suelta_antes_de_ir_a_la_red_y_ocupado_vale_entre_llamadas() {
    let (_d, e) = estado();
    let (tx_dialogo, rx_dialogo) = mpsc::channel();
    let (tx_soltar, rx_soltar) = mpsc::channel();
    let mut dd = DepsDoble::new("win32");
    dd.pausa = Some((Mutex::new(tx_dialogo), Mutex::new(rx_soltar)));
    let d = con_deps(&e, dd);
    let e1 = Arc::clone(&e);
    let h = std::thread::spawn(move || llamar(&e1, "buscarActualizaciones", json!([])));
    rx_dialogo
        .recv_timeout(Duration::from_secs(10))
        .expect("el diálogo no llegó a abrirse");
    assert_eq!(*d.cerrojos_libres.lock().unwrap(), Some(true));
    // Mientras tanto, el resto responde.
    assert_eq!(llamar(&e, "codigoSvg", json!(["x", "qrcode"]))["ok"], true);
    assert_eq!(llamar(&e, "estado", json!([]))["ok"], true);
    assert_eq!(
        llamar(&e, "buscarActualizaciones", json!([])),
        json!({"ok": false, "error": "Ya hay una comprobación o instalación en curso.", "codigo": "OCUPADO"})
    );
    tx_soltar.send(()).unwrap();
    let r = h.join().unwrap();
    assert_eq!(r["datos"]["estado"], "pospuesta", "{r}");
    // Terminada, se puede volver a buscar.
    let mut sin_pausa = DepsDoble::new("win32");
    sin_pausa.red = github();
    e.externa().red.actualizador = Some(Arc::new(sin_pausa));
    assert_eq!(llamar(&e, "buscarActualizaciones", json!([]))["ok"], true);
}
