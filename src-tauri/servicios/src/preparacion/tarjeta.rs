//! Etiquetas de la TARJETA semanal de una preparación (cabecera, contenido y contenido en A4) y el material de la
//! tarjeta usado en cada preparación.
//!
//! Los datos salen de la preparación tal como quedó (cajas, lotes, caducidades, quién validó) y de la copia del tipo
//! y el lote de la tarjeta que se tomó al crearla (migración 7). Las reglas y el HTML son del dominio
//! (`etiqueta_blister`, `tipo_blister`); aquí sólo se reúnen los datos.
//!
//! Tarjeta sanitaria: se imprime el CIP AUTONÓMICO (el código de la tarjeta que emite la comunidad y que la farmacia
//! lee al dispensar); si no consta, el CIP-SNS; si no consta ninguno, «no consta» (nunca se deja en blanco ni se
//! inventa).

use base64::engine::general_purpose::STANDARD as B64;
use base64::Engine;
use rusqlite::OptionalExtension;
use serde_json::{json, Value};
use spd_dominio::correccion_blister::nota_corrige;
use spd_dominio::disposicion_blister::OpcionesDisposicionParcial;
use spd_dominio::etiqueta_blister::{
    apellidos_nombre, filas_contenido, indice_tarjeta, plantilla_tarjeta, texto_filas_dias,
    tipo_imagen_logo, FilaFuera, MarcaEtiqueta, TomaTarjeta, PLANTILLA_CABECERA,
};
use spd_dominio::etiquetas::renderizar_etiqueta;
use spd_dominio::js::trim_js;
use spd_dominio::tipo_blister::{
    motivo_columnas, motivos_disposicion, normalizar_tipo_blister, TipoBlister,
};

use super::carga::Cargado;
use super::ciclo::{cargado_de, ids_cajas, leer_prep};
use super::util::*;
use super::vistas::aplicar_estado;
use crate::bd::Bd;
use crate::contexto::{Contexto, DatosAuditoria};
use crate::contrato::VistaTarjeta;
use crate::error::{ErrorSpd, ResultadoSpd};

/// Tipo de tarjeta guardado en Ajustes (`None` si no hay o no es válido).
pub fn tipo_en_uso(bd: &Bd) -> ResultadoSpd<Option<TipoBlister>> {
    let v: Option<String> = bd
        .query_row(
            "SELECT valor FROM ajuste WHERE clave = 'tipo_blister'",
            [],
            |r| r.get(0),
        )
        .optional()?;
    Ok(v.and_then(|t| serde_json::from_str::<Value>(&t).ok())
        .and_then(|v| normalizar_tipo_blister(&v)))
}

/// REGLA de los días impresos, al preparar: si la tarjeta en uso trae Lun … Dom impresos y la disposición no es
/// «días fijos de la semana» (o está girada), no se prepara (bloqueo de la evaluación). Ajustes no deja guardarlo;
/// esto es la segunda barrera (por ejemplo, una preparación empezada antes de cambiar de tarjeta).
pub fn motivo_disposicion_tarjeta(
    tipo_json: &Option<String>,
    disp: &OpcionesDisposicionParcial,
) -> Option<String> {
    let tipo = tipo_json
        .as_deref()
        .and_then(|t| serde_json::from_str::<Value>(t).ok())
        .and_then(|v| normalizar_tipo_blister(&v))?;
    let def = spd_dominio::disposicion_blister::DISPOSICION_POR_DEFECTO;
    let motivos = motivos_disposicion(
        &tipo,
        disp.inicio_dia.unwrap_or(def.inicio_dia),
        disp.rotar180.unwrap_or(def.rotar180),
    );
    (!motivos.is_empty()).then(|| {
        format!(
            "{} Cámbialo en Ajustes → Disposición del blíster.",
            motivos.join(" ")
        )
    })
}

/// Disposición con la que se creó la preparación (`None` si es anterior a la migración 7 o no se entiende).
pub fn disposicion_guardada(
    bd: &Bd,
    preparacion_id: i64,
) -> ResultadoSpd<Option<OpcionesDisposicionParcial>> {
    let v: Option<Option<String>> = bd
        .query_row(
            "SELECT disposicion FROM preparacion WHERE id = ?",
            [preparacion_id],
            |r| r.get(0),
        )
        .optional()?;
    Ok(v.flatten()
        .and_then(|t| serde_json::from_str::<OpcionesDisposicionParcial>(&t).ok()))
}

/// Anota en la preparación la disposición con la que se reparte y el tipo y el lote de la tarjeta en uso. Devuelve
/// lo anotado (para la auditoría).
pub fn anotar_material(
    bd: &Bd,
    preparacion_id: i64,
    disp: &OpcionesDisposicionParcial,
) -> ResultadoSpd<Value> {
    let disp_json = serde_json::to_string(disp).map_err(|e| interno(e.to_string()))?;
    bd.run(
        "UPDATE preparacion SET disposicion = ? WHERE id = ?",
        rusqlite::params![disp_json, preparacion_id],
    )?;
    let Some(t) = tipo_en_uso(bd)? else {
        return Ok(json!({ "disposicion": disp }));
    };
    let lote = Some(t.lote_material.clone()).filter(|l| !l.is_empty());
    bd.run(
        "UPDATE preparacion SET blister_tipo = ?, blister_lote = ? WHERE id = ?",
        rusqlite::params![t.nombre, lote, preparacion_id],
    )?;
    Ok(json!({ "disposicion": disp, "tipo": t.nombre, "lote": lote }))
}

/// Logo de la farmacia como data URL (`None` si no hay o no es una imagen admitida).
pub fn logo_data_url(bd: &Bd) -> ResultadoSpd<Option<String>> {
    let b: Option<Option<Vec<u8>>> = bd
        .query_row("SELECT logo FROM farmacia WHERE id = 1", [], |r| r.get(0))
        .optional()?;
    Ok(b.flatten().and_then(|b| {
        tipo_imagen_logo(&b)
            .ok()
            .map(|m| format!("data:{m};base64,{}", B64.encode(&b)))
    }))
}

fn texto(v: &Value) -> String {
    texto_no_vacio(v)
        .map(|s| trim_js(s).to_string())
        .unwrap_or_default()
}

/// «A DEMANDA: Nombre: 1 sobre…» → posología «1 sobre…» y si es «si precisa».
fn posologia_aparte(nombre: &str, texto: &str) -> (String, bool) {
    let mut t = trim_js(texto);
    let sp = t.starts_with("A DEMANDA:");
    if let Some(r) = t.strip_prefix("A DEMANDA:") {
        t = trim_js(r);
    }
    if let Some(r) = t.strip_prefix(nombre) {
        let r = trim_js(r);
        // Sin pauta, detrás del nombre viene directamente la caja o la nota: «Nombre — (lote…) — 5 ml con la cena».
        t = trim_js(r.strip_prefix([':', '—']).unwrap_or(r));
    }
    let sp = sp || t.to_lowercase().contains("si precisa");
    (t.to_string(), sp)
}

fn fuera_de(c: &Cargado) -> Vec<FilaFuera> {
    c.res
        .aparte
        .iter()
        .map(|a| {
            let txt = c
                .aux
                .aparte_textos
                .get(&a.tratamiento_id)
                .cloned()
                .unwrap_or_default();
            let (pos, sp) = posologia_aparte(&a.nombre, &txt);
            FilaFuera {
                medicamento: a.nombre.clone(),
                posologia: pos,
                marcas: if sp || a.ademanda == Some(true) {
                    vec![MarcaEtiqueta::SiPrecisa]
                } else {
                    Vec::new()
                },
            }
        })
        // El medicamento saltado en este blíster sale con «*» y el motivo: quien lo recibe sabe que va aparte.
        .chain(c.res.omitidos.iter().map(|o| FilaFuera {
            medicamento: o.nombre.clone(),
            posologia: format!("No va en el blíster: {}", o.motivo),
            marcas: vec![MarcaEtiqueta::Saltado],
        }))
        .collect()
}

/// Datos de la etiqueta de la tarjeta `indice` (0, 1…) y los problemas propios de la tarjeta.
fn datos_tarjeta(
    bd: &Bd,
    prep: &R,
    c: &Cargado,
    tipo: &TipoBlister,
    indice: usize,
) -> ResultadoSpd<(Value, Vec<String>)> {
    let mut problemas = Vec::new();
    let n = c.res.mapas.len();
    let mapa = c.res.mapas.get(indice).ok_or_else(|| {
        invalido(format!(
            "La preparación tiene {n} tarjeta{}: no hay una número {}.",
            if n == 1 { "" } else { "s" },
            indice + 1
        ))
    })?;
    if let Some(m) = motivo_columnas(tipo, mapa.columnas.len()) {
        problemas.push(m);
    }
    // Columnas en el orden de la tarjeta vista DE FRENTE (desayuno … noche), aunque se llene por detrás.
    let mut columnas = mapa.columnas.clone();
    columnas.sort_by(|a, b| {
        a.orden
            .partial_cmp(&b.orden)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then(a.id.cmp(&b.id))
    });
    let momentos: Vec<i64> = columnas.iter().map(|m| m.id).collect();
    let fechas: Vec<String> = mapa.filas.iter().filter_map(|f| f.fecha.clone()).collect();
    let tomas: Vec<TomaTarjeta> = c
        .res
        .lineas_reparto
        .iter()
        .filter(|l| fechas.contains(&l.fecha))
        .map(|l| TomaTarjeta {
            clave: l.tratamiento_id,
            nombre: l.nombre.clone(),
            fecha: l.fecha.clone(),
            momento_id: l.momento_id,
            unidades: l.unidades,
            lote: l.lote.clone(),
            caducidad: l.caducidad.clone(),
            descripcion: c
                .aux
                .envase(l.envase_id)
                .and_then(|e| e.descripcion.clone()),
            saltado: false,
        })
        .collect();
    let contenido = match filas_contenido(&tomas, &momentos, &fechas) {
        Ok(f) => serde_json::to_value(f).unwrap_or(Value::Null),
        Err(e) => {
            problemas.push(e);
            Value::Null
        }
    };
    // Lo que pide la PAUTA para los días de esta tarjeta (no lo repartido).
    let esperadas: f64 = c
        .res
        .tomas
        .iter()
        .filter(|t| fechas.contains(&t.fecha))
        .map(|t| t.unidades)
        .sum();
    let pac = &c.aux.paciente;
    let tarjeta_sanitaria = ["cip_autonomico", "cip_sns"]
        .iter()
        .map(|k| texto(campo(pac, k)))
        .find(|s| !s.is_empty())
        .unwrap_or_else(|| "no consta".into());
    let validador: Option<String> = match campo(prep, "validado_por").as_i64() {
        Some(id) => bd
            .query_row("SELECT nombre FROM usuario WHERE id = ?", [id], |r| {
                r.get(0)
            })
            .optional()?,
        None => None,
    };
    let f = c.aux.farmacia.as_ref();
    let id = js_num(campo(prep, "id")) as i64;
    let tipo_prep = texto(campo(prep, "blister_tipo"));
    let lote_prep = texto(campo(prep, "blister_lote"));
    if tipo_prep.is_empty() {
        problemas.push("La preparación no tiene anotado el tipo de tarjeta: se creó antes de configurarlo en Ajustes. No se adivina cuál se usó.".into());
    } else if lote_prep.is_empty() {
        problemas.push("La preparación no tiene anotado el lote de la tarjeta: al crearla no había lote en Ajustes → Disposición del blíster.".into());
    }
    let preparado_en = texto(campo(prep, "preparado_en"));
    // Una corrección lo dice junto a su ID, con el ID del blíster al que corrige (el que lleva su tarjeta).
    let propio = if n > 1 {
        format!("{id}-{}", indice + 1)
    } else {
        id.to_string()
    };
    let id_blister = match opt_num(campo(prep, "corrige_preparacion_id")) {
        Some(o) => format!("{propio} · {}", nota_corrige(&(o as i64).to_string())),
        None => propio,
    };
    let datos = json!({
        "farmacia": {
            "nombre": f.map(|f| texto(campo(f, "nombre"))).unwrap_or_default(),
            "telefono": f.map(|f| texto(campo(f, "telefono"))).unwrap_or_default(),
            "logo": logo_data_url(bd)?,
        },
        "paciente": {
            "apellidos_nombre": apellidos_nombre(
                &texto(campo(pac, "nombre")),
                &texto(campo(pac, "apellido1")),
                Some(texto(campo(pac, "apellido2"))).as_deref(),
            ),
            "nombre_completo": c.paciente.nombre_completo,
            "tarjeta_sanitaria": tarjeta_sanitaria,
        },
        "periodo": { "inicio": mapa.desde, "fin": mapa.hasta },
        "preparacion": { "fecha": preparado_en, "id_publico": js_texto(campo(prep, "id_publico")) },
        "val": { "nombre": validador.unwrap_or_default() },
        "blister": {
            "id": id_blister,
            "indice": indice_tarjeta(indice, n),
            "tipo": tipo_prep,
            "lote": lote_prep,
            "filas": texto_filas_dias(&mapa.filas),
            "rotulos": tipo.rotulos_tomas.join("-"),
        },
        "contenido": contenido,
        "fuera": serde_json::to_value(fuera_de(c)).unwrap_or(Value::Null),
        "unidadesEsperadas": esperadas,
    });
    Ok((datos, problemas))
}

/// `vistaEtiquetaTarjeta(preparacionId, plantilla, indice)`: la etiqueta de la tarjeta `indice` con la plantilla
/// `plantilla` (`tarjeta_cabecera`, `tarjeta_contenido` o `contenido_a4`).
pub fn vista_etiqueta_tarjeta(
    ctx: &dyn Contexto,
    id: f64,
    plantilla: &str,
    indice: f64,
) -> ResultadoSpd<VistaTarjeta> {
    if !(indice.is_finite() && indice.fract() == 0.0 && indice >= 0.0) {
        return Err(invalido("La tarjeta indicada no es válida."));
    }
    let u = exigir_sesion(ctx)?;
    let bd = bd(ctx)?;
    let tipo = tipo_en_uso(bd)?.ok_or_else(|| {
        ErrorSpd::new(
            "Antes de imprimir en la tarjeta hay que configurar el tipo de blíster (medidas, rótulos y lote) en Ajustes → Disposición del blíster.",
            "SIN_TIPO_BLISTER",
        )
    })?;
    let z = &tipo.zona_etiqueta;
    let def = plantilla_tarjeta(plantilla, z.ancho_mm, z.alto_mm)
        .ok_or_else(|| invalido("La plantilla de la tarjeta no existe."))?;
    let prep = leer_prep(bd, id)?;
    let c = cargado_de(ctx, bd, &prep, &u)?;
    ctx.auditar(
        DatosAuditoria::new("ver", "preparacion")
            .con_id(js_num(campo(&prep, "id")) as i64)
            .con_motivo(format!("vista de la etiqueta de la tarjeta ({plantilla})")),
    )?;
    let alertas = super::carga::alertas_sobre_cajas(bd, &ids_cajas(&c))?;
    let indice = indice as usize;
    let (mut datos, propios) = datos_tarjeta(bd, &prep, &c, &tipo, indice)?;
    let es_cabecera = plantilla == PLANTILLA_CABECERA;
    if es_cabecera {
        // La cabecera no lleva la tabla de contenido: sus unidades se comprueban en la del contenido.
        if let Some(o) = datos.as_object_mut() {
            o.remove("unidadesEsperadas");
        }
    }
    let r = renderizar_etiqueta(&def, &datos);
    let mut problemas = r.problemas.clone();
    let mut imprimible = r.imprimible && !r.html.is_empty();
    for p in propios.into_iter().chain(alertas) {
        problemas.push(p);
        imprimible = false;
    }
    let html = aplicar_estado(&prep, r.html.clone(), &mut imprimible, &mut problemas);
    Ok(VistaTarjeta {
        html,
        imprimible,
        problemas,
        faltan: r.faltan,
        avisos: r.avisos,
        tarjetas: c.res.mapas.len(),
        indice,
        ancho_mm: def.pagina.ancho_mm,
        alto_mm: def.pagina.alto_mm,
    })
}
