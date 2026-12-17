//! Copias de seguridad (port del antiguo `src/servicios/copias.ts`, con el formato de fichero nuevo).
//!
//! Una copia es UN fichero `spd-AAAAMMDD-HHMMSS.datos` (UTC) en la carpeta de copias:
//!
//! ```text
//! "SPDCOPIA" | versión u32 LE (1) | n u32 LE | cabecera JSON (n bytes) | base SQLCipher (spd.db tal cual)
//! cabecera: {"formato":"spd.copia","version":1,"llave":<spd.llave>,"llaveNueva":<spd.llave.nueva | null>}
//! ```
//!
//! La base va cifrada con la clave de datos de cuando se hizo y la cabecera lleva la ENVOLTURA de esa clave (la de
//! `spd.llave`, cifrada con la contraseña de entonces o con el sistema): la copia se abre con la contraseña o la clave de
//! recuperación de entonces aunque después se haya cambiado. Nada va en claro. Junto a ella, `<copia>.json` con la ficha
//! (origen, motivo, versión, esquema), sin datos de pacientes, como en el TS.
//!
//! Rotación: 7 diarias, 4 semanales, 12 mensuales (sólo automáticas); las manuales y las «antes de…» tienen su propia
//! regla. Sólo se tocan (y borran) ficheros con ESE patrón.

use std::collections::{BTreeSet, HashSet};
use std::fs;
use std::io::{Read, Write};
use std::path::{Component, Path, PathBuf};

use chrono::{DateTime, Datelike, Duration, NaiveDate, TimeZone, Timelike, Utc};
use serde_json::Value;

use crate::contexto::iso_js;
use crate::contrato::{EstadoCopias, OrigenCopia};
use crate::error::{ErrorSpd, ResultadoSpd};
use crate::fs_atomico::{ruta_temporal, sincronizar_carpeta};

pub const COPIAS_DIARIAS: usize = 7;
pub const COPIAS_SEMANALES: usize = 4;
pub const COPIAS_MENSUALES: usize = 12;
/// Un nombre con una fecha más allá de esta holgura respecto a «ahora» es un nombre plantado (o un reloj roto): se ignora.
pub const HOLGURA_FUTURO_MS: i64 = 10 * 60 * 1000;
/// Más de 30 días sin copia → aviso (ámbar, descartable). Un único umbral para la barra superior,
/// el panel de hoy y Ajustes. Que no haya carpeta es otra cosa: bloqueo rojo que no se quita.
pub const DIAS_COPIA_ATRASADA: i64 = 30;
pub const MS_ATRASADA: i64 = DIAS_COPIA_ATRASADA * 24 * 3600 * 1000;
/// Copias manuales recientes que se conservan SIEMPRE.
pub const COPIAS_MANUALES: usize = 10;
pub const COPIAS_PREACTUALIZACION: usize = 3;
pub const COPIAS_PRERESTAURACION: usize = 3;
pub const COPIAS_PRECAMBIOACCESO: usize = 3;

/// Magia del fichero de copia.
pub const MAGIA_COPIA: &[u8; 8] = b"SPDCOPIA";
pub const VERSION_COPIA: u32 = 1;
/// Tope de la cabecera JSON (dos envolturas de `spd.llave` caben de sobra).
const CABECERA_MAX_B: usize = 64 * 1024;

/// Ficha que acompaña a cada copia (`<copia>.json`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MetaCopia {
    pub origen: OrigenCopia,
    pub motivo: String,
    pub version_app: String,
    pub esquema: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CopiaInfo {
    pub nombre: String,
    pub fecha: DateTime<Utc>,
    pub meta: Option<MetaCopia>,
}

fn ruta_meta(ruta: &Path) -> PathBuf {
    let mut s = ruta.as_os_str().to_owned();
    s.push(".json");
    PathBuf::from(s)
}

const ORIGENES: [(&str, OrigenCopia); 5] = [
    ("automatica", OrigenCopia::Automatica),
    ("manual", OrigenCopia::Manual),
    ("antes_actualizar", OrigenCopia::AntesActualizar),
    ("antes_restaurar", OrigenCopia::AntesRestaurar),
    ("antes_cambio_acceso", OrigenCopia::AntesCambioAcceso),
];

fn texto_origen(o: OrigenCopia) -> &'static str {
    ORIGENES
        .iter()
        .find(|(_, x)| *x == o)
        .map(|(t, _)| *t)
        .unwrap_or("desconocido")
}

/// `slice(0, n)` en unidades UTF-16.
fn recortar_utf16(s: &str, n: usize) -> String {
    let u: Vec<u16> = s.encode_utf16().take(n).collect();
    String::from_utf16_lossy(&u)
}

fn leer_meta(ruta: &Path) -> Option<MetaCopia> {
    let j: Value = serde_json::from_slice(&fs::read(ruta_meta(ruta)).ok()?).ok()?;
    let o = j.as_object()?;
    let origen = ORIGENES
        .iter()
        .find(|(t, _)| o.get("origen").and_then(Value::as_str) == Some(*t))?
        .1;
    let txt = |k: &str, n: usize| {
        o.get(k)
            .and_then(Value::as_str)
            .map(|s| recortar_utf16(s, n))
            .unwrap_or_default()
    };
    let esquema = o.get("esquema").and_then(|v| {
        let x = v.as_f64()?;
        (x.fract() == 0.0 && x >= 0.0 && x.is_finite()).then_some(x as i64)
    });
    Some(MetaCopia {
        origen,
        motivo: txt("motivo", 200),
        version_app: txt("versionApp", 40),
        esquema,
    })
}

/// `spd-AAAAMMDD-HHMMSS.datos` (UTC).
pub fn nombre_copia(f: DateTime<Utc>) -> String {
    format!(
        "spd-{:04}{:02}{:02}-{:02}{:02}{:02}.datos",
        f.year(),
        f.month(),
        f.day(),
        f.hour(),
        f.minute(),
        f.second()
    )
}

/// Fecha que dice el nombre, o `None` si no es una copia nuestra (o la fecha no existe). Como `Date.UTC` del TS: los
/// minutos y segundos fuera de rango se arrastran, y sólo vale si año, mes, día y hora siguen siendo los escritos.
pub fn fecha_de_nombre(nombre: &str) -> Option<DateTime<Utc>> {
    let r = nombre.strip_prefix("spd-")?.strip_suffix(".datos")?;
    let b = r.as_bytes();
    if b.len() != 15 || b[8] != b'-' {
        return None;
    }
    let dig = |i: usize, n: usize| -> Option<u32> {
        let s = &b[i..i + n];
        s.iter()
            .all(u8::is_ascii_digit)
            .then(|| s.iter().fold(0u32, |acc, c| acc * 10 + u32::from(c - b'0')))
    };
    let (a, mes, d) = (dig(0, 4)?, dig(4, 2)?, dig(6, 2)?);
    let (h, mi, s) = (dig(9, 2)?, dig(11, 2)?, dig(13, 2)?);
    if a < 100 || !(1..=12).contains(&mes) || h > 23 {
        return None;
    }
    let dia = NaiveDate::from_ymd_opt(a as i32, mes, d)?;
    let base = Utc.from_utc_datetime(&dia.and_hms_opt(h, 0, 0)?);
    let f = base + Duration::minutes(mi as i64) + Duration::seconds(s as i64);
    (f.date_naive() == dia && f.hour() == h).then_some(f)
}

/// Copias con el patrón de nombre. Con `ahora`, se IGNORAN las que dicen una fecha futura (más allá de una holgura
/// corta): un fichero plantado con fecha de 2099 sería «la más reciente» para siempre.
pub fn listar_copias(carpeta: &Path, ahora: Option<DateTime<Utc>>) -> Vec<CopiaInfo> {
    let Ok(lectura) = fs::read_dir(carpeta) else {
        return vec![];
    };
    let mut r = Vec::new();
    for ent in lectura.flatten() {
        let Some(nombre) = ent.file_name().to_str().map(str::to_string) else {
            continue;
        };
        let Some(fecha) = fecha_de_nombre(&nombre) else {
            continue;
        };
        if let Some(a) = ahora {
            if fecha.timestamp_millis() > a.timestamp_millis() + HOLGURA_FUTURO_MS {
                continue;
            }
        }
        let meta = leer_meta(&carpeta.join(&nombre));
        r.push(CopiaInfo {
            nombre,
            fecha,
            meta,
        });
    }
    r.sort_by(|a, b| a.fecha.cmp(&b.fecha).then_with(|| a.nombre.cmp(&b.nombre)));
    r
}

/// ¿Empiezan los bytes con la cabecera de una copia de SPD?
pub fn parece_copia_spd(b: &[u8]) -> bool {
    b.len() >= 12
        && &b[..8] == MAGIA_COPIA
        && u32::from_le_bytes([b[8], b[9], b[10], b[11]]) == VERSION_COPIA
}

/// ¿El fichero es normal y empieza con la cabecera de SPD? Lee sólo los primeros bytes.
pub fn tiene_cabecera_spd(ruta: &Path) -> bool {
    let Ok(m) = fs::symlink_metadata(ruta) else {
        return false;
    };
    if !m.is_file() {
        return false;
    }
    let Ok(f) = fs::File::open(ruta) else {
        return false;
    };
    let mut b = Vec::with_capacity(64);
    if f.take(64).read_to_end(&mut b).is_err() {
        return false;
    }
    parece_copia_spd(&b)
}

/// Copias que cuentan: nombre propio, fecha no futura y cabecera de SPD.
pub fn listar_copias_validas(carpeta: &Path, ahora: DateTime<Utc>) -> Vec<CopiaInfo> {
    listar_copias(carpeta, Some(ahora))
        .into_iter()
        .filter(|c| tiene_cabecera_spd(&carpeta.join(&c.nombre)))
        .collect()
}

fn clave_dia(f: &DateTime<Utc>) -> String {
    f.format("%Y-%m-%d").to_string()
}
fn clave_mes(f: &DateTime<Utc>) -> String {
    f.format("%Y-%m").to_string()
}
/// Lunes de la semana (UTC) como AAAA-MM-DD.
fn clave_semana(f: &DateTime<Utc>) -> String {
    let d = f.date_naive();
    let lunes = d - Duration::days(i64::from(d.weekday().num_days_from_monday()));
    lunes.format("%Y-%m-%d").to_string()
}

/// Qué copias se conservan: la más reciente de cada uno de los últimos 7 días con copia, 4 semanas y 12 meses.
pub fn seleccionar_conservar(copias: &[CopiaInfo]) -> HashSet<String> {
    let mut orden: Vec<&CopiaInfo> = copias.iter().collect();
    orden.sort_by(|a, b| b.fecha.cmp(&a.fecha).then_with(|| b.nombre.cmp(&a.nombre)));
    let mut conservar = HashSet::new();
    let mut regla = |clave: fn(&DateTime<Utc>) -> String, cuantas: usize| {
        let mut vistas = BTreeSet::new();
        for c in &orden {
            let k = clave(&c.fecha);
            if vistas.contains(&k) {
                continue;
            }
            if vistas.len() >= cuantas {
                break;
            }
            vistas.insert(k);
            conservar.insert(c.nombre.clone());
        }
    };
    regla(clave_dia, COPIAS_DIARIAS);
    regla(clave_semana, COPIAS_SEMANALES);
    regla(clave_mes, COPIAS_MENSUALES);
    conservar
}

/// Aplica la rotación. Devuelve los nombres borrados. Nunca borra `proteger`.
pub fn rotar_copias(carpeta: &Path, proteger: &[String], ahora: DateTime<Utc>) -> Vec<String> {
    let copias = listar_copias_validas(carpeta, ahora);
    let automaticas: Vec<CopiaInfo> = copias
        .iter()
        .filter(|c| {
            c.meta
                .as_ref()
                .is_none_or(|m| m.origen == OrigenCopia::Automatica)
        })
        .cloned()
        .collect();
    let mut conservar = seleccionar_conservar(&automaticas);
    let mut ultimas = |origen: OrigenCopia, n: usize| {
        let de: Vec<&CopiaInfo> = copias
            .iter()
            .filter(|x| x.meta.as_ref().map(|m| m.origen) == Some(origen))
            .collect();
        for c in &de[de.len().saturating_sub(n)..] {
            conservar.insert(c.nombre.clone());
        }
    };
    ultimas(OrigenCopia::Manual, COPIAS_MANUALES);
    ultimas(OrigenCopia::AntesActualizar, COPIAS_PREACTUALIZACION);
    ultimas(OrigenCopia::AntesRestaurar, COPIAS_PRERESTAURACION);
    ultimas(OrigenCopia::AntesCambioAcceso, COPIAS_PRECAMBIOACCESO);
    let mut borradas = Vec::new();
    for c in &copias {
        if conservar.contains(&c.nombre) || proteger.contains(&c.nombre) {
            continue;
        }
        let ruta = carpeta.join(&c.nombre);
        if fs::remove_file(&ruta).is_ok() {
            let _ = fs::remove_file(ruta_meta(&ruta));
            borradas.push(c.nombre.clone());
        }
    }
    borradas
}

// ───────────────────────────── formato del fichero ─────────────────────────────

/// Lo que lleva una copia: envolturas de la clave de entonces y la base cifrada.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContenidoCopia {
    /// Bytes de `spd.llave` de cuando se hizo (`None` si faltaba: sólo abre la clave de recuperación).
    pub llave: Option<Vec<u8>>,
    /// Bytes de `spd.llave.nueva` si había una rotación a medias.
    pub llave_nueva: Option<Vec<u8>>,
    /// `spd.db` tal cual (SQLCipher).
    pub bd: Vec<u8>,
}

fn json_llave(b: &Option<Vec<u8>>) -> Value {
    b.as_ref()
        .and_then(|b| serde_json::from_slice::<Value>(b).ok())
        .unwrap_or(Value::Null)
}

/// Bytes del fichero de copia.
pub fn componer_copia(c: &ContenidoCopia) -> Vec<u8> {
    let cab = serde_json::json!({
        "formato": "spd.copia", "version": VERSION_COPIA,
        "llave": json_llave(&c.llave), "llaveNueva": json_llave(&c.llave_nueva),
    });
    let cab = serde_json::to_vec(&cab).expect("JSON");
    let mut out = Vec::with_capacity(16 + cab.len() + c.bd.len());
    out.extend_from_slice(MAGIA_COPIA);
    out.extend_from_slice(&VERSION_COPIA.to_le_bytes());
    out.extend_from_slice(&(cab.len() as u32).to_le_bytes());
    out.extend_from_slice(&cab);
    out.extend_from_slice(&c.bd);
    out
}

fn copia_invalida() -> ErrorSpd {
    ErrorSpd::new(
        "Ese fichero no es una copia de SPD (cabecera no válida).",
        "COPIA_INVALIDA",
    )
}

/// Lee el fichero de copia. Forma inválida → `COPIA_INVALIDA`.
pub fn leer_copia(b: &[u8]) -> ResultadoSpd<ContenidoCopia> {
    if !parece_copia_spd(b) || b.len() < 16 {
        return Err(copia_invalida());
    }
    let n = u32::from_le_bytes([b[12], b[13], b[14], b[15]]) as usize;
    if n > CABECERA_MAX_B || b.len() < 16 + n {
        return Err(copia_invalida());
    }
    let cab: Value = serde_json::from_slice(&b[16..16 + n]).map_err(|_| copia_invalida())?;
    if cab.get("formato").and_then(Value::as_str) != Some("spd.copia")
        || cab.get("version").and_then(Value::as_u64) != Some(u64::from(VERSION_COPIA))
    {
        return Err(copia_invalida());
    }
    let llave = |k: &str| match cab.get(k) {
        None | Some(Value::Null) => Ok(None),
        Some(v @ Value::Object(_)) => Ok(Some(serde_json::to_vec(v).expect("JSON"))),
        Some(_) => Err(copia_invalida()),
    };
    let bd = b[16 + n..].to_vec();
    if bd.is_empty() {
        return Err(copia_invalida());
    }
    Ok(ContenidoCopia {
        llave: llave("llave")?,
        llave_nueva: llave("llaveNueva")?,
        bd,
    })
}

/// Escribe la copia en la carpeta (atómico: temporal + fsync + rename, comprobando el tamaño) y rota. Devuelve la ruta.
pub fn crear_copia_fichero(
    contenido: &[u8],
    carpeta: &Path,
    ahora: DateTime<Utc>,
    meta: Option<&MetaCopia>,
    proteger_tambien: &[String],
) -> ResultadoSpd<PathBuf> {
    if carpeta.as_os_str().is_empty() || carpeta.to_string_lossy().trim().is_empty() {
        return Err(ErrorSpd::new(
            "No hay carpeta de copias configurada.",
            "SIN_CARPETA_COPIAS",
        ));
    }
    if let Err(e) = fs::create_dir_all(carpeta) {
        return Err(ErrorSpd::new(
            format!(
                "No se puede usar la carpeta de copias «{}»: {e}",
                carpeta.display()
            ),
            "CARPETA_COPIAS",
        ));
    }
    // Si ya hay una copia de ese segundo, se avanza al siguiente.
    let mut momento = ahora;
    let existentes = listar_copias(carpeta, None);
    for _ in 0..120 {
        if !existentes.iter().any(|c| c.nombre == nombre_copia(momento)) {
            break;
        }
        momento += Duration::seconds(1);
    }
    let nombre = nombre_copia(momento);
    let destino = carpeta.join(&nombre);
    let tmp = ruta_temporal(&destino);
    let escribir = || -> std::io::Result<()> {
        {
            let mut f = fs::OpenOptions::new()
                .write(true)
                .create(true)
                .truncate(true)
                .open(&tmp)?;
            f.write_all(contenido)?;
            f.sync_all()?;
        }
        if fs::metadata(&tmp)?.len() != contenido.len() as u64 {
            return Err(std::io::Error::other(
                "la copia no tiene el mismo tamaño que el original",
            ));
        }
        fs::rename(&tmp, &destino)?;
        sincronizar_carpeta(&destino);
        Ok(())
    };
    if let Err(e) = escribir() {
        let _ = fs::remove_file(&tmp);
        return Err(ErrorSpd::new(
            format!("No se pudo crear la copia: {e}"),
            "COPIA_FALLIDA",
        ));
    }
    if let Some(m) = meta {
        let mut j = serde_json::Map::new();
        j.insert("formato".into(), 1.into());
        j.insert("creada".into(), iso_js(ahora).into());
        j.insert("origen".into(), texto_origen(m.origen).into());
        j.insert("motivo".into(), m.motivo.clone().into());
        j.insert("versionApp".into(), m.version_app.clone().into());
        j.insert(
            "esquema".into(),
            m.esquema.map(Value::from).unwrap_or(Value::Null),
        );
        // Sin ficha la copia sigue valiendo.
        let _ = fs::write(ruta_meta(&destino), serde_json::to_vec(&j).expect("JSON"));
    }
    let mut proteger = vec![nombre];
    proteger.extend(proteger_tambien.iter().cloned());
    rotar_copias(carpeta, &proteger, ahora);
    Ok(destino)
}

pub fn estado_de_copias(carpeta: Option<&str>, ahora: DateTime<Utc>) -> EstadoCopias {
    let Some(c) = carpeta.filter(|c| !c.is_empty()) else {
        return EstadoCopias {
            ultima: None,
            atrasada: true,
            carpeta: None,
            total: 0,
        };
    };
    let copias = listar_copias_validas(Path::new(c), ahora);
    let ult = copias.last().map(|x| x.fecha);
    EstadoCopias {
        ultima: ult.map(iso_js),
        atrasada: ult.is_none_or(|u| ahora.timestamp_millis() - u.timestamp_millis() > MS_ATRASADA),
        carpeta: Some(c.to_string()),
        total: copias.len() as i64,
    }
}

fn no_encontrada(m: &str) -> ErrorSpd {
    ErrorSpd::new(m, "COPIA_NO_ENCONTRADA")
}

/// Ruta de una copia PROPIA a partir de su nombre: patrón exacto (nada de rutas), dentro de la carpeta y fichero normal.
pub fn ruta_de_copia(carpeta: &Path, nombre: &str) -> ResultadoSpd<PathBuf> {
    if fecha_de_nombre(nombre).is_none() {
        return Err(no_encontrada("Esa copia no existe."));
    }
    let rel = Path::new(nombre);
    if rel.components().count() != 1
        || !matches!(rel.components().next(), Some(Component::Normal(_)))
    {
        return Err(no_encontrada("Esa copia no existe."));
    }
    let ruta = carpeta.join(nombre);
    match fs::symlink_metadata(&ruta) {
        Ok(m) if m.is_file() => Ok(ruta),
        _ => Err(no_encontrada(
            "Esa copia no existe o no es un fichero normal.",
        )),
    }
}

/// Lee la copia. Vacía → `COPIA_VACIA`.
pub fn leer_fichero_copia(ruta: &Path) -> ResultadoSpd<Vec<u8>> {
    let b = fs::read(ruta)?;
    if b.is_empty() {
        return Err(ErrorSpd::new(
            "La copia está vacía (0 bytes): no se puede restaurar.",
            "COPIA_VACIA",
        ));
    }
    Ok(b)
}
