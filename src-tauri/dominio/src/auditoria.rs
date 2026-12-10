//! Port de `src/dominio/auditoria.ts`.
//!
//! Registro de auditoría inmutable con cadena de hash SHA-256.
//!
//! Cada entrada incluye el hash de la anterior: modificar, borrar, reordenar o insertar una entrada rompe la
//! cadena y `verificar_cadena` lo detecta.
//!
//! Sin disco, red ni interfaz: el momento entra por parámetro.
//!
//! Los secretos (p. ej. hash_clave) NO se guardan: se enmascaran como '***' ANTES de calcular el hash, de modo que
//! la auditoría nunca los contiene.
//!
//! Diferencias con el TS (por el sistema de tipos, no por decisión):
//!  - Los valores `unknown` del TS son `serde_json::Value`. Un `Value` no puede contener `undefined`, `NaN`,
//!    `Infinity`, funciones, `BigInt`, `Symbol` ni objetos no planos (`Date`, `Map`): lo que en el TS lanzaba no
//!    puede llegar aquí, así que `serializar_canonico` no falla y devuelve `String`.
//!  - Una `String` de Rust siempre es UTF-8 válido: no hay sustitutos sueltos que escapar.
//!
//! El hash es idéntico byte a byte al del TS: mismo material (array canónico), mismo formato de números que
//! `JSON.stringify` y mismo orden de claves (`Array.prototype.sort`, por unidades UTF-16).

use std::cmp::Ordering;
use std::collections::{BTreeSet, HashMap};

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use sha2::{Digest, Sha256};

/// Hash previo de la primera entrada de la cadena.
pub const HASH_GENESIS: &str = "0000000000000000000000000000000000000000000000000000000000000000";

pub const MASCARA: &str = "***";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EntradaAuditoria {
    /// ISO UTC con milisegundos.
    pub momento: String,
    pub usuario_id: Option<i64>,
    pub accion: String,
    pub entidad: String,
    pub entidad_id: Option<String>,
    pub antes: Value,
    pub despues: Value,
    pub motivo: Option<String>,
    pub hash_previo: String,
    pub hash: String,
}

/// `Omit<EntradaAuditoria, 'hash'>`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EntradaSinHash {
    pub momento: String,
    pub usuario_id: Option<i64>,
    pub accion: String,
    pub entidad: String,
    pub entidad_id: Option<String>,
    pub antes: Value,
    pub despues: Value,
    pub motivo: Option<String>,
    pub hash_previo: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DatosEntrada {
    pub momento: String,
    pub usuario_id: Option<i64>,
    pub accion: String,
    pub entidad: String,
    pub entidad_id: Option<String>,
    pub antes: Value,
    pub despues: Value,
    pub motivo: Option<String>,
    /// Claves que se enmascaran (a cualquier profundidad) antes de hashear.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub campos_ocultos: Option<Vec<String>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MotivoError {
    HashIncorrecto,
    CadenaRota,
    OrdenTemporal,
    Genesis,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PrimerError {
    pub indice: usize,
    pub motivo: MotivoError,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ResultadoCadena {
    pub ok: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub primer_error: Option<PrimerError>,
}

/// `antes`/`despues` = `None` es el `undefined` del TS (el campo no existía / ya no existe).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Diferencia {
    pub campo: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub antes: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub despues: Option<Value>,
}

// ── Utilidades que reproducen JavaScript ─────────────────────────────────

/// Comparación de cadenas como `<` y `Array.prototype.sort()` de JS: por unidades UTF-16, no por puntos de código.
pub(crate) fn cmp_utf16(a: &str, b: &str) -> Ordering {
    a.encode_utf16().cmp(b.encode_utf16())
}

/// `Number.prototype.toString()` / `JSON.stringify(numero)` de JS para un número finito.
pub(crate) fn numero_js(x: f64) -> String {
    if x == 0.0 {
        return "0".to_string(); // también -0
    }
    if x < 0.0 {
        return format!("-{}", numero_js(-x));
    }
    // `{:e}` de Rust da los dígitos MÁS CORTOS que reconstruyen el f64, igual que JS.
    let e = format!("{x:e}");
    let (mant, exp) = e.split_once('e').unwrap_or((e.as_str(), "0"));
    let exp: i32 = exp.parse().unwrap_or(0);
    let digitos: String = mant.chars().filter(|c| c.is_ascii_digit()).collect();
    let k = digitos.len() as i32;
    let n = exp + 1;
    if k <= n && n <= 21 {
        format!("{digitos}{}", "0".repeat((n - k) as usize))
    } else if 0 < n && n <= 21 {
        format!("{}.{}", &digitos[..n as usize], &digitos[n as usize..])
    } else if -6 < n && n <= 0 {
        format!("0.{}{digitos}", "0".repeat((-n) as usize))
    } else {
        let signo = if n - 1 < 0 { '-' } else { '+' };
        let exp_abs = (n - 1).abs();
        if k == 1 {
            format!("{digitos}e{signo}{exp_abs}")
        } else {
            format!("{}.{}e{signo}{exp_abs}", &digitos[..1], &digitos[1..])
        }
    }
}

/// `JSON.stringify(cadena)` de JS.
pub(crate) fn cadena_json(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\u{08}' => out.push_str("\\b"),
            '\u{0C}' => out.push_str("\\f"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

fn numero_de(n: &serde_json::Number) -> f64 {
    // En JS todo número es un f64: un entero grande se redondea igual que al hacer JSON.parse.
    n.as_f64().unwrap_or(0.0)
}

const RE_MOMENTO_LONGITUD: usize = 24; // AAAA-MM-DDThh:mm:ss.mmmZ

fn dias_del_mes(anio: i64, mes: u32) -> u32 {
    match mes {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        _ => {
            if (anio % 4 == 0 && anio % 100 != 0) || anio % 400 == 0 {
                29
            } else {
                28
            }
        }
    }
}

/// Formato ISO con milisegundos Y fecha real (rechaza «2026-13-01» y «2026-02-31»).
/// Equivale a `/^\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}\.\d{3}Z$/` + ida y vuelta por `Date`.
fn momento_valido(m: &str) -> bool {
    let b = m.as_bytes();
    if b.len() != RE_MOMENTO_LONGITUD {
        return false;
    }
    let digitos = [0, 1, 2, 3, 5, 6, 8, 9, 11, 12, 14, 15, 17, 18, 20, 21, 22];
    if !digitos.iter().all(|&i| b[i].is_ascii_digit()) {
        return false;
    }
    if b[4] != b'-'
        || b[7] != b'-'
        || b[10] != b'T'
        || b[13] != b':'
        || b[16] != b':'
        || b[19] != b'.'
        || b[23] != b'Z'
    {
        return false;
    }
    let num = |a: usize, z: usize| m[a..z].parse::<u32>().unwrap_or(u32::MAX);
    let anio = num(0, 4) as i64;
    let mes = num(5, 7);
    let dia = num(8, 10);
    let hora = num(11, 13);
    let min = num(14, 16);
    let seg = num(17, 19);
    // Lo que `new Date(m).toISOString() === m` acepta: fecha real y hora 00:00:00 … 23:59:59
    // (un «24:00» Date lo pasa al día siguiente y la ida y vuelta ya no coincide).
    (1..=12).contains(&mes)
        && dia >= 1
        && dia <= dias_del_mes(anio, mes)
        && hora <= 23
        && min <= 59
        && seg <= 59
}

fn es_hex64(s: &str) -> bool {
    s.len() == 64
        && s.bytes()
            .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c))
}

/// JSON determinista: claves ordenadas recursivamente (como `Array.prototype.sort`), sin espacios.
/// Distingue null de ausente (la clave ausente no aparece).
pub fn serializar_canonico(valor: &Value) -> String {
    match valor {
        Value::Null => "null".to_string(),
        Value::Bool(b) => if *b { "true" } else { "false" }.to_string(),
        Value::Number(n) => numero_js(numero_de(n)),
        Value::String(s) => cadena_json(s),
        Value::Array(a) => {
            let partes: Vec<String> = a.iter().map(serializar_canonico).collect();
            format!("[{}]", partes.join(","))
        }
        Value::Object(o) => {
            let mut claves: Vec<&String> = o.keys().collect();
            claves.sort_by(|a, b| cmp_utf16(a, b));
            let partes: Vec<String> = claves
                .iter()
                .map(|k| format!("{}:{}", cadena_json(k), serializar_canonico(&o[k.as_str()])))
                .collect();
            format!("{{{}}}", partes.join(","))
        }
    }
}

/// Cadena exacta que se hashea: el array COMPLETO de campos, sin separadores propios.
fn material(e: &EntradaSinHash) -> String {
    let arr = Value::Array(vec![
        Value::String(e.momento.clone()),
        e.usuario_id.map_or(Value::Null, Value::from),
        Value::String(e.accion.clone()),
        Value::String(e.entidad.clone()),
        e.entidad_id.clone().map_or(Value::Null, Value::String),
        e.antes.clone(),
        e.despues.clone(),
        e.motivo.clone().map_or(Value::Null, Value::String),
        Value::String(e.hash_previo.clone()),
    ]);
    serializar_canonico(&arr)
}

pub fn sha256_hex(texto: &str) -> String {
    let resumen = Sha256::digest(texto.as_bytes());
    resumen.iter().map(|b| format!("{b:02x}")).collect()
}

pub fn calcular_hash(entrada: &EntradaSinHash) -> String {
    sha256_hex(&material(entrada))
}

/// Sustituye por '***' el valor de las claves indicadas, a cualquier profundidad. No muta.
pub fn enmascarar(valor: &Value, campos_ocultos: &[String]) -> Value {
    if campos_ocultos.is_empty() {
        return valor.clone();
    }
    fn rec(v: &Value, ocultos: &[String]) -> Value {
        match v {
            Value::Array(a) => Value::Array(a.iter().map(|x| rec(x, ocultos)).collect()),
            Value::Object(o) => {
                let mut out = Map::new();
                for (k, x) in o {
                    let nuevo = if ocultos.iter().any(|c| c == k) {
                        Value::String(MASCARA.to_string())
                    } else {
                        rec(x, ocultos)
                    };
                    out.insert(k.clone(), nuevo);
                }
                Value::Object(out)
            }
            otro => otro.clone(),
        }
    }
    rec(valor, campos_ocultos)
}

pub fn crear_entrada(datos: &DatosEntrada, hash_previo: &str) -> Result<EntradaAuditoria, String> {
    if !momento_valido(&datos.momento) {
        return Err(format!(
            "Momento inválido «{}»: se espera ISO UTC con milisegundos (AAAA-MM-DDThh:mm:ss.mmmZ)",
            datos.momento
        ));
    }
    if !es_hex64(hash_previo) {
        return Err(
            "hashPrevio debe ser un SHA-256 en hexadecimal minúscula (64 caracteres)".to_string(),
        );
    }
    let ocultos: &[String] = datos.campos_ocultos.as_deref().unwrap_or(&[]);
    let sin_hash = EntradaSinHash {
        momento: datos.momento.clone(),
        usuario_id: datos.usuario_id,
        accion: datos.accion.clone(),
        entidad: datos.entidad.clone(),
        entidad_id: datos.entidad_id.clone(),
        antes: enmascarar(&datos.antes, ocultos),
        despues: enmascarar(&datos.despues, ocultos),
        motivo: datos.motivo.clone(),
        hash_previo: hash_previo.to_string(),
    };
    let hash = calcular_hash(&sin_hash);
    Ok(EntradaAuditoria {
        momento: sin_hash.momento,
        usuario_id: sin_hash.usuario_id,
        accion: sin_hash.accion,
        entidad: sin_hash.entidad,
        entidad_id: sin_hash.entidad_id,
        antes: sin_hash.antes,
        despues: sin_hash.despues,
        motivo: sin_hash.motivo,
        hash_previo: sin_hash.hash_previo,
        hash,
    })
}

fn sin_hash(e: &EntradaAuditoria) -> EntradaSinHash {
    EntradaSinHash {
        momento: e.momento.clone(),
        usuario_id: e.usuario_id,
        accion: e.accion.clone(),
        entidad: e.entidad.clone(),
        entidad_id: e.entidad_id.clone(),
        antes: e.antes.clone(),
        despues: e.despues.clone(),
        motivo: e.motivo.clone(),
        hash_previo: e.hash_previo.clone(),
    }
}

pub fn verificar_cadena(entradas: &[EntradaAuditoria]) -> ResultadoCadena {
    let error = |indice: usize, motivo: MotivoError| ResultadoCadena {
        ok: false,
        primer_error: Some(PrimerError { indice, motivo }),
    };
    for (i, e) in entradas.iter().enumerate() {
        if i == 0 {
            if e.hash_previo != HASH_GENESIS {
                return error(i, MotivoError::Genesis);
            }
        } else if e.hash_previo != entradas[i - 1].hash {
            return error(i, MotivoError::CadenaRota);
        }
        // En el TS, un valor no serializable lanzaba aquí y daba hash_incorrecto; un `Value` siempre se serializa.
        if calcular_hash(&sin_hash(e)) != e.hash {
            return error(i, MotivoError::HashIncorrecto);
        }
        if i > 0 && cmp_utf16(&e.momento, &entradas[i - 1].momento) == Ordering::Less {
            return error(i, MotivoError::OrdenTemporal);
        }
    }
    ResultadoCadena {
        ok: true,
        primer_error: None,
    }
}

fn escapar_clave(k: &str) -> String {
    let mut out = String::with_capacity(k.len());
    for c in k.chars() {
        if c == '\\' || c == '.' {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

fn unir(ruta: &str, parte: &str) -> String {
    if ruta.is_empty() {
        parte.to_string()
    } else {
        format!("{ruta}.{parte}")
    }
}

fn aplanar(v: &Value, ruta: &str, salida: &mut HashMap<String, Value>) {
    match v {
        Value::Array(a) if !a.is_empty() => {
            for (i, x) in a.iter().enumerate() {
                aplanar(x, &unir(ruta, &i.to_string()), salida);
            }
        }
        // Se escapan «\» y «.» de la clave: sin ello {a:{b:1}} y {'a.b':1} comparten ruta y un cambio se pierde.
        Value::Object(o) if !o.is_empty() => {
            for (k, x) in o {
                aplanar(x, &unir(ruta, &escapar_clave(k)), salida);
            }
        }
        Value::Array(_) | Value::Object(_) if ruta.is_empty() => {} // raíz vacía: no hay campos
        hoja => {
            salida.insert(ruta.to_string(), hoja.clone()); // hoja (también [] y {} vacíos anidados)
        }
    }
}

/// Diff plano por ruta («a.b.0.c») entre dos valores. Enmascara antes de comparar, así un secreto cambiado sale
/// como '***' → '***' y no se detecta (ni se filtra). Un lado `null` equivale a «no existía».
pub fn diferencias(antes: &Value, despues: &Value, campos_ocultos: &[String]) -> Vec<Diferencia> {
    let mut a = HashMap::new();
    let mut d = HashMap::new();
    if !antes.is_null() {
        aplanar(&enmascarar(antes, campos_ocultos), "", &mut a);
    }
    if !despues.is_null() {
        aplanar(&enmascarar(despues, campos_ocultos), "", &mut d);
    }
    let unicas: BTreeSet<&String> = a.keys().chain(d.keys()).collect();
    let mut rutas: Vec<&String> = unicas.into_iter().collect();
    rutas.sort_by(|x, y| cmp_utf16(x, y));
    let mut res = Vec::new();
    for campo in rutas {
        let x = a.get(campo);
        let y = d.get(campo);
        if let (Some(x), Some(y)) = (x, y) {
            if serializar_canonico(x) == serializar_canonico(y) {
                continue;
            }
        }
        res.push(Diferencia {
            campo: campo.clone(),
            antes: x.cloned(),
            despues: y.cloned(),
        });
    }
    res
}
