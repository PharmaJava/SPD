//! Ciclo de una preparación (port de la primera mitad del antiguo `src/servicios/clinica-preparacion.ts`):
//! borrador → preparado → validado → entregado (o anulado).
//!
//! - `crear_preparacion` guarda un BORRADOR (no descuenta unidades).
//! - `marcar_preparada` congela el reparto con la fecha real de preparación.
//! - `validar_preparacion` sólo farmacéutico/titular: vuelve a evaluar con los datos ACTUALES y, en UNA
//!   transacción, pasa a «validado» y DESCUENTA las unidades de las cajas.
//! - `registrar_entrega` sólo si está validada.
//! - `anular_preparacion` con motivo; si estaba validada y sin entregar, devuelve las unidades.

use std::collections::HashSet;

use rusqlite::{params, params_from_iter};
use serde_json::{json, Value};
use spd_dominio::caducidad_spd::puede_validar;
use spd_dominio::consumo_envases::{aplicar_consumo, LineaConsumo};
use spd_dominio::js::{cmp_utf16, longitud_js, numero_js, trim_js};
use spd_dominio::preparacion::{Bloqueo, CodigoAviso};
use spd_dominio::tipos::{Envase, EstadoEnvase};

use super::carga::*;
use super::util::*;
use crate::bd::Bd;
use crate::contexto::{Contexto, DatosAuditoria, Validador};
use crate::contrato::{
    CrearPreparacionParams, EntregaEntrada, EstadoPreparacion, EvaluacionPreparacion,
    EvaluarPreparacionParams, FiltroEstadoPreparacion, FiltroPreparaciones, OpcionesValidacion,
    PreparacionConEvaluacion, PreparacionDto, RolUsuario, UsuarioPublico,
};
use crate::error::{ErrorSpd, ResultadoSpd, COD_ERROR_INTERNO};

/// Estos bloqueos se exigen al VALIDAR, no al guardar el borrador; el solape lo dice `exigir_sin_solape`.
const BLOQUEOS_SIN_GUARDAR: [&str; 4] = [
    "ROL_NO_PUEDE_VALIDAR",
    "CONSENTIMIENTO_NO_VIGENTE",
    "ALERGIA_SIN_CONFIRMAR",
    "PERIODO_SOLAPADO",
];

pub const SQL_PREP: &str = "SELECT p.*, pa.nombre || ' ' || pa.apellido1 || COALESCE(' ' || NULLIF(TRIM(pa.apellido2), ''), '') AS pac_nombre,
          up.nombre AS prep_nombre, uv.nombre AS val_nombre
     FROM preparacion p
     JOIN paciente pa ON pa.id = p.paciente_id
     LEFT JOIN usuario up ON up.id = p.preparado_por
     LEFT JOIN usuario uv ON uv.id = p.validado_por";

fn estado_prep(v: &Value) -> ResultadoSpd<EstadoPreparacion> {
    serde_json::from_value(v.clone()).map_err(|_| {
        ErrorSpd::new(
            format!("Estado de preparación desconocido: {}", js_texto(v)),
            COD_ERROR_INTERNO,
        )
    })
}

pub fn a_dto(r: &R) -> ResultadoSpd<PreparacionDto> {
    Ok(PreparacionDto {
        id: js_num(campo(r, "id")) as i64,
        id_publico: js_texto(campo(r, "id_publico")),
        paciente_id: js_num(campo(r, "paciente_id")) as i64,
        paciente_nombre: js_texto_o_vacio(campo(r, "pac_nombre")),
        fecha_inicio: js_texto(campo(r, "fecha_inicio")),
        fecha_fin: js_texto(campo(r, "fecha_fin")),
        caducidad_spd: js_texto(campo(r, "caducidad_spd")),
        validez_dias: js_num(campo(r, "validez_dias")) as i64,
        fuera_de_estandar: js_num(campo(r, "fuera_de_estandar")) == 1.0,
        justificacion_validez: opt_texto(campo(r, "justificacion_validez")),
        estado: estado_prep(campo(r, "estado"))?,
        preparado_por: opt_texto(campo(r, "prep_nombre")),
        preparado_en: opt_texto(campo(r, "preparado_en")),
        validado_por: opt_texto(campo(r, "val_nombre")),
        validado_en: opt_texto(campo(r, "validado_en")),
        temperatura: opt_num(campo(r, "temperatura")),
        humedad: opt_num(campo(r, "humedad")),
        observaciones: opt_texto(campo(r, "observaciones")),
    })
}

pub fn leer_prep(bd: &Bd, id: f64) -> ResultadoSpd<R> {
    if !(id.is_finite() && id.fract() == 0.0 && id > 0.0) {
        return Err(invalido("La preparación indicada no es válida."));
    }
    una(bd, &format!("{SQL_PREP} WHERE p.id = ?"), [id as i64])?
        .ok_or_else(|| no_encontrado("La preparación no existe."))
}

fn dto_de(bd: &Bd, id: i64) -> ResultadoSpd<PreparacionDto> {
    a_dto(&leer_prep(bd, id as f64)?)
}

fn exigir_preparador(u: &UsuarioPublico) -> ResultadoSpd<()> {
    if u.rol == RolUsuario::Administrativo {
        return Err(ErrorSpd::new(
            "Un usuario administrativo no puede preparar un SPD.",
            "PERMISO",
        ));
    }
    Ok(())
}

fn textos(bs: &[&Bloqueo]) -> String {
    bs.iter()
        .map(|b| b.texto.as_str())
        .collect::<Vec<_>>()
        .join(" · ")
}

fn dias_de(prep: &R) -> f64 {
    dias_entre(
        &js_texto(campo(prep, "fecha_inicio")),
        &js_texto(campo(prep, "fecha_fin")),
    ) + 1.0
}

fn txt(prep: &R, k: &str) -> String {
    js_texto(campo(prep, k))
}

fn id_de(prep: &R) -> i64 {
    js_num(campo(prep, "id")) as i64
}

/// Otra preparación del mismo paciente ya preparada/validada/entregada que cubre alguno de esos días.
fn exigir_sin_solape(
    bd: &Bd,
    paciente_id: f64,
    id_propio: i64,
    desde: &str,
    hasta: &str,
) -> ResultadoSpd<()> {
    let o = una(
        bd,
        "SELECT id, fecha_inicio, fecha_fin, estado FROM preparacion
          WHERE paciente_id = ? AND id <> ? AND estado IN ('preparado','validado','entregado') AND fecha_inicio <= ? AND fecha_fin >= ? LIMIT 1",
        params![paciente_id, id_propio, hasta, desde],
    )?;
    if let Some(o) = o {
        return Err(ErrorSpd::new(
            format!(
                "El paciente ya tiene una preparación {} (nº {}) del {} al {} que se solapa con este periodo.",
                txt(&o, "estado"),
                txt(&o, "id"),
                formato_fecha_v(campo(&o, "fecha_inicio")),
                formato_fecha_v(campo(&o, "fecha_fin"))
            ),
            "PERIODO_SOLAPADO",
        ));
    }
    Ok(())
}

struct Condiciones {
    temperatura: Option<f64>,
    humedad: Option<f64>,
    observaciones: Option<String>,
}

fn validar_condiciones(p: &CrearPreparacionParams) -> ResultadoSpd<Condiciones> {
    let num = |v: Option<f64>, campo: &str, min: f64, max: f64| -> ResultadoSpd<Option<f64>> {
        match v {
            None => Ok(None),
            Some(x) if !x.is_finite() || x < min || x > max => {
                Err(invalido(format!("«{campo}» no es válida.")))
            }
            Some(x) => Ok(Some(x)),
        }
    };
    let temperatura = num(p.temperatura, "temperatura", -20.0, 60.0)?;
    let humedad = num(p.humedad, "humedad", 0.0, 100.0)?;
    let mut observaciones = texto_o_null(p.observaciones.as_deref());
    let mut notas = Vec::new();
    if let Some(t) = temperatura.filter(|t| *t < 15.0 || *t > 25.0) {
        notas.push(format!(
            "temperatura de la sala fuera de 15-25 ºC ({})",
            numero_js(t)
        ));
    }
    if let Some(h) = humedad.filter(|h| *h < 40.0 || *h > 60.0) {
        notas.push(format!(
            "humedad de la sala fuera de 40-60 % ({})",
            numero_js(h)
        ));
    }
    if !notas.is_empty() {
        let nota = format!("⚠ {}.", notas.join("; "));
        observaciones = Some(match observaciones {
            Some(o) => format!("{o}\n{nota}"),
            None => nota,
        });
    }
    Ok(Condiciones {
        temperatura,
        humedad,
        observaciones,
    })
}

fn comprobar_params(
    p: Option<&EvaluarPreparacionParams>,
) -> ResultadoSpd<&EvaluarPreparacionParams> {
    match p {
        Some(x)
            if x.paciente_id.is_finite() && x.paciente_id.fract() == 0.0 && x.paciente_id > 0.0 =>
        {
            Ok(x)
        }
        _ => Err(invalido("Falta el paciente.")),
    }
}

/// Guarda líneas y «aparte» de una evaluación válida.
fn guardar_reparto(bd: &Bd, preparacion_id: i64, c: &Cargado) -> ResultadoSpd<()> {
    for l in &c.res.lineas_reparto {
        let version_id =
            version_de_linea(&c.aux, l.tratamiento_id, &l.fecha)?.ok_or_else(|| {
                ErrorSpd::new(
                    format!(
                        "No se encuentra la versión de pauta de «{}» el {}.",
                        l.nombre, l.fecha
                    ),
                    COD_ERROR_INTERNO,
                )
            })?;
        bd.run(
            "INSERT INTO preparacion_linea(preparacion_id, tratamiento_id, pauta_version_id, envase_id, fecha, momento_id, unidades, verificado_lector)
             VALUES (?,?,?,?,?,?,?,0)",
            params![preparacion_id, l.tratamiento_id, version_id, l.envase_id, l.fecha, l.momento_id, l.unidades],
        )?;
    }
    for a in &c.res.aparte {
        let texto = c
            .aux
            .aparte_textos
            .get(&a.tratamiento_id)
            .cloned()
            .unwrap_or_else(|| a.nombre.clone());
        bd.run(
            "INSERT INTO preparacion_aparte(preparacion_id, tratamiento_id, texto) VALUES (?,?,?)",
            params![preparacion_id, a.tratamiento_id, texto],
        )?;
    }
    Ok(())
}

/// Evaluación para mostrar/imprimir una preparación guardada (en vivo si aún no está validada).
pub fn cargado_de(
    ctx: &dyn Contexto,
    bd: &Bd,
    prep: &R,
    u: &UsuarioPublico,
) -> ResultadoSpd<Cargado> {
    let estado = txt(prep, "estado");
    if estado == "borrador" || estado == "preparado" {
        let preparado = estado == "preparado";
        let solo = if preparado {
            let lineas = todas(
                bd,
                "SELECT DISTINCT envase_id FROM preparacion_linea WHERE preparacion_id = ?",
                [id_de(prep)],
            )?;
            Some(
                lineas
                    .iter()
                    .map(|l| js_num(campo(l, "envase_id")) as i64)
                    .collect::<HashSet<_>>(),
            )
        } else {
            None
        };
        let fecha_preparacion = if preparado && veraz(campo(prep, "preparado_en")) {
            fecha_local_de_texto(&txt(prep, "preparado_en"))?
        } else {
            hoy_iso(ctx)
        };
        return cargar_evaluacion(
            ctx,
            &OpcionesCarga {
                paciente_id: js_num(campo(prep, "paciente_id")),
                desde: txt(prep, "fecha_inicio"),
                dias: dias_de(prep),
                fecha_preparacion,
                dias_validez: Some(js_num(campo(prep, "validez_dias"))),
                justificacion: texto_o_null_v(campo(prep, "justificacion_validez")),
                rol: Some(rol_de(u)),
                solo_envases: solo,
                confirmar_alergias: false,
                excluir_preparacion_id: Some(id_de(prep)),
            },
        );
    }
    cargar_instantanea(ctx, prep)
}

fn clave_linea(
    tratamiento_id: i64,
    fecha: &str,
    momento_id: i64,
    envase_id: i64,
    unidades: f64,
) -> String {
    format!(
        "{tratamiento_id}|{fecha}|{momento_id}|{envase_id}|{}",
        numero_js(a_cuartos(unidades))
    )
}

/// Mapa ordenado por inserción (el `Map` de JS) de caja → cuartos.
fn sumar(v: &mut Vec<(i64, f64)>, id: i64, cuartos: f64) {
    if let Some(x) = v.iter_mut().find(|x| x.0 == id) {
        x.1 += cuartos;
    } else {
        v.push((id, cuartos));
    }
}

// ───────────────────────── API ─────────────────────────

pub fn evaluar_preparacion(
    ctx: &dyn Contexto,
    params: Option<&EvaluarPreparacionParams>,
) -> ResultadoSpd<EvaluacionPreparacion> {
    let u = exigir_sesion(ctx)?;
    let p = comprobar_params(params)?;
    Ok(cargar_evaluacion(
        ctx,
        &OpcionesCarga {
            paciente_id: p.paciente_id,
            desde: p.desde.clone(),
            dias: p.dias,
            fecha_preparacion: p.fecha_preparacion.clone(),
            dias_validez: p.dias_validez,
            justificacion: p.justificacion.clone(),
            rol: Some(rol_de(&u)),
            solo_envases: None,
            confirmar_alergias: p.confirmar_alergias == Some(true),
            excluir_preparacion_id: None,
        },
    )?
    .evaluacion())
}

pub fn crear_preparacion(
    ctx: &dyn Contexto,
    params: Option<&CrearPreparacionParams>,
) -> ResultadoSpd<PreparacionDto> {
    let u = exigir_sesion(ctx)?;
    exigir_preparador(&u)?;
    let p = comprobar_params(params.map(|x| &x.evaluacion))?;
    let params = params.expect("comprobado");
    let cond = validar_condiciones(params)?;
    let bd = bd(ctx)?;
    if es_fecha_iso(&p.fecha_preparacion) && p.fecha_preparacion > hoy_iso(ctx) {
        return Err(ErrorSpd::new(
            format!(
                "La fecha de preparación ({}) es futura: un SPD se prepara hoy o antes, nunca en el futuro.",
                formato_fecha(&p.fecha_preparacion)
            ),
            "FECHA_PREPARACION_FUTURA",
        ));
    }
    let c = cargar_evaluacion(
        ctx,
        &OpcionesCarga {
            paciente_id: p.paciente_id,
            desde: p.desde.clone(),
            dias: p.dias,
            fecha_preparacion: p.fecha_preparacion.clone(),
            dias_validez: p.dias_validez,
            justificacion: p.justificacion.clone(),
            rol: Some(rol_de(&u)),
            solo_envases: None,
            confirmar_alergias: p.confirmar_alergias == Some(true),
            excluir_preparacion_id: None,
        },
    )?;
    let bloqueos: Vec<&Bloqueo> = c
        .res
        .bloqueos
        .iter()
        .filter(|b| !BLOQUEOS_SIN_GUARDAR.contains(&b.codigo.as_str()))
        .collect();
    if !bloqueos.is_empty() {
        return Err(ErrorSpd::new(
            format!("No se puede guardar el borrador: {}", textos(&bloqueos)),
            "BLOQUEOS",
        ));
    }
    let sin_cad = || {
        ErrorSpd::new(
            "No se puede guardar el borrador: no se ha podido calcular la caducidad del SPD.",
            "BLOQUEOS",
        )
    };
    let cad = c
        .res
        .caducidad_spd
        .as_ref()
        .filter(|c| c.ok)
        .ok_or_else(sin_cad)?;
    let caducidad = cad
        .caducidad_spd
        .clone()
        .filter(|s| !s.is_empty())
        .ok_or_else(sin_cad)?;
    let fin = c
        .res
        .fin_periodo
        .clone()
        .filter(|s| !s.is_empty())
        .ok_or_else(sin_cad)?;
    exigir_sin_solape(bd, p.paciente_id, 0, &p.desde, &fin)?;
    let dias_validez = c
        .aux
        .entrada
        .as_ref()
        .and_then(|e| e.dias_validez)
        .unwrap_or(f64::NAN);
    let justificacion = texto_o_null(p.justificacion.as_deref());
    let id = bd.transaccion(|bd| {
        let nuevo = bd
            .run(
                "INSERT INTO preparacion(id_publico, paciente_id, fecha_inicio, fecha_fin, caducidad_spd, validez_dias, fuera_de_estandar, justificacion_validez, estado, temperatura, humedad, observaciones)
                 VALUES (?,?,?,?,?,?,?,?, 'borrador', ?,?,?)",
                params![
                    uuid_v4(),
                    p.paciente_id,
                    p.desde,
                    fin,
                    caducidad,
                    dias_validez,
                    i64::from(cad.fuera_de_estandar),
                    if cad.fuera_de_estandar { justificacion.clone() } else { None },
                    cond.temperatura,
                    cond.humedad,
                    cond.observaciones
                ],
            )?
            .ultimo_id;
        guardar_reparto(bd, nuevo, &c)?;
        let mut d = DatosAuditoria::new("crear", "preparacion").con_id(nuevo).con_despues(json!({
            "estado": "borrador", "pacienteId": p.paciente_id, "desde": p.desde, "hasta": fin,
            "fechaPreparacion": p.fecha_preparacion, "caducidadSpd": caducidad, "validezDias": dias_validez,
            "fueraDeEstandar": cad.fuera_de_estandar, "lineas": c.res.lineas_reparto.len(), "aparte": c.res.aparte.len(),
        }));
        if cad.fuera_de_estandar {
            d = d.con_motivo(format!(
                "Validez fuera de estándar ({} días): {}",
                numero_js(dias_validez),
                justificacion.clone().unwrap_or_else(|| "null".into())
            ));
        }
        ctx.auditar(d)?;
        Ok::<_, ErrorSpd>(nuevo)
    })?;
    ctx.persistir();
    dto_de(bd, id)
}

pub fn marcar_preparada(ctx: &dyn Contexto, id: f64) -> ResultadoSpd<PreparacionDto> {
    let u = exigir_sesion(ctx)?;
    exigir_preparador(&u)?;
    let bd = bd(ctx)?;
    let prep = leer_prep(bd, id)?;
    let estado = txt(&prep, "estado");
    if estado != "borrador" {
        return Err(ErrorSpd::new(
            format!("Sólo se puede marcar como preparada una preparación en borrador (está «{estado}»)."),
            "ESTADO",
        ));
    }
    let pid = id_de(&prep);
    // El SPD vale desde que SE PREPARA: se vuelve a calcular con la fecha de hoy y los datos actuales.
    let c = cargar_evaluacion(
        ctx,
        &OpcionesCarga {
            paciente_id: js_num(campo(&prep, "paciente_id")),
            desde: txt(&prep, "fecha_inicio"),
            dias: dias_de(&prep),
            fecha_preparacion: hoy_iso(ctx),
            dias_validez: Some(js_num(campo(&prep, "validez_dias"))),
            justificacion: texto_o_null_v(campo(&prep, "justificacion_validez")),
            rol: Some(rol_de(&u)),
            solo_envases: None,
            confirmar_alergias: false,
            excluir_preparacion_id: Some(pid),
        },
    )?;
    let bloqueos: Vec<&Bloqueo> = c
        .res
        .bloqueos
        .iter()
        .filter(|b| !BLOQUEOS_SIN_GUARDAR.contains(&b.codigo.as_str()))
        .collect();
    if !bloqueos.is_empty() {
        return Err(ErrorSpd::new(
            format!("No se puede preparar: {}", textos(&bloqueos)),
            "BLOQUEOS",
        ));
    }
    let sin_cad = || {
        ErrorSpd::new(
            "No se puede preparar: no se ha podido calcular la caducidad del SPD.",
            "BLOQUEOS",
        )
    };
    let cad = c
        .res
        .caducidad_spd
        .as_ref()
        .filter(|c| c.ok)
        .ok_or_else(sin_cad)?;
    let caducidad = cad
        .caducidad_spd
        .clone()
        .filter(|s| !s.is_empty())
        .ok_or_else(sin_cad)?;
    exigir_sin_solape(
        bd,
        js_num(campo(&prep, "paciente_id")),
        pid,
        &txt(&prep, "fecha_inicio"),
        &txt(&prep, "fecha_fin"),
    )?;
    bd.transaccion(|bd| {
        bd.run("DELETE FROM preparacion_linea WHERE preparacion_id = ?", [pid])?;
        bd.run("DELETE FROM preparacion_aparte WHERE preparacion_id = ?", [pid])?;
        let r = bd.run(
            "UPDATE preparacion SET estado = 'preparado', preparado_por = ?, preparado_en = ?, caducidad_spd = ?, fuera_de_estandar = ?
              WHERE id = ? AND estado = 'borrador'",
            params![u.id, ahora_iso(ctx), caducidad, i64::from(cad.fuera_de_estandar), pid],
        )?;
        if r.cambios != 1 {
            return Err(ErrorSpd::new("La preparación ha cambiado de estado mientras se marcaba: vuelve a abrirla.", "ESTADO"));
        }
        guardar_reparto(bd, pid, &c)?;
        ctx.auditar(
            DatosAuditoria::new("preparar", "preparacion")
                .con_id(pid)
                .con_antes(json!({ "estado": "borrador", "caducidadSpd": campo(&prep, "caducidad_spd") }))
                .con_despues(json!({
                    "estado": "preparado", "caducidadSpd": caducidad,
                    "lineas": c.res.lineas_reparto.len(), "aparte": c.res.aparte.len(),
                })),
        )
    })?;
    ctx.persistir();
    dto_de(bd, pid)
}

pub fn validar_preparacion(
    ctx: &dyn Contexto,
    id: f64,
    opciones: Option<&OpcionesValidacion>,
) -> ResultadoSpd<PreparacionDto> {
    let sesion_abierta = exigir_sesion(ctx)?;
    // Sin PIN no se puede validar «como nadie» ni como cualquiera: la validación queda a nombre del validador.
    let ident = match ctx.identificar_validador(opciones.and_then(|o| o.validador_id)) {
        Some(r) => r?,
        None => Validador {
            usuario: sesion_abierta.clone(),
            sesion: sesion_abierta,
            sin_pin: false,
        },
    };
    let u = ident.usuario.clone();
    if !puede_validar(rol_de(&u)) {
        return Err(ErrorSpd::new(
            "Sólo un farmacéutico o el titular puede validar un SPD.",
            "ROL_NO_PUEDE_VALIDAR",
        ));
    }
    let bd = bd(ctx)?;
    let prep = leer_prep(bd, id)?;
    let estado = txt(&prep, "estado");
    if estado != "preparado" {
        return Err(ErrorSpd::new(
            format!("Sólo se puede validar una preparación «preparado» (está «{estado}»)."),
            "ESTADO",
        ));
    }
    let pid = id_de(&prep);
    struct Guardada {
        tratamiento_id: i64,
        fecha: String,
        momento_id: i64,
        envase_id: i64,
        unidades: f64,
    }
    let guardadas: Vec<Guardada> = todas(
        bd,
        "SELECT tratamiento_id, fecha, momento_id, envase_id, unidades FROM preparacion_linea WHERE preparacion_id = ?",
        [pid],
    )?
    .iter()
    .map(|l| Guardada {
        tratamiento_id: js_num(campo(l, "tratamiento_id")) as i64,
        fecha: js_texto(campo(l, "fecha")),
        momento_id: js_num(campo(l, "momento_id")) as i64,
        envase_id: js_num(campo(l, "envase_id")) as i64,
        unidades: js_num(campo(l, "unidades")),
    })
    .collect();

    // Datos ACTUALES, con las mismas cajas que se usaron al preparar y la fecha real de preparación.
    let c = cargar_evaluacion(
        ctx,
        &OpcionesCarga {
            paciente_id: js_num(campo(&prep, "paciente_id")),
            desde: txt(&prep, "fecha_inicio"),
            dias: dias_de(&prep),
            fecha_preparacion: fecha_local_de_texto(&txt(&prep, "preparado_en"))?,
            dias_validez: Some(js_num(campo(&prep, "validez_dias"))),
            justificacion: texto_o_null_v(campo(&prep, "justificacion_validez")),
            rol: Some(rol_de(&u)),
            solo_envases: Some(guardadas.iter().map(|l| l.envase_id).collect()),
            confirmar_alergias: opciones.and_then(|o| o.confirmar_alergias) == Some(true),
            excluir_preparacion_id: Some(pid),
        },
    )?;
    if !c.res.bloqueos.is_empty() {
        let todos: Vec<&Bloqueo> = c.res.bloqueos.iter().collect();
        return Err(ErrorSpd::new(
            format!("No se puede validar: {}", textos(&todos)),
            "BLOQUEOS",
        ));
    }
    exigir_sin_solape(
        bd,
        js_num(campo(&prep, "paciente_id")),
        pid,
        &txt(&prep, "fecha_inicio"),
        &txt(&prep, "fecha_fin"),
    )?;

    // Lo preparado tiene que ser exactamente lo que dicen hoy la pauta y las cajas.
    let mut a: Vec<String> = guardadas
        .iter()
        .map(|l| {
            clave_linea(
                l.tratamiento_id,
                &l.fecha,
                l.momento_id,
                l.envase_id,
                l.unidades,
            )
        })
        .collect();
    let mut b: Vec<String> = c
        .res
        .lineas_reparto
        .iter()
        .map(|l| {
            clave_linea(
                l.tratamiento_id,
                &l.fecha,
                l.momento_id,
                l.envase_id,
                l.unidades,
            )
        })
        .collect();
    a.sort_by(|x, y| cmp_utf16(x, y));
    b.sort_by(|x, y| cmp_utf16(x, y));
    let aparte_guardado: Vec<String> =
        todas(bd, "SELECT tratamiento_id FROM preparacion_aparte WHERE preparacion_id = ? ORDER BY tratamiento_id", [pid])?
            .iter()
            .map(|x| numero_js(js_num(campo(x, "tratamiento_id"))))
            .collect();
    let mut aparte_ids: Vec<i64> = c.res.aparte.iter().map(|x| x.tratamiento_id).collect();
    aparte_ids.sort_unstable();
    let aparte_actual: Vec<String> = aparte_ids.iter().map(|x| x.to_string()).collect();
    let caducidad_guardada = txt(&prep, "caducidad_spd");
    let distintas = a != b
        || aparte_guardado.join(",") != aparte_actual.join(",")
        || c.res
            .caducidad_spd
            .as_ref()
            .and_then(|x| x.caducidad_spd.as_deref())
            != Some(caducidad_guardada.as_str());
    if distintas {
        return Err(ErrorSpd::new(
            "No se puede validar: la pauta, las cajas o la medicación aparte han cambiado desde que se preparó y el blíster ya no coincide con lo que toca. Anula la preparación y vuelve a prepararla.",
            "PREPARACION_DESACTUALIZADA",
        ));
    }

    let mismo_usuario = !campo(&prep, "preparado_por").is_null()
        && js_num(campo(&prep, "preparado_por")) as i64 == u.id;
    let alergias_confirmadas: Vec<String> = c
        .res
        .avisos
        .iter()
        .filter(|a| a.codigo == CodigoAviso::PosibleAlergia)
        .map(|a| a.texto.clone())
        .collect();
    let mut consumo: Vec<(i64, f64)> = Vec::new();
    for l in &guardadas {
        sumar(&mut consumo, l.envase_id, a_cuartos(l.unidades));
    }

    bd.transaccion(|bd| {
        let r = bd.run(
            "UPDATE preparacion SET estado = 'validado', validado_por = ?, validado_en = ? WHERE id = ? AND estado = 'preparado'",
            params![u.id, ahora_iso(ctx), pid],
        )?;
        if r.cambios != 1 {
            return Err(ErrorSpd::new("La preparación ya no está pendiente de validar (¿la ha validado otra persona?).", "ESTADO"));
        }
        let ids: Vec<i64> = consumo.iter().map(|x| x.0).collect();
        let sql = format!("{SQL_ENVASE_CON_MED} WHERE e.id IN ({})", marcadores(ids.len()));
        let mut antes: Vec<Envase> = Vec::new();
        for f in todas(bd, &sql, params_from_iter(ids.iter()))? {
            antes.push(envase_de_fila(&f)?.0);
        }
        let lineas: Vec<LineaConsumo> =
            consumo.iter().map(|(envase_id, cuartos)| LineaConsumo { envase_id: *envase_id, unidades: cuartos / 4.0 }).collect();
        let despues = aplicar_consumo(&antes, &lineas).map_err(interno)?;
        for nuevo in &despues {
            let previo = antes.iter().find(|x| x.id == nuevo.id).expect("la caja estaba antes");
            if nuevo.unidades_restantes == previo.unidades_restantes {
                continue;
            }
            let agotado = nuevo.estado == EstadoEnvase::Agotado;
            let ru = bd.run(
                "UPDATE envase SET unidades_restantes = ?, estado = ?, cerrado_en = ?, motivo_cierre = ? WHERE id = ? AND unidades_restantes = ? AND estado = 'en_uso'",
                params![
                    nuevo.unidades_restantes,
                    js_texto(&estado_json(nuevo.estado)),
                    if agotado { Some(ahora_iso(ctx)) } else { None },
                    if agotado { Some(format!("Agotado al validar la preparación {pid}")) } else { None },
                    nuevo.id,
                    previo.unidades_restantes
                ],
            )?;
            if ru.cambios != 1 {
                return Err(ErrorSpd::new(format!("La caja {} ha cambiado mientras se validaba: vuelve a intentarlo.", nuevo.id), "ESTADO"));
            }
            ctx.auditar(
                DatosAuditoria::new("modificar", "envase")
                    .con_id(nuevo.id)
                    .con_antes(json!({ "unidadesRestantes": previo.unidades_restantes, "estado": estado_json(previo.estado) }))
                    .con_despues(json!({ "unidadesRestantes": nuevo.unidades_restantes, "estado": estado_json(nuevo.estado) }))
                    .con_motivo(format!("Consumo al validar la preparación {pid}"))
                    .a_nombre_de(Some(u.id)),
            )?;
        }
        let motivo: Vec<String> = [
            if mismo_usuario { Some("validación por el mismo usuario que preparó".to_string()) } else { None },
            if ident.sin_pin {
                Some(format!(
                    "validador identificado sin PIN (confirmación con un clic); sesión abierta: {}",
                    ident.sesion.nombre
                ))
            } else {
                None
            },
            if alergias_confirmadas.is_empty() {
                None
            } else {
                Some(format!(
                    "posible alergia revisada y confirmada por el farmacéutico: {}",
                    alergias_confirmadas.join(" | ")
                ))
            },
        ]
        .into_iter()
        .flatten()
        .collect();
        let consumo_json: Vec<Value> =
            consumo.iter().map(|(envase_id, cuartos)| json!({ "envaseId": envase_id, "unidades": cuartos / 4.0 })).collect();
        let mut d = DatosAuditoria::new("validar", "preparacion")
            .con_id(pid)
            .con_antes(json!({ "estado": "preparado" }))
            .con_despues(json!({
                "estado": "validado", "validadoPor": u.id, "consumo": consumo_json,
                "caducidadSpd": campo(&prep, "caducidad_spd"),
            }))
            .a_nombre_de(Some(u.id));
        if !motivo.is_empty() {
            d = d.con_motivo(motivo.join("; "));
        }
        ctx.auditar(d)
    })?;
    ctx.persistir();
    dto_de(bd, pid)
}

pub fn registrar_entrega(
    ctx: &dyn Contexto,
    id: f64,
    e: Option<&EntregaEntrada>,
) -> ResultadoSpd<PreparacionDto> {
    let u = exigir_sesion(ctx)?;
    let bd = bd(ctx)?;
    let prep = leer_prep(bd, id)?;
    let estado = txt(&prep, "estado");
    if estado != "validado" {
        return Err(ErrorSpd::new(
            format!("Sólo se entrega una preparación validada (está «{estado}»)."),
            "ESTADO",
        ));
    }
    let e = e.ok_or_else(|| invalido("Faltan los datos de la entrega."))?;
    let entregado_a = trim_js(&e.entregado_a).to_string();
    if entregado_a.is_empty() {
        return Err(invalido("Indica a quién se entrega."));
    }
    let pid = id_de(&prep);
    let mut contacto_id: Option<i64> = None;
    if let Some(cid) = e.contacto_id {
        let ct = una(
            bd,
            "SELECT * FROM contacto WHERE id = ? AND paciente_id = ?",
            params![cid, js_num(campo(&prep, "paciente_id"))],
        )?
        .ok_or_else(|| invalido("El contacto indicado no pertenece a este paciente."))?;
        if veraz(campo(&ct, "baja_en")) {
            return Err(invalido("El contacto indicado está dado de baja."));
        }
        if js_num(campo(&ct, "autorizado_recoger")) != 1.0
            && campo(&ct, "tipo").as_str() != Some("representante_legal")
        {
            return Err(ErrorSpd::new(
                format!(
                    "{} no figura como autorizado para recoger el SPD. Registra la autorización a terceros antes de entregar.",
                    js_texto(campo(&ct, "nombre"))
                ),
                "NO_AUTORIZADO",
            ));
        }
        contacto_id = Some(js_num(campo(&ct, "id")) as i64);
    }
    // Una alerta de calidad llegada después de validar frena también la entrega.
    let lineas = todas(
        bd,
        "SELECT DISTINCT envase_id FROM preparacion_linea WHERE preparacion_id = ?",
        [pid],
    )?;
    let ids: Vec<i64> = lineas
        .iter()
        .map(|l| js_num(campo(l, "envase_id")) as i64)
        .collect();
    let alertas = alertas_sobre_cajas(bd, &ids)?;
    if !alertas.is_empty() {
        return Err(ErrorSpd::new(
            format!(
                "No se puede entregar: {} Rehaz el blíster o anula la preparación.",
                alertas.join(" ")
            ),
            "ALERTA_CALIDAD",
        ));
    }
    bd.transaccion(|bd| {
        let r = bd.run("UPDATE preparacion SET estado = 'entregado' WHERE id = ? AND estado = 'validado'", [pid])?;
        if r.cambios != 1 {
            return Err(ErrorSpd::new("La preparación ya no está pendiente de entrega.", "ESTADO"));
        }
        let nueva = bd
            .run(
                "INSERT INTO entrega(preparacion_id, entregado_a, contacto_id, entregado_por, entregado_en, observaciones) VALUES (?,?,?,?,?,?)",
                params![pid, entregado_a, contacto_id, u.id, ahora_iso(ctx), texto_o_null(e.observaciones.as_deref())],
            )?
            .ultimo_id;
        ctx.auditar(
            DatosAuditoria::new("entregar", "preparacion")
                .con_id(pid)
                .con_antes(json!({ "estado": "validado" }))
                .con_despues(json!({ "estado": "entregado", "entregaId": nueva, "entregadoA": entregado_a, "contactoId": contacto_id })),
        )
    })?;
    ctx.persistir();
    dto_de(bd, pid)
}

pub fn anular_preparacion(
    ctx: &dyn Contexto,
    id: f64,
    motivo: &str,
) -> ResultadoSpd<PreparacionDto> {
    let u = exigir_sesion(ctx)?;
    exigir_preparador(&u)?;
    let m = trim_js(motivo).to_string();
    if longitud_js(&m) < 5 {
        return Err(invalido("Indica el motivo de la anulación."));
    }
    let bd = bd(ctx)?;
    let prep = leer_prep(bd, id)?;
    let estado = txt(&prep, "estado");
    if estado == "anulado" {
        return Err(ErrorSpd::new("La preparación ya estaba anulada.", "ESTADO"));
    }
    if (estado == "validado" || estado == "entregado") && !puede_validar(rol_de(&u)) {
        return Err(ErrorSpd::new(
            "Sólo un farmacéutico o el titular puede anular una preparación ya validada.",
            "PERMISO",
        ));
    }
    let pid = id_de(&prep);
    bd.transaccion(|bd| {
        let mut nota: Vec<String> = Vec::new();
        if estado == "validado" {
            let mut dev: Vec<(i64, f64)> = Vec::new();
            for l in todas(bd, "SELECT envase_id, unidades FROM preparacion_linea WHERE preparacion_id = ?", [pid])? {
                sumar(&mut dev, js_num(campo(&l, "envase_id")) as i64, a_cuartos(js_num(campo(&l, "unidades"))));
            }
            for (envase_id, cuartos) in &dev {
                let e = una(
                    bd,
                    "SELECT id, unidades_inicio, unidades_restantes, estado, cerrado_en, motivo_cierre FROM envase WHERE id = ?",
                    [envase_id],
                )?;
                let Some(e) = e else {
                    nota.push(format!("la caja {envase_id} ya no existe: sus unidades no se devuelven"));
                    continue;
                };
                let nuevas = (a_cuartos(js_num(campo(&e, "unidades_restantes"))) + cuartos) / 4.0;
                if a_cuartos(nuevas) > a_cuartos(js_num(campo(&e, "unidades_inicio"))) {
                    return Err(ErrorSpd::new(
                        format!(
                            "No se pueden devolver {} unidades a la caja {envase_id}: superaría las {} con las que entró.",
                            numero_js(cuartos / 4.0),
                            js_texto(campo(&e, "unidades_inicio"))
                        ),
                        "INCONSISTENCIA",
                    ));
                }
                let est = campo(&e, "estado").clone();
                let reabre = est.as_str() == Some("agotado");
                let nuevo_estado = if reabre { json!("en_uso") } else { est.clone() };
                bd.run(
                    "UPDATE envase SET unidades_restantes = ?, estado = ?, cerrado_en = ?, motivo_cierre = ? WHERE id = ?",
                    params![
                        nuevas,
                        js_texto(&nuevo_estado),
                        if reabre { None } else { opt_texto(campo(&e, "cerrado_en")) },
                        if reabre { None } else { opt_texto(campo(&e, "motivo_cierre")) },
                        envase_id
                    ],
                )?;
                ctx.auditar(
                    DatosAuditoria::new("modificar", "envase")
                        .con_id(envase_id)
                        .con_antes(json!({ "unidadesRestantes": js_num(campo(&e, "unidades_restantes")), "estado": est }))
                        .con_despues(json!({ "unidadesRestantes": nuevas, "estado": nuevo_estado }))
                        .con_motivo(format!("Devolución de unidades al anular la preparación {pid}")),
                )?;
                if est.as_str() != Some("en_uso") && !reabre {
                    nota.push(format!(
                        "la caja {envase_id} está «{}»: se le suman las unidades pero sigue cerrada",
                        js_texto(&est)
                    ));
                }
            }
            nota.insert(0, format!("Anulada: unidades devueltas a las cajas ({})", dev.len()));
        } else if estado == "entregado" {
            nota.push("Anulada tras la entrega: las unidades NO se devuelven a las cajas".to_string());
        }
        let mut partes: Vec<String> = Vec::new();
        if veraz(campo(&prep, "observaciones")) {
            partes.push(txt(&prep, "observaciones"));
        }
        if !nota.is_empty() {
            partes.push(format!("[{}] {}.", formato_fecha(&hoy_iso(ctx)), nota.join("; ")));
        }
        let observ = partes.join("\n");
        let r = bd.run(
            "UPDATE preparacion SET estado = 'anulado', anulado_en = ?, motivo_anulacion = ?, observaciones = ? WHERE id = ? AND estado = ?",
            params![ahora_iso(ctx), m, if observ.is_empty() { None } else { Some(observ) }, pid, estado],
        )?;
        if r.cambios != 1 {
            return Err(ErrorSpd::new("La preparación ha cambiado de estado: vuelve a abrirla.", "ESTADO"));
        }
        ctx.auditar(
            DatosAuditoria::new("anular", "preparacion")
                .con_id(pid)
                .con_antes(json!({ "estado": estado }))
                .con_despues(json!({ "estado": "anulado", "unidadesDevueltas": estado == "validado" }))
                .con_motivo(if estado == "entregado" { format!("{m} (entregada: unidades NO devueltas)") } else { m.clone() }),
        )
    })?;
    ctx.persistir();
    dto_de(bd, pid)
}

pub fn listar_preparaciones(
    ctx: &dyn Contexto,
    filtro: Option<&FiltroPreparaciones>,
) -> ResultadoSpd<Vec<PreparacionDto>> {
    exigir_sesion(ctx)?;
    let bd = bd(ctx)?;
    let mut donde: Vec<&str> = Vec::new();
    let mut par: Vec<Value> = Vec::new();
    if let Some(p) = filtro.and_then(|f| f.paciente_id) {
        donde.push("p.paciente_id = ?");
        par.push(json!(p));
    }
    if let Some(e) = filtro
        .and_then(|f| f.estado)
        .filter(|e| *e != FiltroEstadoPreparacion::Todas)
    {
        donde.push("p.estado = ?");
        par.push(serde_json::to_value(e).unwrap_or(Value::Null));
    }
    let sql = format!(
        "{SQL_PREP} {} ORDER BY p.fecha_inicio DESC, p.id DESC",
        if donde.is_empty() {
            String::new()
        } else {
            format!("WHERE {}", donde.join(" AND "))
        }
    );
    let valores: Vec<rusqlite::types::Value> = par
        .iter()
        .map(|v| match v {
            Value::String(s) => rusqlite::types::Value::Text(s.clone()),
            otro => rusqlite::types::Value::Real(js_num(otro)),
        })
        .collect();
    todas(bd, &sql, params_from_iter(valores.iter()))?
        .iter()
        .map(a_dto)
        .collect()
}

pub fn obtener_preparacion(ctx: &dyn Contexto, id: f64) -> ResultadoSpd<PreparacionConEvaluacion> {
    let u = exigir_sesion(ctx)?;
    let bd = bd(ctx)?;
    let prep = leer_prep(bd, id)?;
    let c = cargado_de(ctx, bd, &prep, &u)?;
    ctx.auditar(DatosAuditoria::new("ver", "preparacion").con_id(id_de(&prep)))?;
    Ok(PreparacionConEvaluacion {
        preparacion: a_dto(&prep)?,
        evaluacion: c.evaluacion(),
    })
}

/// Iniciales y nombre de quien preparó y validó (`quienDe`).
pub fn quien_de(bd: &Bd, prep: &R) -> ResultadoSpd<(Option<R>, Option<R>)> {
    let u = |k: &str| -> ResultadoSpd<Option<R>> {
        let v = campo(prep, k);
        if v.is_null() {
            return Ok(None);
        }
        una(
            bd,
            "SELECT nombre, iniciales FROM usuario WHERE id = ?",
            [js_num(v) as i64],
        )
    };
    Ok((u("preparado_por")?, u("validado_por")?))
}

/// Ids de las cajas del reparto, sin repetir y en orden de aparición.
pub fn ids_cajas(c: &Cargado) -> Vec<i64> {
    let mut v: Vec<i64> = Vec::new();
    for l in &c.res.lineas_reparto {
        if !v.contains(&l.envase_id) {
            v.push(l.envase_id);
        }
    }
    v
}
