//! Farmacia, ajustes y momentos de toma (`obtenerFarmacia`, `guardarFarmacia`, `obtenerAjustes`, `guardarAjustes`,
//! `listarMomentos`, `guardarMomentos`).

use spd_dominio::pedido::{
    dias_pedido_valido, DIAS_PEDIDO_MAX, DIAS_PEDIDO_MIN, DIAS_PEDIDO_POR_DEFECTO,
};
use std::collections::{HashMap, HashSet};
use std::path::Path;

use rusqlite::{params, OptionalExtension};
use serde_json::{json, Map, Value};
use spd_dominio::etiqueta_blister::{plantillas_elegibles, PLANTILLA_ESTANDAR};
use spd_dominio::etiquetas_hoja::{
    config_impresion_por_defecto, normalizar_config_impresion, validar_config_impresion,
};
use spd_dominio::js::es_espacio_js;
use spd_dominio::tipo_blister::{
    motivo_columnas, motivos_disposicion, normalizar_tipo_blister, validar_calibraciones,
    validar_tipo_blister,
};

use super::{err, largo, texto, Sistema};
use crate::bd::Bd;
use crate::contexto::{json_js, DatosAuditoria};
use crate::contrato::*;
use crate::error::{ErrorSpd, ResultadoSpd};

// ───────────────────────────── farmacia ─────────────────────────────

/// (campo camelCase, columna).
pub const COLUMNAS_FARMACIA: [(&str, &str); 16] = [
    ("nombre", "nombre"),
    ("titular", "titular"),
    ("nif", "nif"),
    ("direccion", "direccion"),
    ("codigoPostal", "codigo_postal"),
    ("municipio", "municipio"),
    ("provincia", "provincia"),
    ("comunidadAutonoma", "comunidad_autonoma"),
    ("telefono", "telefono"),
    ("email", "email"),
    ("numeroAutorizacion", "numero_autorizacion"),
    ("spdDeclaracionFecha", "spd_declaracion_fecha"),
    ("spdDeclaracionRef", "spd_declaracion_ref"),
    ("rgpdResponsable", "rgpd_responsable"),
    ("rgpdContacto", "rgpd_contacto"),
    ("rgpdDpd", "rgpd_dpd"),
];

fn campos(d: &DatosFarmacia) -> [Option<&String>; 16] {
    [
        Some(&d.nombre),
        Some(&d.titular),
        d.nif.as_ref(),
        d.direccion.as_ref(),
        d.codigo_postal.as_ref(),
        d.municipio.as_ref(),
        d.provincia.as_ref(),
        d.comunidad_autonoma.as_ref(),
        d.telefono.as_ref(),
        d.email.as_ref(),
        d.numero_autorizacion.as_ref(),
        d.spd_declaracion_fecha.as_ref(),
        d.spd_declaracion_ref.as_ref(),
        d.rgpd_responsable.as_ref(),
        d.rgpd_contacto.as_ref(),
        d.rgpd_dpd.as_ref(),
    ]
}

fn desde_valores(v: Vec<Option<String>>) -> DatosFarmacia {
    let mut it = v.into_iter();
    let mut s = || it.next().flatten();
    DatosFarmacia {
        nombre: s().unwrap_or_default(),
        titular: s().unwrap_or_default(),
        nif: s(),
        direccion: s(),
        codigo_postal: s(),
        municipio: s(),
        provincia: s(),
        comunidad_autonoma: s(),
        telefono: s(),
        email: s(),
        numero_autorizacion: s(),
        spd_declaracion_fecha: s(),
        spd_declaracion_ref: s(),
        rgpd_responsable: s(),
        rgpd_contacto: s(),
        rgpd_dpd: s(),
    }
}

pub fn leer_farmacia(bd: &Bd) -> ResultadoSpd<Option<DatosFarmacia>> {
    let cols: Vec<&str> = COLUMNAS_FARMACIA.iter().map(|(_, c)| *c).collect();
    Ok(bd
        .query_row(
            &format!("SELECT {} FROM farmacia WHERE id = 1", cols.join(", ")),
            [],
            |f| {
                (0..16)
                    .map(|i| f.get::<_, Option<String>>(i))
                    .collect::<Result<Vec<_>, _>>()
            },
        )
        .optional()?
        .map(desde_valores))
}

/// `/^[^\s@]+@[^\s@]+\.[^\s@]+$/`.
fn email_valido(e: &str) -> bool {
    if e.chars().any(es_espacio_js) {
        return false;
    }
    let Some((local, dominio)) = e.split_once('@') else {
        return false;
    };
    if local.is_empty() || dominio.contains('@') {
        return false;
    }
    // Algún punto con algo antes y algo después.
    dominio
        .char_indices()
        .any(|(i, c)| c == '.' && i > 0 && i + 1 < dominio.len())
}

pub fn normalizar_farmacia(d: &DatosFarmacia) -> ResultadoSpd<DatosFarmacia> {
    let Some(nombre) = texto(Some(&d.nombre)) else {
        return Err(err("Falta el nombre de la farmacia.", "FARMACIA_INVALIDA"));
    };
    let Some(titular) = texto(Some(&d.titular)) else {
        return Err(err("Falta el nombre del titular.", "FARMACIA_INVALIDA"));
    };
    let mut v: Vec<Option<String>> = campos(d)
        .iter()
        .map(|c| texto(c.map(String::as_str)))
        .collect();
    v[0] = Some(nombre);
    v[1] = Some(titular);
    let r = desde_valores(v);
    if let Some(e) = &r.email {
        if !email_valido(e) {
            return Err(err(
                "El correo de la farmacia no parece válido.",
                "FARMACIA_INVALIDA",
            ));
        }
    }
    Ok(r)
}

pub fn escribir_farmacia(bd: &Bd, d: &DatosFarmacia) -> ResultadoSpd<()> {
    let cols: Vec<&str> = COLUMNAS_FARMACIA.iter().map(|(_, c)| *c).collect();
    let valores: Vec<Option<String>> = campos(d).iter().map(|c| c.cloned()).collect();
    let existe = bd
        .query_row("SELECT id FROM farmacia WHERE id = 1", [], |_| Ok(()))
        .optional()?
        .is_some();
    let sql = if existe {
        format!(
            "UPDATE farmacia SET {} WHERE id = 1",
            cols.iter()
                .map(|c| format!("{c} = ?"))
                .collect::<Vec<_>>()
                .join(", ")
        )
    } else {
        format!(
            "INSERT INTO farmacia(id, {}) VALUES (1, {})",
            cols.join(", "),
            vec!["?"; cols.len()].join(", ")
        )
    };
    bd.run(&sql, rusqlite::params_from_iter(valores.iter()))?;
    Ok(())
}

fn farmacia_json(d: &DatosFarmacia) -> Value {
    serde_json::to_value(d).unwrap_or(Value::Null)
}

// ───────────────────────────── momentos ─────────────────────────────

/// `/^([01]\d|2[0-3]):[0-5]\d$/`.
fn hora_valida(h: &str) -> bool {
    let b = h.as_bytes();
    b.len() == 5
        && b[2] == b':'
        && b.iter()
            .enumerate()
            .all(|(i, c)| i == 2 || c.is_ascii_digit())
        && ((b[0] <= b'1') || (b[0] == b'2' && b[1] <= b'3'))
        && b[0] <= b'2'
        && b[3] <= b'5'
}

/// Un momento a validar (`{ nombre, hora?, orden, activo? }`).
pub struct MomentoAValidar<'a> {
    pub nombre: &'a str,
    pub hora: Option<&'a str>,
    pub orden: f64,
    pub activo: Option<bool>,
}

pub fn validar_momentos(m: &[MomentoAValidar]) -> ResultadoSpd<()> {
    let mal = |t: String| err(t, "MOMENTOS_INVALIDOS");
    let mut activos = HashSet::new();
    for x in m {
        if texto(Some(x.nombre)).is_none() {
            return Err(mal("Cada momento de toma necesita un nombre.".into()));
        }
        if let Some(h) = x.hora {
            if !h.is_empty() && !hora_valida(h) {
                return Err(mal(format!("La hora «{h}» no es válida (usa HH:MM).")));
            }
        }
        if !(x.orden.is_finite() && x.orden.fract() == 0.0) {
            return Err(mal(
                "El orden de cada momento debe ser un número entero.".into()
            ));
        }
        if x.activo != Some(false) {
            let t = spd_dominio::js::trim_js(x.nombre);
            if !activos.insert(t.to_lowercase()) {
                return Err(mal(format!("El momento «{t}» está repetido.")));
            }
        }
    }
    if activos.is_empty() {
        return Err(mal("Hace falta al menos un momento de toma activo.".into()));
    }
    Ok(())
}

pub fn leer_momentos(bd: &Bd) -> ResultadoSpd<Vec<MomentoTomaDto>> {
    let mut st =
        bd.prepare("SELECT id, nombre, hora, orden, activo FROM momento_toma ORDER BY orden, id")?;
    let v = st
        .query_map([], |f| {
            Ok(MomentoTomaDto {
                id: f.get(0)?,
                nombre: f.get(1)?,
                hora: f.get(2)?,
                orden: f.get(3)?,
                activo: f.get::<_, i64>(4)? == 1,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(v)
}

// ───────────────────────────── ajustes ─────────────────────────────

/// (campo, clave en `ajuste`).
pub const CLAVES_AJUSTE: [(&str, &str); 23] = [
    ("diasValidezSpd", "dias_validez_spd"),
    ("validezExtendidaPermitida", "validez_extendida_permitida"),
    ("exigirConsentimientos", "exigir_consentimientos"),
    ("conservacionAniosTrasBaja", "conservacion_anios_tras_baja"),
    ("bloqueoMinutos", "bloqueo_minutos"),
    ("inicioDia", "inicio_dia"),
    ("rotar180", "rotar_180"),
    ("sentidoTomas", "sentido_tomas"),
    ("posicionInicial", "posicion_inicial"),
    ("lector", "lector"),
    ("impresoraEtiquetas", "impresora_etiquetas"),
    ("impresoraDocumentos", "impresora_documentos"),
    ("impresionEtiquetas", "impresion_etiquetas"),
    ("carpetaCopias", "carpeta_copias"),
    ("pedirPin", "pedir_pin"),
    ("pedirUsuarioAlArrancar", "pedir_usuario_arranque"),
    ("usuarioPredeterminadoId", "usuario_predeterminado_id"),
    ("diasPedido", "dias_pedido"),
    (
        "documentoOpcionalSiRecogePaciente",
        "entrega_documento_opcional_paciente",
    ),
    (
        "admiteDocumentoExtranjero",
        "entrega_admite_documento_extranjero",
    ),
    ("tipoBlister", "tipo_blister"),
    ("calibracionTarjeta", "calibracion_tarjeta"),
    ("plantillaEtiqueta", "plantilla_etiqueta"),
];

fn lector_por_defecto() -> AjusteLector {
    AjusteLector {
        modo: ModoLector::Teclado,
        separador_gs: String::new(),
        puerto: None,
        baudios: None,
    }
}

/// `Number(s)` de JS para los textos que guarda la tabla (vacío = 0).
fn numero_js(s: &str) -> f64 {
    let t = spd_dominio::js::trim_js(s);
    if t.is_empty() {
        return 0.0;
    }
    if t.chars()
        .any(|c| c.is_ascii_alphabetic() && c != 'e' && c != 'E')
    {
        return f64::NAN;
    }
    t.parse().unwrap_or(f64::NAN)
}

pub fn leer_ajustes(bd: &Bd) -> ResultadoSpd<Ajustes> {
    let mut st = bd.prepare("SELECT clave, valor FROM ajuste")?;
    let mapa: HashMap<String, String> = st
        .query_map([], |f| Ok((f.get(0)?, f.get(1)?)))?
        .collect::<Result<_, _>>()?;
    let entero = |k: &str, def: f64| match mapa.get(k).map(|v| numero_js(v)) {
        Some(n) if n.is_finite() => n,
        _ => def,
    };
    let booleano = |k: &str, def: bool| mapa.get(k).map(|v| v == "1").unwrap_or(def);
    fn de<T: serde::de::DeserializeOwned>(mapa: &HashMap<String, String>, k: &str) -> Option<T> {
        serde_json::from_value(Value::String(mapa.get(k)?.clone())).ok()
    }
    let mut lector = serde_json::to_value(lector_por_defecto()).expect("JSON");
    if let Some(Value::Object(l)) = mapa
        .get("lector")
        .and_then(|t| serde_json::from_str(t).ok())
    {
        for (k, v) in l {
            lector[k] = v;
        }
    }
    let lector = serde_json::from_value(lector).unwrap_or_else(|_| lector_por_defecto());
    let impresion = mapa
        .get("impresion_etiquetas")
        .and_then(|t| serde_json::from_str::<Value>(t).ok())
        .unwrap_or(Value::Null);
    let pred = mapa.get("usuario_predeterminado_id").and_then(|v| {
        let n = numero_js(v);
        (n.is_finite() && n.fract() == 0.0).then_some(n as i64)
    });
    Ok(Ajustes {
        dias_validez_spd: entero("dias_validez_spd", 14.0),
        validez_extendida_permitida: booleano("validez_extendida_permitida", false),
        exigir_consentimientos: booleano("exigir_consentimientos", true),
        conservacion_anios_tras_baja: entero("conservacion_anios_tras_baja", 2.0),
        bloqueo_minutos: entero("bloqueo_minutos", 5.0),
        inicio_dia: de(&mapa, "inicio_dia").unwrap_or(InicioDia::Cronologico),
        rotar180: booleano("rotar_180", false),
        sentido_tomas: de(&mapa, "sentido_tomas").unwrap_or(SentidoTomas::IzquierdaDerecha),
        posicion_inicial: de(&mapa, "posicion_inicial").unwrap_or(PosicionInicial::Izquierda),
        lector,
        impresora_etiquetas: mapa.get("impresora_etiquetas").cloned(),
        impresora_documentos: mapa.get("impresora_documentos").cloned(),
        impresion_etiquetas: Some(normalizar_config_impresion(&impresion)),
        carpeta_copias: mapa.get("carpeta_copias").cloned(),
        pedir_pin: booleano("pedir_pin", true),
        pedir_usuario_al_arrancar: booleano("pedir_usuario_arranque", true),
        usuario_predeterminado_id: pred,
        dias_pedido: match entero("dias_pedido", DIAS_PEDIDO_POR_DEFECTO) {
            d if dias_pedido_valido(d) => d,
            _ => DIAS_PEDIDO_POR_DEFECTO,
        },
        documento_opcional_si_recoge_paciente: booleano(
            "entrega_documento_opcional_paciente",
            false,
        ),
        admite_documento_extranjero: booleano("entrega_admite_documento_extranjero", false),
        // Un tipo o una calibración guardados que no valen no se usan (las plantillas de tarjeta lo dirán).
        tipo_blister: json_de(&mapa, "tipo_blister").and_then(|v| normalizar_tipo_blister(&v)),
        calibracion_tarjeta: json_de(&mapa, "calibracion_tarjeta")
            .filter(|v| v.is_object() && validar_calibraciones(v).is_empty())
            .unwrap_or_else(|| json!({})),
        plantilla_etiqueta: mapa
            .get("plantilla_etiqueta")
            .filter(|p| plantilla_valida(p))
            .cloned()
            .unwrap_or_else(|| PLANTILLA_ESTANDAR.to_string()),
    })
}

fn json_de(mapa: &HashMap<String, String>, k: &str) -> Option<Value> {
    mapa.get(k).and_then(|t| serde_json::from_str(t).ok())
}

fn plantilla_valida(id: &str) -> bool {
    plantillas_elegibles().iter().any(|p| p.id == id)
}

/// Ajustes por defecto (base sin ninguna clave).
pub fn ajustes_por_defecto() -> Ajustes {
    Ajustes {
        dias_validez_spd: 14.0,
        validez_extendida_permitida: false,
        exigir_consentimientos: true,
        conservacion_anios_tras_baja: 2.0,
        bloqueo_minutos: 5.0,
        inicio_dia: InicioDia::Cronologico,
        rotar180: false,
        sentido_tomas: SentidoTomas::IzquierdaDerecha,
        posicion_inicial: PosicionInicial::Izquierda,
        lector: lector_por_defecto(),
        impresora_etiquetas: None,
        impresora_documentos: None,
        impresion_etiquetas: Some(config_impresion_por_defecto()),
        carpeta_copias: None,
        pedir_pin: true,
        pedir_usuario_al_arrancar: true,
        usuario_predeterminado_id: None,
        dias_pedido: DIAS_PEDIDO_POR_DEFECTO,
        documento_opcional_si_recoge_paciente: false,
        admite_documento_extranjero: false,
        tipo_blister: None,
        calibracion_tarjeta: json!({}),
        plantilla_etiqueta: PLANTILLA_ESTANDAR.to_string(),
    }
}

fn invalido(m: impl Into<String>) -> ErrorSpd {
    err(m, "AJUSTE_INVALIDO")
}

fn rango(v: f64, min: f64, max: f64, nombre: &str) -> ResultadoSpd<()> {
    if !(v.is_finite() && v.fract() == 0.0 && v >= min && v <= max) {
        return Err(invalido(format!(
            "{nombre} debe ser un número entero entre {min} y {max}."
        )));
    }
    Ok(())
}

fn rango_valor(v: &Value, min: f64, max: f64, nombre: &str) -> ResultadoSpd<()> {
    rango(v.as_f64().unwrap_or(f64::NAN), min, max, nombre)
}

pub fn validar_ajustes(a: &AjustesParciales) -> ResultadoSpd<()> {
    if let Some(v) = a.dias_validez_spd {
        rango(v, 1.0, 30.0, "La validez del SPD (días)")?;
    }
    if let Some(v) = a.conservacion_anios_tras_baja {
        rango(v, 1.0, 50.0, "La conservación tras la baja (años)")?;
    }
    // 0 = no bloquear solo; hasta 240 min.
    if let Some(v) = a.bloqueo_minutos {
        rango(v, 0.0, 240.0, "El bloqueo por inactividad (minutos)")?;
    }
    if let Some(v) = a.dias_pedido {
        rango(
            v,
            DIAS_PEDIDO_MIN,
            DIAS_PEDIDO_MAX,
            "Los días de la lista de pedido",
        )?;
    }
    if let Some(Some(v)) = a.usuario_predeterminado_id {
        rango(v, 1.0, 2_000_000_000.0, "El usuario predeterminado")?;
    }
    if let Some(l) = &a.lector {
        let modo = l.get("modo").and_then(Value::as_str);
        if !l.is_object() || (modo != Some("teclado") && modo != Some("serie")) {
            return Err(invalido("El modo del lector debe ser «teclado» o «serie»."));
        }
        match l.get("separadorGs") {
            Some(Value::String(s)) if largo(s) <= 4 => {}
            _ => return Err(invalido("El separador del lector no es válido.")),
        }
        match l.get("puerto") {
            None => {}
            Some(Value::String(s)) if largo(s) <= 100 => {}
            _ => return Err(invalido("El puerto del lector no es válido.")),
        }
        if let Some(b) = l.get("baudios") {
            rango_valor(b, 300.0, 921_600.0, "La velocidad del lector")?;
        }
    }
    if let Some(c) = &a.impresion_etiquetas {
        let motivos = validar_config_impresion(c);
        if !motivos.is_empty() {
            return Err(invalido(format!(
                "La impresión de etiquetas no es válida: {}",
                motivos.join(" ")
            )));
        }
    }
    if let Some(Some(t)) = &a.tipo_blister {
        let motivos = validar_tipo_blister(t);
        if !motivos.is_empty() {
            return Err(invalido(format!(
                "El tipo de blíster no es válido: {}",
                motivos.join(" ")
            )));
        }
    }
    if let Some(c) = &a.calibracion_tarjeta {
        let motivos = validar_calibraciones(c);
        if !motivos.is_empty() {
            return Err(invalido(motivos.join(" ")));
        }
    }
    if let Some(p) = &a.plantilla_etiqueta {
        if !plantilla_valida(p) {
            return Err(invalido("La plantilla de etiqueta no existe."));
        }
    }
    for (k, v) in [
        ("impresoraEtiquetas", &a.impresora_etiquetas),
        ("impresoraDocumentos", &a.impresora_documentos),
        ("carpetaCopias", &a.carpeta_copias),
    ] {
        if let Some(Some(s)) = v {
            if largo(s) > 500 {
                return Err(invalido(format!("«{k}» no es válido.")));
            }
        }
    }
    Ok(())
}

/// La carpeta de copias tiene que ser ABSOLUTA, existir, ser una carpeta y admitir escritura.
pub fn exigir_carpeta_copias_util(ruta: &str) -> ResultadoSpd<()> {
    let falla = |m: &str| invalido(format!("La carpeta de copias «{ruta}» no sirve: {m}"));
    let p = Path::new(ruta);
    if !p.is_absolute() {
        return Err(falla(
            "tiene que ser una ruta completa (por ejemplo D:\\Copias SPD), no relativa.",
        ));
    }
    let Ok(m) = std::fs::metadata(p) else {
        return Err(falla("no existe. Créala antes o elige otra."));
    };
    if !m.is_dir() {
        return Err(falla("no es una carpeta."));
    }
    let mut b = [0u8; 6];
    let _ = getrandom::getrandom(&mut b);
    let prueba = p.join(format!(".spd-prueba-{}", hex::encode(b)));
    if std::fs::create_dir(&prueba).is_err() {
        return Err(falla(
            "no se puede escribir en ella (permisos o disco de sólo lectura).",
        ));
    }
    let _ = std::fs::remove_dir_all(&prueba);
    Ok(())
}

/// `guardarClave`: `null`/`''` borra; booleano → 1/0; objeto → JSON; lo demás `String(v)`.
pub(super) fn guardar_clave(bd: &Bd, clave: &str, v: &Value) -> ResultadoSpd<()> {
    let texto = match v {
        Value::Null => None,
        Value::String(s) if s.is_empty() => None,
        Value::String(s) => Some(s.clone()),
        Value::Bool(b) => Some(if *b { "1" } else { "0" }.to_string()),
        otro => Some(json_js(otro)),
    };
    match texto {
        None => bd.run("DELETE FROM ajuste WHERE clave = ?", [clave])?,
        Some(t) => bd.run(
            "INSERT INTO ajuste(clave,valor) VALUES (?,?) ON CONFLICT(clave) DO UPDATE SET valor = excluded.valor",
            params![clave, t],
        )?,
    };
    Ok(())
}

impl Sistema<'_> {
    pub fn leer_ajustes(&self) -> ResultadoSpd<Ajustes> {
        leer_ajustes(self.bd()?)
    }

    pub fn obtener_farmacia(&self) -> ResultadoSpd<DatosFarmacia> {
        leer_farmacia(self.bd()?)?.ok_or_else(|| {
            err(
                "Todavía no se han guardado los datos de la farmacia.",
                "SIN_FARMACIA",
            )
        })
    }

    pub fn guardar_farmacia(&mut self, d: &DatosFarmacia) -> ResultadoSpd<DatosFarmacia> {
        self.bd()?;
        self.exigir_sesion(&[RolUsuario::Titular])?;
        let nueva = normalizar_farmacia(d)?;
        let this = &*self;
        let bd = this.bd()?;
        let r = bd.transaccion(|bd| {
            let antes = leer_farmacia(bd)?;
            escribir_farmacia(bd, &nueva)?;
            let mut a = DatosAuditoria::new(
                if antes.is_some() {
                    "modificar"
                } else {
                    "crear"
                },
                "farmacia",
            )
            .con_id(1)
            .con_despues(farmacia_json(&nueva));
            a = a.con_antes(antes.as_ref().map(farmacia_json).unwrap_or(Value::Null));
            this.auditar(a, this.sesion.as_ref().map(|s| s.id))?;
            leer_farmacia(bd)?.ok_or_else(|| err("No se guardó la farmacia.", "ERROR_INTERNO"))
        })?;
        self.persistir();
        Ok(r)
    }

    /// Logo de la farmacia como data URL (`None` si no hay). Sale en la cabecera de la tarjeta; nunca la marca del
    /// programa.
    pub fn obtener_logo_farmacia(&self) -> ResultadoSpd<Option<String>> {
        crate::preparacion::tarjeta::logo_data_url(self.bd()?)
    }

    /// Sube (data URL PNG o JPEG, tamaño limitado) o quita (`None`) el logo de la farmacia. Sólo el titular; queda
    /// en la auditoría con el tipo, el tamaño y la huella de la imagen de antes y de después.
    pub fn guardar_logo_farmacia(
        &mut self,
        data_url: Option<&str>,
    ) -> ResultadoSpd<Option<String>> {
        self.bd()?;
        self.exigir_sesion(&[RolUsuario::Titular])?;
        let nuevo = match data_url.map(str::trim).filter(|s| !s.is_empty()) {
            None => None,
            Some(d) => Some(bytes_de_logo(d)?),
        };
        let this = &*self;
        let bd = this.bd()?;
        bd.transaccion(|bd| {
            let antes: Option<Option<Vec<u8>>> = bd
                .query_row("SELECT logo FROM farmacia WHERE id = 1", [], |r| r.get(0))
                .optional()?;
            let Some(antes) = antes else {
                return Err(err(
                    "Antes del logo hay que guardar los datos de la farmacia.",
                    "SIN_FARMACIA",
                ));
            };
            bd.run(
                "UPDATE farmacia SET logo = ? WHERE id = 1",
                params![nuevo.as_ref()],
            )?;
            let a = DatosAuditoria::new("modificar", "farmacia")
                .con_id(1)
                .con_motivo("logo de la farmacia")
                .con_antes(resumen_logo(antes.as_deref()))
                .con_despues(resumen_logo(nuevo.as_deref()));
            this.auditar(a, this.sesion.as_ref().map(|s| s.id))
        })?;
        self.persistir();
        self.obtener_logo_farmacia()
    }

    pub fn guardar_ajustes(&mut self, a: &AjustesParciales) -> ResultadoSpd<Ajustes> {
        let bd = self.bd()?;
        let quien = self.exigir_sesion(&[RolUsuario::Titular, RolUsuario::Farmaceutico])?;
        validar_ajustes(a)?;
        let motivo = texto(a.motivo.as_deref());
        let motivo_ok = motivo.as_ref().is_some_and(|m| largo(m) >= 5);
        let antes = leer_ajustes(bd)?;
        let mut despues = antes.clone();
        macro_rules! poner {
            ($campo:ident) => {
                if let Some(v) = a.$campo {
                    despues.$campo = v;
                }
            };
        }
        poner!(dias_validez_spd);
        poner!(validez_extendida_permitida);
        poner!(exigir_consentimientos);
        poner!(conservacion_anios_tras_baja);
        poner!(bloqueo_minutos);
        poner!(inicio_dia);
        poner!(rotar180);
        poner!(sentido_tomas);
        poner!(posicion_inicial);
        poner!(pedir_pin);
        poner!(pedir_usuario_al_arrancar);
        poner!(dias_pedido);
        poner!(documento_opcional_si_recoge_paciente);
        poner!(admite_documento_extranjero);
        if let Some(l) = &a.lector {
            despues.lector = serde_json::from_value(l.clone())
                .map_err(|_| invalido("El modo del lector debe ser «teclado» o «serie»."))?;
        }
        if let Some(c) = &a.impresion_etiquetas {
            despues.impresion_etiquetas = Some(normalizar_config_impresion(c));
        }
        if let Some(t) = &a.tipo_blister {
            despues.tipo_blister = t.as_ref().and_then(normalizar_tipo_blister);
        }
        if let Some(c) = &a.calibracion_tarjeta {
            despues.calibracion_tarjeta = c.clone();
        }
        if let Some(p) = &a.plantilla_etiqueta {
            despues.plantilla_etiqueta = p.clone();
        }
        // REGLA de los días impresos: con una tarjeta que trae Lun … Dom impresos, la fila «Lun» lleva siempre el
        // lunes. Se comprueba con lo que quedaría guardado, cambie el tipo o la disposición.
        if let Some(t) = &despues.tipo_blister {
            let inicio = match despues.inicio_dia {
                InicioDia::Convencional => {
                    spd_dominio::disposicion_blister::InicioDia::Convencional
                }
                InicioDia::Cronologico => spd_dominio::disposicion_blister::InicioDia::Cronologico,
            };
            let motivos = motivos_disposicion(t, inicio, despues.rotar180);
            if !motivos.is_empty() {
                return Err(err(motivos.join(" "), "DISPOSICION_TARJETA"));
            }
            if despues.tipo_blister != antes.tipo_blister {
                let activos = leer_momentos(bd)?.iter().filter(|m| m.activo).count();
                if let Some(m) = motivo_columnas(t, activos) {
                    return Err(err(m, "DISPOSICION_TARJETA"));
                }
            }
        }
        let vacio = |v: &Option<Option<String>>, actual: &Option<String>| match v {
            Some(x) => x.clone().filter(|s| !s.is_empty()),
            None => actual.clone().filter(|s| !s.is_empty()),
        };
        despues.impresora_etiquetas = vacio(&a.impresora_etiquetas, &antes.impresora_etiquetas);
        despues.impresora_documentos = vacio(&a.impresora_documentos, &antes.impresora_documentos);
        despues.carpeta_copias = vacio(&a.carpeta_copias, &antes.carpeta_copias);
        if let Some(u) = a.usuario_predeterminado_id {
            despues.usuario_predeterminado_id = u.map(|x| x as i64);
        }
        let es_titular = quien.rol == RolUsuario::Titular;
        if despues.validez_extendida_permitida != antes.validez_extendida_permitida {
            if !es_titular {
                return Err(err(
                    "Sólo el titular puede cambiar la validez extendida del SPD.",
                    "SIN_PERMISO",
                ));
            }
            if despues.validez_extendida_permitida && !motivo_ok {
                return Err(err(
                    "Activar la validez extendida (hasta 30 días) exige un motivo escrito.",
                    "MOTIVO_OBLIGATORIO",
                ));
            }
        }
        if despues.exigir_consentimientos != antes.exigir_consentimientos {
            if !es_titular {
                return Err(err(
                    "Sólo el titular puede cambiar si se exigen los consentimientos para validar.",
                    "SIN_PERMISO",
                ));
            }
            if !motivo_ok {
                return Err(err("Cambiar si se exigen los consentimientos exige un motivo escrito: queda en el historial.", "MOTIVO_OBLIGATORIO"));
            }
        }
        if despues.pedir_pin != antes.pedir_pin
            || despues.pedir_usuario_al_arrancar != antes.pedir_usuario_al_arrancar
            || despues.usuario_predeterminado_id != antes.usuario_predeterminado_id
        {
            if !es_titular {
                return Err(err(
                    "Sólo el titular puede cambiar si se pide el PIN o elegir usuario al arrancar.",
                    "SIN_PERMISO",
                ));
            }
            if !motivo_ok {
                return Err(err("Cambiar cómo se identifica quien trabaja exige un motivo escrito: queda en el historial.", "MOTIVO_OBLIGATORIO"));
            }
        }
        // Cómo se identifica a quien recoge el SPD: relajarlo es decisión del titular y queda motivado.
        if despues.documento_opcional_si_recoge_paciente
            != antes.documento_opcional_si_recoge_paciente
            || despues.admite_documento_extranjero != antes.admite_documento_extranjero
        {
            if !es_titular {
                return Err(err(
                    "Sólo el titular puede cambiar qué documento se pide a quien recoge el SPD.",
                    "SIN_PERMISO",
                ));
            }
            if !motivo_ok {
                return Err(err("Cambiar qué documento se pide a quien recoge exige un motivo escrito: queda en el historial.", "MOTIVO_OBLIGATORIO"));
            }
        }
        if despues.pedir_pin && !despues.pedir_usuario_al_arrancar {
            return Err(err("Con PIN activado hay que elegir usuario al arrancar: si no, el usuario predeterminado entraría sin PIN.", "AJUSTE_INCOHERENTE"));
        }
        if !despues.pedir_usuario_al_arrancar {
            let valido = match despues.usuario_predeterminado_id {
                None => false,
                Some(id) => super::usuarios::usuario_activo(bd, id)?.is_some(),
            };
            if !valido {
                return Err(invalido("Para no pedir usuario al arrancar elige el usuario con el que se abre el programa (activo)."));
            }
        }
        if let Some(c) = &despues.carpeta_copias {
            if Some(c) != antes.carpeta_copias.as_ref() {
                exigir_carpeta_copias_util(c)?;
            }
        }
        if despues.dias_validez_spd > 14.0 && !despues.validez_extendida_permitida {
            return Err(err("Una validez de más de 14 días exige activar antes la validez extendida (lo hace el titular, con motivo).", "VALIDEZ_NO_PERMITIDA"));
        }
        let va = serde_json::to_value(&antes).expect("JSON");
        let vd = serde_json::to_value(&despues).expect("JSON");
        let this = &*self;
        let (r, cambiado) = bd.transaccion(|bd| {
            let mut ca = Map::new();
            let mut cd = Map::new();
            for (k, col) in CLAVES_AJUSTE {
                let x = va.get(k).cloned().unwrap_or(Value::Null);
                let y = vd.get(k).cloned().unwrap_or(Value::Null);
                if json_js(&x) == json_js(&y) {
                    continue;
                }
                guardar_clave(bd, col, &y)?;
                ca.insert(k.into(), x);
                cd.insert(k.into(), y);
            }
            let cambiado = !ca.is_empty();
            if cambiado {
                bd.run(
                    "UPDATE farmacia SET dias_validez_spd = ?, validez_extendida_permitida = ? WHERE id = 1",
                    params![despues.dias_validez_spd, i64::from(despues.validez_extendida_permitida)],
                )?;
                let mut d = DatosAuditoria::new("modificar", "ajustes")
                    .con_antes(Value::Object(ca))
                    .con_despues(Value::Object(cd));
                d.motivo = motivo.clone();
                this.auditar(d, this.sesion.as_ref().map(|s| s.id))?;
            }
            Ok::<_, ErrorSpd>((leer_ajustes(bd)?, cambiado))
        })?;
        if cambiado {
            self.persistir();
        }
        Ok(r)
    }

    pub fn listar_momentos(&self) -> ResultadoSpd<Vec<MomentoTomaDto>> {
        leer_momentos(self.bd()?)
    }

    pub fn guardar_momentos(&mut self, m: &[MomentoEntrada]) -> ResultadoSpd<Vec<MomentoTomaDto>> {
        self.bd()?;
        self.exigir_sesion(&[RolUsuario::Titular, RolUsuario::Farmaceutico])?;
        let val: Vec<MomentoAValidar> = m
            .iter()
            .map(|x| MomentoAValidar {
                nombre: &x.nombre,
                hora: x.hora.as_deref(),
                orden: x.orden,
                activo: x.activo,
            })
            .collect();
        validar_momentos(&val)?;
        let this = &*self;
        let bd = this.bd()?;
        let r = bd.transaccion(|bd| {
            let antes = leer_momentos(bd)?;
            let conocidos: HashSet<i64> = antes.iter().map(|x| x.id).collect();
            let mut en_lista = HashSet::new();
            for x in m {
                let hora = x.hora.clone().filter(|h| !h.is_empty());
                let nombre = spd_dominio::js::trim_js(&x.nombre).to_string();
                let activo = i64::from(x.activo != Some(false));
                let orden = x.orden as i64;
                match x.id {
                    Some(id) => {
                        let idi = id as i64;
                        if id.fract() != 0.0 || !conocidos.contains(&idi) {
                            return Err(err(
                                format!("El momento {} no existe.", json_js(&json!(id))),
                                "MOMENTOS_INVALIDOS",
                            ));
                        }
                        en_lista.insert(idi);
                        bd.run(
                            "UPDATE momento_toma SET nombre = ?, hora = ?, orden = ?, activo = ? WHERE id = ?",
                            params![nombre, hora, orden, activo, idi],
                        )?;
                    }
                    None => {
                        bd.run(
                            "INSERT INTO momento_toma(nombre,hora,orden,activo) VALUES (?,?,?,?)",
                            params![nombre, hora, orden, activo],
                        )?;
                    }
                }
            }
            for viejo in &antes {
                if en_lista.contains(&viejo.id) {
                    continue;
                }
                // Si alguna pauta o preparación lo usa, la clave foránea impide borrarlo: entonces se desactiva.
                let borrado = bd.transaccion(|bd| {
                    bd.run("DELETE FROM momento_toma WHERE id = ?", [viejo.id])
                });
                if borrado.is_err() {
                    bd.run("UPDATE momento_toma SET activo = 0 WHERE id = ?", [viejo.id])?;
                }
            }
            let despues = leer_momentos(bd)?;
            if !despues.iter().any(|x| x.activo) {
                return Err(err(
                    "Hace falta al menos un momento de toma activo.",
                    "MOMENTOS_INVALIDOS",
                ));
            }
            this.auditar(
                DatosAuditoria::new("modificar", "momentos_toma")
                    .con_antes(serde_json::to_value(&antes).expect("JSON"))
                    .con_despues(serde_json::to_value(&despues).expect("JSON")),
                this.sesion.as_ref().map(|s| s.id),
            )?;
            Ok(despues)
        })?;
        self.persistir();
        Ok(r)
    }
}

/// Bytes de un logo que llega como data URL. Manda la firma del fichero, no lo que diga el data URL.
fn bytes_de_logo(data_url: &str) -> ResultadoSpd<Vec<u8>> {
    use base64::Engine;
    let malo = || {
        err(
            "El logo tiene que ser una imagen PNG o JPEG.",
            "LOGO_INVALIDO",
        )
    };
    let (cabecera, datos) = data_url.split_once(',').ok_or_else(malo)?;
    let declarado = cabecera
        .strip_prefix("data:")
        .and_then(|c| c.strip_suffix(";base64"))
        .ok_or_else(malo)?;
    // Un logo de más del tope ni se decodifica.
    if datos.len() > spd_dominio::etiqueta_blister::LOGO_MAX_BYTES * 4 / 3 + 8 {
        return Err(err(
            format!(
                "El logo es demasiado grande: como mucho {} KB (redúcelo antes de subirlo).",
                spd_dominio::etiqueta_blister::LOGO_MAX_BYTES / 1024
            ),
            "LOGO_INVALIDO",
        ));
    }
    let b = base64::engine::general_purpose::STANDARD
        .decode(datos.trim())
        .map_err(|_| malo())?;
    let real =
        spd_dominio::etiqueta_blister::tipo_imagen_logo(&b).map_err(|m| err(m, "LOGO_INVALIDO"))?;
    let declarado = if declarado == "image/jpg" {
        "image/jpeg"
    } else {
        declarado
    };
    if declarado != real {
        return Err(malo());
    }
    Ok(b)
}

/// Lo que se audita de un logo: tipo, tamaño y huella (no la imagen).
fn resumen_logo(b: Option<&[u8]>) -> Value {
    use sha2::{Digest, Sha256};
    match b {
        None => Value::Null,
        Some(b) => json!({
            "tipo": spd_dominio::etiqueta_blister::tipo_imagen_logo(b).unwrap_or("desconocido"),
            "bytes": b.len(),
            "sha256": hex::encode(Sha256::digest(b)),
        }),
    }
}
