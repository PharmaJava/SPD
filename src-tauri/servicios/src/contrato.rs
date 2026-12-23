//! Contrato entre la interfaz y el programa: port de los tipos de `src/servicios/api.ts`.
//!
//! Cada tipo produce y acepta EXACTAMENTE el mismo JSON que el TypeScript:
//!
//! | TypeScript              | Rust                                                                    |
//! |-------------------------|-------------------------------------------------------------------------|
//! | `x: T`                  | `T`                                                                     |
//! | `x?: T`                 | `Option<T>` + `default` + `skip_serializing_if` (ausente = se omite)    |
//! | `x: T \| null`          | `Option<T>` (sale `null`)                                               |
//! | `x?: T \| null`         | `Option<T>` + `default`: acepta ausente y `null`; sale `null` (así los construyen los servicios: `?? null`) |
//! | `x?: T \| null` donde ausente ≠ null (parciales: «no tocar» frente a «borrar») | `Option<Option<T>>` con [`doble`] |
//! | `number` de una entrada que se valida | `f64` (el 2,5 llega a la regla y recibe su mensaje)           |
//! | `number` de salida      | `i64` si es un id o un recuento; `f64` si puede tener decimales, escrito como JS ([`numero`]) |
//!
//! Los tipos que `api.ts` importa del dominio se reutilizan de `spd-dominio`. `ResultadoPreparacion` aún no está
//! portado y va como mapa JSON (`// TODO preparacion`).

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

pub use spd_dominio::actualizaciones::VersionPublicada;
pub use spd_dominio::agenda::PlanAgenda;
pub use spd_dominio::alertas_calidad::TrazabilidadAlerta;
pub use spd_dominio::aptitud_spd::Clasificacion;
pub use spd_dominio::cambios_blister::{OmisionPreparacion, OrigenVerificacion};
pub use spd_dominio::consulta_blisteres::{ColumnaOrden, FiltroBlisteres};
pub use spd_dominio::descripcion_fisica::PropuestaDescripcion;
pub use spd_dominio::documento_identidad::TipoDocumento;
pub use spd_dominio::entrada_envase::Aviso;
pub use spd_dominio::etiquetas_hoja::ConfigImpresion;
pub use spd_dominio::lote_residencia::{EstadoBlisterLote, FilaLote, FueraDeEntrega, GrupoLote};
pub use spd_dominio::origen_paciente::{OrigenPaciente, ResumenOrigen, TipoCentro};
pub use spd_dominio::recogida::RelacionRecoge;
pub use spd_dominio::tipo_blister::TipoBlister;

use crate::error::{ResultadoSpd, COD_ERROR_INTERNO};

/// `ResultadoPreparacion` del antiguo `src/dominio/preparacion.ts`. TODO preparacion: sustituir por el tipo de `spd-dominio`
/// cuando esté portado (hoy `dominio/src/preparacion.rs` está vacío). Es un mapa porque `EvaluacionPreparacion` lo
/// extiende (`#[serde(flatten)]`).
pub type ResultadoPreparacion = Map<String, Value>;

// ───────────────────────────── ayudas de serde ─────────────────────────────

/// Números escritos como `JSON.stringify`: un `f64` entero sale sin `.0` (`1`, no `1.0`).
pub mod numero {
    use serde::{Serialize, Serializer};

    /// ¿Se puede escribir como entero sin perder nada? (JS escribe sin decimales hasta 1e21).
    fn entero(x: f64) -> Option<i64> {
        if x.is_finite() && x.fract() == 0.0 && x.abs() < 9_007_199_254_740_992.0 {
            // -0 sale «0», como en JS.
            Some(x as i64)
        } else {
            None
        }
    }

    pub fn serialize<S: Serializer>(x: &f64, s: S) -> Result<S::Ok, S::Error> {
        match entero(*x) {
            Some(n) => n.serialize(s),
            None => x.serialize(s),
        }
    }

    /// Para `Option<f64>`.
    pub mod opcional {
        use serde::Serializer;

        pub fn serialize<S: Serializer>(x: &Option<f64>, s: S) -> Result<S::Ok, S::Error> {
            match x {
                Some(v) => super::serialize(v, s),
                None => s.serialize_none(),
            }
        }
    }

    /// Para `Vec<f64>`.
    pub mod lista {
        use serde::ser::{SerializeSeq, Serializer};

        pub fn serialize<S: Serializer>(x: &[f64], s: S) -> Result<S::Ok, S::Error> {
            struct Num(f64);
            impl serde::Serialize for Num {
                fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
                    super::serialize(&self.0, s)
                }
            }
            let mut seq = s.serialize_seq(Some(x.len()))?;
            for v in x {
                seq.serialize_element(&Num(*v))?;
            }
            seq.end()
        }

        /// Para `Option<Vec<f64>>`.
        pub mod opcional {
            use serde::Serializer;

            pub fn serialize<S: Serializer>(x: &Option<Vec<f64>>, s: S) -> Result<S::Ok, S::Error> {
                match x {
                    Some(v) => super::serialize(v, s),
                    None => s.serialize_none(),
                }
            }
        }
    }
}

/// `x?: T | null` donde ausente y `null` significan cosas distintas (un parcial: «no tocar» frente a «borrar»):
/// `None` = ausente (se omite), `Some(None)` = `null`, `Some(Some(v))` = valor. Usar con
/// `#[serde(default, skip_serializing_if = "Option::is_none", with = "doble")]`.
pub mod doble {
    use serde::{Deserialize, Deserializer, Serialize, Serializer};

    pub fn serialize<T: Serialize, S: Serializer>(
        x: &Option<Option<T>>,
        s: S,
    ) -> Result<S::Ok, S::Error> {
        match x {
            Some(Some(v)) => v.serialize(s),
            _ => s.serialize_none(),
        }
    }

    pub fn deserialize<'de, T: Deserialize<'de>, D: Deserializer<'de>>(
        d: D,
    ) -> Result<Option<Option<T>>, D::Error> {
        // Sólo se llama si la clave está: `null` → Some(None).
        Option::<T>::deserialize(d).map(Some)
    }
}

/// `Option<Option<f64>>` con [`doble`] y los números como JS.
pub mod doble_numero {
    use serde::{Deserialize, Deserializer, Serializer};

    pub fn serialize<S: Serializer>(x: &Option<Option<f64>>, s: S) -> Result<S::Ok, S::Error> {
        match x {
            Some(Some(v)) => super::numero::serialize(v, s),
            _ => s.serialize_none(),
        }
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Option<Option<f64>>, D::Error> {
        Option::<f64>::deserialize(d).map(Some)
    }
}

// ───────────────────────────── Resultado ─────────────────────────────

/// `Resultado<T>` del TS: `{ ok: true, datos }` o `{ ok: false, error, codigo? }` (como `ok` y `fallo` de contexto.ts).
pub fn a_resultado<T: Serialize>(r: ResultadoSpd<T>) -> Value {
    match r {
        Ok(datos) => match serde_json::to_value(&datos) {
            Ok(v) => ok(v),
            Err(e) => fallo(
                &format!("No se pudo preparar la respuesta: {e}"),
                Some(COD_ERROR_INTERNO),
            ),
        },
        Err(e) => fallo(
            &e.mensaje,
            if e.codigo.is_empty() {
                None
            } else {
                Some(&e.codigo)
            },
        ),
    }
}

/// `ok(datos)`.
pub fn ok(datos: Value) -> Value {
    let mut m = Map::new();
    m.insert("ok".into(), Value::Bool(true));
    m.insert("datos".into(), datos);
    Value::Object(m)
}

/// `fallo(error, codigo?)`: el `codigo` se omite si no lo hay (como `...(codigo ? { codigo } : {})`).
pub fn fallo(error: &str, codigo: Option<&str>) -> Value {
    let mut m = Map::new();
    m.insert("ok".into(), Value::Bool(false));
    m.insert("error".into(), Value::String(error.to_string()));
    if let Some(c) = codigo.filter(|c| !c.is_empty()) {
        m.insert("codigo".into(), Value::String(c.to_string()));
    }
    Value::Object(m)
}

// ───────────────────────────── enumeraciones ─────────────────────────────

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RolUsuario {
    Titular,
    Farmaceutico,
    Tecnico,
    Administrativo,
}

impl RolUsuario {
    pub const TODOS: [RolUsuario; 4] = [
        RolUsuario::Titular,
        RolUsuario::Farmaceutico,
        RolUsuario::Tecnico,
        RolUsuario::Administrativo,
    ];

    /// El literal del TS (`'titular'`…), el mismo que guarda la columna `usuario.rol`.
    pub fn como_str(self) -> &'static str {
        match self {
            RolUsuario::Titular => "titular",
            RolUsuario::Farmaceutico => "farmaceutico",
            RolUsuario::Tecnico => "tecnico",
            RolUsuario::Administrativo => "administrativo",
        }
    }

    pub fn desde_str(s: &str) -> Option<RolUsuario> {
        RolUsuario::TODOS.into_iter().find(|r| r.como_str() == s)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EstadoPaciente {
    Activo,
    Pausado,
    Baja,
    Fallecido,
}

/// `EstadoPaciente | 'todos'` (filtro de `listarPacientes`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FiltroEstadoPaciente {
    Activo,
    Pausado,
    Baja,
    Fallecido,
    Todos,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EstadoPreparacion {
    Borrador,
    Preparado,
    Validado,
    Entregado,
    Anulado,
}

/// `EstadoPreparacion | 'todas'` (filtro de `listarPreparaciones`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FiltroEstadoPreparacion {
    Borrador,
    Preparado,
    Validado,
    Entregado,
    Anulado,
    Todas,
}

// ───────────────────────────── Sistema ─────────────────────────────

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UsuarioPublico {
    pub id: i64,
    pub nombre: String,
    pub iniciales: String,
    pub rol: RolUsuario,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ModoAcceso {
    Contrasena,
    Sistema,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EstadoSistema {
    pub inicializado: bool,
    pub desbloqueado: bool,
    pub sesion: Option<UsuarioPublico>,
    pub version: String,
    /// `avisoSeguridad?: string | null`: el sistema sólo lo pone si hay aviso (`...(aviso ? { avisoSeguridad } : {})`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub aviso_seguridad: Option<String>,
    pub ruta_datos: String,
    #[serde(serialize_with = "numero::serialize")]
    pub espera_intento: f64,
    pub modo_acceso: Option<ModoAcceso>,
    pub acceso_sistema_disponible: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub motivo_sistema_no_disponible: Option<String>,
}

/// `EstadoSistema & { aviso: string }` (`desbloquearConCopia`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EstadoSistemaConAviso {
    #[serde(flatten)]
    pub estado: EstadoSistema,
    pub aviso: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DatosFarmacia {
    pub nombre: String,
    pub titular: String,
    #[serde(default)]
    pub nif: Option<String>,
    #[serde(default)]
    pub direccion: Option<String>,
    #[serde(default)]
    pub codigo_postal: Option<String>,
    #[serde(default)]
    pub municipio: Option<String>,
    #[serde(default)]
    pub provincia: Option<String>,
    #[serde(default)]
    pub comunidad_autonoma: Option<String>,
    #[serde(default)]
    pub telefono: Option<String>,
    #[serde(default)]
    pub email: Option<String>,
    #[serde(default)]
    pub numero_autorizacion: Option<String>,
    #[serde(default)]
    pub spd_declaracion_fecha: Option<String>,
    #[serde(default)]
    pub spd_declaracion_ref: Option<String>,
    #[serde(default)]
    pub rgpd_responsable: Option<String>,
    #[serde(default)]
    pub rgpd_contacto: Option<String>,
    #[serde(default)]
    pub rgpd_dpd: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MomentoTomaDto {
    pub id: i64,
    pub nombre: String,
    #[serde(default)]
    pub hora: Option<String>,
    pub orden: i64,
    pub activo: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InicioDia {
    Convencional,
    Cronologico,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SentidoTomas {
    IzquierdaDerecha,
    DerechaIzquierda,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PosicionInicial {
    Izquierda,
    Derecha,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ModoLector {
    Teclado,
    Serie,
}

/// `Ajustes.lector`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AjusteLector {
    pub modo: ModoLector,
    pub separador_gs: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub puerto: Option<String>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        serialize_with = "numero::opcional::serialize"
    )]
    pub baudios: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Ajustes {
    #[serde(serialize_with = "numero::serialize")]
    pub dias_validez_spd: f64,
    pub validez_extendida_permitida: bool,
    pub exigir_consentimientos: bool,
    #[serde(serialize_with = "numero::serialize")]
    pub conservacion_anios_tras_baja: f64,
    #[serde(serialize_with = "numero::serialize")]
    pub bloqueo_minutos: f64,
    pub inicio_dia: InicioDia,
    pub rotar180: bool,
    pub sentido_tomas: SentidoTomas,
    pub posicion_inicial: PosicionInicial,
    pub lector: AjusteLector,
    #[serde(default)]
    pub impresora_etiquetas: Option<String>,
    #[serde(default)]
    pub impresora_documentos: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub impresion_etiquetas: Option<ConfigImpresion>,
    #[serde(default)]
    pub carpeta_copias: Option<String>,
    pub pedir_pin: bool,
    pub pedir_usuario_al_arrancar: bool,
    pub usuario_predeterminado_id: Option<i64>,
    /// Días que tiene que cubrir la lista «qué cajas pedir» (por defecto 14).
    #[serde(default = "dias_pedido_defecto", serialize_with = "numero::serialize")]
    pub dias_pedido: f64,
    /// Al entregar: si recoge el propio paciente, ¿se puede registrar sin su DNI/NIE? Por defecto, no. Sólo el titular, con motivo.
    #[serde(default)]
    pub documento_opcional_si_recoge_paciente: bool,
    /// Al entregar: ¿se admite un documento extranjero (u otro) sin validar? Por defecto, no. Sólo el titular, con motivo.
    #[serde(default)]
    pub admite_documento_extranjero: bool,
    /// Tarjeta de blíster que usa la farmacia (`null` = sin configurar: las plantillas de tarjeta no se pueden usar).
    #[serde(default)]
    pub tipo_blister: Option<TipoBlister>,
    /// Calibración de cada impresora para la tarjeta: `{ "<impresora>": { dxMm, dyMm } }` («» = la predeterminada).
    #[serde(default = "objeto_vacio")]
    pub calibracion_tarjeta: Value,
    /// Plantilla de etiqueta que se ofrece primero al imprimir (`estandar`, `tarjeta_cabecera`…).
    #[serde(default = "plantilla_estandar")]
    pub plantilla_etiqueta: String,
}

fn objeto_vacio() -> Value {
    Value::Object(Map::new())
}

fn plantilla_estandar() -> String {
    spd_dominio::etiqueta_blister::PLANTILLA_ESTANDAR.to_string()
}

fn dias_pedido_defecto() -> f64 {
    spd_dominio::pedido::DIAS_PEDIDO_POR_DEFECTO
}

/// `Partial<Ajustes> & { motivo?: string }` (`guardarAjustes`). Lo que el servicio valida con sus propios mensajes
/// (`lector`, `impresionEtiquetas`) llega como JSON crudo; lo que admite `null` («quitar») distingue ausente de `null`.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AjustesParciales {
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        serialize_with = "numero::opcional::serialize"
    )]
    pub dias_validez_spd: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub validez_extendida_permitida: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exigir_consentimientos: Option<bool>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        serialize_with = "numero::opcional::serialize"
    )]
    pub conservacion_anios_tras_baja: Option<f64>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        serialize_with = "numero::opcional::serialize"
    )]
    pub bloqueo_minutos: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub inicio_dia: Option<InicioDia>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rotar180: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sentido_tomas: Option<SentidoTomas>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub posicion_inicial: Option<PosicionInicial>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lector: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none", with = "doble")]
    pub impresora_etiquetas: Option<Option<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none", with = "doble")]
    pub impresora_documentos: Option<Option<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub impresion_etiquetas: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none", with = "doble")]
    pub carpeta_copias: Option<Option<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pedir_pin: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pedir_usuario_al_arrancar: Option<bool>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "doble_numero"
    )]
    pub usuario_predeterminado_id: Option<Option<f64>>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        serialize_with = "numero::opcional::serialize"
    )]
    pub dias_pedido: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub documento_opcional_si_recoge_paciente: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub admite_documento_extranjero: Option<bool>,
    /// `null` quita el tipo de blíster.
    #[serde(default, skip_serializing_if = "Option::is_none", with = "doble")]
    pub tipo_blister: Option<Option<Value>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub calibracion_tarjeta: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plantilla_etiqueta: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub motivo: Option<String>,
}

/// `PrimerUso.titular`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TitularPrimerUso {
    pub nombre: String,
    pub iniciales: String,
    pub pin: String,
}

/// `{ nombre: string; hora?: string }` (momentos del primer uso).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MomentoPrimerUso {
    pub nombre: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hora: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PrimerUso {
    pub farmacia: DatosFarmacia,
    pub titular: TitularPrimerUso,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub contrasena: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sin_contrasena: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reconoce_riesgo_sin_contrasena: Option<bool>,
    pub momentos: Vec<MomentoPrimerUso>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ResultadoPrimerUso {
    pub clave_recuperacion: String,
    pub uri_autenticador: String,
}

/// Parámetro de `crearUsuario`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NuevoUsuario {
    pub nombre: String,
    pub iniciales: String,
    pub rol: RolUsuario,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub num_colegiado: Option<String>,
    pub pin: String,
}

/// `UsuarioPublico & { avisos?: string[] }` (resultado de `crearUsuario`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UsuarioCreado {
    #[serde(flatten)]
    pub usuario: UsuarioPublico,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub avisos: Option<Vec<String>>,
}

/// Fila de la gestión de usuarios (`listarUsuariosGestion`): también los desactivados.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UsuarioGestion {
    #[serde(flatten)]
    pub usuario: UsuarioPublico,
    #[serde(default)]
    pub num_colegiado: Option<String>,
    pub activo: bool,
    /// Cuándo se desactivó.
    #[serde(default)]
    pub baja_en: Option<String>,
    /// El programa se abre solo con este usuario, sin pedir nada.
    pub entra_solo: bool,
}

/// `UsuarioGestion & { avisos?: string[] }`: resultado de desactivar, reactivar, cambiar la función o el PIN.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UsuarioGestionado {
    #[serde(flatten)]
    pub usuario: UsuarioGestion,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub avisos: Option<Vec<String>>,
}

/// Elemento de `guardarMomentos`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MomentoEntrada {
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        serialize_with = "numero::opcional::serialize"
    )]
    pub id: Option<f64>,
    pub nombre: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hora: Option<String>,
    #[serde(serialize_with = "numero::serialize")]
    pub orden: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub activo: Option<bool>,
}

/// Filtro de `listarAuditoria`.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FiltroAuditoria {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub entidad: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub entidad_id: Option<String>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        serialize_with = "numero::opcional::serialize"
    )]
    pub limite: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EntradaAuditoriaDto {
    pub id: i64,
    pub momento: String,
    pub usuario: Option<String>,
    pub accion: String,
    pub entidad: String,
    pub entidad_id: Option<String>,
    pub motivo: Option<String>,
    pub resumen: String,
}

/// Resultado de `verificarAuditoria`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VerificacionAuditoria {
    pub ok: bool,
    pub entradas: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub primer_error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EstadoCopias {
    pub ultima: Option<String>,
    pub atrasada: bool,
    pub carpeta: Option<String>,
    pub total: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OrigenCopia {
    Automatica,
    Manual,
    AntesActualizar,
    AntesRestaurar,
    AntesCambioAcceso,
    Desconocido,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CopiaDto {
    pub nombre: String,
    pub fecha: String,
    pub tamano: i64,
    pub origen: OrigenCopia,
    pub motivo: Option<String>,
    pub version_app: Option<String>,
    pub esquema: Option<i64>,
    pub restaurable: bool,
    pub aviso_restauracion: Option<String>,
}

/// `{ ruta: string }` (`crearCopia`, `exportarPdf`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RutaDto {
    pub ruta: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ResultadoRestauracion {
    pub copia_previa: String,
    pub entradas_auditoria_perdidas: i64,
    pub aviso: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PreferenciasActualizaciones {
    pub comprobar_al_arrancar: bool,
    pub version_ignorada: Option<String>,
    pub ultima_comprobacion: Option<String>,
    pub version_actual: String,
}

/// Parámetro de `guardarPreferenciasActualizaciones` (`versionIgnorada: null` = dejar de ignorar; ausente = no tocar).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PreferenciasActualizacionesParciales {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub comprobar_al_arrancar: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none", with = "doble")]
    pub version_ignorada: Option<Option<String>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EstadoBusquedaActualizacion {
    AlDia,
    SinInstalador,
    Ignorada,
    Pospuesta,
    Cancelada,
    Instalando,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ResultadoBusquedaActualizacion {
    pub estado: EstadoBusquedaActualizacion,
    pub version_nueva: Option<String>,
    pub mensaje: String,
}

// ───────────────────────────── Clínica ─────────────────────────────

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Sexo {
    M,
    H,
    X,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PacienteDto {
    pub id: i64,
    pub id_publico: String,
    pub nombre: String,
    pub apellido1: String,
    #[serde(default)]
    pub apellido2: Option<String>,
    #[serde(default)]
    pub fecha_nacimiento: Option<String>,
    #[serde(default)]
    pub sexo: Option<Sexo>,
    #[serde(default)]
    pub dni_nie: Option<String>,
    #[serde(default)]
    pub cip_autonomico: Option<String>,
    #[serde(default)]
    pub cip_sns: Option<String>,
    #[serde(default)]
    pub nass: Option<String>,
    #[serde(default)]
    pub tsi_ccaa: Option<String>,
    #[serde(default)]
    pub aseguradora: Option<String>,
    #[serde(default)]
    pub direccion: Option<String>,
    #[serde(default)]
    pub codigo_postal: Option<String>,
    #[serde(default)]
    pub municipio: Option<String>,
    #[serde(default)]
    pub telefono: Option<String>,
    #[serde(default)]
    pub telefono2: Option<String>,
    #[serde(default)]
    pub email: Option<String>,
    #[serde(default)]
    pub centro_id: Option<i64>,
    /// Planta del centro (para agrupar a los residentes). Sólo con centro.
    #[serde(default)]
    pub planta: Option<String>,
    #[serde(default)]
    pub habitacion: Option<String>,
    pub necesita_braille: bool,
    pub letra_grande: bool,
    pub estado: EstadoPaciente,
    #[serde(default)]
    pub motivo_estado: Option<String>,
    pub alta_en: String,
    #[serde(default)]
    pub baja_en: Option<String>,
    #[serde(default)]
    pub proxima_revision: Option<String>,
    #[serde(default)]
    pub notas: Option<String>,
    /// Sólo en `obtenerPaciente` y si no está activo: desde qué día (AAAA-MM-DD) está pausado, de baja…
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub estado_desde: Option<String>,
    /// Sólo al guardar: avisos que no bloquean (posible duplicado).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub avisos: Option<Vec<String>>,
}

/// `Omit<PacienteDto, 'id' | 'idPublico' | 'altaEn' | 'bajaEn' | 'estado' | 'motivoEstado'> & { id?: number }`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NuevoPaciente {
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        serialize_with = "numero::opcional::serialize"
    )]
    pub id: Option<f64>,
    pub nombre: String,
    pub apellido1: String,
    #[serde(default)]
    pub apellido2: Option<String>,
    #[serde(default)]
    pub fecha_nacimiento: Option<String>,
    #[serde(default)]
    pub sexo: Option<Sexo>,
    #[serde(default)]
    pub dni_nie: Option<String>,
    #[serde(default)]
    pub cip_autonomico: Option<String>,
    #[serde(default)]
    pub cip_sns: Option<String>,
    #[serde(default)]
    pub nass: Option<String>,
    #[serde(default)]
    pub tsi_ccaa: Option<String>,
    #[serde(default)]
    pub aseguradora: Option<String>,
    #[serde(default)]
    pub direccion: Option<String>,
    #[serde(default)]
    pub codigo_postal: Option<String>,
    #[serde(default)]
    pub municipio: Option<String>,
    #[serde(default)]
    pub telefono: Option<String>,
    #[serde(default)]
    pub telefono2: Option<String>,
    #[serde(default)]
    pub email: Option<String>,
    #[serde(default, serialize_with = "numero::opcional::serialize")]
    pub centro_id: Option<f64>,
    /// Planta del centro (para agrupar a los residentes). Sólo con centro.
    #[serde(default)]
    pub planta: Option<String>,
    #[serde(default)]
    pub habitacion: Option<String>,
    pub necesita_braille: bool,
    pub letra_grande: bool,
    #[serde(default)]
    pub proxima_revision: Option<String>,
    #[serde(default)]
    pub notas: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub avisos: Option<Vec<String>>,
}

/// `registrarRevision`: revisión del tratamiento hecha hoy, con la fecha de la próxima.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RevisionHecha {
    #[serde(serialize_with = "numero::serialize")]
    pub paciente_id: f64,
    /// AAAA-MM-DD.
    pub proxima: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub nota: Option<String>,
}

/// Fila de la lista de pacientes.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PacienteResumen {
    pub id: i64,
    pub nombre_completo: String,
    pub estado: EstadoPaciente,
    #[serde(default)]
    pub centro: Option<String>,
    /// Planta del centro (para agrupar a los residentes). Sólo con centro.
    #[serde(default)]
    pub planta: Option<String>,
    #[serde(default)]
    pub habitacion: Option<String>,
    pub origen: OrigenPaciente,
    #[serde(default)]
    pub centro_id: Option<i64>,
    #[serde(default)]
    pub centro_tipo: Option<TipoCentro>,
    pub alergias: Vec<String>,
    pub consentimiento_spd: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub consentimiento_gestionado: Option<bool>,
    #[serde(serialize_with = "numero::opcional::serialize")]
    pub cobertura_dias: Option<f64>,
    #[serde(default)]
    pub proxima_preparacion: Option<String>,
    #[serde(default)]
    pub proxima_revision: Option<String>,
}

/// Filtro de `listarPacientes`.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FiltroPacientes {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub texto: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub estado: Option<FiltroEstadoPaciente>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        serialize_with = "numero::opcional::serialize"
    )]
    pub centro_id: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub origen: Option<OrigenPaciente>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub centro_tipo: Option<TipoCentro>,
}

/// `Exclude<EstadoPaciente, 'activo'>` (`darDeBajaPaciente`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EstadoBajaPaciente {
    Pausado,
    Baja,
    Fallecido,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ContactoDto {
    pub id: i64,
    pub paciente_id: i64,
    pub tipo: String,
    pub nombre: String,
    #[serde(default)]
    pub dni_nie: Option<String>,
    #[serde(default)]
    pub parentesco: Option<String>,
    #[serde(default)]
    pub telefono: Option<String>,
    #[serde(default)]
    pub email: Option<String>,
    #[serde(default)]
    pub num_colegiado: Option<String>,
    #[serde(default)]
    pub centro_salud: Option<String>,
    pub autorizado_recoger: bool,
    #[serde(default)]
    pub notas: Option<String>,
}

/// `Omit<ContactoDto, 'id'> & { id?: number }` (`guardarContacto`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ContactoEntrada {
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        serialize_with = "numero::opcional::serialize"
    )]
    pub id: Option<f64>,
    #[serde(serialize_with = "numero::serialize")]
    pub paciente_id: f64,
    pub tipo: String,
    pub nombre: String,
    #[serde(default)]
    pub dni_nie: Option<String>,
    #[serde(default)]
    pub parentesco: Option<String>,
    #[serde(default)]
    pub telefono: Option<String>,
    #[serde(default)]
    pub email: Option<String>,
    #[serde(default)]
    pub num_colegiado: Option<String>,
    #[serde(default)]
    pub centro_salud: Option<String>,
    pub autorizado_recoger: bool,
    #[serde(default)]
    pub notas: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SaludDatoDto {
    pub id: i64,
    pub paciente_id: i64,
    pub tipo: String,
    pub descripcion: String,
    #[serde(default)]
    pub valor: Option<String>,
    #[serde(default)]
    pub fecha: Option<String>,
    #[serde(default)]
    pub fuente: Option<String>,
    pub vigente: bool,
    /// Alergia registrada además contra un grupo ATC (prefijo, p. ej. «J01C»).
    #[serde(default)]
    pub atc_prefijo: Option<String>,
    #[serde(default)]
    pub atc_grupo_nombre: Option<String>,
    /// `farmaceutico` o `cima`.
    #[serde(default)]
    pub atc_grupo_fuente: Option<String>,
}

/// `Omit<SaludDatoDto, 'id'> & { id?: number }` (`guardarSalud`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SaludEntrada {
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        serialize_with = "numero::opcional::serialize"
    )]
    pub id: Option<f64>,
    #[serde(serialize_with = "numero::serialize")]
    pub paciente_id: f64,
    pub tipo: String,
    pub descripcion: String,
    #[serde(default)]
    pub valor: Option<String>,
    #[serde(default)]
    pub fecha: Option<String>,
    #[serde(default)]
    pub fuente: Option<String>,
    pub vigente: bool,
    /// Ausente = no se toca (al editar); `null` = sin grupo.
    #[serde(default, skip_serializing_if = "Option::is_none", with = "doble")]
    pub atc_prefijo: Option<Option<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none", with = "doble")]
    pub atc_grupo_nombre: Option<Option<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none", with = "doble")]
    pub atc_grupo_fuente: Option<Option<String>>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CentroDto {
    pub id: i64,
    pub nombre: String,
    #[serde(default)]
    pub direccion: Option<String>,
    #[serde(default)]
    pub telefono: Option<String>,
    #[serde(default)]
    pub contacto: Option<String>,
    pub tipo: TipoCentro,
    pub activo: bool,
}

/// `Omit<CentroDto, 'id' | 'tipo' | 'activo'> & { id?: number; tipo?: TipoCentro; activo?: boolean }` (`guardarCentro`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CentroEntrada {
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        serialize_with = "numero::opcional::serialize"
    )]
    pub id: Option<f64>,
    pub nombre: String,
    #[serde(default)]
    pub direccion: Option<String>,
    #[serde(default)]
    pub telefono: Option<String>,
    #[serde(default)]
    pub contacto: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tipo: Option<TipoCentro>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub activo: Option<bool>,
}

/// Parámetro de `obtenerOCrearCentro`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CentroNombreTipo {
    pub nombre: String,
    pub tipo: TipoCentro,
}

/// Resultado de `obtenerOCrearCentro`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CentroObtenido {
    pub centro: CentroDto,
    pub creado: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DescripcionEstado {
    SinDatos,
    Propuesta,
    Confirmada,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SpdAptitud {
    Apto,
    Precaucion,
    NoApto,
}

/// Lo que el catálogo sabe para rellenar un tratamiento nuevo (editable). La dosis sólo si es un dato propio del
/// catálogo: no se deduce del nombre.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PropuestaTratamiento {
    pub principio_activo: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dosis_texto: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MedicamentoDto {
    pub cn: String,
    pub nombre: String,
    #[serde(default)]
    pub nregistro: Option<String>,
    #[serde(default)]
    pub principios_activos: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub propuesta_tratamiento: Option<PropuestaTratamiento>,
    #[serde(default)]
    pub laboratorio: Option<String>,
    #[serde(default)]
    pub forma_farmaceutica: Option<String>,
    #[serde(default, serialize_with = "numero::opcional::serialize")]
    pub unidades_envase: Option<f64>,
    #[serde(default)]
    pub receta: Option<bool>,
    pub estupefaciente: bool,
    pub psicotropo: bool,
    #[serde(default)]
    pub descripcion_fisica: Option<String>,
    #[serde(default)]
    pub color: Option<String>,
    #[serde(default)]
    pub forma: Option<String>,
    #[serde(default)]
    pub marcas_grabado: Option<String>,
    #[serde(default)]
    pub ranurado: Option<bool>,
    pub descripcion_estado: DescripcionEstado,
    #[serde(default)]
    pub spd_aptitud: Option<SpdAptitud>,
    #[serde(default)]
    pub spd_motivo: Option<String>,
    #[serde(default)]
    pub url_ficha_tecnica: Option<String>,
    #[serde(default)]
    pub url_prospecto: Option<String>,
    pub creado_manual: bool,
    /// Códigos ATC más específicos («J01CA04» o «J01CA04,J01CR02»). Sólo cuentan para las alergias si `atc_estado`
    /// es `confirmada`.
    #[serde(default)]
    pub atc: Option<String>,
    /// Niveles ATC con su nombre tal como vinieron de CIMA (fuente de los nombres de grupo).
    #[serde(default)]
    pub atc_niveles: Option<Vec<NivelAtc>>,
    /// De dónde sale el ATC: `cima` o `manual`.
    #[serde(default)]
    pub atc_origen: Option<String>,
    #[serde(default = "sin_datos")]
    pub atc_estado: DescripcionEstado,
    #[serde(default)]
    pub atc_confirmado_en: Option<String>,
}

fn sin_datos() -> DescripcionEstado {
    DescripcionEstado::SinDatos
}

/// Un nivel de la clasificación ATC de un medicamento, como lo da CIMA (`atcs[]` de `/medicamento`: `codigo`,
/// `nombre`, `nivel`). Forma comprobada con la documentación pública de la API y un cliente publicado, NO con una
/// respuesta real (ver `cima.rs`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NivelAtc {
    pub codigo: String,
    #[serde(default)]
    pub nombre: Option<String>,
    #[serde(default, serialize_with = "numero::opcional::serialize")]
    pub nivel: Option<f64>,
}

/// Parámetro de `guardarAtcMedicamento`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AtcEntrada {
    /// Códigos separados por comas; vacío o `null` = quitar el ATC.
    #[serde(default)]
    pub codigos: Option<String>,
    /// `cima` (propuesta que trajo CIMA) o `manual`.
    pub origen: String,
    /// Niveles con nombre, sólo si el origen es CIMA.
    #[serde(default)]
    pub niveles: Option<Vec<NivelAtc>>,
}

/// Resultado de `necesidadesPedido`: lo que hay que pedir para cubrir los próximos `dias` días. Es una LISTA para el
/// farmacéutico: el programa no pide nada.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PedidoSemanal {
    pub hoy: String,
    #[serde(serialize_with = "numero::serialize")]
    pub dias: f64,
    pub hasta: String,
    pub medicamentos: Vec<LineaPedido>,
    pub revisar_a_mano: Vec<RevisarPedido>,
    pub avisos: Vec<String>,
    /// CSV para el programa de gestión: sólo CN, nombre, unidades y cajas (ningún dato del paciente).
    pub csv: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LineaPedido {
    pub cn: Option<String>,
    pub nombre: String,
    #[serde(serialize_with = "numero::opcional::serialize")]
    pub unidades_envase: Option<f64>,
    #[serde(serialize_with = "numero::serialize")]
    pub unidades_faltan: f64,
    pub cajas_aprox: Option<i64>,
    pub pacientes: Vec<LineaPedidoPaciente>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LineaPedidoPaciente {
    pub paciente_id: i64,
    pub paciente: String,
    pub tratamiento_id: i64,
    pub tratamiento: String,
    pub aparte: bool,
    #[serde(serialize_with = "numero::serialize")]
    pub unidades_necesarias: f64,
    #[serde(serialize_with = "numero::serialize")]
    pub unidades_cubiertas: f64,
    #[serde(serialize_with = "numero::serialize")]
    pub unidades_faltan: f64,
    #[serde(serialize_with = "numero::serialize")]
    pub unidades_caducan_sin_usar: f64,
    pub cobertura_dias: Option<i64>,
    pub cajas_en_uso: usize,
    pub cajas_aprox: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RevisarPedido {
    pub paciente_id: i64,
    pub paciente: String,
    pub tratamiento_id: i64,
    pub tratamiento: String,
    pub motivo: String,
}

/// Resultado de `nombreGrupoAtc`: el nombre de un grupo ATC según lo que CIMA dio para algún medicamento guardado.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NombreGrupoAtc {
    pub codigo: String,
    pub nombre: String,
    /// Siempre `cima`: el programa no tiene nombres propios de grupos.
    pub fuente: String,
    /// Medicamento de cuya ficha de CIMA sale el nombre.
    pub cn: String,
    pub medicamento: String,
}

/// `Partial<MedicamentoDto> & { cn: string; nombre: string }` (`guardarMedicamento`). El servicio distingue ausente
/// (`m[k] === undefined`: no se toca) de `null` (se borra).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MedicamentoParcial {
    pub cn: String,
    pub nombre: String,
    #[serde(default, skip_serializing_if = "Option::is_none", with = "doble")]
    pub nregistro: Option<Option<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none", with = "doble")]
    pub principios_activos: Option<Option<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none", with = "doble")]
    pub laboratorio: Option<Option<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none", with = "doble")]
    pub forma_farmaceutica: Option<Option<String>>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "doble_numero"
    )]
    pub unidades_envase: Option<Option<f64>>,
    #[serde(default, skip_serializing_if = "Option::is_none", with = "doble")]
    pub receta: Option<Option<bool>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub estupefaciente: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub psicotropo: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none", with = "doble")]
    pub descripcion_fisica: Option<Option<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none", with = "doble")]
    pub color: Option<Option<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none", with = "doble")]
    pub forma: Option<Option<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none", with = "doble")]
    pub marcas_grabado: Option<Option<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none", with = "doble")]
    pub ranurado: Option<Option<bool>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub descripcion_estado: Option<DescripcionEstado>,
    #[serde(default, skip_serializing_if = "Option::is_none", with = "doble")]
    pub spd_aptitud: Option<Option<SpdAptitud>>,
    #[serde(default, skip_serializing_if = "Option::is_none", with = "doble")]
    pub spd_motivo: Option<Option<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none", with = "doble")]
    pub url_ficha_tecnica: Option<Option<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none", with = "doble")]
    pub url_prospecto: Option<Option<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub creado_manual: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RespuestaCima {
    pub disponible: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub medicamento: Option<MedicamentoDto>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub descripcion: Option<PropuestaDescripcion>,
    /// `aptitud?: Clasificacion | null`: ausente y `null` son distintos.
    #[serde(default, skip_serializing_if = "Option::is_none", with = "doble")]
    pub aptitud: Option<Option<Clasificacion>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub aviso: Option<String>,
}

/// Resultado de `analizarFichaTecnica`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AnalisisFichaTecnica {
    pub descripcion: PropuestaDescripcion,
    pub aptitud: Option<Clasificacion>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DosisPautaDto {
    #[serde(serialize_with = "numero::serialize")]
    pub momento_id: f64,
    #[serde(serialize_with = "numero::serialize")]
    pub unidades: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PatronPauta {
    Diario,
    DiasSemana,
    CadaNDias,
    Ciclo,
    SiPrecisa,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OrigenPauta {
    Receta,
    InformeMedico,
    ComunicacionMedico,
    Paciente,
    RevisionFarmaceutica,
    Correccion,
}

/// Versión de pauta. Es entrada (`guardarPauta`) y salida: sus números son `f64` (los valida el dominio) y se escriben
/// como JS.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PautaDto {
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        serialize_with = "numero::opcional::serialize"
    )]
    pub id: Option<f64>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        serialize_with = "numero::opcional::serialize"
    )]
    pub version: Option<f64>,
    pub vigente_desde: String,
    #[serde(default)]
    pub vigente_hasta: Option<String>,
    pub patron: PatronPauta,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        serialize_with = "numero::lista::opcional::serialize"
    )]
    pub dias_semana: Option<Vec<f64>>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        serialize_with = "numero::opcional::serialize"
    )]
    pub cada_n_dias: Option<f64>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        serialize_with = "numero::opcional::serialize"
    )]
    pub ciclo_on: Option<f64>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        serialize_with = "numero::opcional::serialize"
    )]
    pub ciclo_off: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fecha_ancla: Option<String>,
    #[serde(default)]
    pub instrucciones: Option<String>,
    pub origen: OrigenPauta,
    #[serde(default)]
    pub origen_detalle: Option<String>,
    pub dosis: Vec<DosisPautaDto>,
}

/// En qué ya no coincide un blíster hecho con el tratamiento de hoy.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DesajusteDto {
    pub tratamiento_id: i64,
    /// Sigue a «Este blíster…»: «contiene la pauta anterior de Enalapril 20 mg del jue 07/01/2027 al dom 10/01/2027».
    pub texto: String,
    /// La frase entera, con el blíster y lo que se puede hacer.
    pub aviso: String,
}

/// Blíster preparado, validado o entregado que ya no coincide con el tratamiento de hoy (docs/04 §4.6).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BlisterAfectadoDto {
    pub preparacion_id: i64,
    pub id_publico: String,
    pub paciente_id: i64,
    /// Nombre completo.
    pub paciente: String,
    pub estado: String,
    pub fecha_inicio: String,
    pub fecha_fin: String,
    pub desajustes: Vec<DesajusteDto>,
    /// «Corrígelo o da instrucciones al paciente.» (depende de si está validado y de si ya ha empezado).
    pub que_hacer: String,
    /// Sirve «Corregir» (validado o entregado y sin empezar).
    pub se_puede_corregir: bool,
}

/// Fin del tratamiento según sus pautas (`TratamientoDto.finPauta`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FinPautaDto {
    /// AAAA-MM-DD.
    pub hasta: String,
    /// Ese día ya ha pasado: el tratamiento sigue abierto, pero no entra en más blísteres.
    pub terminada: bool,
    /// «hasta el 08/01/2027» o «terminó el 08/01/2027».
    pub texto: String,
    /// Las cajas que tiene llegan hasta ese día: no hay que pedir más.
    pub cubierta: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TratamientoDto {
    pub id: i64,
    pub paciente_id: i64,
    pub principio_activo: String,
    #[serde(default)]
    pub dosis_texto: Option<String>,
    #[serde(default)]
    pub cn_preferente: Option<String>,
    #[serde(default)]
    pub indicacion: Option<String>,
    pub emblistable: bool,
    #[serde(default)]
    pub motivo_no_emblistable: Option<String>,
    #[serde(default)]
    pub nota_farmaceutico: Option<String>,
    pub creado_en: String,
    #[serde(default)]
    pub finalizado_en: Option<String>,
    #[serde(default)]
    pub motivo_fin: Option<String>,
    pub pautas: Vec<PautaDto>,
    pub pauta_vigente_texto: String,
    /// Último día con pauta, si el tratamiento lo tiene.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fin_pauta: Option<FinPautaDto>,
    /// «Instrucciones para la toma» de la pauta de hoy.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub instrucciones_vigentes: Option<String>,
    #[serde(serialize_with = "numero::opcional::serialize")]
    pub cobertura_dias: Option<f64>,
    #[serde(default)]
    pub medicamento: Option<MedicamentoDto>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub avisos: Option<Vec<String>>,
    /// Al guardar el tratamiento o su pauta, o al finalizarlo: los blísteres ya hechos que han quedado mal por él.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub blisteres_afectados: Option<Vec<BlisterAfectadoDto>>,
}

/// Parámetro de `guardarTratamiento`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TratamientoEntrada {
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        serialize_with = "numero::opcional::serialize"
    )]
    pub id: Option<f64>,
    #[serde(serialize_with = "numero::serialize")]
    pub paciente_id: f64,
    pub principio_activo: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dosis_texto: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cn_preferente: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub indicacion: Option<String>,
    pub emblistable: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub motivo_no_emblistable: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub nota_farmaceutico: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OrigenLectura {
    Datamatrix,
    Manual,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EstadoEnvase {
    EnUso,
    Agotado,
    Devuelto,
    Retirado,
    Desechado,
}

/// `'devuelto' | 'retirado' | 'desechado'` (`cerrarEnvase`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EstadoCierreEnvase {
    Devuelto,
    Retirado,
    Desechado,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EnvaseDto {
    pub id: i64,
    pub paciente_id: i64,
    #[serde(default)]
    pub tratamiento_id: Option<i64>,
    pub cn: String,
    pub medicamento_nombre: String,
    pub lote: String,
    pub caducidad: String,
    #[serde(default)]
    pub numero_serie: Option<String>,
    pub origen_lectura: OrigenLectura,
    #[serde(serialize_with = "numero::serialize")]
    pub unidades_inicio: f64,
    #[serde(serialize_with = "numero::serialize")]
    pub unidades_restantes: f64,
    pub estado: EstadoEnvase,
    pub recibido_en: String,
    pub caduca_pronto: bool,
    pub caducada: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EntradaEnvaseParams {
    #[serde(serialize_with = "numero::serialize")]
    pub paciente_id: f64,
    #[serde(default, serialize_with = "numero::opcional::serialize")]
    pub tratamiento_id: Option<f64>,
    pub cn: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lote: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub caducidad: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub numero_serie: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lectura_datamatrix: Option<String>,
    /// `unidades: number` en el contrato, pero el servicio TS admite que falte (toma las del envase de CIMA):
    /// por eso es opcional aquí y lo decide el servicio.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        serialize_with = "numero::opcional::serialize"
    )]
    pub unidades: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub confirmar_duplicado: Option<bool>,
}

/// `ResultadoEntradaEnvase.normalizado`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EnvaseNormalizado {
    pub cn: String,
    pub lote: String,
    pub caducidad: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub numero_serie: Option<String>,
    pub origen_lectura: OrigenLectura,
    #[serde(serialize_with = "numero::serialize")]
    pub unidades: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ResultadoEntradaEnvase {
    pub ok: bool,
    pub bloqueos: Vec<Aviso>,
    pub atencion: Vec<Aviso>,
    pub info: Vec<Aviso>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub normalizado: Option<EnvaseNormalizado>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub medicamento_nombre: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub envase_id: Option<i64>,
}

/// Parámetro de `importarAlertaCalidad`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AlertaCalidadEntrada {
    pub referencia: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cn: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lote: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fecha: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub descripcion: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EvaluarPreparacionParams {
    #[serde(serialize_with = "numero::serialize")]
    pub paciente_id: f64,
    pub desde: String,
    #[serde(serialize_with = "numero::serialize")]
    pub dias: f64,
    pub fecha_preparacion: String,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        serialize_with = "numero::opcional::serialize"
    )]
    pub dias_validez: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub justificacion: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub confirmar_alergias: Option<bool>,
    /// Medicamentos que NO van en este blíster, con su motivo.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub omisiones: Option<Vec<OmisionPreparacion>>,
    /// Sustituciones por un medicamento equivalente (sólo farmacéutico o titular).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sustituciones: Option<Vec<SustitucionEntrada>>,
}

/// Una sustitución pedida desde la pantalla. Los datos para comparar los pone el programa desde el catálogo.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SustitucionEntrada {
    pub tratamiento_id: i64,
    pub cn_sustituto: String,
    pub motivo: String,
    /// Quien autoriza confirma la descripción física del sustituto (obligatorio si la apariencia cambia).
    #[serde(default)]
    pub confirmar_descripcion: bool,
}

/// Cómo se comprobó una caja al llenar: con el lector o reutilizando los datos de la última (confirmados).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VerificacionCaja {
    pub envase_id: i64,
    pub origen: OrigenVerificacion,
    /// Confirmación explícita de quien llena (obligatoria con «datos reutilizados»).
    #[serde(default)]
    pub confirmado: bool,
}

pub use spd_dominio::llenado_guardado::AvanceLlenado;

/// `guardarLlenado`: por dónde va el llenado de un blíster.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GuardarLlenadoParams {
    /// El que devolvió el guardado anterior (o el recuperado). Sin él sólo se puede empezar uno nuevo.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        serialize_with = "numero::opcional::serialize"
    )]
    pub llenado_id: Option<f64>,
    /// El borrador, si el blíster ya está guardado…
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        serialize_with = "numero::opcional::serialize"
    )]
    pub preparacion_id: Option<f64>,
    /// …y si no, con qué se evaluó (paciente, periodo, omisiones y sustituciones).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub evaluacion: Option<EvaluarPreparacionParams>,
    /// `huellaReparto` de la evaluación con la que se ha marcado.
    pub huella: String,
    pub avance: AvanceLlenado,
}

/// De qué blíster se pide el llenado a medias: por su id, por el borrador o por paciente y periodo.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PeticionLlenado {
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        serialize_with = "numero::opcional::serialize"
    )]
    pub llenado_id: Option<f64>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        serialize_with = "numero::opcional::serialize"
    )]
    pub preparacion_id: Option<f64>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        serialize_with = "numero::opcional::serialize"
    )]
    pub paciente_id: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub desde: Option<String>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        serialize_with = "numero::opcional::serialize"
    )]
    pub dias: Option<f64>,
}

/// Un blíster a medio llenar (para las listas y para decir quién lo dejó).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LlenadoEnCurso {
    pub id: i64,
    pub paciente_id: i64,
    pub paciente_nombre: String,
    pub desde: String,
    pub hasta: String,
    pub dias: i64,
    /// Su borrador, si ya está guardado (entonces también sale en `listarPreparaciones`).
    #[serde(default)]
    pub preparacion_id: Option<i64>,
    /// Puestos marcados y totales (un puesto = un medicamento en un alvéolo).
    pub hechos: i64,
    pub total: i64,
    pub empezado_por: String,
    pub empezado_en: String,
    pub guardado_por: String,
    pub guardado_en: String,
}

/// `obtenerLlenado`: el llenado a medias y, si se puede retomar, todo lo necesario para seguir.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LlenadoRecuperado {
    pub llenado: LlenadoEnCurso,
    pub recuperable: bool,
    /// Por qué no se puede retomar (vacío si se puede).
    pub motivos: Vec<String>,
    /// Lo marcado: SÓLO si se puede retomar.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub avance: Option<AvanceLlenado>,
    /// Con qué se evaluaba (si el blíster no estaba guardado como borrador).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parametros: Option<EvaluarPreparacionParams>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub evaluacion: Option<EvaluacionPreparacion>,
}

/// Segundo argumento de `marcarPreparada`.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OpcionesMarcarPreparada {
    /// Omisiones nuevas (las ya guardadas en el borrador siguen).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub omisiones: Option<Vec<OmisionPreparacion>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sustituciones: Option<Vec<SustitucionEntrada>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub verificaciones: Option<Vec<VerificacionCaja>>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        serialize_with = "numero::opcional::serialize"
    )]
    pub temperatura: Option<f64>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        serialize_with = "numero::opcional::serialize"
    )]
    pub humedad: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub observaciones: Option<String>,
}

/// `EvaluarPreparacionParams & { temperatura?: number; humedad?: number; observaciones?: string }`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CrearPreparacionParams {
    #[serde(flatten)]
    pub evaluacion: EvaluarPreparacionParams,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        serialize_with = "numero::opcional::serialize"
    )]
    pub temperatura: Option<f64>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        serialize_with = "numero::opcional::serialize"
    )]
    pub humedad: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub observaciones: Option<String>,
}

/// `EvaluacionPreparacion.paciente`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PacienteDeEvaluacion {
    pub id: i64,
    pub nombre_completo: String,
}

/// Elemento de `EvaluacionPreparacion.leyenda`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ElementoLeyenda {
    pub tratamiento_id: i64,
    #[serde(default)]
    pub cn: Option<String>,
    pub nombre: String,
    pub abreviatura: String,
    pub color: String,
    pub letra: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub descripcion: Option<String>,
    /// Motivo, si este medicamento está omitido en el blíster («medicamento saltado (*)»).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub omitido: Option<String>,
    /// «Nombre (CN …)» del medicamento al que sustituye en este blíster.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sustituye_a: Option<String>,
    /// «Instrucciones para la toma» de la pauta que manda en los días de este blíster, tal como las escribió el
    /// farmacéutico (una por tramo, con sus fechas, si cambian). Se imprimen en la hoja del paciente.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub instrucciones: Vec<String>,
    /// Nota del farmacéutico: INTERNA. Se ve al preparar y en la hoja de trabajo; no sale en los papeles del paciente.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub nota: Option<String>,
}

/// Elemento de `alveolos[].contenido`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ContenidoAlveolo {
    pub tratamiento_id: i64,
    #[serde(serialize_with = "numero::serialize")]
    pub unidades: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub envase_id: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lote: Option<String>,
}

/// Elemento de `EvaluacionPreparacion.alveolos`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AlveoloDto {
    pub mapa: i64,
    pub fila: i64,
    pub columna: i64,
    pub fecha: Option<String>,
    pub momento_id: i64,
    pub contenido: Vec<ContenidoAlveolo>,
}

/// `EvaluacionPreparacion extends ResultadoPreparacion`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EvaluacionPreparacion {
    /// TODO preparacion: campos de `ResultadoPreparacion` (mapa JSON hasta que el dominio lo porte).
    #[serde(flatten)]
    pub resultado: ResultadoPreparacion,
    pub paciente: PacienteDeEvaluacion,
    pub leyenda: Vec<ElementoLeyenda>,
    pub alveolos: Vec<AlveoloDto>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PreparacionDto {
    pub id: i64,
    pub id_publico: String,
    pub paciente_id: i64,
    pub paciente_nombre: String,
    pub fecha_inicio: String,
    pub fecha_fin: String,
    pub caducidad_spd: String,
    pub validez_dias: i64,
    pub fuera_de_estandar: bool,
    #[serde(default)]
    pub justificacion_validez: Option<String>,
    pub estado: EstadoPreparacion,
    #[serde(default)]
    pub preparado_por: Option<String>,
    #[serde(default)]
    pub preparado_en: Option<String>,
    #[serde(default)]
    pub validado_por: Option<String>,
    #[serde(default)]
    pub validado_en: Option<String>,
    #[serde(default, serialize_with = "numero::opcional::serialize")]
    pub temperatura: Option<f64>,
    #[serde(default, serialize_with = "numero::opcional::serialize")]
    pub humedad: Option<f64>,
    #[serde(default)]
    pub observaciones: Option<String>,
    #[serde(default)]
    pub anulado_en: Option<String>,
    #[serde(default)]
    pub motivo_anulacion: Option<String>,
    /// Blíster al que corrige (si es una corrección) y su identificador público.
    #[serde(default)]
    pub corrige_a: Option<i64>,
    #[serde(default)]
    pub corrige_a_id_publico: Option<String>,
    /// Blíster que lo corrige (el vigente; si todas sus correcciones se anularon, la última) y su identificador.
    #[serde(default)]
    pub corregido_por: Option<i64>,
    #[serde(default)]
    pub corregido_por_id_publico: Option<String>,
}

/// Opciones de `corregirPreparacion`: el motivo (obligatorio) y, si el blíster ya se entregó, la confirmación de que
/// el blíster físico se ha recogido o retirado.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OpcionesCorreccion {
    #[serde(default)]
    pub motivo: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub confirmar_retirada: Option<bool>,
}

/// Opciones de `validarPreparacion`.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OpcionesValidacion {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub confirmar_alergias: Option<bool>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        serialize_with = "numero::opcional::serialize"
    )]
    pub validador_id: Option<f64>,
    /// El farmacéutico acepta los medicamentos omitidos en este blíster.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub aceptar_omisiones: Option<bool>,
}

/// Parámetro de `registrarEntrega`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EntregaEntrada {
    pub entregado_a: String,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        serialize_with = "numero::opcional::serialize"
    )]
    pub contacto_id: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub observaciones: Option<String>,
    /// Relación de quien recoge con el paciente (obligatoria).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub relacion: Option<RelacionRecoge>,
    /// DNI/NIE (o documento extranjero si `documentoExtranjero`) de quien recoge.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub documento: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub documento_extranjero: Option<bool>,
    /// Firma en pantalla: `data:image/png;base64,…` (opcional). Se guarda en la base cifrada.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub firma_png: Option<String>,
    /// Se entrega a alguien que no es el paciente ni un autorizado, y se confirma (queda anotado).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub confirmar_no_autorizado: Option<bool>,
}

/// Quien recoge en una entrega por lotes (la misma persona para todos los blísteres).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RecogeLote {
    pub nombre: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub documento: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub documento_extranjero: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub relacion: Option<RelacionRecoge>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub firma_png: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub confirmar_no_autorizado: Option<bool>,
}

/// `loteResidencia` y `vistaHojaLote`: un centro y un periodo.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PeticionLote {
    #[serde(serialize_with = "numero::serialize")]
    pub centro_id: f64,
    pub desde: String,
    #[serde(serialize_with = "numero::serialize")]
    pub dias: f64,
    /// Paciente con el que se acaba de trabajar: `siguientePacienteId` es el siguiente después de él.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        serialize_with = "numero::opcional::serialize"
    )]
    pub actual_paciente_id: Option<f64>,
    /// Sólo `vistaHojaLote`: una planta (sin ella, todas, cada una en su hoja).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub planta: Option<String>,
}

/// Cuántos blísteres hay en cada estado.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ResumenLote {
    pub total: i64,
    pub sin_empezar: i64,
    pub bloqueado: i64,
    pub por_llenar: i64,
    pub por_validar: i64,
    pub listo: i64,
    pub entregado: i64,
}

/// Resultado de `loteResidencia`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LoteResidenciaDto {
    pub centro: CentroDto,
    pub desde: String,
    pub hasta: String,
    pub dias: i64,
    pub grupos: Vec<GrupoLote>,
    pub resumen: ResumenLote,
    /// Siguiente paciente con algo que preparar (después de `actualPacienteId`, si se dio).
    pub siguiente_paciente_id: Option<i64>,
}

/// `entregarLoteResidencia`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PeticionEntregaLote {
    #[serde(serialize_with = "numero::serialize")]
    pub centro_id: f64,
    pub desde: String,
    #[serde(serialize_with = "numero::serialize")]
    pub dias: f64,
    /// Las preparaciones que la persona ha visto listas y quiere entregar: sólo entran las que SIGAN listas.
    pub preparacion_ids: Vec<f64>,
    pub recoge: RecogeLote,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub observaciones: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BlisterEntregado {
    pub preparacion_id: i64,
    pub paciente_id: i64,
    pub nombre: String,
    pub entrega_id: i64,
}

/// Resultado de `entregarLoteResidencia`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ResultadoEntregaLote {
    pub albaran_id: i64,
    pub id_publico: String,
    pub entregados: Vec<BlisterEntregado>,
    /// Los que no entran, con el motivo (no estaban listos o algo los frenó al entregar).
    pub no_entregados: Vec<FueraDeEntrega>,
}

/// `comprobarEntrega`: si un blíster validado se puede entregar AHORA y, si no, por qué y qué hacer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ComprobacionEntrega {
    pub entregable: bool,
    /// Vacío si se puede entregar. Si no, TODO lo que lo impide (con código estable).
    pub impedimentos: Vec<spd_dominio::vigencia_blister::ImpedimentoEntrega>,
    /// `corregir`, `anular_y_preparar` o `anular`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub salida: Option<spd_dominio::vigencia_blister::SalidaEntrega>,
    /// La salida, dicha para la pantalla.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub que_hacer: Option<String>,
}

/// Entrega registrada de una preparación (para el historial y el justificante).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EntregaDto {
    pub id: i64,
    pub preparacion_id: i64,
    pub entregado_a: String,
    #[serde(default)]
    pub relacion: Option<RelacionRecoge>,
    /// Sólo los 3 últimos caracteres del documento.
    #[serde(default)]
    pub documento_enmascarado: Option<String>,
    #[serde(default)]
    pub tipo_documento: Option<TipoDocumento>,
    pub no_autorizado: bool,
    pub con_firma: bool,
    pub entregado_por: String,
    pub entregado_en: String,
    #[serde(default)]
    pub albaran_id: Option<i64>,
}

/// Filtro de `listarPreparaciones`.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FiltroPreparaciones {
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        serialize_with = "numero::opcional::serialize"
    )]
    pub paciente_id: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub estado: Option<FiltroEstadoPreparacion>,
}

/// Resultado de `obtenerPreparacion`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PreparacionConEvaluacion {
    pub preparacion: PreparacionDto,
    pub evaluacion: EvaluacionPreparacion,
}

/// `tamano` de `vistaEtiqueta` (mm). El servicio comprueba que sean números finitos.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TamanoMm {
    #[serde(serialize_with = "numero::serialize")]
    pub ancho_mm: f64,
    #[serde(serialize_with = "numero::serialize")]
    pub alto_mm: f64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VistaImprimible {
    pub html: String,
    pub imprimible: bool,
    pub problemas: Vec<String>,
    pub faltan: Vec<String>,
}

/// `vistaEtiquetaTarjeta`: una etiqueta de la tarjeta semanal (cabecera o contenido) de UNA de las tarjetas de la
/// preparación, del tamaño de la zona de la etiqueta (o A4 para la tabla en folio).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VistaTarjeta {
    pub html: String,
    pub imprimible: bool,
    pub problemas: Vec<String>,
    pub faltan: Vec<String>,
    /// Lo que no bloquea pero hay que mirar (apariencia sin confirmar, nombre recortado…).
    pub avisos: Vec<String>,
    /// Cuántas tarjetas lleva la preparación (una por cada 7 días) y cuál es ésta (0, 1…).
    pub tarjetas: usize,
    pub indice: usize,
    /// Tamaño de la página de la etiqueta (mm).
    pub ancho_mm: f64,
    pub alto_mm: f64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlantillaDocumentoDto {
    pub codigo: String,
    pub version: i64,
    pub titulo: String,
    pub obligatorio_para_validar: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EntidadFalta {
    Paciente,
    Firmante,
    Farmacia,
    Autorizado,
    Documento,
    Otro,
}

/// Elemento de `VistaDocumento.faltanDetalle`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FaltaDetalle {
    pub ruta: String,
    pub entidad: EntidadFalta,
    pub campo: String,
    pub etiqueta: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VistaDocumento {
    pub texto: String,
    pub faltan: Vec<String>,
    pub imprimible_definitivo: bool,
    pub hash: String,
    pub avisos: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub faltan_detalle: Option<Vec<FaltaDetalle>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CalidadFirmante {
    Paciente,
    RepresentanteLegal,
    GuardadorDeHecho,
}

/// Firmante de `vistaDocumento` / `registrarDocumentoFirmado`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FirmanteEntrada {
    pub nombre: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dni_nie: Option<String>,
    pub calidad: CalidadFirmante,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        serialize_with = "numero::opcional::serialize"
    )]
    pub contacto_id: Option<f64>,
}

/// Opciones de `registrarDocumentoFirmado`.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OpcionesRegistroDocumento {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sustituir: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub motivo: Option<String>,
}

/// `{ id: number }` (`registrarDocumentoFirmado`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IdDto {
    pub id: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OrigenDocumentoDto {
    Firma,
    GestionadoSinFirma,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DocumentoFirmadoDto {
    pub id: i64,
    pub codigo: String,
    pub version: i64,
    pub firmado_en: String,
    pub firmante: String,
    pub revocado: bool,
    pub origen: OrigenDocumentoDto,
    #[serde(default)]
    pub motivo_gestion: Option<String>,
    #[serde(default)]
    pub registrado_por: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EstadoConsentimientosDto {
    pub completo: bool,
    pub faltan: Vec<String>,
    pub desactualizados: Vec<String>,
    pub revocados: Vec<String>,
    pub gestionados: Vec<String>,
    pub exigido: bool,
    pub firmados: Vec<DocumentoFirmadoDto>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PeticionGestionSinFirma {
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        serialize_with = "numero::lista::opcional::serialize"
    )]
    pub paciente_ids: Option<Vec<f64>>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        serialize_with = "numero::opcional::serialize"
    )]
    pub centro_id: Option<f64>,
    pub codigos: Vec<String>,
    pub motivo: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub simular: Option<bool>,
}

/// Elemento de `ResultadoGestionSinFirma.documentos`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DocumentoGestionado {
    pub codigo: String,
    pub titulo: String,
    pub version: i64,
}

/// Elemento de `ResultadoGestionSinFirma.pacientes`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PacienteGestionado {
    pub id: i64,
    pub nombre: String,
    pub registrados: Vec<String>,
    pub saltados: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ResultadoGestionSinFirma {
    pub simulado: bool,
    pub documentos: Vec<DocumentoGestionado>,
    pub total_pacientes: i64,
    pub total_registrados: i64,
    pub total_saltados: i64,
    pub pacientes: Vec<PacienteGestionado>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GravedadTarea {
    Bloqueo,
    Atencion,
    Info,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TareaHoy {
    pub tipo: String,
    pub gravedad: GravedadTarea,
    pub texto: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub paciente_id: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub accion: Option<String>,
}

/// Una línea de la agenda de «Hoy»: a quién le toca blíster, desde cuándo y qué le falta para poder prepararlo.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FilaAgenda {
    pub paciente_id: i64,
    pub paciente: String,
    pub centro_id: Option<i64>,
    pub centro: Option<String>,
    pub planta: Option<String>,
    pub habitacion: Option<String>,
    #[serde(flatten)]
    pub plan: PlanAgenda,
    /// El último blíster (el que marca `ultimo_fin`) está hecho o a medias, pero aún no lo tiene el paciente.
    pub sin_entregar: bool,
    /// Días que cubren las cajas en custodia (el tratamiento que menos). `None` si no se puede calcular.
    pub cobertura_dias: Option<i64>,
    /// Falta el consentimiento del servicio y la farmacia lo exige: se puede preparar, pero no validar.
    pub falta_consentimiento: bool,
}

/// `PanelHoy.cifras`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CifrasHoy {
    pub pacientes_activos: i64,
    pub preparaciones_pendientes: i64,
    pub cajas_que_caducan: i64,
    pub pacientes_sin_cobertura: i64,
    pub fichas_incompletas: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PanelHoy {
    pub fecha: String,
    pub tareas: Vec<TareaHoy>,
    pub cifras: CifrasHoy,
    pub copias: EstadoCopias,
    /// Pacientes en servicio con algo que emblistar, por orden de urgencia.
    pub agenda: Vec<FilaAgenda>,
}

// ───────────────────────────── Externo ─────────────────────────────

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImpresoraDto {
    pub nombre: String,
    pub predeterminada: bool,
}

/// Opciones de `imprimirHtml`.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OpcionesImpresion {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub impresora: Option<String>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        serialize_with = "numero::opcional::serialize"
    )]
    pub ancho_mm: Option<f64>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        serialize_with = "numero::opcional::serialize"
    )]
    pub alto_mm: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub silenciosa: Option<bool>,
}

/// Opciones de `exportarPdf`.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OpcionesPdf {
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        serialize_with = "numero::opcional::serialize"
    )]
    pub ancho_mm: Option<f64>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        serialize_with = "numero::opcional::serialize"
    )]
    pub alto_mm: Option<f64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Simbologia {
    Qrcode,
    Datamatrix,
}

// ──────────────── Lotes, consulta de blísteres, cola de revisión y albaranes ────────────────

pub use spd_dominio::cambios_blister::Equivalencia;
pub use spd_dominio::trazabilidad_lote::BusquedaLote;

/// `buscarPorLote`.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PeticionBuscarLote {
    #[serde(default)]
    pub lote: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cn: Option<String>,
}

/// Un blíster en el que se usó una caja del lote buscado.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BlisterConLote {
    pub preparacion_id: i64,
    pub id_publico: String,
    pub paciente_id: i64,
    pub paciente_nombre: String,
    #[serde(default)]
    pub centro_nombre: Option<String>,
    pub fecha_inicio: String,
    pub fecha_fin: String,
    pub estado: EstadoPreparacion,
    #[serde(default)]
    pub preparado_en: Option<String>,
    #[serde(default)]
    pub entregado_en: Option<String>,
    pub cn: String,
    pub medicamento: String,
    pub lote: String,
    pub caducidad: String,
    pub unidades: f64,
}

/// Una caja del lote buscado (en custodia o ya cerrada).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CajaConLote {
    pub envase_id: i64,
    pub paciente_id: i64,
    pub paciente_nombre: String,
    pub cn: String,
    pub medicamento: String,
    pub lote: String,
    pub caducidad: String,
    pub estado: String,
    pub unidades_restantes: f64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AlertaCalidadDto {
    pub id: i64,
    pub referencia: String,
    #[serde(default)]
    pub cn: Option<String>,
    #[serde(default)]
    pub lote: Option<String>,
    #[serde(default)]
    pub fecha: Option<String>,
    #[serde(default)]
    pub descripcion: Option<String>,
    /// Nota oficial. Sólo si es de la web de la AEMPS: cualquier otra dirección no se enseña.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
}

/// Paciente al que afecta una alerta, con los teléfonos para avisarle.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PacienteAfectado {
    pub id: i64,
    pub nombre: String,
    #[serde(default)]
    pub centro: Option<String>,
    #[serde(default)]
    pub habitacion: Option<String>,
    #[serde(default)]
    pub telefono: Option<String>,
    #[serde(default)]
    pub centro_telefono: Option<String>,
    /// «Nombre: teléfono» del primer contacto, sólo si ni el paciente ni su centro tienen teléfono.
    #[serde(default)]
    pub contacto: Option<String>,
}

/// Caja afectada por una alerta.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CajaAfectada {
    pub envase_id: i64,
    pub paciente: PacienteAfectado,
    pub medicamento: String,
    pub cn: String,
    pub lote: String,
    pub caducidad: String,
    pub unidades_restantes: f64,
    /// Va aparte del blíster (insulina, jarabes…).
    pub aparte: bool,
}

/// Blíster que lleva alguna caja afectada.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BlisterAfectado {
    pub preparacion_id: i64,
    pub id_publico: String,
    pub paciente: PacienteAfectado,
    pub fecha_inicio: String,
    pub fecha_fin: String,
    pub estado: EstadoPreparacion,
    #[serde(default)]
    pub entregado_en: Option<String>,
    /// Entregado y todavía sin terminar: el paciente lo está tomando.
    pub en_curso: bool,
    /// Medicamentos y lotes afectados que lleva dentro.
    pub contenido: String,
}

/// `previsualizarAlertaCalidad` y `afectadosAlertaCalidad`: a quién afecta una alerta.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AfectadosAlerta {
    /// La alerta ya registrada (al previsualizar: `null` si todavía no lo está).
    #[serde(default)]
    pub id: Option<i64>,
    pub referencia: String,
    #[serde(default)]
    pub cn: Option<String>,
    #[serde(default)]
    pub lote: Option<String>,
    #[serde(default)]
    pub fecha: Option<String>,
    #[serde(default)]
    pub descripcion: Option<String>,
    #[serde(default)]
    pub url: Option<String>,
    pub alcance: spd_dominio::alta_alerta::AlcanceAlerta,
    /// Nombre del medicamento de ese CN, si está en el catálogo.
    #[serde(default)]
    pub medicamento: Option<String>,
    /// En la farmacia: hay que apartarlas.
    pub cajas: Vec<CajaAfectada>,
    /// Devueltas al paciente: las tiene en casa.
    pub cajas_en_casa: Vec<CajaAfectada>,
    pub blisteres_sin_entregar: Vec<BlisterAfectado>,
    /// Primero los que el paciente todavía está tomando.
    pub blisteres_entregados: Vec<BlisterAfectado>,
    pub avisos: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ResultadoBuscarLote {
    pub busqueda: BusquedaLote,
    pub blisteres: Vec<BlisterConLote>,
    /// Cajas en custodia (en uso) del lote: las que hay que apartar.
    pub cajas: Vec<CajaConLote>,
    /// Alertas de calidad importadas que afectan a ese lote.
    pub alertas: Vec<AlertaCalidadDto>,
}

/// Fila de `consultarBlisteres`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FilaBlister {
    pub id: i64,
    pub id_publico: String,
    pub paciente_id: i64,
    pub paciente_nombre: String,
    #[serde(default)]
    pub centro_id: Option<i64>,
    #[serde(default)]
    pub centro_nombre: Option<String>,
    pub estado: EstadoPreparacion,
    pub fecha_inicio: String,
    pub fecha_fin: String,
    #[serde(default)]
    pub preparado_en: Option<String>,
    /// Blíster al que corrige (si es una corrección).
    #[serde(default)]
    pub corrige_a: Option<i64>,
    /// Blíster que lo corrigió (si se anuló para corregirlo).
    #[serde(default)]
    pub corregido_por: Option<i64>,
    #[serde(default)]
    pub corrige_a_id_publico: Option<String>,
    #[serde(default)]
    pub corregido_por_id_publico: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PaginaBlisteres {
    pub filas: Vec<FilaBlister>,
    pub total: i64,
    pub pagina: i64,
    pub paginas: i64,
    pub por_pagina: i64,
}

/// `colaRevision`.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PeticionCola {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub texto: Option<String>,
    /// 0 = pacientes sin centro.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub centro_id: Option<i64>,
}

/// Un blíster preparado que espera la validación.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BlisterEnCola {
    pub preparacion_id: i64,
    pub id_publico: String,
    pub fecha_inicio: String,
    pub fecha_fin: String,
    #[serde(default)]
    pub preparado_por: Option<String>,
    #[serde(default)]
    pub preparado_en: Option<String>,
    /// Tarjetas (blísteres físicos) del periodo.
    pub tarjetas: i64,
    /// Medicamentos distintos que lleva.
    pub medicamentos: i64,
    pub omitidos: i64,
    pub sustituciones: i64,
    /// Cajas cuyos datos se cargaron del blíster anterior en vez de escanearlas.
    pub datos_reutilizados: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TarjetaCola {
    pub paciente_id: i64,
    pub paciente_nombre: String,
    #[serde(default)]
    pub centro_id: Option<i64>,
    #[serde(default)]
    pub centro_nombre: Option<String>,
    #[serde(default)]
    pub habitacion: Option<String>,
    pub blisteres: Vec<BlisterEnCola>,
}

/// `ultimosDatosCaja`.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PeticionUltimosDatos {
    #[serde(default)]
    pub paciente_id: i64,
    #[serde(default)]
    pub cn: String,
    /// Cajas que el reparto de ESTE blíster usa para ese medicamento.
    #[serde(default)]
    pub envases_reparto: Vec<i64>,
}

/// La última caja de ese CN usada para el paciente, y si se puede reutilizar.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UltimosDatosCaja {
    pub envase_id: i64,
    pub cn: String,
    pub lote: String,
    pub caducidad: String,
    #[serde(default)]
    pub numero_serie: Option<String>,
    pub unidades_restantes: f64,
    /// Blíster en el que se usó por última vez.
    pub usada_en: String,
    /// Por qué NO se puede reutilizar; `None` si se puede (con confirmación).
    #[serde(default)]
    pub problema: Option<String>,
}

/// `opcionesSustitucion`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OpcionSustitucion {
    pub cn: String,
    pub nombre: String,
    pub equivalencia: Equivalencia,
    #[serde(default)]
    pub descripcion: Option<String>,
    /// Cajas en custodia de ese CN para el tratamiento.
    pub cajas: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OpcionesSustitucionDto {
    /// CN con el que se compara (`None` si el tratamiento no tiene ninguno: entonces no se puede sustituir).
    #[serde(default)]
    pub cn_referencia: Option<String>,
    #[serde(default)]
    pub nombre_referencia: Option<String>,
    pub opciones: Vec<OpcionSustitucion>,
}

/// Albarán de una entrega por lotes.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AlbaranResumen {
    pub id: i64,
    pub id_publico: String,
    pub centro_id: i64,
    pub centro_nombre: String,
    pub fecha: String,
    #[serde(default)]
    pub recibido_por: Option<String>,
    pub blisteres: i64,
}
