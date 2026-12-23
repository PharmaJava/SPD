//! Cliente de CIMA (AEMPS): port del antiguo `src/servicios/cima.ts`. La petición sale desde Rust, nunca desde la interfaz.
//!
//! ⚠️ No se ha podido probar contra la API real desde el entorno de desarrollo. Todo lo recibido se valida y cualquier
//! respuesta rara se trata como `disponible: false` con aviso, nunca como dato (ver el comentario del TS).
//!
//! Reglas (CLAUDE.md):
//!  - A CIMA sólo viaja el CN (nunca un dato de paciente). Ninguna cabecera más que `Accept`.
//!  - El dígito de control del CN NO se valida (sólo se descarta si hay 7 cifras).
//!  - Un 200 sin datos NO es un éxito. El CN sólo se compara contra `presentaciones[].cn`.
//!  - Lo que viene de CIMA es una PROPUESTA: `ranurado` y `spdAptitud` quedan en null.
//!  - Tiempo límite de 8 s por petición (cuerpo incluido); un único reintento sólo ante error de red o 5xx.
//!  - Redirecciones: el `fetch` del TS lleva `redirect: 'error'`, así que un 301/302/303/307/308 es un ERROR DE RED
//!    (fetch rechaza la promesa): se reintenta una vez y se responde «No hay conexión con CIMA…». Aquí el cliente
//!    no sigue redirecciones y [`pedir_una_vez`] convierte esos cinco estados en ese mismo error. La prueba TS
//!    «otros códigos (403, 429, 301)» espera UNA llamada con 301 sólo porque su doble ignora `redirect`; se sigue
//!    la semántica real de fetch (dos llamadas y aviso de conexión) y la prueba Rust lo dice.
//!  - Las regex con `i` de JS (sin `u`) sólo pliegan mayúsculas sin cruzar ASCII/no ASCII: `ſ` no es `s` ni `K`
//!    (Kelvin) es `k`. La bandera `(?i)` de la crate regex sí los pliega, así que las clases se escriben a mano
//!    (`[sS]`, `[íÍ]`) con [`sin_mayusculas`].
//!  - DUDA para el farmacéutico (copiada tal cual del TS): «…, 30 blister» (singular, sin la «e») NO se reconoce
//!    como envase: la regex del TS es `blisteres?`, que exige «bliste-re». Se toma como 30 unidades. Lo mismo
//!    «30 blíster». Las unidades del envase son una propuesta que confirma el farmacéutico.
//!
//! La lógica (interpretar la respuesta) va separada del transporte: [`consultar_cima`] recibe un `&dyn ClienteHttp`.

use std::sync::OnceLock;
use std::time::Duration;

use regex::Regex;
use serde_json::{Map, Value};
use spd_dominio::aptitud_spd::{clasificar_medicamento, EntradaMedicamento};
use spd_dominio::descripcion_fisica::{
    analizar_descripcion, resumen_descripcion, PropuestaDescripcion,
};
use spd_dominio::js::{
    cortar_utf16 as slice16, es_espacio_js as es_s_js, longitud_js as len16, numero_js, trim_js,
    CLASE_ESPACIO_JS as S_JS,
};
use unicode_normalization::UnicodeNormalization;

use crate::contrato::{DescripcionEstado, MedicamentoDto, NivelAtc, RespuestaCima};
use crate::error::{ErrorSpd, ResultadoSpd};
use crate::http::{leer_todo, ClienteHttp, ErrorHttp, ErrorLectura};
use spd_dominio::alergias_atc::normalizar_codigo_atc;

pub const BASE_CIMA: &str = "https://cima.aemps.es/cima/rest/";
pub const TIEMPO_LIMITE_CIMA_MS: u64 = 8000;
/// Tope del cuerpo en unidades UTF-16 (`cuerpo.length` del TS).
const MAX_CUERPO: usize = 2_000_000;
/// Lo que se lee de la red como mucho: 3 bytes UTF-8 por unidad UTF-16 cubren cualquier texto de `MAX_CUERPO`.
const MAX_BYTES_CUERPO: usize = MAX_CUERPO * 3;
const MAX_SECCION: usize = 6000;
const ACCEPT: &str = "application/json, text/html;q=0.8";
/// Estados de redirección de fetch (los que con `redirect: 'error'` hacen fallar la petición).
const ES_REDIRECCION: [u16; 5] = [301, 302, 303, 307, 308];

/// Opciones (inyectables en pruebas).
pub struct OpcionesCima<'a> {
    pub tiempo: Duration,
    /// Espera entre el intento y el reintento.
    pub esperar: &'a dyn Fn(Duration),
}

impl Default for OpcionesCima<'_> {
    fn default() -> Self {
        OpcionesCima {
            tiempo: Duration::from_millis(TIEMPO_LIMITE_CIMA_MS),
            esperar: &std::thread::sleep,
        }
    }
}

// ───────────────────────── Utilidades de JS ─────────────────────────

fn es_control(c: char) -> bool {
    matches!(c, '\u{00}'..='\u{08}' | '\u{0b}' | '\u{0c}' | '\u{0e}'..='\u{1f}' | '\u{7f}'..='\u{9f}')
}

fn quitar_control(s: &str) -> String {
    s.chars()
        .map(|c| if es_control(c) { ' ' } else { c })
        .collect()
}

fn texto_numero(n: &serde_json::Number) -> String {
    if let Some(i) = n.as_i64() {
        i.to_string()
    } else if let Some(u) = n.as_u64() {
        u.to_string()
    } else {
        numero_js(n.as_f64().unwrap_or(f64::NAN))
    }
}

// ───────────────────────── Saneado ─────────────────────────

/// Texto acotado y sin caracteres de control; `None` si no es texto o queda vacío.
pub fn texto_seguro(v: Option<&Value>, max: usize) -> Option<String> {
    let Some(Value::String(s)) = v else {
        return None;
    };
    texto_seguro_str(s, max)
}

/// [`texto_seguro`] para un `&str`.
pub fn texto_seguro_str(s: &str, max: usize) -> Option<String> {
    let mut t = String::with_capacity(s.len());
    let mut en_espacio = false;
    for c in quitar_control(s).chars() {
        if es_s_js(c) {
            if !en_espacio {
                t.push(' ');
            }
            en_espacio = true;
        } else {
            t.push(c);
            en_espacio = false;
        }
    }
    let t = trim_js(&t);
    if t.is_empty() {
        return None;
    }
    if len16(t) > max {
        let corto = slice16(t, max - 1);
        Some(format!("{}…", corto.trim_end_matches(es_s_js)))
    } else {
        Some(t.to_string())
    }
}

/// Enlace permitido: https y dominio de la AEMPS. Cualquier otra cosa → `None`.
pub fn url_aemps(v: Option<&Value>) -> Option<String> {
    let Some(Value::String(s)) = v else {
        return None;
    };
    if len16(s) > 600 {
        return None;
    }
    let u = url::Url::parse(trim_js(s)).ok()?;
    if u.scheme() != "https" || !u.username().is_empty() || u.password().is_some() {
        return None;
    }
    let h = u.host_str()?.to_lowercase();
    let ok = h == "aemps.es"
        || h.ends_with(".aemps.es")
        || h == "aemps.gob.es"
        || h.ends_with(".aemps.gob.es");
    ok.then(|| u.as_str().to_string())
}

fn seis_cifras(t: &str) -> bool {
    t.len() == 6 && t.bytes().all(|b| b.is_ascii_digit())
}

/// CN a consultar: 6 cifras (si llegan 7 se descarta la última, sin validarla).
pub fn normalizar_cn_cima(cn: &Value) -> Option<String> {
    let Value::String(s) = cn else {
        return None;
    };
    let t = trim_js(s);
    if seis_cifras(t) {
        return Some(t.to_string());
    }
    if t.len() == 7 && t.bytes().all(|b| b.is_ascii_digit()) {
        return Some(t[..6].to_string());
    }
    None
}

fn entidad(nombre: &str) -> Option<&'static str> {
    Some(match nombre {
        "amp" => "&",
        "lt" => "<",
        "gt" => ">",
        "quot" => "\"",
        "apos" => "'",
        "nbsp" => " ",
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

fn re(patron: &'static str, celda: &'static OnceLock<Regex>) -> &'static Regex {
    celda.get_or_init(|| Regex::new(patron).expect("regex"))
}

/// Patrón de regex que casa `palabra` sin distinguir mayúsculas COMO JS con `/i` y sin `/u`: cada letra ASCII pasa a
/// `[xX]` y las vocales acentuadas a `[íÍ]`; nada más se pliega (ni `ſ` con `s` ni `K` de Kelvin con `k`, que sí
/// pliega `(?i)` de la crate regex). Sólo admite letras, dígitos y `|()?` (lo que usan los patrones de aquí).
fn sin_mayusculas(patron: &str) -> String {
    let mut o = String::with_capacity(patron.len() * 4);
    for c in patron.chars() {
        match c {
            'a'..='z' => o.push_str(&format!("[{c}{}]", c.to_ascii_uppercase())),
            'á' => o.push_str("[áÁ]"),
            'é' => o.push_str("[éÉ]"),
            'í' => o.push_str("[íÍ]"),
            'ó' => o.push_str("[óÓ]"),
            'ú' => o.push_str("[úÚ]"),
            '0'..='9' | '|' | '(' | ')' | '?' => o.push(c),
            _ => panic!("sin_mayusculas: carácter no previsto {c:?}"),
        }
    }
    o
}

fn re_dinamica(celda: &'static OnceLock<Regex>, crear: impl FnOnce() -> String) -> &'static Regex {
    celda.get_or_init(|| Regex::new(&crear()).expect("regex"))
}

/// `replace(/<(script|style)\b[\s\S]*?<\/\1\s*>/gi, ' ')` (sin referencias hacia atrás: a mano).
fn quitar_bloques(s: &str) -> String {
    static APERTURA: OnceLock<Regex> = OnceLock::new();
    let apertura = re_dinamica(&APERTURA, || {
        format!("<({})(?-u:\\b)", sin_mayusculas("script|style"))
    });
    let mut salida = String::with_capacity(s.len());
    let mut pos = 0;
    while let Some(m) = apertura.find_at(s, pos) {
        let nombre = &s[m.start() + 1..m.end()];
        match buscar_cierre(s, m.end(), nombre) {
            Some(fin) => {
                salida.push_str(&s[pos..m.start()]);
                salida.push(' ');
                pos = fin;
            }
            None => {
                // Sin cierre: la regex de JS no casa aquí y sigue desde el carácter siguiente.
                let sig = m.start() + 1;
                salida.push_str(&s[pos..sig]);
                pos = sig;
            }
        }
    }
    salida.push_str(&s[pos..]);
    salida
}

/// Primer `</nombre\s*>` desde `desde` (nombre sin distinguir mayúsculas ASCII). Devuelve el final.
fn buscar_cierre(s: &str, desde: usize, nombre: &str) -> Option<usize> {
    let mut i = desde;
    while let Some(off) = s[i..].find("</") {
        let ini = i + off + 2;
        let resto = &s[ini..];
        if resto.len() >= nombre.len()
            && resto.is_char_boundary(nombre.len())
            && resto[..nombre.len()].eq_ignore_ascii_case(nombre)
        {
            let tras = &resto[nombre.len()..];
            let sin_esp = tras.trim_start_matches(es_s_js);
            if sin_esp.starts_with('>') {
                return Some(ini + nombre.len() + (tras.len() - sin_esp.len()) + 1);
            }
        }
        i = ini;
    }
    None
}

/// HTML de la ficha técnica → texto plano (sin ejecutar nada: sólo se quitan etiquetas).
pub fn html_a_texto(html: &str) -> String {
    static SALTOS: OnceLock<Regex> = OnceLock::new();
    static ETIQUETAS: OnceLock<Regex> = OnceLock::new();
    static ENTIDADES: OnceLock<Regex> = OnceLock::new();
    static ESPACIOS: OnceLock<Regex> = OnceLock::new();
    static LINEAS: OnceLock<Regex> = OnceLock::new();
    let corto = if len16(html) > 300_000 {
        slice16(html, 300_000)
    } else {
        html.to_string()
    };
    let sin_bloques = quitar_bloques(&corto);
    let saltos = SALTOS.get_or_init(|| {
        Regex::new(&format!(
            r"</(?:{}|[hH][0-9]){S_JS}*>|<{}{S_JS}*/?>",
            sin_mayusculas("p|div|li|tr"),
            sin_mayusculas("br")
        ))
        .expect("regex")
    });
    let sin_etiquetas = saltos.replace_all(&sin_bloques, "\n");
    let sin_etiquetas = re(r"<[^>]*>", &ETIQUETAS).replace_all(&sin_etiquetas, " ");
    let decod = re(r"&(#[xX]?[0-9a-fA-F]{1,6}|[a-zA-Z]{2,8});", &ENTIDADES).replace_all(
        &sin_etiquetas,
        |c: &regex::Captures| {
            let e = &c[1];
            if let Some(num) = e.strip_prefix('#') {
                let (digitos, base) = match num.strip_prefix(['x', 'X']) {
                    Some(h) => (h, 16),
                    None => (num, 10),
                };
                // parseInt lee el prefijo válido («1a» en base 10 = 1).
                let validos: String = digitos.chars().take_while(|ch| ch.is_digit(base)).collect();
                let n = u32::from_str_radix(&validos, base).ok();
                return match n.filter(|&n| n > 31 && n < 0x10ffff) {
                    Some(n) => char::from_u32(n).unwrap_or('\u{fffd}').to_string(),
                    None => " ".to_string(),
                };
            }
            entidad(e)
                .or_else(|| entidad(&e.to_lowercase()))
                .map(str::to_string)
                .unwrap_or_else(|| c[0].to_string())
        },
    );
    let t = quitar_control(&decod);
    let t = re(r"[ \t]+", &ESPACIOS).replace_all(&t, " ");
    let t = LINEAS
        .get_or_init(|| Regex::new(&format!(r"{S_JS}*\n{S_JS}*")).expect("regex"))
        .replace_all(&t, "\n");
    trim_js(&t).to_string()
}

// ───────────────────────── Red ─────────────────────────

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TipoFallo {
    Tiempo,
    Red,
    Http,
    Grande,
}

struct Respuesta {
    status: u16,
    cuerpo: String,
}

fn pedir_una_vez(
    cliente: &dyn ClienteHttp,
    url: &str,
    tiempo: Duration,
) -> Result<Respuesta, TipoFallo> {
    let mut r = match cliente.get(url, &[("Accept", ACCEPT)], tiempo) {
        Ok(r) => r,
        Err(ErrorHttp::Tiempo) => return Err(TipoFallo::Tiempo),
        Err(ErrorHttp::Red(_)) => return Err(TipoFallo::Red),
    };
    let status = r.estado();
    // `redirect: 'error'`: fetch rechaza una redirección como error de red (se reintenta una vez).
    if ES_REDIRECCION.contains(&status) {
        return Err(TipoFallo::Red);
    }
    if status >= 500 {
        return Err(TipoFallo::Http);
    }
    let bytes = leer_todo(r.as_mut(), MAX_BYTES_CUERPO).map_err(|e| match e {
        ErrorLectura::Tiempo => TipoFallo::Tiempo,
        ErrorLectura::Grande => TipoFallo::Grande,
        ErrorLectura::Red(_) | ErrorLectura::Destino(_) => TipoFallo::Red,
    })?;
    // `text()` de fetch: UTF-8 con reemplazo y sin BOM inicial.
    let cuerpo = String::from_utf8_lossy(&bytes);
    let cuerpo = cuerpo
        .strip_prefix('\u{feff}')
        .unwrap_or(&cuerpo)
        .to_string();
    if len16(&cuerpo) > MAX_CUERPO {
        return Err(TipoFallo::Grande);
    }
    Ok(Respuesta { status, cuerpo })
}

fn pedir(cliente: &dyn ClienteHttp, url: &str, o: &OpcionesCima) -> Result<Respuesta, TipoFallo> {
    match pedir_una_vez(cliente, url, o.tiempo) {
        Err(TipoFallo::Red | TipoFallo::Http) => {
            (o.esperar)(Duration::from_millis(300));
            pedir_una_vez(cliente, url, o.tiempo)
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
                let Value::Object(p) = p else {
                    return None;
                };
                let n = texto_seguro(p.get("nombre"), 120)?;
                let c = match p.get("cantidad") {
                    Some(Value::Number(x)) => texto_seguro_str(&texto_numero(x), 30),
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
            .collect();
        if !partes.is_empty() {
            return texto_seguro_str(&partes.join(" + "), 500);
        }
    }
    texto_seguro(m.get("pactivos"), 500)
}

/// Unidades del envase si el nombre de la presentación lo dice sin ambigüedad («…, 30 comprimidos»).
pub fn unidades_de_presentacion(nombre: Option<&str>) -> Option<f64> {
    static COLA: OnceLock<Regex> = OnceLock::new();
    static ENVASES: OnceLock<Regex> = OnceLock::new();
    let nombre = nombre?;
    let cola = trim_js(nombre.rsplit(',').next().unwrap_or(""));
    let m = COLA
        .get_or_init(|| {
            Regex::new(&format!(r"^([0-9]{{1,4}}){S_JS}+\p{{L}}[\p{{L}} ]*$")).expect("regex")
        })
        .captures(cola)?;
    // `/\b(blisteres?|blísteres?|envases?|viales?|x)\b/i` de JS (ver [`sin_mayusculas`]).
    if re_dinamica(&ENVASES, || {
        format!(
            "(?-u:\\b)({})(?-u:\\b)",
            sin_mayusculas("blisteres?|blísteres?|envases?|viales?|x")
        )
    })
    .is_match(cola)
    {
        return None;
    }
    let n: f64 = m[1].parse().ok()?;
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
        .filter(|c| !unicode_normalization::char::is_combining_mark(*c))
        .collect::<String>()
        .to_lowercase()
}

fn leer_ficha(cn: &str, bruto: &Value) -> Result<FichaLeida, String> {
    let Value::Object(b) = bruto else {
        return Err("CIMA devolvió una respuesta que no es una ficha de medicamento.".into());
    };
    let Some(nombre) = texto_seguro(b.get("nombre"), 300) else {
        return Err("CIMA devolvió una ficha sin nombre de medicamento: no se usa.".into());
    };

    let mut avisos: Vec<String> = Vec::new();
    let mut presentacion_nombre: Option<String> = None;
    if let Some(Value::Array(lista)) = b.get("presentaciones") {
        let pres: Vec<&Map<String, Value>> = lista.iter().filter_map(Value::as_object).collect();
        let propia = pres.iter().find(|p| match p.get("cn") {
            Some(Value::String(s)) => slice16(trim_js(s), 6) == cn,
            _ => false,
        });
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
        Some(Value::Number(n)) => {
            let x = n.as_f64().unwrap_or(0.0);
            (x.is_finite() && x.fract() == 0.0 && x > 0.0).then(|| texto_numero(n))
        }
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
    if b.get("comerc") == Some(&Value::Bool(false))
        && !avisos.iter().any(|a| a.contains("NO comercializada"))
    {
        avisos.push("Medicamento NO comercializado según CIMA.".into());
    }
    if b.get("psum") == Some(&Value::Bool(true)) {
        avisos.push("CIMA indica un problema de suministro.".into());
    }
    if b.get("triangulo") == Some(&Value::Bool(true)) {
        avisos.push("Medicamento con triángulo negro (seguimiento adicional).".into());
    }
    if b.get("conduc") == Some(&Value::Bool(true)) {
        avisos.push("Puede afectar a la capacidad de conducir.".into());
    }

    let atc = leer_atcs(b.get("atcs"), &mut avisos);

    let (mut url_ficha, mut url_prospecto) = (None, None);
    if let Some(Value::Array(docs)) = b.get("docs") {
        for d in docs.iter().take(20) {
            let Value::Object(d) = d else { continue };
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
        propuesta_tratamiento: None,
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
        // «Divisible en dosis iguales»: sólo lo marca el farmacéutico.
        ranurado: None,
        descripcion_estado: DescripcionEstado::SinDatos,
        // La propuesta va aparte; no se aplica sola.
        spd_aptitud: None,
        spd_motivo: None,
        url_ficha_tecnica: url_ficha,
        url_prospecto,
        creado_manual: false,
        atc: atc.as_ref().map(|(c, _)| c.join(",")),
        atc_niveles: atc.as_ref().map(|(_, n)| n.clone()),
        atc_origen: atc.as_ref().map(|_| "cima".to_string()),
        // Propuesta: la confirma un farmacéutico en la ficha (no cuenta para las alergias hasta entonces).
        atc_estado: if atc.is_some() {
            DescripcionEstado::Propuesta
        } else {
            DescripcionEstado::SinDatos
        },
        atc_confirmado_en: None,
    };
    Ok(FichaLeida {
        medicamento,
        nregistro,
        avisos,
        forma,
        pa,
    })
}

/// Códigos ATC de la ficha de CIMA: `atcs: [{ codigo, nombre, nivel }]`.
///
/// ⚠️ La forma del campo está sacada de la documentación pública de la API REST de CIMA (maestra 7 = códigos ATC; la
/// búsqueda `medicamentos?atc=`) y del modelo de un cliente publicado (`cima-rs` 0.0.7, `AtcCode { codigo, nombre,
/// nivel }` en `Medicamento.atcs`), NO de una respuesta real: desde aquí no se ha podido llegar a cima.aemps.es. Por eso:
///  - todo se valida: un código sin la forma ATC se descarta con aviso; nada raro se toma como dato;
///  - si `atcs` falta o viene vacío se DICE (un 200 sin datos no es un éxito);
///  - lo que sale es una PROPUESTA que confirma el farmacéutico en la ficha.
///
/// Devuelve los códigos MÁS ESPECÍFICOS (los que no son prefijo de otro de la lista) y todos los niveles con nombre.
pub fn leer_atcs(
    v: Option<&Value>,
    avisos: &mut Vec<String>,
) -> Option<(Vec<String>, Vec<NivelAtc>)> {
    let lista = match v {
        Some(Value::Array(l)) if !l.is_empty() => l,
        Some(Value::Array(_)) | None | Some(Value::Null) => {
            avisos.push("CIMA no da el código ATC de este medicamento: si el paciente tiene alergias por grupo, escríbelo a mano.".into());
            return None;
        }
        Some(_) => {
            avisos.push("CIMA devolvió el código ATC en un formato que no se entiende: no se usa. Escríbelo a mano si hace falta.".into());
            return None;
        }
    };
    let mut niveles: Vec<NivelAtc> = Vec::new();
    let mut descartados = 0;
    for x in lista.iter().take(30) {
        let Value::Object(o) = x else {
            descartados += 1;
            continue;
        };
        let codigo = match o.get("codigo") {
            Some(Value::String(c)) => normalizar_codigo_atc(c),
            _ => None,
        };
        let Some(codigo) = codigo else {
            descartados += 1;
            continue;
        };
        if niveles.iter().any(|n| n.codigo == codigo) {
            continue;
        }
        niveles.push(NivelAtc {
            nombre: texto_seguro(o.get("nombre"), 200),
            nivel: o
                .get("nivel")
                .and_then(Value::as_f64)
                .filter(|n| n.is_finite() && (1.0..=5.0).contains(n)),
            codigo,
        });
    }
    if descartados > 0 {
        avisos.push(format!(
            "CIMA devolvió {descartados} código(s) ATC que no tienen la forma de un ATC: no se usan."
        ));
    }
    if niveles.is_empty() {
        avisos.push("CIMA no da un código ATC utilizable: escríbelo a mano si hace falta.".into());
        return None;
    }
    let especificos: Vec<String> = niveles
        .iter()
        .map(|n| n.codigo.clone())
        .filter(|c| {
            !niveles
                .iter()
                .any(|o| o.codigo != *c && o.codigo.starts_with(c.as_str()))
        })
        .collect();
    Some((especificos, niveles))
}

/// Texto de la sección 3 a partir de la respuesta (HTML o JSON). `None` si no hay texto utilizable.
pub fn texto_seccion3(cuerpo: &str) -> Option<String> {
    let t = trim_js(cuerpo);
    if t.is_empty() {
        return None;
    }
    let html = if t.starts_with('[') || t.starts_with('{') {
        let j: Value = serde_json::from_str(t).ok()?;
        let lista = match j {
            Value::Array(a) => a,
            otro => vec![otro],
        };
        lista
            .iter()
            .take(10)
            .map(|x| match x.get("contenido") {
                Some(Value::String(s)) if x.is_object() => s.as_str(),
                _ => "",
            })
            .collect::<Vec<_>>()
            .join("\n")
    } else {
        t.to_string()
    };
    let plano = html_a_texto(&html);
    if len16(&plano) < 15 {
        return None;
    }
    Some(if len16(&plano) > MAX_SECCION {
        slice16(&plano, MAX_SECCION)
    } else {
        plano
    })
}

// ───────────────────────── Consulta ─────────────────────────

fn no_disponible(aviso: impl Into<String>) -> ResultadoSpd<RespuestaCima> {
    Ok(RespuestaCima {
        disponible: false,
        medicamento: None,
        descripcion: None,
        aptitud: None,
        aviso: Some(aviso.into()),
    })
}

/// `encodeURIComponent` (el nº de registro ya es alfanumérico; se codifica igual por si acaso).
fn codificar_componente(s: &str) -> String {
    let mut o = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"-_.!~*'()".contains(&b) {
            o.push(b as char);
        } else {
            o.push_str(&format!("%{b:02X}"));
        }
    }
    o
}

/// Consulta un CN en CIMA. `cliente` = `None` si este equipo no puede hacer peticiones.
pub fn consultar_cima(
    cn: &Value,
    cliente: Option<&dyn ClienteHttp>,
    o: &OpcionesCima,
) -> ResultadoSpd<RespuestaCima> {
    let Some(cn_ok) = normalizar_cn_cima(cn) else {
        return Err(ErrorSpd::new(
            "El código nacional debe tener 6 cifras (o 7 con el dígito de control).",
            "CN_NO_VALIDO",
        ));
    };
    let Some(cliente) = cliente else {
        return no_disponible("Este equipo no puede consultar CIMA.");
    };

    let respuesta = match pedir(cliente, &format!("{BASE_CIMA}medicamento?cn={cn_ok}"), o) {
        Ok(r) => r,
        Err(t) => return no_disponible(match t {
            TipoFallo::Tiempo => {
                "CIMA no respondió a tiempo. Se puede dar de alta el medicamento a mano."
            }
            TipoFallo::Grande => {
                "CIMA devolvió una respuesta anómala (demasiado grande): no se usa."
            }
            _ => {
                "No hay conexión con CIMA ahora mismo. Se puede dar de alta el medicamento a mano."
            }
        }),
    };

    if respuesta.status == 404
        || respuesta.status == 204
        || (respuesta.status == 200 && trim_js(&respuesta.cuerpo).is_empty())
    {
        return no_disponible(
            "CIMA no tiene ningún medicamento con ese código nacional (o no devolvió datos).",
        );
    }
    if respuesta.status != 200 {
        return no_disponible(format!(
            "CIMA respondió con el estado {}: no se usa.",
            respuesta.status
        ));
    }

    let Ok(bruto) = serde_json::from_str::<Value>(&respuesta.cuerpo) else {
        return no_disponible(
            "CIMA devolvió algo que no es JSON (¿una página de error?): no se usa.",
        );
    };

    let leida = match leer_ficha(&cn_ok, &bruto) {
        Ok(f) => f,
        Err(e) => return no_disponible(e),
    };
    let FichaLeida {
        mut medicamento,
        nregistro,
        mut avisos,
        forma,
        pa,
    } = leida;

    // Sección 3 de la ficha técnica → propuesta de descripción física (opcional).
    let mut descripcion: Option<PropuestaDescripcion> = None;
    if let Some(nr) = &nregistro {
        let url = format!(
            "{BASE_CIMA}docSegmentado/contenido/1?nregistro={}&seccion=3",
            codificar_componente(nr)
        );
        match pedir(cliente, &url, o) {
            Ok(r3) => {
                let texto = if r3.status == 200 {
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
