//! Entrega de un SPD y registro de quién lo recoge (`registrarEntrega`, `obtenerEntrega`, `vistaJustificanteEntrega`).
//!
//! - Quién recoge lo decide la regla del dominio (`spd_dominio::recogida`): nombre, DNI/NIE con su letra comprobada
//!   (obligatorio salvo que recoja el paciente y la farmacia lo permita), documento extranjero sólo si la farmacia lo
//!   admite, documento distinto del de la ficha → no se entrega, y quien no es paciente ni autorizado sólo con
//!   confirmación expresa.
//! - Firma opcional en pantalla (PNG), guardada en `entrega.firma`, dentro de la base cifrada. Nunca sale del equipo.
//! - Cada entrega deja rastro en la auditoría del blíster Y en la del paciente (su historial), con el documento
//!   enmascarado: el documento completo sólo está en la fila de la entrega.
//! - La entrega por lotes (`residencia`) usa estas mismas funciones blíster a blíster.

use base64::Engine;
use rusqlite::{params, OptionalExtension};
use serde_json::json;
use spd_dominio::etiquetas::escapar_html as esc;
use spd_dominio::js::trim_js;
use spd_dominio::recogida::{
    comprobar_recogida, documento_enmascarado, relacion_de_contacto, DatosRecogida,
    PoliticaRecogida, RecogidaValida, RelacionRecoge,
};
use spd_dominio::vigencia_blister::{revisar_entrega, DatosEntrega, RevisionEntrega};

use super::carga::{alertas_sobre_cajas, cambios_guardados, cargar_evaluacion, OpcionesCarga};
use super::ciclo::{a_dto, leer_prep, SQL_PREP};
use super::util::*;
use super::vigencia;
use crate::bd::Bd;
use crate::contexto::{Contexto, DatosAuditoria};
use crate::contrato::{
    ComprobacionEntrega, EntregaDto, EntregaEntrada, PreparacionDto, TipoDocumento, UsuarioPublico,
    VistaImprimible,
};
use crate::error::{ErrorSpd, ResultadoSpd};

/// Tope de la firma (PNG): una firma en un lienzo de pantalla ocupa decenas de KB.
pub const FIRMA_MAX_BYTES: usize = 300 * 1024;
const PREFIJO_FIRMA: &str = "data:image/png;base64,";
const CABECERA_PNG: [u8; 8] = [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];

/// Lo que la farmacia ha decidido (Ajustes) sobre el documento de quien recoge.
pub fn politica(bd: &Bd) -> ResultadoSpd<PoliticaRecogida> {
    let a = crate::sistema::ajustes::leer_ajustes(bd)?;
    Ok(PoliticaRecogida {
        documento_opcional_si_paciente: a.documento_opcional_si_recoge_paciente,
        admite_documento_extranjero: a.admite_documento_extranjero,
    })
}

/// `data:image/png;base64,…` → bytes del PNG. Vacío o ausente = sin firma. Lo que no sea un PNG razonable se rechaza.
pub fn decodificar_firma(firma: Option<&str>) -> ResultadoSpd<Option<Vec<u8>>> {
    let Some(t) = firma.map(trim_js).filter(|t| !t.is_empty()) else {
        return Ok(None);
    };
    let mala = || invalido("La firma no se ha podido leer. Bórrala y vuelve a firmar.");
    let datos = t.strip_prefix(PREFIJO_FIRMA).ok_or_else(mala)?;
    // El base64 ocupa 4/3 de los bytes: se corta antes de decodificar algo enorme.
    if datos.len() > FIRMA_MAX_BYTES / 3 * 4 + 4 {
        return Err(invalido(
            "La firma ocupa demasiado. Bórrala y vuelve a firmar.",
        ));
    }
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(datos)
        .map_err(|_| mala())?;
    if bytes.len() > FIRMA_MAX_BYTES {
        return Err(invalido(
            "La firma ocupa demasiado. Bórrala y vuelve a firmar.",
        ));
    }
    if bytes.len() < CABECERA_PNG.len() || bytes[..8] != CABECERA_PNG {
        return Err(mala());
    }
    Ok(Some(bytes))
}

fn error_recogida(p: spd_dominio::recogida::ProblemaRecogida) -> ErrorSpd {
    ErrorSpd::new(p.texto, p.codigo)
}

/// Quién recoge, ya comprobado.
#[derive(Debug, Clone)]
pub struct Recoge {
    pub valida: RecogidaValida,
    pub contacto_id: Option<i64>,
    pub firma: Option<Vec<u8>>,
}

/// ¿Puede este contacto recoger? (autorizado o representante legal, y no dado de baja).
fn contacto_autorizado(ct: &R) -> bool {
    !veraz(campo(ct, "baja_en"))
        && (js_num(campo(ct, "autorizado_recoger")) == 1.0
            || campo(ct, "tipo").as_str() == Some("representante_legal"))
}

/// Comprueba quién recoge el blíster de `paciente_id` (entrega de una en una).
pub fn comprobar_recoge(bd: &Bd, paciente_id: i64, e: &EntregaEntrada) -> ResultadoSpd<Recoge> {
    let mut relacion = e.relacion;
    let mut contacto_id: Option<i64> = None;
    let mut autorizado = false;
    let documento_en_ficha: Option<String>;
    if let Some(cid) = e.contacto_id {
        if relacion == Some(RelacionRecoge::Paciente) {
            return Err(invalido(
                "Has elegido un contacto pero la relación dice «el propio paciente». Corrige una de las dos.",
            ));
        }
        let ct = una(
            bd,
            "SELECT * FROM contacto WHERE id = ? AND paciente_id = ?",
            params![cid, paciente_id],
        )?
        .ok_or_else(|| invalido("El contacto indicado no pertenece a este paciente."))?;
        if veraz(campo(&ct, "baja_en")) {
            return Err(invalido("El contacto indicado está dado de baja."));
        }
        if !contacto_autorizado(&ct) {
            return Err(ErrorSpd::new(
                format!(
                    "{} no figura como autorizado para recoger el SPD. Registra la autorización a terceros antes de entregar, o registra la entrega como «otra persona» y confírmalo.",
                    js_texto(campo(&ct, "nombre"))
                ),
                "NO_AUTORIZADO",
            ));
        }
        autorizado = true;
        contacto_id = Some(js_num(campo(&ct, "id")) as i64);
        documento_en_ficha = opt_texto(campo(&ct, "dni_nie"));
        // Sin relación indicada, la que dice su ficha (familiar, cuidador, centro…).
        relacion = relacion.or_else(|| Some(relacion_de_contacto(&js_texto(campo(&ct, "tipo")))));
    } else if relacion == Some(RelacionRecoge::Paciente) {
        documento_en_ficha = una(
            bd,
            "SELECT dni_nie FROM paciente WHERE id = ?",
            [paciente_id],
        )?
        .and_then(|p| opt_texto(campo(&p, "dni_nie")));
    } else {
        documento_en_ficha = None;
    }
    let relacion =
        relacion.ok_or_else(|| invalido("Indica la relación de quien recoge con el paciente."))?;
    let valida = comprobar_recogida(
        &DatosRecogida {
            nombre: &e.entregado_a,
            documento: e.documento.as_deref(),
            documento_extranjero: e.documento_extranjero == Some(true),
            relacion,
            contacto_autorizado: autorizado,
            documento_en_ficha: documento_en_ficha.as_deref(),
            confirmar_no_autorizado: e.confirmar_no_autorizado == Some(true),
        },
        politica(bd)?,
    )
    .map_err(error_recogida)?;
    Ok(Recoge {
        valida,
        contacto_id,
        firma: decodificar_firma(e.firma_png.as_deref())?,
    })
}

/// Revisa un blíster VALIDADO antes de entregarlo, con los datos de AHORA: que la pauta de los días que cubre siga
/// siendo la que se validó, que no haya caducado, que el paciente esté activo y que sus cajas no tengan una alerta de
/// calidad. La regla es de `spd_dominio::vigencia_blister`. No escribe nada.
pub fn revisar(ctx: &dyn Contexto, bd: &Bd, prep: &R) -> ResultadoSpd<RevisionEntrega> {
    let pid = js_num(campo(prep, "id")) as i64;
    let paciente_id = js_num(campo(prep, "paciente_id"));
    let (desde, hasta) = (
        js_texto(campo(prep, "fecha_inicio")),
        js_texto(campo(prep, "fecha_fin")),
    );
    // Con las omisiones y sustituciones de ESTE blíster: no son un cambio de pauta. De la evaluación sólo se miran las
    // tomas; las cajas ya se descontaron al validar y no tienen por qué dar para otro blíster igual.
    let c = cargar_evaluacion(
        ctx,
        &OpcionesCarga {
            paciente_id,
            desde: desde.clone(),
            dias: dias_entre(&desde, &hasta) + 1.0,
            fecha_preparacion: fecha_local_de_texto(&js_texto(campo(prep, "preparado_en")))?,
            dias_validez: Some(js_num(campo(prep, "validez_dias"))),
            justificacion: texto_o_null_v(campo(prep, "justificacion_validez")),
            excluir_preparacion_id: Some(pid),
            cambios: cambios_guardados(bd, pid)?,
            ..Default::default()
        },
    )?;
    let contraste = vigencia::contrastar(bd, prep, &c)?;
    let ids: Vec<i64> = todas(
        bd,
        "SELECT DISTINCT envase_id FROM preparacion_linea WHERE preparacion_id = ?",
        [pid],
    )?
    .iter()
    .map(|l| js_num(campo(l, "envase_id")) as i64)
    .collect();
    let alertas = alertas_sobre_cajas(bd, &ids)?;
    Ok(revisar_entrega(&DatosEntrega {
        hoy: &hoy_iso(ctx),
        fecha_inicio: &desde,
        caducidad_spd: &js_texto(campo(prep, "caducidad_spd")),
        estado_paciente: &js_texto(campo(&c.aux.paciente, "estado")),
        cambios: &contraste.cambios,
        pauta_no_comprobable: contraste.no_comprobable.as_deref(),
        alertas: &alertas,
    }))
}

fn exigir_validado(prep: &R) -> ResultadoSpd<()> {
    let estado = js_texto(campo(prep, "estado"));
    if estado != "validado" {
        return Err(ErrorSpd::new(
            format!("Sólo se entrega una preparación validada (está «{estado}»)."),
            "ESTADO",
        ));
    }
    Ok(())
}

/// Lo que impide entregar un blíster. Es la misma barrera para la entrega de una en una y para la de lotes; no hay
/// forma de saltársela.
pub fn comprobar_entregable(ctx: &dyn Contexto, bd: &Bd, prep: &R) -> ResultadoSpd<()> {
    exigir_validado(prep)?;
    let r = revisar(ctx, bd, prep)?;
    match r.impedimentos.first() {
        None => Ok(()),
        Some(i) => Err(ErrorSpd::new(r.mensaje(), i.codigo.como_str())),
    }
}

/// `comprobarEntrega`: lo mismo que se comprueba al entregar, para enseñarlo ANTES de pedir quién recoge.
pub fn comprobar_entrega(ctx: &dyn Contexto, id: f64) -> ResultadoSpd<ComprobacionEntrega> {
    exigir_sesion(ctx)?;
    let bd = bd(ctx)?;
    let prep = leer_prep(bd, id)?;
    exigir_validado(&prep)?;
    let r = revisar(ctx, bd, &prep)?;
    Ok(ComprobacionEntrega {
        entregable: r.entregable(),
        que_hacer: r.salida.map(|s| s.texto().to_string()),
        salida: r.salida,
        impedimentos: r.impedimentos,
    })
}

/// Escribe la entrega de UN blíster (cambio de estado, fila de entrega y auditoría del blíster y del paciente) en su
/// propia transacción (o savepoint, si ya hay una abierta). Devuelve el id de la entrega.
pub fn escribir_entrega(
    ctx: &dyn Contexto,
    bd: &Bd,
    u: &UsuarioPublico,
    prep: &R,
    r: &Recoge,
    observaciones: Option<&str>,
    albaran_id: Option<i64>,
) -> ResultadoSpd<i64> {
    let pid = js_num(campo(prep, "id")) as i64;
    let paciente_id = js_num(campo(prep, "paciente_id")) as i64;
    let v = &r.valida;
    let enmascarado = v.documento.as_deref().map(documento_enmascarado);
    let tipo = v.tipo_documento.map(TipoDocumento::como_str);
    bd.transaccion(|bd| {
        let cambio = bd.run(
            "UPDATE preparacion SET estado = 'entregado' WHERE id = ? AND estado = 'validado'",
            [pid],
        )?;
        if cambio.cambios != 1 {
            return Err(ErrorSpd::new(
                "La preparación ya no está pendiente de entrega.",
                "ESTADO",
            ));
        }
        let nueva = bd
            .run(
                "INSERT INTO entrega(preparacion_id, entregado_a, contacto_id, entregado_por, entregado_en, firma, observaciones,
                   recoge_documento, recoge_tipo_documento, recoge_relacion, recoge_no_autorizado) VALUES (?,?,?,?,?,?,?,?,?,?,?)",
                params![
                    pid,
                    v.nombre,
                    r.contacto_id,
                    u.id,
                    ahora_iso(ctx),
                    r.firma,
                    texto_o_null(observaciones),
                    v.documento,
                    tipo,
                    v.relacion.como_str(),
                    i64::from(v.no_autorizado)
                ],
            )?
            .ultimo_id;
        if let Some(a) = albaran_id {
            bd.run(
                "INSERT INTO albaran_linea(albaran_id, entrega_id) VALUES (?,?)",
                params![a, nueva],
            )?;
        }
        let motivo = v
            .no_autorizado
            .then(|| "Recoge una persona que no es el paciente ni un autorizado: confirmado al entregar".to_string());
        let mut d = DatosAuditoria::new("entregar", "preparacion")
            .con_id(pid)
            .con_antes(json!({ "estado": "validado" }))
            .con_despues(json!({
                "estado": "entregado", "entregaId": nueva, "entregadoA": v.nombre, "contactoId": r.contacto_id,
                "relacion": v.relacion.como_str(), "documento": enmascarado, "tipoDocumento": tipo,
                "noAutorizado": v.no_autorizado, "firma": r.firma.is_some(), "albaranId": albaran_id,
            }));
        if let Some(m) = &motivo {
            d = d.con_motivo(m.clone());
        }
        ctx.auditar(d)?;
        // En el historial del paciente: quién recogió qué.
        let mut d = DatosAuditoria::new("entregar", "paciente")
            .con_id(paciente_id)
            .con_despues(json!({
                "blister": js_texto(campo(prep, "id_publico")), "recoge": v.nombre,
                "relacion": v.relacion.etiqueta(), "documento": enmascarado,
                "firma": if r.firma.is_some() { "sí" } else { "no" }, "loteCentro": albaran_id,
            }));
        if let Some(m) = motivo {
            d = d.con_motivo(m);
        }
        ctx.auditar(d)?;
        Ok(nueva)
    })
}

/// `registrarEntrega`: entrega de UN blíster.
pub fn registrar_entrega(
    ctx: &dyn Contexto,
    id: f64,
    e: Option<&EntregaEntrada>,
) -> ResultadoSpd<PreparacionDto> {
    let u = exigir_sesion(ctx)?;
    let bd = bd(ctx)?;
    let prep = leer_prep(bd, id)?;
    // Lo primero, si el blíster se puede entregar: no tiene sentido pedir un DNI para decir después que no.
    comprobar_entregable(ctx, bd, &prep)?;
    let e = e.ok_or_else(|| invalido("Faltan los datos de la entrega."))?;
    if trim_js(&e.entregado_a).is_empty() {
        return Err(invalido("Indica a quién se entrega."));
    }
    let paciente_id = js_num(campo(&prep, "paciente_id")) as i64;
    let recoge = comprobar_recoge(bd, paciente_id, e)?;
    escribir_entrega(
        ctx,
        bd,
        &u,
        &prep,
        &recoge,
        e.observaciones.as_deref(),
        None,
    )?;
    ctx.persistir();
    let pid = js_num(campo(&prep, "id")) as i64;
    a_dto(
        &una(bd, &format!("{SQL_PREP} WHERE p.id = ?"), [pid])?
            .ok_or_else(|| no_encontrado("La preparación no existe."))?,
    )
}

fn entrega_de(bd: &Bd, preparacion_id: i64) -> ResultadoSpd<Option<(EntregaDto, Option<Vec<u8>>)>> {
    let fila = bd
        .query_row(
            "SELECT e.id, e.entregado_a, e.recoge_relacion, e.recoge_documento, e.recoge_tipo_documento, e.recoge_no_autorizado,
                    e.firma, COALESCE(u.nombre, '—'), e.entregado_en,
                    (SELECT albaran_id FROM albaran_linea l WHERE l.entrega_id = e.id LIMIT 1)
               FROM entrega e LEFT JOIN usuario u ON u.id = e.entregado_por
              WHERE e.preparacion_id = ? ORDER BY e.id DESC LIMIT 1",
            [preparacion_id],
            |f| {
                Ok((
                    f.get::<_, i64>(0)?,
                    f.get::<_, String>(1)?,
                    f.get::<_, Option<String>>(2)?,
                    f.get::<_, Option<String>>(3)?,
                    f.get::<_, Option<String>>(4)?,
                    f.get::<_, i64>(5)?,
                    f.get::<_, Option<Vec<u8>>>(6)?,
                    f.get::<_, String>(7)?,
                    f.get::<_, String>(8)?,
                    f.get::<_, Option<i64>>(9)?,
                ))
            },
        )
        .optional()?;
    let Some((id, a, rel, doc, tipo, noaut, firma, por, en, albaran)) = fila else {
        return Ok(None);
    };
    let relacion = rel.and_then(|r| serde_json::from_value(json!(r)).ok());
    let tipo_documento = tipo.and_then(|t| serde_json::from_value(json!(t)).ok());
    Ok(Some((
        EntregaDto {
            id,
            preparacion_id,
            entregado_a: a,
            relacion,
            documento_enmascarado: doc.as_deref().map(documento_enmascarado),
            tipo_documento,
            no_autorizado: noaut == 1,
            con_firma: firma.is_some(),
            entregado_por: por,
            entregado_en: en,
            albaran_id: albaran,
        },
        firma,
    )))
}

/// `obtenerEntrega`: la entrega registrada de una preparación (o `null` si no se ha entregado).
pub fn obtener_entrega(
    ctx: &dyn Contexto,
    preparacion_id: f64,
) -> ResultadoSpd<Option<EntregaDto>> {
    exigir_sesion(ctx)?;
    let bd = bd(ctx)?;
    let prep = leer_prep(bd, preparacion_id)?;
    Ok(entrega_de(bd, js_num(campo(&prep, "id")) as i64)?.map(|x| x.0))
}

pub const CSS_JUSTIFICANTE: &str = "@page{size:A4;margin:16mm}body{font-family:Arial,Helvetica,sans-serif;font-size:11pt;color:#000;margin:0}\
h1{font-size:15pt;margin:0 0 4mm}h2{font-size:12pt;margin:6mm 0 2mm}table{border-collapse:collapse;width:100%}\
td,th{border:1px solid #444;padding:1.6mm 2mm;text-align:left;vertical-align:top}th{background:#eee}\
.firma{height:28mm;border:1px solid #444;margin-top:2mm}.firma img{max-height:26mm;max-width:100%}.pie{font-size:9pt;margin-top:8mm}\
.hoja{page-break-after:always}.hoja:last-child{page-break-after:auto}.caja{display:inline-block;width:5mm;height:5mm;border:1px solid #000}";

/// Línea de la farmacia (nombre y dirección), sin la marca del programa.
pub fn linea_farmacia(bd: &Bd) -> ResultadoSpd<(String, bool)> {
    let f = una(
        bd,
        "SELECT nombre, direccion, municipio, telefono FROM farmacia WHERE id = 1",
        [],
    )?;
    let partes: Vec<String> = ["nombre", "direccion", "municipio", "telefono"]
        .iter()
        .filter_map(|k| f.as_ref().and_then(|f| texto_no_vacio(campo(f, k))))
        .map(esc)
        .collect();
    let tiene_nombre = f
        .as_ref()
        .and_then(|f| texto_no_vacio(campo(f, "nombre")))
        .is_some();
    Ok((partes.join(" · "), tiene_nombre))
}

/// Fecha y hora local (Madrid) de un instante ISO: «02/11/2026 10:00».
pub fn fecha_hora_local(iso: &str) -> String {
    match chrono::DateTime::parse_from_rfc3339(iso) {
        Ok(t) => {
            let t = t.with_timezone(&chrono::Utc);
            let local = t + chrono::Duration::hours(desfase_madrid(t));
            local.format("%d/%m/%Y %H:%M").to_string()
        }
        Err(_) => iso.to_string(),
    }
}

/// Recuadro de la firma: la imagen si la hay; si no, el hueco para firmar en papel.
pub fn html_firma(firma: Option<&[u8]>) -> String {
    match firma {
        Some(b) => format!(
            "<div class=\"firma\"><img alt=\"Firma de quien recoge\" src=\"data:image/png;base64,{}\"></div>",
            base64::engine::general_purpose::STANDARD.encode(b)
        ),
        None => "<div class=\"firma\"></div>".to_string(),
    }
}

/// `vistaJustificanteEntrega`: justificante A4 de la entrega de un blíster. Texto genérico, sin la marca del
/// programa ni citas legales (regla 6). El documento de quien recoge sale enmascarado.
pub fn vista_justificante_entrega(
    ctx: &dyn Contexto,
    preparacion_id: f64,
) -> ResultadoSpd<VistaImprimible> {
    exigir_sesion(ctx)?;
    let bd = bd(ctx)?;
    let prep = leer_prep(bd, preparacion_id)?;
    let pid = js_num(campo(&prep, "id")) as i64;
    let Some((e, firma)) = entrega_de(bd, pid)? else {
        return Err(ErrorSpd::new(
            "Este blíster todavía no se ha entregado: no hay justificante.",
            "ESTADO",
        ));
    };
    let paciente = una(
        bd,
        "SELECT * FROM paciente WHERE id = ?",
        [js_num(campo(&prep, "paciente_id"))],
    )?
    .ok_or_else(|| no_encontrado("El paciente no existe."))?;
    ctx.auditar(
        DatosAuditoria::new("ver", "preparacion")
            .con_id(pid)
            .con_motivo("justificante de entrega"),
    )?;
    let (farmacia, con_nombre) = linea_farmacia(bd)?;
    let corto = js_texto(campo(&prep, "id_publico"))
        .replace('-', "")
        .chars()
        .take(8)
        .collect::<String>()
        .to_uppercase();
    let relacion = e.relacion.map_or("—", |r| r.etiqueta());
    let documento = match (&e.documento_enmascarado, e.tipo_documento) {
        (Some(d), Some(t)) => format!(
            "{} ({})",
            esc(d),
            match t {
                TipoDocumento::Dni => "DNI",
                TipoDocumento::Nie => "NIE",
                TipoDocumento::Extranjero => "otro documento, sin validar",
            }
        ),
        (Some(d), None) => esc(d),
        _ => "No se anotó".to_string(),
    };
    let html = format!(
        "<!DOCTYPE html><html lang=\"es\"><head><meta charset=\"utf-8\"><title>Justificante de entrega</title><style>{CSS_JUSTIFICANTE}</style></head><body><main>\
<h1>Justificante de entrega de medicación</h1><p>{farmacia}</p>\
<table><tbody>\
<tr><th>Paciente</th><td>{}</td></tr>\
<tr><th>Blíster</th><td>{} · del {} al {} · caduca el {}</td></tr>\
<tr><th>Recoge</th><td>{}</td></tr>\
<tr><th>Relación con el paciente</th><td>{}</td></tr>\
<tr><th>Documento</th><td>{documento}</td></tr>\
<tr><th>Fecha y hora</th><td>{}</td></tr>\
<tr><th>Entregado por</th><td>{}</td></tr>\
</tbody></table>\
<h2>Firma de quien recoge</h2>{}\
<p class=\"pie\">La farmacia deja constancia de la entrega del blíster indicado a la persona que figura arriba.</p>\
</main></body></html>",
        esc(&nombre_completo(&paciente)),
        esc(&corto),
        esc(&formato_fecha_v(campo(&prep, "fecha_inicio"))),
        esc(&formato_fecha_v(campo(&prep, "fecha_fin"))),
        esc(&formato_fecha_v(campo(&prep, "caducidad_spd"))),
        esc(&e.entregado_a),
        esc(relacion),
        esc(&fecha_hora_local(&e.entregado_en)),
        esc(&e.entregado_por),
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
