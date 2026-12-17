//! Port del antiguo `src/dominio/descripcion-fisica.ts`.
//!
//! Propuesta de descripción física (color, forma, ranura, marcas) de un comprimido o cápsula a partir del texto de
//! la sección 3 de la ficha técnica («Forma farmacéutica», CIMA). FUNCIONES PURAS.
//!
//! Reglas de seguridad:
//!  - Es una PROPUESTA: un farmacéutico la confirma o la corrige.
//!  - `ranuraDivisible` es SIEMPRE 'desconocido': la ranura puede ser sólo para facilitar la deglución.
//!  - Ante la ambigüedad no se simplifica: se conserva el detalle y/o se avisa.
//!  - Nada se inventa: sin información, todo vacío y aviso «sin descripción física».
//!
//! Rendimiento: sin expresiones regulares con retroceso; recorridos lineales.
//!
//! Las posiciones de las comillas se cuentan en unidades UTF-16, como en JavaScript (`MAX_MARCA`).

use std::collections::HashMap;
use std::sync::OnceLock;

use regex::Regex;
use serde::{Deserialize, Serialize};

use crate::aptitud_spd::minusculas_sin_tildes;
use crate::js::{colapsar_espacios_js, es_espacio_js, longitud_js, trim_js};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Ranura {
    Ninguna,
    UnaCara,
    AmbasCaras,
    SinDato,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TipoForma {
    Comprimido,
    Capsula,
    Gragea,
    Otro,
}

impl TipoForma {
    fn como_str(self) -> &'static str {
        match self {
            TipoForma::Comprimido => "comprimido",
            TipoForma::Capsula => "capsula",
            TipoForma::Gragea => "gragea",
            TipoForma::Otro => "otro",
        }
    }
}

/// Siempre `desconocido`: sólo lo decide el farmacéutico.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RanuraDivisible {
    Desconocido,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PropuestaDescripcion {
    pub colores: Vec<String>,
    pub forma: Option<String>,
    pub ranura: Ranura,
    pub ranura_divisible: RanuraDivisible,
    pub marcas: Vec<String>,
    pub tipo: Option<TipoForma>,
    pub recubierto: Option<bool>,
    pub avisos: Vec<String>,
    pub texto_original: String,
}

pub const AVISO_RANURA: &str =
    "la ranura puede no servir para dividir la dosis: comprobar en la ficha técnica";
pub const AVISO_SIN_DESCRIPCION: &str = "sin descripción física";

// ───────────────────────── Listas cerradas ─────────────────────────

fn gen(raiz: &str) -> Vec<String> {
    vec![
        format!("{raiz}o"),
        format!("{raiz}a"),
        format!("{raiz}os"),
        format!("{raiz}as"),
    ]
}

fn v(l: &[&str]) -> Vec<String> {
    l.iter().map(|s| s.to_string()).collect()
}

struct Listas {
    color: HashMap<String, &'static str>,
    modif: HashMap<String, &'static str>,
    contorno: HashMap<String, &'static str>,
    perfil: HashMap<String, &'static str>,
    /// forma adjetival → (canónica como 2.º elemento, canónica si va sola).
    adj: HashMap<String, (&'static str, &'static str)>,
}

fn mapa(lista: Vec<(&'static str, Vec<String>)>) -> HashMap<String, &'static str> {
    let mut m = HashMap::new();
    for (canon, formas) in lista {
        for f in formas {
            m.insert(f, canon);
        }
    }
    m
}

fn listas() -> &'static Listas {
    static L: OnceLock<Listas> = OnceLock::new();
    L.get_or_init(|| {
        let colores_base: Vec<(&'static str, Vec<String>)> = vec![
            ("blanco", gen("blanc")),
            ("amarillo", gen("amarill")),
            ("naranja", v(&["naranja", "naranjas"])),
            ("rojo", gen("roj")),
            ("rosa", v(&["rosa", "rosas"])),
            ("azul", v(&["azul", "azules"])),
            ("verde", v(&["verde", "verdes"])),
            ("marrón", v(&["marron", "marrones"])),
            ("gris", v(&["gris", "grises"])),
            ("negro", gen("negr")),
            ("violeta", v(&["violeta", "violetas"])),
            ("morado", gen("morad")),
            ("púrpura", v(&["purpura", "purpuras"])),
            ("beige", v(&["beige", "beiges"])),
            ("crema", v(&["crema", "cremas"])),
            ("lila", v(&["lila", "lilas"])),
            ("turquesa", v(&["turquesa", "turquesas"])),
            ("celeste", v(&["celeste", "celestes"])),
            ("salmón", v(&["salmon", "salmones"])),
            ("marfil", v(&["marfil", "marfiles"])),
            ("ocre", v(&["ocre", "ocres"])),
            ("transparente", v(&["transparente", "transparentes"])),
            ("incoloro", gen("incolor")),
        ];
        let colores_adj: Vec<(&'static str, Vec<String>, &'static str)> = vec![
            ("anaranjado", gen("anaranjad"), "naranja"),
            ("rosado", gen("rosad"), "rosa"),
            ("amarillento", gen("amarillent"), "amarillento"),
            ("rojizo", gen("rojiz"), "rojizo"),
            ("verdoso", gen("verdos"), "verdoso"),
            ("azulado", gen("azulad"), "azulado"),
            ("blanquecino", gen("blanquecin"), "blanquecino"),
            ("grisáceo", gen("grisace"), "grisáceo"),
            ("amarronado", gen("amarronad"), "amarronado"),
            ("violáceo", gen("violace"), "violáceo"),
            ("parduzco", gen("parduzc"), "parduzco"),
        ];
        let modificadores: Vec<(&'static str, Vec<String>)> = vec![
            ("claro", gen("clar")),
            ("oscuro", gen("oscur")),
            ("pálido", gen("palid")),
            ("intenso", gen("intens")),
            ("brillante", v(&["brillante", "brillantes"])),
            ("opaco", gen("opac")),
            ("translúcido", gen("translucid")),
            ("pastel", v(&["pastel", "pasteles"])),
            ("vivo", gen("viv")),
            ("apagado", gen("apagad")),
            ("fuerte", v(&["fuerte", "fuertes"])),
            ("suave", v(&["suave", "suaves"])),
        ];
        let mut ovalado = gen("ovalad");
        ovalado.extend(v(&["oval", "ovales"]));
        let contorno: Vec<(&'static str, Vec<String>)> = vec![
            ("redondo", gen("redond")),
            ("oblongo", gen("oblong")),
            ("ovalado", ovalado),
            ("elíptico", gen("eliptic")),
            ("alargado", gen("alargad")),
            ("cilíndrico", gen("cilindric")),
            ("lenticular", v(&["lenticular", "lenticulares"])),
            ("triangular", v(&["triangular", "triangulares"])),
            ("capsulado", gen("capsulad")),
            ("cuadrado", gen("cuadrad")),
            ("rectangular", v(&["rectangular", "rectangulares"])),
            ("romboidal", v(&["romboidal", "romboidales"])),
            ("hexagonal", v(&["hexagonal", "hexagonales"])),
            ("octogonal", v(&["octogonal", "octogonales"])),
        ];
        let perfil: Vec<(&'static str, Vec<String>)> = vec![
            ("biconvexo", gen("biconvex")),
            ("bicóncavo", gen("biconcav")),
            ("convexo", gen("convex")),
            ("plano", gen("plan")),
        ];
        let mut adj = HashMap::new();
        for (canon, formas, sola) in colores_adj {
            for f in formas {
                adj.insert(f, (canon, sola));
            }
        }
        Listas {
            color: mapa(colores_base),
            modif: mapa(modificadores),
            contorno: mapa(contorno),
            perfil: mapa(perfil),
            adj,
        }
    })
}

fn tipo_de(t: &str) -> Option<TipoForma> {
    match t {
        "comprimido" | "comprimidos" => Some(TipoForma::Comprimido),
        "capsula" | "capsulas" => Some(TipoForma::Capsula),
        "gragea" | "grageas" => Some(TipoForma::Gragea),
        _ => None,
    }
}

const OTROS_TIPOS: &[&str] = &[
    "sobre",
    "sobres",
    "solucion",
    "suspension",
    "polvo",
    "granulado",
    "granulados",
    "parche",
    "parches",
    "supositorio",
    "supositorios",
    "liquido",
    "jarabe",
    "gotas",
    "oblea",
    "obleas",
    "pastilla",
    "pastillas",
    "liofilizado",
    "inyectable",
    "emulsion",
];

/// Palabras que anulan lo que viene detrás («sin ranura», «no ranurado»).
const NEGADORES: &[&str] = &[
    "sin", "no", "ni", "carece", "carecen", "ausencia", "ninguna", "ninguno", "ningun",
];
/// Palabras que pueden mediar entre el negador y lo negado («no presenta ranura»).
const RELLENO: &[&str] = &[
    "un",
    "una",
    "unos",
    "unas",
    "la",
    "las",
    "el",
    "los",
    "alguna",
    "algun",
    "de",
    "del",
    "se",
    "presenta",
    "presentan",
    "tiene",
    "tienen",
    "lleva",
    "llevan",
    "muestra",
    "muestran",
    "posee",
    "poseen",
    "hay",
    "existe",
    "aprecia",
    "aprecian",
    "observa",
    "observan",
    "distingue",
    "visible",
    "visibles",
    "marca",
    "marcas",
];

const SUPERFICIES: &[&str] = &[
    "cara",
    "caras",
    "lado",
    "lados",
    "superficie",
    "superficies",
];
const ROTURA: &[&str] = &["rotura", "fractura", "division", "ruptura", "corte"];
const SABOR: &[&str] = &[
    "sabor",
    "sabores",
    "aroma",
    "olor",
    "aromatizado",
    "aromatizados",
];
const PARTES_OTRO_COLOR: &[&str] = &[
    "motas",
    "moteado",
    "moteados",
    "moteada",
    "moteadas",
    "jaspeado",
    "jaspeados",
    "jaspeada",
    "jaspeadas",
    "veteado",
    "veteados",
    "veteada",
    "veteadas",
    "puntos",
    "manchas",
    "bandas",
    "capas",
    "bicapa",
    "tricapa",
    "nucleo",
    "nucleos",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum ParteCapsula {
    Cabeza,
    Cuerpo,
}

impl ParteCapsula {
    fn como_str(self) -> &'static str {
        match self {
            ParteCapsula::Cabeza => "cabeza",
            ParteCapsula::Cuerpo => "cuerpo",
        }
    }
}

fn parte_capsula(t: &str) -> Option<ParteCapsula> {
    match t {
        "cuerpo" => Some(ParteCapsula::Cuerpo),
        "cabeza" | "tapa" | "tapon" | "casquete" => Some(ParteCapsula::Cabeza),
        _ => None,
    }
}

fn esta(l: &[&str], t: Option<&str>) -> bool {
    t.is_some_and(|t| l.contains(&t))
}

fn es_marcaje(t: &str) -> bool {
    t.starts_with("grabad")
        || t.starts_with("marcad")
        || t.starts_with("inscri")
        || t.starts_with("impres")
        || t.starts_with("codific")
        || t.starts_with("rotulad")
        || t.starts_with("serigraf")
        || t == "logotipo"
        || t == "xmarcax"
        || t == "tinta"
        || t == "tintas"
}

// ───────────────────────── Limpieza y comillas ─────────────────────────

fn entidad(nombre: &str) -> Option<&'static str> {
    Some(match nombre {
        "nbsp" => " ",
        "amp" => "&",
        "quot" => "\"",
        "lt" => "<",
        "gt" => ">",
        "apos" => "'",
        "laquo" => "«",
        "raquo" => "»",
        "ldquo" => "“",
        "rdquo" => "”",
        "lsquo" => "‘",
        "rsquo" => "’",
        "aacute" => "á",
        "eacute" => "é",
        "iacute" => "í",
        "oacute" => "ó",
        "uacute" => "ú",
        "ntilde" => "ñ",
        _ => return None,
    })
}

fn re_entidad() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    // `/&(#x[0-9a-f]{1,6}|#[0-9]{1,7}|[a-z]{2,8});/gi` sin bandera `u`: insensible a mayúsculas sólo en ASCII.
    R.get_or_init(|| {
        Regex::new(r"(?i-u)&(#x[0-9a-f]{1,6}|#[0-9]{1,7}|[a-z]{2,8});").expect("regex")
    })
}

fn decodificar_entidades(t: &str) -> String {
    re_entidad()
        .replace_all(t, |c: &regex::Captures| {
            let m = &c[0];
            let cod = &c[1];
            if let Some(resto) = cod.strip_prefix('#') {
                let n = if resto.starts_with(['x', 'X']) {
                    u32::from_str_radix(&resto[1..], 16).ok()
                } else {
                    resto.parse::<u32>().ok()
                };
                return match n {
                    // Un sustituto suelto (D800-DFFF) no cabe en un `String`: se pone U+FFFD (misma longitud UTF-16).
                    Some(n) if n > 0 && n < 0x110000 => {
                        char::from_u32(n).unwrap_or('\u{FFFD}').to_string()
                    }
                    _ => " ".to_string(),
                };
            }
            entidad(&cod.to_ascii_lowercase())
                .map(str::to_string)
                .unwrap_or_else(|| m.to_string())
        })
        .into_owned()
}

/// `t.replace(/<\/?[a-zA-Z][^<>]{0,300}>/g, ' ')`, contando como JavaScript (unidades UTF-16).
fn quitar_etiquetas(t: &str) -> String {
    let u: Vec<u16> = t.encode_utf16().collect();
    let n = u.len();
    let mut out: Vec<u16> = Vec::with_capacity(n);
    let es_letra = |c: u16| (c as u8 as u16 == c) && (c as u8).is_ascii_alphabetic();
    let mut i = 0;
    while i < n {
        if u[i] == u16::from(b'<') {
            let mut k = i + 1;
            if k < n && u[k] == u16::from(b'/') && k + 1 < n && es_letra(u[k + 1]) {
                k += 1;
            }
            if k < n && es_letra(u[k]) {
                let mut j = k + 1;
                let tope = (k + 1 + 300).min(n);
                while j < tope && u[j] != u16::from(b'<') && u[j] != u16::from(b'>') {
                    j += 1;
                }
                if j < n && u[j] == u16::from(b'>') {
                    out.push(u16::from(b' '));
                    i = j + 1;
                    continue;
                }
            }
        }
        out.push(u[i]);
        i += 1;
    }
    String::from_utf16_lossy(&out)
}

fn re_markdown() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"\*{2,}|_{2,}|`+").expect("regex"))
}

/// `.replace(/^\s*#{1,6}\s/gm, ' ')` de JavaScript: `^` tras \n, \r, U+2028 o U+2029 del texto ORIGINAL, y `\s*`
/// puede cruzar líneas.
fn quitar_titulos(t: &str) -> String {
    let c: Vec<char> = t.chars().collect();
    let n = c.len();
    let es_fin_linea = |x: char| matches!(x, '\n' | '\r' | '\u{2028}' | '\u{2029}');
    let mut out = String::with_capacity(t.len());
    let mut copiado = 0;
    let mut p = 0;
    while p < n {
        if p == 0 || es_fin_linea(c[p - 1]) {
            let mut q = p;
            while q < n && es_espacio_js(c[q]) {
                q += 1;
            }
            let mut r = q;
            while r < n && c[r] == '#' {
                r += 1;
            }
            let almohadillas = r - q;
            if (1..=6).contains(&almohadillas) && r < n && es_espacio_js(c[r]) {
                out.extend(&c[copiado..p]);
                out.push(' ');
                p = r + 1;
                copiado = p;
                continue;
            }
        }
        p += 1;
    }
    out.extend(&c[copiado..]);
    out
}

/// Quita etiquetas HTML y marcas de markdown residuales. Sin retroceso.
fn limpiar(t: &str) -> String {
    let s = decodificar_entidades(&quitar_etiquetas(t));
    let s = re_markdown().replace_all(&s, " ");
    quitar_titulos(&s)
}

/// Cierres admitidos para cada comilla de apertura.
fn cierres(ch: u16) -> Option<[u16; 2]> {
    let c = |x: char| x as u16;
    match char::from_u32(u32::from(ch))? {
        '"' => Some([c('"'), c('”')]),
        '“' => Some([c('”'), c('"')]),
        '”' => Some([c('”'), c('"')]),
        '„' => Some([c('“'), c('”')]),
        // `['»']`: el segundo cierre es `undefined` en el TS; ninguna unidad lo iguala.
        '«' => Some([c('»'), c('»')]),
        '‘' => Some([c('’'), c('\'')]),
        '\'' => Some([c('\''), c('’')]),
        _ => None,
    }
}

const MAX_MARCA: usize = 60;

fn re_letra_o_numero() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"^[\p{L}\p{N}]$").expect("regex"))
}

/// `esLetraONumero(texto[i])`: una unidad UTF-16 (un sustituto suelto no es letra).
fn es_letra_o_numero(c: Option<u16>) -> bool {
    match c.and_then(|x| char::from_u32(u32::from(x))) {
        Some(ch) => {
            let mut b = [0u8; 4];
            re_letra_o_numero().is_match(ch.encode_utf8(&mut b))
        }
        None => false,
    }
}

/// Extrae lo que va entre comillas y devuelve el resto con un marcador.
fn extraer_marcas(texto: &str, avisos: &mut Avisos) -> (Vec<String>, String) {
    let u: Vec<u16> = texto.encode_utf16().collect();
    let apos = u16::from(b'\'');
    let mut marcas: Vec<String> = Vec::new();
    let mut out: Vec<u16> = Vec::with_capacity(u.len());
    let mut sin_cerrar = false;
    let mut revisado_hasta: HashMap<u16, isize> = HashMap::new();
    let n = u.len();
    let mut i = 0usize;
    let mut inicio = 0usize;
    let en = |k: isize| -> Option<u16> {
        if k >= 0 {
            u.get(k as usize).copied()
        } else {
            None
        }
    };
    while i < n {
        let ch = u[i];
        let Some(cs) = cierres(ch) else {
            i += 1;
            continue;
        };
        if ch == apos && es_letra_o_numero(en(i as isize - 1)) {
            i += 1;
            continue;
        }
        let mut k: isize = -1;
        let tope = (n as isize - 1).min((i + MAX_MARCA + 1) as isize);
        let desde = ((i + 1) as isize).max(revisado_hasta.get(&ch).copied().unwrap_or(-1) + 1);
        let mut j = desde;
        while j <= tope {
            let cj = u[j as usize];
            if (cj == cs[0] || cj == cs[1]) && !(ch == apos && es_letra_o_numero(en(j + 1))) {
                k = j;
                break;
            }
            j += 1;
        }
        if k < 0 {
            let previo = revisado_hasta.get(&ch).copied().unwrap_or(-1);
            revisado_hasta.insert(ch, previo.max(tope));
            if ch != apos {
                sin_cerrar = true;
            }
            i += 1;
            continue;
        }
        let k = k as usize;
        out.extend_from_slice(&u[inicio..i]);
        let contenido_crudo = String::from_utf16_lossy(&u[i + 1..k]);
        let contenido = trim_js(&colapsar_espacios_js(&contenido_crudo)).to_string();
        if !contenido.is_empty() {
            if !marcas.contains(&contenido) && marcas.len() < 30 {
                marcas.push(contenido);
            }
            out.extend(" xmarcax ".encode_utf16());
        } else {
            out.push(u16::from(b' '));
        }
        i = k + 1;
        inicio = i;
    }
    out.extend_from_slice(&u[inicio..]);
    if sin_cerrar {
        avisos.add("comillas sin cerrar: puede faltar alguna marca de grabado");
    }
    (marcas, String::from_utf16_lossy(&out))
}

/// Palabras sin tildes ni mayúsculas; '|' marca un corte de frase.
fn tokenizar(texto: &str) -> Vec<String> {
    static R: OnceLock<Regex> = OnceLock::new();
    let re = R.get_or_init(|| Regex::new(r"[a-z0-9]+|[.,;:\n\r]").expect("regex"));
    let plano = minusculas_sin_tildes(texto);
    let mut w: Vec<String> = Vec::new();
    for m in re.find_iter(&plano) {
        let t = m.as_str();
        if t.len() == 1 && !t.as_bytes()[0].is_ascii_alphanumeric() {
            if w.last().is_some_and(|x| x != "|") {
                w.push("|".to_string());
            }
        } else {
            w.push(t.to_string());
        }
    }
    w
}

/// `w[i]` de JavaScript: fuera de rango → `undefined`.
fn at(w: &[String], i: isize) -> Option<&str> {
    if i < 0 {
        None
    } else {
        w.get(i as usize).map(String::as_str)
    }
}

fn negado(w: &[String], i: usize) -> bool {
    let mut j = i as isize - 1;
    let mut pasos = 0;
    while j >= 0 && at(w, j) != Some("|") && esta(RELLENO, at(w, j)) && pasos < 8 {
        j -= 1;
        pasos += 1;
    }
    j >= 0 && at(w, j) != Some("|") && esta(NEGADORES, at(w, j))
}

fn es_color_token(t: Option<&str>) -> bool {
    let l = listas();
    t.is_some_and(|t| l.color.contains_key(t) || l.adj.contains_key(t))
}

/// Conjunto con orden de inserción (el `Set` de JavaScript).
struct Avisos(Vec<String>);

impl Avisos {
    fn add(&mut self, s: impl Into<String>) {
        let s = s.into();
        if !self.0.contains(&s) {
            self.0.push(s);
        }
    }
}

// ───────────────────────── Análisis ─────────────────────────

struct ColorHallado {
    texto: String,
    /// Orden de inserción.
    partes: Vec<ParteCapsula>,
}

fn analizar_colores(w: &[String], avisos: &mut Avisos) -> Vec<ColorHallado> {
    let l = listas();
    let mut res = Vec::new();
    let mut i: isize = 0;
    while (i as usize) < w.len() {
        let iu = i as usize;
        let t = w[iu].as_str();
        if !es_color_token(Some(t)) {
            i += 1;
            continue;
        }
        // Sabor/aroma: «sabor naranja» no es el color del comprimido.
        let mut es_sabor = false;
        let mut j = i - 1;
        while j >= 0 && j >= i - 3 && at(w, j) != Some("|") {
            if esta(SABOR, at(w, j)) {
                es_sabor = true;
            }
            j -= 1;
        }
        if es_sabor {
            i += 1;
            continue;
        }
        // Color de la tinta o de la marca, no del comprimido.
        let mut es_tinta = false;
        let mut j = i - 1;
        while j >= 0 && j >= i - 4 && at(w, j) != Some("|") {
            if at(w, j).is_some_and(es_marcaje) {
                es_tinta = true;
            }
            j -= 1;
        }
        let mut partes: Vec<&str> = Vec::new();
        partes.push(match l.color.get(t) {
            Some(b) => b,
            None => l.adj[t].1,
        });
        let mut j = i + 1;
        let mut alternativa = false;
        for _ in 0..4 {
            let mut k = j;
            if at(w, k) == Some("muy") && at(w, k + 1).is_some_and(|x| l.modif.contains_key(x)) {
                k += 1;
            }
            if let Some(adj) = at(w, k).and_then(|x| l.adj.get(x)) {
                partes.push(adj.0);
                j = k + 1;
                continue;
            }
            if let Some(m) = at(w, k).and_then(|x| l.modif.get(x)) {
                partes.push(m);
                j = k + 1;
                continue;
            }
            break;
        }
        // «blanco o casi blanco», «blanco o ligeramente amarillento», «blanco o rosa»
        if at(w, j) == Some("o") {
            let mut k = j + 1;
            let intens = match at(w, k) {
                Some(x @ ("casi" | "ligeramente")) => Some(x),
                _ => None,
            };
            if intens.is_some() {
                k += 1;
            }
            if es_color_token(at(w, k)) {
                let wk = at(w, k).unwrap_or_default();
                let c2 = l.color.get(wk).copied().unwrap_or_else(|| l.adj[wk].1);
                partes.push("o");
                if let Some(x) = intens {
                    partes.push(x);
                }
                partes.push(c2);
                j = k + 1;
                alternativa = true;
                // modificadores del segundo color
                while let Some(m) = at(w, j).and_then(|x| l.modif.get(x)) {
                    partes.push(m);
                    j += 1;
                }
            }
        }
        let texto = partes.join(" ");
        if es_tinta {
            avisos.add(format!("color de la tinta o de la marca ignorado: {texto}"));
            i = j;
            continue;
        }
        if alternativa {
            avisos.add(format!(
                "color ambiguo («{texto}»): comprobar con la foto o el envase"
            ));
        }
        let mut parte: Vec<ParteCapsula> = Vec::new();
        let mut q = i - 1;
        while q >= 0 && q >= i - 4 && at(w, q) != Some("|") && !es_color_token(at(w, q)) {
            if let Some(p) = at(w, q).and_then(parte_capsula) {
                if !parte.contains(&p) {
                    parte.push(p);
                }
            }
            q -= 1;
        }
        res.push(ColorHallado {
            texto,
            partes: parte,
        });
        i = j;
    }
    res
}

fn caras_de(w: &[String], i: usize) -> Option<Ranura> {
    let ii = i as isize;
    if i >= 2 && esta(SUPERFICIES, at(w, ii - 1)) {
        if esta(&["ambas", "ambos", "dos"], at(w, ii - 2)) {
            return Some(Ranura::AmbasCaras);
        }
        if esta(&["una", "un", "otra", "otro"], at(w, ii - 2)) {
            return Some(Ranura::UnaCara);
        }
    }
    let mut k = i + 1;
    while k <= i + 8 && k < w.len() {
        let t = w[k].as_str();
        if t == "|" || es_marcaje(t) || t == "sin" {
            break;
        }
        let cerca = || {
            w.iter()
                .skip(k + 1)
                .take(3)
                .any(|x| SUPERFICIES.contains(&x.as_str()))
        };
        if ["ambas", "ambos", "dos", "cada"].contains(&t) && cerca() {
            return Some(Ranura::AmbasCaras);
        }
        if t == "otra" || t == "otro" {
            return Some(Ranura::UnaCara);
        }
        if ["una", "un"].contains(&t) && cerca() {
            return Some(Ranura::UnaCara);
        }
        k += 1;
    }
    None
}

fn es_cabeza_ranura(w: &[String], i: usize) -> bool {
    let t = w[i].as_str();
    if t.starts_with("ranur")
        || t.starts_with("birranur")
        || t == "surco"
        || t == "surcos"
        || t == "muesca"
        || t == "muescas"
    {
        return true;
    }
    (t == "linea" || t == "barra")
        && at(w, i as isize + 1) == Some("de")
        && esta(ROTURA, at(w, i as isize + 2))
}

fn analizar_ranura(w: &[String], avisos: &mut Avisos) -> Ranura {
    let mut hay_afirmativa = false;
    let mut hay_negada = false;
    let mut mejor: Option<Ranura> = None;
    for i in 0..w.len() {
        if !es_cabeza_ranura(w, i) {
            continue;
        }
        if negado(w, i) {
            hay_negada = true;
            continue;
        }
        hay_afirmativa = true;
        let c = caras_de(w, i);
        if c == Some(Ranura::AmbasCaras)
            || (c == Some(Ranura::UnaCara) && mejor != Some(Ranura::AmbasCaras))
        {
            mejor = c;
        }
    }
    if hay_afirmativa {
        avisos.add(AVISO_RANURA);
        if mejor.is_none() {
            avisos.add("se menciona ranura pero no se indica en cuántas caras");
        }
        if hay_negada {
            avisos.add("la ranura aparece con y sin negación: revisar el texto original");
        }
        return mejor.unwrap_or(Ranura::SinDato);
    }
    if hay_negada {
        Ranura::Ninguna
    } else {
        Ranura::SinDato
    }
}

fn analizar_forma(w: &[String], avisos: &mut Avisos) -> Option<String> {
    let l = listas();
    let mut contorno: Vec<&str> = Vec::new();
    let mut perfil: Vec<&str> = Vec::new();
    let anadir = |lista: &mut Vec<&'static str>, val: &'static str| {
        if !lista.contains(&val) {
            lista.push(val);
        }
    };
    for i in 0..w.len() {
        let t = w[i].as_str();
        let ii = i as isize;
        if at(w, ii - 1) == Some("de")
            && at(w, ii - 2) == Some("forma")
            && tipo_de(t) == Some(TipoForma::Capsula)
        {
            anadir(&mut contorno, "capsulado");
            continue;
        }
        let c = l.contorno.get(t).copied();
        let p = l.perfil.get(t).copied();
        if c.is_none() && p.is_none() {
            continue;
        }
        if negado(w, i) {
            continue;
        }
        if let Some(c) = c {
            anadir(&mut contorno, c);
        } else if let Some(p) = p {
            anadir(&mut perfil, p);
        }
    }
    if contorno.len() > 1 {
        avisos.add(format!(
            "varias formas mencionadas: {}",
            contorno.join(", ")
        ));
    }
    let todas: Vec<&str> = contorno.into_iter().chain(perfil).collect();
    if todas.is_empty() {
        None
    } else {
        Some(todas.join(", "))
    }
}

fn analizar_tipo(w: &[String], avisos: &mut Avisos) -> Option<TipoForma> {
    let mut vistos: Vec<TipoForma> = Vec::new();
    let mut otro = false;
    for i in 0..w.len() {
        let t = w[i].as_str();
        let ii = i as isize;
        if let Some(tp) = tipo_de(t) {
            if (at(w, ii - 1) == Some("de") && at(w, ii - 2) == Some("forma"))
                || at(w, ii - 1) == Some("tipo")
            {
                continue;
            }
            if !vistos.contains(&tp) {
                vistos.push(tp);
            }
        } else if OTROS_TIPOS.contains(&t) {
            otro = true;
        }
    }
    if vistos.len() > 1 {
        let l: Vec<&str> = vistos.iter().map(|t| t.como_str()).collect();
        avisos.add(format!(
            "se mencionan varios tipos ({}): se propone el primero",
            l.join(", ")
        ));
    }
    if let Some(t) = vistos.first() {
        return Some(*t);
    }
    if otro {
        Some(TipoForma::Otro)
    } else {
        None
    }
}

fn analizar_recubierto(w: &[String], avisos: &mut Avisos) -> Option<bool> {
    let mut si = false;
    let mut no = false;
    for i in 0..w.len() {
        let t = w[i].as_str();
        let es = t.starts_with("recubiert")
            || t.starts_with("cubiert")
            || t == "recubrimiento"
            || t == "recubrir"
            || t == "pelicular"
            || t == "peliculares"
            || t.starts_with("peliculad");
        if !es {
            continue;
        }
        if negado(w, i) {
            no = true;
        } else {
            si = true;
        }
    }
    if si && no {
        avisos.add("recubrimiento mencionado con y sin negación: revisar el texto original");
        return None;
    }
    if si {
        return Some(true);
    }
    if no {
        Some(false)
    } else {
        None
    }
}

fn vacia(texto_original: String, avisos: Vec<String>) -> PropuestaDescripcion {
    PropuestaDescripcion {
        colores: Vec::new(),
        forma: None,
        ranura: Ranura::SinDato,
        ranura_divisible: RanuraDivisible::Desconocido,
        marcas: Vec::new(),
        tipo: None,
        recubierto: None,
        avisos,
        texto_original,
    }
}

/// Analiza el texto de la ficha técnica. `None` = el valor no es texto (se trata como vacío).
pub fn analizar_descripcion(texto: Option<&str>) -> PropuestaDescripcion {
    let original = texto.unwrap_or("").to_string();
    if trim_js(&original).is_empty() {
        return vacia(original, vec![AVISO_SIN_DESCRIPCION.to_string()]);
    }

    let mut avisos = Avisos(Vec::new());
    let (marcas, resto) = extraer_marcas(&limpiar(&original), &mut avisos);
    let w = tokenizar(&resto);

    let hallados = analizar_colores(&w, &mut avisos);
    let mut colores: Vec<String> = Vec::new();
    for h in &hallados {
        if !colores.contains(&h.texto) {
            colores.push(h.texto.clone());
        }
    }

    let ranura = analizar_ranura(&w, &mut avisos);
    let forma = analizar_forma(&w, &mut avisos);
    let tipo = analizar_tipo(&w, &mut avisos);
    let recubierto = analizar_recubierto(&w, &mut avisos);

    // Colores por partes (cápsulas) y colores múltiples: se avisa, no se simplifica.
    let con_parte: Vec<&ColorHallado> = hallados.iter().filter(|h| !h.partes.is_empty()).collect();
    let mut distintos_con_parte: Vec<&str> = Vec::new();
    for h in &con_parte {
        if !distintos_con_parte.contains(&h.texto.as_str()) {
            distintos_con_parte.push(&h.texto);
        }
    }
    if distintos_con_parte.len() >= 2 {
        let trozos: Vec<String> = con_parte
            .iter()
            .map(|h| {
                let mut p = h.partes.clone();
                p.sort();
                let nombres: Vec<&str> = p.iter().map(|x| x.como_str()).collect();
                format!("{} {}", nombres.join(" y "), h.texto)
            })
            .collect();
        avisos.add(format!(
            "cápsula con colores por partes: {}",
            trozos.join("; ")
        ));
    } else if !con_parte.is_empty() {
        let mut union: Vec<ParteCapsula> = Vec::new();
        for h in &con_parte {
            for p in &h.partes {
                if !union.contains(p) {
                    union.push(*p);
                }
            }
        }
        if union.len() < 2
            && !colores.is_empty()
            && distintos_con_parte.len() == 1
            && colores.len() == 1
        {
            let quien = if union.first() == Some(&ParteCapsula::Cuerpo) {
                "el cuerpo"
            } else {
                "la cabeza"
            };
            avisos.add(format!(
                "el color se indica solo para {quien}: comprobar el resto de la cápsula"
            ));
        }
    }
    if colores.len() >= 2 && distintos_con_parte.len() < 2 {
        avisos.add(format!(
            "varios colores mencionados ({}): comprobar a qué parte corresponde cada uno",
            colores.join("; ")
        ));
    }
    if w.iter().any(|t| PARTES_OTRO_COLOR.contains(&t.as_str())) {
        avisos.add("puede tener motas, capas o núcleo de otro color: leer el texto original");
    }

    let hay_datos = !colores.is_empty()
        || forma.is_some()
        || ranura != Ranura::SinDato
        || !marcas.is_empty()
        || tipo.is_some()
        || recubierto.is_some();
    if !hay_datos {
        let mut a = avisos.0;
        a.push(AVISO_SIN_DESCRIPCION.to_string());
        return vacia(original, a);
    }

    if colores.is_empty() {
        avisos.add("color no indicado en el texto");
    }
    if forma.is_none() {
        avisos.add("forma no indicada en el texto");
    }

    PropuestaDescripcion {
        colores,
        forma,
        ranura,
        ranura_divisible: RanuraDivisible::Desconocido,
        marcas,
        tipo,
        recubierto,
        avisos: avisos.0,
        texto_original: original,
    }
}

// ───────────────────────── Resumen para la etiqueta ─────────────────────────

fn femenino(s: &str) -> String {
    s.split(' ')
        .map(|x| {
            if x == "o" || x == "casi" || longitud_js(x) < 3 {
                x.to_string()
            } else if let Some(r) = x.strip_suffix('o') {
                format!("{r}a")
            } else {
                x.to_string()
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// Frase corta para la etiqueta. `None` = objeto ausente (devuelve vacío, como el TS).
pub fn resumen_descripcion(p: Option<&PropuestaDescripcion>) -> String {
    let Some(p) = p else {
        return String::new();
    };
    if p.colores.is_empty() && p.forma.as_deref().is_none_or(str::is_empty) {
        return String::new();
    }
    let fem = matches!(p.tipo, Some(TipoForma::Capsula | TipoForma::Gragea));
    let ad = |s: &str| if fem { femenino(s) } else { s.to_string() };
    let nombre = match p.tipo {
        Some(TipoForma::Capsula) => "Cápsula",
        Some(TipoForma::Comprimido) => "Comprimido",
        Some(TipoForma::Gragea) => "Gragea",
        _ => "",
    };
    let color = if p.colores.len() == 2 && p.tipo == Some(TipoForma::Capsula) {
        format!("bicolor {} y {}", ad(&p.colores[0]), ad(&p.colores[1]))
    } else {
        p.colores
            .iter()
            .map(|c| ad(c))
            .collect::<Vec<_>>()
            .join(" y ")
    };
    let primero = [nombre.to_string(), color]
        .into_iter()
        .filter(|x| !x.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    let forma = match &p.forma {
        Some(f) if !f.is_empty() => f.split(", ").map(ad).collect::<Vec<_>>().join(", "),
        _ => String::new(),
    };
    let ranurado = if p.tipo != Some(TipoForma::Capsula)
        && (p.ranura == Ranura::UnaCara
            || p.ranura == Ranura::AmbasCaras
            || p.avisos.iter().any(|a| a == AVISO_RANURA))
    {
        "ranurado".to_string()
    } else {
        String::new()
    };
    let frase = [primero, forma, ranurado]
        .into_iter()
        .filter(|x| !x.is_empty())
        .collect::<Vec<_>>()
        .join(", ");
    let mut cs = frase.chars();
    match cs.next() {
        Some(c) => c.to_uppercase().collect::<String>() + cs.as_str(),
        None => String::new(),
    }
}
