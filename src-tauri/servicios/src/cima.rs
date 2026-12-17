//! Cliente de CIMA (AEMPS): port de `src/servicios/cima.ts`, con las mismas reglas.
//!
//! ⚠️ La API real no se ha podido probar desde el entorno de desarrollo: TODO lo recibido se valida y cualquier
//! respuesta rara es `disponible: false` con aviso, nunca un dato (docs/05-aemps-cima.md).
//!
//! Rutas (base `https://cima.aemps.es/cima/rest/`):
//!  - `GET medicamento?cn=NNNNNN` → ficha (`nregistro`, `nombre`, `presentaciones[]`, `docs[]`…). 404/204/200 vacío =
//!    «CIMA no lo conoce».
//!  - `GET docSegmentado/contenido/1?nregistro=…&seccion=3` → sección 3 de la ficha técnica (HTML o JSON).
//!
//! Reglas (CLAUDE.md):
//!  - A CIMA sólo viaja el CN (nunca un dato de paciente).
//!  - El dígito de control del CN NO se valida (con 7 cifras se descarta el último).
//!  - Un 200 sin datos NO es un éxito; el CN sólo se compara con `presentaciones[].cn` y si la ficha trae
//!    presentaciones y ninguna es la pedida, se descarta (sería otro medicamento).
//!  - Lo que viene de CIMA es una PROPUESTA: `ranurado` y `spdAptitud` quedan en null.
//!  - Textos acotados y sin caracteres de control; enlaces sólo https de aemps.es / aemps.gob.es.
//!  - 8 s por petición (lectura del cuerpo incluida); un único reintento sólo ante error de red o 5xx.

use std::sync::LazyLock;
use std::time::Duration;

use regex::{Captures, Regex};
use serde_json::{Map, Value};
use spd_dominio::actualizaciones::UrlHttps;
use spd_dominio::aptitud_spd::{clasificar_medicamento, EntradaMedicamento};
use spd_dominio::descripcion_fisica::{analizar_descripcion, resumen_descripcion};
use spd_dominio::js::{
    colapsar_espacios_js, cortar_utf16, longitud_js, numero_js, trim_end_js, trim_js,
    CLASE_ESPACIO_JS,
};
use unicode_normalization::char::is_combining_mark;
use unicode_normalization::UnicodeNormalization;

use crate::contrato::{DescripcionEstado, MedicamentoDto, RespuestaCima};
use crate::error::{ErrorSpd, ResultadoSpd};
use crate::red::{leer_cuerpo, ClienteHttp, ErrorLectura, ErrorRed, Peticion, TipoErrorRed};

pub const BASE_CIMA: &str = "https://cima.aemps.es/cima/rest/";
pub const TIEMPO_LIMITE_CIMA_MS: u64 = 8000;
/// Máximo del cuerpo. El TS lo medía en caracteres; aquí en bytes (rechaza de más, nunca acepta de más).
const MAX_CUERPO: usize = 2_000_000;
const MAX_SECCION: usize = 6000;

/// Opciones de la consulta (las del TS: el cliente, el tiempo límite y la espera entre intentos).
pub struct OpcionesCima<'a> {
    pub cliente: &'a dyn ClienteHttp,
    pub tiempo: Duration,
    pub esperar: &'a dyn Fn(Duration),
}

impl<'a> OpcionesCima<'a> {
    pub fn new(cliente: &'a dyn ClienteHttp) -> OpcionesCima<'a> {
        OpcionesCima {
            cliente,
            tiempo: Duration::from_millis(TIEMPO_LIMITE_CIMA_MS),
            esperar: &std::thread::sleep,
        }
    }
}

// ───────────────────────── Saneado ─────────────────────────

/// `[\u0000-\u0008\u000b\u000c\u000e-\u001f\u007f-\u009f]`.
fn es_control(c: char) -> bool {
    matches!(c, '\u{0}'..='\u{8}' | '\u{b}' | '\u{c}' | '\u{e}'..='\u{1f}' | '\u{7f}'..='\u{9f}')
}

fn quitar_control(s: &str) -> String {
    s.chars()
        .map(|c| if es_control(c) { ' ' } else { c })
        .collect()
}

/// Texto acotado (en unidades UTF-16, como JS) y sin caracteres de control; `None` si no es texto o queda vacío.
pub fn texto_seguro(v: Option<&Value>, max: usize) -> Option<String> {
    let Some(Value::String(s)) = v else {
        return None;
    };
    texto_seguro_str(s, max)
}

fn texto_seguro_str(s: &str, max: usize) -> Option<String> {
    let colapsado = colapsar_espacios_js(&quitar_control(s));
    let t = trim_js(&colapsado);
    if t.is_empty() {
        return None;
    }
    if longitud_js(t) > max {
        let corto = cortar_utf16(t, max.saturating_sub(1));
        return Some(format!("{}…", trim_end_js(&corto)));
    }
    Some(t.to_string())
}

/// Enlace permitido: https y dominio de la AEMPS. Cualquier otra cosa → `None`.
///
/// Diferencias con el TS (más estrictas): se rechaza un puerto que no sea el de https y el enlace se devuelve sin
/// consulta ni fragmento (`https://host/ruta` normalizada); los de CIMA no los llevan.
pub fn url_aemps(v: Option<&Value>) -> Option<String> {
    let Some(Value::String(s)) = v else {
        return None;
    };
    if longitud_js(s) > 600 {
        return None;
    }
    let u = UrlHttps::parsear(trim_js(s))?;
    let h = u.hostname.as_str();
    let permitido = h == "aemps.es"
        || h.ends_with(".aemps.es")
        || h == "aemps.gob.es"
        || h.ends_with(".aemps.gob.es");
    if !permitido || s.contains('?') || s.contains('#') {
        return None;
    }
    Some(format!("https://{}{}", u.hostname, u.pathname))
}

/// CN a consultar: 6 cifras (si llegan 7 se descarta la última, sin validarla).
pub fn normalizar_cn_cima(cn: Option<&Value>) -> Option<String> {
    let Some(Value::String(s)) = cn else {
        return None;
    };
    let t = trim_js(s);
    let cifras = t.bytes().all(|b| b.is_ascii_digit());
    match (cifras, t.len()) {
        (true, 6) => Some(t.to_string()),
        (true, 7) => Some(t[..6].to_string()),
        _ => None,
    }
}

fn entidad(nombre: &str) -> Option<&'static str> {
    Some(match nombre {
        "amp" => "&",
        "lt" => "<",
        "gt" => ">",
        "quot" => "\"",
        "apos" => "'",
        "nbsp" => "\u{a0}",
        "aacute" => "á",
        "eacute" => "é",
        "iacute" => "í",
        "oacute" => "ó",
        "uacute" => "ú",
        "ntilde" => "ñ",
        "Aacute" => "Á",
        "Eacute" => "É",
        "Iacute" => "Í",
        "Oacute" => "Ó",
        "Uacute" => "Ú",
        "Ntilde" => "Ñ",
        "uuml" => "ü",
        "ordm" => "º",
        "laquo" => "«",
        "raquo" => "»",
        "ldquo" => "“",
        "rdquo" => "”",
        _ => return None,
    })
}

// Las clases de letras van escritas a mano en vez de con `(?i)`: la `i` de JS sin `u` no pliega `ſ` ni `K` (Kelvin),
// y la de la crate regex sí.
static RE_ABRE_BLOQUE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"<([sS][cC][rR][iI][pP][tT]|[sS][tT][yY][lL][eE])(?-u:\b)").unwrap()
});
static RE_SALTO: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(&format!(
        r"(?i)</(p|div|li|tr|h[0-9]){e}*>|<br{e}*/?>",
        e = CLASE_ESPACIO_JS
    ))
    .unwrap()
});
static RE_ETIQUETA: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"<[^>]*>").unwrap());
static RE_ENTIDAD: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"&(#[xX]?[0-9a-fA-F]{1,6}|[a-zA-Z]{2,8});").unwrap());

/// `.replace(/<(script|style)\b[\s\S]*?<\/\1\s*>/gi, ' ')`: la crate regex no tiene referencias hacia atrás, así
/// que se recorre a mano con la misma semántica (de izquierda a derecha, cierre más cercano del MISMO nombre).
fn quitar_bloques(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut desde = 0;
    let mut busca = 0;
    while let Some(c) = RE_ABRE_BLOQUE.captures_at(s, busca) {
        let m = c.get(0).unwrap();
        let nombre = c[1].to_ascii_lowercase();
        match buscar_cierre(s, m.end(), &nombre) {
            Some(fin) => {
                out.push_str(&s[desde..m.start()]);
                out.push(' ');
                desde = fin;
                busca = fin;
            }
            // Sin cierre la expresión no casa aquí: se sigue buscando desde el carácter siguiente.
            None => busca = m.start() + 1,
        }
    }
    out.push_str(&s[desde..]);
    out
}

/// Fin del primer `</nombre\s*>` (sin distinguir mayúsculas) a partir de `desde`.
fn buscar_cierre(s: &str, desde: usize, nombre: &str) -> Option<usize> {
    let mut i = desde;
    while let Some(p) = s[i..].find("</") {
        let ini = i + p;
        let tras = ini + 2;
        if s.get(tras..tras + nombre.len())
            .is_some_and(|t| t.eq_ignore_ascii_case(nombre))
        {
            let resto = &s[tras + nombre.len()..];
            let sin_esp = resto.trim_start_matches(spd_dominio::js::es_espacio_js);
            if sin_esp.starts_with('>') {
                return Some(s.len() - sin_esp.len() + 1);
            }
        }
        i = ini + 2;
    }
    None
}

/// `parseInt(t, base)` de JS para lo que admite la expresión de entidades (sólo dígitos de esa base al principio).
fn parse_int_js(t: &str, base: u32) -> Option<u32> {
    let cifras: String = t.chars().take_while(|c| c.is_digit(base)).collect();
    if cifras.is_empty() {
        return None;
    }
    u32::from_str_radix(&cifras, base).ok()
}

/// HTML de la ficha técnica → texto plano (sin ejecutar nada: sólo se quitan etiquetas).
pub fn html_a_texto(html: &str) -> String {
    let corto = if longitud_js(html) > 300_000 {
        cortar_utf16(html, 300_000)
    } else {
        html.to_string()
    };
    let sin_bloques = quitar_bloques(&corto);
    let saltos = RE_SALTO.replace_all(&sin_bloques, "\n");
    let sin_etiquetas = RE_ETIQUETA.replace_all(&saltos, " ");
    let decod = RE_ENTIDAD.replace_all(&sin_etiquetas, |c: &Captures| {
        let e = &c[1];
        if let Some(num) = e.strip_prefix('#') {
            let n = if num.starts_with(['x', 'X']) {
                parse_int_js(&num[1..], 16)
            } else {
                parse_int_js(num, 10)
            };
            return match n {
                Some(n) if n > 31 && n < 0x10ffff => {
                    // Un sustituto suelto en JS acaba como U+FFFD al pasar a UTF-8.
                    char::from_u32(n).unwrap_or('\u{fffd}').to_string()
                }
                _ => " ".to_string(),
            };
        }
        entidad(e)
            .or_else(|| entidad(&e.to_lowercase()))
            .map(String::from)
            .unwrap_or_else(|| c[0].to_string())
    });
    let sin_control = quitar_control(&decod);
    // `/[ \t]+/g` → ' '
    let mut espacios = String::with_capacity(sin_control.len());
    let mut previo = false;
    for ch in sin_control.chars() {
        let es = ch == ' ' || ch == '\t';
        if es {
            if !previo {
                espacios.push(' ');
            }
        } else {
            espacios.push(ch);
        }
        previo = es;
    }
    // `/\s*\n\s*/g` → '\n': cada tramo de espacios que contiene un salto queda en un salto.
    let mut out = String::with_capacity(espacios.len());
    let mut tramo = String::new();
    let volcar = |tramo: &mut String, out: &mut String| {
        if tramo.contains('\n') {
            out.push('\n');
        } else {
            out.push_str(tramo);
        }
        tramo.clear();
    };
    for ch in espacios.chars() {
        if spd_dominio::js::es_espacio_js(ch) {
            tramo.push(ch);
        } else {
            volcar(&mut tramo, &mut out);
            out.push(ch);
        }
    }
    volcar(&mut tramo, &mut out);
    trim_js(&out).to_string()
}

// ───────────────────────── Red ─────────────────────────

/// Fallo al pedir (el `ErrorRed` del TS con sus cuatro tipos).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Fallo {
    Tiempo,
    Red,
    Http,
    Grande,
}

struct Respuesta {
    estado: u16,
    cuerpo: String,
}

fn pedir_una_vez(url: &str, o: &OpcionesCima) -> Result<Respuesta, Fallo> {
    let p = Peticion {
        url: url.to_string(),
        aceptar: "application/json, text/html;q=0.8".into(),
        cliente: None,
        tiempo: o.tiempo,
    };
    let de_red = |e: ErrorRed| match e.tipo {
        TipoErrorRed::Tiempo => Fallo::Tiempo,
        TipoErrorRed::Red => Fallo::Red,
    };
    let mut r = o.cliente.get(&p).map_err(de_red)?;
    if r.estado >= 500 {
        return Err(Fallo::Http);
    }
    let bytes = leer_cuerpo(&mut r.cuerpo, MAX_CUERPO, None).map_err(|e| match e {
        ErrorLectura::Grande => Fallo::Grande,
        ErrorLectura::Red(e) => de_red(e),
    })?;
    Ok(Respuesta {
        estado: r.estado,
        cuerpo: String::from_utf8_lossy(&bytes).into_owned(),
    })
}

/// Un único reintento, sólo ante error de red o 5xx (nunca tras un tiempo agotado).
fn pedir(url: &str, o: &OpcionesCima) -> Result<Respuesta, Fallo> {
    match pedir_una_vez(url, o) {
        Err(Fallo::Red | Fallo::Http) => {
            (o.esperar)(Duration::from_millis(300));
            pedir_una_vez(url, o)
        }
        r => r,
    }
}

// ───────────────────────── Lectura de la ficha ─────────────────────────

fn nombre_de(v: Option<&Value>) -> Option<String> {
    match v {
        Some(Value::String(_)) => texto_seguro(v, 200),
        Some(Value::Object(o)) => texto_seguro(o.get("nombre"), 200),
        _ => None,
    }
}

fn principios_activos(m: &Map<String, Value>) -> Option<String> {
    if let Some(Value::Array(lista)) = m.get("principiosActivos") {
        let partes: Vec<String> = lista
            .iter()
            .take(20)
            .filter_map(|p| {
                let p = p.as_object()?;
                let n = texto_seguro(p.get("nombre"), 120)?;
                let c = match p.get("cantidad") {
                    Some(Value::Number(x)) => {
                        texto_seguro_str(&numero_js(x.as_f64().unwrap_or(f64::NAN)), 30)
                    }
                    otro => texto_seguro(otro, 30),
                };
                let u = texto_seguro(p.get("unidad"), 20);
                Some(
                    [Some(n), c, u]
                        .into_iter()
                        .flatten()
                        .collect::<Vec<_>>()
                        .join(" "),
                )
            })
            .filter(|x| !x.is_empty())
            .collect();
        if !partes.is_empty() {
            return texto_seguro_str(&partes.join(" + "), 500);
        }
    }
    texto_seguro(m.get("pactivos"), 500)
}

static RE_UNIDADES: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(&format!(
        r"^([0-9]{{1,4}}){e}+\p{{L}}[\p{{L}} ]*$",
        e = CLASE_ESPACIO_JS
    ))
    .unwrap()
});
static RE_NO_UNIDADES: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)(?-u:\b)(blisteres?|blísteres?|envases?|viales?|x)(?-u:\b)").unwrap()
});

/// Unidades del envase si el nombre de la presentación lo dice sin ambigüedad («…, 30 comprimidos»).
pub fn unidades_de_presentacion(nombre: Option<&str>) -> Option<f64> {
    let nombre = nombre?;
    if nombre.is_empty() {
        return None;
    }
    let cola = trim_js(nombre.rsplit(',').next().unwrap_or(""));
    let c = RE_UNIDADES.captures(cola)?;
    if RE_NO_UNIDADES.is_match(cola) {
        return None;
    }
    let n: f64 = c[1].parse().ok()?;
    (n > 0.0).then_some(n)
}

struct FichaLeida {
    medicamento: MedicamentoDto,
    nregistro: Option<String>,
    avisos: Vec<String>,
    forma: Option<String>,
    pa: Option<String>,
}

fn sin_marcas_minusculas(s: &str) -> String {
    s.nfd()
        .filter(|c| !is_combining_mark(*c))
        .collect::<String>()
        .to_lowercase()
}

fn leer_ficha(cn: &str, bruto: &Value) -> Result<FichaLeida, String> {
    let Some(b) = bruto.as_object() else {
        return Err("CIMA devolvió una respuesta que no es una ficha de medicamento.".into());
    };
    let Some(nombre) = texto_seguro(b.get("nombre"), 300) else {
        return Err("CIMA devolvió una ficha sin nombre de medicamento: no se usa.".into());
    };

    let mut avisos: Vec<String> = Vec::new();
    let mut presentacion_nombre: Option<String> = None;
    if let Some(Value::Array(lista)) = b.get("presentaciones") {
        let pres: Vec<&Map<String, Value>> = lista.iter().filter_map(Value::as_object).collect();
        let propia = pres.iter().find(
            |p| matches!(p.get("cn"), Some(Value::String(s)) if cortar_utf16(trim_js(s), 6) == cn),
        );
        if !pres.is_empty() && propia.is_none() {
            return Err("La ficha que devuelve CIMA no incluye ese código nacional: no se usa (podría ser otro medicamento).".into());
        }
        if let Some(p) = propia {
            presentacion_nombre = texto_seguro(p.get("nombre"), 300);
            if p.get("comerc") == Some(&Value::Bool(false)) {
                avisos.push("Esta presentación figura como NO comercializada en CIMA.".into());
            }
        }
    } else {
        avisos.push(
            "No se pudo comprobar que la presentación coincide con el CN pedido: revisar.".into(),
        );
    }

    let nregistro = match b.get("nregistro") {
        Some(Value::String(s)) => {
            let t = trim_js(s);
            let ok = (3..=12).contains(&t.len()) && t.bytes().all(|c| c.is_ascii_alphanumeric());
            ok.then(|| t.to_string())
        }
        Some(Value::Number(n)) => n
            .as_f64()
            .filter(|x| x.is_finite() && x.fract() == 0.0 && *x > 0.0)
            .map(numero_js),
        _ => None,
    };

    let forma = nombre_de(b.get("formaFarmaceutica"));
    let pa = principios_activos(b);
    let cpresc = texto_seguro(b.get("cpresc"), 400);
    let norm = sin_marcas_minusculas(cpresc.as_deref().unwrap_or(""));
    let estupefaciente = norm.contains("estupefaciente");
    let psicotropo = norm.contains("psicotropo");
    if cpresc.is_none() {
        avisos.push("CIMA no indica las condiciones de prescripción: comprobar a mano si es estupefaciente o psicótropo.".into());
    }

    let es = |k: &str, v: bool| b.get(k) == Some(&Value::Bool(v));
    if es("comerc", false) && !avisos.iter().any(|a| a.contains("NO comercializada")) {
        avisos.push("Medicamento NO comercializado según CIMA.".into());
    }
    if es("psum", true) {
        avisos.push("CIMA indica un problema de suministro.".into());
    }
    if es("triangulo", true) {
        avisos.push("Medicamento con triángulo negro (seguimiento adicional).".into());
    }
    if es("conduc", true) {
        avisos.push("Puede afectar a la capacidad de conducir.".into());
    }

    let (mut url_ficha, mut url_prospecto) = (None, None);
    if let Some(Value::Array(docs)) = b.get("docs") {
        for d in docs.iter().take(20) {
            let Some(d) = d.as_object() else { continue };
            let u = url_aemps(d.get("urlHtml")).or_else(|| url_aemps(d.get("url")));
            let tipo = d.get("tipo").and_then(Value::as_f64);
            if tipo == Some(1.0) && url_ficha.is_none() {
                url_ficha = u.clone();
            }
            if tipo == Some(2.0) && url_prospecto.is_none() {
                url_prospecto = u;
            }
        }
    }

    let medicamento = MedicamentoDto {
        cn: cn.to_string(),
        nombre,
        nregistro: nregistro.clone(),
        principios_activos: pa.clone(),
        laboratorio: texto_seguro(b.get("labtitular"), 200)
            .or_else(|| texto_seguro(b.get("labcomercializador"), 200)),
        forma_farmaceutica: forma.clone(),
        unidades_envase: unidades_de_presentacion(presentacion_nombre.as_deref()),
        receta: b.get("receta").and_then(Value::as_bool),
        estupefaciente,
        psicotropo,
        descripcion_fisica: None,
        color: None,
        forma: None,
        marcas_grabado: None,
        // «divisible en dosis iguales»: sólo lo marca el farmacéutico.
        ranurado: None,
        descripcion_estado: DescripcionEstado::SinDatos,
        // La propuesta de aptitud va aparte; no se aplica sola.
        spd_aptitud: None,
        spd_motivo: None,
        url_ficha_tecnica: url_ficha,
        url_prospecto,
        creado_manual: false,
    };
    Ok(FichaLeida {
        medicamento,
        nregistro,
        avisos,
        forma,
        pa,
    })
}

/// Texto de la sección 3 a partir de la respuesta (HTML o JSON). `None` si no hay texto utilizable.
pub fn texto_seccion3(cuerpo: &str) -> Option<String> {
    let t = trim_js(cuerpo);
    if t.is_empty() {
        return None;
    }
    let mut html = t.to_string();
    if t.starts_with('[') || t.starts_with('{') {
        let j: Value = serde_json::from_str(t).ok()?;
        let lista: Vec<Value> = match j {
            Value::Array(a) => a.into_iter().take(10).collect(),
            otro => vec![otro],
        };
        html = lista
            .iter()
            .map(|x| match x.get("contenido") {
                Some(Value::String(s)) if x.is_object() => s.as_str(),
                _ => "",
            })
            .collect::<Vec<_>>()
            .join("\n");
    }
    let plano = html_a_texto(&html);
    let largo = longitud_js(&plano);
    if largo < 15 {
        return None;
    }
    Some(if largo > MAX_SECCION {
        cortar_utf16(&plano, MAX_SECCION)
    } else {
        plano
    })
}

/// `encodeURIComponent` (sólo hace falta para el número de registro, que es alfanumérico o un número de JS).
fn codificar_componente(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"-_.!~*'()".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

fn no_disponible(aviso: impl Into<String>) -> RespuestaCima {
    RespuestaCima {
        disponible: false,
        medicamento: None,
        descripcion: None,
        aptitud: None,
        aviso: Some(aviso.into()),
    }
}

// ───────────────────────── Consulta ─────────────────────────

/// `consultarCima(cn)`. Sólo falla (`CN_NO_VALIDO`) si el CN no tiene forma de CN; todo lo demás es
/// `disponible: false` con su aviso.
pub fn consultar_cima(cn: Option<&Value>, o: &OpcionesCima) -> ResultadoSpd<RespuestaCima> {
    let Some(cn) = normalizar_cn_cima(cn) else {
        return Err(ErrorSpd::new(
            "El código nacional debe tener 6 cifras (o 7 con el dígito de control).",
            "CN_NO_VALIDO",
        ));
    };

    let respuesta = match pedir(&format!("{BASE_CIMA}medicamento?cn={cn}"), o) {
        Ok(r) => r,
        Err(f) => return Ok(no_disponible(match f {
            Fallo::Tiempo => {
                "CIMA no respondió a tiempo. Se puede dar de alta el medicamento a mano."
            }
            Fallo::Grande => "CIMA devolvió una respuesta anómala (demasiado grande): no se usa.",
            _ => {
                "No hay conexión con CIMA ahora mismo. Se puede dar de alta el medicamento a mano."
            }
        })),
    };

    if respuesta.estado == 404
        || respuesta.estado == 204
        || (respuesta.estado == 200 && trim_js(&respuesta.cuerpo).is_empty())
    {
        return Ok(no_disponible(
            "CIMA no tiene ningún medicamento con ese código nacional (o no devolvió datos).",
        ));
    }
    if respuesta.estado != 200 {
        return Ok(no_disponible(format!(
            "CIMA respondió con el estado {}: no se usa.",
            respuesta.estado
        )));
    }

    let Ok(bruto) = serde_json::from_str::<Value>(&respuesta.cuerpo) else {
        return Ok(no_disponible(
            "CIMA devolvió algo que no es JSON (¿una página de error?): no se usa.",
        ));
    };

    let FichaLeida {
        mut medicamento,
        nregistro,
        mut avisos,
        forma,
        pa,
    } = match leer_ficha(&cn, &bruto) {
        Ok(f) => f,
        Err(e) => return Ok(no_disponible(e)),
    };

    // Sección 3 de la ficha técnica → propuesta de descripción física (opcional).
    let mut descripcion = None;
    if let Some(nr) = &nregistro {
        let url = format!(
            "{BASE_CIMA}docSegmentado/contenido/1?nregistro={}&seccion=3",
            codificar_componente(nr)
        );
        match pedir(&url, o) {
            Ok(r3) => {
                let texto = if r3.estado == 200 {
                    texto_seccion3(&r3.cuerpo)
                } else {
                    None
                };
                if let Some(texto) = texto {
                    let d = analizar_descripcion(Some(&texto));
                    let resumen = resumen_descripcion(Some(&d));
                    let hay_datos = !resumen.is_empty()
                        || !d.colores.is_empty()
                        || d.forma.is_some()
                        || !d.marcas.is_empty();
                    if hay_datos {
                        medicamento.descripcion_fisica = (!resumen.is_empty()).then_some(resumen);
                        medicamento.color = if d.colores.is_empty() {
                            None
                        } else {
                            texto_seguro_str(&d.colores.join(" y "), 80)
                        };
                        medicamento.forma = d.forma.as_deref().and_then(|f| texto_seguro_str(f, 120));
                        medicamento.marcas_grabado = if d.marcas.is_empty() {
                            None
                        } else {
                            texto_seguro_str(&d.marcas.join("; "), 120)
                        };
                        medicamento.descripcion_estado = DescripcionEstado::Propuesta;
                    }
                    descripcion = Some(d);
                } else {
                    avisos.push("No se pudo leer la sección 3 de la ficha técnica: la descripción física hay que escribirla a mano.".into());
                }
            }
            Err(_) => avisos.push("No se pudo descargar la sección 3 de la ficha técnica: la descripción física hay que escribirla a mano.".into()),
        }
    } else {
        avisos.push("CIMA no dio número de registro: no se pudo pedir la ficha técnica.".into());
    }

    let aptitud = clasificar_medicamento(Some(&EntradaMedicamento {
        nombre: Some(medicamento.nombre.clone()),
        forma_farmaceutica: forma,
        principio_activo: pa,
    }));
    Ok(RespuestaCima {
        disponible: true,
        medicamento: Some(medicamento),
        descripcion,
        aptitud: Some(aptitud),
        aviso: (!avisos.is_empty()).then(|| avisos.join(" · ")),
    })
}
