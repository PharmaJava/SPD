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
use spd_dominio::preparacion::{texto_periodo_solapado, Bloqueo, CodigoAviso, CodigoBloqueo};
use spd_dominio::tipos::{Envase, EstadoEnvase};

use super::carga::*;
use super::llenado;
use super::util::*;
use super::vigencia;
use crate::bd::Bd;
use crate::contexto::{Contexto, DatosAuditoria, Validador};
use crate::contrato::{
    CrearPreparacionParams, EntregaEntrada, EstadoPreparacion, EvaluacionPreparacion,
    EvaluarPreparacionParams, FiltroEstadoPreparacion, FiltroPreparaciones, OmisionPreparacion,
    OpcionesMarcarPreparada, OpcionesValidacion, OrigenVerificacion, PreparacionConEvaluacion,
    PreparacionDto, RolUsuario, SustitucionEntrada, UsuarioPublico, VerificacionCaja,
};
use crate::error::{ErrorSpd, ResultadoSpd, COD_ERROR_INTERNO};
use spd_dominio::cambios_blister::{comprobar_reutilizacion, CajaReutilizable};
use spd_dominio::gs1::normalizar_cn;

/// Estos bloqueos se exigen al VALIDAR, no al guardar el borrador; el solape lo dice `exigir_sin_solape`.
const BLOQUEOS_SIN_GUARDAR: [&str; 5] = [
    "ROL_NO_PUEDE_VALIDAR",
    "CONSENTIMIENTO_NO_VIGENTE",
    "ALERGIA_SIN_CONFIRMAR",
    "PERIODO_SOLAPADO",
    "OMISION_SIN_ACEPTAR",
];

pub const SQL_PREP: &str = "SELECT p.*, pa.nombre || ' ' || pa.apellido1 || COALESCE(' ' || NULLIF(TRIM(pa.apellido2), ''), '') AS pac_nombre,
          up.nombre AS prep_nombre, uv.nombre AS val_nombre,
          (SELECT c.id_publico FROM preparacion c WHERE c.id = p.corrige_preparacion_id) AS corrige_id_publico,
          (SELECT n.id FROM preparacion n WHERE n.corrige_preparacion_id = p.id ORDER BY n.estado = 'anulado', n.id DESC LIMIT 1) AS corregido_por_id,
          (SELECT n.id_publico FROM preparacion n WHERE n.corrige_preparacion_id = p.id ORDER BY n.estado = 'anulado', n.id DESC LIMIT 1) AS corregido_por_id_publico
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
        anulado_en: opt_texto(campo(r, "anulado_en")),
        motivo_anulacion: opt_texto(campo(r, "motivo_anulacion")),
        corrige_a: opt_num(campo(r, "corrige_preparacion_id")).map(|x| x as i64),
        corrige_a_id_publico: opt_texto(campo(r, "corrige_id_publico")),
        corregido_por: opt_num(campo(r, "corregido_por_id")).map(|x| x as i64),
        corregido_por_id_publico: opt_texto(campo(r, "corregido_por_id_publico")),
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

pub(super) fn exigir_preparador(u: &UsuarioPublico) -> ResultadoSpd<()> {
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
pub(crate) fn exigir_sin_solape(
    bd: &Bd,
    paciente_id: f64,
    id_propio: i64,
    desde: &str,
    hasta: &str,
) -> ResultadoSpd<()> {
    let o = una(
        bd,
        "SELECT id_publico, fecha_inicio, fecha_fin, estado FROM preparacion
          WHERE paciente_id = ? AND id <> ? AND estado IN ('preparado','validado','entregado') AND fecha_inicio <= ? AND fecha_fin >= ? LIMIT 1",
        params![paciente_id, id_propio, hasta, desde],
    )?;
    if let Some(o) = o {
        return Err(ErrorSpd::new(
            texto_periodo_solapado(
                &txt(&o, "estado"),
                &codigo_corto(&txt(&o, "id_publico")),
                &formato_fecha_v(campo(&o, "fecha_inicio")),
                &formato_fecha_v(campo(&o, "fecha_fin")),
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
    condiciones(p.temperatura, p.humedad, p.observaciones.as_deref())
}

fn condiciones(
    temperatura: Option<f64>,
    humedad: Option<f64>,
    observaciones: Option<&str>,
) -> ResultadoSpd<Condiciones> {
    let num = |v: Option<f64>, campo: &str, min: f64, max: f64| -> ResultadoSpd<Option<f64>> {
        match v {
            None => Ok(None),
            Some(x) if !x.is_finite() || x < min || x > max => {
                Err(invalido(format!("«{campo}» no es válida.")))
            }
            Some(x) => Ok(Some(x)),
        }
    };
    let temperatura = num(temperatura, "temperatura", -20.0, 60.0)?;
    let humedad = num(humedad, "humedad", 0.0, 100.0)?;
    let mut observaciones = texto_o_null(observaciones);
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

pub(super) fn comprobar_params(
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
    // Con qué pauta se prepara: es lo que se compara al validar y al entregar.
    vigencia::guardar_pauta_preparada(bd, preparacion_id, c)
}

/// Al validar, el reparto es el mismo que se preparó, pero la pauta pudo cambiar sólo en sus instrucciones y la nota de
/// lo que va aparte pudo corregirse. Quien valida ve los textos de HOY: son los que se guardan (y los que se
/// imprimirán siempre), no los del día que se preparó. Devuelve lo que ha cambiado, para la auditoría.
fn poner_al_dia_los_textos(bd: &Bd, preparacion_id: i64, c: &Cargado) -> ResultadoSpd<Vec<Value>> {
    let mut cambios = Vec::new();
    for l in todas(
        bd,
        "SELECT DISTINCT tratamiento_id, fecha, pauta_version_id FROM preparacion_linea WHERE preparacion_id = ? ORDER BY tratamiento_id, fecha",
        [preparacion_id],
    )? {
        let tid = js_num(campo(&l, "tratamiento_id")) as i64;
        let fecha = js_texto(campo(&l, "fecha"));
        let antes = js_num(campo(&l, "pauta_version_id")) as i64;
        match version_de_linea(&c.aux, tid, &fecha)? {
            Some(hoy) if hoy != antes => {
                bd.run(
                    "UPDATE preparacion_linea SET pauta_version_id = ? WHERE preparacion_id = ? AND tratamiento_id = ? AND fecha = ?",
                    params![hoy, preparacion_id, tid, fecha],
                )?;
                cambios.push(json!({ "tratamientoId": tid, "fecha": fecha, "pautaVersionAntes": antes, "pautaVersionDespues": hoy }));
            }
            _ => {}
        }
    }
    for a in todas(
        bd,
        "SELECT tratamiento_id, texto FROM preparacion_aparte WHERE preparacion_id = ? ORDER BY tratamiento_id",
        [preparacion_id],
    )? {
        let tid = js_num(campo(&a, "tratamiento_id")) as i64;
        let antes = js_texto(campo(&a, "texto"));
        if let Some(hoy) = c.aux.aparte_textos.get(&tid).filter(|t| **t != antes) {
            bd.run(
                "UPDATE preparacion_aparte SET texto = ? WHERE preparacion_id = ? AND tratamiento_id = ?",
                params![hoy, preparacion_id, tid],
            )?;
            cambios.push(json!({ "tratamientoId": tid, "aparteAntes": antes, "aparteDespues": hoy }));
        }
    }
    Ok(cambios)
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
        let c = cargar_evaluacion(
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
                cambios: cambios_guardados(bd, id_de(prep))?,
            },
        )?;
        if preparado {
            if let Some(d) = desactualizada(bd, prep, &c)? {
                return lo_que_se_lleno(ctx, prep, c, d);
            }
        }
        return Ok(c);
    }
    cargar_instantanea(ctx, prep)
}

/// Por qué un blíster ya PREPARADO no es lo que toca hoy.
struct Desactualizada {
    texto: String,
    /// Ha cambiado la pauta (no sólo las cajas o la caducidad).
    por_pauta: bool,
}

/// Lo preparado tiene que ser EXACTAMENTE lo que dicen hoy la pauta y las cajas: mismas líneas (tratamiento, día,
/// momento, caja y unidades), misma medicación aparte y misma caducidad. `None` si coincide. Es la única comparación:
/// la usan la pantalla de validar (al abrir) y la propia validación.
fn desactualizada(bd: &Bd, prep: &R, c: &Cargado) -> ResultadoSpd<Option<Desactualizada>> {
    let pid = id_de(prep);
    let contraste = vigencia::contrastar(bd, prep, c)?;
    if !contraste.cambios.is_empty() {
        return Ok(Some(Desactualizada {
            texto: format!(
                "La pauta ha cambiado desde que se llenó este blíster y ya no es lo que toca. {} {HACER_DESACTUALIZADA}",
                contraste.texto()
            ),
            por_pauta: true,
        }));
    }
    let clave = |l: &R| {
        clave_linea(
            js_num(campo(l, "tratamiento_id")) as i64,
            &js_texto(campo(l, "fecha")),
            js_num(campo(l, "momento_id")) as i64,
            js_num(campo(l, "envase_id")) as i64,
            js_num(campo(l, "unidades")),
        )
    };
    let mut a: Vec<String> = todas(
        bd,
        "SELECT tratamiento_id, fecha, momento_id, envase_id, unidades FROM preparacion_linea WHERE preparacion_id = ?",
        [pid],
    )?
    .iter()
    .map(clave)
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
    let aparte_guardado: Vec<i64> = todas(
        bd,
        "SELECT tratamiento_id FROM preparacion_aparte WHERE preparacion_id = ? ORDER BY tratamiento_id",
        [pid],
    )?
    .iter()
    .map(|x| js_num(campo(x, "tratamiento_id")) as i64)
    .collect();
    let mut aparte_hoy: Vec<i64> = c.res.aparte.iter().map(|x| x.tratamiento_id).collect();
    aparte_hoy.sort_unstable();
    let caducidad_hoy = c
        .res
        .caducidad_spd
        .as_ref()
        .and_then(|x| x.caducidad_spd.as_deref());
    let igual = a == b
        && aparte_guardado == aparte_hoy
        && caducidad_hoy == Some(txt(prep, "caducidad_spd").as_str());
    Ok((!igual).then(|| Desactualizada {
        texto: format!(
            "Las cajas o la caducidad con las que se llenó este blíster han cambiado y su reparto ya no es el que toca. {HACER_DESACTUALIZADA}"
        ),
        por_pauta: false,
    }))
}

const HACER_DESACTUALIZADA: &str =
    "No se puede validar: anúlalo y vuelve a prepararlo con los datos de hoy.";

/// Un blíster preparado que se ha quedado viejo se enseña TAL COMO SE LLENÓ (lo que hay en la mesa), con el motivo por
/// el que no se puede validar: enseñar el mapa de la pauta nueva haría comparar el blíster con algo que no lleva.
fn lo_que_se_lleno(
    ctx: &dyn Contexto,
    prep: &R,
    hoy: Cargado,
    d: Desactualizada,
) -> ResultadoSpd<Cargado> {
    // Con otra pauta, lo que «falta» en las cajas usadas es consecuencia del cambio, no otro problema.
    const CONSECUENCIAS: [&str; 4] = [
        "UNIDADES_INSUFICIENTES",
        "UNIDADES_NO_CUADRAN",
        "SIN_LOTES_USADOS",
        "NADA_QUE_PREPARAR",
    ];
    let mut c = cargar_instantanea(ctx, prep)?;
    c.res.bloqueos = vec![Bloqueo {
        codigo: CodigoBloqueo::PreparacionDesactualizada,
        texto: d.texto,
    }];
    c.res.bloqueos.extend(
        hoy.res
            .bloqueos
            .into_iter()
            .filter(|b| !(d.por_pauta && CONSECUENCIAS.contains(&b.codigo.as_str()))),
    );
    c.res.avisos = hoy.res.avisos;
    c.res.validable = false;
    Ok(c)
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

// ───────────────────────── omitir, sustituir y comprobar cajas ─────────────────────────

/// Cambios pedidos desde la pantalla. La sustitución queda a nombre del rol de la sesión (el dominio exige
/// farmacéutico o titular).
pub fn cambios_de_params(
    u: &UsuarioPublico,
    omisiones: Option<&Vec<OmisionPreparacion>>,
    sustituciones: Option<&Vec<SustitucionEntrada>>,
) -> CambiosCarga {
    CambiosCarga {
        omisiones: omisiones.cloned().unwrap_or_default(),
        sustituciones: sustituciones
            .map(|v| {
                v.iter()
                    .map(|x| SustitucionPedida {
                        tratamiento_id: x.tratamiento_id,
                        cn_sustituto: normalizar_cn(&x.cn_sustituto)
                            .unwrap_or_else(|| x.cn_sustituto.clone()),
                        motivo: x.motivo.clone(),
                        descripcion_confirmada: x.confirmar_descripcion,
                        rol_autoriza: Some(rol_de(u)),
                    })
                    .collect()
            })
            .unwrap_or_default(),
        omisiones_aceptadas: false,
    }
}

/// Une los cambios ya guardados de un borrador con los nuevos. Un medicamento ya omitido o sustituido no se vuelve
/// a registrar (lo guardado no se cambia: para deshacerlo se anula el borrador).
fn unir_cambios(guardados: CambiosCarga, nuevos: &CambiosCarga) -> ResultadoSpd<CambiosCarga> {
    let mut out = guardados;
    let ya = |out: &CambiosCarga, t: i64| {
        out.omisiones.iter().any(|o| o.tratamiento_id == t)
            || out.sustituciones.iter().any(|s| s.tratamiento_id == t)
    };
    for o in &nuevos.omisiones {
        if ya(&out, o.tratamiento_id) {
            return Err(ErrorSpd::new(
                "Ese medicamento ya tiene un cambio registrado en este borrador: lo registrado no se modifica (anula el borrador si hay que rehacerlo).",
                "CAMBIO_YA_REGISTRADO",
            ));
        }
        out.omisiones.push(o.clone());
    }
    for s in &nuevos.sustituciones {
        if ya(&out, s.tratamiento_id) {
            return Err(ErrorSpd::new(
                "Ese medicamento ya tiene un cambio registrado en este borrador: lo registrado no se modifica (anula el borrador si hay que rehacerlo).",
                "CAMBIO_YA_REGISTRADO",
            ));
        }
        out.sustituciones.push(s.clone());
    }
    Ok(out)
}

/// Guarda (y audita) las omisiones y sustituciones que la evaluación ha APLICADO y que aún no estaban guardadas.
fn guardar_cambios(
    ctx: &dyn Contexto,
    bd: &Bd,
    pid: i64,
    u: &UsuarioPublico,
    pedidos: &CambiosCarga,
    c: &Cargado,
) -> ResultadoSpd<()> {
    let ahora = ahora_iso(ctx);
    for o in &c.res.omitidos {
        let existe = una(
            bd,
            "SELECT id FROM preparacion_omision WHERE preparacion_id = ? AND tratamiento_id = ?",
            params![pid, o.tratamiento_id],
        )?;
        if existe.is_some() {
            continue;
        }
        bd.run(
            "INSERT INTO preparacion_omision(preparacion_id, tratamiento_id, motivo, registrado_por, registrado_en) VALUES (?,?,?,?,?)",
            params![pid, o.tratamiento_id, o.motivo, u.id, ahora],
        )?;
        ctx.auditar(
            DatosAuditoria::new("omitir", "preparacion")
                .con_id(pid)
                .con_despues(json!({ "tratamientoId": o.tratamiento_id, "medicamento": o.nombre, "marca": spd_dominio::cambios_blister::MARCA_SALTADO }))
                .con_motivo(o.motivo.clone()),
        )?;
    }
    for s in &c.res.sustituciones {
        let existe = una(
            bd,
            "SELECT id FROM preparacion_sustitucion WHERE preparacion_id = ? AND tratamiento_id = ?",
            params![pid, s.tratamiento_id],
        )?;
        if existe.is_some() {
            continue;
        }
        let pedida = pedidos
            .sustituciones
            .iter()
            .find(|x| x.tratamiento_id == s.tratamiento_id);
        if !puede_validar(rol_de(u)) {
            return Err(ErrorSpd::new(
                "Sólo un farmacéutico o el titular puede autorizar una sustitución.",
                "PERMISO",
            ));
        }
        let rol = if u.rol == RolUsuario::Titular {
            "titular"
        } else {
            "farmaceutico"
        };
        bd.run(
            "INSERT INTO preparacion_sustitucion(preparacion_id, tratamiento_id, cn_original, cn_sustituto, motivo, apariencia_cambia, descripcion_confirmada, autorizado_por, rol_autoriza, registrado_en)
             VALUES (?,?,?,?,?,?,?,?,?,?)",
            params![
                pid,
                s.tratamiento_id,
                s.cn_original,
                s.cn_sustituto,
                s.motivo,
                i64::from(s.apariencia_cambia),
                i64::from(pedida.is_some_and(|p| p.descripcion_confirmada)),
                u.id,
                rol,
                ahora
            ],
        )?;
        ctx.auditar(
            DatosAuditoria::new("sustituir", "preparacion")
                .con_id(pid)
                .con_antes(json!({ "tratamientoId": s.tratamiento_id, "cn": s.cn_original, "medicamento": s.nombre_original }))
                .con_despues(json!({
                    "tratamientoId": s.tratamiento_id, "cn": s.cn_sustituto, "medicamento": s.nombre_sustituto,
                    "aparienciaCambia": s.apariencia_cambia,
                    "descripcionConfirmada": pedida.is_some_and(|p| p.descripcion_confirmada),
                }))
                .con_motivo(s.motivo.clone()),
        )?;
    }
    Ok(())
}

/// Comprueba y guarda cómo se comprobó cada caja al llenar. Una caja que no está en el blíster no se acepta; los
/// «datos reutilizados» pasan la regla de `cambios_blister::comprobar_reutilizacion` (confirmados, en custodia, con
/// unidades y sin caducar).
fn guardar_verificaciones(
    ctx: &dyn Contexto,
    bd: &Bd,
    pid: i64,
    u: &UsuarioPublico,
    verificaciones: &[VerificacionCaja],
    c: &Cargado,
) -> ResultadoSpd<()> {
    let hoy = hoy_iso(ctx);
    for v in verificaciones {
        let en_reparto = c
            .res
            .lineas_reparto
            .iter()
            .any(|l| l.envase_id == v.envase_id);
        let e = una(
            bd,
            "SELECT id, lote, caducidad, numero_serie, estado, unidades_restantes FROM envase WHERE id = ?",
            [v.envase_id],
        )?
        .ok_or_else(|| invalido(format!("La caja {} no existe.", v.envase_id)))?;
        if !en_reparto {
            return Err(ErrorSpd::new(
                format!(
                    "La caja {} (lote {}) no es una de las de este blíster.",
                    v.envase_id,
                    js_texto(campo(&e, "lote"))
                ),
                "CAJA_NO_DEL_BLISTER",
            ));
        }
        if v.origen == OrigenVerificacion::DatosReutilizados {
            let caja = CajaReutilizable {
                envase_id: v.envase_id,
                lote: js_texto(campo(&e, "lote")),
                caducidad: js_texto(campo(&e, "caducidad")),
                numero_serie: opt_texto(campo(&e, "numero_serie")),
                estado: js_texto(campo(&e, "estado")),
                unidades_restantes: js_num(campo(&e, "unidades_restantes")),
                en_reparto,
            };
            comprobar_reutilizacion(&caja, &hoy, v.confirmado)
                .map_err(|m| ErrorSpd::new(m, "DATOS_REUTILIZADOS_NO_VALIDOS"))?;
        }
        let r = bd.run(
            "INSERT OR IGNORE INTO preparacion_verificacion(preparacion_id, envase_id, origen, registrado_por, registrado_en) VALUES (?,?,?,?,?)",
            params![pid, v.envase_id, v.origen.como_str(), u.id, ahora_iso(ctx)],
        )?;
        if r.cambios == 1 {
            let mut d = DatosAuditoria::new("comprobar_caja", "preparacion")
                .con_id(pid)
                .con_despues(json!({ "envaseId": v.envase_id, "lote": campo(&e, "lote"), "origen": v.origen.como_str() }));
            if v.origen == OrigenVerificacion::DatosReutilizados {
                d = d.con_motivo("datos reutilizados de la última caja usada, confirmados por quien llena (sin escanear)");
            }
            ctx.auditar(d)?;
        }
    }
    Ok(())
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
            cambios: cambios_de_params(&u, p.omisiones.as_ref(), p.sustituciones.as_ref()),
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
    let id = crear_borrador(ctx, bd, &u, p, &cond, None)?;
    ctx.persistir();
    dto_de(bd, id)
}

/// Borrador de la corrección de `corrige`: mismo paciente y periodo que el original, preparado hoy, con su misma
/// validez. Pasa por las mismas comprobaciones que cualquier borrador. No persiste (lo hace quien llama, dentro de
/// su transacción).
pub(crate) fn crear_borrador_correccion(
    ctx: &dyn Contexto,
    bd: &Bd,
    u: &UsuarioPublico,
    original: &R,
) -> ResultadoSpd<i64> {
    exigir_preparador(u)?;
    let p = EvaluarPreparacionParams {
        paciente_id: js_num(campo(original, "paciente_id")),
        desde: txt(original, "fecha_inicio"),
        dias: dias_de(original),
        fecha_preparacion: hoy_iso(ctx),
        dias_validez: Some(js_num(campo(original, "validez_dias"))),
        justificacion: texto_o_null_v(campo(original, "justificacion_validez")),
        confirmar_alergias: None,
        omisiones: None,
        sustituciones: None,
    };
    let cond = Condiciones {
        temperatura: None,
        humedad: None,
        observaciones: None,
    };
    crear_borrador(ctx, bd, u, &p, &cond, Some(id_de(original)))
}

/// Evalúa y guarda un borrador (con su reparto, sus cambios y su auditoría). `corrige`: el blíster al que corrige.
fn crear_borrador(
    ctx: &dyn Contexto,
    bd: &Bd,
    u: &UsuarioPublico,
    p: &EvaluarPreparacionParams,
    cond: &Condiciones,
    corrige: Option<i64>,
) -> ResultadoSpd<i64> {
    let u = u.clone();
    if es_fecha_iso(&p.fecha_preparacion) && p.fecha_preparacion > hoy_iso(ctx) {
        return Err(ErrorSpd::new(
            format!(
                "La fecha de preparación ({}) es futura: un SPD se prepara hoy o antes, nunca en el futuro.",
                formato_fecha(&p.fecha_preparacion)
            ),
            "FECHA_PREPARACION_FUTURA",
        ));
    }
    let cambios = cambios_de_params(&u, p.omisiones.as_ref(), p.sustituciones.as_ref());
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
            cambios: cambios.clone(),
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
                "INSERT INTO preparacion(id_publico, paciente_id, fecha_inicio, fecha_fin, caducidad_spd, validez_dias, fuera_de_estandar, justificacion_validez, estado, temperatura, humedad, observaciones, corrige_preparacion_id)
                 VALUES (?,?,?,?,?,?,?,?, 'borrador', ?,?,?,?)",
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
                    cond.observaciones,
                    corrige
                ],
            )?
            .ultimo_id;
        guardar_reparto(bd, nuevo, &c)?;
        guardar_cambios(ctx, bd, nuevo, &u, &cambios, &c)?;
        // Lo que se estuviera llenando de este blíster pasa a ser de este borrador. Una corrección es OTRO blíster
        // físico del mismo periodo: no hereda nada.
        if corrige.is_none() {
            llenado::enlazar_borrador(bd, nuevo, p.paciente_id, &p.desde, p.dias)?;
        }
        let material = super::tarjeta::anotar_material(bd, nuevo, &c.aux.ajustes.disposicion)?;
        let mut d = DatosAuditoria::new("crear", "preparacion").con_id(nuevo).con_despues(json!({
            "estado": "borrador", "pacienteId": p.paciente_id, "desde": p.desde, "hasta": fin,
            "fechaPreparacion": p.fecha_preparacion, "caducidadSpd": caducidad, "validezDias": dias_validez,
            "fueraDeEstandar": cad.fuera_de_estandar, "lineas": c.res.lineas_reparto.len(), "aparte": c.res.aparte.len(),
            "tarjeta": material, "corrigeA": corrige,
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
    Ok(id)
}

pub fn marcar_preparada(ctx: &dyn Contexto, id: f64) -> ResultadoSpd<PreparacionDto> {
    marcar_preparada_con(ctx, id, None)
}

/// `marcarPreparada(id, opciones?)`: con omisiones o sustituciones nuevas, cómo se comprobó cada caja y las
/// condiciones de la sala (si no se anotaron al crear el borrador).
pub fn marcar_preparada_con(
    ctx: &dyn Contexto,
    id: f64,
    opciones: Option<&OpcionesMarcarPreparada>,
) -> ResultadoSpd<PreparacionDto> {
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
    let nuevos = cambios_de_params(
        &u,
        opciones.and_then(|o| o.omisiones.as_ref()),
        opciones.and_then(|o| o.sustituciones.as_ref()),
    );
    let cambios = unir_cambios(cambios_guardados(bd, pid)?, &nuevos)?;
    let cond = match opciones {
        Some(o) if o.temperatura.is_some() || o.humedad.is_some() || o.observaciones.is_some() => {
            Some(condiciones(
                o.temperatura,
                o.humedad,
                o.observaciones.as_deref(),
            )?)
        }
        _ => None,
    };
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
            cambios: cambios.clone(),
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
    let llenado = llenado::exigir_del_reparto(bd, &prep, &c)?;
    bd.transaccion(|bd| {
        bd.run("DELETE FROM preparacion_linea WHERE preparacion_id = ?", [pid])?;
        bd.run("DELETE FROM preparacion_aparte WHERE preparacion_id = ?", [pid])?;
        bd.run("DELETE FROM preparacion_pauta WHERE preparacion_id = ?", [pid])?;
        let r = bd.run(
            "UPDATE preparacion SET estado = 'preparado', preparado_por = ?, preparado_en = ?, caducidad_spd = ?, fuera_de_estandar = ?
              WHERE id = ? AND estado = 'borrador'",
            params![u.id, ahora_iso(ctx), caducidad, i64::from(cad.fuera_de_estandar), pid],
        )?;
        if r.cambios != 1 {
            return Err(ErrorSpd::new("La preparación ha cambiado de estado mientras se marcaba: vuelve a abrirla.", "ESTADO"));
        }
        guardar_reparto(bd, pid, &c)?;
        guardar_cambios(ctx, bd, pid, &u, &nuevos, &c)?;
        if let Some(l) = llenado {
            llenado::cerrar_preparado(ctx, bd, l)?;
        }
        if let Some(v) = opciones.and_then(|o| o.verificaciones.as_ref()) {
            guardar_verificaciones(ctx, bd, pid, &u, v, &c)?;
        }
        if let Some(cd) = &cond {
            // Sólo se anota lo que faltaba: lo ya registrado al crear el borrador no se pisa.
            bd.run(
                "UPDATE preparacion SET temperatura = COALESCE(temperatura, ?), humedad = COALESCE(humedad, ?), observaciones = COALESCE(observaciones, ?) WHERE id = ?",
                params![cd.temperatura, cd.humedad, cd.observaciones, pid],
            )?;
        }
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
        envase_id: i64,
        unidades: f64,
    }
    let guardadas: Vec<Guardada> = todas(
        bd,
        "SELECT envase_id, unidades FROM preparacion_linea WHERE preparacion_id = ?",
        [pid],
    )?
    .iter()
    .map(|l| Guardada {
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
            cambios: CambiosCarga {
                omisiones_aceptadas: opciones.and_then(|o| o.aceptar_omisiones) == Some(true),
                ..cambios_guardados(bd, pid)?
            },
        },
    )?;
    // Lo preparado tiene que ser exactamente lo que dicen hoy la pauta y las cajas. Si ha cambiado la pauta se dice eso
    // antes que nada: lo demás (faltan unidades del medicamento nuevo…) es su consecuencia.
    let vieja = desactualizada(bd, &prep, &c)?;
    if let Some(d) = vieja.as_ref().filter(|d| d.por_pauta) {
        return Err(ErrorSpd::new(d.texto.clone(), "PREPARACION_DESACTUALIZADA"));
    }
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

    if let Some(d) = vieja {
        return Err(ErrorSpd::new(d.texto, "PREPARACION_DESACTUALIZADA"));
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
            if c.res.omitidos.is_empty() {
                None
            } else {
                Some(format!(
                    "medicamentos saltados aceptados por el farmacéutico: {}",
                    c.res.omitidos.iter().map(|o| format!("{} ({})", o.nombre, o.motivo)).collect::<Vec<_>>().join(" | ")
                ))
            },
            if c.res.sustituciones.is_empty() {
                None
            } else {
                Some(format!(
                    "sustituciones revisadas: {}",
                    c.res.sustituciones.iter().map(|x| format!("{} → {}", x.cn_original, x.cn_sustituto)).collect::<Vec<_>>().join(" | ")
                ))
            },
        ]
        .into_iter()
        .flatten()
        .collect();
        if !c.res.omitidos.is_empty() {
            bd.run(
                "UPDATE preparacion_omision SET aceptada_por = ?, aceptada_en = ? WHERE preparacion_id = ? AND aceptada_por IS NULL",
                params![u.id, ahora_iso(ctx), pid],
            )?;
        }
        let consumo_json: Vec<Value> =
            consumo.iter().map(|(envase_id, cuartos)| json!({ "envaseId": envase_id, "unidades": cuartos / 4.0 })).collect();
        let mut despues = json!({
            "estado": "validado", "validadoPor": u.id, "consumo": consumo_json,
            "caducidadSpd": campo(&prep, "caducidad_spd"),
        });
        let textos = poner_al_dia_los_textos(bd, pid, &c)?;
        if !textos.is_empty() {
            despues["textosActualizados"] = Value::Array(textos);
        }
        let mut d = DatosAuditoria::new("validar", "preparacion")
            .con_id(pid)
            .con_antes(json!({ "estado": "preparado" }))
            .con_despues(despues)
            .a_nombre_de(Some(u.id));
        if !motivo.is_empty() {
            d = d.con_motivo(motivo.join("; "));
        }
        ctx.auditar(d)
    })?;
    ctx.persistir();
    dto_de(bd, pid)
}

/// `registrarEntrega`: ver `entrega::registrar_entrega` (quién recoge, documento, firma y auditoría).
pub fn registrar_entrega(
    ctx: &dyn Contexto,
    id: f64,
    e: Option<&EntregaEntrada>,
) -> ResultadoSpd<PreparacionDto> {
    super::entrega::registrar_entrega(ctx, id, e)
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
    anular_dentro(ctx, bd, &prep, &m, true)?;
    ctx.persistir();
    dto_de(bd, id_de(&prep))
}

/// Anula `prep` (ya comprobado quién puede y el motivo) en su transacción, o en un savepoint si ya hay una abierta:
/// si estaba validado devuelve las unidades a las cajas (auditado caja a caja); si estaba entregado NO las devuelve.
/// Con `anotar_observaciones` la nota (unidades devueltas o no…) se añade a las observaciones del blíster; la
/// corrección no lo hace (el original sólo cambia su estado y los datos de la anulación: lo demás queda en su
/// registro de corrección y en la auditoría). No persiste.
pub(crate) fn anular_dentro(
    ctx: &dyn Contexto,
    bd: &Bd,
    prep: &R,
    m: &str,
    anotar_observaciones: bool,
) -> ResultadoSpd<()> {
    let estado = txt(prep, "estado");
    let pid = id_de(prep);
    let m = m.to_string();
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
        if veraz(campo(prep, "observaciones")) {
            partes.push(txt(prep, "observaciones"));
        }
        if !nota.is_empty() && anotar_observaciones {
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
        llenado::cerrar_anulado(ctx, bd, pid, &m)?;
        ctx.auditar(
            DatosAuditoria::new("anular", "preparacion")
                .con_id(pid)
                .con_antes(json!({ "estado": estado }))
                .con_despues(json!({ "estado": "anulado", "unidadesDevueltas": estado == "validado" }))
                .con_motivo(if estado == "entregado" { format!("{m} (entregada: unidades NO devueltas)") } else { m.clone() }),
        )
    })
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

/// Líneas guardadas de una preparación, resumidas para la auditoría (tratamiento, día, momento, caja, unidades).
fn lineas_para_auditar(bd: &Bd, pid: i64) -> ResultadoSpd<Vec<Value>> {
    Ok(todas(
        bd,
        "SELECT tratamiento_id, fecha, momento_id, envase_id, unidades FROM preparacion_linea WHERE preparacion_id = ? ORDER BY id",
        [pid],
    )?
    .iter()
    .map(|l| {
        json!({
            "tratamientoId": campo(l, "tratamiento_id"), "fecha": campo(l, "fecha"),
            "momentoId": campo(l, "momento_id"), "envaseId": campo(l, "envase_id"), "unidades": campo(l, "unidades"),
        })
    })
    .collect())
}

/// `rehacerRepartoBorrador`: se ha añadido (o corregido) una caja a mitad del llenado y el BORRADOR guardado tiene que
/// repartir con las cajas de ahora. Se vuelve a evaluar con los datos actuales (como al crearlo) y se sustituyen sus
/// líneas, con auditoría de las de antes y las de después y el motivo.
///
/// Sólo un borrador: un blíster preparado (o validado, o entregado) tiene el reparto congelado y NO se toca; para
/// usar otra caja hay que anularlo y prepararlo de nuevo.
pub fn rehacer_reparto_borrador(
    ctx: &dyn Contexto,
    id: f64,
    motivo: Option<&str>,
) -> ResultadoSpd<PreparacionConEvaluacion> {
    let u = exigir_sesion(ctx)?;
    exigir_preparador(&u)?;
    let bd = bd(ctx)?;
    let prep = leer_prep(bd, id)?;
    let estado = txt(&prep, "estado");
    if estado != "borrador" {
        return Err(ErrorSpd::new(
            format!(
                "El blíster ya está «{estado}»: su reparto (qué caja y qué lote va en cada alvéolo) está congelado y no se cambia. Si de verdad hace falta otra caja, anúlalo y prepáralo de nuevo."
            ),
            "ESTADO",
        ));
    }
    let m = motivo.map(trim_js).unwrap_or("");
    if longitud_js(m) < 5 {
        return Err(invalido("Indica el motivo (al menos 5 caracteres)."));
    }
    let pid = id_de(&prep);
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
            cambios: cambios_guardados(bd, pid)?,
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
            format!("No se puede rehacer el reparto: {}", textos(&bloqueos)),
            "BLOQUEOS",
        ));
    }
    let caducidad = c
        .res
        .caducidad_spd
        .as_ref()
        .filter(|x| x.ok)
        .and_then(|x| x.caducidad_spd.clone().map(|s| (s, x.fuera_de_estandar)))
        .filter(|(s, _)| !s.is_empty())
        .ok_or_else(|| {
            ErrorSpd::new(
                "No se puede rehacer el reparto: no se ha podido calcular la caducidad del SPD.",
                "BLOQUEOS",
            )
        })?;
    bd.transaccion(|bd| {
        let antes = lineas_para_auditar(bd, pid)?;
        bd.run("DELETE FROM preparacion_linea WHERE preparacion_id = ?", [pid])?;
        bd.run("DELETE FROM preparacion_aparte WHERE preparacion_id = ?", [pid])?;
        bd.run("DELETE FROM preparacion_pauta WHERE preparacion_id = ?", [pid])?;
        let r = bd.run(
            "UPDATE preparacion SET caducidad_spd = ?, fuera_de_estandar = ? WHERE id = ? AND estado = 'borrador'",
            params![caducidad.0, i64::from(caducidad.1), pid],
        )?;
        if r.cambios != 1 {
            return Err(ErrorSpd::new("La preparación ha cambiado de estado mientras se rehacía el reparto: vuelve a abrirla.", "ESTADO"));
        }
        guardar_reparto(bd, pid, &c)?;
        let despues = lineas_para_auditar(bd, pid)?;
        ctx.auditar(
            DatosAuditoria::new("modificar", "preparacion")
                .con_id(pid)
                .con_antes(json!({ "estado": "borrador", "caducidadSpd": campo(&prep, "caducidad_spd"), "lineas": antes }))
                .con_despues(json!({ "estado": "borrador", "caducidadSpd": caducidad.0, "lineas": despues, "cajas": ids_cajas(&c) }))
                .con_motivo(format!("Reparto rehecho durante la preparación: {m}")),
        )
    })?;
    ctx.persistir();
    let prep = leer_prep(bd, pid as f64)?;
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
