//! Catálogo local de medicamentos (port de `clinica/medicamentos.ts`). La descripción física y la aptitud para SPD
//! las PROPONE el programa y las CONFIRMA un farmacéutico (o el titular).

use rusqlite::{params, Row};
use serde_json::{json, Value};
use spd_dominio::aptitud_spd::{clasificar_medicamento, normalizar, EntradaMedicamento};
use spd_dominio::descripcion_fisica::analizar_descripcion;
use spd_dominio::gs1::normalizar_cn;
use spd_dominio::js::{es_espacio_js, longitud_js, trim_js};

use super::comun::*;
use crate::bd::Bd;
use crate::contexto::{Contexto, DatosAuditoria};
use crate::contrato::{
    AnalisisFichaTecnica, AtcEntrada, DescripcionEstado, MedicamentoDto, MedicamentoParcial,
    NivelAtc, NombreGrupoAtc, PropuestaTratamiento, SpdAptitud,
};
use crate::error::{ErrorSpd, ResultadoSpd};
use spd_dominio::alergias_atc::{leer_lista_atc, normalizar_codigo_atc};

// ───────────────────── Principios activos (JSON en la base, texto en el DTO) ─────────────────────

/// `leerPrincipios`: lista JSON de objetos con `nombre` de texto, o `None` (texto libre).
fn leer_principios(raw: Option<&str>) -> Option<Vec<serde_json::Map<String, Value>>> {
    let raw = raw?;
    if trim_js(raw).is_empty() {
        return None;
    }
    let j: Value = serde_json::from_str(raw).ok()?;
    let l = j.as_array()?;
    let mut out = Vec::new();
    for x in l {
        let o = x.as_object()?;
        if !o.get("nombre").is_some_and(Value::is_string) {
            return None;
        }
        out.push(o.clone());
    }
    Some(out)
}

/// `String(x)` de un valor JSON.
fn cadena_js(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Number(n) => num_js(n.as_f64().unwrap_or(f64::NAN)),
        Value::Bool(b) => b.to_string(),
        Value::Null => "null".into(),
        Value::Array(_) => "".into(),
        Value::Object(_) => "[object Object]".into(),
    }
}

/// «metformina 850 mg + sitagliptina 50 mg» a partir de lo guardado.
pub fn principios_a_texto(raw: Option<&str>) -> Option<String> {
    let r = raw?;
    if trim_js(r).is_empty() {
        return None;
    }
    let Some(l) = leer_principios(raw) else {
        return Some(r.to_string());
    };
    Some(
        l.iter()
            .map(|p| {
                ["nombre", "cantidad", "unidad"]
                    .iter()
                    .filter_map(|k| p.get(*k))
                    .filter(|v| !v.is_null() && v.as_str() != Some(""))
                    .map(cadena_js)
                    .collect::<Vec<_>>()
                    .join(" ")
            })
            .collect::<Vec<_>>()
            .join(" + "),
    )
}

/// Principio activo (y dosis, sólo si TODOS los principios la traen como dato) para rellenar un tratamiento. De un texto
/// libre no se separa la dosis: va tal cual y el farmacéutico la mira.
pub fn propuesta_tratamiento(raw: Option<&str>) -> Option<PropuestaTratamiento> {
    let texto = |p: &serde_json::Map<String, Value>, k: &str| {
        p.get(k)
            .filter(|v| !v.is_null())
            .map(cadena_js)
            .map(|x| trim_js(&x).to_string())
            .filter(|x| !x.is_empty())
    };
    let l = match leer_principios(raw) {
        Some(l) if !l.is_empty() => l,
        _ => {
            let t = trim_js(raw?);
            return (!t.is_empty() && !t.starts_with('[')).then(|| PropuestaTratamiento {
                principio_activo: t.to_string(),
                dosis_texto: None,
            });
        }
    };
    let nombres: Option<Vec<String>> = l.iter().map(|p| texto(p, "nombre")).collect();
    let dosis: Option<Vec<String>> = l
        .iter()
        .map(|p| Some(format!("{} {}", texto(p, "cantidad")?, texto(p, "unidad")?)))
        .collect();
    Some(PropuestaTratamiento {
        principio_activo: nombres?.join(" + "),
        dosis_texto: dosis.map(|d| d.join(" + ")),
    })
}

/// Parte `s` por `\s*(?:sep1|sep2|…)\s*` (la `split` de JS con esa expresión).
fn partir_js(s: &str, seps: &[&str]) -> Vec<String> {
    let cs: Vec<(usize, char)> = s.char_indices().collect();
    let mut trozos = Vec::new();
    let mut inicio = 0usize;
    let mut i = 0usize;
    while i < cs.len() {
        // Espacios greedy desde i; luego se retrocede hasta encontrar un separador.
        let mut j = i;
        while j < cs.len() && es_espacio_js(cs[j].1) {
            j += 1;
        }
        let mut encontrado = None;
        let mut k = j as isize;
        while k >= i as isize {
            let pos = if (k as usize) < cs.len() {
                cs[k as usize].0
            } else {
                s.len()
            };
            if let Some(sep) = seps.iter().find(|sep| s[pos..].starts_with(**sep)) {
                let mut fin = pos + sep.len();
                while let Some(c) = s[fin..].chars().next().filter(|c| es_espacio_js(*c)) {
                    fin += c.len_utf8();
                }
                encontrado = Some(fin);
                break;
            }
            k -= 1;
        }
        if let Some(fin) = encontrado {
            trozos.push(s[inicio..cs[i].0].to_string());
            inicio = fin;
            i = cs.iter().position(|(p, _)| *p >= fin).unwrap_or(cs.len());
        } else {
            i += 1;
        }
    }
    trozos.push(s[inicio..].to_string());
    trozos
}

/// Nombres (sin dosis) de los principios activos guardados.
pub fn nombres_principios(raw: Option<&str>) -> Vec<String> {
    if let Some(l) = leer_principios(raw) {
        return l
            .iter()
            .filter_map(|p| p.get("nombre").and_then(Value::as_str).map(str::to_string))
            .collect();
    }
    match raw {
        Some(r) if !trim_js(r).is_empty() => partir_js(r, &["+", "/", " y "])
            .into_iter()
            .filter(|x| !x.is_empty())
            .collect(),
        _ => Vec::new(),
    }
}

fn texto_a_principios(t: Option<String>) -> Option<String> {
    let t = t?;
    if leer_principios(Some(&t)).is_some() {
        return Some(t);
    }
    Some(json!([{ "nombre": t }]).to_string())
}

// ───────────────────── Vocabulario cerrado de color y forma ─────────────────────

fn norm_lista(s: &str) -> String {
    partir_js(&normalizar(Some(s)), &[",", ";", " y "]).join(", ")
}

/// Color canónico (minúscula, vocabulario de descripcion-fisica) o error.
pub fn color_canonico(entrada: &str) -> ResultadoSpd<String> {
    let t = trim_js(entrada).to_lowercase();
    let a = analizar_descripcion(Some(&t));
    let canon = a.colores.join(", ");
    if !canon.is_empty()
        && (norm_lista(&canon) == norm_lista(&t)
            || (a.colores.len() == 1 && !t.chars().any(es_espacio_js)))
    {
        return Ok(canon);
    }
    Err(invalido(format!("Color no reconocido: «{}». Usa los colores de la lista (blanco, amarillo, rojo, azul, verde, rosa, marrón…).", trim_js(entrada))))
}

/// Forma canónica (vocabulario de descripcion-fisica) o error.
pub fn forma_canonica(entrada: &str) -> ResultadoSpd<String> {
    let t = trim_js(entrada).to_lowercase();
    let a = analizar_descripcion(Some(&t));
    let canon = a.forma.clone().unwrap_or_default();
    if !canon.is_empty()
        && (norm_lista(&canon) == norm_lista(&t)
            || (!t.chars().any(|c| es_espacio_js(c) || c == ',') && !canon.contains(',')))
    {
        return Ok(canon);
    }
    Err(invalido(format!("Forma no reconocida: «{}». Usa las formas de la lista (redondo, oblongo, ovalado, biconvexo…).", trim_js(entrada))))
}

// ───────────────────────────── Filas ↔ DTO ─────────────────────────────

pub fn aptitud_desde(s: Option<&str>) -> Option<SpdAptitud> {
    match s? {
        "apto" => Some(SpdAptitud::Apto),
        "precaucion" => Some(SpdAptitud::Precaucion),
        "no_apto" => Some(SpdAptitud::NoApto),
        _ => None,
    }
}

pub fn aptitud_str(a: SpdAptitud) -> &'static str {
    match a {
        SpdAptitud::Apto => "apto",
        SpdAptitud::Precaucion => "precaucion",
        SpdAptitud::NoApto => "no_apto",
    }
}

fn estado_desc_desde(s: &str) -> DescripcionEstado {
    match s {
        "propuesta" => DescripcionEstado::Propuesta,
        "confirmada" => DescripcionEstado::Confirmada,
        _ => DescripcionEstado::SinDatos,
    }
}

/// Columnas de `medicamento` que hacen falta (la fila cruda, para `guardarMedicamento`).
#[derive(Debug, Clone, Default)]
struct FilaMed {
    nombre: String,
    nregistro: Option<String>,
    principios_activos: Option<String>,
    laboratorio: Option<String>,
    forma_farmaceutica: Option<String>,
    unidades_envase: Option<f64>,
    receta: Option<f64>,
    estupefaciente: Option<f64>,
    psicotropo: Option<f64>,
    descripcion_fisica: Option<String>,
    color: Option<String>,
    forma: Option<String>,
    marcas_grabado: Option<String>,
    ranurado: Option<f64>,
    descripcion_confirmada_por: Option<i64>,
    descripcion_confirmada_en: Option<String>,
    spd_aptitud: Option<String>,
    spd_motivo: Option<String>,
    spd_decidido_por: Option<i64>,
    url_ficha_tecnica: Option<String>,
    url_prospecto: Option<String>,
    creado_manual: Option<f64>,
    descripcion_estado: String,
}

fn fila_med(r: &Row<'_>) -> rusqlite::Result<FilaMed> {
    Ok(FilaMed {
        nombre: r.get("nombre")?,
        nregistro: r.get("nregistro")?,
        principios_activos: r.get("principios_activos")?,
        laboratorio: r.get("laboratorio")?,
        forma_farmaceutica: r.get("forma_farmaceutica")?,
        unidades_envase: r.get("unidades_envase")?,
        receta: r.get("receta")?,
        estupefaciente: r.get("estupefaciente")?,
        psicotropo: r.get("psicotropo")?,
        descripcion_fisica: r.get("descripcion_fisica")?,
        color: r.get("color")?,
        forma: r.get("forma")?,
        marcas_grabado: r.get("marcas_grabado")?,
        ranurado: r.get("ranurado")?,
        descripcion_confirmada_por: r.get("descripcion_confirmada_por")?,
        descripcion_confirmada_en: r.get("descripcion_confirmada_en")?,
        spd_aptitud: r.get("spd_aptitud")?,
        spd_motivo: r.get("spd_motivo")?,
        spd_decidido_por: r.get("spd_decidido_por")?,
        url_ficha_tecnica: r.get("url_ficha_tecnica")?,
        url_prospecto: r.get("url_prospecto")?,
        creado_manual: r.get("creado_manual")?,
        descripcion_estado: r.get("descripcion_estado")?,
    })
}

pub fn medicamento_dto(r: &Row<'_>) -> rusqlite::Result<MedicamentoDto> {
    let cn: String = r.get("cn")?;
    let f = fila_med(r)?;
    let b = |x: Option<f64>| x == Some(1.0);
    Ok(MedicamentoDto {
        cn,
        nombre: f.nombre,
        nregistro: f.nregistro,
        principios_activos: principios_a_texto(f.principios_activos.as_deref()),
        propuesta_tratamiento: propuesta_tratamiento(f.principios_activos.as_deref()),
        laboratorio: f.laboratorio,
        forma_farmaceutica: f.forma_farmaceutica,
        unidades_envase: f.unidades_envase,
        receta: f.receta.map(|x| x == 1.0),
        estupefaciente: b(f.estupefaciente),
        psicotropo: b(f.psicotropo),
        descripcion_fisica: f.descripcion_fisica,
        color: f.color,
        forma: f.forma,
        marcas_grabado: f.marcas_grabado,
        ranurado: f.ranurado.map(|x| x == 1.0),
        descripcion_estado: estado_desc_desde(&f.descripcion_estado),
        spd_aptitud: aptitud_desde(f.spd_aptitud.as_deref()),
        spd_motivo: f.spd_motivo,
        url_ficha_tecnica: f.url_ficha_tecnica,
        url_prospecto: f.url_prospecto,
        creado_manual: b(f.creado_manual),
        atc: r.get("atc")?,
        atc_niveles: niveles_de(r.get::<_, Option<String>>("atc_niveles")?.as_deref()),
        atc_origen: r.get("atc_origen")?,
        atc_estado: estado_desc_desde(&r.get::<_, String>("atc_estado")?),
        atc_confirmado_en: r.get("atc_confirmado_en")?,
    })
}

/// Niveles ATC guardados (JSON). Uno que no se entiende se queda fuera: sólo son nombres informativos.
fn niveles_de(raw: Option<&str>) -> Option<Vec<NivelAtc>> {
    let v: Vec<NivelAtc> = serde_json::from_str(raw?).ok()?;
    let v: Vec<NivelAtc> = v
        .into_iter()
        .filter(|n| normalizar_codigo_atc(&n.codigo).as_deref() == Some(n.codigo.as_str()))
        .collect();
    (!v.is_empty()).then_some(v)
}

pub fn leer_medicamento(bd: &Bd, cn: &str) -> ResultadoSpd<Option<MedicamentoDto>> {
    una(
        bd,
        "SELECT * FROM medicamento WHERE cn = ?",
        [cn],
        medicamento_dto,
    )
}

fn cn_obligatorio(v: &str) -> ResultadoSpd<String> {
    normalizar_cn(v).ok_or_else(|| {
        invalido("El código nacional no es válido: debe tener 6 dígitos (con o sin dígito de control) o ser un EAN-13 español.")
    })
}

// ───────────────────────────── Servicios ─────────────────────────────

pub fn buscar_medicamentos(
    ctx: &dyn Contexto,
    texto_busqueda: Option<&str>,
) -> ResultadoSpd<Vec<MedicamentoDto>> {
    exigir_sesion(ctx)?;
    let bd = bd(ctx)?;
    let q = normalizar(texto_busqueda);
    let cn_buscado = texto_busqueda.and_then(normalizar_cn);
    let tokens: Vec<&str> = q.split(' ').filter(|t| !t.is_empty()).collect();
    let filas = todas(
        bd,
        "SELECT * FROM medicamento ORDER BY nombre COLLATE NOCASE, cn",
        [],
        |r| {
            Ok((
                medicamento_dto(r)?,
                r.get::<_, Option<String>>("principios_activos")?,
            ))
        },
    )?;
    let mut out = Vec::new();
    for (m, pa) in filas {
        let casa = tokens.is_empty() || {
            if cn_buscado.as_deref() == Some(m.cn.as_str()) {
                true
            } else {
                let partes: Vec<String> = [
                    Some(m.nombre.clone()),
                    principios_a_texto(pa.as_deref()),
                    m.laboratorio.clone(),
                    Some(m.cn.clone()),
                ]
                .into_iter()
                .flatten()
                .filter(|s| !s.is_empty())
                .collect();
                let pajar = normalizar(Some(&partes.join(" ")));
                tokens.iter().all(|t| pajar.contains(t))
            }
        };
        if casa {
            out.push(m);
        }
        if out.len() >= 100 {
            break;
        }
    }
    Ok(out)
}

pub fn obtener_medicamento(ctx: &dyn Contexto, cn: &str) -> ResultadoSpd<Option<MedicamentoDto>> {
    exigir_sesion(ctx)?;
    let bd = bd(ctx)?;
    leer_medicamento(bd, &cn_obligatorio(cn)?)
}

pub fn analizar_ficha_tecnica(
    ctx: &dyn Contexto,
    texto_seccion3: &str,
    nombre: Option<&str>,
    forma_farmaceutica: Option<&str>,
) -> ResultadoSpd<AnalisisFichaTecnica> {
    exigir_sesion(ctx)?;
    if longitud_js(texto_seccion3) > 20000 {
        return Err(invalido("El texto de la ficha técnica es demasiado largo."));
    }
    let descripcion = analizar_descripcion(Some(texto_seccion3));
    let aptitud = clasificar_medicamento(Some(&EntradaMedicamento {
        nombre: nombre.filter(|s| !s.is_empty()).map(str::to_string),
        forma_farmaceutica: forma_farmaceutica
            .filter(|s| !s.is_empty())
            .map(str::to_string),
        principio_activo: None,
    }));
    Ok(AnalisisFichaTecnica {
        descripcion,
        aptitud,
    })
}

/// SQL de fichas de medicamento sin confirmar que están en uso (también lo usa el panel).
pub const SQL_FICHAS_INCOMPLETAS: &str = "SELECT m.* FROM medicamento m WHERE m.descripcion_estado <> 'confirmada' AND (
         EXISTS (SELECT 1 FROM envase e JOIN paciente p ON p.id = e.paciente_id
                  WHERE e.cn = m.cn AND e.estado = 'en_uso' AND p.estado IN ('activo','pausado'))
         OR EXISTS (SELECT 1 FROM tratamiento t JOIN paciente p ON p.id = t.paciente_id
                  WHERE t.cn_preferente = m.cn AND t.finalizado_en IS NULL AND p.estado IN ('activo','pausado')))
       ORDER BY m.nombre COLLATE NOCASE, m.cn";

pub fn fichas_incompletas(ctx: &dyn Contexto) -> ResultadoSpd<Vec<MedicamentoDto>> {
    exigir_sesion(ctx)?;
    todas(bd(ctx)?, SQL_FICHAS_INCOMPLETAS, [], medicamento_dto)
}

pub fn guardar_medicamento(
    ctx: &dyn Contexto,
    m: &MedicamentoParcial,
    confirmar_descripcion: bool,
) -> ResultadoSpd<MedicamentoDto> {
    let u = exigir_sesion(ctx)?;
    let bd = bd(ctx)?;
    let dto = bd.transaccion(|bd| -> ResultadoSpd<MedicamentoDto> {
        // Confirmar la descripción es una firma: sólo farmacéutico o titular, antes de tocar nada.
        if confirmar_descripcion && !puede_confirmar(&u) {
            return Err(ErrorSpd::new("Sólo un farmacéutico o el titular puede confirmar la descripción física.", COD_SIN_PERMISO));
        }
        let cn = cn_obligatorio(&m.cn)?;
        let nombre = texto_obligatorio(Some(&m.nombre), "el nombre del medicamento", 250)?;
        let previo = una(bd, "SELECT * FROM medicamento WHERE cn = ?", [&cn], fila_med)?;
        let antes = leer_medicamento(bd, &cn)?;
        let p = previo.clone().unwrap_or_default();
        let hay_previo = previo.is_some();

        // Datos generales
        let unidades_envase = match m.unidades_envase {
            None => p.unidades_envase,
            Some(None) => None,
            Some(Some(v)) => {
                if !v.is_finite() || v <= 0.0 || (v * 4.0 - (v * 4.0 + 0.5).floor()).abs() > 1e-9 {
                    return Err(invalido("Las unidades del envase deben ser mayores que cero y múltiplo de 0,25."));
                }
                Some(v)
            }
        };
        let receta: Option<f64> = match m.receta {
            None => p.receta,
            Some(None) => None,
            Some(Some(b)) => Some(bool_db(b) as f64),
        };
        let elegir_texto = |v: &Option<Option<String>>, actual: Option<String>, campo: &str, max: usize| -> ResultadoSpd<Option<String>> {
            match v {
                None => Ok(actual),
                Some(x) => texto(x.as_deref(), campo, max),
            }
        };
        let nregistro = elegir_texto(&m.nregistro, p.nregistro.clone(), "nº de registro", 40)?;
        let principios = match &m.principios_activos {
            None => p.principios_activos.clone(),
            // La pantalla devuelve el texto que se le enseñó: si es el mismo, se conserva el dato con sus partes
            // (cantidad y unidad por separado), que es lo que se compara al sustituir un medicamento.
            Some(x) if *x == principios_a_texto(p.principios_activos.as_deref()) => p.principios_activos.clone(),
            Some(x) => texto_a_principios(texto(x.as_deref(), "principios activos", 500)?),
        };
        let laboratorio = elegir_texto(&m.laboratorio, p.laboratorio.clone(), "laboratorio", 150)?;
        let forma = elegir_texto(&m.forma_farmaceutica, p.forma_farmaceutica.clone(), "forma farmacéutica", 200)?;
        let estupefaciente = m.estupefaciente.map_or(p.estupefaciente.unwrap_or(0.0), |b| bool_db(b) as f64);
        let psicotropo = m.psicotropo.map_or(p.psicotropo.unwrap_or(0.0), |b| bool_db(b) as f64);
        let url_ft = match &m.url_ficha_tecnica {
            None => p.url_ficha_tecnica.clone(),
            Some(x) => url_http(x.as_deref(), "dirección de la ficha técnica")?,
        };
        let url_pr = match &m.url_prospecto {
            None => p.url_prospecto.clone(),
            Some(x) => url_http(x.as_deref(), "dirección del prospecto")?,
        };
        let creado_manual = m.creado_manual.map_or(if hay_previo { p.creado_manual.unwrap_or(1.0) } else { 1.0 }, |b| bool_db(b) as f64);

        // Descripción física (vocabulario cerrado; el texto libre sólo propone)
        let descripcion_previa = p.descripcion_fisica.clone();
        let descripcion = elegir_texto(&m.descripcion_fisica, descripcion_previa.clone(), "descripción física", 1000)?;
        let texto_cambiado = m.descripcion_fisica.is_some() && descripcion != descripcion_previa;
        let propuesta = match (&descripcion, texto_cambiado) {
            (Some(d), true) if !d.is_empty() => Some(analizar_descripcion(Some(d))),
            _ => None,
        };
        let color = match &m.color {
            Some(None) => None,
            Some(Some(c)) if c.is_empty() => None,
            Some(Some(c)) => Some(color_canonico(&texto_obligatorio(Some(c), "el color", 60)?)?),
            None => match &propuesta {
                Some(pr) if !pr.colores.is_empty() => Some(pr.colores.join(", ")),
                _ => p.color.clone(),
            },
        };
        let forma_fisica = match &m.forma {
            Some(None) => None,
            Some(Some(c)) if c.is_empty() => None,
            Some(Some(c)) => Some(forma_canonica(&texto_obligatorio(Some(c), "la forma", 60)?)?),
            None => match propuesta.as_ref().and_then(|pr| pr.forma.clone()).filter(|f| !f.is_empty()) {
                Some(f) => Some(f),
                None => p.forma.clone(),
            },
        };
        let marcas = match &m.marcas_grabado {
            Some(x) => texto(x.as_deref(), "marcas de grabado", 120)?,
            None => match &propuesta {
                Some(pr) if !pr.marcas.is_empty() => Some(pr.marcas.join(", ")),
                _ => p.marcas_grabado.clone(),
            },
        };
        let ranurado: Option<f64> = match m.ranurado {
            None => p.ranurado,
            Some(None) => None,
            Some(Some(b)) => Some(bool_db(b) as f64),
        };

        let lleno = |s: &Option<String>| s.as_deref().is_some_and(|x| !x.is_empty());
        let hay_descripcion = lleno(&descripcion) || lleno(&color) || lleno(&forma_fisica) || lleno(&marcas);
        let cambio_descripcion = !hay_previo
            || descripcion != descripcion_previa
            || color != p.color
            || forma_fisica != p.forma
            || marcas != p.marcas_grabado
            || ranurado != p.ranurado;

        let estado_desc;
        let mut confirmada_por: Option<i64> = None;
        let mut confirmada_en: Option<String> = None;
        if confirmar_descripcion {
            if !lleno(&color) && !lleno(&forma_fisica) {
                return Err(invalido("No hay descripción que confirmar: indica al menos el color o la forma."));
            }
            estado_desc = "confirmada";
            confirmada_por = Some(u.id);
            confirmada_en = Some(ahora_iso(ctx));
        } else if !hay_descripcion {
            estado_desc = "sin_datos";
        } else if hay_previo && p.descripcion_estado == "confirmada" && !cambio_descripcion {
            estado_desc = "confirmada";
            confirmada_por = p.descripcion_confirmada_por;
            confirmada_en = p.descripcion_confirmada_en.clone();
        } else {
            // Un cambio sobre una descripción confirmada obliga a confirmarla otra vez.
            estado_desc = "propuesta";
        }

        // Aptitud para SPD: propuesta del motor; sólo un farmacéutico/titular la fija.
        let pa_texto = principios_a_texto(principios.as_deref()).filter(|s| !s.is_empty());
        let clasif = clasificar_medicamento(Some(&EntradaMedicamento {
            nombre: Some(nombre.clone()),
            forma_farmaceutica: forma.clone().filter(|s| !s.is_empty()),
            principio_activo: pa_texto.map(|_| nombres_principios(principios.as_deref()).join(" + ")),
        }));
        let decidida_por = p.spd_decidido_por;
        let (mut aptitud, mut motivo_apt, mut decidido_por): (Option<String>, Option<String>, Option<i64>) =
            if decidida_por.is_some() {
                (p.spd_aptitud.clone(), p.spd_motivo.clone(), decidida_por)
            } else {
                match &clasif {
                    Some(c) => (
                        serde_json::to_value(c.estado).ok().and_then(|v| v.as_str().map(str::to_string)),
                        Some(c.motivo.clone()),
                        None,
                    ),
                    None => (None, None, None),
                }
            };
        if let Some(Some(entrante)) = m.spd_aptitud {
            let e = aptitud_str(entrante);
            if Some(e) != aptitud.as_deref() && Some(e) != p.spd_aptitud.as_deref() {
                if !puede_confirmar(&u) {
                    return Err(ErrorSpd::new("Sólo un farmacéutico o el titular puede fijar la aptitud para SPD.", COD_SIN_PERMISO));
                }
                let motivo = texto(m.spd_motivo.clone().flatten().as_deref(), "motivo de la aptitud", 500)?;
                let Some(motivo) = motivo else {
                    return Err(invalido("Indica el motivo de la decisión sobre la aptitud para SPD."));
                };
                aptitud = Some(e.to_string());
                motivo_apt = Some(motivo);
                decidido_por = Some(u.id);
            }
        }

        let valores = params![
            nombre, nregistro, principios, laboratorio, forma, unidades_envase, receta, estupefaciente, psicotropo, url_ft, url_pr,
            descripcion, color, forma_fisica, marcas, ranurado, confirmada_por, confirmada_en, aptitud, motivo_apt, decidido_por,
            creado_manual, estado_desc, cn
        ];
        if hay_previo {
            bd.run(
                "UPDATE medicamento SET nombre=?, nregistro=?, principios_activos=?, laboratorio=?, forma_farmaceutica=?, unidades_envase=?, receta=?,
          estupefaciente=?, psicotropo=?, url_ficha_tecnica=?, url_prospecto=?, descripcion_fisica=?, color=?, forma=?, marcas_grabado=?, ranurado=?,
          descripcion_confirmada_por=?, descripcion_confirmada_en=?, spd_aptitud=?, spd_motivo=?, spd_decidido_por=?, creado_manual=?, descripcion_estado=?
          WHERE cn=?",
                valores,
            )?;
        } else {
            bd.run(
                "INSERT INTO medicamento(nombre,nregistro,principios_activos,laboratorio,forma_farmaceutica,unidades_envase,receta,estupefaciente,psicotropo,
          url_ficha_tecnica,url_prospecto,descripcion_fisica,color,forma,marcas_grabado,ranurado,descripcion_confirmada_por,descripcion_confirmada_en,
          spd_aptitud,spd_motivo,spd_decidido_por,creado_manual,descripcion_estado,cn) VALUES (?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)",
                valores,
            )?;
        }
        let despues = leer_medicamento(bd, &cn)?.ok_or_else(|| interno("medicamento"))?;
        ctx.auditar(
            DatosAuditoria::new(if hay_previo { "modificar" } else { "crear" }, "medicamento")
                .con_id(&cn)
                .con_antes(serde_json::to_value(&antes).unwrap_or(Value::Null))
                .con_despues(serde_json::to_value(&despues).unwrap_or(Value::Null)),
        )?;
        if confirmar_descripcion {
            ctx.auditar(
                DatosAuditoria::new("confirmar_descripcion", "medicamento")
                    .con_id(&cn)
                    .con_despues(json!({ "color": color, "forma": forma_fisica, "descripcionFisica": descripcion })),
            )?;
        }
        if decidido_por.is_some() && decidido_por != decidida_por {
            let mut d = DatosAuditoria::new("fijar_aptitud", "medicamento")
                .con_id(&cn)
                .con_antes(json!({ "spdAptitud": antes.as_ref().and_then(|a| a.spd_aptitud).map(aptitud_str) }))
                .con_despues(json!({ "spdAptitud": aptitud }));
            d.motivo = motivo_apt.clone();
            ctx.auditar(d)?;
        }
        Ok(despues)
    })?;
    ctx.persistir();
    Ok(dto)
}

// ───────────────────────────── Código ATC ─────────────────────────────

/// Guarda el código ATC de un medicamento con su FUENTE (`cima` o `manual`). Nada se da por bueno solo: queda
/// «propuesta» hasta que un farmacéutico o el titular lo confirma (`confirmar`), igual que la descripción física. Un
/// cambio sobre un ATC confirmado obliga a confirmarlo otra vez. Todo cambio queda en la auditoría (antes/después).
pub fn guardar_atc_medicamento(
    ctx: &dyn Contexto,
    cn: &str,
    e: &AtcEntrada,
    confirmar: bool,
) -> ResultadoSpd<MedicamentoDto> {
    let u = exigir_sesion(ctx)?;
    let bd = bd(ctx)?;
    let dto = bd.transaccion(|bd| -> ResultadoSpd<MedicamentoDto> {
        if confirmar && !puede_confirmar(&u) {
            return Err(ErrorSpd::new(
                "Sólo un farmacéutico o el titular puede confirmar el código ATC.",
                COD_SIN_PERMISO,
            ));
        }
        let cn = cn_obligatorio(cn)?;
        let antes = leer_medicamento(bd, &cn)?
            .ok_or_else(|| no_encontrado("Ese medicamento no está en el catálogo."))?;
        if e.origen != "cima" && e.origen != "manual" {
            return Err(invalido("El origen del código ATC tiene que ser CIMA o «a mano»."));
        }
        let codigos = leer_lista_atc(e.codigos.as_deref().unwrap_or("")).map_err(invalido)?;
        if codigos.len() > 10 {
            return Err(invalido("Demasiados códigos ATC para un medicamento."));
        }
        let atc = (!codigos.is_empty()).then(|| codigos.join(","));
        // Los nombres de los niveles sólo valen si vienen de CIMA y son de los códigos de este medicamento.
        let niveles: Option<Vec<NivelAtc>> = if atc.is_some() && e.origen == "cima" {
            let mut v = Vec::new();
            for n in e.niveles.iter().flatten().take(20) {
                let Some(c) = normalizar_codigo_atc(&n.codigo) else {
                    return Err(invalido(format!("«{}» no es un código ATC.", n.codigo)));
                };
                if !codigos.iter().any(|x| x.starts_with(&c)) {
                    return Err(invalido(format!(
                        "El nivel {c} no corresponde a los códigos ATC del medicamento."
                    )));
                }
                v.push(NivelAtc {
                    codigo: c,
                    nombre: texto(n.nombre.as_deref(), "nombre del nivel ATC", 200)?,
                    nivel: n.nivel.filter(|x| x.is_finite() && (1.0..=5.0).contains(x)),
                });
            }
            (!v.is_empty()).then_some(v)
        } else {
            None
        };
        let origen = atc.as_ref().map(|_| e.origen.clone());
        let (estado, por, en): (&str, Option<i64>, Option<String>) = if confirmar {
            if atc.is_none() {
                return Err(invalido("No hay código ATC que confirmar."));
            }
            ("confirmada", Some(u.id), Some(ahora_iso(ctx)))
        } else if atc.is_none() {
            ("sin_datos", None, None)
        } else if antes.atc_estado == DescripcionEstado::Confirmada
            && antes.atc == atc
            && antes.atc_origen == origen
        {
            let por: Option<i64> =
                bd.query_row("SELECT atc_confirmado_por FROM medicamento WHERE cn = ?", [&cn], |r| r.get(0))?;
            ("confirmada", por, antes.atc_confirmado_en.clone())
        } else {
            ("propuesta", None, None)
        };
        let niveles_json = niveles
            .as_ref()
            .map(|v| serde_json::to_string(v).unwrap_or_default());
        bd.run(
            "UPDATE medicamento SET atc=?, atc_niveles=?, atc_origen=?, atc_estado=?, atc_confirmado_por=?, atc_confirmado_en=? WHERE cn=?",
            params![atc, niveles_json, origen, estado, por, en, cn],
        )?;
        let despues = leer_medicamento(bd, &cn)?.ok_or_else(|| interno("medicamento"))?;
        let resumen = |m: &MedicamentoDto| {
            json!({ "atc": m.atc, "atcOrigen": m.atc_origen, "atcEstado": m.atc_estado, "atcNiveles": m.atc_niveles })
        };
        ctx.auditar(
            DatosAuditoria::new("modificar_atc", "medicamento")
                .con_id(&cn)
                .con_antes(resumen(&antes))
                .con_despues(resumen(&despues)),
        )?;
        if confirmar {
            ctx.auditar(
                DatosAuditoria::new("confirmar_atc", "medicamento")
                    .con_id(&cn)
                    .con_despues(json!({ "atc": despues.atc, "atcOrigen": despues.atc_origen })),
            )?;
        }
        Ok(despues)
    })?;
    ctx.persistir();
    Ok(dto)
}

/// Nombre de un grupo ATC según CIMA, buscado en lo que CIMA dio para los medicamentos guardados. El programa no
/// tiene nombres propios: si ningún medicamento lo trae, `None` y el farmacéutico lo escribe.
pub fn nombre_grupo_atc(ctx: &dyn Contexto, prefijo: &str) -> ResultadoSpd<Option<NombreGrupoAtc>> {
    exigir_sesion(ctx)?;
    let bd = bd(ctx)?;
    let Some(p) = normalizar_codigo_atc(prefijo) else {
        return Err(invalido(
            "Eso no es un código ATC (letra; letra y dos cifras; y así hasta 7 caracteres, como J01CA04).",
        ));
    };
    nombre_grupo_cima(bd, &p)
}

/// Lo que CIMA dio como nombre del grupo `p` (ya normalizado) en algún medicamento guardado, o `None`.
pub(crate) fn nombre_grupo_cima(bd: &Bd, p: &str) -> ResultadoSpd<Option<NombreGrupoAtc>> {
    let filas = todas(
        bd,
        "SELECT cn, nombre, atc_niveles FROM medicamento WHERE atc_niveles IS NOT NULL AND atc_origen = 'cima' ORDER BY cn",
        [],
        |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, Option<String>>(2)?)),
    )?;
    for (cn, med, raw) in filas {
        for n in niveles_de(raw.as_deref()).unwrap_or_default() {
            if n.codigo == p {
                if let Some(nombre) = n.nombre.filter(|x| !x.is_empty()) {
                    return Ok(Some(NombreGrupoAtc {
                        codigo: p.to_string(),
                        nombre,
                        fuente: "cima".to_string(),
                        cn,
                        medicamento: med,
                    }));
                }
            }
        }
    }
    Ok(None)
}
