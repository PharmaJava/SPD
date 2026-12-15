//! Ayudas comunes de los servicios clínicos base (port de `src/servicios/clinica/comun.ts`): sesión, fechas, texto y
//! validaciones pequeñas. Sin acceso a disco ni red (sólo el `Contexto`).

use chrono::{DateTime, Datelike, Duration, NaiveDate, SecondsFormat, Utc, Weekday};
use rusqlite::{Params, Row};
use spd_dominio::aptitud_spd::{es_espacio_js, longitud_js, trim_js};
use spd_dominio::caducidad_spd::{puede_validar, Rol};

use crate::bd::Bd;
use crate::contexto::Contexto;
use crate::contrato::{RolUsuario, UsuarioPublico};
use crate::error::{ErrorSpd, ResultadoSpd, COD_BLOQUEADO, COD_ERROR_INTERNO};

pub const COD_SIN_SESION: &str = "SIN_SESION";
pub const COD_VALIDACION: &str = "VALIDACION";
pub const COD_NO_ENCONTRADO: &str = "NO_ENCONTRADO";
pub const COD_SIN_PERMISO: &str = "SIN_PERMISO";
pub const COD_DUPLICADO: &str = "DUPLICADO";

/// `exigirSesion`: sin sesión → «Inicia sesión» (SIN_SESION).
pub fn exigir_sesion(ctx: &dyn Contexto) -> ResultadoSpd<UsuarioPublico> {
    ctx.sesion()
        .ok_or_else(|| ErrorSpd::new("Inicia sesión", COD_SIN_SESION))
}

/// `bd`: base abierta; si el programa está bloqueado lo dice en español.
pub fn bd(ctx: &dyn Contexto) -> ResultadoSpd<&Bd> {
    ctx.bd().map_err(|e| {
        if e.codigo == COD_BLOQUEADO || e.mensaje.to_lowercase().contains("bloqueado") {
            ErrorSpd::new(
                "El programa está bloqueado: introduce la contraseña.",
                COD_BLOQUEADO,
            )
        } else {
            e
        }
    })
}

/// ¿Puede este usuario confirmar descripciones físicas / fijar aptitudes? (farmacéutico o titular)
pub fn puede_confirmar(u: &UsuarioPublico) -> bool {
    puede_validar(match u.rol {
        RolUsuario::Titular => Rol::Titular,
        RolUsuario::Farmaceutico => Rol::Farmaceutico,
        RolUsuario::Tecnico => Rol::Tecnico,
        RolUsuario::Administrativo => Rol::Administrativo,
    })
}

pub fn invalido(mensaje: impl Into<String>) -> ErrorSpd {
    ErrorSpd::new(mensaje, COD_VALIDACION)
}

pub fn no_encontrado(mensaje: impl Into<String>) -> ErrorSpd {
    ErrorSpd::new(mensaje, COD_NO_ENCONTRADO)
}

/// Error inesperado con el texto que lanzaría el TS (`proteger` lo devuelve como ERROR_INTERNO).
pub fn interno(mensaje: impl Into<String>) -> ErrorSpd {
    ErrorSpd::new(mensaje, COD_ERROR_INTERNO)
}

// ───────────────────────────── Fechas ─────────────────────────────

/// Último domingo del mes (para el horario de verano de la UE).
fn ultimo_domingo(anio: i32, mes: u32) -> NaiveDate {
    let siguiente = if mes == 12 {
        NaiveDate::from_ymd_opt(anio + 1, 1, 1)
    } else {
        NaiveDate::from_ymd_opt(anio, mes + 1, 1)
    }
    .unwrap_or(NaiveDate::MIN);
    let mut d = siguiente - Duration::days(1);
    while d.weekday() != Weekday::Sun {
        d -= Duration::days(1);
    }
    d
}

/// Día (AAAA-MM-DD) de un instante en hora de Madrid (CET/CEST, regla de la UE: verano desde el último domingo de
/// marzo a las 01:00 UTC hasta el último domingo de octubre a las 01:00 UTC). Sin tablas de zonas horarias.
pub fn dia_madrid(t: DateTime<Utc>) -> String {
    let anio = t.year();
    let inicio = ultimo_domingo(anio, 3).and_hms_opt(1, 0, 0).map(|x| x.and_utc());
    let fin = ultimo_domingo(anio, 10).and_hms_opt(1, 0, 0).map(|x| x.and_utc());
    let verano = matches!((inicio, fin), (Some(i), Some(f)) if t >= i && t < f);
    let local = t + Duration::hours(if verano { 2 } else { 1 });
    local.format("%Y-%m-%d").to_string()
}

/// `hoyISO`: día de hoy según el reloj del programa, en hora de Madrid.
pub fn hoy_iso(ctx: &dyn Contexto) -> String {
    dia_madrid(ctx.ahora())
}

/// `ahoraISO`: momento actual ISO sin milisegundos (`2026-11-02T09:00:00Z`).
pub fn ahora_iso(ctx: &dyn Contexto) -> String {
    iso_segundos(ctx.ahora())
}

/// `toISOString().replace(/\.\d+Z$/, 'Z')`.
pub fn iso_segundos(t: DateTime<Utc>) -> String {
    t.to_rfc3339_opts(SecondsFormat::Secs, true)
}

/// AAAA-MM-DD con dígitos ASCII y fecha real (`esFechaIso`).
pub fn fecha_iso(s: &str) -> Option<NaiveDate> {
    let b = s.as_bytes();
    if b.len() != 10 || b[4] != b'-' || b[7] != b'-' {
        return None;
    }
    if !b
        .iter()
        .enumerate()
        .all(|(i, c)| i == 4 || i == 7 || c.is_ascii_digit())
    {
        return None;
    }
    let anio: i32 = s[0..4].parse().ok()?;
    let mes: u32 = s[5..7].parse().ok()?;
    let dia: u32 = s[8..10].parse().ok()?;
    NaiveDate::from_ymd_opt(anio, mes, dia)
}

pub fn es_fecha_iso(s: &str) -> bool {
    fecha_iso(s).is_some()
}

/// `new Date(fecha + 'T00:00:00Z')` admite también fechas con más cosas detrás; aquí basta con los 10 primeros.
fn leer_dia(fecha: &str) -> Option<NaiveDate> {
    fecha_iso(fecha).or_else(|| fecha.get(..10).and_then(fecha_iso))
}

fn formatear(d: NaiveDate) -> String {
    d.format("%Y-%m-%d").to_string()
}

/// `sumarDias`. Fecha no válida → el `RangeError: Invalid time value` del TS.
pub fn sumar_dias(fecha: &str, dias: i64) -> ResultadoSpd<String> {
    let d = fecha_iso(fecha).ok_or_else(|| interno("Invalid time value"))?;
    Ok(formatear(d + Duration::days(dias)))
}

/// `diasEntre`: días de `desde` a `hasta`; `None` donde el TS daría NaN.
pub fn dias_entre(desde: &str, hasta: &str) -> Option<i64> {
    Some((leer_dia(hasta)? - leer_dia(desde)?).num_days())
}

/// `sumarMeses`: mismo día del mes `meses` después (o el último día si no existe).
pub fn sumar_meses(fecha: &str, meses: i32) -> ResultadoSpd<String> {
    let d = fecha_iso(fecha).ok_or_else(|| interno("Invalid time value"))?;
    let total = d.year() * 12 + d.month0() as i32 + meses;
    let anio = total.div_euclid(12);
    let mes = total.rem_euclid(12) as u32 + 1;
    let primero = NaiveDate::from_ymd_opt(anio, mes, 1).ok_or_else(|| interno("Invalid time value"))?;
    let ultimo = ultimo_dia_mes(primero);
    Ok(formatear(
        NaiveDate::from_ymd_opt(anio, mes, d.day().min(ultimo))
            .ok_or_else(|| interno("Invalid time value"))?,
    ))
}

fn ultimo_dia_mes(primero: NaiveDate) -> u32 {
    let sig = if primero.month() == 12 {
        NaiveDate::from_ymd_opt(primero.year() + 1, 1, 1)
    } else {
        NaiveDate::from_ymd_opt(primero.year(), primero.month() + 1, 1)
    };
    sig.map(|s| (s - Duration::days(1)).day()).unwrap_or(28)
}

/// `formatoFecha`: AAAA-MM-DD → DD/MM/AAAA (para los textos que lee una persona).
pub fn formato_fecha(iso: &str) -> String {
    let b = iso.as_bytes();
    let ok = b.len() >= 10
        && b[4] == b'-'
        && b[7] == b'-'
        && b[..10]
            .iter()
            .enumerate()
            .all(|(i, c)| i == 4 || i == 7 || c.is_ascii_digit());
    if ok {
        format!("{}/{}/{}", &iso[8..10], &iso[5..7], &iso[0..4])
    } else {
        iso.to_string()
    }
}

// ───────────────────────────── Texto ─────────────────────────────

/// `texto`: recortado o `None` si está vacío; demasiado largo → VALIDACION. El tipo ya garantiza que es texto.
pub fn texto(v: Option<&str>, campo: &str, max: usize) -> ResultadoSpd<Option<String>> {
    let Some(v) = v else { return Ok(None) };
    let t = trim_js(v);
    if t.is_empty() {
        return Ok(None);
    }
    if longitud_js(t) > max {
        return Err(invalido(format!(
            "«{campo}» es demasiado largo (máximo {max} caracteres)."
        )));
    }
    Ok(Some(t.to_string()))
}

/// `textoObligatorio`: vacío → «Falta {campo}.».
pub fn texto_obligatorio(v: Option<&str>, campo: &str, max: usize) -> ResultadoSpd<String> {
    texto(v, campo, max)?.ok_or_else(|| invalido(format!("Falta {campo}.")))
}

pub fn bool_db(v: bool) -> i64 {
    i64::from(v)
}

/// `urlHttp`: `^https?://\S+$` (sin distinguir mayúsculas).
pub fn url_http(v: Option<&str>, campo: &str) -> ResultadoSpd<Option<String>> {
    let Some(t) = texto(v, campo, 500)? else {
        return Ok(None);
    };
    let min = t.to_ascii_lowercase();
    let resto = min
        .strip_prefix("https://")
        .or_else(|| min.strip_prefix("http://"));
    match resto {
        Some(r) if !r.is_empty() && !r.chars().any(es_espacio_js) => Ok(Some(t)),
        _ => Err(invalido(format!(
            "«{campo}» debe ser una dirección http(s)."
        ))),
    }
}

/// `String(n)` de JS para los números que aparecen en mensajes.
pub fn num_js(x: f64) -> String {
    if x.is_finite() && x.fract() == 0.0 && x.abs() < 1e21 {
        format!("{}", x as i128)
    } else if x.is_nan() {
        "NaN".to_string()
    } else if x.is_infinite() {
        if x > 0.0 { "Infinity" } else { "-Infinity" }.to_string()
    } else {
        format!("{x}")
    }
}

/// `marcadores`: «?,?,?».
pub fn marcadores(n: usize) -> String {
    vec!["?"; n].join(",")
}

/// `porTrozos`: ejecuta `f` con trozos de 400 ids (límite de variables de SQLite).
pub fn por_trozos<T>(
    ids: &[i64],
    mut f: impl FnMut(&[i64]) -> ResultadoSpd<Vec<T>>,
) -> ResultadoSpd<Vec<T>> {
    let mut out = Vec::new();
    for t in ids.chunks(400) {
        out.extend(f(t)?);
    }
    Ok(out)
}

// ───────────────────────────── Base ─────────────────────────────

/// `db.all`: todas las filas convertidas con `f`.
pub fn todas<T, P: Params>(
    bd: &Bd,
    sql: &str,
    p: P,
    f: impl FnMut(&Row<'_>) -> rusqlite::Result<T>,
) -> ResultadoSpd<Vec<T>> {
    let mut st = bd.prepare(sql)?;
    let filas = st.query_map(p, f)?;
    Ok(filas.collect::<Result<Vec<_>, _>>()?)
}

/// `db.get`: la primera fila, o `None`.
pub fn una<T, P: Params>(
    bd: &Bd,
    sql: &str,
    p: P,
    f: impl FnMut(&Row<'_>) -> rusqlite::Result<T>,
) -> ResultadoSpd<Option<T>> {
    let mut st = bd.prepare(sql)?;
    let mut filas = st.query_map(p, f)?;
    Ok(filas.next().transpose()?)
}

/// `bool(v)` del TS (`v === true || v === 1`) de una columna 0/1.
pub fn col_bool(r: &Row<'_>, col: &str) -> rusqlite::Result<bool> {
    Ok(r.get::<_, Option<f64>>(col)?.is_some_and(|x| x == 1.0))
}

/// `!!v` de una columna numérica.
pub fn col_verdad(r: &Row<'_>, col: &str) -> rusqlite::Result<bool> {
    Ok(r.get::<_, Option<f64>>(col)?.is_some_and(|x| x != 0.0 && !x.is_nan()))
}
