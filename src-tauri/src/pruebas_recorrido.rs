//! Contrato que la interfaz necesita y que salió al recorrerla con Chromium contra este backend
//! (`tests/interfaz-rust.mjs`). Cada prueba fija una respuesta de la que depende una pantalla.

use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::Arc;

use chrono::{DateTime, Duration, Utc};
use serde_json::{json, Value};
use spd_servicios::almacen::OpcionesAlmacen;
use spd_servicios::contexto::sello_auditoria;
use spd_servicios::llave::ParametrosKdf;

use crate::comandos::invocar_en;
use crate::estado::EstadoApp;

const PASS: &str = "Frase-de-prueba-larga-2026";
const PIN: &str = "2468";

/// Estado con KDF barato y un reloj que avanza un segundo en cada lectura (las copias se nombran por la hora).
fn estado() -> (tempfile::TempDir, EstadoApp) {
    let dir = tempfile::tempdir().unwrap();
    let mut op = OpcionesAlmacen::new(dir.path().join("datos"));
    op.kdf = ParametrosKdf { m: 64, t: 1, p: 1 };
    op.sello = Some(Box::new(sello_auditoria));
    let base = "2026-11-02T09:00:00Z".parse::<DateTime<Utc>>().unwrap();
    let paso = Arc::new(AtomicI64::new(0));
    let reloj = move || base + Duration::seconds(paso.fetch_add(1, Ordering::SeqCst));
    (dir, EstadoApp::con(op, "2.0.0", Box::new(reloj)))
}

fn llamar(e: &EstadoApp, metodo: &str, args: Value) -> Value {
    invocar_en(e, &json!(metodo), Some(&args))
}

fn datos(e: &EstadoApp, metodo: &str, args: Value) -> Value {
    let r = llamar(e, metodo, args);
    assert_eq!(r["ok"], true, "{metodo}: {r}");
    r["datos"].clone()
}

/// Primer uso como lo hace la pantalla, con sesión del titular.
fn farmacia_con_sesion(e: &EstadoApp) {
    datos(
        e,
        "primerUso",
        json!([{
            "farmacia": { "nombre": "Farmacia de Pruebas", "titular": "Titular de Pruebas", "municipio": "Villaejemplo" },
            "titular": { "nombre": "Titular de Pruebas", "iniciales": "TDP", "pin": PIN },
            "contrasena": PASS,
            "momentos": [{ "nombre": "Desayuno", "hora": "08:00" }, { "nombre": "Cena", "hora": "21:00" }]
        }]),
    );
    let estado = datos(e, "estado", json!([]));
    if estado["sesion"].is_null() {
        let id = datos(e, "listarUsuarios", json!([]))[0]["id"].clone();
        datos(e, "iniciarSesion", json!([id, PIN]));
    }
}

/// «Crear copia ahora» sin carpeta elegida: SIN_CARPETA_COPIAS (como el TS), y la pantalla lo enseña. Con la carpeta
/// guardada en los ajustes, la copia sale y `listarCopias` la devuelve (la lista se vuelve a pedir tras crearla).
#[test]
fn copia_manual_exige_carpeta_y_luego_aparece_en_la_lista() {
    let (d, e) = estado();
    farmacia_con_sesion(&e);
    let r = llamar(&e, "crearCopia", json!([]));
    assert_eq!(r["ok"], false);
    assert_eq!(r["codigo"], "SIN_CARPETA_COPIAS");
    assert_eq!(datos(&e, "estadoCopias", json!([]))["carpeta"], Value::Null);
    let carpeta = d.path().join("copias-elegidas");
    std::fs::create_dir_all(&carpeta).unwrap();
    datos(
        &e,
        "guardarAjustes",
        json!([{ "carpetaCopias": carpeta.to_string_lossy() }]),
    );
    datos(&e, "crearCopia", json!([]));
    let lista = datos(&e, "listarCopias", json!([]));
    assert_eq!(lista.as_array().unwrap().len(), 1, "{lista}");
    assert_eq!(lista[0]["origen"], "manual");
    assert_eq!(lista[0]["restaurable"], true);
}

fn tipos_de_tareas(e: &EstadoApp) -> Vec<String> {
    datos(e, "panelHoy", json!([]))["tareas"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["tipo"].as_str().unwrap().to_string())
        .collect()
}

/// Sin carpeta de copias no se copia nada (ni la manual ni la automática, y tampoco a la carpeta del programa) y
/// «Hoy» lo dice con un bloqueo. Con carpeta y sin copias, un aviso; tras la primera copia, nada.
#[test]
fn hoy_avisa_en_rojo_sin_carpeta_de_copias_y_deja_de_avisar_al_copiar() {
    let (d, e) = estado();
    farmacia_con_sesion(&e);
    let panel = datos(&e, "panelHoy", json!([]));
    assert_eq!(panel["tareas"][0]["tipo"], "sin_carpeta_copias", "{panel}");
    assert_eq!(panel["tareas"][0]["gravedad"], "bloqueo");
    assert_eq!(panel["tareas"][0]["accion"], "elegirCarpetaCopias");
    // La automática tampoco copia a escondidas: sigue sin carpeta y el aviso no se va.
    let r = crate::metodos::sistema::crear_copia_automatica(&e).unwrap_err();
    assert_eq!(r.codigo, "SIN_CARPETA_COPIAS");
    assert!(tipos_de_tareas(&e).contains(&"sin_carpeta_copias".to_string()));
    let carpeta = d.path().join("usb-copias");
    std::fs::create_dir_all(&carpeta).unwrap();
    datos(
        &e,
        "guardarAjustes",
        json!([{ "carpetaCopias": carpeta.to_string_lossy() }]),
    );
    let t = tipos_de_tareas(&e);
    assert!(!t.contains(&"sin_carpeta_copias".to_string()), "{t:?}");
    assert!(t.contains(&"sin_copias".to_string()), "{t:?}");
    crate::metodos::sistema::crear_copia_automatica(&e).unwrap();
    let t = tipos_de_tareas(&e);
    assert!(
        !t.iter().any(|x| x.contains("copia")),
        "con copia reciente no hay aviso de copias: {t:?}"
    );
}

/// Tras restaurar, el programa sigue desbloqueado pero SIN sesión («Vuelve a iniciar sesión con tu PIN»): `estado`
/// lo dice con `sesion: null`, que es lo que la interfaz relee para pedir el PIN. Hasta entonces, nada clínico
/// responde (SIN_SESION), y con el PIN todo vuelve.
#[test]
fn restaurar_deja_desbloqueado_sin_sesion_y_estado_lo_dice() {
    let (d, e) = estado();
    farmacia_con_sesion(&e);
    let carpeta = d.path().join("copias");
    std::fs::create_dir_all(&carpeta).unwrap();
    datos(
        &e,
        "guardarAjustes",
        json!([{ "carpetaCopias": carpeta.to_string_lossy() }]),
    );
    datos(&e, "crearCopia", json!([]));
    let nombre = datos(&e, "listarCopias", json!([]))[0]["nombre"].clone();
    let r = datos(&e, "restaurarCopia", json!([nombre, PASS]));
    assert!(
        r["aviso"]
            .as_str()
            .unwrap()
            .contains("Vuelve a iniciar sesión con tu PIN"),
        "{r}"
    );
    let est = datos(&e, "estado", json!([]));
    assert_eq!(est["desbloqueado"], true);
    assert_eq!(est["sesion"], Value::Null, "{est}");
    for m in ["listarCopias", "listarPacientes", "panelHoy"] {
        let r = llamar(&e, m, json!([]));
        assert_eq!(r["codigo"], "SIN_SESION", "{m}: {r}");
    }
    let id = datos(&e, "listarUsuarios", json!([]))[0]["id"].clone();
    datos(&e, "iniciarSesion", json!([id, PIN]));
    assert_eq!(
        datos(&e, "listarCopias", json!([]))
            .as_array()
            .unwrap()
            .len(),
        2
    );
}
