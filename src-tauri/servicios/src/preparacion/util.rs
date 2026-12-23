//! Port del antiguo `src/servicios/preparacion/util.ts`: sesión, fechas en hora de Madrid, ajustes y lectura de filas.
//!
//! Las filas se leen como mapa JSON ([`R`]) igual que el `Record<string, any>` del TS, y se convierten con las
//! reglas de JS (`String(x)`, `Number(x)`, `x ?? null`), para que cada conversión haga lo mismo que en el TS.

use chrono::{DateTime, Datelike, Duration, NaiveDate, TimeZone, Utc};
use rusqlite::types::ValueRef;
use rusqlite::Params;
use serde_json::{Map, Number, Value};
use spd_dominio::caducidad_spd::Rol;
use spd_dominio::js::{numero_js, trim_js};

use crate::bd::Bd;
use crate::contexto::Contexto;
use crate::contrato::{RolUsuario, UsuarioPublico};
use crate::error::{ErrorSpd, ResultadoSpd, COD_BLOQUEADO, COD_ERROR_INTERNO};

/// Fila de la base: se leen columnas por nombre.
pub type R = Map<String, Value>;

const NULO: Value = Value::Null;

/// `r.campo` (ausente = `null`).
pub fn campo<'a>(r: &'a R, k: &str) -> &'a Value {
    r.get(k).unwrap_or(&NULO)
}

/// Lee todas las filas de `sql` como mapas (`db.all`). Un BLOB se lee como `null` (aquí no se usan).
pub fn todas<P: Params>(bd: &Bd, sql: &str, p: P) -> ResultadoSpd<Vec<R>> {
    let mut st = bd.prepare(sql)?;
    let nombres: Vec<String> = st.column_names().map(|s| s.to_string()).collect();
    let mut filas = st.query(p)?;
    let mut out = Vec::new();
    while let Some(f) = filas.next()? {
        let mut m = Map::new();
        for (i, n) in nombres.iter().enumerate() {
            let v = match f.get_ref(i)? {
                ValueRef::Null | ValueRef::Blob(_) => Value::Null,
                ValueRef::Integer(x) => Value::from(x),
                ValueRef::Real(x) => Number::from_f64(x).map_or(Value::Null, Value::Number),
                ValueRef::Text(t) => Value::String(String::from_utf8_lossy(t).into_owned()),
            };
            m.insert(n.clone(), v);
        }
        out.push(m);
    }
    Ok(out)
}

/// La primera fila (`db.get`), o `None`.
pub fn una<P: Params>(bd: &Bd, sql: &str, p: P) -> ResultadoSpd<Option<R>> {
    Ok(todas(bd, sql, p)?.into_iter().next())
}

/// `String(v)` de JS.
pub fn js_texto(v: &Value) -> String {
    match v {
        Value::Null => "null".to_string(),
        Value::Bool(b) => b.to_string(),
        Value::Number(n) => numero_js(n.as_f64().unwrap_or(f64::NAN)),
        Value::String(s) => s.clone(),
        otro => otro.to_string(),
    }
}

/// `String(v ?? '')`.
pub fn js_texto_o_vacio(v: &Value) -> String {
    if v.is_null() {
        String::new()
    } else {
        js_texto(v)
    }
}

/// `Number(v)` de JS.
pub fn js_num(v: &Value) -> f64 {
    match v {
        Value::Null => 0.0,
        Value::Bool(b) => f64::from(u8::from(*b)),
        Value::Number(n) => n.as_f64().unwrap_or(f64::NAN),
        Value::String(s) => numero_de_texto(s),
        _ => f64::NAN,
    }
}

/// `Number(s)` de JS para una cadena (decimal; vacía = 0).
pub fn numero_de_texto(s: &str) -> f64 {
    let t = trim_js(s);
    if t.is_empty() {
        return 0.0;
    }
    match t {
        "Infinity" | "+Infinity" => return f64::INFINITY,
        "-Infinity" => return f64::NEG_INFINITY,
        _ => {}
    }
    let valido = t
        .chars()
        .all(|c| c.is_ascii_digit() || matches!(c, '.' | 'e' | 'E' | '+' | '-'));
    if !valido {
        return f64::NAN;
    }
    t.parse::<f64>().unwrap_or(f64::NAN)
}

/// `v ?? null` de una columna de texto.
pub fn opt_texto(v: &Value) -> Option<String> {
    if v.is_null() {
        None
    } else {
        Some(js_texto(v))
    }
}

/// `v ?? null` de una columna numérica.
pub fn opt_num(v: &Value) -> Option<f64> {
    if v.is_null() {
        None
    } else {
        Some(js_num(v))
    }
}

/// ¿Es «verdadero» en JS?
pub fn veraz(v: &Value) -> bool {
    match v {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64().is_some_and(|x| x != 0.0 && !x.is_nan()),
        Value::String(s) => !s.is_empty(),
        _ => true,
    }
}

/// ¿`typeof v === 'string' && v.trim() !== ''`?
pub fn texto_no_vacio(v: &Value) -> Option<&str> {
    match v {
        Value::String(s) if !trim_js(s).is_empty() => Some(s.as_str()),
        _ => None,
    }
}

pub fn exigir_sesion(ctx: &dyn Contexto) -> ResultadoSpd<UsuarioPublico> {
    ctx.sesion()
        .ok_or_else(|| ErrorSpd::new("Inicia sesión.", "SIN_SESION"))
}

/// `bd(ctx)`: un programa bloqueado da el mensaje para el usuario.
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

pub fn invalido(m: impl Into<String>) -> ErrorSpd {
    ErrorSpd::new(m, "VALIDACION")
}

pub fn no_encontrado(m: impl Into<String>) -> ErrorSpd {
    ErrorSpd::new(m, "NO_ENCONTRADO")
}

/// Error de una regla del dominio que en el TS lanzaba (`proteger` lo daba como ERROR_INTERNO).
pub fn interno(m: impl Into<String>) -> ErrorSpd {
    ErrorSpd::new(m, COD_ERROR_INTERNO)
}

/// Último domingo de `mes` de `anio`, a la 01:00 UTC (cambio de hora de la UE).
fn cambio_hora(anio: i32, mes: u32) -> DateTime<Utc> {
    let ultimo = NaiveDate::from_ymd_opt(anio, mes, 31).expect("marzo y octubre tienen 31 días");
    let atras = ultimo.weekday().num_days_from_sunday();
    let domingo = ultimo - Duration::days(i64::from(atras));
    Utc.from_utc_datetime(&domingo.and_hms_opt(1, 0, 0).expect("hora válida"))
}

/// Desfase de Madrid (horas) en ese instante: +2 en horario de verano (último domingo de marzo, 01:00 UTC, al
/// último domingo de octubre, 01:00 UTC), +1 el resto. Es la regla de la UE desde 1996.
pub fn desfase_madrid(t: DateTime<Utc>) -> i64 {
    let a = t.year();
    if t >= cambio_hora(a, 3) && t < cambio_hora(a, 10) {
        2
    } else {
        1
    }
}

/// AAAA-MM-DD en hora de Madrid de un instante.
pub fn fecha_local(t: DateTime<Utc>) -> String {
    let local = t + Duration::hours(desfase_madrid(t));
    local.format("%Y-%m-%d").to_string()
}

/// `fechaLocal(cadena ISO)`: una cadena que no es una fecha da el error de `Intl` («Invalid time value»).
pub fn fecha_local_de_texto(s: &str) -> ResultadoSpd<String> {
    let t = DateTime::parse_from_rfc3339(s)
        .map(|d| d.with_timezone(&Utc))
        .or_else(|_| {
            NaiveDate::parse_from_str(s, "%Y-%m-%d")
                .map(|d| Utc.from_utc_datetime(&d.and_hms_opt(0, 0, 0).expect("hora válida")))
        })
        .map_err(|_| interno("Invalid time value"))?;
    Ok(fecha_local(t))
}

pub fn hoy_iso(ctx: &dyn Contexto) -> String {
    fecha_local(ctx.ahora())
}

/// Instante actual ISO sin milisegundos.
pub fn ahora_iso(ctx: &dyn Contexto) -> String {
    ctx.ahora().format("%Y-%m-%dT%H:%M:%SZ").to_string()
}

/// ¿`AAAA-MM-DD` con dígitos ASCII?
pub fn forma_iso(s: &str) -> bool {
    let b = s.as_bytes();
    b.len() == 10
        && b.iter().enumerate().all(|(i, c)| match i {
            4 | 7 => *c == b'-',
            _ => c.is_ascii_digit(),
        })
}

/// Fecha ISO real (`esFechaIso`).
pub fn es_fecha_iso(s: &str) -> bool {
    forma_iso(s) && NaiveDate::parse_from_str(s, "%Y-%m-%d").is_ok()
}

/// Días entre dos fechas ISO (`NaN` si alguna no lo es).
pub fn dias_entre(desde: &str, hasta: &str) -> f64 {
    match (
        NaiveDate::parse_from_str(desde, "%Y-%m-%d"),
        NaiveDate::parse_from_str(hasta, "%Y-%m-%d"),
    ) {
        (Ok(a), Ok(b)) if forma_iso(desde) && forma_iso(hasta) => (b - a).num_days() as f64,
        _ => f64::NAN,
    }
}

/// AAAA-MM-DD → DD/MM/AAAA (sólo mira el principio; si no casa, el texto tal cual).
pub fn formato_fecha(iso: &str) -> String {
    let b = iso.as_bytes();
    if b.len() >= 10 && forma_iso(&iso[..10]) {
        format!("{}/{}/{}", &iso[8..10], &iso[5..7], &iso[0..4])
    } else {
        iso.to_string()
    }
}

/// `formatoFecha(v)` de un valor de la base (`String(iso ?? '')`).
pub fn formato_fecha_v(v: &Value) -> String {
    formato_fecha(&js_texto_o_vacio(v))
}

pub fn a_cuartos(u: f64) -> f64 {
    spd_dominio::js::round_js(u * 4.0)
}

fn como_bool(v: Option<&str>) -> Option<bool> {
    v.map(|s| {
        matches!(
            trim_js(s).to_lowercase().as_str(),
            "1" | "true" | "si" | "sí" | "yes"
        )
    })
}

/// Ajustes que afectan a la preparación.
#[derive(Debug, Clone, PartialEq)]
pub struct AjustesPrep {
    pub dias_validez_spd: f64,
    pub validez_extendida_permitida: bool,
    pub disposicion: spd_dominio::disposicion_blister::OpcionesDisposicionParcial,
    /// La disposición tal como se leía antes de la versión con la migración 7 (sólo claves camelCase).
    pub disposicion_legada: spd_dominio::disposicion_blister::OpcionesDisposicionParcial,
    /// JSON del tipo de tarjeta en uso (`None` si no hay).
    pub tipo_blister: Option<String>,
}

/// Valor de una clave de `ajuste` (`a.get(clave)`): la última fila gana, como en el `Map` del TS.
fn ajuste(filas: &[R], clave: &str) -> Option<String> {
    filas
        .iter()
        .rev()
        .find(|f| js_texto(campo(f, "clave")) == clave)
        .map(|f| js_texto(campo(f, "valor")))
}

/// El tipo de tarjeta guardado en Ajustes (texto JSON), si lo hay.
fn filas_tipo(filas: &[R]) -> Option<String> {
    ajuste(filas, "tipo_blister")
}

/// Ajustes: tabla `ajuste`; si una clave no está, la columna de `farmacia`; si tampoco, el valor por defecto.
pub fn leer_ajustes_prep(bd: &Bd) -> ResultadoSpd<AjustesPrep> {
    let filas = todas(bd, "SELECT clave, valor FROM ajuste", [])?;
    let far = una(
        bd,
        "SELECT dias_validez_spd, validez_extendida_permitida FROM farmacia WHERE id = 1",
        [],
    )?;
    let dias = match ajuste(&filas, "dias_validez_spd") {
        Some(v) => numero_de_texto(&v),
        None => match &far {
            Some(f) if !campo(f, "dias_validez_spd").is_null() => {
                js_num(campo(f, "dias_validez_spd"))
            }
            _ => 14.0,
        },
    };
    let ext =
        como_bool(ajuste(&filas, "validez_extendida_permitida").as_deref()).unwrap_or_else(|| {
            far.as_ref()
                .is_some_and(|f| js_num(campo(f, "validez_extendida_permitida")) == 1.0)
        });
    // Ajustes → Disposición del blíster guarda las claves en snake_case («inicio_dia», «rotar_180»…). Antes aquí sólo
    // se leían en camelCase y la disposición elegida no llegaba a la preparación (siempre la de por defecto): ahora
    // manda la que guarda Ajustes. La lectura antigua se conserva como `disposicion_legada`: es la que se usó DE
    // VERDAD en las preparaciones creadas antes de guardar la disposición en cada preparación (migración 7), y con
    // ella se reconstruye su mapa (el cartón ya se llenó así).
    let disp = disposicion_de(&|k: &str| {
        let vieja = CLAVES_DISPOSICION
            .iter()
            .find(|(n, _)| *n == k)
            .map_or(k, |(_, v)| *v);
        ajuste(&filas, k).or_else(|| ajuste(&filas, vieja))
    });
    let legada = disposicion_de(&|k: &str| {
        let vieja = CLAVES_DISPOSICION
            .iter()
            .find(|(n, _)| *n == k)
            .map_or(k, |(_, v)| *v);
        ajuste(&filas, vieja)
    });
    let dias_ok = dias.is_finite() && dias.fract() == 0.0 && dias >= 1.0;
    Ok(AjustesPrep {
        dias_validez_spd: if dias_ok { dias } else { 14.0 },
        validez_extendida_permitida: ext,
        disposicion: disp,
        disposicion_legada: legada,
        tipo_blister: filas_tipo(&filas),
    })
}

/// Claves de la disposición: (la que guarda Ajustes, la que se leía antes).
const CLAVES_DISPOSICION: [(&str, &str); 4] = [
    ("inicio_dia", "inicioDia"),
    ("rotar_180", "rotar180"),
    ("sentido_tomas", "sentidoTomas"),
    ("posicion_inicial", "posicionInicial"),
];

fn disposicion_de(
    leer: &dyn Fn(&str) -> Option<String>,
) -> spd_dominio::disposicion_blister::OpcionesDisposicionParcial {
    use spd_dominio::disposicion_blister::{InicioDia, PosicionInicial, SentidoTomas};
    let mut disp = spd_dominio::disposicion_blister::OpcionesDisposicionParcial::default();
    match leer("inicio_dia").as_deref() {
        Some("convencional") => disp.inicio_dia = Some(InicioDia::Convencional),
        Some("cronologico") => disp.inicio_dia = Some(InicioDia::Cronologico),
        _ => {}
    }
    if let Some(r) = como_bool(leer("rotar_180").as_deref()) {
        disp.rotar180 = Some(r);
    }
    match leer("sentido_tomas").as_deref() {
        Some("izquierda_derecha") => disp.sentido_tomas = Some(SentidoTomas::IzquierdaDerecha),
        Some("derecha_izquierda") => disp.sentido_tomas = Some(SentidoTomas::DerechaIzquierda),
        _ => {}
    }
    match leer("posicion_inicial").as_deref() {
        Some("izquierda") => disp.posicion_inicial = Some(PosicionInicial::Izquierda),
        Some("derecha") => disp.posicion_inicial = Some(PosicionInicial::Derecha),
        _ => {}
    }
    disp
}

/// ¿La farmacia exige los consentimientos firmados para validar? (por defecto SÍ; sólo un negativo explícito lo
/// relaja).
pub fn exigir_consentimientos(bd: &Bd) -> ResultadoSpd<bool> {
    let v = una(
        bd,
        "SELECT valor FROM ajuste WHERE clave = 'exigir_consentimientos'",
        [],
    )?;
    Ok(match v {
        None => true,
        Some(f) => !matches!(
            trim_js(&js_texto(campo(&f, "valor")))
                .to_lowercase()
                .as_str(),
            "0" | "false" | "no"
        ),
    })
}

/// Nombre y apellidos que no estén vacíos, separados por espacios.
pub fn nombre_completo(p: &R) -> String {
    ["nombre", "apellido1", "apellido2"]
        .iter()
        .filter_map(|k| texto_no_vacio(campo(p, k)))
        .collect::<Vec<_>>()
        .join(" ")
}

/// `textoONull`: texto recortado, o `None` si no es texto o queda vacío.
pub fn texto_o_null(v: Option<&str>) -> Option<String> {
    v.map(trim_js).filter(|s| !s.is_empty()).map(str::to_string)
}

/// `textoONull` de un valor de la base.
pub fn texto_o_null_v(v: &Value) -> Option<String> {
    texto_o_null(v.as_str())
}

/// Marcadores «?,?,?».
pub fn marcadores(n: usize) -> String {
    vec!["?"; n].join(",")
}

/// Rol del dominio del usuario.
pub fn rol_de(u: &UsuarioPublico) -> Rol {
    match u.rol {
        RolUsuario::Titular => Rol::Titular,
        RolUsuario::Farmaceutico => Rol::Farmaceutico,
        RolUsuario::Tecnico => Rol::Tecnico,
        RolUsuario::Administrativo => Rol::Administrativo,
    }
}

/// Los 8 primeros caracteres del identificador público, como salen en la etiqueta y en pantalla.
pub fn codigo_corto(id_publico: &str) -> String {
    id_publico
        .replace('-', "")
        .chars()
        .take(8)
        .collect::<String>()
        .to_uppercase()
}

/// UUID v4 aleatorio (`randomUUID`).
pub fn uuid_v4() -> String {
    let mut b = [0u8; 16];
    getrandom::getrandom(&mut b).expect("el sistema no da números aleatorios");
    b[6] = (b[6] & 0x0f) | 0x40;
    b[8] = (b[8] & 0x3f) | 0x80;
    let h = hex::encode(b);
    format!(
        "{}-{}-{}-{}-{}",
        &h[0..8],
        &h[8..12],
        &h[12..16],
        &h[16..20],
        &h[20..32]
    )
}
