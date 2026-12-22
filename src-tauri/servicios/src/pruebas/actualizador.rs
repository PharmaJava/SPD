//! Traducción de `tests/principal-actualizaciones.test.ts` (red y diálogos simulados).

use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};

use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use spd_dominio::actualizaciones::{PreferenciasActualizacion, URL_API_LISTA, URL_API_ULTIMA};

use super::http_simulado::{redir, resp, ClienteSimulado, Simulada};
use crate::actualizador::*;
use crate::contrato::{EstadoBusquedaActualizacion, PreferenciasActualizacionesParciales};
use crate::error::{ErrorSpd, ResultadoSpd};
use crate::http::{ClienteHttp, ErrorHttp};

const INST: &[u8] = b"instalador-falso";

fn sha() -> String {
    hex::encode(Sha256::digest(INST))
}

fn dl(n: &str) -> String {
    format!("https://github.com/PharmaJava/SPD/releases/download/v1.1.0/{n}")
}

fn release() -> Value {
    json!({ "tag_name": "v1.1.0", "name": "SPD 1.1.0", "body": "Mejoras", "published_at": "2026-10-01T00:00:00Z", "assets": [
        { "name": "SPD-1.1.0-x64-setup.exe", "browser_download_url": dl("SPD-1.1.0-x64-setup.exe"), "size": 16 },
        { "name": "SHA256SUMS.txt", "browser_download_url": dl("SHA256SUMS.txt"), "size": 80 }] })
}

#[derive(Default)]
struct Opc {
    sumas: Option<String>,
    instalador: Option<Vec<u8>>,
    decision: Option<Decision>,
    cierre: Option<bool>,
    copia: Option<bool>,
    version: Option<&'static str>,
    redireccion: Option<String>,
    plataforma: Option<&'static str>,
}

struct Montado {
    http: ClienteSimulado,
    plataforma: String,
    version: String,
    decision: Decision,
    cierre: bool,
    copia: bool,
    log: Arc<Mutex<Vec<String>>>,
    prefs: Mutex<Option<Value>>,
    borradas: Mutex<Vec<String>>,
}

struct Escritor(Arc<Mutex<Vec<String>>>);
impl Write for Escritor {
    fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().push("escribe".into());
        Ok(b.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

impl DepsActualizador for Montado {
    fn http(&self) -> &dyn ClienteHttp {
        &self.http
    }
    fn plataforma(&self) -> &str {
        &self.plataforma
    }
    fn version_actual(&self) -> &str {
        &self.version
    }
    fn leer_prefs(&self) -> Result<Value, String> {
        Ok(self.prefs.lock().unwrap().clone().unwrap_or(Value::Null))
    }
    fn guardar_prefs(&self, p: &PreferenciasActualizacion) -> Result<(), String> {
        *self.prefs.lock().unwrap() = Some(serde_json::to_value(p).unwrap());
        Ok(())
    }
    fn preguntar(&self, _a: &str, _n: &str, _notas: &str) -> Decision {
        self.log.lock().unwrap().push("preguntar".into());
        self.decision
    }
    fn confirmar_cierre(&self, _v: &str) -> bool {
        self.log.lock().unwrap().push("confirmarCierre".into());
        self.cierre
    }
    fn copia_antes(&self, v: &str) -> ResultadoSpd<Option<String>> {
        self.log.lock().unwrap().push(format!("copia {v}"));
        if self.copia {
            Ok(Some("x".into()))
        } else {
            Err(ErrorSpd::simple("disco lleno"))
        }
    }
    fn crear_carpeta_temporal(&self) -> Result<PathBuf, String> {
        Ok(PathBuf::from("/tmp/t"))
    }
    fn abrir_escritura(&self, _ruta: &Path) -> Result<Box<dyn Write>, String> {
        // El escritor anota en el mismo `log` (compartido).
        Ok(Box::new(Escritor(Arc::clone(&self.log))))
    }
    fn borrar_carpeta(&self, ruta: &Path) {
        self.borradas
            .lock()
            .unwrap()
            .push(ruta.display().to_string());
    }
    fn cerrar_y_lanzar(&self, ruta: &Path) -> Result<(), String> {
        self.log
            .lock()
            .unwrap()
            .push(format!("lanza {}", ruta.display()));
        Ok(())
    }
}

impl Montado {
    fn log(&self) -> Vec<String> {
        self.log.lock().unwrap().clone()
    }
    fn lanzado(&self) -> bool {
        self.log().iter().any(|x| x.starts_with("lanza"))
    }
    fn borradas(&self) -> Vec<String> {
        self.borradas.lock().unwrap().clone()
    }
    fn descargo(&self) -> bool {
        self.http
            .urls()
            .iter()
            .any(|u| u.contains("/releases/download/"))
    }
}

fn montar(o: Opc) -> Box<Montado> {
    let sumas = o
        .sumas
        .clone()
        .unwrap_or_else(|| format!("{}  SPD-1.1.0-x64-setup.exe\n", sha()));
    let inst = o.instalador.clone().unwrap_or_else(|| INST.to_vec());
    let red = o.redireccion.clone();
    let http = ClienteSimulado::new(move |url, _| {
        if url == URL_API_ULTIMA {
            return resp(200, release().to_string());
        }
        if url == URL_API_LISTA {
            return resp(200, json!([release()]).to_string());
        }
        if url == dl("SHA256SUMS.txt") {
            return resp(200, sumas.clone());
        }
        if url == dl("SPD-1.1.0-x64-setup.exe") {
            return match &red {
                Some(r) => redir(302, r),
                None => resp(200, inst.clone()),
            };
        }
        if url.starts_with("https://objects.githubusercontent.com/")
            || url.starts_with("https://release-assets.githubusercontent.com/")
        {
            return resp(200, INST);
        }
        resp(404, "")
    });
    Box::new(Montado {
        http,
        plataforma: o.plataforma.unwrap_or("win32").into(),
        version: o.version.unwrap_or("1.0.0").into(),
        decision: o.decision.unwrap_or(Decision::Instalar),
        cierre: o.cierre.unwrap_or(true),
        copia: o.copia.unwrap_or(true),
        log: Arc::default(),
        prefs: Mutex::new(None),
        borradas: Mutex::new(Vec::new()),
    })
}

fn act<'a>(m: &'a Montado, o: &'a AtomicBool) -> Actualizador<'a> {
    Actualizador::new(m, o)
}

#[test]
fn flujo_feliz_pregunta_sumas_descarga_verificada_confirma_cierre_copia_lanza() {
    let m = montar(Opc::default());
    let o = AtomicBool::new(false);
    let r = act(&m, &o).buscar(true).unwrap();
    assert_eq!(r.estado, EstadoBusquedaActualizacion::Instalando);
    let log: Vec<String> = m.log().into_iter().filter(|x| x != "escribe").collect();
    // La ruta del instalador, con el separador de cada sistema (`\\` en Windows).
    let instalador = PathBuf::from("/tmp/t").join("SPD-1.1.0-x64-setup.exe");
    assert_eq!(
        log,
        [
            "preguntar".to_string(),
            "confirmarCierre".to_string(),
            "copia 1.1.0".to_string(),
            format!("lanza {}", instalador.display())
        ]
    );
}

#[test]
fn la_peticion_no_lleva_nada_de_la_farmacia() {
    let m = montar(Opc {
        decision: Some(Decision::Luego),
        ..Default::default()
    });
    let o = AtomicBool::new(false);
    act(&m, &o).buscar(true).unwrap();
    for p in m.http.pedidas.lock().unwrap().iter() {
        assert!(p.url.starts_with("https://"));
        let mut k: Vec<&String> = p.cabeceras.keys().collect();
        k.sort();
        assert_eq!(k, ["Accept", "User-Agent"]);
        assert_eq!(p.cabeceras["User-Agent"], "SPD-actualizador");
    }
}

#[test]
fn mas_tarde_y_no_volver_a_avisar() {
    let m = montar(Opc {
        decision: Some(Decision::Luego),
        ..Default::default()
    });
    let o = AtomicBool::new(false);
    let r = act(&m, &o).buscar(true).unwrap();
    assert_eq!(r.estado, EstadoBusquedaActualizacion::Pospuesta);
    assert!(!m.descargo());
    let i = montar(Opc {
        decision: Some(Decision::Ignorar),
        ..Default::default()
    });
    act(&i, &o).buscar(true).unwrap();
    assert_eq!(
        i.prefs.lock().unwrap().as_ref().unwrap()["versionIgnorada"],
        "1.1.0"
    );
    assert!(!i.descargo());
    let auto = act(&i, &o).buscar(false).unwrap();
    assert_eq!(auto.estado, EstadoBusquedaActualizacion::Ignorada);
    assert_eq!(i.log().iter().filter(|x| *x == "preguntar").count(), 1);
}

#[test]
fn suma_que_no_coincide_no_se_lanza_sin_suma_publicada_tampoco() {
    let o = AtomicBool::new(false);
    let mal = montar(Opc {
        instalador: Some(b"manipulado".to_vec()),
        ..Default::default()
    });
    let e = act(&mal, &o).buscar(true).unwrap_err();
    assert_eq!(e.codigo, "SUMA");
    assert!(!mal.lanzado());
    assert_eq!(mal.borradas(), ["/tmp/t"]);
    let sin = montar(Opc {
        sumas: Some(format!("{}  otro.exe\n", sha())),
        ..Default::default()
    });
    let e2 = act(&sin, &o).buscar(true).unwrap_err();
    assert_eq!(e2.codigo, "SUMA");
    assert!(!sin
        .log()
        .iter()
        .any(|x| x.starts_with("lanza") || x == "escribe"));
}

#[test]
fn si_la_copia_previa_falla_no_se_instala_si_no_se_confirma_el_cierre_tampoco() {
    let o = AtomicBool::new(false);
    let c = montar(Opc {
        copia: Some(false),
        ..Default::default()
    });
    let e = act(&c, &o).buscar(true).unwrap_err();
    assert_eq!(e.codigo, "COPIA_PREVIA");
    assert!(!c.lanzado());
    let n = montar(Opc {
        cierre: Some(false),
        ..Default::default()
    });
    let r2 = act(&n, &o).buscar(true).unwrap();
    assert_eq!(r2.estado, EstadoBusquedaActualizacion::Pospuesta);
    assert!(!n
        .log()
        .iter()
        .any(|x| x.starts_with("copia") || x.starts_with("lanza")));
    assert_eq!(n.borradas(), ["/tmp/t"]);
}

#[test]
fn redirecciones_a_github_se_siguen_a_otro_host_se_cancelan() {
    let o = AtomicBool::new(false);
    let bien = montar(Opc {
        redireccion: Some("https://objects.githubusercontent.com/abc".into()),
        ..Default::default()
    });
    assert_eq!(
        act(&bien, &o).buscar(true).unwrap().estado,
        EstadoBusquedaActualizacion::Instalando
    );
    // Como la manda GitHub de verdad: otro servidor suyo y más de 900 caracteres de firma.
    let larga = montar(Opc {
        redireccion: Some(format!(
            "https://release-assets.githubusercontent.com/github-production-release-asset/1?jwt={}",
            "a".repeat(850)
        )),
        ..Default::default()
    });
    assert_eq!(
        act(&larga, &o).buscar(true).unwrap().estado,
        EstadoBusquedaActualizacion::Instalando
    );
    for dest in [
        "https://evil.com/i.exe",
        "http://objects.githubusercontent.com/abc",
    ] {
        let mal = montar(Opc {
            redireccion: Some(dest.into()),
            ..Default::default()
        });
        let x = act(&mal, &o).buscar(true).unwrap_err();
        assert_eq!(x.codigo, "URL_NO_PERMITIDA", "{dest}");
        assert!(!mal.lanzado());
    }
}

#[test]
fn sin_downgrade_sin_windows_y_fallo_de_red_mensajes_claros() {
    let o = AtomicBool::new(false);
    let igual = montar(Opc {
        version: Some("1.1.0"),
        ..Default::default()
    });
    let r = act(&igual, &o).buscar(true).unwrap();
    assert_eq!(r.estado, EstadoBusquedaActualizacion::AlDia);
    assert!(!igual.log().contains(&"preguntar".to_string()));
    let linux = montar(Opc {
        plataforma: Some("linux"),
        ..Default::default()
    });
    assert!(act(&linux, &o).buscar(true).is_err());
    let mut sin_red = montar(Opc {
        decision: Some(Decision::Luego),
        cierre: Some(false),
        ..Default::default()
    });
    sin_red.http = ClienteSimulado::new(|_, _| Simulada::Falla(ErrorHttp::Red("ENOTFOUND".into())));
    let e = act(&sin_red, &o).buscar(true).unwrap_err();
    assert_eq!(e.codigo, "SIN_RED");
    assert!(e.mensaje.contains("conexión"));
    act(&sin_red, &o).comprobar_al_arrancar(); // no lanza
}

#[test]
fn comprobar_al_arrancar_respeta_la_preferencia() {
    let m = montar(Opc {
        decision: Some(Decision::Luego),
        ..Default::default()
    });
    let o = AtomicBool::new(false);
    let a = act(&m, &o);
    a.guardar_preferencias(&PreferenciasActualizacionesParciales {
        comprobar_al_arrancar: Some(false),
        version_ignorada: None,
    })
    .unwrap();
    a.comprobar_al_arrancar();
    assert_eq!(m.http.urls().len(), 0);
    a.guardar_preferencias(&PreferenciasActualizacionesParciales {
        comprobar_al_arrancar: Some(true),
        version_ignorada: None,
    })
    .unwrap();
    a.comprobar_al_arrancar();
    assert!(!m.http.urls().is_empty());
}

#[test]
fn lista_de_versiones_con_sha256_leido_de_sha256sums() {
    let m = montar(Opc::default());
    let o = AtomicBool::new(false);
    let r = act(&m, &o).listar_versiones().unwrap();
    assert_eq!(r[0].instalador.as_ref().unwrap().sha256, Some(sha()));
}

// La prueba TS «enlaces externos: sólo la web del autor y las releases del proyecto» es de
// `principal/seguridad-ventana.ts` (abrir enlaces desde la ventana): no es del actualizador y no se traduce aquí.

// ───────────── Añadidas ─────────────

#[test]
fn ocupado_una_sola_busqueda_a_la_vez() {
    let m = montar(Opc::default());
    let o = AtomicBool::new(true);
    assert_eq!(act(&m, &o).buscar(true).unwrap_err().codigo, "OCUPADO");
    assert_eq!(m.http.urls().len(), 0);
}

#[test]
fn guardar_preferencias_null_deja_de_ignorar_y_ausente_no_toca() {
    let m = montar(Opc::default());
    let o = AtomicBool::new(false);
    let a = act(&m, &o);
    let p = a
        .guardar_preferencias(&PreferenciasActualizacionesParciales {
            comprobar_al_arrancar: None,
            version_ignorada: Some(Some("v1.2.0".into())),
        })
        .unwrap();
    assert_eq!(p.version_ignorada.as_deref(), Some("1.2.0"));
    assert_eq!(p.version_actual, "1.0.0");
    let p = a
        .guardar_preferencias(&PreferenciasActualizacionesParciales::default())
        .unwrap();
    assert_eq!(p.version_ignorada.as_deref(), Some("1.2.0"));
    let p = a
        .guardar_preferencias(&PreferenciasActualizacionesParciales {
            comprobar_al_arrancar: None,
            version_ignorada: Some(None),
        })
        .unwrap();
    assert_eq!(p.version_ignorada, None);
    assert!(p.comprobar_al_arrancar);
}

#[test]
fn notas_para_dialogo_recorta() {
    assert_eq!(
        notas_para_dialogo("  ", 1200),
        "Esta versión no trae notas."
    );
    assert_eq!(notas_para_dialogo(" hola ", 1200), "Novedades:\nhola");
    assert_eq!(notas_para_dialogo("abcdef", 4), "Novedades:\nabc…");
}

// ───────────── Redirecciones (añadidas: el TS sólo probaba «a GitHub sí, a otro host no») ─────────────

/// Simulador de redirecciones: `saltos(url)` devuelve la respuesta de cada URL del instalador.
fn con_saltos(saltos: impl Fn(&str) -> Option<Simulada> + Send + Sync + 'static) -> Box<Montado> {
    let mut m = montar(Opc::default());
    let sumas = format!("{}  SPD-1.1.0-x64-setup.exe\n", sha());
    m.http = ClienteSimulado::new(move |url, _| {
        if url == URL_API_ULTIMA {
            return resp(200, release().to_string());
        }
        if url == dl("SHA256SUMS.txt") {
            return resp(200, sumas.clone());
        }
        saltos(url).unwrap_or_else(|| resp(404, ""))
    });
    m
}

#[test]
fn redireccion_relativa_se_resuelve_contra_la_url_actual_y_se_comprueba() {
    let o = AtomicBool::new(false);
    let m = con_saltos(|u| {
        if u == dl("SPD-1.1.0-x64-setup.exe") {
            Some(redir(
                302,
                "/PharmaJava/SPD/releases/download/v1.1.0/otro.exe",
            ))
        } else if u == dl("otro.exe") {
            Some(resp(200, INST))
        } else {
            None
        }
    });
    let r = act(&m, &o).buscar(true).unwrap();
    assert_eq!(r.estado, EstadoBusquedaActualizacion::Instalando);
    assert!(m.http.urls().contains(&dl("otro.exe")));
}

#[test]
fn una_cadena_de_redirecciones_valida_se_sigue_hasta_cinco_saltos() {
    let o = AtomicBool::new(false);
    // 5 saltos: instalador → objects/1 → … → objects/5 (200).
    let m = con_saltos(|u| {
        if u == dl("SPD-1.1.0-x64-setup.exe") {
            return Some(redir(301, "https://objects.githubusercontent.com/1"));
        }
        let n: u32 = u
            .strip_prefix("https://objects.githubusercontent.com/")?
            .parse()
            .ok()?;
        Some(if n < 5 {
            redir(
                307,
                &format!("https://objects.githubusercontent.com/{}", n + 1),
            )
        } else {
            resp(200, INST)
        })
    });
    let r = act(&m, &o).buscar(true).unwrap();
    assert_eq!(r.estado, EstadoBusquedaActualizacion::Instalando);
}

#[test]
fn mas_de_cinco_redirecciones_se_cancela_y_no_se_instala() {
    let o = AtomicBool::new(false);
    let m = con_saltos(|u| {
        if u == dl("SPD-1.1.0-x64-setup.exe") {
            return Some(redir(302, "https://objects.githubusercontent.com/1"));
        }
        let n: u32 = u
            .strip_prefix("https://objects.githubusercontent.com/")?
            .parse()
            .ok()?;
        Some(redir(
            302,
            &format!("https://objects.githubusercontent.com/{}", n + 1),
        ))
    });
    let e = act(&m, &o).buscar(true).unwrap_err();
    assert_eq!(e.codigo, "RESPUESTA");
    assert_eq!(e.mensaje, "Demasiadas redirecciones.");
    assert!(!m.lanzado());
    assert!(!m.log().contains(&"escribe".to_string()));
    // Instalador + 5 saltos: ni uno más.
    let saltos = m
        .http
        .urls()
        .iter()
        .filter(|u| u.contains("githubusercontent") || u.contains("/download/v1.1.0/SPD"))
        .count();
    assert_eq!(saltos, 6);
}

#[test]
fn redireccion_sin_location_o_a_un_destino_que_no_es_url_se_rechaza() {
    let o = AtomicBool::new(false);
    let m = con_saltos(|u| {
        (u == dl("SPD-1.1.0-x64-setup.exe")).then(|| Simulada::Ok(302, Vec::new(), Vec::new()))
    });
    let e = act(&m, &o).buscar(true).unwrap_err();
    assert_eq!(e.codigo, "RESPUESTA");
    assert!(!m.lanzado());
    let m =
        con_saltos(|u| (u == dl("SPD-1.1.0-x64-setup.exe")).then(|| redir(302, "https://[::1")));
    let e = act(&m, &o).buscar(true).unwrap_err();
    assert_eq!(
        (e.codigo.as_str(), e.mensaje.as_str()),
        ("RESPUESTA", "Redirección no válida.")
    );
    assert!(!m.lanzado());
}

#[test]
fn redirecciones_con_credenciales_o_a_un_host_parecido_se_cancelan() {
    let o = AtomicBool::new(false);
    for dest in [
        "https://objects.githubusercontent.com.evil.com/x",
        "https://evilgithubusercontent.com/x",
        "https://u:p@objects.githubusercontent.com/x",
        "//evil.com/x",
        "https://github.com:8443/x",
    ] {
        let d = dest.to_string();
        let m = con_saltos(move |u| (u == dl("SPD-1.1.0-x64-setup.exe")).then(|| redir(302, &d)));
        let e = act(&m, &o).buscar(true).unwrap_err();
        assert_eq!(e.codigo, "URL_NO_PERMITIDA", "{dest}");
        // Se corta en la propia redirección (mensaje del TS), no sólo al ir a pedir el salto.
        assert_eq!(
            e.mensaje, "El servidor intentó redirigir a una dirección no permitida: se cancela.",
            "{dest}"
        );
        assert!(!m.lanzado(), "{dest}");
        assert!(
            !m.http
                .urls()
                .iter()
                .any(|u| !u.starts_with("https://api.github.com/")
                    && !u.starts_with("https://github.com/PharmaJava/SPD/")),
            "{dest}: no se pide nada fuera de GitHub"
        );
    }
}

#[test]
fn la_api_de_releases_no_puede_redirigir_fuera_de_api_github() {
    // El JSON sólo se acepta de api.github.com/repos/…: aunque la redirección sea a GitHub, otro camino se rechaza.
    let o = AtomicBool::new(false);
    let mut m = montar(Opc::default());
    m.http = ClienteSimulado::new(|url, _| {
        if url == URL_API_ULTIMA {
            redir(302, "https://objects.githubusercontent.com/release.json")
        } else {
            resp(200, release().to_string())
        }
    });
    let e = act(&m, &o).buscar(true).unwrap_err();
    assert_eq!(e.codigo, "URL_NO_PERMITIDA");
    assert_eq!(m.http.urls(), [URL_API_ULTIMA]);
    assert!(!m.log().contains(&"preguntar".to_string()));
}

#[test]
fn la_suma_se_comprueba_tambien_tras_una_redireccion() {
    let o = AtomicBool::new(false);
    let m = con_saltos(|u| {
        if u == dl("SPD-1.1.0-x64-setup.exe") {
            Some(redir(302, "https://objects.githubusercontent.com/abc"))
        } else if u.starts_with("https://objects.githubusercontent.com/") {
            Some(resp(200, &b"manipulado"[..]))
        } else {
            None
        }
    });
    let e = act(&m, &o).buscar(true).unwrap_err();
    assert_eq!(e.codigo, "SUMA");
    assert!(!m.lanzado());
    assert_eq!(m.borradas(), ["/tmp/t"]);
}

/// Añadida (2.0): una release cuyo instalador sólo lleva el nombre de la 1.x (`SPD-<v>-win-x64.exe`) se trata como
/// «sin instalador»: ni pregunta ni descarga. Es lo que impide mezclar instaladores de la 1.x y de la 2.x.
#[test]
fn una_release_con_el_instalador_de_la_1x_no_se_instala() {
    let o = AtomicBool::new(false);
    let mut m = montar(Opc::default());
    let rel = json!({ "tag_name": "v1.1.0", "name": "SPD 1.1.0", "body": "", "published_at": "2026-10-01T00:00:00Z", "assets": [
        { "name": "SPD-1.1.0-win-x64.exe", "browser_download_url": dl("SPD-1.1.0-win-x64.exe"), "size": 16 },
        { "name": "SHA256SUMS.txt", "browser_download_url": dl("SHA256SUMS.txt"), "size": 80 }] });
    m.http = ClienteSimulado::new(move |url, _| {
        if url == URL_API_ULTIMA {
            resp(200, rel.to_string())
        } else {
            resp(200, INST)
        }
    });
    let r = act(&m, &o).buscar(true).unwrap();
    assert_eq!(r.estado, EstadoBusquedaActualizacion::SinInstalador);
    assert!(m.log().is_empty(), "ni pregunta: {:?}", m.log());
    assert_eq!(m.http.urls(), [URL_API_ULTIMA]);
}
