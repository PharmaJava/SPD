//! Pruebas del adaptador del actualizador con un doble de [`Sistema`]: textos y botones de los diálogos (los de
//! `main.ts`), preferencias en disco, carpeta y fichero de descarga, y el orden del cierre antes de instalar.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::json;
use spd_servicios::actualizador::{Actualizador, Decision, DepsActualizador};
use spd_servicios::contrato::PreferenciasActualizacionesParciales;
use spd_servicios::error::ResultadoSpd;
use spd_servicios::http::{ClienteHttp, ErrorHttp, RespuestaHttp};

use super::*;

/// Cliente que no debe usarse: estas pruebas no salen a la red.
struct SinRed;
impl ClienteHttp for SinRed {
    fn get(
        &self,
        _url: &str,
        _c: &[(&str, &str)],
        _t: Duration,
    ) -> Result<Box<dyn RespuestaHttp>, ErrorHttp> {
        Err(ErrorHttp::Red("sin red en pruebas".into()))
    }
}

#[derive(Default)]
struct Doble {
    /// Qué botón «pulsa» la persona en cada diálogo (por orden). `None` = cierra el diálogo.
    pulsar: Mutex<Vec<Option<String>>>,
    dialogos: Mutex<Vec<(String, String, Vec<String>)>>,
    log: Mutex<Vec<String>>,
    lanzar_falla: bool,
}

impl Sistema for Doble {
    fn dialogo(&self, titulo: &str, mensaje: &str, botones: &[&str]) -> Option<String> {
        self.dialogos.lock().unwrap().push((
            titulo.into(),
            mensaje.into(),
            botones.iter().map(|b| b.to_string()).collect(),
        ));
        let mut p = self.pulsar.lock().unwrap();
        if p.is_empty() {
            None
        } else {
            p.remove(0)
        }
    }
    fn copia_antes(&self, version: &str) -> ResultadoSpd<Option<String>> {
        self.log.lock().unwrap().push(format!("copia {version}"));
        Ok(Some("copia".into()))
    }
    fn cerrar_datos(&self, tope: Duration) {
        assert_eq!(tope, Duration::from_secs(8));
        self.log.lock().unwrap().push("cerrar datos".into());
    }
    fn lanzar(&self, ruta: &Path) -> Result<(), String> {
        self.log
            .lock()
            .unwrap()
            .push(format!("lanzar {}", ruta.display()));
        if self.lanzar_falla {
            Err("no arranca".into())
        } else {
            Ok(())
        }
    }
    fn avisar_interfaz(&self) {
        self.log.lock().unwrap().push("avisar".into());
    }
    fn salir(&self) {
        self.log.lock().unwrap().push("salir".into());
    }
}

fn deps(dir: &Path, sistema: Doble) -> DepsAplicacion<Doble> {
    DepsAplicacion {
        sistema,
        http: Arc::new(SinRed),
        ruta_preferencias: ruta_preferencias(&dir.join("datos")),
        carpeta_temporal: dir.join("tmp"),
        version: "1.0.5".into(),
        plataforma: "win32".into(),
    }
}

fn pulsando(botones: &[Option<&str>]) -> Doble {
    Doble {
        pulsar: Mutex::new(botones.iter().map(|b| b.map(String::from)).collect()),
        ..Default::default()
    }
}

#[test]
fn textos_de_los_dialogos_son_los_del_ts() {
    assert_eq!(
        texto_pregunta("1.0.5", "1.1.0", "Mejoras"),
        "Hay una versión nueva de SPD: 1.1.0 (tienes la 1.0.5).\n\nNovedades:\nMejoras\n\nSi aceptas: se hará una copia de seguridad de tus datos, se descargará el instalador desde github.com/PharmaJava/SPD, se comprobará su suma SHA-256 y sólo entonces se te pedirá cerrar SPD para instalarlo."
    );
    assert!(texto_pregunta("1", "2", "  ").contains("\n\nEsta versión no trae notas.\n\n"));
    // Notas largas: recortadas a 1200 (las de una release no pueden llenar el diálogo).
    let largo = texto_pregunta("1", "2", &"a".repeat(5000));
    assert!(largo.contains(&format!("Novedades:\n{}…", "a".repeat(1199))));
    assert_eq!(
        texto_cierre("1.1.0"),
        "Descarga de la versión 1.1.0 verificada.\n\nPara instalarla hay que cerrar SPD ahora. Guarda lo que estés haciendo. Antes de instalar se hará una copia de seguridad («antes de actualizar a v1.1.0»)."
    );
    assert_eq!(TITULO, "Actualización de SPD");
}

#[test]
fn el_boton_predeterminado_es_siempre_el_seguro() {
    // Windows (TaskDialog) hace predeterminado el primero: tiene que ser el que no instala (defaultId de Electron).
    assert_eq!(
        BOTONES_PREGUNTA,
        [
            "Más tarde",
            "Instalar ahora",
            "No volver a avisar de esta versión"
        ]
    );
    assert_eq!(BOTONES_CIERRE, ["Cancelar", "Cerrar SPD e instalar"]);
    assert_eq!(decision_de(Some(BOTONES_PREGUNTA[0])), Decision::Luego);
}

#[test]
fn solo_instalar_ahora_instala_cerrar_el_dialogo_o_cualquier_otra_cosa_es_mas_tarde() {
    assert_eq!(decision_de(Some("Instalar ahora")), Decision::Instalar);
    assert_eq!(
        decision_de(Some("No volver a avisar de esta versión")),
        Decision::Ignorar
    );
    for otro in [
        None,
        Some("Más tarde"),
        Some("Ok"),
        Some("Yes"),
        Some("instalar ahora"),
        Some(""),
    ] {
        assert_eq!(decision_de(otro), Decision::Luego, "{otro:?}");
    }
    let dir = tempfile::tempdir().unwrap();
    for (pulsado, esperado) in [
        (Some("Instalar ahora"), Decision::Instalar),
        (Some("Más tarde"), Decision::Luego),
        (
            Some("No volver a avisar de esta versión"),
            Decision::Ignorar,
        ),
        (None, Decision::Luego),
    ] {
        let d = deps(dir.path(), pulsando(&[pulsado]));
        assert_eq!(d.preguntar("1.0.5", "1.1.0", "Mejoras"), esperado);
        let dl = d.sistema.dialogos.lock().unwrap();
        assert_eq!(dl[0].0, "Actualización de SPD");
        assert_eq!(dl[0].2, BOTONES_PREGUNTA);
    }
}

#[test]
fn confirmar_cierre_solo_con_su_boton() {
    let dir = tempfile::tempdir().unwrap();
    for (pulsado, esperado) in [
        (Some("Cerrar SPD e instalar"), true),
        (Some("Cancelar"), false),
        (None, false),
        (Some("Instalar ahora"), false),
    ] {
        let d = deps(dir.path(), pulsando(&[pulsado]));
        assert_eq!(d.confirmar_cierre("1.1.0"), esperado, "{pulsado:?}");
        assert_eq!(d.sistema.dialogos.lock().unwrap()[0].2, BOTONES_CIERRE);
    }
}

#[test]
fn preferencias_en_un_json_de_la_carpeta_de_datos_escrito_de_forma_atomica() {
    let dir = tempfile::tempdir().unwrap();
    let d = deps(dir.path(), Doble::default());
    let o = AtomicBool::new(false);
    let a = Actualizador::new(&d, &o);
    // Sin fichero: valores por defecto (comprobar al arrancar).
    let p = a.estado().unwrap();
    assert!(p.comprobar_al_arrancar);
    assert_eq!(p.version_actual, "1.0.5");
    let p = a
        .guardar_preferencias(&PreferenciasActualizacionesParciales {
            comprobar_al_arrancar: Some(false),
            version_ignorada: Some(Some("1.2.0".into())),
        })
        .unwrap();
    assert!(!p.comprobar_al_arrancar);
    let ruta = dir.path().join("datos").join("actualizaciones.json");
    assert_eq!(d.ruta_preferencias, ruta);
    let guardado: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&ruta).unwrap()).unwrap();
    assert_eq!(
        guardado,
        json!({"comprobarAlArrancar": false, "versionIgnorada": "1.2.0", "ultimaComprobacion": null})
    );
    // Sin restos del temporal de la escritura atómica.
    let nombres: Vec<String> = std::fs::read_dir(dir.path().join("datos"))
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(nombres, ["actualizaciones.json"]);
    // Se relee de disco (otro actualizador, mismo fichero).
    let d2 = deps(dir.path(), Doble::default());
    let p2 = Actualizador::new(&d2, &o).estado().unwrap();
    assert!(!p2.comprobar_al_arrancar);
    assert_eq!(p2.version_ignorada.as_deref(), Some("1.2.0"));
}

#[test]
fn preferencias_danadas_valores_por_defecto_sin_error() {
    let dir = tempfile::tempdir().unwrap();
    let d = deps(dir.path(), Doble::default());
    std::fs::create_dir_all(dir.path().join("datos")).unwrap();
    for basura in ["{roto", "[]", "null", "\"x\"", ""] {
        std::fs::write(&d.ruta_preferencias, basura).unwrap();
        let p = Actualizador::new(&d, &AtomicBool::new(false))
            .estado()
            .unwrap();
        assert!(p.comprobar_al_arrancar, "{basura}");
        assert_eq!(p.version_ignorada, None, "{basura}");
    }
}

#[test]
fn carpeta_de_descarga_propia_y_fichero_nuevo() {
    let dir = tempfile::tempdir().unwrap();
    let d = deps(dir.path(), Doble::default());
    let c1 = d.crear_carpeta_temporal().unwrap();
    let c2 = d.crear_carpeta_temporal().unwrap();
    assert_ne!(c1, c2);
    assert_eq!(c1.parent(), Some(dir.path().join("tmp").as_path()));
    assert!(c1
        .file_name()
        .unwrap()
        .to_string_lossy()
        .starts_with("spd-actualizacion-"));
    let f = c1.join("SPD-1.1.0-x64-setup.exe");
    {
        let mut w = d.abrir_escritura(&f).unwrap();
        w.write_all(b"instalador").unwrap();
        w.flush().unwrap();
    }
    assert_eq!(std::fs::read(&f).unwrap(), b"instalador");
    // Nunca se escribe encima de un fichero que ya estaba (podría ser de otro).
    assert!(d.abrir_escritura(&f).is_err());
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(
            std::fs::metadata(&c1).unwrap().permissions().mode() & 0o777,
            0o700
        );
        assert_eq!(
            std::fs::metadata(&f).unwrap().permissions().mode() & 0o777,
            0o600
        );
    }
    d.borrar_carpeta(&c1);
    assert!(!c1.exists());
    d.borrar_carpeta(&c1); // ya no está: no pasa nada
}

#[test]
fn cerrar_y_lanzar_cierra_la_base_antes_lanza_y_sale() {
    let dir = tempfile::tempdir().unwrap();
    let d = deps(dir.path(), Doble::default());
    d.cerrar_y_lanzar(&PathBuf::from("/tmp/x/SPD.exe")).unwrap();
    assert_eq!(
        *d.sistema.log.lock().unwrap(),
        ["cerrar datos", "lanzar /tmp/x/SPD.exe", "salir"]
    );
}

#[test]
fn si_el_instalador_no_arranca_spd_no_se_cierra_y_avisa_a_la_interfaz() {
    let dir = tempfile::tempdir().unwrap();
    let d = deps(
        dir.path(),
        Doble {
            lanzar_falla: true,
            ..Default::default()
        },
    );
    assert!(d.cerrar_y_lanzar(&PathBuf::from("/tmp/x/SPD.exe")).is_err());
    let log = d.sistema.log.lock().unwrap().clone();
    assert_eq!(log, ["cerrar datos", "lanzar /tmp/x/SPD.exe", "avisar"]);
}

#[test]
fn plataforma_solo_win32_en_windows() {
    assert_eq!(plataforma_actual() == "win32", cfg!(windows));
    assert!(!plataforma_actual().is_empty());
}

#[test]
fn copia_previa_pasa_por_el_sistema() {
    let dir = tempfile::tempdir().unwrap();
    let d = deps(dir.path(), Doble::default());
    assert_eq!(d.copia_antes("1.1.0").unwrap().as_deref(), Some("copia"));
    assert_eq!(*d.sistema.log.lock().unwrap(), ["copia 1.1.0"]);
}

/// Flujo completo con el adaptador (sin red: la búsqueda falla con SIN_RED y no hay ningún diálogo).
#[test]
fn sin_red_ni_un_dialogo_y_mensaje_claro() {
    let dir = tempfile::tempdir().unwrap();
    let d = deps(dir.path(), Doble::default());
    let e = Actualizador::new(&d, &AtomicBool::new(false))
        .buscar(true)
        .unwrap_err();
    assert_eq!(e.codigo, "SIN_RED");
    assert!(d.sistema.dialogos.lock().unwrap().is_empty());
    assert!(d.sistema.log.lock().unwrap().is_empty());
}
