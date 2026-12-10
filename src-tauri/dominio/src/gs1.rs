//! Port de `src/dominio/gs1.ts`.
//!
//! Lectura del DataMatrix GS1 de los medicamentos (identificador único, Reglamento Delegado (UE) 2016/161) y
//! normalización del código nacional.
//!
//! FUNCIONES PURAS: sin disco, red ni interfaz. La fecha de referencia para resolver el siglo de la caducidad
//! entra por parámetro (si no llega, se toma la de hoy en UTC, como `new Date()` en el TS).
//!
//! Ante la duda, NO adivina: si la lectura admite dos interpretaciones (pasa cuando el lector se come el
//! separador GS entre lote y serie) devuelve `ambiguo: true` con las candidatas, y la interfaz pide confirmarlo.
//!
//! Las posiciones dentro del código se cuentan en unidades UTF-16, como `String.prototype.slice` en JS.

use std::collections::{BTreeMap, HashSet};

use chrono::{Datelike, NaiveDate};
use serde::{Deserialize, Serialize};

pub const GS: &str = "\u{1d}";
const GS_U16: u16 = 0x1d;

/// Identificadores de aplicación EN EL ORDEN EN QUE LOS RECORRE EL TS.
/// `[...Object.keys(AI_FIJOS), ...Object.keys(AI_VARIABLES)]`: JS pone primero las claves que son enteros
/// canónicos en orden numérico ('11', '17') y después las demás ('01'). El orden decide qué candidata sale primero.
/// (ai, longitud, fijo)
const AI_ORDEN: [(&str, usize, bool); 7] = [
    ("11", 6, true),
    ("17", 6, true),
    ("01", 14, true),
    ("10", 20, false),  // lote
    ("21", 20, false),  // número de serie
    ("712", 20, false), // NHRN España (código nacional), si el fabricante lo incluye
    ("714", 20, false), // NHRN Portugal (por si llega un envase de allí)
];

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LecturaGS1 {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gtin: Option<String>,
    /// 6 dígitos, sin dígito de control.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cn: Option<String>,
    /// AAAA-MM-DD.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub caducidad: Option<String>,
    /// AAAA-MM-DD, AI (11).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fabricacion: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lote: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub serie: Option<String>,
    /// AI (712) tal cual.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub nhrn: Option<String>,
    pub ambiguo: bool,
    /// Si ambiguo, todas las lecturas válidas.
    pub candidatas: Vec<BTreeMap<String, String>>,
    pub avisos: Vec<String>,
    pub errores: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OpcionesGS1 {
    /// Carácter que el lector manda en lugar de GS (algunos en modo teclado).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub separadores: Option<Vec<String>>,
    /// Fecha de hoy (UTC), para el siglo de AAMMDD. None = hoy según el reloj, como el TS.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hoy: Option<NaiveDate>,
}

// ── Utilidades que reproducen la semántica de JS (las usan también los demás módulos de envases) ──────────

/// Espacio en blanco según JS (`\s` y `String.prototype.trim`): WhiteSpace + LineTerminator.
pub(crate) fn es_espacio_js(c: char) -> bool {
    matches!(
        c,
        '\t' | '\n' | '\u{0B}' | '\u{0C}' | '\r' | ' ' | '\u{A0}' | '\u{1680}' | '\u{2000}'
            ..='\u{200A}'
                | '\u{2028}'
                | '\u{2029}'
                | '\u{202F}'
                | '\u{205F}'
                | '\u{3000}'
                | '\u{FEFF}'
    )
}

/// `String.prototype.trim` de JS (no es igual que `str::trim`: JS quita U+FEFF y no U+0085).
pub(crate) fn trim_js(s: &str) -> &str {
    s.trim_matches(es_espacio_js)
}

/// Último día del mes como `new Date(Date.UTC(anio, mes, 0)).getUTCDate()`. Ojo: `Date.UTC` lee los años
/// 0‥99 como 1900‥1999 (rareza de JS que se reproduce tal cual).
pub(crate) fn ultimo_dia_mes_js(anio: i64, mes: u32) -> u32 {
    let a = if (0..=99).contains(&anio) {
        anio + 1900
    } else {
        anio
    };
    let bisiesto = (a.rem_euclid(4) == 0 && a.rem_euclid(100) != 0) || a.rem_euclid(400) == 0;
    match mes {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        _ => {
            if bisiesto {
                29
            } else {
                28
            }
        }
    }
}

/// `String(x)` / `${x}` de un número de JS.
pub(crate) fn numero_js(x: f64) -> String {
    if x.is_nan() {
        return "NaN".to_string();
    }
    if x.is_infinite() {
        return if x > 0.0 { "Infinity" } else { "-Infinity" }.to_string();
    }
    if x == 0.0 {
        return "0".to_string(); // también -0
    }
    let abs = x.abs();
    if !(1e-6..1e21).contains(&abs) {
        let e = format!("{x:e}");
        if let Some((m, exp)) = e.split_once('e') {
            if exp.starts_with('-') {
                return format!("{m}e{exp}");
            }
            return format!("{m}e+{exp}");
        }
        return e;
    }
    format!("{x}")
}

fn solo_digitos_ascii(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit())
}

fn de_u16(v: &[u16]) -> String {
    String::from_utf16_lossy(v)
}

/// Quita el identificador de simbología (]d2 DataMatrix, ]C1 GS1-128, ]Q3 QR).
fn quitar_prefijo(t: &str) -> &str {
    for p in ["]d2", "]C1", "]Q3", "]e0"] {
        if let Some(r) = t.strip_prefix(p) {
            return r;
        }
    }
    t
}

/// Dígito de control GS1 (módulo 10) de una cadena numérica SIN el dígito.
pub fn digito_control_gs1(sin_digito: &str) -> i64 {
    let u: Vec<u16> = sin_digito.encode_utf16().collect();
    let mut suma: i64 = 0;
    for i in 0..u.len() {
        let d = i64::from(u[u.len() - 1 - i]) - 48;
        suma += d * if i % 2 == 0 { 3 } else { 1 };
    }
    (10 - (suma % 10)) % 10
}

pub fn gtin_valido(gtin: &str) -> bool {
    let n = gtin.len();
    if !(solo_digitos_ascii(gtin) && (n == 8 || (12..=14).contains(&n))) {
        return false;
    }
    let ultimo = i64::from(gtin.as_bytes()[n - 1] - b'0');
    digito_control_gs1(&gtin[..n - 1]) == ultimo
}

/// CN de 6 dígitos a partir de un GTIN español: 847000 + CN + control.
/// Admite GTIN-13 y GTIN-14 con cero delante. Devuelve None si no es español.
pub fn cn_desde_gtin(gtin: &str) -> Option<String> {
    // Cualquier carácter no ASCII hace fallar la comprobación de abajo, así que contar bytes da lo mismo que
    // contar unidades UTF-16.
    let g13 = if gtin.len() == 14 && gtin.starts_with('0') {
        &gtin[1..]
    } else {
        gtin
    };
    if !(g13.len() == 13 && solo_digitos_ascii(g13) && g13.starts_with("847000")) {
        return None;
    }
    Some(g13[6..12].to_string())
}

/// Normaliza lo que se teclea o escanea como «código nacional»:
///   «712729.3», «712729-3», «7127293», «C.N. 712729.3», EAN-13 8470007127293.
/// ⚠️ El dígito de control del CN NO se valida: una fórmula sin contrastar rechazaría CN buenos.
///
/// El TS quita primero /c\.?\s*n\.?/i y espacios; como después se quedan sólo los dígitos ASCII, ese paso no
/// cambia el resultado y aquí se omite.
pub fn normalizar_cn(entrada: &str) -> Option<String> {
    let digitos: String = entrada.chars().filter(char::is_ascii_digit).collect();
    match digitos.len() {
        13 | 14 => cn_desde_gtin(&digitos),
        6 | 7 => Some(digitos[..6].to_string()),
        _ => None,
    }
}

/// AAMMDD → AAAA-MM-DD. Día 00 = último día del mes (regla GS1).
pub fn fecha_gs1(aammdd: &str, hoy: Option<NaiveDate>) -> Option<String> {
    if !(aammdd.len() == 6 && solo_digitos_ascii(aammdd)) {
        return None;
    }
    let aa: i64 = aammdd[0..2].parse().ok()?;
    let mm: u32 = aammdd[2..4].parse().ok()?;
    let mut dd: u32 = aammdd[4..6].parse().ok()?;
    if !(1..=12).contains(&mm) {
        return None;
    }
    // Ventana de siglo GS1: de −49 a +50 años respecto al año en curso.
    let hoy = hoy.unwrap_or_else(|| chrono::Utc::now().date_naive());
    let actual = i64::from(hoy.year());
    let siglo = actual.div_euclid(100) * 100;
    let mut anio = siglo + aa;
    let dif = anio - actual;
    if dif > 50 {
        anio -= 100;
    } else if dif < -49 {
        anio += 100;
    }
    let ultimo = ultimo_dia_mes_js(anio, mm);
    if dd == 0 {
        dd = ultimo;
    }
    if dd > ultimo {
        return None;
    }
    Some(format!("{anio}-{mm:02}-{dd:02}"))
}

type Particion = BTreeMap<String, String>;

/// Recorre la cadena y devuelve TODAS las formas de partirla en AI conocidos.
/// Con GS presentes sale una; sin ellos puede salir más de una.
fn particiones(t: &[u16]) -> Vec<Particion> {
    fn empieza(t: &[u16], ai: &str, pos: usize) -> bool {
        let a: Vec<u16> = ai.encode_utf16().collect();
        t.len() >= pos + a.len() && t[pos..pos + a.len()] == a[..]
    }
    fn con(acc: &Particion, ai: &str, v: String) -> Particion {
        let mut n = acc.clone();
        n.insert(ai.to_string(), v);
        n
    }
    fn recorrer(t: &[u16], pos: usize, acc: &Particion, res: &mut Vec<Particion>) {
        if res.len() > 20 {
            return; // tope defensivo
        }
        if pos == t.len() {
            res.push(acc.clone());
            return;
        }
        if t[pos] == GS_U16 {
            recorrer(t, pos + 1, acc, res);
            return;
        }
        for (ai, largo, fijo) in AI_ORDEN {
            if !empieza(t, ai, pos) || acc.contains_key(ai) {
                continue;
            }
            let ini = pos + ai.len();
            if fijo {
                let fin = (ini + largo).min(t.len());
                let v = &t[ini..fin];
                if v.len() != largo || !v.iter().all(|&c| (48..=57).contains(&c)) {
                    continue;
                }
                recorrer(t, ini + largo, &con(acc, ai, de_u16(v)), res);
            } else {
                let gs = t[ini..].iter().position(|&c| c == GS_U16).map(|p| p + ini);
                if let Some(g) = gs {
                    if g - ini <= largo {
                        // Hay separador: el campo termina ahí, sin discusión.
                        if g > ini {
                            recorrer(t, g + 1, &con(acc, ai, de_u16(&t[ini..g])), res);
                        }
                        continue;
                    }
                }
                // Sin separador: probar todas las longitudes posibles.
                let mut fin = t.len().min(ini + largo);
                while fin > ini {
                    recorrer(t, fin, &con(acc, ai, de_u16(&t[ini..fin])), res);
                    fin -= 1;
                }
            }
        }
    }
    let mut res = Vec::new();
    recorrer(t, 0, &Particion::new(), &mut res);
    // Quitar duplicados exactos
    let mut vistos: HashSet<Particion> = HashSet::new();
    res.into_iter()
        .filter(|r| vistos.insert(r.clone()))
        .collect()
}

pub fn parsear_gs1(entrada: &str, op: &OpcionesGS1) -> LecturaGS1 {
    let hoy = op.hoy.unwrap_or_else(|| chrono::Utc::now().date_naive());
    let mut out = LecturaGS1::default();
    let mut t = quitar_prefijo(entrada.trim_end_matches(['\r', '\n'])).to_string();
    for s in op.separadores.iter().flatten() {
        if !s.is_empty() {
            t = t.replace(s.as_str(), GS);
        }
    }
    if let Some(r) = t.strip_prefix(GS) {
        t = r.to_string(); // FNC1 inicial
    }

    // Las lecturas que exigen a la vez (01) y (17) son las únicas útiles
    let u: Vec<u16> = t.encode_utf16().collect();
    let validas: Vec<Particion> = particiones(&u)
        .into_iter()
        .filter(|p| p.contains_key("01"))
        .filter(|p| {
            gtin_valido(&p["01"])
                && p.get("17")
                    .is_none_or(|f| fecha_gs1(f, Some(hoy)).is_some())
        })
        .collect();
    if validas.is_empty() {
        out.errores.push(
            "No se reconoce un DataMatrix de medicamento (falta un GTIN válido).".to_string(),
        );
        return out;
    }
    if validas.len() > 1 {
        out.ambiguo = true;
        out.candidatas = validas.clone();
        out.avisos.push("El lector no ha enviado el separador entre campos: lote y serie no se pueden distinguir con seguridad. Confirma el lote mirando la caja.".to_string());
    }
    let p = &validas[0];
    out.gtin = Some(p["01"].clone());
    out.cn = cn_desde_gtin(&p["01"]);
    // Como en el TS, el (712) se toma de la PRIMERA candidata, no de lo común a todas.
    if let Some(nhrn) = p.get("712").filter(|v| !v.is_empty()) {
        out.nhrn = Some(nhrn.clone());
        if out.cn.is_none() && (6..=7).contains(&nhrn.len()) && solo_digitos_ascii(nhrn) {
            out.cn = Some(nhrn[..6].to_string());
            out.avisos
                .push("CN tomado del campo (712): compruébalo con la caja.".to_string());
        }
    }
    if out.cn.is_none() {
        out.avisos.push(
            "El GTIN no es español (847000…): el CN no se puede deducir. Introdúcelo a mano."
                .to_string(),
        );
    }
    // Con lectura ambigua sólo se rellena lo que es IGUAL en todas las candidatas: nunca se adivina un lote
    // (regla 1 del proyecto). El lote y la serie quedan vacíos y la interfaz pide confirmarlos mirando la caja.
    let comun = |ai: &str| -> Option<String> {
        let v0 = validas[0].get(ai);
        if validas.iter().all(|c| c.get(ai) == v0) {
            v0.filter(|x| !x.is_empty()).cloned()
        } else {
            None
        }
    };
    let alguna = |ai: &str| {
        validas
            .iter()
            .any(|c| c.get(ai).is_some_and(|x| !x.is_empty()))
    };
    if let Some(cad) = comun("17") {
        out.caducidad = fecha_gs1(&cad, Some(hoy));
    } else if !alguna("17") {
        out.errores
            .push("El código no trae caducidad (17).".to_string());
    }
    if let Some(fab) = comun("11") {
        out.fabricacion = fecha_gs1(&fab, Some(hoy));
        if out.fabricacion.is_none() {
            out.avisos.push(
                "La fecha de fabricación (11) del código no es válida y se ha ignorado."
                    .to_string(),
            );
        }
    }
    if let Some(lote) = comun("10") {
        out.lote = Some(lote);
    } else if !alguna("10") {
        out.errores.push("El código no trae lote (10).".to_string());
    }
    if let Some(serie) = comun("21") {
        out.serie = Some(serie);
    }
    out
}
