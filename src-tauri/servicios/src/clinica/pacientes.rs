//! Pacientes, centros, contactos y datos de salud (port de `clinica/pacientes.ts`).
//! Toda escritura: transacción + auditoría dentro + persistir al final.

use std::collections::{HashMap, HashSet};
use std::sync::Mutex;

use rusqlite::{params, Row};
use serde_json::{json, Value};
use spd_dominio::alergias_atc::normalizar_codigo_atc;
use spd_dominio::aptitud_spd::normalizar;
use spd_dominio::js::{es_espacio_js, trim_js};
use spd_dominio::origen_paciente::{
    buscar_centro_igual, normalizar_nombre_centro, resumir_origen, CentroBasico, CentroConTipo,
    PacienteOrigen, TIPOS_CENTRO,
};
use spd_dominio::situacion_paciente::{comprobar_reactivacion, comprobar_salida};

use super::cobertura::cobertura_por_paciente;
use super::comun::*;
use crate::bd::Bd;
use crate::contexto::{Contexto, DatosAuditoria};
use crate::contrato::{
    CentroDto, CentroEntrada, CentroNombreTipo, CentroObtenido, ContactoDto, ContactoEntrada,
    EstadoBajaPaciente, EstadoPaciente, FiltroEstadoPaciente, FiltroPacientes, NuevoPaciente,
    OrigenPaciente, PacienteDto, PacienteResumen, ResumenOrigen, SaludDatoDto, SaludEntrada, Sexo,
    TipoCentro,
};
use crate::error::{ErrorSpd, ResultadoSpd};

fn a_json<T: serde::Serialize>(v: &T) -> Value {
    serde_json::to_value(v).unwrap_or(Value::Null)
}

pub fn tipo_centro_desde(s: Option<&str>) -> Option<TipoCentro> {
    s.and_then(|s| TIPOS_CENTRO.iter().copied().find(|t| t.como_str() == s))
}

pub fn estado_paciente_desde(s: &str) -> EstadoPaciente {
    match s {
        "pausado" => EstadoPaciente::Pausado,
        "baja" => EstadoPaciente::Baja,
        "fallecido" => EstadoPaciente::Fallecido,
        _ => EstadoPaciente::Activo,
    }
}

pub fn estado_paciente_str(e: EstadoPaciente) -> &'static str {
    match e {
        EstadoPaciente::Activo => "activo",
        EstadoPaciente::Pausado => "pausado",
        EstadoPaciente::Baja => "baja",
        EstadoPaciente::Fallecido => "fallecido",
    }
}

fn sexo_desde(s: Option<String>) -> Option<Sexo> {
    match s.as_deref() {
        Some("M") => Some(Sexo::M),
        Some("H") => Some(Sexo::H),
        Some("X") => Some(Sexo::X),
        _ => None,
    }
}

fn sexo_str(s: Sexo) -> &'static str {
    match s {
        Sexo::M => "M",
        Sexo::H => "H",
        Sexo::X => "X",
    }
}

pub fn paciente_dto(r: &Row<'_>) -> rusqlite::Result<PacienteDto> {
    let estado: String = r.get("estado")?;
    Ok(PacienteDto {
        id: r.get("id")?,
        id_publico: r.get("id_publico")?,
        nombre: r.get("nombre")?,
        apellido1: r.get("apellido1")?,
        apellido2: r.get("apellido2")?,
        fecha_nacimiento: r.get("fecha_nacimiento")?,
        sexo: sexo_desde(r.get("sexo")?),
        dni_nie: r.get("dni_nie")?,
        cip_autonomico: r.get("cip_autonomico")?,
        cip_sns: r.get("cip_sns")?,
        nass: r.get("nass")?,
        tsi_ccaa: r.get("tsi_ccaa")?,
        aseguradora: r.get("aseguradora")?,
        direccion: r.get("direccion")?,
        codigo_postal: r.get("codigo_postal")?,
        municipio: r.get("municipio")?,
        telefono: r.get("telefono")?,
        telefono2: r.get("telefono2")?,
        email: r.get("email")?,
        centro_id: r.get("centro_id")?,
        planta: r.get("planta")?,
        habitacion: r.get("habitacion")?,
        necesita_braille: col_bool(r, "necesita_braille")?,
        letra_grande: col_bool(r, "letra_grande")?,
        estado: estado_paciente_desde(&estado),
        motivo_estado: r.get("motivo_estado")?,
        alta_en: r.get("alta_en")?,
        baja_en: r.get("baja_en")?,
        proxima_revision: r.get("proxima_revision")?,
        notas: r.get("notas")?,
        estado_desde: None,
        avisos: None,
    })
}

pub fn leer_paciente(bd: &Bd, id: f64) -> ResultadoSpd<Option<PacienteDto>> {
    una(
        bd,
        "SELECT * FROM paciente WHERE id = ?",
        [id],
        paciente_dto,
    )
}

pub(crate) fn exigir_paciente(bd: &Bd, id: f64) -> ResultadoSpd<PacienteDto> {
    if !id.is_finite() || id.fract() != 0.0 {
        return Err(invalido("Paciente no válido."));
    }
    leer_paciente(bd, id)?.ok_or_else(|| no_encontrado("Paciente no encontrado."))
}

/// DNI/NIE: se normaliza (mayúsculas, sin espacios, puntos ni guiones) y se comprueba el FORMATO (8 cifras + letra, o
/// X/Y/Z + 7 cifras + letra). La letra de control NO se valida: una fórmula sin contrastar rechazaría documentos buenos.
pub fn normalizar_dni(v: Option<&str>) -> ResultadoSpd<Option<String>> {
    let Some(t) = texto(v, "DNI/NIE", 30)? else {
        return Ok(None);
    };
    let n: String = t
        .to_uppercase()
        .chars()
        .filter(|c| !(es_espacio_js(*c) || *c == '.' || *c == '-'))
        .collect();
    if n.is_empty() {
        return Ok(None);
    }
    let b = n.as_bytes();
    let letra = |c: u8| c.is_ascii_uppercase();
    let ok = (b.len() == 9 && b[..8].iter().all(u8::is_ascii_digit) && letra(b[8]))
        || (b.len() == 9
            && matches!(b[0], b'X' | b'Y' | b'Z')
            && b[1..8].iter().all(u8::is_ascii_digit)
            && letra(b[8]));
    if !ok {
        return Err(invalido(format!("El DNI/NIE «{t}» no tiene un formato válido (8 cifras y una letra, o X/Y/Z, 7 cifras y una letra).")));
    }
    Ok(Some(n))
}

/// Fecha de nacimiento verosímil: de 1900 a hoy.
const NACIMIENTO_MINIMO: &str = "1900-01-01";

/// Código postal español: 5 cifras.
fn codigo_postal_valido(v: Option<&str>) -> ResultadoSpd<Option<String>> {
    let Some(t) = texto(v, "código postal", 10)? else {
        return Ok(None);
    };
    if !(t.len() == 5 && t.bytes().all(|c| c.is_ascii_digit())) {
        return Err(invalido(format!(
            "El código postal «{t}» no es válido (5 cifras)."
        )));
    }
    Ok(Some(t))
}

/// `/^[^\s@]+@[^\s@]+\.[^\s@]+$/`.
pub(crate) fn email_valido(e: &str) -> bool {
    let bueno = |s: &str| !s.is_empty() && !s.chars().any(|c| es_espacio_js(c) || c == '@');
    let Some((local, dominio)) = e.split_once('@') else {
        return false;
    };
    if !bueno(local) {
        return false;
    }
    // [^\s@]+\.[^\s@]+ sobre el resto (sin otra @): algún punto con texto a los dos lados.
    if dominio.contains('@') || dominio.chars().any(es_espacio_js) {
        return false;
    }
    dominio
        .char_indices()
        .any(|(i, c)| c == '.' && i > 0 && i + 1 < dominio.len())
}

fn nombre_completo(partes: &[Option<&str>]) -> String {
    partes
        .iter()
        .flatten()
        .filter(|s| !s.is_empty())
        .copied()
        .collect::<Vec<_>>()
        .join(" ")
}

struct DatosPaciente {
    nombre: String,
    apellido1: String,
    apellido2: Option<String>,
    fecha_nacimiento: Option<String>,
    sexo: Option<&'static str>,
    dni_nie: Option<String>,
    cip_autonomico: Option<String>,
    cip_sns: Option<String>,
    nass: Option<String>,
    tsi_ccaa: Option<String>,
    aseguradora: Option<String>,
    direccion: Option<String>,
    codigo_postal: Option<String>,
    municipio: Option<String>,
    telefono: Option<String>,
    telefono2: Option<String>,
    email: Option<String>,
    centro_id: Option<i64>,
    planta: Option<String>,
    habitacion: Option<String>,
    necesita_braille: bool,
    letra_grande: bool,
    proxima_revision: Option<String>,
    notas: Option<String>,
}

/// Mismo nombre y apellidos (sin tildes ni mayúsculas) y misma fecha de nacimiento que otro paciente.
fn avisos_duplicado(bd: &Bd, d: &DatosPaciente, excluir_id: i64) -> ResultadoSpd<Vec<String>> {
    let Some(fecha) = &d.fecha_nacimiento else {
        return Ok(Vec::new());
    };
    let clave = |n: &str, a1: &str, a2: Option<&str>| -> String {
        let base = normalizar(Some(&nombre_completo(&[Some(n), Some(a1), a2])));
        let limpio: String = base
            .chars()
            .filter(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || *c == 'ñ' || *c == ' ')
            .collect();
        let mut out = String::new();
        let mut esp = false;
        for c in limpio.chars() {
            if es_espacio_js(c) {
                if !esp {
                    out.push(' ');
                }
                esp = true;
            } else {
                out.push(c);
                esp = false;
            }
        }
        spd_dominio::js::trim_js(&out).to_string()
    };
    let mia = clave(&d.nombre, &d.apellido1, d.apellido2.as_deref());
    let otros = todas(
        bd,
        "SELECT id, nombre, apellido1, apellido2, estado FROM paciente WHERE fecha_nacimiento = ? AND id <> ?",
        params![fecha, excluir_id],
        |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, Option<String>>(3)?,
                r.get::<_, String>(4)?,
            ))
        },
    )?;
    Ok(otros
        .into_iter()
        .filter(|o| clave(&o.1, &o.2, o.3.as_deref()) == mia)
        .map(|o| {
            format!(
                "Posible paciente duplicado: ya existe {} (nº {}, {}) con el mismo nombre y la misma fecha de nacimiento. Comprueba que no es la misma persona antes de seguir.",
                nombre_completo(&[Some(&o.1), Some(&o.2), o.3.as_deref()]),
                o.0,
                o.4
            )
        })
        .collect())
}

// ───────────────────────────── Pacientes ─────────────────────────────

/// Un listado de pacientes es una lectura MASIVA de datos de salud: queda en la auditoría, pero una vez por sesión y
/// minuto (y tipo).
pub const MS_ENTRE_AUDITORIAS_LISTADO: i64 = 60_000;

/// Últimas auditorías de listado por sesión (`ultimaAuditoriaListado`, un WeakMap por objeto de sesión en el TS; aquí
/// por id de usuario). Vive en el estado del grupo clínica.
#[derive(Debug, Default)]
pub struct EstadoListado {
    vistos: Mutex<HashMap<i64, UltimasAuditorias>>,
}

/// Instante (ms) del último listado auditado de cada tipo: (lista, búsqueda).
type UltimasAuditorias = (Option<i64>, Option<i64>);

fn auditar_listado(
    ctx: &dyn Contexto,
    bd: &Bd,
    estado_listado: &EstadoListado,
    f: &FiltroPacientes,
    resultados: usize,
) -> ResultadoSpd<()> {
    let Some(sesion) = ctx.sesion() else {
        return Ok(());
    };
    let busqueda = f
        .texto
        .as_deref()
        .is_some_and(|t| !spd_dominio::js::trim_js(t).is_empty());
    let ahora = ctx.ahora().timestamp_millis();
    {
        let mut vistos = estado_listado
            .vistos
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let visto = vistos.entry(sesion.id).or_insert((None, None));
        let ranura = if busqueda { &mut visto.1 } else { &mut visto.0 };
        if ranura.is_some_and(|t| ahora - t < MS_ENTRE_AUDITORIAS_LISTADO) {
            return Ok(());
        }
        *ranura = Some(ahora);
    }
    // Nada del texto buscado (puede ser un nombre): sólo que hubo búsqueda, los filtros y cuántos pacientes se vieron.
    bd.transaccion(|_| {
        ctx.auditar(
            DatosAuditoria {
                accion: "consultar".into(),
                entidad: "listado_pacientes".into(),
                ..Default::default()
            }
            .con_despues(json!({
                "busqueda": busqueda,
                "resultados": resultados,
                "estado": f.estado.map(|e| a_json(&e)).unwrap_or(Value::Null),
                "origen": f.origen.map(|e| a_json(&e)).unwrap_or(Value::Null),
                "centroId": f.centro_id.map(Value::from).unwrap_or(Value::Null),
                "centroTipo": f.centro_tipo.map(|e| a_json(&e)).unwrap_or(Value::Null),
            }))
            .con_motivo("Consulta de listado de pacientes"),
        )
    })?;
    ctx.persistir();
    Ok(())
}

struct FilaLista {
    id: i64,
    nombre: String,
    apellido1: String,
    apellido2: Option<String>,
    estado: String,
    centro_id: Option<i64>,
    centro_nombre: Option<String>,
    centro_tipo: Option<String>,
    planta: Option<String>,
    habitacion: Option<String>,
    dni_nie: Option<String>,
    cip_autonomico: Option<String>,
    cip_sns: Option<String>,
    proxima_revision: Option<String>,
}

fn quitar(s: &str, f: impl Fn(char) -> bool) -> String {
    s.chars().filter(|c| !f(*c)).collect()
}

pub fn listar_pacientes(
    ctx: &dyn Contexto,
    estado_listado: &EstadoListado,
    filtro: Option<&FiltroPacientes>,
) -> ResultadoSpd<Vec<PacienteResumen>> {
    exigir_sesion(ctx)?;
    let bd = bd(ctx)?;
    let vacio = FiltroPacientes::default();
    let f = filtro.unwrap_or(&vacio);
    let hoy = hoy_iso(ctx);
    let filas = todas(
        bd,
        "SELECT p.*, c.nombre AS centro_nombre, c.tipo AS centro_tipo FROM paciente p LEFT JOIN centro c ON c.id = p.centro_id
        ORDER BY p.apellido1 COLLATE NOCASE, p.apellido2 COLLATE NOCASE, p.nombre COLLATE NOCASE, p.id",
        [],
        |r| {
            Ok(FilaLista {
                id: r.get("id")?,
                nombre: r.get("nombre")?,
                apellido1: r.get("apellido1")?,
                apellido2: r.get("apellido2")?,
                estado: r.get("estado")?,
                centro_id: r.get("centro_id")?,
                centro_nombre: r.get("centro_nombre")?,
                centro_tipo: r.get("centro_tipo")?,
                planta: r.get("planta")?,
                habitacion: r.get("habitacion")?,
                dni_nie: r.get("dni_nie")?,
                cip_autonomico: r.get("cip_autonomico")?,
                cip_sns: r.get("cip_sns")?,
                proxima_revision: r.get("proxima_revision")?,
            })
        },
    )?;

    // Filtros (en memoria: la búsqueda sin tildes no la sabe hacer SQLite). Los valores no válidos ya los rechaza el tipo.
    let tokens: Vec<String> = normalizar(f.texto.as_deref())
        .split(' ')
        .filter(|t| !t.is_empty())
        .map(str::to_string)
        .collect();
    let tokens_dni: Vec<String> = tokens
        .iter()
        .map(|t| quitar(t, |c| c == '.' || c == '-'))
        .collect();
    let visibles: Vec<&FilaLista> = filas
        .iter()
        .filter(|r| {
            match f.estado {
                None => {
                    if r.estado == "baja" || r.estado == "fallecido" {
                        return false;
                    }
                }
                Some(FiltroEstadoPaciente::Todos) => {}
                Some(e) => {
                    if a_json(&e).as_str() != Some(r.estado.as_str()) {
                        return false;
                    }
                }
            }
            if let Some(c) = f.centro_id {
                if r.centro_id.map(|x| x as f64) != Some(c) {
                    return false;
                }
            }
            if f.origen == Some(OrigenPaciente::Individual) && r.centro_id.is_some() {
                return false;
            }
            if f.origen == Some(OrigenPaciente::Centro) && r.centro_id.is_none() {
                return false;
            }
            if let Some(t) = f.centro_tipo {
                if r.centro_id.is_none() || r.centro_tipo.as_deref() != Some(t.como_str()) {
                    return false;
                }
            }
            if tokens.is_empty() {
                return true;
            }
            let nc =
                nombre_completo(&[Some(&r.nombre), Some(&r.apellido1), r.apellido2.as_deref()]);
            let pajar = normalizar(Some(&nombre_completo(&[
                Some(&r.nombre),
                Some(&r.apellido1),
                r.apellido2.as_deref(),
                Some(&nc),
                r.dni_nie.as_deref(),
                r.cip_autonomico.as_deref(),
                r.cip_sns.as_deref(),
            ])));
            let pajar_dni = quitar(&normalizar(Some(r.dni_nie.as_deref().unwrap_or(""))), |c| {
                c == '.' || c == '-' || es_espacio_js(c)
            });
            tokens.iter().enumerate().all(|(i, t)| {
                pajar.contains(t.as_str())
                    || (!pajar_dni.is_empty() && pajar_dni.contains(tokens_dni[i].as_str()))
            })
        })
        .collect();

    // Datos agregados en pocas consultas (nada de una consulta por paciente).
    let mut alergias: HashMap<i64, Vec<String>> = HashMap::new();
    for (pid, d, g) in todas(
        bd,
        "SELECT paciente_id, descripcion, atc_prefijo FROM salud_dato WHERE tipo = 'alergia' AND vigente = 1 ORDER BY id",
        [],
        |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?, r.get::<_, Option<String>>(2)?)),
    )? {
        let d = match g {
            Some(p) => format!("{d} (grupo ATC {p})"),
            None => d,
        };
        alergias.entry(pid).or_default().push(d);
    }
    let con_consentimiento: HashSet<i64> = todas(
        bd,
        "SELECT DISTINCT d.paciente_id FROM documento_firmado d JOIN plantilla_documento pl ON pl.id = d.plantilla_id
        WHERE pl.codigo = 'consentimiento_spd' AND d.revocado_en IS NULL",
        [],
        |r| r.get(0),
    )?
    .into_iter()
    .collect();
    // Con consentimiento, pero ninguno es una firma real: consta «gestionado sin firma individual».
    let con_firma_real: HashSet<i64> = todas(
        bd,
        "SELECT DISTINCT d.paciente_id FROM documento_firmado d JOIN plantilla_documento pl ON pl.id = d.plantilla_id
        WHERE pl.codigo = 'consentimiento_spd' AND d.revocado_en IS NULL AND d.origen = 'firma'",
        [],
        |r| r.get(0),
    )?
    .into_iter()
    .collect();
    let mut fin_prep: HashMap<i64, Option<String>> = HashMap::new();
    for (pid, fin) in todas(
        bd,
        "SELECT paciente_id, MAX(fecha_fin) AS fin FROM preparacion WHERE estado <> 'anulado' GROUP BY paciente_id",
        [],
        |r| Ok((r.get::<_, i64>(0)?, r.get::<_, Option<String>>(1)?)),
    )? {
        fin_prep.insert(pid, fin);
    }
    let cobertura = cobertura_por_paciente(bd, &hoy)?;
    auditar_listado(ctx, bd, estado_listado, f, visibles.len())?;

    visibles
        .into_iter()
        .map(|r| {
            let proxima = match fin_prep.get(&r.id) {
                None => None,
                Some(fin) => Some(sumar_dias(fin.as_deref().unwrap_or("null"), 1)?),
            };
            Ok(PacienteResumen {
                id: r.id,
                nombre_completo: nombre_completo(&[
                    Some(&r.nombre),
                    Some(&r.apellido1),
                    r.apellido2.as_deref(),
                ]),
                estado: estado_paciente_desde(&r.estado),
                centro: r.centro_nombre.clone(),
                planta: r.planta.clone(),
                habitacion: r.habitacion.clone(),
                origen: if r.centro_id.is_none() {
                    OrigenPaciente::Individual
                } else {
                    OrigenPaciente::Centro
                },
                centro_id: r.centro_id,
                centro_tipo: r.centro_id.map(|_| {
                    tipo_centro_desde(r.centro_tipo.as_deref()).unwrap_or(TipoCentro::Otro)
                }),
                alergias: alergias.get(&r.id).cloned().unwrap_or_default(),
                consentimiento_spd: con_consentimiento.contains(&r.id),
                consentimiento_gestionado: Some(
                    con_consentimiento.contains(&r.id) && !con_firma_real.contains(&r.id),
                ),
                cobertura_dias: cobertura.get(&r.id).copied().flatten().map(|d| d as f64),
                proxima_preparacion: proxima,
                proxima_revision: r.proxima_revision.clone(),
            })
        })
        .collect()
}

pub fn obtener_paciente(ctx: &dyn Contexto, id: f64) -> ResultadoSpd<PacienteDto> {
    exigir_sesion(ctx)?;
    let bd = bd(ctx)?;
    let dto = bd.transaccion(|bd| {
        let mut p = exigir_paciente(bd, id)?;
        p.estado_desde = super::situacion::estado_desde(bd, &p)?;
        ctx.auditar(DatosAuditoria::new("ver", "paciente").con_id(p.id))?;
        Ok::<_, ErrorSpd>(p)
    })?;
    ctx.persistir();
    Ok(dto)
}

fn validar_paciente(
    bd: &Bd,
    p: &NuevoPaciente,
    hoy: &str,
    centro_actual: Option<i64>,
) -> ResultadoSpd<DatosPaciente> {
    let nombre = texto_obligatorio(Some(&p.nombre), "el nombre", 100)?;
    let apellido1 = texto_obligatorio(Some(&p.apellido1), "el primer apellido", 100)?;
    let fecha_nacimiento = texto(p.fecha_nacimiento.as_deref(), "fecha de nacimiento", 10)?;
    if let Some(f) = &fecha_nacimiento {
        if !es_fecha_iso(f) {
            return Err(invalido(
                "La fecha de nacimiento no es válida (AAAA-MM-DD).",
            ));
        }
        if f.as_str() > hoy {
            return Err(invalido("La fecha de nacimiento no puede ser futura."));
        }
        if f.as_str() < NACIMIENTO_MINIMO {
            return Err(invalido(
                "La fecha de nacimiento no es verosímil (anterior a 1900): comprueba el año.",
            ));
        }
    }
    let sexo = p.sexo.map(sexo_str);
    let proxima_revision = texto(p.proxima_revision.as_deref(), "próxima revisión", 10)?;
    if let Some(r) = &proxima_revision {
        if !es_fecha_iso(r) {
            return Err(invalido(
                "La fecha de próxima revisión no es válida (AAAA-MM-DD).",
            ));
        }
    }
    let email = texto(p.email.as_deref(), "correo electrónico", 200)?;
    if let Some(e) = &email {
        if !email_valido(e) {
            return Err(invalido("El correo electrónico no es válido."));
        }
    }
    let mut centro_id = None;
    if let Some(cid) = p.centro_id {
        let c = una(bd, "SELECT activo FROM centro WHERE id = ?", [cid], |r| {
            col_bool(r, "activo")
        })?;
        let Some(activo) = c else {
            return Err(invalido("El centro indicado no existe."));
        };
        // Un centro dado de baja no admite pacientes nuevos; quien ya estaba en él puede seguir.
        if !activo && Some(cid) != centro_actual.map(|x| x as f64) {
            return Err(invalido(
                "Ese centro está dado de baja: reactívalo o elige otro.",
            ));
        }
        centro_id = Some(cid as i64);
    }
    Ok(DatosPaciente {
        nombre,
        apellido1,
        apellido2: texto(p.apellido2.as_deref(), "segundo apellido", 100)?,
        fecha_nacimiento,
        sexo,
        dni_nie: normalizar_dni(p.dni_nie.as_deref())?,
        cip_autonomico: texto(p.cip_autonomico.as_deref(), "CIP autonómico", 60)?,
        cip_sns: texto(p.cip_sns.as_deref(), "CIP-SNS", 60)?,
        nass: texto(p.nass.as_deref(), "NASS", 60)?,
        tsi_ccaa: texto(p.tsi_ccaa.as_deref(), "comunidad de la tarjeta", 100)?,
        aseguradora: texto(p.aseguradora.as_deref(), "aseguradora", 100)?,
        direccion: texto(p.direccion.as_deref(), "dirección", 200)?,
        codigo_postal: codigo_postal_valido(p.codigo_postal.as_deref())?,
        municipio: texto(p.municipio.as_deref(), "municipio", 100)?,
        telefono: texto(p.telefono.as_deref(), "teléfono", 40)?,
        telefono2: texto(p.telefono2.as_deref(), "segundo teléfono", 40)?,
        email,
        centro_id,
        planta: if centro_id.is_none() {
            None
        } else {
            texto(p.planta.as_deref(), "planta", 40)?
        },
        habitacion: if centro_id.is_none() {
            None
        } else {
            texto(p.habitacion.as_deref(), "habitación", 40)?
        },
        necesita_braille: p.necesita_braille,
        letra_grande: p.letra_grande,
        proxima_revision,
        notas: texto(p.notas.as_deref(), "notas", 4000)?,
    })
}

/// UUID v4 aleatorio (`crypto.randomUUID()`).
pub fn uuid_v4() -> ResultadoSpd<String> {
    let mut b = [0u8; 16];
    getrandom::getrandom(&mut b)
        .map_err(|e| interno(format!("No hay aleatoriedad del sistema: {e}")))?;
    b[6] = (b[6] & 0x0f) | 0x40;
    b[8] = (b[8] & 0x3f) | 0x80;
    let h = hex::encode(b);
    Ok(format!(
        "{}-{}-{}-{}-{}",
        &h[0..8],
        &h[8..12],
        &h[12..16],
        &h[16..20],
        &h[20..32]
    ))
}

fn con_avisos(mut p: PacienteDto, avisos: Vec<String>) -> PacienteDto {
    if !avisos.is_empty() {
        p.avisos = Some(avisos);
    }
    p
}

/// `guardarPaciente`. `estado_pedido` es el `estado` que trae el objeto (no está en `NuevoPaciente` del contrato, pero
/// el TS lo lee): `'activo'` reactiva un paciente que no lo está; el resto de campos nunca cambia el estado.
pub fn guardar_paciente(
    ctx: &dyn Contexto,
    p: &NuevoPaciente,
    estado_pedido: Option<&str>,
) -> ResultadoSpd<PacienteDto> {
    exigir_sesion(ctx)?;
    let bd = bd(ctx)?;
    let hoy = hoy_iso(ctx);
    let dto = bd.transaccion(|bd| -> ResultadoSpd<PacienteDto> {
        let centro_actual = match p.id {
            Some(id) => una(bd, "SELECT centro_id FROM paciente WHERE id = ?", [id], |r| {
                r.get::<_, Option<i64>>(0)
            })?
            .flatten(),
            None => None,
        };
        let d = validar_paciente(bd, p, &hoy, centro_actual)?;
        if let Some(id) = p.id {
            let antes = exigir_paciente(bd, id)?;
            let id = antes.id;
            if let Some(dni) = &d.dni_nie {
                let otro = una(
                    bd,
                    "SELECT id, nombre, apellido1 FROM paciente WHERE dni_nie = ? AND id <> ?",
                    params![dni, id],
                    |r| Ok((r.get::<_, String>(1)?, r.get::<_, String>(2)?)),
                )?;
                if let Some((n, a)) = otro {
                    return Err(invalido(format!("Ya existe otro paciente con ese DNI/NIE ({n} {a}).")));
                }
            }
            // Reactivar (volver al servicio) sólo se pide de forma explícita.
            let reactivar = estado_pedido == Some("activo") && antes.estado != EstadoPaciente::Activo;
            if reactivar {
                // Un fallecimiento no se deshace al guardar la ficha: hay que pedirlo aparte y confirmarlo.
                comprobar_reactivacion(estado_paciente_str(antes.estado), false)
                    .map_err(|p| ErrorSpd::new(p.texto, p.codigo))?;
            }
            bd.run(
                "UPDATE paciente SET nombre=?, apellido1=?, apellido2=?, fecha_nacimiento=?, sexo=?, dni_nie=?, cip_autonomico=?, cip_sns=?, nass=?, tsi_ccaa=?,
             aseguradora=?, direccion=?, codigo_postal=?, municipio=?, telefono=?, telefono2=?, email=?, centro_id=?, habitacion=?,
             necesita_braille=?, letra_grande=?, proxima_revision=?, notas=?, planta=? WHERE id=?",
                params![
                    d.nombre, d.apellido1, d.apellido2, d.fecha_nacimiento, d.sexo, d.dni_nie, d.cip_autonomico, d.cip_sns, d.nass,
                    d.tsi_ccaa, d.aseguradora, d.direccion, d.codigo_postal, d.municipio, d.telefono, d.telefono2, d.email,
                    d.centro_id, d.habitacion, bool_db(d.necesita_braille), bool_db(d.letra_grande), d.proxima_revision, d.notas, d.planta, id
                ],
            )?;
            if reactivar {
                bd.run(
                    "UPDATE paciente SET estado='activo', motivo_estado=NULL, baja_en=NULL WHERE id=?",
                    [id],
                )?;
            }
            let despues = exigir_paciente(bd, id as f64)?;
            ctx.auditar(
                DatosAuditoria::new("modificar", "paciente")
                    .con_id(id)
                    .con_antes(a_json(&antes))
                    .con_despues(a_json(&despues)),
            )?;
            if reactivar {
                ctx.auditar(
                    DatosAuditoria::new("reactivar", "paciente")
                        .con_id(id)
                        .con_antes(json!({ "estado": estado_paciente_str(antes.estado) }))
                        .con_despues(json!({ "estado": "activo" }))
                        .con_motivo("Vuelve al servicio"),
                )?;
            }
            let avisos = avisos_duplicado(bd, &d, id)?;
            return Ok(con_avisos(despues, avisos));
        }
        if let Some(dni) = &d.dni_nie {
            let otro = una(
                bd,
                "SELECT nombre, apellido1, estado FROM paciente WHERE dni_nie = ?",
                [dni],
                |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?)),
            )?;
            if let Some((n, a, e)) = otro {
                return Err(invalido(format!("Ya existe un paciente con ese DNI/NIE ({n} {a}, {e}). Abre su ficha en lugar de crear otra.")));
            }
        }
        // docs/04 §4.9: por defecto, semestral.
        let revision = match &d.proxima_revision {
            Some(r) => r.clone(),
            None => sumar_meses(&hoy, 6)?,
        };
        let nuevo = bd
            .run(
                "INSERT INTO paciente(id_publico,nombre,apellido1,apellido2,fecha_nacimiento,sexo,dni_nie,cip_autonomico,cip_sns,nass,tsi_ccaa,aseguradora,
           direccion,codigo_postal,municipio,telefono,telefono2,email,centro_id,habitacion,necesita_braille,letra_grande,estado,alta_en,proxima_revision,notas,planta)
         VALUES (?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,'activo',?,?,?,?)",
                params![
                    uuid_v4()?, d.nombre, d.apellido1, d.apellido2, d.fecha_nacimiento, d.sexo, d.dni_nie, d.cip_autonomico, d.cip_sns,
                    d.nass, d.tsi_ccaa, d.aseguradora, d.direccion, d.codigo_postal, d.municipio, d.telefono, d.telefono2, d.email,
                    d.centro_id, d.habitacion, bool_db(d.necesita_braille), bool_db(d.letra_grande), hoy, revision, d.notas, d.planta
                ],
            )?
            .ultimo_id;
        let creado = exigir_paciente(bd, nuevo as f64)?;
        let avisos = avisos_duplicado(bd, &d, nuevo)?;
        let mut aud = DatosAuditoria::new("crear", "paciente")
            .con_id(nuevo)
            .con_despues(a_json(&creado));
        if !avisos.is_empty() {
            aud = aud.con_motivo(avisos.join(" "));
        }
        ctx.auditar(aud)?;
        Ok(con_avisos(creado, avisos))
    })?;
    ctx.persistir();
    Ok(dto)
}

pub fn dar_de_baja_paciente(
    ctx: &dyn Contexto,
    id: f64,
    motivo: Option<&str>,
    estado: EstadoBajaPaciente,
) -> ResultadoSpd<PacienteDto> {
    exigir_sesion(ctx)?;
    let bd = bd(ctx)?;
    let hoy = hoy_iso(ctx);
    let dto = bd.transaccion(|bd| -> ResultadoSpd<PacienteDto> {
        let antes = exigir_paciente(bd, id)?;
        let m = texto_obligatorio(motivo, "el motivo", 500)?;
        let e = match estado {
            EstadoBajaPaciente::Pausado => "pausado",
            EstadoBajaPaciente::Baja => "baja",
            EstadoBajaPaciente::Fallecido => "fallecido",
        };
        comprobar_salida(estado_paciente_str(antes.estado), e)
            .map_err(|p| ErrorSpd::new(p.texto, p.codigo))?;
        bd.run(
            "UPDATE paciente SET estado = ?, motivo_estado = ?, baja_en = ? WHERE id = ?",
            params![
                e,
                m,
                if e == "pausado" { None } else { Some(&hoy) },
                antes.id
            ],
        )?;
        let despues = exigir_paciente(bd, id)?;
        ctx.auditar(
            DatosAuditoria::new("baja", "paciente")
                .con_id(antes.id)
                .con_antes(a_json(&antes))
                .con_despues(a_json(&despues))
                .con_motivo(m),
        )?;
        Ok(despues)
    })?;
    ctx.persistir();
    Ok(dto)
}

// ───────────────────────────── Centros ─────────────────────────────

fn centro_dto(r: &Row<'_>) -> rusqlite::Result<CentroDto> {
    let tipo: Option<String> = r.get("tipo")?;
    Ok(CentroDto {
        id: r.get("id")?,
        nombre: r.get("nombre")?,
        direccion: r.get("direccion")?,
        telefono: r.get("telefono")?,
        contacto: r.get("contacto")?,
        tipo: tipo_centro_desde(tipo.as_deref()).unwrap_or(TipoCentro::Otro),
        activo: col_bool(r, "activo")?,
    })
}

pub fn leer_centro(bd: &Bd, id: i64) -> ResultadoSpd<Option<CentroDto>> {
    una(bd, "SELECT * FROM centro WHERE id = ?", [id], centro_dto)
}

pub fn listar_centros(ctx: &dyn Contexto) -> ResultadoSpd<Vec<CentroDto>> {
    exigir_sesion(ctx)?;
    todas(
        bd(ctx)?,
        "SELECT * FROM centro ORDER BY nombre COLLATE NOCASE, id",
        [],
        centro_dto,
    )
}

fn centro_igual(bd: &Bd, nombre: &str, excluir_id: Option<i64>) -> ResultadoSpd<Option<CentroDto>> {
    let centros = todas(bd, "SELECT * FROM centro", [], centro_dto)?;
    let basicos: Vec<CentroBasico> = centros
        .iter()
        .map(|c| CentroBasico {
            id: c.id,
            nombre: c.nombre.clone(),
        })
        .collect();
    let encontrado = buscar_centro_igual(&basicos, nombre, excluir_id).map(|c| c.id);
    Ok(encontrado.and_then(|id| centros.into_iter().find(|c| c.id == id)))
}

pub fn guardar_centro(ctx: &dyn Contexto, c: &CentroEntrada) -> ResultadoSpd<CentroDto> {
    exigir_sesion(ctx)?;
    let bd = bd(ctx)?;
    let dto = bd.transaccion(|bd| -> ResultadoSpd<CentroDto> {
        let nombre = texto_obligatorio(Some(&c.nombre), "el nombre del centro", 150)?;
        let norm = normalizar_nombre_centro(Some(&nombre));
        if norm.is_empty() {
            return Err(invalido("El nombre del centro no es válido."));
        }
        let direccion = texto(c.direccion.as_deref(), "dirección", 200)?;
        let telefono = texto(c.telefono.as_deref(), "teléfono", 40)?;
        let contacto = texto(c.contacto.as_deref(), "contacto", 150)?;
        if let Some(idf) = c.id {
            let antes = una(bd, "SELECT * FROM centro WHERE id = ?", [idf], |r| {
                Ok((centro_dto(r)?, r.get::<_, String>("nombre_norm")?))
            })?;
            let Some((antes, norm_antes)) = antes else {
                return Err(no_encontrado("Centro no encontrado."));
            };
            let id = antes.id;
            // Sólo se exige nombre único si el nombre cambia (puede haber duplicados antiguos).
            if norm != norm_antes {
                if let Some(otro) = centro_igual(bd, &nombre, Some(id))? {
                    return Err(invalido(format!("Ya existe un centro con ese nombre («{}»).", otro.nombre)));
                }
            }
            let tipo = c.tipo.unwrap_or(antes.tipo);
            let activo = c.activo.unwrap_or(antes.activo);
            bd.run(
                "UPDATE centro SET nombre=?, direccion=?, telefono=?, contacto=?, tipo=?, activo=?, nombre_norm=? WHERE id=?",
                params![nombre, direccion, telefono, contacto, tipo.como_str(), bool_db(activo), norm, id],
            )?;
            let despues = leer_centro(bd, id)?.ok_or_else(|| no_encontrado("Centro no encontrado."))?;
            ctx.auditar(
                DatosAuditoria::new("modificar", "centro")
                    .con_id(id)
                    .con_antes(a_json(&antes))
                    .con_despues(a_json(&despues)),
            )?;
            return Ok(despues);
        }
        if let Some(otro) = centro_igual(bd, &nombre, None)? {
            return Err(invalido(format!("Ya existe un centro con ese nombre («{}»).", otro.nombre)));
        }
        let tipo = c.tipo.unwrap_or(TipoCentro::Otro);
        let id = bd
            .run(
                "INSERT INTO centro(nombre,direccion,telefono,contacto,tipo,activo,nombre_norm) VALUES (?,?,?,?,?,?,?)",
                params![nombre, direccion, telefono, contacto, tipo.como_str(), bool_db(c.activo.unwrap_or(true)), norm],
            )?
            .ultimo_id;
        let despues = leer_centro(bd, id)?.ok_or_else(|| no_encontrado("Centro no encontrado."))?;
        ctx.auditar(DatosAuditoria::new("crear", "centro").con_id(id).con_despues(a_json(&despues)))?;
        Ok(despues)
    })?;
    ctx.persistir();
    Ok(dto)
}

/// Para el alta de paciente: reutiliza el centro que ya existe con ese nombre o lo crea (auditado).
pub fn obtener_o_crear_centro(
    ctx: &dyn Contexto,
    c: &CentroNombreTipo,
) -> ResultadoSpd<CentroObtenido> {
    exigir_sesion(ctx)?;
    let bd = bd(ctx)?;
    let res = bd.transaccion(|bd| -> ResultadoSpd<CentroObtenido> {
        let nombre = texto_obligatorio(Some(&c.nombre), "el nombre del centro", 150)?;
        let norm = normalizar_nombre_centro(Some(&nombre));
        if norm.is_empty() {
            return Err(invalido("El nombre del centro no es válido."));
        }
        // Si existe se reutiliza TAL CUAL: el tipo ya registrado manda.
        if let Some(existente) = centro_igual(bd, &nombre, None)? {
            return Ok(CentroObtenido {
                centro: existente,
                creado: false,
            });
        }
        let id = bd
            .run(
                "INSERT INTO centro(nombre,tipo,activo,nombre_norm) VALUES (?,?,1,?)",
                params![nombre, c.tipo.como_str(), norm],
            )?
            .ultimo_id;
        let centro = leer_centro(bd, id)?.ok_or_else(|| no_encontrado("Centro no encontrado."))?;
        ctx.auditar(
            DatosAuditoria::new("crear", "centro")
                .con_id(id)
                .con_despues(a_json(&centro)),
        )?;
        Ok(CentroObtenido {
            centro,
            creado: true,
        })
    })?;
    if res.creado {
        ctx.persistir();
    }
    Ok(res)
}

/// Resumen de pacientes ACTIVOS por origen: individuales, por tipo de centro y por centro.
pub fn resumen_origen(ctx: &dyn Contexto) -> ResultadoSpd<ResumenOrigen> {
    exigir_sesion(ctx)?;
    let bd = bd(ctx)?;
    let centros: Vec<CentroConTipo> =
        todas(bd, "SELECT * FROM centro WHERE activo = 1", [], centro_dto)?
            .into_iter()
            .map(|c| CentroConTipo {
                id: c.id,
                nombre: c.nombre,
                tipo: c.tipo,
            })
            .collect();
    let filas = todas(
        bd,
        "SELECT p.centro_id, c.nombre AS centro_nombre, c.tipo AS centro_tipo FROM paciente p LEFT JOIN centro c ON c.id = p.centro_id WHERE p.estado = 'activo'",
        [],
        |r| {
            let tipo: Option<String> = r.get(2)?;
            Ok(PacienteOrigen {
                centro_id: r.get(0)?,
                centro_nombre: r.get(1)?,
                centro_tipo: tipo_centro_desde(tipo.as_deref()),
            })
        },
    )?;
    Ok(resumir_origen(&filas, &centros))
}

// ───────────────────────────── Contactos ─────────────────────────────

const TIPOS_CONTACTO: [&str; 8] = [
    "cuidador",
    "representante_legal",
    "familiar",
    "medico_cabecera",
    "especialista",
    "enfermeria",
    "centro",
    "otro",
];

fn contacto_dto(r: &Row<'_>) -> rusqlite::Result<ContactoDto> {
    Ok(ContactoDto {
        id: r.get("id")?,
        paciente_id: r.get("paciente_id")?,
        tipo: r.get("tipo")?,
        nombre: r.get("nombre")?,
        dni_nie: r.get("dni_nie")?,
        parentesco: r.get("parentesco")?,
        telefono: r.get("telefono")?,
        email: r.get("email")?,
        num_colegiado: r.get("num_colegiado")?,
        centro_salud: r.get("centro_salud")?,
        autorizado_recoger: col_bool(r, "autorizado_recoger")?,
        notas: r.get("notas")?,
    })
}

pub fn listar_contactos(ctx: &dyn Contexto, paciente_id: f64) -> ResultadoSpd<Vec<ContactoDto>> {
    exigir_sesion(ctx)?;
    let bd = bd(ctx)?;
    let p = exigir_paciente(bd, paciente_id)?;
    todas(
        bd,
        "SELECT * FROM contacto WHERE paciente_id = ? AND baja_en IS NULL ORDER BY id",
        [p.id],
        contacto_dto,
    )
}

pub fn guardar_contacto(ctx: &dyn Contexto, c: &ContactoEntrada) -> ResultadoSpd<ContactoDto> {
    exigir_sesion(ctx)?;
    let bd = bd(ctx)?;
    let dto = bd.transaccion(|bd| -> ResultadoSpd<ContactoDto> {
        let pac = exigir_paciente(bd, c.paciente_id)?;
        if !TIPOS_CONTACTO.contains(&c.tipo.as_str()) {
            return Err(invalido("Tipo de contacto no válido."));
        }
        let nombre = texto_obligatorio(Some(&c.nombre), "el nombre del contacto", 150)?;
        let email = texto(c.email.as_deref(), "correo electrónico", 200)?;
        if let Some(e) = &email {
            if !email_valido(e) {
                return Err(invalido("El correo electrónico no es válido."));
            }
        }
        let dni = normalizar_dni(c.dni_nie.as_deref())?;
        let parentesco = texto(c.parentesco.as_deref(), "parentesco", 100)?;
        let telefono = texto(c.telefono.as_deref(), "teléfono", 40)?;
        let colegiado = texto(c.num_colegiado.as_deref(), "nº de colegiado", 40)?;
        let centro_salud = texto(c.centro_salud.as_deref(), "centro de salud", 150)?;
        let autorizado = bool_db(c.autorizado_recoger);
        let notas = texto(c.notas.as_deref(), "notas", 2000)?;
        if let Some(idf) = c.id {
            let antes = una(bd, "SELECT * FROM contacto WHERE id = ?", [idf], contacto_dto)?;
            let Some(antes) = antes else {
                return Err(no_encontrado("Contacto no encontrado."));
            };
            if antes.paciente_id as f64 != c.paciente_id {
                return Err(invalido("Ese contacto pertenece a otro paciente."));
            }
            bd.run(
                "UPDATE contacto SET tipo=?, nombre=?, dni_nie=?, parentesco=?, telefono=?, email=?, num_colegiado=?, centro_salud=?, autorizado_recoger=?, notas=? WHERE id=?",
                params![c.tipo, nombre, dni, parentesco, telefono, email, colegiado, centro_salud, autorizado, notas, antes.id],
            )?;
            let despues = una(bd, "SELECT * FROM contacto WHERE id = ?", [antes.id], contacto_dto)?
                .ok_or_else(|| no_encontrado("Contacto no encontrado."))?;
            ctx.auditar(
                DatosAuditoria::new("modificar", "contacto")
                    .con_id(antes.id)
                    .con_antes(a_json(&antes))
                    .con_despues(a_json(&despues)),
            )?;
            return Ok(despues);
        }
        let id = bd
            .run(
                "INSERT INTO contacto(paciente_id,tipo,nombre,dni_nie,parentesco,telefono,email,num_colegiado,centro_salud,autorizado_recoger,notas) VALUES (?,?,?,?,?,?,?,?,?,?,?)",
                params![pac.id, c.tipo, nombre, dni, parentesco, telefono, email, colegiado, centro_salud, autorizado, notas],
            )?
            .ultimo_id;
        let despues = una(bd, "SELECT * FROM contacto WHERE id = ?", [id], contacto_dto)?
            .ok_or_else(|| no_encontrado("Contacto no encontrado."))?;
        ctx.auditar(DatosAuditoria::new("crear", "contacto").con_id(id).con_despues(a_json(&despues)))?;
        Ok(despues)
    })?;
    ctx.persistir();
    Ok(dto)
}

// ───────────────────────────── Datos de salud ─────────────────────────────

const TIPOS_SALUD: [&str; 9] = [
    "alergia",
    "intolerancia",
    "diagnostico",
    "disfagia",
    "insuficiencia_renal",
    "insuficiencia_hepatica",
    "embarazo_lactancia",
    "peso",
    "otro",
];

fn salud_dto(r: &Row<'_>) -> rusqlite::Result<SaludDatoDto> {
    Ok(SaludDatoDto {
        id: r.get("id")?,
        paciente_id: r.get("paciente_id")?,
        tipo: r.get("tipo")?,
        descripcion: r.get("descripcion")?,
        valor: r.get("valor")?,
        fecha: r.get("fecha")?,
        fuente: r.get("fuente")?,
        vigente: col_bool(r, "vigente")?,
        atc_prefijo: r.get("atc_prefijo")?,
        atc_grupo_nombre: r.get("atc_grupo_nombre")?,
        atc_grupo_fuente: r.get("atc_grupo_fuente")?,
    })
}

/// Grupo ATC de una alergia: (prefijo, nombre, fuente). Ausente en la entrada = lo que había. Sólo en alergias; el
/// prefijo tiene que tener la forma de un código ATC (el programa no sabe qué grupos existen: no lo inventa).
fn grupo_atc_salud(
    s: &SaludEntrada,
    antes: Option<&SaludDatoDto>,
) -> ResultadoSpd<(Option<String>, Option<String>, Option<String>)> {
    let elegir = |v: &Option<Option<String>>, previo: Option<String>| match v {
        None => previo,
        Some(x) => x.clone(),
    };
    let prefijo = elegir(&s.atc_prefijo, antes.and_then(|a| a.atc_prefijo.clone()))
        .filter(|p| !trim_js(p).is_empty());
    let Some(prefijo) = prefijo else {
        return Ok((None, None, None));
    };
    if s.tipo != "alergia" {
        return Err(invalido("Sólo una alergia puede llevar un grupo ATC."));
    }
    let Some(p) = normalizar_codigo_atc(&prefijo) else {
        return Err(invalido(format!(
            "«{prefijo}» no es un grupo ATC: escribe el código, por ejemplo J01C (letra, dos cifras y letra)."
        )));
    };
    let nombre = texto(
        elegir(
            &s.atc_grupo_nombre,
            antes.and_then(|a| a.atc_grupo_nombre.clone()),
        )
        .as_deref(),
        "nombre del grupo ATC",
        200,
    )?;
    let fuente = match elegir(
        &s.atc_grupo_fuente,
        antes.and_then(|a| a.atc_grupo_fuente.clone()),
    ) {
        _ if nombre.is_none() => None,
        None => Some("farmaceutico".to_string()),
        Some(f) if f == "farmaceutico" || f == "cima" => Some(f),
        Some(_) => {
            return Err(invalido(
                "La fuente del nombre del grupo tiene que ser el farmacéutico o CIMA.",
            ))
        }
    };
    Ok((Some(p), nombre, fuente))
}

/// Un nombre de grupo que se dice «de CIMA» tiene que ser el que CIMA dio (guardado en algún medicamento): si no, no
/// se puede enseñar con esa fuente.
fn comprobar_nombre_cima(
    bd: &Bd,
    prefijo: &Option<String>,
    nombre: &Option<String>,
    fuente: &Option<String>,
) -> ResultadoSpd<()> {
    if fuente.as_deref() != Some("cima") {
        return Ok(());
    }
    let (Some(p), Some(n)) = (prefijo, nombre) else {
        return Ok(());
    };
    match super::medicamentos::nombre_grupo_cima(bd, p)? {
        Some(g) if &g.nombre == n => Ok(()),
        _ => Err(invalido(
            "Ese nombre de grupo no es el que da CIMA: márcalo como escrito por el farmacéutico.",
        )),
    }
}

pub fn listar_salud(ctx: &dyn Contexto, paciente_id: f64) -> ResultadoSpd<Vec<SaludDatoDto>> {
    exigir_sesion(ctx)?;
    let bd = bd(ctx)?;
    let datos = bd.transaccion(|bd| -> ResultadoSpd<Vec<SaludDatoDto>> {
        let p = exigir_paciente(bd, paciente_id)?;
        // Son datos de salud (art. 9 RGPD): leerlos deja rastro.
        ctx.auditar(DatosAuditoria::new("ver", "salud_dato").con_id(p.id))?;
        todas(
            bd,
            "SELECT * FROM salud_dato WHERE paciente_id = ? ORDER BY vigente DESC, id",
            [p.id],
            salud_dto,
        )
    })?;
    ctx.persistir();
    Ok(datos)
}

/// Número al principio de un valor («70», «70 kg», «62,5»), o `None` si no empieza por un número.
fn numero_inicial(v: &str) -> Option<f64> {
    let t = v.trim_start_matches(es_espacio_js);
    let ent: String = t.chars().take_while(char::is_ascii_digit).collect();
    if ent.is_empty() {
        return None;
    }
    let resto = &t[ent.len()..];
    let mut num = ent.clone();
    if let Some(sep) = resto.chars().next().filter(|c| *c == '.' || *c == ',') {
        let dec: String = resto[sep.len_utf8()..]
            .chars()
            .take_while(char::is_ascii_digit)
            .collect();
        if !dec.is_empty() {
            num.push('.');
            num.push_str(&dec);
        }
    }
    num.parse().ok()
}

/// Peso (kg) y función renal (mL/min) con valores creíbles; un error al teclear («700» kg) pasaría a las decisiones
/// de dosis.
fn valor_salud_plausible(tipo: &str, valor: Option<String>) -> ResultadoSpd<Option<String>> {
    let Some(v) = valor else { return Ok(None) };
    if tipo == "peso" {
        let Some(n) = numero_inicial(&v) else {
            return Err(invalido("El peso tiene que ser un número (kg)."));
        };
        if !(1.0..=400.0).contains(&n) {
            return Err(invalido(format!(
                "El peso ({v}) no es verosímil: debe estar entre 1 y 400 kg."
            )));
        }
    } else if tipo == "insuficiencia_renal" {
        if let Some(n) = numero_inicial(&v) {
            if n > 250.0 {
                return Err(invalido(format!(
                    "El valor de función renal ({v}) no es verosímil (0-250 mL/min)."
                )));
            }
        }
    }
    Ok(Some(v))
}

pub fn guardar_salud(ctx: &dyn Contexto, s: &SaludEntrada) -> ResultadoSpd<SaludDatoDto> {
    let u = exigir_sesion(ctx)?;
    let bd = bd(ctx)?;
    let dto = bd.transaccion(|bd| -> ResultadoSpd<SaludDatoDto> {
        let pac = exigir_paciente(bd, s.paciente_id)?;
        if !TIPOS_SALUD.contains(&s.tipo.as_str()) {
            return Err(invalido("Tipo de dato de salud no válido."));
        }
        let descripcion = texto_obligatorio(Some(&s.descripcion), "la descripción", 500)?;
        let fecha = texto(s.fecha.as_deref(), "fecha", 10)?;
        if let Some(f) = &fecha {
            if !es_fecha_iso(f) {
                return Err(invalido("La fecha no es válida (AAAA-MM-DD)."));
            }
            if f.as_str() > hoy_iso(ctx).as_str() {
                return Err(invalido("La fecha de un dato de salud no puede ser futura: es cuándo se supo o se midió."));
            }
            if f.as_str() < NACIMIENTO_MINIMO {
                return Err(invalido("La fecha del dato de salud no es verosímil (anterior a 1900)."));
            }
        }
        let valor = valor_salud_plausible(&s.tipo, texto(s.valor.as_deref(), "valor", 100)?)?;
        let fuente = texto(s.fuente.as_deref(), "fuente", 200)?;
        let vigente = bool_db(s.vigente);
        if let Some(idf) = s.id {
            let antes = una(bd, "SELECT * FROM salud_dato WHERE id = ?", [idf], salud_dto)?;
            let Some(antes) = antes else {
                return Err(no_encontrado("Dato de salud no encontrado."));
            };
            if antes.paciente_id as f64 != s.paciente_id {
                return Err(invalido("Ese dato pertenece a otro paciente."));
            }
            let (prefijo, grupo, fuente_grupo) = grupo_atc_salud(s, Some(&antes))?;
            if (&prefijo, &grupo, &fuente_grupo)
                != (&antes.atc_prefijo, &antes.atc_grupo_nombre, &antes.atc_grupo_fuente)
            {
                comprobar_nombre_cima(bd, &prefijo, &grupo, &fuente_grupo)?;
            }
            bd.run(
                "UPDATE salud_dato SET tipo=?, descripcion=?, valor=?, fecha=?, fuente=?, vigente=?, atc_prefijo=?, atc_grupo_nombre=?, atc_grupo_fuente=? WHERE id=?",
                params![s.tipo, descripcion, valor, fecha, fuente, vigente, prefijo, grupo, fuente_grupo, antes.id],
            )?;
            let despues = una(bd, "SELECT * FROM salud_dato WHERE id = ?", [antes.id], salud_dto)?
                .ok_or_else(|| no_encontrado("Dato de salud no encontrado."))?;
            ctx.auditar(
                DatosAuditoria::new("modificar", "salud_dato")
                    .con_id(antes.id)
                    .con_antes(a_json(&antes))
                    .con_despues(a_json(&despues)),
            )?;
            return Ok(despues);
        }
        let (prefijo, grupo, fuente_grupo) = grupo_atc_salud(s, None)?;
        comprobar_nombre_cima(bd, &prefijo, &grupo, &fuente_grupo)?;
        let id = bd
            .run(
                "INSERT INTO salud_dato(paciente_id,tipo,descripcion,valor,fecha,fuente,vigente,registrado_por,registrado_en,atc_prefijo,atc_grupo_nombre,atc_grupo_fuente) VALUES (?,?,?,?,?,?,?,?,?,?,?,?)",
                params![pac.id, s.tipo, descripcion, valor, fecha, fuente, vigente, u.id, ahora_iso(ctx), prefijo, grupo, fuente_grupo],
            )?
            .ultimo_id;
        let despues = una(bd, "SELECT * FROM salud_dato WHERE id = ?", [id], salud_dto)?
            .ok_or_else(|| no_encontrado("Dato de salud no encontrado."))?;
        ctx.auditar(DatosAuditoria::new("crear", "salud_dato").con_id(id).con_despues(a_json(&despues)))?;
        Ok(despues)
    })?;
    ctx.persistir();
    Ok(dto)
}
