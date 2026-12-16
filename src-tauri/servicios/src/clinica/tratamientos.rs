//! Tratamientos (qué toma el paciente) y sus pautas versionadas (cómo lo toma). Port de `clinica/tratamientos.ts`.
//! El historial de pautas NO se edita: cada cambio es una versión nueva.

use std::collections::{HashMap, HashSet};

use rusqlite::{params, Row};
use serde::Serialize;
use serde_json::{json, Map, Value};
use spd_dominio::calendario_pauta::{
    avisos_pauta, comprobar_continuidad_pauta, pauta_vigente_en, validar_pauta,
};
use spd_dominio::gs1::normalizar_cn;
use spd_dominio::js::{longitud_js, trim_js};
use spd_dominio::tipos::Pauta;

use super::cobertura::cobertura_de_tratamientos;
use super::comun::*;
use super::medicamentos::leer_medicamento;
use super::pautas::{
    cargar_momentos, cargar_pautas, dias_semana_texto, origen_str, patron_str, pauta_a_dominio,
    texto_pauta,
};
use crate::bd::Bd;
use crate::contexto::{Contexto, DatosAuditoria};
use crate::contrato::{
    OrigenPauta, PatronPauta, PautaDto, SpdAptitud, TratamientoDto, TratamientoEntrada,
};
use crate::error::ResultadoSpd;

/// Blíster preparado/validado/entregado que lleva el tratamiento.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BlisterAfectado {
    pub id_publico: String,
    pub estado: String,
    pub fecha_inicio: String,
    pub fecha_fin: String,
}

/// Blísteres preparados/validados/entregados que llevan el tratamiento (en blíster o «aparte») y llegan a `desde` o
/// después.
fn blisteres_afectados(
    bd: &Bd,
    paciente_id: i64,
    tratamiento_id: i64,
    desde: &str,
) -> ResultadoSpd<Vec<BlisterAfectado>> {
    todas(
        bd,
        "SELECT id_publico, estado, fecha_inicio, fecha_fin FROM preparacion p
      WHERE p.paciente_id = ? AND p.estado IN ('preparado','validado','entregado') AND p.fecha_fin >= ?
        AND (EXISTS (SELECT 1 FROM preparacion_linea l WHERE l.preparacion_id = p.id AND l.tratamiento_id = ?)
          OR EXISTS (SELECT 1 FROM preparacion_aparte a WHERE a.preparacion_id = p.id AND a.tratamiento_id = ?))
      ORDER BY p.id",
        params![paciente_id, desde, tratamiento_id, tratamiento_id],
        |r| {
            Ok(BlisterAfectado {
                id_publico: r.get(0)?,
                estado: r.get(1)?,
                fecha_inicio: r.get(2)?,
                fecha_fin: r.get(3)?,
            })
        },
    )
}

#[derive(Debug, Clone)]
struct FilaTrat {
    id: i64,
    paciente_id: i64,
    principio_activo: String,
    dosis_texto: Option<String>,
    cn_preferente: Option<String>,
    indicacion: Option<String>,
    emblistable: bool,
    motivo_no_emblistable: Option<String>,
    nota_farmaceutico: Option<String>,
    creado_en: String,
    finalizado_en: Option<String>,
    motivo_fin: Option<String>,
}

fn fila_trat(r: &Row<'_>) -> rusqlite::Result<FilaTrat> {
    Ok(FilaTrat {
        id: r.get("id")?,
        paciente_id: r.get("paciente_id")?,
        principio_activo: r.get("principio_activo")?,
        dosis_texto: r.get("dosis_texto")?,
        cn_preferente: r.get("cn_preferente")?,
        indicacion: r.get("indicacion")?,
        emblistable: col_verdad(r, "emblistable")?,
        motivo_no_emblistable: r.get("motivo_no_emblistable")?,
        nota_farmaceutico: r.get("nota_farmaceutico")?,
        creado_en: r.get("creado_en")?,
        finalizado_en: r.get("finalizado_en")?,
        motivo_fin: r.get("motivo_fin")?,
    })
}

fn lleno(s: &Option<String>) -> bool {
    s.as_deref().is_some_and(|x| !x.is_empty())
}

fn construir(bd: &Bd, hoy: &str, filas: Vec<FilaTrat>) -> ResultadoSpd<Vec<TratamientoDto>> {
    if filas.is_empty() {
        return Ok(Vec::new());
    }
    let ids: Vec<i64> = filas.iter().map(|f| f.id).collect();
    let mut pautas = cargar_pautas(bd, &ids)?;
    let momentos = cargar_momentos(bd)?;
    let activos: Vec<i64> = filas
        .iter()
        .filter(|f| f.emblistable && !lleno(&f.finalizado_en))
        .map(|f| f.id)
        .collect();
    let cobertura = cobertura_de_tratamientos(bd, hoy, &activos)?;
    let mut out = Vec::new();
    for f in filas {
        let dtos: Vec<PautaDto> = pautas.remove(&f.id).unwrap_or_default();
        let dominio: Vec<Pauta> = dtos.iter().map(pauta_a_dominio).collect();
        let vigente = if dominio.is_empty() {
            None
        } else {
            pauta_vigente_en(&dominio, hoy).map_err(interno)?
        };
        let mut avisos: Vec<String> = Vec::new();
        let texto = if lleno(&f.finalizado_en) {
            "Finalizado".to_string()
        } else if dtos.is_empty() {
            "Sin pauta".to_string()
        } else if let Some(v) = vigente {
            let i = dominio.iter().position(|p| std::ptr::eq(p, v)).unwrap_or(0);
            avisos = avisos_pauta(v, Some(&f.principio_activo));
            texto_pauta(&dtos[i], &momentos)
        } else {
            let mut futuras: Vec<&str> = dominio
                .iter()
                .filter(|p| p.vigente_desde.as_str() > hoy)
                .map(|p| p.vigente_desde.as_str())
                .collect();
            futuras.sort();
            match futuras.first() {
                Some(fu) => format!(
                    "Sin pauta vigente (la siguiente empieza el {})",
                    formato_fecha(fu)
                ),
                None => "Sin pauta vigente".to_string(),
            }
        };
        let c = cobertura.get(&f.id);
        let cobertura_dias = match c {
            Some(c) if f.emblistable && !lleno(&f.finalizado_en) => {
                if c.cajas == 0 && vigente.is_some() {
                    Some(0.0)
                } else {
                    c.dias.map(|d| d as f64)
                }
            }
            _ => None,
        };
        let medicamento = match &f.cn_preferente {
            Some(cn) if !cn.is_empty() => leer_medicamento(bd, cn)?,
            _ => None,
        };
        out.push(TratamientoDto {
            id: f.id,
            paciente_id: f.paciente_id,
            principio_activo: f.principio_activo,
            dosis_texto: f.dosis_texto,
            cn_preferente: f.cn_preferente,
            indicacion: f.indicacion,
            emblistable: f.emblistable,
            motivo_no_emblistable: f.motivo_no_emblistable,
            nota_farmaceutico: f.nota_farmaceutico,
            creado_en: f.creado_en,
            finalizado_en: f.finalizado_en,
            motivo_fin: f.motivo_fin,
            pautas: dtos,
            pauta_vigente_texto: texto,
            cobertura_dias,
            medicamento,
            avisos: Some(avisos),
            blisteres_afectados: None,
        });
    }
    Ok(out)
}

fn leer_tratamiento(ctx: &dyn Contexto, bd: &Bd, id: f64) -> ResultadoSpd<TratamientoDto> {
    let f = una(
        bd,
        "SELECT * FROM tratamiento WHERE id = ?",
        [id],
        fila_trat,
    )?
    .ok_or_else(|| no_encontrado("Tratamiento no encontrado."))?;
    construir(bd, &hoy_iso(ctx), vec![f])?
        .pop()
        .ok_or_else(|| no_encontrado("Tratamiento no encontrado."))
}

fn exigir_paciente_activable(bd: &Bd, id: f64) -> ResultadoSpd<(i64, String)> {
    if !id.is_finite() || id.fract() != 0.0 {
        return Err(invalido("Paciente no válido."));
    }
    una(
        bd,
        "SELECT id, estado FROM paciente WHERE id = ?",
        [id],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?
    .ok_or_else(|| no_encontrado("Paciente no encontrado."))
}

pub fn listar_tratamientos(
    ctx: &dyn Contexto,
    paciente_id: f64,
    incluir_finalizados: bool,
) -> ResultadoSpd<Vec<TratamientoDto>> {
    exigir_sesion(ctx)?;
    let bd = bd(ctx)?;
    let (pid, _) = exigir_paciente_activable(bd, paciente_id)?;
    let filas = todas(
        bd,
        &format!(
            "SELECT * FROM tratamiento WHERE paciente_id = ? {}
        ORDER BY (finalizado_en IS NOT NULL), id",
            if incluir_finalizados {
                ""
            } else {
                "AND finalizado_en IS NULL"
            }
        ),
        [pid],
        fila_trat,
    )?;
    construir(bd, &hoy_iso(ctx), filas)
}

/// Lo que se guarda en la auditoría: sin el historial completo de pautas (ya tiene sus propias entradas).
fn tratamiento_para_auditoria(t: &TratamientoDto) -> Value {
    let mut v = serde_json::to_value(t).unwrap_or(Value::Null);
    if let Some(o) = v.as_object_mut() {
        o.shift_remove("pautas");
        o.shift_remove("medicamento");
    }
    v
}

pub fn guardar_tratamiento(
    ctx: &dyn Contexto,
    t: &TratamientoEntrada,
) -> ResultadoSpd<TratamientoDto> {
    exigir_sesion(ctx)?;
    let bd = bd(ctx)?;
    let dto = bd.transaccion(|bd| -> ResultadoSpd<TratamientoDto> {
        let (pid, estado_pac) = exigir_paciente_activable(bd, t.paciente_id)?;
        let principio = texto_obligatorio(Some(&t.principio_activo), "el principio activo", 200)?;
        let emblistable = t.emblistable;
        let motivo_no = texto(t.motivo_no_emblistable.as_deref(), "motivo de no emblistable", 300)?;
        if !emblistable && motivo_no.is_none() {
            return Err(invalido("Si el tratamiento no es emblistable hay que indicar el motivo."));
        }
        let mut cn: Option<String> = None;
        if let Some(c) = t.cn_preferente.as_deref().filter(|c| !trim_js(c).is_empty()) {
            let n = normalizar_cn(c).ok_or_else(|| invalido("El CN preferente no es válido (6 dígitos)."))?;
            let med = leer_medicamento(bd, &n)?.ok_or_else(|| {
                invalido(format!("El CN {n} no está en el catálogo local: consúltalo en CIMA o dalo de alta antes."))
            })?;
            if emblistable && med.spd_aptitud == Some(SpdAptitud::NoApto) {
                return Err(invalido(format!(
                    "{} figura como NO APTO para SPD ({}). Márcalo como no emblistable indicando el motivo o, si un farmacéutico decide lo contrario, fija su aptitud en la ficha del medicamento.",
                    med.nombre,
                    med.spd_motivo.as_deref().unwrap_or("sin motivo")
                )));
            }
            cn = Some(n);
        }
        let dosis = texto(t.dosis_texto.as_deref(), "dosis", 100)?;
        let indicacion = texto(t.indicacion.as_deref(), "indicación", 300)?;
        let motivo_guardado = if emblistable { None } else { motivo_no };
        let nota = texto(t.nota_farmaceutico.as_deref(), "nota del farmacéutico", 1000)?;
        if let Some(idf) = t.id {
            let antes = leer_tratamiento(ctx, bd, idf)?;
            if antes.paciente_id as f64 != t.paciente_id {
                return Err(invalido("Ese tratamiento pertenece a otro paciente."));
            }
            if lleno(&antes.finalizado_en) {
                return Err(invalido("El tratamiento está finalizado: no se puede modificar."));
            }
            bd.run(
                "UPDATE tratamiento SET principio_activo=?, dosis_texto=?, cn_preferente=?, indicacion=?, emblistable=?, motivo_no_emblistable=?, nota_farmaceutico=? WHERE id=?",
                params![principio, dosis, cn, indicacion, bool_db(emblistable), motivo_guardado, nota, antes.id],
            )?;
            let despues = leer_tratamiento(ctx, bd, idf)?;
            ctx.auditar(
                DatosAuditoria::new("modificar", "tratamiento")
                    .con_id(antes.id)
                    .con_antes(tratamiento_para_auditoria(&antes))
                    .con_despues(tratamiento_para_auditoria(&despues)),
            )?;
            return Ok(despues);
        }
        if estado_pac == "baja" || estado_pac == "fallecido" {
            return Err(invalido(format!("El paciente está en estado «{estado_pac}»: no se pueden añadir tratamientos.")));
        }
        let id = bd
            .run(
                "INSERT INTO tratamiento(paciente_id,principio_activo,dosis_texto,cn_preferente,indicacion,emblistable,motivo_no_emblistable,nota_farmaceutico,creado_en) VALUES (?,?,?,?,?,?,?,?,?)",
                params![pid, principio, dosis, cn, indicacion, bool_db(emblistable), motivo_guardado, nota, ahora_iso(ctx)],
            )?
            .ultimo_id;
        let creado = leer_tratamiento(ctx, bd, id as f64)?;
        ctx.auditar(
            DatosAuditoria::new("crear", "tratamiento")
                .con_id(id)
                .con_despues(tratamiento_para_auditoria(&creado)),
        )?;
        Ok(creado)
    })?;
    ctx.persistir();
    Ok(dto)
}

struct VersionPrevia {
    id: i64,
    version: f64,
    vigente_desde: String,
    vigente_hasta: Option<String>,
}

/// `{ tratamientoId, version, ...pauta, id: idVersion }` con el orden de claves de JS.
fn pauta_para_auditoria(
    tratamiento_id: f64,
    version: f64,
    pauta: &PautaDto,
    id_version: i64,
) -> Value {
    let mut o = Map::new();
    o.insert("tratamientoId".into(), json!(tratamiento_id));
    o.insert("version".into(), json!(version));
    if let Value::Object(p) = serde_json::to_value(pauta).unwrap_or(Value::Null) {
        for (k, v) in p {
            o.insert(k, v);
        }
    }
    o.insert("id".into(), json!(id_version));
    Value::Object(o)
}

pub fn guardar_pauta(
    ctx: &dyn Contexto,
    tratamiento_id: f64,
    pauta_entrada: &PautaDto,
) -> ResultadoSpd<TratamientoDto> {
    let u = exigir_sesion(ctx)?;
    let bd = bd(ctx)?;
    let dto = bd.transaccion(|bd| -> ResultadoSpd<TratamientoDto> {
        let mut pauta = pauta_entrada.clone();
        let trat = una(bd, "SELECT * FROM tratamiento WHERE id = ?", [tratamiento_id], fila_trat)?
            .ok_or_else(|| no_encontrado("Tratamiento no encontrado."))?;
        if lleno(&trat.finalizado_en) {
            return Err(invalido("El tratamiento está finalizado: no se pueden añadir pautas."));
        }
        // Patrón y origen: los valida el tipo (un valor fuera de la lista no llega aquí).
        if !es_fecha_iso(&pauta.vigente_desde) {
            return Err(invalido("La fecha de inicio de la pauta no es válida (AAAA-MM-DD)."));
        }
        let previas_dto = cargar_pautas(bd, &[trat.id])?.remove(&trat.id).unwrap_or_default();
        let previas_dominio: Vec<Pauta> = previas_dto.iter().map(pauta_a_dominio).collect();
        // cada_n_dias y ciclo: la fase NO se adivina. Sin ancla se hereda de la versión anterior del mismo patrón.
        let patron_dom = pauta_a_dominio(&pauta).patron;
        if matches!(pauta.patron, PatronPauta::CadaNDias | PatronPauta::Ciclo) && !lleno(&pauta.fecha_ancla) {
            let anterior = previas_dominio.iter().rev().find(|v| {
                v.patron == patron_dom && v.vigente_desde < pauta.vigente_desde && v.fecha_ancla.is_some()
            });
            if let Some(a) = anterior {
                pauta.fecha_ancla = a.fecha_ancla.clone();
            }
        }
        let dominio = pauta_a_dominio(&pauta);
        let errores = validar_pauta(&dominio);
        if !errores.is_empty() {
            return Err(invalido(format!("Pauta no válida: {}.", errores.join("; "))));
        }
        let rotura = comprobar_continuidad_pauta(&previas_dominio, &dominio).map_err(interno)?;
        if !rotura.is_empty() {
            return Err(invalido(format!(
                "La secuencia de tomas se rompe respecto a la versión anterior (¡riesgo de dosis repetida o fuera de ciclo!): {}",
                rotura.join(" ")
            )));
        }
        let momentos: HashMap<i64, String> = cargar_momentos(bd)?.into_iter().map(|m| (m.id, m.nombre)).collect();
        let activos: HashSet<i64> = todas(bd, "SELECT id FROM momento_toma WHERE activo = 1", [], |r| r.get(0))?
            .into_iter()
            .collect();
        for d in &pauta.dosis {
            let id = (d.momento_id.fract() == 0.0).then_some(d.momento_id as i64);
            let Some(nombre) = id.and_then(|i| momentos.get(&i)) else {
                return Err(invalido(format!("El momento de toma {} no existe.", num_js(d.momento_id))));
            };
            if !id.is_some_and(|i| activos.contains(&i)) {
                return Err(invalido(format!("El momento «{nombre}» está desactivado.")));
            }
        }
        let previas = todas(
            bd,
            "SELECT id, version, vigente_desde, vigente_hasta FROM pauta_version WHERE tratamiento_id = ? ORDER BY version",
            [trat.id],
            |r| {
                Ok(VersionPrevia {
                    id: r.get(0)?,
                    version: r.get(1)?,
                    vigente_desde: r.get(2)?,
                    vigente_hasta: r.get(3)?,
                })
            },
        )?;
        if let Some(posterior) = previas.iter().find(|v| v.vigente_desde > pauta.vigente_desde) {
            return Err(invalido(format!(
                "Ya existe una versión de la pauta que empieza el {}: la nueva debe empezar después de esa fecha.",
                formato_fecha(&posterior.vigente_desde)
            )));
        }
        // Una versión errónea del MISMO día sólo se sustituye con origen «corrección» y su motivo.
        let del_mismo_dia: Vec<&VersionPrevia> = previas.iter().filter(|v| v.vigente_desde == pauta.vigente_desde).collect();
        let motivo_correccion = texto(pauta.origen_detalle.as_deref(), "detalle del origen", 500)?;
        if !del_mismo_dia.is_empty() {
            if pauta.origen != OrigenPauta::Correccion {
                return Err(invalido(format!(
                    "Ya existe una versión de la pauta que empieza el {}: la nueva debe empezar después de esa fecha, o guárdala como corrección (origen «corrección», con el motivo) si la anterior era un error.",
                    formato_fecha(&pauta.vigente_desde)
                )));
            }
            if !motivo_correccion.as_deref().is_some_and(|m| longitud_js(m) >= 5) {
                return Err(invalido("Corregir una pauta del mismo día exige explicar el motivo (mínimo 5 caracteres): queda en el historial y en la auditoría."));
            }
        }
        let version = if previas.is_empty() {
            1.0
        } else {
            previas.iter().map(|v| v.version).fold(f64::NEG_INFINITY, f64::max) + 1.0
        };
        let dia_anterior = sumar_dias(&pauta.vigente_desde, -1)?;
        // Se cierran las versiones anteriores que se solapan: sólo cambia su «vigente_hasta»; patrón y dosis no se tocan.
        for v in &del_mismo_dia {
            // La versión errónea NO se borra: queda en el historial pero deja de aplicarse.
            if v.vigente_hasta.as_deref().is_some_and(|h| h <= v.vigente_desde.as_str()) {
                continue;
            }
            bd.run("UPDATE pauta_version SET vigente_hasta = ? WHERE id = ?", params![v.vigente_desde, v.id])?;
            ctx.auditar(
                DatosAuditoria::new("modificar", "pauta_version")
                    .con_id(v.id)
                    .con_antes(json!({ "vigenteHasta": v.vigente_hasta }))
                    .con_despues(json!({ "vigenteHasta": v.vigente_desde }))
                    .con_motivo(format!(
                        "Corregida por la versión {}: {}",
                        num_js(version),
                        motivo_correccion.as_deref().unwrap_or("null")
                    )),
            )?;
        }
        for v in &previas {
            if del_mismo_dia.iter().any(|d| d.id == v.id) {
                continue;
            }
            if v.vigente_hasta.as_deref().is_none_or(|h| h > dia_anterior.as_str()) {
                bd.run("UPDATE pauta_version SET vigente_hasta = ? WHERE id = ?", params![dia_anterior, v.id])?;
                ctx.auditar(
                    DatosAuditoria::new("modificar", "pauta_version")
                        .con_id(v.id)
                        .con_antes(json!({ "vigenteHasta": v.vigente_hasta }))
                        .con_despues(json!({ "vigenteHasta": dia_anterior }))
                        .con_motivo(format!("Sustituida por la versión {}", num_js(version))),
                )?;
            }
        }
        let dias_semana = match (&pauta.patron, &pauta.dias_semana) {
            (PatronPauta::DiasSemana, Some(d)) => Some(dias_semana_texto(d)),
            _ => None,
        };
        let id_version = bd
            .run(
                "INSERT INTO pauta_version(tratamiento_id,version,vigente_desde,vigente_hasta,patron,dias_semana,cada_n_dias,ciclo_on,ciclo_off,fecha_ancla,instrucciones,origen,origen_detalle,creado_por,creado_en)
         VALUES (?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)",
                params![
                    trat.id,
                    version,
                    pauta.vigente_desde,
                    pauta.vigente_hasta,
                    patron_str(pauta.patron),
                    dias_semana,
                    if pauta.patron == PatronPauta::CadaNDias { pauta.cada_n_dias } else { None },
                    if pauta.patron == PatronPauta::Ciclo { pauta.ciclo_on } else { None },
                    if pauta.patron == PatronPauta::Ciclo { pauta.ciclo_off } else { None },
                    pauta.fecha_ancla,
                    texto(pauta.instrucciones.as_deref(), "instrucciones", 500)?,
                    origen_str(pauta.origen),
                    texto(pauta.origen_detalle.as_deref(), "detalle del origen", 500)?,
                    u.id,
                    ahora_iso(ctx)
                ],
            )?
            .ultimo_id;
        for d in &pauta.dosis {
            bd.run(
                "INSERT INTO pauta_dosis(pauta_version_id,momento_id,unidades) VALUES (?,?,?)",
                params![id_version, d.momento_id as i64, d.unidades],
            )?;
        }
        let mut aud = DatosAuditoria::new("crear", "pauta_version")
            .con_id(id_version)
            .con_despues(pauta_para_auditoria(tratamiento_id, version, &pauta, id_version));
        aud.motivo = texto(pauta.origen_detalle.as_deref(), "detalle", 500)?;
        ctx.auditar(aud)?;

        let mut resultado = leer_tratamiento(ctx, bd, tratamiento_id)?;
        // docs/04 §4.6: los blísteres ya preparados que cubren fechas afectadas se dicen, no se tocan en silencio.
        let afectados = blisteres_afectados(bd, trat.paciente_id, trat.id, &pauta.vigente_desde)?;
        let avisos = resultado.avisos.get_or_insert_with(Vec::new);
        for a in &afectados {
            avisos.push(format!(
                "El blíster {} ({}), del {} al {}, contiene la pauta anterior en las fechas afectadas: rehazlo o da instrucciones al paciente.",
                a.id_publico.chars().take(8).collect::<String>(),
                a.estado,
                formato_fecha(&a.fecha_inicio),
                formato_fecha(&a.fecha_fin)
            ));
        }
        // Una pauta temporal que corta una indefinida deja el tratamiento SIN pauta al terminar: se dice.
        if let Some(hasta) = pauta.vigente_hasta.as_deref().filter(|h| !h.is_empty()) {
            let cerradas: Vec<&VersionPrevia> = previas
                .iter()
                .filter(|v| v.vigente_hasta.as_deref().is_none_or(|h| h > dia_anterior.as_str()))
                .collect();
            if cerradas.iter().any(|v| v.vigente_hasta.is_none()) {
                avisos.push(format!(
                    "Esta pauta es temporal (hasta el {}) y ha CERRADO la pauta anterior, que era indefinida: después de esa fecha el tratamiento queda SIN pauta y no se preparará. Si debe retomarse, añade una pauta nueva que continúe.",
                    formato_fecha(hasta)
                ));
            }
        }
        resultado.blisteres_afectados = Some(afectados.iter().map(|a| serde_json::to_value(a).unwrap_or(Value::Null)).collect());
        Ok(resultado)
    })?;
    ctx.persistir();
    Ok(dto)
}

pub fn finalizar_tratamiento(
    ctx: &dyn Contexto,
    id: f64,
    motivo: Option<&str>,
) -> ResultadoSpd<TratamientoDto> {
    exigir_sesion(ctx)?;
    let bd = bd(ctx)?;
    let dto = bd.transaccion(|bd| -> ResultadoSpd<TratamientoDto> {
        let antes = leer_tratamiento(ctx, bd, id)?;
        let m = texto_obligatorio(motivo, "el motivo", 500)?;
        if lleno(&antes.finalizado_en) {
            return Err(invalido("El tratamiento ya está finalizado."));
        }
        bd.run(
            "UPDATE tratamiento SET finalizado_en = ?, motivo_fin = ? WHERE id = ?",
            params![ahora_iso(ctx), m, antes.id],
        )?;
        let mut despues = leer_tratamiento(ctx, bd, id)?;
        ctx.auditar(
            DatosAuditoria::new("finalizar", "tratamiento")
                .con_id(antes.id)
                .con_antes(tratamiento_para_auditoria(&antes))
                .con_despues(tratamiento_para_auditoria(&despues))
                .con_motivo(m),
        )?;
        // Como guardarPauta: los blísteres ya hechos que aún cubren fechas futuras siguen llevando este medicamento.
        let afectados = blisteres_afectados(bd, antes.paciente_id, antes.id, &hoy_iso(ctx))?;
        let avisos = despues.avisos.get_or_insert_with(Vec::new);
        for a in &afectados {
            avisos.push(format!(
                "El blíster {} ({}), del {} al {}, todavía contiene este medicamento: rehazlo o indica al paciente que no lo tome.",
                a.id_publico.chars().take(8).collect::<String>(),
                a.estado,
                formato_fecha(&a.fecha_inicio),
                formato_fecha(&a.fecha_fin)
            ));
        }
        despues.blisteres_afectados = Some(afectados.iter().map(|a| serde_json::to_value(a).unwrap_or(Value::Null)).collect());
        Ok(despues)
    })?;
    ctx.persistir();
    Ok(dto)
}
