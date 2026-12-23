//! El llenado a medias, guardado en la base cifrada (`guardarLlenado`, `obtenerLlenado`, `retomarLlenado`,
//! `descartarLlenado` y `listarLlenados`). Tabla `llenado_en_curso` (migración 9).
//!
//! Con un blíster físico medio lleno y la pantalla a cero se pondrían dos veces las mismas dosis. Por eso el avance se
//! guarda mientras se llena y se recupera al volver, diciendo quién lo dejó y cuándo. Reglas:
//!
//!  - Un solo llenado abierto por paciente y periodo. Empezar otro encima es un error: antes se retoma o se descarta.
//!  - Cada guardado dice con qué reparto se marcó (su huella). Si no es el de ahora, no se guarda.
//!  - Al volver se compara con el reparto de HOY. Si la pauta, las cajas o la disposición han cambiado, o el blíster ya no
//!    se puede preparar, NO se recuperan las marcas: se dice qué ha cambiado y la persona decide con el blíster delante.
//!  - Marcar preparado, anular o descartar lo CIERRA (con quién, cuándo y por qué); nunca se borra.
//!  - No se audita cada alvéolo (se marca uno por segundo): se auditan el retomarlo y el descartarlo.

use rusqlite::params;
use serde_json::json;
use spd_dominio::caducidad_spd::puede_validar;
use spd_dominio::cambios_blister::motivo_valido;
use spd_dominio::js::trim_js;
use spd_dominio::llenado_guardado::{
    comprobar_avance, explicar_cambios, huella_reparto, tareas_de, TareaLlenado,
};

use super::carga::{cargar_evaluacion, leer_momentos, Cargado, OpcionesCarga};
use super::ciclo::{cambios_de_params, cargado_de, comprobar_params, exigir_preparador, leer_prep};
use super::entrega::fecha_hora_local;
use super::util::*;
use super::vigencia::nombre_momento;
use crate::bd::Bd;
use crate::clinica::comun::sumar_dias;
use crate::contexto::{Contexto, DatosAuditoria};
use crate::contrato::{
    AvanceLlenado, EvaluarPreparacionParams, GuardarLlenadoParams, LlenadoEnCurso,
    LlenadoRecuperado, PeticionLlenado, UsuarioPublico,
};
use crate::error::{ErrorSpd, ResultadoSpd};

/// No impiden seguir LLENANDO: los resuelve el farmacéutico al validar.
const SOLO_PARA_VALIDAR: [&str; 4] = [
    "ROL_NO_PUEDE_VALIDAR",
    "CONSENTIMIENTO_NO_VIGENTE",
    "ALERGIA_SIN_CONFIRMAR",
    "OMISION_SIN_ACEPTAR",
];

/// Lo que hay que poner en cada alvéolo según la evaluación.
pub fn tareas(c: &Cargado) -> Result<Vec<TareaLlenado>, String> {
    tareas_de(&c.res, &|id| {
        c.aux
            .trat(id)
            .map(|t| t.nombre.clone())
            .filter(|n| !trim_js(n).is_empty())
            .unwrap_or_else(|| format!("tratamiento {id}"))
    })
}

// ───────────────────────── de qué blíster se habla ─────────────────────────

/// El blíster que se está llenando: un borrador ya guardado o todavía sólo el paciente, el periodo y los cambios.
enum Origen {
    Borrador(R),
    SinGuardar(EvaluarPreparacionParams),
}

/// Paciente, primer día y nº de días: lo que identifica el blíster físico.
struct Periodo {
    paciente_id: i64,
    desde: String,
    dias: i64,
}

impl Origen {
    fn preparacion_id(&self) -> Option<i64> {
        match self {
            Origen::Borrador(p) => Some(js_num(campo(p, "id")) as i64),
            Origen::SinGuardar(_) => None,
        }
    }
    fn periodo(&self) -> ResultadoSpd<Periodo> {
        match self {
            Origen::Borrador(p) => Ok(periodo_de(p)),
            Origen::SinGuardar(e) => {
                if !es_fecha_iso(&e.desde)
                    || !(e.dias.is_finite() && e.dias.fract() == 0.0 && e.dias >= 1.0)
                {
                    return Err(invalido("El periodo del blíster no es válido."));
                }
                Ok(Periodo {
                    paciente_id: e.paciente_id as i64,
                    desde: e.desde.clone(),
                    dias: e.dias as i64,
                })
            }
        }
    }
    /// La evaluación con los datos de AHORA.
    fn evaluar(&self, ctx: &dyn Contexto, bd: &Bd, u: &UsuarioPublico) -> ResultadoSpd<Cargado> {
        match self {
            Origen::Borrador(p) => cargado_de(ctx, bd, p, u),
            Origen::SinGuardar(e) => cargar_evaluacion(
                ctx,
                &OpcionesCarga {
                    paciente_id: e.paciente_id,
                    desde: e.desde.clone(),
                    dias: e.dias,
                    // El SPD vale desde que se prepara, que es hoy: no la fecha en que se empezó a llenar.
                    fecha_preparacion: hoy_iso(ctx),
                    dias_validez: e.dias_validez,
                    justificacion: e.justificacion.clone(),
                    rol: Some(rol_de(u)),
                    cambios: cambios_de_params(u, e.omisiones.as_ref(), e.sustituciones.as_ref()),
                    ..Default::default()
                },
            ),
        }
    }
}

fn periodo_de(prep: &R) -> Periodo {
    let desde = js_texto(campo(prep, "fecha_inicio"));
    let hasta = js_texto(campo(prep, "fecha_fin"));
    Periodo {
        paciente_id: js_num(campo(prep, "paciente_id")) as i64,
        dias: dias_entre(&desde, &hasta) as i64 + 1,
        desde,
    }
}

fn borrador(bd: &Bd, id: f64) -> ResultadoSpd<Origen> {
    let prep = leer_prep(bd, id)?;
    let estado = js_texto(campo(&prep, "estado"));
    if estado != "borrador" {
        return Err(ErrorSpd::new(
            format!("Este blíster ya no se está llenando (está «{estado}»)."),
            "ESTADO",
        ));
    }
    Ok(Origen::Borrador(prep))
}

// ───────────────────────── lectura ─────────────────────────

const SQL_LLENADO: &str = "SELECT l.*, pa.nombre, pa.apellido1, pa.apellido2, ue.nombre AS empezado_nombre, ug.nombre AS guardado_nombre
     FROM llenado_en_curso l JOIN paciente pa ON pa.id = l.paciente_id
     JOIN usuario ue ON ue.id = l.empezado_por JOIN usuario ug ON ug.id = l.guardado_por
    WHERE l.cierre IS NULL";

fn abierto(bd: &Bd, p: &Periodo) -> ResultadoSpd<Option<R>> {
    una(
        bd,
        &format!("{SQL_LLENADO} AND l.paciente_id = ? AND l.fecha_inicio = ? AND l.dias = ?"),
        params![p.paciente_id, p.desde, p.dias],
    )
}

fn abierto_por_id(bd: &Bd, id: f64) -> ResultadoSpd<Option<R>> {
    una(bd, &format!("{SQL_LLENADO} AND l.id = ?"), [id])
}

fn con_marcas(l: &R) -> bool {
    js_num(campo(l, "con_marcas")) == 1.0
}

fn a_dto(l: &R) -> ResultadoSpd<LlenadoEnCurso> {
    let desde = js_texto(campo(l, "fecha_inicio"));
    let dias = js_num(campo(l, "dias")) as i64;
    Ok(LlenadoEnCurso {
        id: js_num(campo(l, "id")) as i64,
        paciente_id: js_num(campo(l, "paciente_id")) as i64,
        paciente_nombre: nombre_completo(l),
        hasta: sumar_dias(&desde, dias - 1)?,
        desde,
        dias,
        preparacion_id: opt_num(campo(l, "preparacion_id")).map(|x| x as i64),
        hechos: js_num(campo(l, "hechos")) as i64,
        total: js_num(campo(l, "total")) as i64,
        empezado_por: js_texto(campo(l, "empezado_nombre")),
        empezado_en: js_texto(campo(l, "empezado_en")),
        guardado_por: js_texto(campo(l, "guardado_nombre")),
        guardado_en: js_texto(campo(l, "guardado_en")),
    })
}

/// «23 de 42 puestos, guardado por Ana el 02/11/2026 11:42».
fn quien_y_cuanto(l: &LlenadoEnCurso) -> String {
    format!(
        "{} de {} puestos, guardado por {} el {}",
        l.hechos,
        l.total,
        l.guardado_por,
        fecha_hora_local(&l.guardado_en)
    )
}

fn json_de<T: serde::de::DeserializeOwned>(l: &R, k: &str) -> ResultadoSpd<T> {
    serde_json::from_str(&js_texto(campo(l, k)))
        .map_err(|e| interno(format!("El llenado guardado no se entiende ({k}): {e}")))
}

fn texto_json<T: serde::Serialize>(v: &T) -> ResultadoSpd<String> {
    serde_json::to_string(v).map_err(|e| interno(e.to_string()))
}

// ───────────────────────── guardar ─────────────────────────

/// `guardarLlenado`: guarda por dónde va el llenado. Es barato mientras el reparto no cambia (se llama cada vez que se
/// marca algo): sólo se vuelve a evaluar al empezar o cuando la huella es otra. Devuelve `null` si no había nada que guardar
/// (ningún alvéolo puesto y ningún llenado empezado).
pub fn guardar_llenado(
    ctx: &dyn Contexto,
    p: Option<&GuardarLlenadoParams>,
) -> ResultadoSpd<Option<LlenadoEnCurso>> {
    let u = exigir_sesion(ctx)?;
    exigir_preparador(&u)?;
    let bd = bd(ctx)?;
    let p = p.ok_or_else(|| invalido("Falta el llenado que hay que guardar."))?;
    let origen = match p.preparacion_id {
        Some(id) => borrador(bd, id)?,
        None => Origen::SinGuardar(comprobar_params(p.evaluacion.as_ref())?.clone()),
    };
    let per = origen.periodo()?;
    let previo = abierto(bd, &per)?;
    // Lo que ya hay de este blíster sólo se pisa si la pantalla lo conoce (lo empezó o lo ha recuperado).
    let suyo = |l: &R| p.llenado_id == opt_num(campo(l, "id"));
    match &previo {
        Some(l) if con_marcas(l) && !suyo(l) => {
            return Err(ErrorSpd::new(
                format!(
                    "Este blíster ya se estaba llenando: {}. Vuelve a abrirlo para retomarlo o descartarlo.",
                    quien_y_cuanto(&a_dto(l)?)
                ),
                "LLENADO_EN_CURSO",
            ))
        }
        Some(l) if con_marcas(l) && opt_num(campo(l, "preparacion_id")).map(|x| x as i64) != origen.preparacion_id() => {
            return Err(ErrorSpd::new(
                "Lo marcado es de otro borrador de este mismo periodo: vuelve a abrir el blíster.",
                "LLENADO_EN_CURSO",
            ))
        }
        None if p.llenado_id.is_some() => {
            return Err(ErrorSpd::new(
                "Este llenado ya se cerró (el blíster se marcó como preparado, se anuló o se descartó): vuelve a abrir el blíster.",
                "LLENADO_CERRADO",
            ))
        }
        None if !p.avance.con_marcas() => return Ok(None),
        _ => {}
    }
    let mismo = previo
        .as_ref()
        .filter(|l| campo(l, "huella").as_str() == Some(p.huella.as_str()));
    let reparto: Vec<TareaLlenado> = match mismo {
        Some(l) => json_de(l, "reparto")?,
        None => {
            let t = tareas(&origen.evaluar(ctx, bd, &u)?).map_err(interno)?;
            if huella_reparto(&t) != p.huella {
                return Err(ErrorSpd::new(
                    "La pauta o las cajas han cambiado mientras se llenaba este blíster: lo marcado ya no corresponde al reparto de ahora. No sigas llenando; vuelve a «Revisar».",
                    "REPARTO_CAMBIADO",
                ));
            }
            t
        }
    };
    comprobar_avance(&reparto, &p.avance).map_err(|e| ErrorSpd::new(e, "REPARTO_CAMBIADO"))?;
    let parametros = match &origen {
        Origen::SinGuardar(e) => texto_json(e)?,
        Origen::Borrador(_) => "{}".to_string(), // están en el propio borrador
    };
    let ahora = ahora_iso(ctx);
    let (hechos, total) = (p.avance.hechos.len() as i64, reparto.len() as i64);
    let marcas = i64::from(p.avance.con_marcas());
    let avance = texto_json(&p.avance)?;
    let id = match &previo {
        Some(l) => {
            let id = js_num(campo(l, "id")) as i64;
            let nuevo_reparto = mismo.is_none().then(|| texto_json(&reparto)).transpose()?;
            bd.run(
                "UPDATE llenado_en_curso SET preparacion_id = ?, huella = ?, reparto = COALESCE(?, reparto), parametros = ?, avance = ?,
                        hechos = ?, total = ?, con_marcas = ?, guardado_por = ?, guardado_en = ? WHERE id = ? AND cierre IS NULL",
                params![origen.preparacion_id(), p.huella, nuevo_reparto, parametros, avance, hechos, total, marcas, u.id, ahora, id],
            )?;
            id
        }
        None => {
            bd.run(
                "INSERT INTO llenado_en_curso(paciente_id, fecha_inicio, dias, preparacion_id, huella, reparto, parametros, avance,
                        hechos, total, con_marcas, empezado_por, empezado_en, guardado_por, guardado_en)
                 VALUES (?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)",
                params![
                    per.paciente_id, per.desde, per.dias, origen.preparacion_id(), p.huella, texto_json(&reparto)?, parametros,
                    avance, hechos, total, marcas, u.id, ahora, u.id, ahora
                ],
            )?
            .ultimo_id
        }
    };
    let l = abierto_por_id(bd, id as f64)?
        .ok_or_else(|| interno("El llenado recién guardado no se encuentra."))?;
    a_dto(&l).map(Some)
}

// ───────────────────────── recuperar ─────────────────────────

fn pedido(bd: &Bd, p: &PeticionLlenado) -> ResultadoSpd<Option<R>> {
    if let Some(id) = p.llenado_id {
        return abierto_por_id(bd, id);
    }
    if let Some(id) = p.preparacion_id {
        return abierto(bd, &periodo_de(&leer_prep(bd, id)?));
    }
    match (p.paciente_id, p.desde.as_deref(), p.dias) {
        (Some(paciente), Some(desde), Some(dias)) => abierto(
            bd,
            &Periodo {
                paciente_id: paciente as i64,
                desde: desde.to_string(),
                dias: dias as i64,
            },
        ),
        _ => Err(invalido("Indica el blíster (paciente, primer día y días).")),
    }
}

/// El llenado `l` frente al reparto de ahora. `preparacion`: el borrador que la pantalla tiene abierto, si es uno.
fn revisar(
    ctx: &dyn Contexto,
    bd: &Bd,
    u: &UsuarioPublico,
    l: &R,
    preparacion: Option<i64>,
) -> ResultadoSpd<LlenadoRecuperado> {
    let llenado = a_dto(l)?;
    let mut motivos: Vec<String> = Vec::new();
    if preparacion.is_some() && preparacion != llenado.preparacion_id {
        motivos.push(
            "Lo marcado no es de este borrador: se empezó a llenar otro blíster del mismo paciente y periodo.".to_string(),
        );
    }
    let origen = match llenado.preparacion_id {
        Some(id) => borrador(bd, id as f64),
        None => json_de::<EvaluarPreparacionParams>(l, "parametros").map(Origen::SinGuardar),
    };
    let mut evaluado: Option<Cargado> = None;
    // Una sustitución la autoriza quien valida: con la sesión de otro no se puede volver a calcular el mismo reparto.
    let con_sustitucion = matches!(&origen, Ok(Origen::SinGuardar(e)) if e.sustituciones.as_ref().is_some_and(|s| !s.is_empty()));
    if con_sustitucion && !puede_validar(rol_de(u)) {
        motivos.push(
            "Lleva un medicamento sustituido, que autorizó un farmacéutico: sólo lo puede retomar un farmacéutico o el titular, con su usuario."
                .to_string(),
        );
    } else {
        match origen.and_then(|o| o.evaluar(ctx, bd, u)) {
            Err(e) => motivos.push(e.mensaje),
            Ok(c) => {
                let antes: Vec<TareaLlenado> = json_de(l, "reparto")?;
                match tareas(&c) {
                    Err(e) => motivos.push(e),
                    Ok(ahora) => {
                        if huella_reparto(&ahora).as_str()
                            != campo(l, "huella").as_str().unwrap_or("")
                        {
                            let momentos = leer_momentos(bd, false)?;
                            let cambios = explicar_cambios(&antes, &ahora, &|id| {
                                nombre_momento(&momentos, id)
                            });
                            if cambios.is_empty() {
                                motivos.push(
                                "El programa se ha actualizado y ya no puede comprobar que el reparto sea el mismo."
                                    .to_string(),
                            );
                            }
                            motivos.extend(cambios);
                        }
                    }
                }
                motivos.extend(
                    c.res
                        .bloqueos
                        .iter()
                        .filter(|b| !SOLO_PARA_VALIDAR.contains(&b.codigo.as_str()))
                        .map(|b| b.texto.clone()),
                );
                evaluado = Some(c);
            }
        }
    }
    let recuperable = motivos.is_empty();
    // Sin poder recuperarse, las marcas no salen de aquí: que nadie las pinte por error.
    let avance: Option<AvanceLlenado> = recuperable.then(|| json_de(l, "avance")).transpose()?;
    let parametros = if recuperable && llenado.preparacion_id.is_none() {
        Some(json_de(l, "parametros")?)
    } else {
        None
    };
    Ok(LlenadoRecuperado {
        llenado,
        recuperable,
        motivos,
        avance,
        parametros,
        evaluacion: evaluado.filter(|_| recuperable).map(|c| c.evaluacion()),
    })
}

/// `obtenerLlenado`: el llenado a medias de un blíster (`null` si no hay ninguno con algo puesto), con lo necesario para
/// retomarlo, o por qué no se puede. No cambia nada.
pub fn obtener_llenado(
    ctx: &dyn Contexto,
    p: Option<&PeticionLlenado>,
) -> ResultadoSpd<Option<LlenadoRecuperado>> {
    let u = exigir_sesion(ctx)?;
    let bd = bd(ctx)?;
    let p = p.ok_or_else(|| invalido("Indica el blíster."))?;
    let Some(l) = pedido(bd, p)?.filter(con_marcas) else {
        return Ok(None);
    };
    revisar(ctx, bd, &u, &l, p.preparacion_id.map(|x| x as i64)).map(Some)
}

fn exigir_abierto(bd: &Bd, id: f64) -> ResultadoSpd<R> {
    abierto_por_id(bd, id)?.ok_or_else(|| {
        ErrorSpd::new(
            "Ese llenado a medias ya no está abierto.",
            "LLENADO_CERRADO",
        )
    })
}

/// `retomarLlenado`: la persona ha comparado lo recuperado con el blíster físico y sigue llenando. Queda en el historial.
pub fn retomar_llenado(ctx: &dyn Contexto, id: f64) -> ResultadoSpd<LlenadoEnCurso> {
    let u = exigir_sesion(ctx)?;
    exigir_preparador(&u)?;
    let bd = bd(ctx)?;
    let l = exigir_abierto(bd, id)?;
    let r = revisar(ctx, bd, &u, &l, None)?;
    if !r.recuperable {
        return Err(ErrorSpd::new(
            format!("No se puede retomar este llenado: {}", r.motivos.join(" ")),
            "REPARTO_CAMBIADO",
        ));
    }
    auditar(
        ctx,
        "retomar_llenado",
        &r.llenado,
        "Comprobado contra el blíster antes de seguir".into(),
    )?;
    ctx.persistir();
    Ok(r.llenado)
}

fn auditar(
    ctx: &dyn Contexto,
    accion: &str,
    l: &LlenadoEnCurso,
    motivo: String,
) -> ResultadoSpd<()> {
    ctx.auditar(
        DatosAuditoria::new(accion, "paciente")
            .con_id(l.paciente_id)
            .con_despues(json!({
                "llenadoId": l.id, "desde": l.desde, "hasta": l.hasta, "preparacionId": l.preparacion_id,
                "puestos": l.hechos, "total": l.total, "guardadoPor": l.guardado_por, "guardadoEn": l.guardado_en,
            }))
            .con_motivo(motivo),
    )
}

/// `descartarLlenado`: el blíster físico se ha vaciado (o nunca llegó a llenarse): se empieza de cero. Con motivo.
pub fn descartar_llenado(ctx: &dyn Contexto, id: f64, motivo: &str) -> ResultadoSpd<()> {
    let u = exigir_sesion(ctx)?;
    exigir_preparador(&u)?;
    let bd = bd(ctx)?;
    let l = a_dto(&exigir_abierto(bd, id)?)?;
    let m = trim_js(motivo).to_string();
    if !motivo_valido(&m) {
        return Err(invalido(
            "Escribe por qué se descarta lo que ya estaba puesto (al menos 5 caracteres).",
        ));
    }
    bd.transaccion(|bd| {
        cerrar(ctx, bd, l.id, "descartado", Some(&m))?;
        auditar(ctx, "descartar_llenado", &l, m.clone())
    })?;
    ctx.persistir();
    Ok(())
}

/// `listarLlenados`: los blísteres a medio llenar (con algo puesto), del último tocado al más antiguo.
pub fn listar_llenados(
    ctx: &dyn Contexto,
    paciente_id: Option<f64>,
) -> ResultadoSpd<Vec<LlenadoEnCurso>> {
    exigir_sesion(ctx)?;
    let bd = bd(ctx)?;
    todas(
        bd,
        &format!("{SQL_LLENADO} AND l.con_marcas = 1 AND (?1 IS NULL OR l.paciente_id = ?1) ORDER BY l.guardado_en DESC, l.id DESC"),
        [paciente_id],
    )?
    .iter()
    .map(a_dto)
    .collect()
}

// ───────────────────────── lo que hace el ciclo del blíster ─────────────────────────

fn cerrar(
    ctx: &dyn Contexto,
    bd: &Bd,
    id: i64,
    cierre: &str,
    motivo: Option<&str>,
) -> ResultadoSpd<()> {
    let u = exigir_sesion(ctx)?;
    bd.run(
        "UPDATE llenado_en_curso SET cierre = ?, cerrado_por = ?, cerrado_en = ?, motivo_cierre = ? WHERE id = ? AND cierre IS NULL",
        params![cierre, u.id, ahora_iso(ctx), motivo, id],
    )?;
    Ok(())
}

/// Se guarda el borrador de un blíster que se estaba llenando: lo marcado pasa a ser de ese borrador.
pub fn enlazar_borrador(
    bd: &Bd,
    preparacion_id: i64,
    paciente_id: f64,
    desde: &str,
    dias: f64,
) -> ResultadoSpd<()> {
    bd.run(
        "UPDATE llenado_en_curso SET preparacion_id = ? WHERE cierre IS NULL AND preparacion_id IS NULL
            AND paciente_id = ? AND fecha_inicio = ? AND dias = ?",
        params![preparacion_id, paciente_id as i64, desde, dias as i64],
    )?;
    Ok(())
}

/// Al marcar preparado un blíster que se estaba llenando: lo puesto tiene que ser del reparto que se va a guardar (`c`).
/// Devuelve el llenado que hay que cerrar.
pub fn exigir_del_reparto(bd: &Bd, prep: &R, c: &Cargado) -> ResultadoSpd<Option<i64>> {
    let Some(l) = abierto(bd, &periodo_de(prep))? else {
        return Ok(None);
    };
    let id = js_num(campo(&l, "id")) as i64;
    if !con_marcas(&l) {
        return Ok(Some(id));
    }
    let dto = a_dto(&l)?;
    if dto.preparacion_id != Some(js_num(campo(prep, "id")) as i64) {
        return Err(ErrorSpd::new(
            format!(
                "Hay otro llenado a medias de este mismo paciente y periodo ({}): retómalo o descártalo antes de dar éste por preparado.",
                quien_y_cuanto(&dto)
            ),
            "LLENADO_EN_CURSO",
        ));
    }
    let ahora = tareas(c).map_err(interno)?;
    if huella_reparto(&ahora).as_str() != campo(&l, "huella").as_str().unwrap_or("") {
        let momentos = leer_momentos(bd, false)?;
        let antes: Vec<TareaLlenado> = json_de(&l, "reparto")?;
        return Err(ErrorSpd::new(
            format!(
                "Lo que se ha puesto en el blíster ya no es lo que toca: {} No lo des por preparado; vuelve a «Revisar».",
                explicar_cambios(&antes, &ahora, &|id| nombre_momento(&momentos, id)).join(" ")
            ),
            "REPARTO_CAMBIADO",
        ));
    }
    Ok(Some(id))
}

/// El blíster ya está preparado: el llenado termina.
pub fn cerrar_preparado(ctx: &dyn Contexto, bd: &Bd, id: i64) -> ResultadoSpd<()> {
    cerrar(ctx, bd, id, "preparado", None)
}

/// Se anula el borrador: lo que se estaba llenando se anula con él.
pub fn cerrar_anulado(
    ctx: &dyn Contexto,
    bd: &Bd,
    preparacion_id: i64,
    motivo: &str,
) -> ResultadoSpd<()> {
    for l in todas(
        bd,
        "SELECT id FROM llenado_en_curso WHERE preparacion_id = ? AND cierre IS NULL",
        [preparacion_id],
    )? {
        cerrar(
            ctx,
            bd,
            js_num(campo(&l, "id")) as i64,
            "anulado",
            Some(motivo),
        )?;
    }
    Ok(())
}
