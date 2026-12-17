//! Documentos y consentimientos (port del antiguo `src/servicios/preparacion/documentos.ts`): plantillas con versión, vista
//! previa con las variables rellenas, registro del texto EXACTO firmado (con su hash) y revocación.
//!
//! Las plantillas viajan embebidas en el programa ([`crate::plantillas`]) y se siembran en `plantilla_documento` al
//! primer uso. El documento impreso NO lleva marca de borrador.

use rusqlite::params;
use serde_json::{json, Map, Value};
use spd_dominio::auditoria::sha256_hex;
use spd_dominio::caducidad_spd::puede_validar;
use spd_dominio::documentos::{
    renderizar_documento, DocumentoRenderizado, REQUERIDOS_PARA_VALIDAR_SPD,
};
use spd_dominio::documentos_gestion::{
    texto_gestionado_sin_firma, DatosGestionadoSinFirma, GESTIONABLES_SIN_FIRMA,
};
use spd_dominio::js::{colapsar_espacios_js, longitud_js, numero_js, trim_js};

use super::carga::consentimientos_de;
use super::util::*;
use crate::bd::Bd;
use crate::contexto::{Contexto, DatosAuditoria};
use crate::contrato::{
    CalidadFirmante, DocumentoFirmadoDto, DocumentoGestionado, EstadoConsentimientosDto,
    FaltaDetalle, FirmanteEntrada, IdDto, OpcionesRegistroDocumento, OrigenDocumentoDto,
    PacienteGestionado, PeticionGestionSinFirma, PlantillaDocumentoDto, ResultadoGestionSinFirma,
    VistaDocumento,
};
use crate::error::{ErrorSpd, ResultadoSpd};
use crate::plantillas::plantillas_documentos;
use spd_dominio::documentos::OrigenDocumento;

/// Siembra las plantillas embebidas que aún no estén en la base (versión 1, vigente). Idempotente.
pub fn sembrar_plantillas(ctx: &dyn Contexto) -> ResultadoSpd<()> {
    let bd = bd(ctx)?;
    let mut faltan = Vec::new();
    for p in plantillas_documentos() {
        if una(
            bd,
            "SELECT 1 AS x FROM plantilla_documento WHERE codigo = ?",
            [p.codigo],
        )?
        .is_none()
        {
            faltan.push(p);
        }
    }
    if faltan.is_empty() {
        return Ok(());
    }
    bd.transaccion(|bd| {
        for p in &faltan {
            let id = bd
                .run(
                    "INSERT INTO plantilla_documento(codigo, version, titulo, cuerpo, vigente) VALUES (?,?,?,?,1)",
                    params![p.codigo, 1, p.titulo, p.cuerpo],
                )?
                .ultimo_id;
            ctx.auditar(
                DatosAuditoria::new("crear", "plantilla_documento")
                    .con_id(id)
                    .con_despues(json!({ "codigo": p.codigo, "version": 1, "origen": "plantilla embebida" })),
            )?;
        }
        Ok::<_, ErrorSpd>(())
    })?;
    ctx.persistir();
    Ok(())
}

fn calidad_texto(c: CalidadFirmante) -> &'static str {
    match c {
        CalidadFirmante::Paciente => "paciente",
        CalidadFirmante::RepresentanteLegal => "representante legal",
        CalidadFirmante::GuardadorDeHecho => "guardador de hecho",
    }
}

fn calidad_clave(c: CalidadFirmante) -> &'static str {
    match c {
        CalidadFirmante::Paciente => "paciente",
        CalidadFirmante::RepresentanteLegal => "representante_legal",
        CalidadFirmante::GuardadorDeHecho => "guardador_de_hecho",
    }
}

/// Firmante ya comprobado (`Firmante` del TS).
#[derive(Debug, Clone)]
struct Firmante {
    nombre: String,
    dni_nie: Option<String>,
    calidad: CalidadFirmante,
    contacto_id: Option<f64>,
}

fn plantilla_vigente(bd: &Bd, codigo: &str) -> ResultadoSpd<R> {
    una(
        bd,
        "SELECT * FROM plantilla_documento WHERE codigo = ? AND vigente = 1 ORDER BY version DESC LIMIT 1",
        [codigo],
    )?
    .ok_or_else(|| no_encontrado(format!("No existe la plantilla de documento «{codigo}».")))
}

fn validar_firmante(f: Option<&FirmanteEntrada>) -> ResultadoSpd<Firmante> {
    let x = f.ok_or_else(|| invalido("Falta el firmante."))?;
    if trim_js(&x.nombre).is_empty() {
        return Err(invalido("Falta el nombre del firmante."));
    }
    if let Some(c) = x.contacto_id {
        if !(c.is_finite() && c.fract() == 0.0 && c > 0.0) {
            return Err(invalido("El contacto indicado no es válido."));
        }
    }
    Ok(Firmante {
        nombre: trim_js(&x.nombre).to_string(),
        dni_nie: x
            .dni_nie
            .as_deref()
            .filter(|d| !d.is_empty())
            .map(|d| trim_js(d).to_string()),
        calidad: x.calidad,
        contacto_id: x.contacto_id.filter(|c| *c != 0.0),
    })
}

fn lista_envases(bd: &Bd, paciente_id: f64, estado: &str) -> ResultadoSpd<String> {
    let filas = todas(
        bd,
        "SELECT e.cn, e.lote, e.caducidad, e.unidades_restantes, m.nombre FROM envase e JOIN medicamento m ON m.cn = e.cn
          WHERE e.paciente_id = ? AND e.estado = ? ORDER BY e.id",
        params![paciente_id, estado],
    )?;
    if filas.is_empty() {
        return Ok("Ninguno".to_string());
    }
    Ok(filas
        .iter()
        .map(|e| {
            format!(
                "- {} · CN {} · lote {} · cad. {} · {} unidades",
                js_texto(campo(e, "nombre")),
                js_texto(campo(e, "cn")),
                js_texto(campo(e, "lote")),
                formato_fecha_v(campo(e, "caducidad")),
                js_texto(campo(e, "unidades_restantes"))
            )
        })
        .collect::<Vec<_>>()
        .join("\n"))
}

struct Preparado {
    plantilla: R,
    datos: Map<String, Value>,
}

fn opt_valor(s: Option<String>) -> Value {
    s.map_or(Value::Null, Value::String)
}

/// Reúne las variables del documento. Lo que no se sabe queda SIN valor (el dominio lo marca y bloquea el definitivo).
fn preparar_datos(
    ctx: &dyn Contexto,
    bd: &Bd,
    codigo: &str,
    paciente_id: f64,
    firmante: Option<Firmante>,
) -> ResultadoSpd<Preparado> {
    let plantilla = plantilla_vigente(bd, codigo)?;
    let paciente = una(bd, "SELECT * FROM paciente WHERE id = ?", [paciente_id])?
        .ok_or_else(|| no_encontrado("El paciente no existe."))?;
    let far = una(bd, "SELECT * FROM farmacia WHERE id = 1", [])?.unwrap_or_default();
    let firmante = firmante.unwrap_or_else(|| Firmante {
        nombre: nombre_completo(&paciente),
        dni_nie: None,
        calidad: CalidadFirmante::Paciente,
        contacto_id: None,
    });

    // contactoId: en la autorización a terceros es la persona AUTORIZADA; en el resto, el contacto del firmante.
    let mut contacto: Option<R> = None;
    if let Some(cid) = firmante.contacto_id {
        contacto = Some(
            una(
                bd,
                "SELECT * FROM contacto WHERE id = ? AND paciente_id = ?",
                params![cid, paciente_id],
            )?
            .ok_or_else(|| invalido("El contacto indicado no pertenece a este paciente."))?,
        );
    }
    let es_autorizacion = codigo == "autorizacion_terceros";
    let dni_firmante = match &firmante.dni_nie {
        Some(d) => Some(d.clone()),
        None if firmante.calidad == CalidadFirmante::Paciente => {
            texto_o_null_v(campo(&paciente, "dni_nie"))
        }
        None if !es_autorizacion => contacto
            .as_ref()
            .and_then(|c| texto_o_null_v(campo(c, "dni_nie"))),
        None => None,
    };
    let direccion_paciente = if texto_o_null_v(campo(&paciente, "direccion")).is_some() {
        let cp_mun: Vec<String> = ["codigo_postal", "municipio"]
            .iter()
            .map(|k| campo(&paciente, k))
            .filter(|v| veraz(v))
            .map(js_texto)
            .collect();
        let partes: Vec<String> = [js_texto(campo(&paciente, "direccion")), cp_mun.join(" ")]
            .into_iter()
            .filter(|x| !trim_js(x).is_empty())
            .collect();
        Some(partes.join(", "))
    } else {
        None
    };
    let hoy = formato_fecha(&hoy_iso(ctx));
    let version = js_num(campo(&plantilla, "version"));
    let f = |k: &str| campo(&far, k).clone();
    let mut datos = Map::new();
    let mut poner = |k: &str, v: Value| {
        datos.insert(k.to_string(), v);
    };
    poner("farmacia.nombre", f("nombre"));
    poner("farmacia.titular", f("titular"));
    poner("farmacia.nif", f("nif"));
    poner("farmacia.direccion", f("direccion"));
    poner("farmacia.municipio", f("municipio"));
    poner("farmacia.telefono", f("telefono"));
    poner("farmacia.email", f("email"));
    // El contacto de protección de datos, si no se indicó otro, es el correo de la farmacia. El DPD no se inventa.
    poner(
        "farmacia.rgpd_contacto",
        texto_o_null_v(campo(&far, "rgpd_contacto")).map_or_else(|| f("email"), Value::String),
    );
    poner("farmacia.rgpd_dpd", f("rgpd_dpd"));
    poner(
        "paciente.nombre_completo",
        Value::String(nombre_completo(&paciente)),
    );
    poner("paciente.dni_nie", campo(&paciente, "dni_nie").clone());
    poner(
        "paciente.fecha_nacimiento",
        if veraz(campo(&paciente, "fecha_nacimiento")) {
            Value::String(formato_fecha_v(campo(&paciente, "fecha_nacimiento")))
        } else {
            Value::Null
        },
    );
    poner("paciente.direccion", opt_valor(direccion_paciente));
    poner("firmante.nombre", Value::String(firmante.nombre.clone()));
    poner("firmante.dni_nie", opt_valor(dni_firmante));
    poner(
        "firmante.calidad",
        Value::String(calidad_texto(firmante.calidad).into()),
    );
    poner("fecha.hoy", Value::String(hoy.clone()));
    poner("fecha.efecto", Value::String(hoy));
    poner("documento.version", Value::String(numero_js(version)));
    // Determinista (misma vista → mismo texto → mismo hash). Sin datos personales: id corto del paciente.
    poner(
        "documento.id",
        Value::String(format!(
            "{}-{codigo}-v{}",
            spd_dominio::js::cortar_utf16(&js_texto(campo(&paciente, "id_publico")), 8)
                .to_uppercase(),
            numero_js(version)
        )),
    );
    poner(
        "tabla_envases_devueltos",
        Value::String(lista_envases(bd, paciente_id, "en_uso")?),
    );
    poner(
        "tabla_envases_sigre",
        Value::String(lista_envases(bd, paciente_id, "desechado")?),
    );
    if let (true, Some(c)) = (es_autorizacion, &contacto) {
        poner("autorizado.nombre", campo(c, "nombre").clone());
        poner("autorizado.dni_nie", campo(c, "dni_nie").clone());
        poner("autorizado.parentesco", campo(c, "parentesco").clone());
        poner("autorizado.telefono", campo(c, "telefono").clone());
    }
    Ok(Preparado { plantilla, datos })
}

fn renderizar(p: &Preparado) -> DocumentoRenderizado {
    renderizar_documento(&js_texto(campo(&p.plantilla, "cuerpo")), &p.datos)
}

// ───────────────────────── API ─────────────────────────

pub fn listar_plantillas(ctx: &dyn Contexto) -> ResultadoSpd<Vec<PlantillaDocumentoDto>> {
    exigir_sesion(ctx)?;
    sembrar_plantillas(ctx)?;
    let bd = bd(ctx)?;
    let codigos = todas(
        bd,
        "SELECT DISTINCT codigo FROM plantilla_documento WHERE vigente = 1 ORDER BY codigo",
        [],
    )?;
    codigos
        .iter()
        .map(|c| {
            let p = plantilla_vigente(bd, &js_texto(campo(c, "codigo")))?;
            let codigo = js_texto(campo(&p, "codigo"));
            Ok(PlantillaDocumentoDto {
                obligatorio_para_validar: REQUERIDOS_PARA_VALIDAR_SPD.contains(&codigo.as_str()),
                codigo,
                version: js_num(campo(&p, "version")) as i64,
                titulo: js_texto(campo(&p, "titulo")),
            })
        })
        .collect()
}

fn faltan_detalle(r: &DocumentoRenderizado) -> Vec<FaltaDetalle> {
    serde_json::to_value(&r.faltan_detalle)
        .ok()
        .and_then(|v| serde_json::from_value(v).ok())
        .unwrap_or_default()
}

pub fn vista_documento(
    ctx: &dyn Contexto,
    codigo: &str,
    paciente_id: f64,
    firmante: Option<&FirmanteEntrada>,
) -> ResultadoSpd<VistaDocumento> {
    exigir_sesion(ctx)?;
    sembrar_plantillas(ctx)?;
    let bd = bd(ctx)?;
    let f = match firmante {
        None => None,
        Some(x) => Some(validar_firmante(Some(x))?),
    };
    let p = preparar_datos(ctx, bd, codigo, paciente_id, f)?;
    let r = renderizar(&p);
    let mut avisos = r.avisos.clone();
    avisos.extend(
        r.sin_completar
            .iter()
            .map(|s| format!("Falta completar en la plantilla: {s}")),
    );
    Ok(VistaDocumento {
        faltan_detalle: Some(faltan_detalle(&r)),
        texto: r.texto,
        faltan: r.faltan,
        imprimible_definitivo: r.imprimible_definitivo,
        hash: r.hash,
        avisos,
    })
}

/// Documentos que se firman VARIAS veces legítimamente (cada devolución, cada baja).
const REPETIBLES: [&str; 2] = ["recibi_devolucion", "revocacion"];

pub fn registrar_firmado(
    ctx: &dyn Contexto,
    codigo: &str,
    paciente_id: f64,
    firmante_entrada: Option<&FirmanteEntrada>,
    opciones: Option<&OpcionesRegistroDocumento>,
) -> ResultadoSpd<IdDto> {
    let u = exigir_sesion(ctx)?;
    sembrar_plantillas(ctx)?;
    let bd = bd(ctx)?;
    let firmante = validar_firmante(firmante_entrada)?;
    let p = preparar_datos(ctx, bd, codigo, paciente_id, Some(firmante.clone()))?;
    let r = renderizar(&p);
    // Un dato que falta saldría impreso como «⟦ruta⟧»: eso no es un documento que se pueda firmar.
    if !r.faltan.is_empty() {
        let mut por_entidad: Vec<(String, Vec<String>)> = Vec::new();
        for f in faltan_detalle(&r) {
            let ent = js_texto(&serde_json::to_value(f.entidad).unwrap_or(Value::Null));
            match por_entidad.iter_mut().find(|x| x.0 == ent) {
                Some(x) => x.1.push(f.etiqueta.clone()),
                None => por_entidad.push((ent, vec![f.etiqueta.clone()])),
            }
        }
        let detalle = por_entidad
            .iter()
            .map(|(e, c)| format!("{e}: {}", c.join(", ")))
            .collect::<Vec<_>>()
            .join("; ");
        return Err(ErrorSpd::new(
            format!(
                "No se puede registrar el documento: faltan datos ({}) — {detalle}. Complétalos y vuelve a imprimirlo.",
                r.faltan.join(", ")
            ),
            "DOCUMENTO_INCOMPLETO",
        ));
    }
    // Una segunda firma vigente del mismo documento VERSIONA (sustituye a la anterior con motivo), no se duplica.
    let por_autorizado = codigo == "autorizacion_terceros";
    let version = js_num(campo(&p.plantilla, "version"));
    let vigentes = if REPETIBLES.contains(&codigo) {
        Vec::new()
    } else {
        let base = "SELECT d.id, d.firmante, d.firmado_en, d.origen FROM documento_firmado d JOIN plantilla_documento p ON p.id = d.plantilla_id
          WHERE d.paciente_id = ? AND p.codigo = ? AND p.version = ? AND d.revocado_en IS NULL";
        if por_autorizado {
            todas(
                bd,
                &format!("{base} AND d.contacto_id IS ? ORDER BY d.id"),
                params![paciente_id, codigo, version, firmante.contacto_id],
            )?
        } else {
            todas(
                bd,
                &format!("{base} ORDER BY d.id"),
                params![paciente_id, codigo, version],
            )?
        }
    };
    let motivo_sustitucion = opciones
        .and_then(|o| o.motivo.as_deref())
        .map(trim_js)
        .unwrap_or("")
        .to_string();
    if let Some(previa) = vigentes.last() {
        if opciones.and_then(|o| o.sustituir) != Some(true) {
            let que = if campo(previa, "origen").as_str() == Some("gestionado_sin_firma") {
                "Este documento ya consta como gestionado sin firma individual"
            } else {
                "Ya hay una firma vigente de este documento"
            };
            let fecha: String = js_texto(campo(previa, "firmado_en"))
                .chars()
                .take(10)
                .collect();
            return Err(ErrorSpd::new(
                format!(
                    "{que} (nº {}, {}, {}). No se registra otra igual: si es una firma nueva que la sustituye (otro firmante, otra versión del texto…), indícalo y explica el motivo; la anterior quedará revocada en el historial.",
                    js_texto(campo(previa, "id")),
                    js_texto(campo(previa, "firmante")),
                    formato_fecha(&fecha)
                ),
                "DOCUMENTO_YA_FIRMADO",
            ));
        }
        if longitud_js(&motivo_sustitucion) < 5 {
            return Err(invalido("Para sustituir una firma vigente hay que explicar el motivo (mínimo 5 caracteres)."));
        }
    }
    let id_publico = uuid_v4();
    let id = bd.transaccion(|bd| {
        for v in &vigentes {
            let vid = js_num(campo(v, "id")) as i64;
            let m = format!("Sustituida por una firma nueva: {motivo_sustitucion}");
            bd.run(
                "UPDATE documento_firmado SET revocado_en = ?, motivo_revocacion = ? WHERE id = ? AND revocado_en IS NULL",
                params![ahora_iso(ctx), m, vid],
            )?;
            ctx.auditar(
                DatosAuditoria::new("revocar", "documento_firmado")
                    .con_id(vid)
                    .con_antes(json!({ "revocado": false }))
                    .con_despues(json!({ "revocado": true, "pacienteId": paciente_id }))
                    .con_motivo(m),
            )?;
        }
        let nuevo = bd
            .run(
                "INSERT INTO documento_firmado(id_publico, paciente_id, plantilla_id, firmante, firmante_calidad, contacto_id, firmado_en, texto_impreso, hash_texto, registrado_por)
                 VALUES (?,?,?,?,?,?,?,?,?,?)",
                params![
                    id_publico,
                    paciente_id,
                    js_num(campo(&p.plantilla, "id")) as i64,
                    firmante.nombre,
                    calidad_clave(firmante.calidad),
                    firmante.contacto_id,
                    ahora_iso(ctx),
                    r.texto,
                    r.hash,
                    u.id
                ],
            )?
            .ultimo_id;
        // Si la plantilla trae «[A COMPLETAR]», se deja constancia en la auditoría.
        let mut d = DatosAuditoria::new("crear", "documento_firmado").con_id(nuevo).con_despues(json!({
            "pacienteId": paciente_id, "codigo": codigo, "version": version, "hash": r.hash,
            "firmante": firmante.nombre, "calidad": calidad_clave(firmante.calidad), "origen": "firma",
            "sinCompletar": r.sin_completar.len(),
        }));
        if !r.sin_completar.is_empty() {
            d = d.con_motivo(format!("Registrado con fragmentos sin completar ({})", r.sin_completar.len()));
        }
        ctx.auditar(d)?;
        Ok::<_, ErrorSpd>(nuevo)
    })?;
    ctx.persistir();
    Ok(IdDto { id })
}

pub fn revocar(ctx: &dyn Contexto, id: f64, motivo: &str) -> ResultadoSpd<Option<()>> {
    exigir_sesion(ctx)?;
    let bd = bd(ctx)?;
    let m = trim_js(motivo).to_string();
    if longitud_js(&m) < 3 {
        return Err(invalido("Indica el motivo de la revocación."));
    }
    let d = una(bd, "SELECT * FROM documento_firmado WHERE id = ?", [id])?
        .ok_or_else(|| no_encontrado("El documento no existe."))?;
    if veraz(campo(&d, "revocado_en")) {
        return Err(invalido("El documento ya estaba revocado."));
    }
    bd.transaccion(|bd| {
        bd.run(
            "UPDATE documento_firmado SET revocado_en = ?, motivo_revocacion = ? WHERE id = ? AND revocado_en IS NULL",
            params![ahora_iso(ctx), m, id],
        )?;
        ctx.auditar(
            DatosAuditoria::new("revocar", "documento_firmado")
                .con_id(numero_js(id))
                .con_antes(json!({ "revocado": false }))
                .con_despues(json!({ "revocado": true, "pacienteId": js_num(campo(&d, "paciente_id")) }))
                .con_motivo(m.clone()),
        )
    })?;
    ctx.persistir();
    Ok(None)
}

pub fn estado_consentimientos_dto(
    ctx: &dyn Contexto,
    paciente_id: f64,
) -> ResultadoSpd<EstadoConsentimientosDto> {
    exigir_sesion(ctx)?;
    let bd = bd(ctx)?;
    if una(
        bd,
        "SELECT 1 AS x FROM paciente WHERE id = ?",
        [paciente_id],
    )?
    .is_none()
    {
        return Err(no_encontrado("El paciente no existe."));
    }
    let (estado, firmados) = consentimientos_de(bd, paciente_id)?;
    Ok(EstadoConsentimientosDto {
        completo: estado.completo,
        faltan: estado.faltan,
        desactualizados: estado.desactualizados,
        revocados: estado.revocados,
        gestionados: estado.gestionados,
        exigido: estado.exigido,
        firmados: firmados
            .into_iter()
            .map(|f| DocumentoFirmadoDto {
                id: f.id,
                codigo: f.codigo,
                version: f.version as i64,
                firmado_en: f.firmado_en,
                firmante: f.firmante,
                revocado: f.revocado_en.as_deref().is_some_and(|s| !s.is_empty()),
                origen: match f.origen {
                    OrigenDocumento::GestionadoSinFirma => OrigenDocumentoDto::GestionadoSinFirma,
                    OrigenDocumento::Firma => OrigenDocumentoDto::Firma,
                },
                motivo_gestion: f.motivo_gestion,
                registrado_por: f.registrado_por,
            })
            .collect(),
    })
}

// ───────────────────────── «gestionado sin firma individual» ─────────────────────────

const TOPE_PACIENTES_GESTION: usize = 1000;

fn entero_positivo(x: f64) -> bool {
    x.is_finite() && x.fract() == 0.0 && x > 0.0
}

/// La farmacia da por gestionados documentos de consentimiento/información SIN firma individual. No es una firma:
/// cada paciente recibe un registro con origen `gestionado_sin_firma`, con su motivo, quién y cuándo. Todo o nada.
pub fn gestionar_sin_firma(
    ctx: &dyn Contexto,
    entrada: Option<&PeticionGestionSinFirma>,
) -> ResultadoSpd<ResultadoGestionSinFirma> {
    let u = exigir_sesion(ctx)?;
    if !puede_validar(rol_de(&u)) {
        return Err(ErrorSpd::new(
            "Sólo el titular o un farmacéutico puede dar un documento por gestionado sin firma individual.",
            "SIN_PERMISO",
        ));
    }
    let entrada = entrada.ok_or_else(|| invalido("Petición no válida."))?;
    sembrar_plantillas(ctx)?;
    let bd = bd(ctx)?;
    let simular = entrada.simular == Some(true);

    let mut codigos: Vec<String> = Vec::new();
    for c in &entrada.codigos {
        if !codigos.contains(c) {
            codigos.push(c.clone());
        }
    }
    if codigos.is_empty() {
        return Err(invalido("Elige al menos un documento."));
    }
    for c in &codigos {
        if !GESTIONABLES_SIN_FIRMA.contains(&c.as_str()) {
            return Err(invalido(format!(
                "«{c}» no se puede dar por gestionado sin firma: ese documento se firma en el acto."
            )));
        }
    }
    let motivo = trim_js(&colapsar_espacios_js(&entrada.motivo)).to_string();
    if !simular && longitud_js(&motivo) < 5 {
        return Err(invalido(
            "Escribe el motivo (p. ej. «Consentimiento recogido por el centro»): queda en el historial de cada paciente.",
        ));
    }
    if longitud_js(&motivo) > 300 {
        return Err(invalido(
            "El motivo es demasiado largo (máximo 300 caracteres).",
        ));
    }

    let tiene_ids = entrada.paciente_ids.is_some();
    let tiene_centro = entrada.centro_id.is_some();
    if tiene_ids == tiene_centro {
        return Err(invalido(
            "Indica los pacientes o el centro (una de las dos cosas).",
        ));
    }
    let mut centro: Option<String> = None;
    let filas: Vec<R> = if let Some(cid) = entrada.centro_id {
        if !entero_positivo(cid) {
            return Err(invalido("El centro no es válido."));
        }
        let c = una(bd, "SELECT nombre FROM centro WHERE id = ?", [cid])?
            .ok_or_else(|| no_encontrado("El centro no existe."))?;
        centro = Some(js_texto(campo(&c, "nombre")));
        let f = todas(
            bd,
            "SELECT id, nombre, apellido1, apellido2 FROM paciente WHERE centro_id = ? AND estado = 'activo' ORDER BY apellido1, apellido2, nombre, id",
            [cid],
        )?;
        if f.is_empty() {
            return Err(invalido("Ese centro no tiene pacientes activos."));
        }
        f
    } else {
        let mut ids: Vec<f64> = Vec::new();
        for i in entrada.paciente_ids.as_deref().unwrap_or(&[]) {
            if !ids.contains(i) {
                ids.push(*i);
            }
        }
        if ids.is_empty() || ids.iter().any(|i| !entero_positivo(*i)) {
            return Err(invalido("La lista de pacientes no es válida."));
        }
        let mut f = Vec::new();
        for id in ids {
            f.push(
                una(
                    bd,
                    "SELECT id, nombre, apellido1, apellido2 FROM paciente WHERE id = ?",
                    [id],
                )?
                .ok_or_else(|| {
                    no_encontrado(format!("El paciente {} no existe.", numero_js(id)))
                })?,
            );
        }
        f
    };
    if filas.len() > TOPE_PACIENTES_GESTION {
        return Err(invalido(format!(
            "Demasiados pacientes de una vez (máximo {TOPE_PACIENTES_GESTION})."
        )));
    }

    struct Doc {
        codigo: String,
        titulo: String,
        version: f64,
        plantilla_id: i64,
    }
    let mut documentos: Vec<Doc> = Vec::new();
    for c in &codigos {
        let pl = plantilla_vigente(bd, c)?;
        documentos.push(Doc {
            codigo: c.clone(),
            titulo: js_texto(campo(&pl, "titulo")),
            version: js_num(campo(&pl, "version")),
            plantilla_id: js_num(campo(&pl, "id")) as i64,
        });
    }
    let mut pacientes: Vec<PacienteGestionado> = Vec::new();
    for f in &filas {
        let (mut registrados, mut saltados) = (Vec::new(), Vec::new());
        let pid = js_num(campo(f, "id")) as i64;
        for d in &documentos {
            let ya = una(
                bd,
                "SELECT 1 AS x FROM documento_firmado WHERE paciente_id = ? AND plantilla_id = ? AND revocado_en IS NULL",
                params![pid, d.plantilla_id],
            )?;
            if ya.is_some() {
                &mut saltados
            } else {
                &mut registrados
            }
            .push(d.codigo.clone());
        }
        pacientes.push(PacienteGestionado {
            id: pid,
            nombre: nombre_completo(f),
            registrados,
            saltados,
        });
    }
    let resultado = ResultadoGestionSinFirma {
        simulado: simular,
        documentos: documentos
            .iter()
            .map(|d| DocumentoGestionado {
                codigo: d.codigo.clone(),
                titulo: d.titulo.clone(),
                version: d.version as i64,
            })
            .collect(),
        total_pacientes: pacientes.len() as i64,
        total_registrados: pacientes.iter().map(|p| p.registrados.len() as i64).sum(),
        total_saltados: pacientes.iter().map(|p| p.saltados.len() as i64).sum(),
        pacientes,
    };
    if simular || resultado.total_registrados == 0 {
        return Ok(resultado);
    }

    let fecha = formato_fecha(&hoy_iso(ctx));
    bd.transaccion(|bd| {
        for p in &resultado.pacientes {
            for codigo in &p.registrados {
                let d = documentos.iter().find(|x| &x.codigo == codigo).expect("documento elegido");
                let texto = texto_gestionado_sin_firma(&DatosGestionadoSinFirma {
                    titulo: d.titulo.clone(),
                    version: d.version,
                    motivo: motivo.clone(),
                    usuario: u.nombre.clone(),
                    fecha: fecha.clone(),
                    centro: centro.clone(),
                });
                let hash = sha256_hex(&texto);
                let id = bd
                    .run(
                        "INSERT INTO documento_firmado(id_publico, paciente_id, plantilla_id, firmante, firmante_calidad, firmado_en, texto_impreso, hash_texto, registrado_por, origen, motivo_gestion)
                         VALUES (?,?,?,?,?,?,?,?,?,?,?)",
                        params![
                            uuid_v4(),
                            p.id,
                            d.plantilla_id,
                            "Sin firma individual",
                            "sin_firma",
                            ahora_iso(ctx),
                            texto,
                            hash,
                            u.id,
                            "gestionado_sin_firma",
                            motivo
                        ],
                    )?
                    .ultimo_id;
                let mut despues = json!({ "pacienteId": p.id, "codigo": codigo, "version": d.version, "hash": hash, "origen": "gestionado_sin_firma" });
                if let Some(c) = &centro {
                    despues["centro"] = json!(c);
                }
                ctx.auditar(
                    DatosAuditoria::new("crear", "documento_firmado")
                        .con_id(id)
                        .con_despues(despues)
                        .con_motivo(format!("Gestionado sin firma individual: {motivo}")),
                )?;
            }
        }
        let mut despues = json!({ "origen": "gestionado_sin_firma" });
        if let Some(c) = &centro {
            despues["centro"] = json!(c);
        }
        despues["pacientes"] = json!(resultado.total_pacientes);
        despues["documentos"] = json!(codigos);
        despues["registrados"] = json!(resultado.total_registrados);
        despues["saltados"] = json!(resultado.total_saltados);
        let mut d = DatosAuditoria::new("crear", "consentimiento")
            .con_despues(despues)
            .con_motivo(format!("Gestionado sin firma individual: {motivo}"));
        if let Some(cid) = entrada.centro_id {
            d = d.con_id(numero_js(cid));
        }
        ctx.auditar(d)
    })?;
    ctx.persistir();
    Ok(resultado)
}
