//! Port de `src/dominio/aptitud-spd.ts`.
//!
//! Aptitud de un medicamento para el Sistema Personalizado de Dosificación (SPD) e idoneidad de un paciente para
//! el servicio. FUNCIONES PURAS: sin disco, red ni interfaz.
//!
//! ⚠️ El resultado es una PROPUESTA del motor (`decidePor: 'motor'`). El farmacéutico puede corregirla y su decisión
//! manda siempre sobre la del motor. Si el motor no puede decidir devuelve `None`: NUNCA adivina.
//!
//! Este módulo también guarda los ayudantes que reproducen la semántica de JavaScript (`\s`, `trim`,
//! `toLowerCase().normalize('NFD')`): los usan `alergias_medicacion`, `origen_paciente` y `descripcion_fisica`.

use std::sync::OnceLock;

use regex::Regex;
use serde::{Deserialize, Serialize};
use unicode_normalization::UnicodeNormalization;

// ───────────────────────── Semántica de JavaScript ─────────────────────────

/// `\s` de JavaScript (WhiteSpace + LineTerminator). No es `char::is_whitespace`: JS incluye U+FEFF y no U+0085.
pub fn es_espacio_js(c: char) -> bool {
    matches!(
        c,
        '\t' | '\n' | '\u{000B}' | '\u{000C}' | '\r' | ' ' | '\u{00A0}' | '\u{1680}' | '\u{2000}'
            ..='\u{200A}'
                | '\u{2028}'
                | '\u{2029}'
                | '\u{202F}'
                | '\u{205F}'
                | '\u{3000}'
                | '\u{FEFF}'
    )
}

/// `String.prototype.trim` de JavaScript.
pub fn trim_js(s: &str) -> &str {
    s.trim_matches(es_espacio_js)
}

/// `.replace(/\s+/g, ' ')` de JavaScript.
pub fn colapsar_espacios_js(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut en_espacio = false;
    for c in s.chars() {
        if es_espacio_js(c) {
            if !en_espacio {
                out.push(' ');
            }
            en_espacio = true;
        } else {
            out.push(c);
            en_espacio = false;
        }
    }
    out
}

/// `texto.toLowerCase().normalize('NFD').replace(/[\u0300-\u036f]/g, '')`.
pub fn minusculas_sin_tildes(texto: &str) -> String {
    texto
        .to_lowercase()
        .nfd()
        .filter(|c| !('\u{0300}'..='\u{036F}').contains(c))
        .collect()
}

/// Longitud en unidades UTF-16 (la `length` de JavaScript).
pub fn longitud_js(s: &str) -> usize {
    s.encode_utf16().count()
}

// ───────────────────────── Tipos ─────────────────────────

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EstadoAptitud {
    Apto,
    Precaucion,
    NoApto,
}

/// Siempre `motor`: es una propuesta que el farmacéutico puede corregir.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DecidePor {
    Motor,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Clasificacion {
    pub estado: EstadoAptitud,
    /// Clasifica el motivo (forma, dosis_variable, citotoxico, margen_estrecho…).
    pub categoria: String,
    pub motivo: String,
    pub fuente: String,
    pub decide_por: DecidePor,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EntradaMedicamento {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub nombre: Option<String>,
    /// Forma farmacéutica tal cual viene de CIMA (p. ej. «COMPRIMIDO RECUBIERTO»).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub forma_farmaceutica: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub principio_activo: Option<String>,
}

const FUENTE_FORMA: &str = "Regla de forma farmacéutica (criterios SEFAC)";
const FUENTE_DATASET: &str = "Dataset revisado (criterios SEFAC + ficha técnica AEMPS)";

/// Minúsculas, sin tildes y con espacios colapsados. Vacío si no es texto (`None`) o está vacío.
pub fn normalizar(texto: Option<&str>) -> String {
    match texto {
        Some(t) if !t.is_empty() => {
            trim_js(&colapsar_espacios_js(&minusculas_sin_tildes(t))).to_string()
        }
        _ => String::new(),
    }
}

// ─── Formas farmacéuticas NO aptas para SPD ────────────────────────────────
// ⚠️ Gana la PRIMERA regla que case: el orden es parte de la regla. `\b` es el de JavaScript sin bandera `u`
// (frontera ASCII): de ahí `(?-u:\b)`.

pub struct ReglaForma {
    pub pat: Regex,
    pub estado: Option<EstadoAptitud>,
    pub motivo: &'static str,
}

const REGLAS_FORMA: &[(&str, Option<EstadoAptitud>, &str)] = &[
    (r"efervescente", None, "Comprimido efervescente: muy sensible a la humedad, debe conservarse en su tubo original."),
    (r"sublingual|cafinitrina|vernies", None, "Vía sublingual: pierde eficacia y estabilidad fuera de su envase."),
    (
        r"bucodispersable|buodispersable|flas\b|liotab|liofiliz|orodispersible|\bodt\b|\bmelt\b|dispersable|soluble",
        None,
        "Comprimido bucodispersable/liofilizado: se deshace con la humedad.",
    ),
    (r"sobres?\b|granulado|polvo para|\bpolvo\b", None, "Sobres/granulado/polvo: no es forma sólida unitaria emblistable."),
    (
        r"colirio|oftalmic|\botic|nasal|spray|esteril|bano ocular|banos oculares",
        None,
        "Vía oftálmica/ótica/nasal o estéril: no emblistable.",
    ),
    (r"jarabe|solucion|suspension|gotas|elixir|emulsion", None, "Forma líquida oral: no emblistable."),
    (r"inhalad|aerosol|turbuhaler|inhalet|respimat|accuhaler|nebuliz|evohaler", None, "Vía inhalada: no emblistable."),
    (r"parche|transdermic", None, "Parche transdérmico: no emblistable."),
    (r"crema|pomada|gel\b|unguento|locion|topic", None, "Forma tópica: no emblistable."),
    (r"supositorio|ovulo|vaginal|rectal", None, "Vía rectal/vaginal: no emblistable."),
    (
        r"inyectab|vial|ampolla|jeringa|pluma|subcutane|intramuscular|insulina",
        None,
        "Vía inyectable / conservación especial: no emblistable.",
    ),
    (r"refriger|nevera|termolabil", None, "Termolábil: requiere conservación en nevera (2-8 ºC); no se emblista."),
    (
        r"liberacion (modificada|prolongada|retardada|sostenida|controlada)|\bretard\b|\boros\b|\bmatrix\b|\bsr\b|\bmr\b|\bxl\b|\bxr\b|\blp\b",
        Some(EstadoAptitud::Precaucion),
        "Liberación modificada/prolongada: no se puede fraccionar y puede quedar excluida; valora la estabilidad (criterios SEFAC).",
    ),
    (r"masticable", Some(EstadoAptitud::Precaucion), "Comprimido masticable: forma de administración especial; valorar caso a caso."),
];

/// Reglas de forma, en orden (gana la primera que case).
pub fn formas_no_aptas() -> &'static [ReglaForma] {
    static R: OnceLock<Vec<ReglaForma>> = OnceLock::new();
    R.get_or_init(|| {
        REGLAS_FORMA
            .iter()
            .map(|(pat, estado, motivo)| ReglaForma {
                pat: Regex::new(&pat.replace(r"\b", r"(?-u:\b)")).expect("regla de forma válida"),
                estado: *estado,
                motivo,
            })
            .collect()
    })
}

// ─── Dataset revisado por principio activo ───────────────────────────────────

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FichaPA {
    pub estado: EstadoAptitud,
    pub categoria: &'static str,
    pub motivo: &'static str,
}

const fn f(estado: EstadoAptitud, categoria: &'static str, motivo: &'static str) -> FichaPA {
    FichaPA {
        estado,
        categoria,
        motivo,
    }
}

use EstadoAptitud::{Apto, NoApto, Precaucion};

/// En el orden del TS: el orden es parte de la regla (a igual longitud gana la primera).
pub const DATOS_SPD: &[(&str, FichaPA)] = &[
    // ── NO APTOS ──
    ("acenocumarol", f(NoApto, "dosis_variable", "La dosis se ajusta según el INR y cambia con frecuencia: no debe emblistarse en pauta fija.")),
    ("warfarina", f(NoApto, "dosis_variable", "Dosis variable según el INR: no debe emblistarse en pauta fija.")),
    ("metotrexato", f(NoApto, "citotoxico", "Citotóxico (pauta semanal y manipulación de riesgo): no se reacondiciona.")),
    ("capecitabina", f(NoApto, "citotoxico", "Citotóxico oral: no se reacondiciona.")),
    ("hidroxiurea", f(NoApto, "citotoxico", "Citotóxico oral: no se reacondiciona.")),
    ("nitroglicerina", f(NoApto, "forma", "Suele usarse sublingual y es muy inestable fuera del envase.")),
    // ── PRECAUCIÓN ──
    ("levotiroxina", f(Precaucion, "margen_estrecho", "Margen terapéutico estrecho y sensible a luz/humedad: emblistar solo con dosis estable y validación, protegido de la luz.")),
    ("digoxina", f(Precaucion, "margen_estrecho", "Margen terapéutico estrecho: emblistar solo con dosis estable.")),
    ("litio", f(Precaucion, "margen_estrecho", "Margen terapéutico estrecho (litemias): valorar antes de emblistar.")),
    ("alendronato", f(Precaucion, "administracion_especial", "Apto físicamente, pero administración especial (en ayunas, de pie 30 min, con un vaso de agua): valorar.")),
    ("risedronato", f(Precaucion, "administracion_especial", "Administración especial (ayunas, de pie): valorar antes de incluirlo.")),
    ("omeprazol", f(Precaucion, "sensible_humedad", "Cápsula/granulado gastrorresistente: no abrir ni partir y proteger de la humedad.")),
    ("esomeprazol", f(Precaucion, "sensible_humedad", "Granulado gastrorresistente: no partir; proteger de la humedad.")),
    ("pantoprazol", f(Precaucion, "sensible_humedad", "Comprimido gastrorresistente: no partir.")),
    ("lansoprazol", f(Precaucion, "sensible_humedad", "Cápsula gastrorresistente: no abrir ni partir.")),
    ("acido acetilsalicilico", f(Precaucion, "cubierta_especial", "Si es gastrorresistente (Adiro), no partir; emblistar entero.")),
    ("anticonceptivo", f(Precaucion, "secuencia", "Los anticonceptivos tienen orden/secuencia: valorar antes de reacondicionar.")),
    // ── APTOS (formas sólidas orales estables, tratamiento crónico) ──
    ("metformina", f(Apto, "estable", "Comprimido sólido oral estable: apto para SPD.")),
    ("enalapril", f(Apto, "estable", "Comprimido sólido oral estable: apto.")),
    ("ramipril", f(Apto, "estable", "Comprimido sólido oral estable: apto.")),
    ("amlodipino", f(Apto, "estable", "Comprimido sólido oral estable: apto.")),
    ("bisoprolol", f(Apto, "estable", "Comprimido sólido oral estable: apto.")),
    ("atorvastatina", f(Apto, "estable", "Comprimido sólido oral estable: apto.")),
    ("simvastatina", f(Apto, "estable", "Comprimido sólido oral estable: apto.")),
    ("rosuvastatina", f(Apto, "estable", "Comprimido sólido oral estable: apto.")),
    ("paracetamol", f(Apto, "estable", "Comprimido sólido oral estable: apto.")),
    ("metamizol", f(Apto, "estable", "Cápsula/comprimido sólido oral: apto.")),
    ("amlodipino/valsartan", f(Apto, "estable", "Comprimido sólido oral estable: apto.")),
    ("losartan", f(Apto, "estable", "Comprimido sólido oral estable: apto.")),
    ("furosemida", f(Apto, "estable", "Comprimido sólido oral estable: apto.")),
    ("gliclazida", f(Apto, "estable", "Comprimido sólido oral estable: apto.")),
    ("sertralina", f(Apto, "estable", "Comprimido sólido oral estable: apto.")),
    ("lorazepam", f(Apto, "estable", "Comprimido sólido oral: apto (estupefaciente/psicótropo: registro aparte).")),
];

/// Alias marca/variante → clave del dataset (en el orden del TS).
pub const ALIAS_SPD: &[(&str, &str)] = &[
    ("sintrom", "acenocumarol"),
    ("aldocumar", "warfarina"),
    ("eutirox", "levotiroxina"),
    ("levothroid", "levotiroxina"),
    ("adiro", "acido acetilsalicilico"),
    ("aas", "acido acetilsalicilico"),
    ("cafinitrina", "nitroglicerina"),
    ("vernies", "nitroglicerina"),
    ("solinitrina", "nitroglicerina"),
    ("fosamax", "alendronato"),
    ("losec", "omeprazol"),
    ("omapren", "omeprazol"),
    ("dianben", "metformina"),
    ("zarator", "atorvastatina"),
    ("cardyl", "atorvastatina"),
    ("orfidal", "lorazepam"),
    ("idalprem", "lorazepam"),
    ("plenur", "litio"),
    ("carbonato de litio", "litio"),
    ("metotrexato oral", "metotrexato"),
];

/// Alias más cortos que esto sólo casan EXACTOS (ver `buscar_en_dataset`).
const LONGITUD_MIN_SUBCADENA: usize = 4;

fn dato(clave: &str) -> Option<&'static FichaPA> {
    DATOS_SPD.iter().find(|(k, _)| *k == clave).map(|(_, d)| d)
}

fn alias(clave: &str) -> Option<&'static str> {
    ALIAS_SPD.iter().find(|(a, _)| *a == clave).map(|(_, k)| *k)
}

fn ficha(clave: &str) -> Clasificacion {
    let d = dato(clave).expect("clave del dataset");
    Clasificacion {
        estado: d.estado,
        categoria: d.categoria.to_string(),
        motivo: d.motivo.to_string(),
        fuente: FUENTE_DATASET.to_string(),
        decide_por: DecidePor::Motor,
    }
}

/// Clasifica por palabras clave de FORMA farmacéutica. `None` si ninguna regla casa: NO significa «apto».
pub fn clasificar_por_forma(texto_libre: &str) -> Option<Clasificacion> {
    let n = normalizar(Some(texto_libre));
    if n.is_empty() {
        return None;
    }
    formas_no_aptas()
        .iter()
        .find(|r| r.pat.is_match(&n))
        .map(|r| Clasificacion {
            estado: r.estado.unwrap_or(EstadoAptitud::NoApto),
            categoria: "forma".to_string(),
            motivo: r.motivo.to_string(),
            fuente: FUENTE_FORMA.to_string(),
            decide_por: DecidePor::Motor,
        })
}

/// Busca en el dataset: exacto primero; por subcadena gana la clave más larga (a igualdad, la primera); los alias
/// de menos de 4 letras sólo casan exactos.
fn buscar_en_dataset(texto: &str) -> Option<Clasificacion> {
    let n = normalizar(Some(texto));
    if n.is_empty() {
        return None;
    }
    if dato(&n).is_some() {
        return Some(ficha(&n));
    }
    if let Some(k) = alias(&n) {
        if dato(k).is_some() {
            return Some(ficha(k));
        }
    }
    let mut mejor: Option<&str> = None;
    for (k, _) in DATOS_SPD {
        if n.contains(k) && mejor.is_none_or(|m| longitud_js(k) > longitud_js(m)) {
            mejor = Some(k);
        }
    }
    if let Some(m) = mejor {
        return Some(ficha(m));
    }
    for (a, k) in ALIAS_SPD {
        if longitud_js(a) >= LONGITUD_MIN_SUBCADENA && n.contains(a) {
            return Some(ficha(k));
        }
    }
    None
}

fn gravedad(e: EstadoAptitud) -> u8 {
    match e {
        EstadoAptitud::Apto => 0,
        EstadoAptitud::Precaucion => 1,
        EstadoAptitud::NoApto => 2,
    }
}

fn re_empieza_letra() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"^\p{L}").expect("regex"))
}

fn re_cuatro_letras() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"\p{L}{4,}").expect("regex"))
}

/// Componentes de un medicamento combinado: trozos separados por «/» o «+» que empiezan por letra y tienen 4 letras
/// seguidas. Un trozo que empieza por cifra es continuación de una dosis («850/1000 mg») y no cuenta.
fn componentes(texto: &str) -> Vec<&str> {
    texto
        .split(['/', '+'])
        .map(trim_js)
        .filter(|t| re_empieza_letra().is_match(t) && re_cuatro_letras().is_match(t))
        .collect()
}

/// Clasifica un medicamento para SPD. Orden (⚠️ importa): 1) forma de CIMA; 2) forma en el nombre; 3) dataset por
/// principio activo; 4) dataset por nombre. Si nada decide, `None` → decide el farmacéutico.
pub fn clasificar_medicamento(entrada: Option<&EntradaMedicamento>) -> Option<Clasificacion> {
    let vacia = EntradaMedicamento::default();
    let e = entrada.unwrap_or(&vacia);
    let nombre = e.nombre.as_deref().unwrap_or("");
    let forma = e.forma_farmaceutica.as_deref().unwrap_or("");
    let pa = e.principio_activo.as_deref().unwrap_or("");
    if let Some(c) = clasificar_por_forma(forma).or_else(|| clasificar_por_forma(nombre)) {
        return Some(c);
    }
    // ⚠️ Combinaciones: si algún componente no está en el dataset NO se hereda la ficha del que sí está.
    for texto in [pa, nombre] {
        let comp = componentes(texto);
        if comp.len() >= 2 {
            let fichas: Vec<Option<Clasificacion>> =
                comp.iter().map(|c| buscar_en_dataset(c)).collect();
            if fichas.iter().any(Option::is_none) {
                return None;
            }
            return fichas.into_iter().flatten().reduce(|a, b| {
                if gravedad(b.estado) > gravedad(a.estado) {
                    b
                } else {
                    a
                }
            });
        }
    }
    buscar_en_dataset(pa).or_else(|| buscar_en_dataset(nombre))
}

// ─── Idoneidad del paciente ──────────────────────────────────────────────────

/// `number | string` del TS.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum NumeroOTexto {
    Numero(f64),
    Texto(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Olvidos {
    Nunca,
    Aveces,
    Frecuente,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Autonomia {
    Autonomo,
    Ayuda,
    Dependiente,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PacienteSPD {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub num_farmacos: Option<NumeroOTexto>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tomas_dia: Option<NumeroOTexto>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub olvidos: Option<Olvidos>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub autonomia: Option<Autonomia>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub deterioro_cognitivo: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dificultad_manipulacion: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pauta_compleja: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vive_solo: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub varios_prescriptores: Option<bool>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NivelIdoneidad {
    Alta,
    Media,
    Baja,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Idoneidad {
    pub puntuacion: i64,
    pub nivel: NivelIdoneidad,
    pub recomendacion: String,
    pub factores: Vec<String>,
    pub decide_por: DecidePor,
}

/// `parseInt(texto, 10)` de JavaScript: `None` = NaN.
fn parse_int_js(texto: &str) -> Option<f64> {
    let t = texto.trim_start_matches(es_espacio_js);
    let (signo, resto) = match t.as_bytes().first() {
        Some(b'-') => (-1.0, &t[1..]),
        Some(b'+') => (1.0, &t[1..]),
        _ => (1.0, t),
    };
    let digitos: String = resto.chars().take_while(char::is_ascii_digit).collect();
    if digitos.is_empty() {
        return None;
    }
    digitos.parse::<f64>().ok().map(|v| signo * v)
}

/// `String(numero)` de JavaScript sólo en lo que importa a `parseInt`: fuera de [1e-6, 1e21) usa notación
/// exponencial («1e+21», «1.5e-7»), y `parseInt` lee sólo su primera cifra.
fn parse_int_de_numero(v: f64) -> Option<f64> {
    if !v.is_finite() {
        return None;
    }
    let a = v.abs();
    if a == 0.0 {
        return Some(0.0);
    }
    if !(1e-6..1e21).contains(&a) {
        let exp = format!("{a:e}");
        let cifra = exp.chars().next().and_then(|c| c.to_digit(10))? as f64;
        return Some(v.signum() * cifra);
    }
    Some(v.trunc())
}

/// `parseInt(String(v ?? ''), 10) || 0`.
fn entero(v: Option<&NumeroOTexto>) -> f64 {
    let n = match v {
        None => None,
        Some(NumeroOTexto::Numero(x)) => parse_int_de_numero(*x),
        Some(NumeroOTexto::Texto(s)) => parse_int_js(s),
    };
    match n {
        Some(x) if x != 0.0 && !x.is_nan() => x,
        _ => 0.0,
    }
}

/// Puntúa si un paciente es candidato a SPD. Orientación para la entrevista, no una decisión.
pub fn evaluar_idoneidad(paciente: Option<&PacienteSPD>) -> Idoneidad {
    let vacio = PacienteSPD::default();
    let p = paciente.unwrap_or(&vacio);
    let mut pts: i64 = 0;
    let mut factores: Vec<String> = Vec::new();
    let mut sumar = |n: i64, texto: &str| {
        pts += n;
        factores.push(texto.to_string());
    };
    let nf = entero(p.num_farmacos.as_ref());
    let td = entero(p.tomas_dia.as_ref());

    if nf >= 10.0 {
        sumar(3, "Polimedicación elevada (≥10 fármacos).");
    } else if nf >= 5.0 {
        sumar(2, "Polimedicación (≥5 fármacos).");
    } else if nf >= 3.0 {
        sumar(1, "Varios medicamentos crónicos.");
    }

    if td >= 4.0 {
        sumar(2, "Muchas tomas diarias (≥4).");
    } else if td >= 3.0 {
        sumar(1, "3 o más tomas al día.");
    }

    match p.olvidos {
        Some(Olvidos::Frecuente) => sumar(3, "Olvidos frecuentes de la medicación."),
        Some(Olvidos::Aveces) => sumar(1, "Olvidos ocasionales."),
        _ => {}
    }

    match p.autonomia {
        Some(Autonomia::Dependiente) => sumar(2, "Dependiente para gestionar su medicación."),
        Some(Autonomia::Ayuda) => sumar(1, "Necesita ayuda para gestionar la medicación."),
        _ => {}
    }

    if p.deterioro_cognitivo == Some(true) {
        sumar(2, "Deterioro cognitivo con dificultad para la toma.");
    }
    if p.dificultad_manipulacion == Some(true) {
        sumar(
            1,
            "Dificultad para manipular o ver la medicación (prensil/visual).",
        );
    }
    if p.pauta_compleja == Some(true) {
        sumar(1, "Pauta posológica compleja.");
    }
    if p.vive_solo == Some(true) {
        sumar(1, "Vive solo/a, sin apoyo continuo.");
    }
    if p.varios_prescriptores == Some(true) {
        sumar(1, "Varios médicos prescriptores (riesgo de duplicidades).");
    }

    let (nivel, recomendacion) = if pts >= 6 {
        (NivelIdoneidad::Alta, "Candidato/a claro/a al SPD. El reacondicionamiento puede mejorar mucho la adherencia y la seguridad. Ofrece el servicio y valora la revisión del tratamiento.")
    } else if pts >= 3 {
        (NivelIdoneidad::Media, "Perfil a valorar. El SPD puede aportar beneficio; conviene una entrevista para confirmar adherencia y autonomía antes de iniciarlo.")
    } else {
        (NivelIdoneidad::Baja, "Prioridad baja por ahora. El paciente parece gestionar bien su medicación; reevalúa si cambian sus circunstancias o su número de fármacos.")
    };
    Idoneidad {
        puntuacion: pts,
        nivel,
        recomendacion: recomendacion.to_string(),
        factores,
        decide_por: DecidePor::Motor,
    }
}
