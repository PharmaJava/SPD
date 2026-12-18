//! Residencias y centros por lotes: `loteResidencia`, `entregarLoteResidencia`, `vistaHojaLote` y
//! `vistaJustificanteLote`.
//!
//! ⚠️ El lote es una LISTA DE TRABAJO. Cada blíster se prepara, se valida y se entrega con sus propias comprobaciones
//! (las mismas funciones que para un paciente suelto): aquí nada se valida en bloque ni se salta un bloqueo. La
//! entrega por lotes es, por debajo, una entrega por blíster: cada una con su fila en `entrega`, su auditoría y las
//! mismas barreras (validado, sin alerta de calidad); las agrupa un albarán del centro (`albaran_entrega`).

use rusqlite::params;
use serde_json::json;
use spd_dominio::etiquetas::escapar_html as esc;
use spd_dominio::js::trim_js;
use spd_dominio::lote_residencia::{
    clasificar, ordenar_y_agrupar, seleccion_entrega, siguiente_por_preparar, EstadoBlisterLote,
    EstadoPreparacionLote, FilaLote, FueraDeEntrega, GrupoLote,
};
use spd_dominio::preparacion::{Bloqueo, CodigoBloqueo};
use spd_dominio::recogida::{
    comprobar_recogida, documento_enmascarado, DatosRecogida, RelacionRecoge,
};

use super::carga::{alertas_sobre_cajas, cargar_evaluacion, OpcionesCarga};
use super::ciclo::{cargado_de, exigir_sin_solape, leer_prep};
use super::entrega::{
    comprobar_entregable, decodificar_firma, escribir_entrega, fecha_hora_local, html_firma,
    linea_farmacia, politica, Recoge, CSS_JUSTIFICANTE,
};
use super::util::*;
use crate::bd::Bd;
use crate::clinica::comun::sumar_dias;
use crate::clinica::pacientes::leer_centro;
use crate::contexto::{Contexto, DatosAuditoria};
use crate::contrato::{
    BlisterEntregado, CentroDto, LoteResidenciaDto, PeticionEntregaLote, PeticionLote,
    ResultadoEntregaLote, ResumenLote, TipoDocumento, UsuarioPublico, VistaImprimible,
};
use crate::error::{ErrorSpd, ResultadoSpd};

/// Centro, periodo y su último día, ya comprobados.
struct Periodo {
    centro: CentroDto,
    desde: String,
    dias: i64,
    hasta: String,
}

fn periodo(bd: &Bd, centro_id: f64, desde: &str, dias: f64) -> ResultadoSpd<Periodo> {
    if !(centro_id.is_finite() && centro_id.fract() == 0.0 && centro_id > 0.0) {
        return Err(invalido("Elige un centro."));
    }
    let centro =
        leer_centro(bd, centro_id as i64)?.ok_or_else(|| no_encontrado("El centro no existe."))?;
    if !es_fecha_iso(desde) {
        return Err(invalido(
            "El primer día del periodo no es una fecha válida.",
        ));
    }
    if !(dias.is_finite() && dias.fract() == 0.0 && (1.0..=28.0).contains(&dias)) {
        return Err(invalido("El periodo debe ser de 1 a 28 días."));
    }
    let dias = dias as i64;
    let hasta = sumar_dias(desde, dias - 1)?;
    Ok(Periodo {
        centro,
        desde: desde.to_string(),
        dias,
        hasta,
    })
}

fn estado_lote(estado: &str) -> Option<EstadoPreparacionLote> {
    match estado {
        "borrador" => Some(EstadoPreparacionLote::Borrador),
        "preparado" => Some(EstadoPreparacionLote::Preparado),
        "validado" => Some(EstadoPreparacionLote::Validado),
        "entregado" => Some(EstadoPreparacionLote::Entregado),
        _ => None,
    }
}

/// La preparación del periodo EXACTO de un paciente (la más reciente que no esté anulada). Una que empiece otro día
/// o dure otra cosa no es «la del lote»: si se solapa, la evaluación lo dice como bloqueo.
fn preparacion_del_periodo(bd: &Bd, paciente_id: i64, p: &Periodo) -> ResultadoSpd<Option<R>> {
    una(
        bd,
        "SELECT * FROM preparacion WHERE paciente_id = ? AND fecha_inicio = ? AND fecha_fin = ? AND estado <> 'anulado' ORDER BY id DESC LIMIT 1",
        params![paciente_id, p.desde, p.hasta],
    )
}

/// Una fila del lote: el estado del blíster de un paciente con los datos de AHORA.
fn fila_de(
    ctx: &dyn Contexto,
    bd: &Bd,
    u: &UsuarioPublico,
    paciente: &R,
    p: &Periodo,
) -> ResultadoSpd<FilaLote> {
    let paciente_id = js_num(campo(paciente, "id")) as i64;
    let prep = preparacion_del_periodo(bd, paciente_id, p)?;
    let estado = prep
        .as_ref()
        .and_then(|x| estado_lote(&js_texto(campo(x, "estado"))));
    let mut alertas: Vec<String> = Vec::new();
    // Lo que no se puede evaluar (un error) se enseña como bloqueo: ante la duda, no se da por bueno.
    let evaluado = match (&prep, estado) {
        (_, Some(EstadoPreparacionLote::Entregado)) => Ok(Vec::new()),
        (Some(x), Some(EstadoPreparacionLote::Validado)) => {
            let ids: Vec<i64> = todas(
                bd,
                "SELECT DISTINCT envase_id FROM preparacion_linea WHERE preparacion_id = ?",
                [js_num(campo(x, "id")) as i64],
            )?
            .iter()
            .map(|l| js_num(campo(l, "envase_id")) as i64)
            .collect();
            alertas = alertas_sobre_cajas(bd, &ids)?;
            Ok(Vec::new())
        }
        (Some(x), Some(_)) => cargado_de(ctx, bd, x, u).map(|c| c.res.bloqueos),
        _ => cargar_evaluacion(
            ctx,
            &OpcionesCarga {
                paciente_id: paciente_id as f64,
                desde: p.desde.clone(),
                dias: p.dias as f64,
                fecha_preparacion: hoy_iso(ctx),
                dias_validez: None,
                justificacion: None,
                rol: Some(rol_de(u)),
                solo_envases: None,
                confirmar_alergias: false,
                excluir_preparacion_id: None,
                cambios: Default::default(),
            },
        )
        .map(|c| c.res.bloqueos),
    };
    // Otro blíster ya preparado (o más) que se solapa con el periodo: la misma barrera que al guardar y validar.
    let evaluado = evaluado.map(|mut bloqueos| {
        if !matches!(
            estado,
            Some(EstadoPreparacionLote::Validado | EstadoPreparacionLote::Entregado)
        ) {
            let propio = prep.as_ref().map_or(0, |x| js_num(campo(x, "id")) as i64);
            if let Err(e) = exigir_sin_solape(bd, paciente_id as f64, propio, &p.desde, &p.hasta) {
                bloqueos.push(Bloqueo {
                    codigo: CodigoBloqueo::PeriodoSolapado,
                    texto: e.mensaje,
                });
            }
        }
        bloqueos
    });
    let c = match evaluado {
        Ok(bloqueos) => clasificar(estado, &bloqueos, &alertas),
        Err(e) => spd_dominio::lote_residencia::Clasificacion {
            estado: EstadoBlisterLote::Bloqueado,
            motivos: vec![format!("No se ha podido revisar: {}", e.mensaje)],
            pendientes_validar: Vec::new(),
        },
    };
    Ok(FilaLote {
        paciente_id,
        nombre: nombre_completo(paciente),
        planta: opt_texto(campo(paciente, "planta")),
        habitacion: opt_texto(campo(paciente, "habitacion")),
        estado: c.estado,
        preparacion_id: prep.as_ref().map(|x| js_num(campo(x, "id")) as i64),
        id_publico: prep.as_ref().map(|x| js_texto(campo(x, "id_publico"))),
        motivos: c.motivos,
        pendientes_validar: c.pendientes_validar,
    })
}

/// Filas del lote ya ordenadas (planta, habitación, nombre) y agrupadas por planta.
fn grupos_del_lote(
    ctx: &dyn Contexto,
    bd: &Bd,
    u: &UsuarioPublico,
    p: &Periodo,
) -> ResultadoSpd<Vec<GrupoLote>> {
    let pacientes = todas(
        bd,
        "SELECT id, nombre, apellido1, apellido2, planta, habitacion FROM paciente WHERE centro_id = ? AND estado = 'activo' ORDER BY id",
        [p.centro.id],
    )?;
    let mut filas = Vec::with_capacity(pacientes.len());
    for pa in &pacientes {
        filas.push(fila_de(ctx, bd, u, pa, p)?);
    }
    Ok(ordenar_y_agrupar(filas))
}

fn resumen(grupos: &[GrupoLote]) -> ResumenLote {
    let mut r = ResumenLote::default();
    for f in grupos.iter().flat_map(|g| g.filas.iter()) {
        r.total += 1;
        *match f.estado {
            EstadoBlisterLote::SinEmpezar => &mut r.sin_empezar,
            EstadoBlisterLote::Bloqueado => &mut r.bloqueado,
            EstadoBlisterLote::PorLlenar => &mut r.por_llenar,
            EstadoBlisterLote::PorValidar => &mut r.por_validar,
            EstadoBlisterLote::Listo => &mut r.listo,
            EstadoBlisterLote::Entregado => &mut r.entregado,
        } += 1;
    }
    r
}

fn en_orden(grupos: &[GrupoLote]) -> Vec<FilaLote> {
    grupos
        .iter()
        .flat_map(|g| g.filas.iter().cloned())
        .collect()
}

/// `loteResidencia`: los pacientes activos del centro y el estado de su blíster del periodo.
pub fn lote_residencia(
    ctx: &dyn Contexto,
    p: Option<&PeticionLote>,
) -> ResultadoSpd<LoteResidenciaDto> {
    let u = exigir_sesion(ctx)?;
    let bd = bd(ctx)?;
    let p = p.ok_or_else(|| invalido("Elige un centro y un periodo."))?;
    let per = periodo(bd, p.centro_id, &p.desde, p.dias)?;
    let grupos = grupos_del_lote(ctx, bd, &u, &per)?;
    let actual = p
        .actual_paciente_id
        .filter(|x| x.is_finite() && x.fract() == 0.0)
        .map(|x| x as i64);
    let siguiente = siguiente_por_preparar(&en_orden(&grupos), actual);
    let resumen = resumen(&grupos);
    // Se han leído datos de varios pacientes: queda rastro (sin datos de salud en la entrada).
    ctx.auditar(
        DatosAuditoria::new("ver", "centro")
            .con_id(per.centro.id)
            .con_motivo(format!(
                "lote de blísteres del {} al {} ({} pacientes)",
                per.desde, per.hasta, resumen.total
            )),
    )?;
    Ok(LoteResidenciaDto {
        centro: per.centro,
        desde: per.desde,
        hasta: per.hasta,
        dias: per.dias,
        grupos,
        resumen,
        siguiente_paciente_id: siguiente,
    })
}

/// Contacto del paciente que puede recoger y cuyo documento es `documento` (si lo hay).
fn autorizado_con_documento(
    bd: &Bd,
    paciente_id: i64,
    documento: Option<&str>,
) -> ResultadoSpd<Option<i64>> {
    let Some(doc) = documento else {
        return Ok(None);
    };
    for ct in todas(
        bd,
        "SELECT id, tipo, dni_nie, autorizado_recoger FROM contacto WHERE paciente_id = ? AND baja_en IS NULL AND dni_nie IS NOT NULL ORDER BY id",
        [paciente_id],
    )? {
        let puede = js_num(campo(&ct, "autorizado_recoger")) == 1.0
            || campo(&ct, "tipo").as_str() == Some("representante_legal");
        if puede && spd_dominio::documento_identidad::mismo_documento(doc, &js_texto(campo(&ct, "dni_nie"))) {
            return Ok(Some(js_num(campo(&ct, "id")) as i64));
        }
    }
    Ok(None)
}

/// `entregarLoteResidencia`: la residencia recoge, en un solo acto, los blísteres LISTOS que la persona ha visto. Por
/// debajo, una entrega por blíster con sus comprobaciones. Los que no estén listos no entran y se dice cuáles son.
pub fn entregar_lote(
    ctx: &dyn Contexto,
    p: Option<&PeticionEntregaLote>,
) -> ResultadoSpd<ResultadoEntregaLote> {
    let u = exigir_sesion(ctx)?;
    let bd = bd(ctx)?;
    let p = p.ok_or_else(|| invalido("Faltan los datos de la entrega."))?;
    let per = periodo(bd, p.centro_id, &p.desde, p.dias)?;
    let r = &p.recoge;
    let relacion = r.relacion.unwrap_or(RelacionRecoge::Residencia);
    if relacion == RelacionRecoge::Paciente {
        return Err(invalido(
            "Una entrega por lotes la recoge otra persona, no cada paciente: usa la entrega de un blíster.",
        ));
    }
    let firma = decodificar_firma(r.firma_png.as_deref())?;
    let pedidas: Vec<i64> = p
        .preparacion_ids
        .iter()
        .filter(|x| x.is_finite() && x.fract() == 0.0 && **x > 0.0)
        .map(|x| *x as i64)
        .collect();
    if pedidas.is_empty() {
        return Err(invalido("No hay ningún blíster elegido para entregar."));
    }

    // El estado de AHORA: lo que la persona vio puede haber cambiado (una alerta, otra entrega…).
    let grupos = grupos_del_lote(ctx, bd, &u, &per)?;
    let filas = en_orden(&grupos);
    let (listas, _) = seleccion_entrega(&filas);
    let mut no_entregados: Vec<FueraDeEntrega> = Vec::new();
    for id in &pedidas {
        if listas.contains(id) {
            continue;
        }
        let f = filas.iter().find(|f| f.preparacion_id == Some(*id));
        no_entregados.push(FueraDeEntrega {
            paciente_id: f.map_or(0, |f| f.paciente_id),
            nombre: f.map_or_else(|| format!("Blíster {id}"), |f| f.nombre.clone()),
            estado: f.map_or(EstadoBlisterLote::Bloqueado, |f| f.estado),
            motivo: match f.map(|f| f.estado) {
                None => "No es un blíster de este centro y periodo.".into(),
                Some(EstadoBlisterLote::Entregado) => "Ya estaba entregado.".into(),
                Some(_) => seleccion_entrega(std::slice::from_ref(f.expect("hay fila")))
                    .1
                    .into_iter()
                    .next()
                    .map_or_else(|| "No está listo.".into(), |x| x.motivo),
            },
        });
    }
    let a_entregar: Vec<&FilaLote> = filas
        .iter()
        .filter(|f| {
            f.preparacion_id
                .is_some_and(|id| pedidas.contains(&id) && listas.contains(&id))
        })
        .collect();
    if a_entregar.is_empty() {
        return Err(ErrorSpd::new(
            "Ninguno de los blísteres elegidos está listo para entregar.",
            "NADA_QUE_ENTREGAR",
        ));
    }

    // Quién recoge: la regla del dominio, paciente a paciente (en unos puede ser un autorizado y en otros no).
    let pol = politica(bd)?;
    let mut recogidas: Vec<(&FilaLote, Recoge)> = Vec::new();
    let mut sin_autorizar: Vec<String> = Vec::new();
    for f in &a_entregar {
        let doc_norm = r
            .documento
            .as_deref()
            .map(spd_dominio::documento_identidad::normalizar_documento);
        let contacto = if r.documento_extranjero == Some(true) {
            None
        } else {
            autorizado_con_documento(bd, f.paciente_id, doc_norm.as_deref())?
        };
        let datos = DatosRecogida {
            nombre: &r.nombre,
            documento: r.documento.as_deref(),
            documento_extranjero: r.documento_extranjero == Some(true),
            relacion,
            contacto_autorizado: contacto.is_some(),
            documento_en_ficha: None,
            confirmar_no_autorizado: true, // se decide abajo, para todo el lote a la vez
        };
        let valida =
            comprobar_recogida(&datos, pol).map_err(|e| ErrorSpd::new(e.texto, e.codigo))?;
        if valida.no_autorizado {
            sin_autorizar.push(f.nombre.clone());
        }
        recogidas.push((
            f,
            Recoge {
                valida,
                contacto_id: contacto,
                firma: firma.clone(),
            },
        ));
    }
    if !sin_autorizar.is_empty() && r.confirmar_no_autorizado != Some(true) {
        return Err(ErrorSpd::new(
            format!(
                "{} no figura como autorizado para recoger en {} de los {} blísteres ({}). Confirma que se le entregan igualmente (queda anotado en cada entrega).",
                trim_js(&r.nombre),
                sin_autorizar.len(),
                recogidas.len(),
                sin_autorizar.join(", ")
            ),
            "RECOGE_NO_AUTORIZADO",
        ));
    }

    let primera = &recogidas[0].1.valida;
    let tipo = primera.tipo_documento.map(TipoDocumento::como_str);
    let observaciones = p.observaciones.as_deref();
    let resultado = bd.transaccion(|bd| -> ResultadoSpd<ResultadoEntregaLote> {
        let id_publico = uuid_v4();
        let albaran = bd
            .run(
                "INSERT INTO albaran_entrega(id_publico, centro_id, fecha, entregado_por, recibido_por, firma, observaciones,
                   periodo_desde, periodo_dias, recibido_documento, recibido_tipo_documento, recibido_relacion, recibido_no_autorizado)
                 VALUES (?,?,?,?,?,?,?,?,?,?,?,?,?)",
                params![
                    id_publico,
                    per.centro.id,
                    hoy_iso(ctx),
                    u.id,
                    primera.nombre,
                    firma,
                    texto_o_null(observaciones),
                    per.desde,
                    per.dias,
                    primera.documento,
                    tipo,
                    relacion.como_str(),
                    i64::from(!sin_autorizar.is_empty())
                ],
            )?
            .ultimo_id;
        let mut entregados = Vec::new();
        let mut fallidos = Vec::new();
        for (f, rec) in &recogidas {
            let prep_id = f.preparacion_id.expect("sólo entran filas con preparación");
            // Cada blíster, con SUS comprobaciones de entrega (validado, sin alerta de calidad) y en su savepoint:
            // si uno falla, los demás siguen y se dice cuál y por qué.
            let intento = leer_prep(bd, prep_id as f64).and_then(|prep| {
                comprobar_entregable(bd, &prep)?;
                escribir_entrega(ctx, bd, &u, &prep, rec, observaciones, Some(albaran))
            });
            match intento {
                Ok(entrega_id) => entregados.push(BlisterEntregado {
                    preparacion_id: prep_id,
                    paciente_id: f.paciente_id,
                    nombre: f.nombre.clone(),
                    entrega_id,
                }),
                Err(e) => fallidos.push(FueraDeEntrega {
                    paciente_id: f.paciente_id,
                    nombre: f.nombre.clone(),
                    estado: f.estado,
                    motivo: e.mensaje,
                }),
            }
        }
        if entregados.is_empty() {
            return Err(ErrorSpd::new(
                format!(
                    "No se ha entregado ninguno: {}",
                    fallidos.iter().map(|f| format!("{}: {}", f.nombre, f.motivo)).collect::<Vec<_>>().join(" · ")
                ),
                "NADA_QUE_ENTREGAR",
            ));
        }
        ctx.auditar(
            DatosAuditoria::new("entregar_lote", "centro")
                .con_id(per.centro.id)
                .con_despues(json!({
                    "albaranId": albaran, "periodo": [per.desde, per.hasta],
                    "recoge": primera.nombre, "relacion": relacion.como_str(),
                    "documento": primera.documento.as_deref().map(documento_enmascarado),
                    "entregados": entregados.iter().map(|e| e.preparacion_id).collect::<Vec<_>>(),
                    "noEntregados": fallidos.len() + no_entregados.len(),
                    "firma": firma.is_some(),
                }))
                .con_motivo(if sin_autorizar.is_empty() {
                    "Entrega por lotes al centro".to_string()
                } else {
                    format!(
                        "Entrega por lotes; quien recoge no figura como autorizado en {} pacientes: confirmado al entregar",
                        sin_autorizar.len()
                    )
                }),
        )?;
        Ok(ResultadoEntregaLote {
            albaran_id: albaran,
            id_publico,
            entregados,
            no_entregados: fallidos,
        })
    })?;
    ctx.persistir();
    let mut resultado = resultado;
    resultado.no_entregados.extend(no_entregados);
    Ok(resultado)
}

/// Tabla de una planta para la hoja impresa.
fn tabla_planta(g: &GrupoLote) -> String {
    let filas: String = g
        .filas
        .iter()
        .map(|f| {
            let codigo = f
                .id_publico
                .as_deref()
                .map(|x| format!("SPD-{}", x.replace('-', "").chars().take(8).collect::<String>().to_uppercase()))
                .unwrap_or_else(|| "—".into());
            let detalle = f.motivos.join(" ");
            format!(
                "<tr><td>{}</td><td>{}</td><td>{}</td><td><b>{}</b>{}</td><td><span class=\"caja\"></span></td></tr>",
                esc(f.habitacion.as_deref().unwrap_or("—")),
                esc(&f.nombre),
                esc(&codigo),
                esc(f.estado.etiqueta()),
                if detalle.is_empty() { String::new() } else { format!("<br><small>{}</small>", esc(&detalle)) }
            )
        })
        .collect();
    format!("<table><thead><tr><th>Habitación</th><th>Paciente</th><th>Blíster</th><th>Estado</th><th>Revisado</th></tr></thead><tbody>{filas}</tbody></table>")
}

/// `vistaHojaLote`: una hoja por planta con los blísteres del lote y su estado (o sólo la planta pedida).
pub fn vista_hoja_lote(
    ctx: &dyn Contexto,
    p: Option<&PeticionLote>,
) -> ResultadoSpd<VistaImprimible> {
    let u = exigir_sesion(ctx)?;
    let bd = bd(ctx)?;
    let p = p.ok_or_else(|| invalido("Elige un centro y un periodo."))?;
    let per = periodo(bd, p.centro_id, &p.desde, p.dias)?;
    let grupos = grupos_del_lote(ctx, bd, &u, &per)?;
    let pedida = p
        .planta
        .as_deref()
        .map(trim_js)
        .filter(|x| !x.is_empty())
        .map(|x| spd_dominio::aptitud_spd::normalizar(Some(x)));
    let elegidos: Vec<&GrupoLote> = grupos
        .iter()
        .filter(|g| match &pedida {
            None => true,
            Some(n) => {
                g.planta
                    .as_deref()
                    .map(|x| spd_dominio::aptitud_spd::normalizar(Some(x)))
                    .as_ref()
                    == Some(n)
            }
        })
        .collect();
    if elegidos.is_empty() {
        return Err(invalido("No hay pacientes de esa planta en el lote."));
    }
    ctx.auditar(
        DatosAuditoria::new("imprimir", "centro")
            .con_id(per.centro.id)
            .con_motivo(format!("hoja del lote del {} al {}", per.desde, per.hasta)),
    )?;
    let (farmacia, con_nombre) = linea_farmacia(bd)?;
    let hojas: String = elegidos
        .iter()
        .map(|g| {
            let planta = g.planta.as_deref().map_or_else(|| "Sin planta anotada".to_string(), |x| format!("Planta {x}"));
            format!(
                "<section class=\"hoja\"><h1>{} · {}</h1><p>Blísteres del {} al {} · {farmacia}</p>{}</section>",
                esc(&per.centro.nombre),
                esc(&planta),
                esc(&formato_fecha(&per.desde)),
                esc(&formato_fecha(&per.hasta)),
                tabla_planta(g)
            )
        })
        .collect();
    let html = format!(
        "<!DOCTYPE html><html lang=\"es\"><head><meta charset=\"utf-8\"><title>Blísteres por planta</title><style>{CSS_JUSTIFICANTE}</style></head><body><main>{hojas}</main></body></html>"
    );
    let faltan: Vec<String> = if con_nombre {
        vec![]
    } else {
        vec!["farmacia.nombre".into()]
    };
    Ok(VistaImprimible {
        html,
        imprimible: faltan.is_empty(),
        problemas: faltan
            .iter()
            .map(|f| format!("falta el dato «{f}»"))
            .collect(),
        faltan,
    })
}

/// `vistaJustificanteLote`: justificante de una entrega por lotes (albarán del centro). Texto genérico, sin la marca
/// del programa; el documento de quien recoge, enmascarado.
pub fn vista_justificante_lote(
    ctx: &dyn Contexto,
    albaran_id: f64,
) -> ResultadoSpd<VistaImprimible> {
    exigir_sesion(ctx)?;
    let bd = bd(ctx)?;
    if !(albaran_id.is_finite() && albaran_id.fract() == 0.0 && albaran_id > 0.0) {
        return Err(invalido("Falta la entrega."));
    }
    let a = una(
        bd,
        "SELECT a.*, c.nombre AS centro_nombre, COALESCE(u.nombre, '—') AS usuario_nombre FROM albaran_entrega a
           JOIN centro c ON c.id = a.centro_id LEFT JOIN usuario u ON u.id = a.entregado_por WHERE a.id = ?",
        [albaran_id as i64],
    )?
    .ok_or_else(|| no_encontrado("Esa entrega no existe."))?;
    let firma: Option<Vec<u8>> = bd.query_row(
        "SELECT firma FROM albaran_entrega WHERE id = ?",
        [albaran_id as i64],
        |f| f.get(0),
    )?;
    let lineas = todas(
        bd,
        "SELECT p.id_publico, p.fecha_inicio, p.fecha_fin, pa.nombre, pa.apellido1, pa.apellido2, pa.planta, pa.habitacion, e.entregado_en
           FROM albaran_linea l JOIN entrega e ON e.id = l.entrega_id JOIN preparacion p ON p.id = e.preparacion_id
           JOIN paciente pa ON pa.id = p.paciente_id WHERE l.albaran_id = ? ORDER BY e.id",
        [albaran_id as i64],
    )?;
    ctx.auditar(
        DatosAuditoria::new("ver", "centro")
            .con_id(js_texto(campo(&a, "centro_id")))
            .con_motivo(format!(
                "justificante de la entrega por lotes {}",
                js_num(campo(&a, "id"))
            )),
    )?;
    let (farmacia, con_nombre) = linea_farmacia(bd)?;
    let entregado_en = lineas
        .first()
        .map(|l| fecha_hora_local(&js_texto(campo(l, "entregado_en"))))
        .unwrap_or_default();
    let filas: String = lineas
        .iter()
        .map(|l| {
            let codigo = js_texto(campo(l, "id_publico"))
                .replace('-', "")
                .chars()
                .take(8)
                .collect::<String>()
                .to_uppercase();
            format!(
                "<tr><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{} – {}</td></tr>",
                esc(&opt_texto(campo(l, "planta")).unwrap_or_else(|| "—".into())),
                esc(&opt_texto(campo(l, "habitacion")).unwrap_or_else(|| "—".into())),
                esc(&nombre_completo(l)),
                esc(&codigo),
                esc(&formato_fecha_v(campo(l, "fecha_inicio"))),
                esc(&formato_fecha_v(campo(l, "fecha_fin"))),
            )
        })
        .collect();
    let relacion = opt_texto(campo(&a, "recibido_relacion"))
        .and_then(|r| serde_json::from_value::<RelacionRecoge>(json!(r)).ok())
        .map_or("—", |r| r.etiqueta());
    let documento = opt_texto(campo(&a, "recibido_documento"))
        .map(|d| documento_enmascarado(&d))
        .unwrap_or_else(|| "No se anotó".into());
    let html = format!(
        "<!DOCTYPE html><html lang=\"es\"><head><meta charset=\"utf-8\"><title>Justificante de entrega</title><style>{CSS_JUSTIFICANTE}</style></head><body><main>\
<h1>Justificante de entrega de medicación al centro</h1><p>{farmacia}</p>\
<table><tbody>\
<tr><th>Centro</th><td>{}</td></tr>\
<tr><th>Recoge</th><td>{}</td></tr>\
<tr><th>Relación</th><td>{}</td></tr>\
<tr><th>Documento</th><td>{}</td></tr>\
<tr><th>Fecha y hora</th><td>{}</td></tr>\
<tr><th>Entregado por</th><td>{}</td></tr>\
</tbody></table>\
<h2>Blísteres entregados ({})</h2>\
<table><thead><tr><th>Planta</th><th>Habitación</th><th>Paciente</th><th>Blíster</th><th>Periodo</th></tr></thead><tbody>{filas}</tbody></table>\
<h2>Firma de quien recoge</h2>{}\
<p class=\"pie\">La farmacia deja constancia de la entrega de los blísteres indicados a la persona que figura arriba.</p>\
</main></body></html>",
        esc(&js_texto(campo(&a, "centro_nombre"))),
        esc(&js_texto(campo(&a, "recibido_por"))),
        esc(relacion),
        esc(&documento),
        esc(&entregado_en),
        esc(&js_texto(campo(&a, "usuario_nombre"))),
        lineas.len(),
        html_firma(firma.as_deref()),
    );
    let faltan: Vec<String> = if con_nombre {
        vec![]
    } else {
        vec!["farmacia.nombre".into()]
    };
    Ok(VistaImprimible {
        html,
        imprimible: faltan.is_empty(),
        problemas: faltan
            .iter()
            .map(|f| format!("falta el dato «{f}»"))
            .collect(),
        faltan,
    })
}
