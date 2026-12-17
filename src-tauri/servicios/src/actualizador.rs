//! Actualizaciones online: port del antiguo `src/principal/actualizaciones.ts` y `texto-actualizacion.ts`. Consulta SÓLO las
//! releases públicas de PharmaJava/SPD por HTTPS. Las reglas (URL, versiones, sumas) son las de
//! `spd_dominio::actualizaciones`; aquí va el flujo y la red.
//!
//! Reglas (todas con prueba en `pruebas/actualizador.rs`):
//!  - NUNCA se descarga ni se instala sin que la persona acepte en un diálogo («Instalar ahora»).
//!  - La petición no lleva nada de la farmacia ni de pacientes: un GET con Accept y un nombre de cliente genérico.
//!  - Sólo HTTPS y sólo github.com / *.githubusercontent.com (también en las redirecciones, que se siguen a mano).
//!  - Nunca hacia atrás: sólo se ofrece una versión estrictamente mayor que la instalada.
//!  - El instalador se compara con SHA256SUMS de la MISMA release ANTES de lanzarlo; sin suma → no se instala.
//!  - Antes de lanzarlo: copia de seguridad «antes de actualizar a vX»; si falla, no se instala.
//!  - Un fallo de red es un mensaje claro; nunca bloquea el programa.
//!
//! Todo lo que toca diálogos, disco o el proceso entra por [`DepsActualizador`] (se prueba con dobles).

use std::collections::HashMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use chrono::{DateTime, SecondsFormat, Utc};
use serde_json::Value;
use sha2::{Digest, Sha256};
use spd_dominio::actualizaciones::{
    coincide_suma, decidir_actualizacion, es_url_descarga_permitida, es_url_redireccion_permitida,
    interpretar_release, listar_versiones_publicadas, normalizar_preferencias, parsear_sumas,
    suma_de, EstadoBusqueda, MapaSumas, OpcionesDecision, PreferenciasActualizacion,
    ReleasePublicada, VersionPublicada, PREFERENCIAS_POR_DEFECTO, URL_API_LISTA, URL_API_ULTIMA,
};

use crate::contrato::{
    EstadoBusquedaActualizacion, PreferenciasActualizaciones, PreferenciasActualizacionesParciales,
    ResultadoBusquedaActualizacion,
};
use crate::error::{ErrorSpd, ResultadoSpd};
use crate::http::{
    leer_por_trozos, leer_todo, ClienteHttp, ErrorHttp, ErrorLectura, RespuestaHttp,
};

pub const TIEMPO_PETICION_MS: u64 = 10_000;
pub const TIEMPO_DESCARGA_MS: u64 = 15 * 60_000;
pub const MAX_JSON: usize = 2_000_000;
pub const MAX_SUMAS: usize = 100_000;
pub const MAX_INSTALADOR: usize = 600_000_000;
pub const MAX_SALTOS: usize = 5;
pub const CLIENTE: &str = "SPD-actualizador";

/// Respuesta de la persona al aviso de versión nueva.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Decision {
    Instalar,
    Luego,
    Ignorar,
}

/// Lo que el actualizador necesita del mundo.
pub trait DepsActualizador: Sync {
    fn http(&self) -> &dyn ClienteHttp;
    /// Como `process.platform` (`"win32"` en Windows).
    fn plataforma(&self) -> &str;
    fn version_actual(&self) -> &str;
    /// Preferencias guardadas (fichero JSON fuera de la base). Cualquier fallo de lectura = sin preferencias.
    fn leer_prefs(&self) -> Result<Value, String>;
    fn guardar_prefs(&self, p: &PreferenciasActualizacion) -> Result<(), String>;
    /// Diálogo del sistema: «Instalar ahora» / «Más tarde» / «No volver a avisar».
    fn preguntar(&self, version_actual: &str, version_nueva: &str, notas: &str) -> Decision;
    /// Diálogo: hay que cerrar SPD para instalar.
    fn confirmar_cierre(&self, version_nueva: &str) -> bool;
    /// Copia obligatoria «antes de actualizar a vX». `Ok(None)` = no había datos.
    fn copia_antes(&self, version_nueva: &str) -> ResultadoSpd<Option<String>>;
    fn crear_carpeta_temporal(&self) -> Result<PathBuf, String>;
    fn abrir_escritura(&self, ruta: &Path) -> Result<Box<dyn Write>, String>;
    fn borrar_carpeta(&self, ruta: &Path);
    /// Lanza el instalador y cierra el programa.
    fn cerrar_y_lanzar(&self, ruta_instalador: &Path) -> Result<(), String>;
    fn ahora(&self) -> DateTime<Utc> {
        Utc::now()
    }
    fn registrar(&self, _mensaje: &str) {}
}

/// Notas de la versión para un diálogo del sistema: texto plano, recortado (`notasParaDialogo`).
pub fn notas_para_dialogo(notas: &str, max: usize) -> String {
    let t = spd_dominio::js::trim_js(notas);
    if t.is_empty() {
        return "Esta versión no trae notas.".into();
    }
    let u: Vec<u16> = t.encode_utf16().collect();
    if u.len() > max {
        let corto = String::from_utf16_lossy(&u[..max - 1]);
        format!(
            "Novedades:\n{}…",
            corto.trim_end_matches(spd_dominio::js::es_espacio_js)
        )
    } else {
        format!("Novedades:\n{t}")
    }
}

/// Error de red con su código (`ErrorRed` del TS). `None` = error genérico.
struct ErrorRed {
    mensaje: String,
    codigo: &'static str,
}

fn er(mensaje: impl Into<String>, codigo: &'static str) -> ErrorRed {
    ErrorRed {
        mensaje: mensaje.into(),
        codigo,
    }
}

/// Error de cualquier paso: con código, o genérico («No se pudo completar la operación.»).
enum Fallo {
    Red(ErrorRed),
    Generico,
}

impl From<ErrorRed> for Fallo {
    fn from(e: ErrorRed) -> Self {
        Fallo::Red(e)
    }
}

fn a_error(f: Fallo) -> ErrorSpd {
    match f {
        Fallo::Red(e) => ErrorSpd::new(e.mensaje, e.codigo),
        Fallo::Generico => {
            ErrorSpd::new("No se pudo completar la operación.", "ERROR_ACTUALIZACION")
        }
    }
}

fn codigo_de(f: &Fallo) -> &'static str {
    match f {
        Fallo::Red(e) => e.codigo,
        Fallo::Generico => "ERROR_ACTUALIZACION",
    }
}

/// Libera `ocupado` al salir (también si algo entra en pánico).
struct Ocupado<'a>(&'a AtomicBool);
impl Drop for Ocupado<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::SeqCst);
    }
}

/// El actualizador: los métodos del contrato sobre unas dependencias.
pub struct Actualizador<'a> {
    deps: &'a dyn DepsActualizador,
    /// Una comprobación o instalación a la vez (compartido entre llamadas).
    ocupado: &'a AtomicBool,
}

impl<'a> Actualizador<'a> {
    pub fn new(deps: &'a dyn DepsActualizador, ocupado: &'a AtomicBool) -> Self {
        Actualizador { deps, ocupado }
    }

    fn cargar_prefs(&self) -> PreferenciasActualizacion {
        match self.deps.leer_prefs() {
            Ok(v) => normalizar_preferencias(&v),
            Err(_) => PREFERENCIAS_POR_DEFECTO,
        }
    }

    fn guardar(&self, p: &PreferenciasActualizacion) {
        if let Err(e) = self.deps.guardar_prefs(p) {
            self.deps.registrar(&format!("preferencias: {e}"));
        }
    }

    fn dto(&self, p: PreferenciasActualizacion) -> PreferenciasActualizaciones {
        PreferenciasActualizaciones {
            comprobar_al_arrancar: p.comprobar_al_arrancar,
            version_ignorada: p.version_ignorada,
            ultima_comprobacion: p.ultima_comprobacion,
            version_actual: self.deps.version_actual().to_string(),
        }
    }

    /// GET con redirecciones a mano: cada salto tiene que seguir siendo https y de GitHub. El tiempo límite es para
    /// la cadena entera (un solo `AbortSignal.timeout` en el TS).
    fn pedir(
        &self,
        url: &str,
        permitida: &dyn Fn(&str) -> bool,
        aceptar: &str,
        tiempo: Duration,
    ) -> Result<Box<dyn RespuestaHttp>, ErrorRed> {
        let fin = Instant::now() + tiempo;
        let mut actual = url.to_string();
        for _ in 0..=MAX_SALTOS {
            if !permitida(&actual) {
                return Err(er("Dirección no permitida.", "URL_NO_PERMITIDA"));
            }
            let queda = fin.saturating_duration_since(Instant::now());
            let r = if queda.is_zero() {
                Err(ErrorHttp::Tiempo)
            } else {
                self.deps.http().get(
                    &actual,
                    &[("Accept", aceptar), ("User-Agent", CLIENTE)],
                    queda,
                )
            };
            let r = match r {
                Ok(r) => r,
                Err(e) => {
                    let detalle = match e {
                        ErrorHttp::Tiempo => "The operation was aborted due to timeout".to_string(),
                        ErrorHttp::Red(d) => d,
                    };
                    self.deps.registrar(&format!("red: {detalle}"));
                    let cola = if detalle.is_empty() {
                        ".".to_string()
                    } else {
                        format!(
                            " Detalle técnico: {}",
                            spd_dominio::js::cortar_utf16(&detalle, 120)
                        )
                    };
                    return Err(er(
                        format!("No se pudo conectar con el servidor de actualizaciones (¿sin conexión a internet?){cola}"),
                        "SIN_RED",
                    ));
                }
            };
            let st = r.estado();
            if [301, 302, 303, 307, 308].contains(&st) {
                let Some(loc) = r.cabecera("location") else {
                    return Err(er(
                        "Respuesta no válida del servidor de actualizaciones.",
                        "RESPUESTA",
                    ));
                };
                let sig = url::Url::parse(&actual)
                    .and_then(|base| base.join(&loc))
                    .map_err(|_| er("Redirección no válida.", "RESPUESTA"))?
                    .to_string();
                if !es_url_redireccion_permitida(Some(&sig)) {
                    return Err(er(
                        "El servidor intentó redirigir a una dirección no permitida: se cancela.",
                        "URL_NO_PERMITIDA",
                    ));
                }
                actual = sig;
                continue;
            }
            if st == 403 || st == 429 {
                return Err(er(
                    "GitHub limita temporalmente las consultas. Inténtalo de nuevo dentro de un rato.",
                    "LIMITE",
                ));
            }
            if st == 404 {
                return Err(er(
                    "No se encontró el recurso en el servidor de actualizaciones.",
                    "NO_ENCONTRADO",
                ));
            }
            if !(200..300).contains(&st) {
                return Err(er(
                    format!("El servidor de actualizaciones respondió con un error ({st})."),
                    "HTTP",
                ));
            }
            return Ok(r);
        }
        Err(er("Demasiadas redirecciones.", "RESPUESTA"))
    }

    fn leer_texto(r: &mut dyn RespuestaHttp, max: usize) -> Result<String, Fallo> {
        let b = leer_todo(r, max).map_err(|e| match e {
            ErrorLectura::Grande => Fallo::Red(er("Respuesta demasiado grande.", "TAMANO")),
            _ => Fallo::Generico,
        })?;
        // TextDecoder: UTF-8 con reemplazo y sin BOM.
        let t = String::from_utf8_lossy(&b);
        Ok(t.strip_prefix('\u{feff}').unwrap_or(&t).to_string())
    }

    fn json(&self, url: &str) -> Result<Value, Fallo> {
        let permitida = |u: &str| {
            u == URL_API_ULTIMA
                || u == URL_API_LISTA
                || es_url_redireccion_permitida(Some(u))
                    && u.starts_with("https://api.github.com/repos/")
        };
        let mut r = self.pedir(
            url,
            &permitida,
            "application/vnd.github+json",
            Duration::from_millis(TIEMPO_PETICION_MS),
        )?;
        let t = Self::leer_texto(r.as_mut(), MAX_JSON)?;
        serde_json::from_str(&t).map_err(|_| {
            Fallo::Red(er(
                "Respuesta no válida del servidor de actualizaciones.",
                "RESPUESTA",
            ))
        })
    }

    fn texto_sumas(&self, url: &str) -> Result<String, Fallo> {
        let permitida =
            |u: &str| es_url_descarga_permitida(Some(u)) || es_url_redireccion_permitida(Some(u));
        let mut r = self.pedir(
            url,
            &permitida,
            "text/plain",
            Duration::from_millis(TIEMPO_PETICION_MS),
        )?;
        Self::leer_texto(r.as_mut(), MAX_SUMAS)
    }

    /// Descarga el instalador a una carpeta temporal nueva calculando el SHA-256 sobre la marcha.
    fn descargar(&self, url: &str, nombre: &str, esperada: &str) -> Result<PathBuf, Fallo> {
        let carpeta = self
            .deps
            .crear_carpeta_temporal()
            .map_err(|_| Fallo::Generico)?;
        let ruta = carpeta.join(nombre);
        let r = (|| -> Result<(), Fallo> {
            let permitida = |u: &str| {
                es_url_descarga_permitida(Some(u)) || es_url_redireccion_permitida(Some(u))
            };
            let mut r = self.pedir(
                url,
                &permitida,
                "application/octet-stream",
                Duration::from_millis(TIEMPO_DESCARGA_MS),
            )?;
            let mut hash = Sha256::new();
            let mut f = self
                .deps
                .abrir_escritura(&ruta)
                .map_err(|_| Fallo::Generico)?;
            let leido = leer_por_trozos(r.as_mut(), MAX_INSTALADOR, &mut |t| {
                hash.update(t);
                f.write_all(t).map_err(|e| e.to_string())
            });
            let cerrado = f.flush();
            drop(f);
            leido.map_err(|e| match e {
                ErrorLectura::Grande => Fallo::Red(er("Respuesta demasiado grande.", "TAMANO")),
                _ => Fallo::Generico,
            })?;
            cerrado.map_err(|_| Fallo::Generico)?;
            if !coincide_suma(Some(esperada), &hex::encode(hash.finalize())) {
                return Err(Fallo::Red(er(
                    "La descarga no coincide con la suma SHA-256 publicada: se ha descartado y NO se instala.",
                    "SUMA",
                )));
            }
            Ok(())
        })();
        match r {
            Ok(()) => Ok(ruta),
            Err(e) => {
                self.deps.borrar_carpeta(&carpeta);
                Err(e)
            }
        }
    }

    /// `estadoActualizaciones`.
    pub fn estado(&self) -> ResultadoSpd<PreferenciasActualizaciones> {
        Ok(self.dto(self.cargar_prefs()))
    }

    /// `guardarPreferenciasActualizaciones`.
    pub fn guardar_preferencias(
        &self,
        p: &PreferenciasActualizacionesParciales,
    ) -> ResultadoSpd<PreferenciasActualizaciones> {
        let actual = self.cargar_prefs();
        let mut v = serde_json::to_value(&actual).unwrap_or(Value::Null);
        if let Value::Object(o) = &mut v {
            if let Some(c) = p.comprobar_al_arrancar {
                o.insert("comprobarAlArrancar".into(), Value::Bool(c));
            }
            if let Some(vi) = &p.version_ignorada {
                o.insert(
                    "versionIgnorada".into(),
                    vi.clone().map(Value::String).unwrap_or(Value::Null),
                );
            }
        }
        let nuevo = normalizar_preferencias(&v);
        self.guardar(&nuevo);
        Ok(self.dto(nuevo))
    }

    /// `buscarActualizaciones` (`manual`: la ha pedido la persona; si no, es la comprobación al arrancar).
    pub fn buscar(&self, manual: bool) -> ResultadoSpd<ResultadoBusquedaActualizacion> {
        if self
            .ocupado
            .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .is_err()
        {
            return Err(ErrorSpd::new(
                "Ya hay una comprobación o instalación en curso.",
                "OCUPADO",
            ));
        }
        let _guarda = Ocupado(self.ocupado);
        if self.deps.plataforma() != "win32" {
            return Err(ErrorSpd::new(
                "Las actualizaciones automáticas sólo están disponibles en Windows.",
                "PLATAFORMA",
            ));
        }
        self.buscar_dentro(manual).map_err(|f| {
            self.deps
                .registrar(&format!("actualizaciones: {}", codigo_de(&f)));
            a_error(f)
        })
    }

    fn buscar_dentro(&self, manual: bool) -> Result<ResultadoBusquedaActualizacion, Fallo> {
        let ok =
            |estado, version: Option<String>, mensaje: String| ResultadoBusquedaActualizacion {
                estado,
                version_nueva: version,
                mensaje,
            };
        let prefs = self.cargar_prefs();
        let release: Option<ReleasePublicada> = match self.json(URL_API_ULTIMA) {
            Ok(v) => interpretar_release(&v).map_err(|_| Fallo::Generico)?,
            Err(Fallo::Red(e)) if e.codigo == "NO_ENCONTRADO" => None,
            Err(e) => return Err(e),
        };
        self.guardar(&PreferenciasActualizacion {
            ultima_comprobacion: Some(
                self.deps
                    .ahora()
                    .to_rfc3339_opts(SecondsFormat::Millis, true),
            ),
            ..prefs.clone()
        });
        let actual = self.deps.version_actual().to_string();
        let d = decidir_actualizacion(&OpcionesDecision {
            actual: actual.clone(),
            release,
            version_ignorada: prefs.version_ignorada.clone(),
            manual,
        });
        let version = d.version.clone().unwrap_or_default();
        match d.estado {
            EstadoBusqueda::AlDia => {
                return Ok(ok(
                    EstadoBusquedaActualizacion::AlDia,
                    None,
                    format!("Tienes la última versión ({actual})."),
                ))
            }
            EstadoBusqueda::Ignorada => {
                return Ok(ok(
                    EstadoBusquedaActualizacion::Ignorada,
                    d.version,
                    format!("Hay una versión nueva ({version}), pero elegiste no volver a avisar de ella."),
                ))
            }
            EstadoBusqueda::SinInstalador => {
                return Ok(ok(
                    EstadoBusquedaActualizacion::SinInstalador,
                    d.version,
                    format!("La versión {version} está publicada pero aún no tiene instalador verificable (falta el instalador o SHA256SUMS). Inténtalo más tarde."),
                ))
            }
            EstadoBusqueda::Disponible => {}
        }
        let (Some(rel), Some(inst), Some(sumas)) = (&d.release, &d.instalador, &d.sumas) else {
            return Err(Fallo::Generico);
        };

        match self.deps.preguntar(&actual, &version, &rel.notas) {
            Decision::Ignorar => {
                let p = PreferenciasActualizacion {
                    version_ignorada: Some(version.clone()),
                    ..self.cargar_prefs()
                };
                self.guardar(&p);
                return Ok(ok(
                    EstadoBusquedaActualizacion::Cancelada,
                    d.version,
                    format!("No se volverá a avisar de la versión {version}."),
                ));
            }
            Decision::Luego => {
                return Ok(ok(
                    EstadoBusquedaActualizacion::Pospuesta,
                    d.version,
                    "De acuerdo: no se ha instalado nada.".into(),
                ))
            }
            Decision::Instalar => {}
        }

        // La persona ha aceptado. 1) sumas  2) descarga y comprobación  3) confirmar el cierre  4) copia  5) lanzar.
        let mapa = parsear_sumas(&self.texto_sumas(&sumas.url)?);
        let Some(esperada) = suma_de(&mapa, &inst.nombre) else {
            return Err(Fallo::Red(er(
                "La release no publica la suma SHA-256 del instalador: por seguridad no se instala.",
                "SUMA",
            )));
        };
        let ruta = self.descargar(&inst.url, &inst.nombre, &esperada)?;
        let carpeta = ruta.parent().map(Path::to_path_buf).unwrap_or_default();
        if !self.deps.confirmar_cierre(&version) {
            self.deps.borrar_carpeta(&carpeta);
            return Ok(ok(
                EstadoBusquedaActualizacion::Pospuesta,
                d.version,
                "Descarga verificada y descartada: no se ha instalado nada.".into(),
            ));
        }
        if let Err(e) = self.deps.copia_antes(&version) {
            self.deps.borrar_carpeta(&carpeta);
            return Err(Fallo::Red(er(
                format!(
                    "No se instala: no se pudo hacer la copia de seguridad previa ({}).",
                    e.mensaje
                ),
                "COPIA_PREVIA",
            )));
        }
        if let Err(e) = self.deps.cerrar_y_lanzar(&ruta) {
            // Diferencia con el TS (que cerraba igual): si el instalador no arranca, SPD sigue abierto.
            self.deps.registrar(&format!("lanzar: {e}"));
            self.deps.borrar_carpeta(&carpeta);
            return Err(Fallo::Red(er(
                "No se pudo lanzar el instalador: no se ha instalado nada.",
                "LANZAR",
            )));
        }
        Ok(ok(
            EstadoBusquedaActualizacion::Instalando,
            d.version,
            "Instalando… SPD se cerrará.".into(),
        ))
    }

    /// `listarVersiones`.
    pub fn listar_versiones(&self) -> ResultadoSpd<Vec<VersionPublicada>> {
        self.listar_dentro().map_err(a_error)
    }

    fn listar_dentro(&self) -> Result<Vec<VersionPublicada>, Fallo> {
        let lista = self.json(URL_API_LISTA)?;
        let mut releases = Vec::new();
        if let Value::Array(a) = &lista {
            for x in a {
                if let Some(r) = interpretar_release(x).map_err(|_| Fallo::Generico)? {
                    releases.push(r);
                }
            }
        }
        let mut sumas: HashMap<String, MapaSumas> = HashMap::new();
        std::thread::scope(|s| {
            let hilos: Vec<_> = releases
                .iter()
                .take(10)
                .filter_map(|rel| {
                    let a = rel.assets.iter().find(|x| {
                        let n = x.nombre.to_lowercase();
                        n == "sha256sums" || n == "sha256sums.txt"
                    })?;
                    let url = a.url.clone();
                    let etiqueta = rel.etiqueta.clone();
                    Some(s.spawn(move || (etiqueta, self.texto_sumas(&url).ok())))
                })
                .collect();
            for h in hilos {
                // Sin suma (o fallo al leerla): se dice «no disponible».
                if let Ok((etiqueta, Some(t))) = h.join() {
                    sumas.insert(etiqueta, parsear_sumas(&t));
                }
            }
        });
        Ok(listar_versiones_publicadas(
            &releases,
            self.deps.version_actual(),
            &sumas,
        ))
    }

    /// Al arrancar: sólo si la preferencia está activada. Nunca muestra errores.
    pub fn comprobar_al_arrancar(&self) {
        if self.cargar_prefs().comprobar_al_arrancar {
            let _ = self.buscar(false);
        }
    }
}
