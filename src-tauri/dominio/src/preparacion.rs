//! Port del antiguo `src/dominio/preparacion.ts`.
//!
//! Evaluación de una PREPARACIÓN de SPD (docs/04 §4.3-4.4): ¿se puede validar?
//!
//! Compone los módulos del dominio, de la pauta a la validación:
//!   pautas (versiones) → tomas → disposición del blíster → reparto a cajas (FEFO) → caducidad del SPD →
//!   periodo cabe → rol del que valida → consentimiento del servicio.
//!
//! REGLAS (seguridad del paciente primero, regla 1 de CLAUDE.md):
//!   - `validable` es true SÓLO si no hay ningún bloqueo. Ante la duda, bloquea y lo explica; nunca adivina un
//!     lote, una dosis ni un medicamento.
//!   - NUNCA falla por datos del usuario: cualquier dato malo (fecha, pauta, unidades, momento…) sale como
//!     bloqueo con código estable.
//!   - Las unidades asignadas a cajas tienen que ser EXACTAMENTE las que pide la pauta (en cuartos enteros, sin
//!     error de coma flotante).
//!   - Los tratamientos con `emblistable: false` no entran en el blíster ni en el reparto: se listan en `aparte`.
//!
//! FUNCIÓN PURA: sin disco, red ni reloj (la fecha de preparación y el rol los pone quien llama).
//!
//! Diferencias de tipos con el TS (el comportamiento con datos representables es el mismo):
//!   - Lo que en el TS podía llegar con cualquier forma (`null`, `undefined`, un número donde va una lista) aquí
//!     lo rechaza la deserialización antes de llegar al dominio: ni lanza ni valida. Las ramas del TS para esos
//!     casos (`ENTRADA_INVALIDA`, tratamiento `null`…) no son alcanzables; el código sigue existiendo.
//!   - `momentos: null` se acepta y equivale a una lista vacía, como en el TS (bloquea con MOMENTOS_INVALIDOS).
//!   - `consentimiento` es `serde_json::Value`, porque el TS admite y clasifica cualquier valor (un booleano, el
//!     resultado de `estado_consentimientos` o algo raro, que cuenta como NO vigente).
//!   - Opciones de disposición desconocidas y roles desconocidos se rechazan al deserializar (como en
//!     `disposicion_blister`); `rolValida` ausente es `None` y bloquea.

use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};

use chrono::{Datelike, Duration, NaiveDate};
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;

use crate::alergias_atc::{
    cruzar_alergias_grupo, texto_no_comprobable, texto_posible_alergia_grupo,
    texto_prefijo_no_valido, AlergiaGrupoAtc, MedicamentoAtc, TratamientoAtc,
};
use crate::alergias_medicacion::{cruzar_alergias, texto_posible_alergia, TratamientoParaAlergia};
use crate::alertas_calidad::{envases_afectados, AlertaCalidad};
use crate::caducidad_spd::{
    calcular_caducidad_spd, periodo_cabe, primer_dia_preparacion, puede_validar, EntradaCaducidad,
    LimitadaPor, ResultadoCaducidad, Rol, DIAS_VALIDEZ_ESTANDAR,
};
use crate::calendario_pauta::{
    avisos_pauta, pauta_vigente_en, tomas_del_periodo_versiones, validar_pauta, MAX_DIAS_PERIODO,
};
use crate::cambios_blister::{
    motivo_valido, problemas_sustitucion, OmisionPreparacion, Omitido, SustitucionAplicada,
    SustitucionPreparacion,
};
use crate::consumo_envases::{repartir_tomas, OpcionesReparto};
use crate::disposicion_blister::{
    construir_mapas, ubicar_toma, MapaBlister, OpcionesDisposicionParcial,
};
use crate::documentos_gestion::nombre_documento;
use crate::indicaciones::{
    aviso_aparte_sin_posologia, fecha_es, vigencia_en_periodo, VigenciaPeriodo,
};
use crate::js::{
    cmp_utf16, dias_del_mes, iso_fecha_js, numero_js, partes_fecha_ascii, round_js, texto_js,
    trim_js,
};
use crate::tipos::{Envase, EstadoEnvase, MomentoToma, PatronPauta, Pauta, TomaDia};

// ───────────────────────── entrada ─────────────────────────

/// Un tratamiento (línea de medicación) del paciente en esta preparación.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TratamientoPreparacion {
    pub tratamiento_id: i64,
    /// Nombre que se enseña en bloqueos y avisos.
    pub nombre: String,
    /// Principio activo (sin dosis), para cruzar con las alergias del paciente. Si falta se usa `nombre`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub principio_activo: Option<String>,
    /// false = «aparte» (no emblistable): no entra en el blíster. Por defecto true.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub emblistable: Option<bool>,
    /// TODAS las versiones de la pauta (la vigente cada día la decide el calendario).
    pub versiones: Vec<Pauta>,
    /// Cajas custodiadas de ESTE tratamiento (las de otro tratamiento bloquean).
    pub envases: Vec<Envase>,
    /// Medicamentos (CN) que puede usar este tratamiento, con su ATC confirmado, para las alergias por grupo.
    /// Ausente = ninguno: si el paciente tiene alergias por grupo, el tratamiento no se puede comprobar.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub medicamentos_atc: Option<Vec<MedicamentoAtc>>,
    /// Nota del farmacéutico. Sólo se mira si va aparte y no tiene pauta: entonces es lo único que dice cómo se toma.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub nota: Option<String>,
}

/// Descripción física de un medicamento (por CN) que puede salir en el reparto.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MedicamentoPreparacion {
    pub cn: String,
    pub nombre: String,
    pub descripcion_confirmada: bool,
}

fn nulo_como_vacio<'de, D: Deserializer<'de>, T: Deserialize<'de>>(
    d: D,
) -> Result<Vec<T>, D::Error> {
    Ok(Option::<Vec<T>>::deserialize(d)?.unwrap_or_default())
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EntradaPreparacion {
    /// Primer día de administración.
    pub desde: String,
    /// Días del periodo (1…MAX_DIAS_PERIODO).
    pub dias: f64,
    /// Día en que se desemblista/prepara (no puede ser posterior a `desde`).
    pub fecha_preparacion: String,
    /// Momentos de toma definidos por el farmacéutico (columnas del blíster). `null` = ninguno.
    #[serde(default, deserialize_with = "nulo_como_vacio")]
    pub momentos: Vec<MomentoToma>,
    pub tratamientos: Vec<TratamientoPreparacion>,
    /// Validez pretendida del SPD en días. Por defecto 14.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dias_validez: Option<f64>,
    /// Ajuste del titular: ¿se admite validez de más de 14 días? Por defecto false.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub validez_extendida_permitida: Option<bool>,
    /// Justificación escrita, obligatoria si diasValidez > 14.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub justificacion: Option<String>,
    /// Rol del usuario que valida: sólo farmacéutico/titular. Ausente = no puede validar.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rol_valida: Option<Rol>,
    /// ¿Consentimiento del servicio vigente? `true`, o el resultado de `estado_consentimientos()` (entonces
    /// `completo` debe ser true; con `exigido: false` lo pendiente queda en aviso). Cualquier otra cosa cuenta
    /// como NO vigente.
    #[serde(default)]
    pub consentimiento: Value,
    /// Disposición del blíster (inicio de día, rotación…).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub disposicion: Option<OpcionesDisposicionParcial>,
    /// Alertas de calidad vigentes: las cajas afectadas NO se reparten (y se avisa con la referencia).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub alertas: Option<Vec<AlertaCalidad>>,
    /// Descripción física de cada medicamento (por CN) que puede salir en el reparto (regla 2). Si se informa,
    /// TODO CN usado tiene que figurar con `descripcionConfirmada: true`; si falta o es false, bloquea.
    /// Ausente = no se comprueba (uso sólo en pruebas).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub medicamentos: Option<Vec<MedicamentoPreparacion>>,
    /// Alergias vigentes del paciente (texto libre). Se cruzan SÓLO por nombre del principio activo.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub alergias: Option<Vec<String>>,
    /// Un farmacéutico confirma que ha revisado las posibles alergias detectadas (no quita el aviso).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub alergias_confirmadas: Option<bool>,
    /// Alergias vigentes del paciente registradas contra un grupo ATC (prefijo). Se cruzan con el ATC CONFIRMADO de
    /// los medicamentos de cada tratamiento (`medicamentos_atc`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub alergias_grupo: Option<Vec<AlergiaGrupoAtc>>,
    /// Medicamentos que NO van en este blíster (con su motivo). Ver `cambios_blister`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub omisiones: Option<Vec<OmisionPreparacion>>,
    /// El farmacéutico que valida acepta expresamente los medicamentos omitidos.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub omisiones_aceptadas: Option<bool>,
    /// Sustituciones por un medicamento equivalente en este blíster. Ver `cambios_blister`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sustituciones: Option<Vec<SustitucionPreparacion>>,
}

// ───────────────────────── salida ─────────────────────────

/// Códigos de bloqueo ESTABLES (se pueden guardar, traducir y probar).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum CodigoBloqueo {
    EntradaInvalida,
    PeriodoInvalido,
    FechaPreparacionInvalida,
    PreparacionPosteriorAlInicio,
    MomentosInvalidos,
    DisposicionInvalida,
    TratamientoRepetido,
    PautaInvalida,
    MomentoInexistente,
    TomaSinCelda,
    EnvaseDeOtroTratamiento,
    RepartoError,
    AparteCajaCaducada,
    AparteAlertaCalidad,
    PautaConHuecos,
    UnidadesInsuficientes,
    UnidadesNoCuadran,
    CajaCaducaEnPeriodo,
    NadaQuePreparar,
    SinLotesUsados,
    ValidezExtendidaNoActivada,
    JustificacionFalta,
    CaducidadInvalida,
    PeriodoNoCabe,
    RolNoPuedeValidar,
    ConsentimientoNoVigente,
    ErrorInterno,
    DescripcionFisicaSinConfirmar,
    AlergiaSinConfirmar,
    PeriodoSolapado,
    FechaPreparacionFutura,
    /// Omisión sin motivo o de un medicamento que no va en el blíster.
    OmisionInvalida,
    /// Hay medicamentos omitidos que el farmacéutico aún no ha aceptado (se exige al validar).
    OmisionSinAceptar,
    /// Sustitución no equivalente, sin comprobar, sin permiso, sin motivo o sin confirmar la apariencia.
    SustitucionInvalida,
    /// Un blíster ya preparado que no coincide con la pauta o las cajas de hoy: no se valida, se anula y se rehace.
    PreparacionDesactualizada,
}

impl CodigoBloqueo {
    /// El código como texto (el mismo que sale en el JSON).
    pub fn as_str(self) -> &'static str {
        match self {
            Self::EntradaInvalida => "ENTRADA_INVALIDA",
            Self::PeriodoInvalido => "PERIODO_INVALIDO",
            Self::FechaPreparacionInvalida => "FECHA_PREPARACION_INVALIDA",
            Self::PreparacionPosteriorAlInicio => "PREPARACION_POSTERIOR_AL_INICIO",
            Self::MomentosInvalidos => "MOMENTOS_INVALIDOS",
            Self::DisposicionInvalida => "DISPOSICION_INVALIDA",
            Self::TratamientoRepetido => "TRATAMIENTO_REPETIDO",
            Self::PautaInvalida => "PAUTA_INVALIDA",
            Self::MomentoInexistente => "MOMENTO_INEXISTENTE",
            Self::TomaSinCelda => "TOMA_SIN_CELDA",
            Self::EnvaseDeOtroTratamiento => "ENVASE_DE_OTRO_TRATAMIENTO",
            Self::RepartoError => "REPARTO_ERROR",
            Self::AparteCajaCaducada => "APARTE_CAJA_CADUCADA",
            Self::AparteAlertaCalidad => "APARTE_ALERTA_CALIDAD",
            Self::PautaConHuecos => "PAUTA_CON_HUECOS",
            Self::UnidadesInsuficientes => "UNIDADES_INSUFICIENTES",
            Self::UnidadesNoCuadran => "UNIDADES_NO_CUADRAN",
            Self::CajaCaducaEnPeriodo => "CAJA_CADUCA_EN_PERIODO",
            Self::NadaQuePreparar => "NADA_QUE_PREPARAR",
            Self::SinLotesUsados => "SIN_LOTES_USADOS",
            Self::ValidezExtendidaNoActivada => "VALIDEZ_EXTENDIDA_NO_ACTIVADA",
            Self::JustificacionFalta => "JUSTIFICACION_FALTA",
            Self::CaducidadInvalida => "CADUCIDAD_INVALIDA",
            Self::PeriodoNoCabe => "PERIODO_NO_CABE",
            Self::RolNoPuedeValidar => "ROL_NO_PUEDE_VALIDAR",
            Self::ConsentimientoNoVigente => "CONSENTIMIENTO_NO_VIGENTE",
            Self::ErrorInterno => "ERROR_INTERNO",
            Self::DescripcionFisicaSinConfirmar => "DESCRIPCION_FISICA_SIN_CONFIRMAR",
            Self::AlergiaSinConfirmar => "ALERGIA_SIN_CONFIRMAR",
            Self::PeriodoSolapado => "PERIODO_SOLAPADO",
            Self::FechaPreparacionFutura => "FECHA_PREPARACION_FUTURA",
            Self::OmisionInvalida => "OMISION_INVALIDA",
            Self::OmisionSinAceptar => "OMISION_SIN_ACEPTAR",
            Self::SustitucionInvalida => "SUSTITUCION_INVALIDA",
            Self::PreparacionDesactualizada => "PREPARACION_DESACTUALIZADA",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum CodigoAviso {
    AparteNoEmblistable,
    ADemanda,
    PautaSinCobertura,
    SinTomasEnPeriodo,
    CajaExcluidaPorCaducidad,
    CajaSinUnidades,
    TomaDosLotes,
    RepartoAviso,
    PautaAviso,
    ValidezFueraDeEstandar,
    CaducidadAviso,
    PosibleAlergia,
    BorradorSolapado,
    ConsentimientoNoExigido,
    /// Alergia por grupo que no se puede comprobar (medicamento sin ATC confirmado). De seguridad: no se oculta.
    AlergiaGrupoNoComprobable,
    /// Medicamento omitido en este blíster («medicamento saltado (*)»). De seguridad: no se oculta.
    MedicamentoOmitido,
    /// Medicamento sustituido por un equivalente en este blíster.
    MedicamentoSustituido,
    /// Va aparte y nadie ha escrito cómo se toma (ni pauta ni nota): la hoja del paciente saldrá sin su posología.
    AparteSinPosologia,
    /// Todas sus pautas acabaron antes del periodo: no entra en el blíster ni sale en la etiqueta ni en la hoja.
    PautaTerminada,
}

impl CodigoAviso {
    /// El código como texto (el mismo que sale en el JSON).
    pub fn as_str(self) -> &'static str {
        match self {
            Self::AparteNoEmblistable => "APARTE_NO_EMBLISTABLE",
            Self::ADemanda => "A_DEMANDA",
            Self::PautaSinCobertura => "PAUTA_SIN_COBERTURA",
            Self::SinTomasEnPeriodo => "SIN_TOMAS_EN_PERIODO",
            Self::CajaExcluidaPorCaducidad => "CAJA_EXCLUIDA_POR_CADUCIDAD",
            Self::CajaSinUnidades => "CAJA_SIN_UNIDADES",
            Self::TomaDosLotes => "TOMA_DOS_LOTES",
            Self::RepartoAviso => "REPARTO_AVISO",
            Self::PautaAviso => "PAUTA_AVISO",
            Self::ValidezFueraDeEstandar => "VALIDEZ_FUERA_DE_ESTANDAR",
            Self::CaducidadAviso => "CADUCIDAD_AVISO",
            Self::PosibleAlergia => "POSIBLE_ALERGIA",
            Self::BorradorSolapado => "BORRADOR_SOLAPADO",
            Self::ConsentimientoNoExigido => "CONSENTIMIENTO_NO_EXIGIDO",
            Self::AlergiaGrupoNoComprobable => "ALERGIA_GRUPO_NO_COMPROBABLE",
            Self::MedicamentoOmitido => "MEDICAMENTO_OMITIDO",
            Self::MedicamentoSustituido => "MEDICAMENTO_SUSTITUIDO",
            Self::AparteSinPosologia => "APARTE_SIN_POSOLOGIA",
            Self::PautaTerminada => "PAUTA_TERMINADA",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Bloqueo {
    pub codigo: CodigoBloqueo,
    pub texto: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Aviso {
    pub codigo: CodigoAviso,
    pub texto: String,
}

/// Las unidades que necesita `bloqueos_para_mostrar` (en el TS, un objeto con esos tres campos; normalmente el
/// propio `ResultadoPreparacion`, ver `ResultadoPreparacion::unidades`).
#[derive(Debug, Clone, PartialEq)]
pub struct UnidadesParaMostrar {
    pub unidades_esperadas: f64,
    pub unidades_asignadas: f64,
    /// `faltan` de cada faltante.
    pub faltantes: Vec<f64>,
}

/// Bloqueos tal como se ENSEÑAN: el mismo problema una sola vez. «Faltan N unidades» (por medicamento) y «las
/// unidades asignadas no coinciden con las de la pauta» (total) son el mismo hecho si la suma de lo que falta
/// explica la diferencia: entonces sólo se muestra el primero. Si la diferencia tiene otra causa, el segundo SE
/// MANTIENE. Texto idéntico repetido también se junta. Esto es presentación: el programa sigue bloqueando por todos.
pub fn bloqueos_para_mostrar(
    bloqueos: &[Bloqueo],
    unidades: Option<&UnidadesParaMostrar>,
) -> Vec<Bloqueo> {
    let mut vistos: HashSet<(CodigoBloqueo, &str)> = HashSet::new();
    let unicos: Vec<Bloqueo> = bloqueos
        .iter()
        .filter(|b| vistos.insert((b.codigo, b.texto.as_str())))
        .cloned()
        .collect();
    let Some(u) = unidades else {
        return unicos;
    };
    if !unicos
        .iter()
        .any(|b| b.codigo == CodigoBloqueo::UnidadesInsuficientes)
    {
        return unicos;
    }
    let suma_falta = u.faltantes.iter().fold(0.0, |a, f| a + f);
    let explicada = ((u.unidades_esperadas - u.unidades_asignadas) - suma_falta).abs() < 0.01;
    if explicada {
        unicos
            .into_iter()
            .filter(|b| b.codigo != CodigoBloqueo::UnidadesNoCuadran)
            .collect()
    } else {
        unicos
    }
}

/// Una línea del reparto: de qué caja (y lote) sale cada toma.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LineaReparto {
    pub tratamiento_id: i64,
    pub nombre: String,
    pub fecha: String,
    pub momento_id: i64,
    pub envase_id: i64,
    pub unidades: f64,
    pub lote: String,
    pub caducidad: String,
}

/// `TomaDia` con su tratamiento.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TomaPreparacion {
    pub fecha: String,
    pub momento_id: i64,
    pub unidades: f64,
    pub tratamiento_id: i64,
}

impl TomaPreparacion {
    /// La `TomaDia` sin el tratamiento.
    pub fn toma_dia(&self) -> TomaDia {
        TomaDia {
            fecha: self.fecha.clone(),
            momento_id: self.momento_id,
            unidades: self.unidades,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Faltante {
    pub tratamiento_id: i64,
    pub nombre: String,
    pub faltan: f64,
}

/// Medicación «aparte»: no entra en el blíster pero sale en la etiqueta. `ademanda`: pauta «si precisa» (PRN)
/// de un tratamiento marcado emblistable: se lista siempre, nunca se omite.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Aparte {
    pub tratamiento_id: i64,
    pub nombre: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ademanda: Option<bool>,
}

/// El orden de los campos es el de las claves del objeto en el TS.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ResultadoPreparacion {
    /// true sólo si `bloqueos` está vacío.
    pub validable: bool,
    pub bloqueos: Vec<Bloqueo>,
    pub avisos: Vec<Aviso>,
    pub lineas_reparto: Vec<LineaReparto>,
    /// Unidades que pide la pauta en el periodo (sólo emblistables).
    pub unidades_esperadas: f64,
    /// Unidades repartidas a cajas. Tiene que ser igual a las esperadas.
    pub unidades_asignadas: f64,
    /// Cuánto falta por tratamiento (sólo los que faltan).
    pub faltantes: Vec<Faltante>,
    /// Tomas calculadas de los tratamientos emblistables (vacío si la pauta no es válida).
    pub tomas: Vec<TomaPreparacion>,
    pub aparte: Vec<Aparte>,
    pub mapas: Vec<MapaBlister>,
    /// Último día de administración (desde + dias − 1); ausente si el periodo no es válido.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fin_periodo: Option<String>,
    /// Resultado de calcular_caducidad_spd; ausente si no se pudo ni calcular (sin lotes, fechas inválidas).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub caducidad_spd: Option<ResultadoCaducidad>,
    /// Medicamentos omitidos en este blíster («medicamento saltado (*)»).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub omitidos: Vec<Omitido>,
    /// Sustituciones aplicadas en este blíster.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sustituciones: Vec<SustitucionAplicada>,
}

impl ResultadoPreparacion {
    /// Los datos de unidades que usa `bloqueos_para_mostrar`.
    pub fn unidades(&self) -> UnidadesParaMostrar {
        UnidadesParaMostrar {
            unidades_esperadas: self.unidades_esperadas,
            unidades_asignadas: self.unidades_asignadas,
            faltantes: self.faltantes.iter().map(|f| f.faltan).collect(),
        }
    }
}

// ───────────────────────── utilidades internas ─────────────────────────

/// Fecha ISO REAL de calendario: `/^\d{4}-\d{2}-\d{2}$/` (dígitos ASCII) + ida y vuelta por `Date`.
fn es_fecha(s: &str) -> bool {
    matches!(partes_fecha_ascii(s), Some((a, m, d)) if (1..=12).contains(&m) && d >= 1 && d <= dias_del_mes(a, m))
}

/// `new Date(Date.parse(fecha + 'T00:00:00Z') + dias * MS_DIA).toISOString().slice(0, 10)`. Sólo se llama con
/// fechas ya comprobadas con `es_fecha`; si no lo fuera, falla como `toISOString` («Invalid time value»).
fn sumar_dias(fecha: &str, dias: i64) -> Result<String, String> {
    let f = partes_fecha_ascii(fecha)
        .and_then(|(a, m, d)| NaiveDate::from_ymd_opt(i32::try_from(a).ok()?, m, d))
        .ok_or("Invalid time value")?
        + Duration::days(dias);
    Ok(iso_fecha_js(i64::from(f.year()), f.month(), f.day())
        .chars()
        .take(10)
        .collect())
}

/// Unidades → cuartos enteros (las cantidades son múltiplos de 0,25).
fn cuartos(u: f64) -> f64 {
    round_js(u * 4.0)
}

fn menor(a: &str, b: &str) -> bool {
    cmp_utf16(a, b) == Ordering::Less
}

fn mayor(a: &str, b: &str) -> bool {
    cmp_utf16(a, b) == Ordering::Greater
}

/// Rangos legibles «09/11/2026 a 15/11/2026» de una lista de días ISO ordenados.
fn rangos(dias: &[String]) -> Result<String, String> {
    let mut out: Vec<String> = Vec::new();
    let mut ini = 0;
    for i in 1..=dias.len() {
        if i == dias.len() || sumar_dias(&dias[i - 1], 1)? != dias[i] {
            out.push(if ini == i - 1 {
                fecha_es(&dias[ini])
            } else {
                format!("{} a {}", fecha_es(&dias[ini]), fecha_es(&dias[i - 1]))
            });
            ini = i;
        }
    }
    Ok(out.join(", "))
}

// ───────────────────────── evaluación ─────────────────────────

pub fn evaluar_preparacion(entrada: &EntradaPreparacion) -> ResultadoPreparacion {
    let mut res = ResultadoPreparacion {
        validable: false,
        bloqueos: Vec::new(),
        avisos: Vec::new(),
        lineas_reparto: Vec::new(),
        unidades_esperadas: 0.0,
        unidades_asignadas: 0.0,
        faltantes: Vec::new(),
        tomas: Vec::new(),
        aparte: Vec::new(),
        mapas: Vec::new(),
        fin_periodo: None,
        caducidad_spd: None,
        omitidos: Vec::new(),
        sustituciones: Vec::new(),
    };
    if let Err(e) = evaluar(entrada, &mut res) {
        // Red de seguridad: un fallo imprevisto NUNCA puede dejar pasar la validación.
        res.bloqueos.push(Bloqueo {
            codigo: CodigoBloqueo::ErrorInterno,
            texto: format!("No se ha podido evaluar la preparación: {e}"),
        });
    }
    res.validable = res.bloqueos.is_empty();
    res
}

struct Evaluacion<'a> {
    res: &'a mut ResultadoPreparacion,
}

impl Evaluacion<'_> {
    fn bloquear(&mut self, codigo: CodigoBloqueo, texto: String) {
        self.res.bloqueos.push(Bloqueo { codigo, texto });
    }
    fn avisar(&mut self, codigo: CodigoAviso, texto: String) {
        self.res.avisos.push(Aviso { codigo, texto });
    }
}

/// `c.campo?.length ? `titulo: ${c.campo.join(', ')}` : ''` de un campo del estado de consentimientos, que puede
/// venir con cualquier forma. Una cadena no vacía lanzaba en el TS (`.join is not a function`).
/// Aviso de que otro blíster del paciente ya cubre días de este periodo. `codigo`: el corto que lleva en la etiqueta (no el
/// número interno); `desde` y `hasta`, ya con formato.
pub fn texto_periodo_solapado(estado: &str, codigo: &str, desde: &str, hasta: &str) -> String {
    let que = match estado {
        "borrador" => "un blíster en borrador",
        "preparado" => "un blíster preparado, sin validar,",
        "validado" => "un blíster validado",
        "entregado" => "un blíster ya entregado",
        _ => "un blíster",
    };
    format!("El paciente ya tiene {que} ({codigo}) del {desde} al {hasta} que se solapa con este periodo.")
}

fn parte_consentimiento(c: &Value, campo: &str, titulo: &str) -> Result<String, String> {
    match c.get(campo) {
        Some(Value::Array(a)) if !a.is_empty() => Ok(format!(
            "{titulo}: {}",
            a.iter()
                .map(|x| match x {
                    Value::Null => String::new(),
                    otro => nombre_documento(&texto_js(Some(otro))),
                })
                .collect::<Vec<_>>()
                .join(", ")
        )),
        Some(Value::String(s)) if !s.is_empty() => Err(format!("c.{campo}.join is not a function")),
        _ => Ok(String::new()),
    }
}

fn evaluar(entrada: &EntradaPreparacion, res: &mut ResultadoPreparacion) -> Result<(), String> {
    let mut ev = Evaluacion { res };

    // ── 1. Periodo y fechas ──
    let desde = entrada.desde.as_str();
    let dias = entrada.dias;
    let fecha_preparacion = entrada.fecha_preparacion.as_str();
    let mut fin: Option<String> = None;
    if es_fecha(desde)
        && dias.is_finite()
        && dias.fract() == 0.0
        && dias >= 1.0
        && dias <= MAX_DIAS_PERIODO as f64
    {
        let f = sumar_dias(desde, dias as i64 - 1)?;
        if es_fecha(&f) {
            fin = Some(f);
        }
    }
    match &fin {
        None => ev.bloquear(
            CodigoBloqueo::PeriodoInvalido,
            format!(
                "El periodo no es válido: inicio «{desde}», {} días (se admiten de 1 a {MAX_DIAS_PERIODO}).",
                numero_js(dias)
            ),
        ),
        Some(f) => ev.res.fin_periodo = Some(f.clone()),
    }
    let preparacion_ok = es_fecha(fecha_preparacion);
    if !preparacion_ok {
        ev.bloquear(
            CodigoBloqueo::FechaPreparacionInvalida,
            format!("La fecha de preparación no es válida: «{fecha_preparacion}»."),
        );
    } else if es_fecha(desde) && mayor(fecha_preparacion, desde) {
        ev.bloquear(
            CodigoBloqueo::PreparacionPosteriorAlInicio,
            format!(
                "La preparación ({}) es posterior al primer día de administración ({}).",
                fecha_es(fecha_preparacion),
                fecha_es(desde)
            ),
        );
    }

    // ── 2. Momentos y disposición del blíster ──
    let momentos = &entrada.momentos;
    let mut ids_momento: HashSet<i64> = HashSet::new();
    let mut momentos_ok = !momentos.is_empty();
    for m in momentos {
        if !ids_momento.insert(m.id) {
            momentos_ok = false;
        }
    }
    if !momentos_ok {
        ev.bloquear(
            CodigoBloqueo::MomentosInvalidos,
            "Los momentos de toma no son válidos: hay que definir al menos uno y sin repetir."
                .to_string(),
        );
    }
    // Una disposición con valores desconocidos no llega aquí: la rechaza la deserialización (`dispOk` del TS).
    let disp = entrada.disposicion.unwrap_or_default();
    if fin.is_some() && momentos_ok {
        match construir_mapas(desde, dias, momentos, disp) {
            Ok(m) => ev.res.mapas = m,
            Err(e) => ev.bloquear(
                CodigoBloqueo::DisposicionInvalida,
                format!("No se puede construir la disposición del blíster: {e}"),
            ),
        }
    }
    let hay_mapas = !ev.res.mapas.is_empty();

    // ── 3. Tratamientos: tomas, celdas y reparto a cajas ──
    let tratamientos = &entrada.tratamientos;
    let alertas: &[AlertaCalidad] = entrada.alertas.as_deref().unwrap_or(&[]);
    let mut vistos: HashSet<i64> = HashSet::new();
    let mut esperadas_c = 0.0;
    let mut asignadas_c = 0.0;
    let mut lotes_usados: Vec<&Envase> = Vec::new();
    let mut cajas_aparte: Vec<&Envase> = Vec::new();
    let omisiones: &[OmisionPreparacion] = entrada.omisiones.as_deref().unwrap_or(&[]);
    let sustituciones: &[SustitucionPreparacion] = entrada.sustituciones.as_deref().unwrap_or(&[]);
    let mut omisiones_aplicadas: HashSet<i64> = HashSet::new();
    let mut sustituciones_vistas: HashSet<i64> = HashSet::new();

    for t in tratamientos {
        let nombre = if trim_js(&t.nombre).is_empty() {
            format!("tratamiento {}", t.tratamiento_id)
        } else {
            t.nombre.clone()
        };
        if !vistos.insert(t.tratamiento_id) {
            ev.bloquear(
                CodigoBloqueo::TratamientoRepetido,
                format!(
                    "El tratamiento {} ({nombre}) aparece más de una vez.",
                    t.tratamiento_id
                ),
            );
            continue;
        }

        // Lo que pasa con su pauta en este periodo. Sin periodo válido, o si las fechas de la pauta no se entienden, no
        // se quita nada: lo dirán los bloqueos de siempre.
        let vigencia = fin
            .as_deref()
            .and_then(|f| vigencia_en_periodo(&t.versiones, desde, f).ok());

        if t.emblistable == Some(false) {
            // Una pauta acabada (o que aún no empieza) NO se imprime como si valiera para estos días.
            match &vigencia {
                Some(VigenciaPeriodo::Terminada { el }) => {
                    ev.avisar(
                        CodigoAviso::PautaTerminada,
                        format!("{nombre} (aparte): su pauta terminó el {}: no sale en la etiqueta ni en la hoja del paciente. Si ya no lo toma, finaliza el tratamiento; si sigue, ponle una pauta nueva.", fecha_es(el)),
                    );
                    continue;
                }
                Some(VigenciaPeriodo::SinEmpezar { el }) => {
                    ev.avisar(
                        CodigoAviso::SinTomasEnPeriodo,
                        format!("{nombre} (aparte): su pauta empieza el {}: todavía no sale en la etiqueta ni en la hoja del paciente.", fecha_es(el)),
                    );
                    continue;
                }
                _ => {}
            }
            if let Some(texto) =
                aviso_aparte_sin_posologia(&nombre, &t.versiones, t.nota.as_deref())
            {
                ev.avisar(CodigoAviso::AparteSinPosologia, texto);
            }
            ev.res.aparte.push(Aparte {
                tratamiento_id: t.tratamiento_id,
                nombre: nombre.clone(),
                ademanda: None,
            });
            ev.avisar(
                CodigoAviso::AparteNoEmblistable,
                format!("{nombre}: no es emblistable; se administra aparte y sale en la etiqueta."),
            );
            revisar_aparte(
                &mut ev,
                &mut cajas_aparte,
                &nombre,
                t,
                fin.as_deref(),
                alertas,
            );
            continue;
        }
        // 3.0 omitido en ESTE blíster: no entra en el reparto; sale como «medicamento saltado (*)».
        if let Some(o) = omisiones
            .iter()
            .find(|o| o.tratamiento_id == t.tratamiento_id)
        {
            if motivo_valido(&o.motivo) {
                ev.res.omitidos.push(Omitido {
                    tratamiento_id: t.tratamiento_id,
                    nombre: nombre.clone(),
                    motivo: trim_js(&o.motivo).to_string(),
                });
                ev.avisar(
                    CodigoAviso::MedicamentoOmitido,
                    format!(
                        "{nombre}: NO va en este blíster (medicamento saltado). Motivo: {}",
                        trim_js(&o.motivo)
                    ),
                );
                omisiones_aplicadas.insert(t.tratamiento_id);
                continue;
            }
            ev.bloquear(
                CodigoBloqueo::OmisionInvalida,
                format!("{nombre}: para omitirlo en este blíster hace falta un motivo (5 caracteres o más)."),
            );
            omisiones_aplicadas.insert(t.tratamiento_id);
        }
        let Some(fin) = fin.as_deref() else {
            continue; // sin periodo válido no hay tomas que calcular
        };

        // 3.1 tomas de la pauta vigente cada día
        let tomas = match tomas_del_periodo_versiones(&t.versiones, desde, fin) {
            Ok(x) => x,
            Err(e) => {
                ev.bloquear(CodigoBloqueo::PautaInvalida, format!("{nombre}: {e}"));
                continue;
            }
        };
        for x in avisos_de_pauta(&t.versiones, desde, fin) {
            ev.avisar(CodigoAviso::PautaAviso, format!("{nombre}: {x}"));
        }

        // 3.1.b huecos: días del periodo sin NINGUNA pauta vigente (p. ej. una pauta temporal cerró la crónica)
        let mut sin_pauta: Vec<String> = Vec::new();
        let mut con_pauta: Vec<String> = Vec::new();
        for i in 0..(dias as i64) {
            let d = sumar_dias(desde, i)?;
            if pauta_vigente_en(&t.versiones, &d)?.is_some() {
                con_pauta.push(d);
            } else {
                sin_pauta.push(d);
            }
        }
        if let (false, Some(ultimo_cubierto)) = (sin_pauta.is_empty(), con_pauta.last()) {
            let interior: Vec<String> = sin_pauta
                .iter()
                .filter(|d| menor(d, ultimo_cubierto))
                .cloned()
                .collect();
            let finales: Vec<String> = sin_pauta
                .iter()
                .filter(|d| mayor(d, ultimo_cubierto))
                .cloned()
                .collect();
            if !interior.is_empty() {
                let texto = format!("{nombre}: no hay ninguna pauta vigente los días {}, entre días con pauta. El medicamento no se prepararía esos días: corrige las fechas de las pautas o finaliza el tratamiento.", rangos(&interior)?);
                ev.bloquear(CodigoBloqueo::PautaConHuecos, texto);
            }
            if !finales.is_empty() {
                let texto = format!("{nombre}: su pauta termina el {}. Los días {} de este blíster van SIN este medicamento. Si tiene que seguir (p. ej. una pauta temporal sustituyó a la de siempre), añade la pauta que continúa.", fecha_es(ultimo_cubierto), rangos(&finales)?);
                ev.avisar(CodigoAviso::PautaSinCobertura, texto);
            }
        }

        // 3.1.c «si precisa» marcado emblistable: se lista SIEMPRE como «a demanda», nunca se omite
        if t.versiones.iter().any(|v| {
            v.patron == PatronPauta::SiPrecisa
                && !mayor(&v.vigente_desde, fin)
                && v.vigente_hasta.as_deref().is_none_or(|h| !menor(h, desde))
        }) {
            ev.res.aparte.push(Aparte {
                tratamiento_id: t.tratamiento_id,
                nombre: nombre.clone(),
                ademanda: Some(true),
            });
            ev.avisar(
                CodigoAviso::ADemanda,
                format!("{nombre}: pauta «si precisa»; no va en el blíster, sale en la etiqueta como «a demanda»."),
            );
            revisar_aparte(&mut ev, &mut cajas_aparte, &nombre, t, Some(fin), alertas);
        }
        if tomas.is_empty() {
            match &vigencia {
                Some(VigenciaPeriodo::Terminada { el }) => ev.avisar(
                    CodigoAviso::PautaTerminada,
                    format!("{nombre}: su pauta terminó el {}: no entra en este blíster. Si ya no lo toma, finaliza el tratamiento; si sigue, ponle una pauta nueva.", fecha_es(el)),
                ),
                _ => ev.avisar(
                    CodigoAviso::SinTomasEnPeriodo,
                    format!("{nombre}: la pauta no tiene ninguna toma en el periodo."),
                ),
            }
        }
        for x in &tomas {
            ev.res.tomas.push(TomaPreparacion {
                fecha: x.fecha.clone(),
                momento_id: x.momento_id,
                unidades: x.unidades,
                tratamiento_id: t.tratamiento_id,
            });
        }
        let esperadas_t = tomas.iter().fold(0.0, |s, x| s + cuartos(x.unidades));
        esperadas_c += esperadas_t;

        // 3.2 cada toma tiene que caer en una celda del blíster
        let mut ids_tomas: Vec<i64> = Vec::new();
        for x in &tomas {
            if !ids_tomas.contains(&x.momento_id) {
                ids_tomas.push(x.momento_id);
            }
        }
        for id in ids_tomas {
            if !ids_momento.contains(&id) && momentos_ok {
                ev.bloquear(
                    CodigoBloqueo::MomentoInexistente,
                    format!("{nombre}: la pauta usa el momento {id}, que no existe entre los momentos de toma."),
                );
            }
        }
        if hay_mapas {
            let sin_celda: Vec<&TomaDia> = tomas
                .iter()
                .filter(|x| {
                    ids_momento.contains(&x.momento_id)
                        && ubicar_toma(&ev.res.mapas, &x.fecha, x.momento_id).is_none()
                })
                .collect();
            if let Some(primera) = sin_celda.first() {
                let texto = format!(
                    "{nombre}: {} toma(s) no tienen celda en el blíster (p. ej. {}, momento {}).",
                    sin_celda.len(),
                    primera.fecha,
                    primera.momento_id
                );
                ev.bloquear(CodigoBloqueo::TomaSinCelda, texto);
            }
        }

        // 3.3 cajas: una caja de otro tratamiento NUNCA se usa
        // 3.2.b sustitución por un equivalente: sólo se usan las cajas del sustituto, y sólo si se puede aplicar.
        let mut cajas_t: Vec<&Envase> = t.envases.iter().collect();
        if let Some(s) = sustituciones
            .iter()
            .find(|s| s.tratamiento_id == t.tratamiento_id)
        {
            sustituciones_vistas.insert(t.tratamiento_id);
            let (eq, problemas) = problemas_sustitucion(s);
            if problemas.is_empty() {
                cajas_t.retain(|e| e.cn == s.sustituto.cn);
                ev.res.sustituciones.push(SustitucionAplicada {
                    tratamiento_id: t.tratamiento_id,
                    nombre: nombre.clone(),
                    cn_original: s.original.cn.clone(),
                    nombre_original: s.original.nombre.clone(),
                    cn_sustituto: s.sustituto.cn.clone(),
                    nombre_sustituto: s.sustituto.nombre.clone(),
                    motivo: trim_js(&s.motivo).to_string(),
                    apariencia_cambia: eq.apariencia_cambia,
                });
                ev.avisar(
                    CodigoAviso::MedicamentoSustituido,
                    format!(
                        "{nombre}: en este blíster va {} (CN {}) en lugar de {} (CN {}). Motivo: {}",
                        s.sustituto.nombre,
                        s.sustituto.cn,
                        s.original.nombre,
                        s.original.cn,
                        trim_js(&s.motivo)
                    ),
                );
            } else {
                ev.bloquear(
                    CodigoBloqueo::SustitucionInvalida,
                    format!(
                        "{nombre}: no se puede sustituir por {} (CN {}): {}",
                        s.sustituto.nombre,
                        s.sustituto.cn,
                        problemas.join(" ")
                    ),
                );
            }
        }

        let mut propios: Vec<&Envase> = Vec::new();
        for e in cajas_t {
            if e.estado == EstadoEnvase::EnUso && e.tratamiento_id != t.tratamiento_id {
                ev.bloquear(
                    CodigoBloqueo::EnvaseDeOtroTratamiento,
                    format!(
                        "{nombre}: la caja {} (lote {}) pertenece al tratamiento {}; no se usa.",
                        e.id, e.lote, e.tratamiento_id
                    ),
                );
            } else {
                propios.push(e);
            }
        }

        // 3.4 reparto FEFO
        if !preparacion_ok {
            continue; // sin fecha de preparación no se puede repartir (ya bloqueado)
        }
        let copia: Vec<Envase> = propios.iter().map(|e| (*e).clone()).collect();
        let r = repartir_tomas(
            &copia,
            &tomas,
            &OpcionesReparto {
                fecha_preparacion: fecha_preparacion.to_string(),
                fecha_fin_periodo: fin.to_string(),
                alertas: entrada.alertas.clone(),
            },
        );
        for x in &r.errores {
            ev.bloquear(CodigoBloqueo::RepartoError, format!("{nombre}: {x}"));
        }
        // `new Map(propios.map(e => [e.id, e]))`: con ids repetidos gana la última caja.
        let mut por_id: HashMap<i64, &Envase> = HashMap::new();
        for e in &propios {
            por_id.insert(e.id, e);
        }
        for e in &propios {
            if e.estado == EstadoEnvase::EnUso
                && es_fecha(&e.caducidad)
                && menor(&e.caducidad, fin)
                && e.unidades_restantes > 0.0
            {
                ev.avisar(
                    CodigoAviso::CajaExcluidaPorCaducidad,
                    format!(
                        "{nombre}: la caja {} (lote {}) caduca el {}, antes del fin del periodo ({}): no se usa.",
                        e.id, e.lote, fecha_es(&e.caducidad), fecha_es(fin)
                    ),
                );
            }
        }
        for a in &r.avisos {
            if a.ends_with("no se usa.") || a.starts_with("No alcanzan") {
                continue; // ya dichos con su código propio
            }
            if a.starts_with("Toma con dos lotes") {
                ev.avisar(CodigoAviso::TomaDosLotes, format!("{nombre}: {a}"));
            } else if a.contains("sin unidades: se ignora") {
                ev.avisar(CodigoAviso::CajaSinUnidades, format!("{nombre}: {a}"));
            } else {
                ev.avisar(CodigoAviso::RepartoAviso, format!("{nombre}: {a}"));
            }
        }
        let mut asignadas_t = 0.0;
        for l in &r.lineas {
            let Some(caja) = por_id.get(&l.envase_id).copied() else {
                ev.bloquear(
                    CodigoBloqueo::RepartoError,
                    format!(
                        "{nombre}: el reparto usa una caja desconocida ({}).",
                        l.envase_id
                    ),
                );
                continue;
            };
            if menor(&caja.caducidad, fin) {
                ev.bloquear(
                    CodigoBloqueo::CajaCaducaEnPeriodo,
                    format!(
                        "{nombre}: la caja {} (lote {}) caduca el {}, antes del fin del periodo ({}).",
                        caja.id, caja.lote, fecha_es(&caja.caducidad), fecha_es(fin)
                    ),
                );
            }
            asignadas_t += cuartos(l.unidades);
            ev.res.lineas_reparto.push(LineaReparto {
                tratamiento_id: t.tratamiento_id,
                nombre: nombre.clone(),
                fecha: l.fecha.clone(),
                momento_id: l.momento_id,
                envase_id: l.envase_id,
                unidades: l.unidades,
                lote: caja.lote.clone(),
                caducidad: caja.caducidad.clone(),
            });
            if !lotes_usados.iter().any(|x| std::ptr::eq(*x, caja)) {
                lotes_usados.push(caja);
            }
        }
        asignadas_c += asignadas_t;
        if r.faltan > 0.0 {
            ev.res.faltantes.push(Faltante {
                tratamiento_id: t.tratamiento_id,
                nombre: nombre.clone(),
                faltan: r.faltan,
            });
            ev.bloquear(
                CodigoBloqueo::UnidadesInsuficientes,
                format!(
                    "{nombre}: faltan {} unidades (se asignan {} de {}).",
                    numero_js(r.faltan),
                    numero_js(asignadas_t / 4.0),
                    numero_js(esperadas_t / 4.0)
                ),
            );
        }
    }

    // 3.5 omisiones y sustituciones que no corresponden a ningún medicamento del blíster: ante la duda, bloquea.
    for o in omisiones {
        if !omisiones_aplicadas.contains(&o.tratamiento_id) {
            ev.bloquear(
                CodigoBloqueo::OmisionInvalida,
                format!("La omisión del tratamiento {} no corresponde a ningún medicamento que vaya en este blíster.", o.tratamiento_id),
            );
        }
    }
    for s in sustituciones {
        if !sustituciones_vistas.contains(&s.tratamiento_id) {
            ev.bloquear(
                CodigoBloqueo::SustitucionInvalida,
                format!("La sustitución del tratamiento {} no corresponde a ningún medicamento que vaya en este blíster.", s.tratamiento_id),
            );
        }
    }
    if !ev.res.omitidos.is_empty() && entrada.omisiones_aceptadas != Some(true) {
        let lista: Vec<String> = ev
            .res
            .omitidos
            .iter()
            .map(|o| format!("{} ({})", o.nombre, o.motivo))
            .collect();
        ev.bloquear(
            CodigoBloqueo::OmisionSinAceptar,
            format!(
                "Este blíster sale SIN {}: el farmacéutico que valida tiene que aceptarlo expresamente.",
                lista.join("; ")
            ),
        );
    }

    ev.res.unidades_esperadas = esperadas_c / 4.0;
    ev.res.unidades_asignadas = asignadas_c / 4.0;
    if fin.is_some() && esperadas_c == 0.0 {
        ev.bloquear(
            CodigoBloqueo::NadaQuePreparar,
            "No hay ninguna toma que emblistar en el periodo.".to_string(),
        );
    }
    if asignadas_c != esperadas_c {
        let texto = format!(
            "Las unidades asignadas a cajas ({}) no coinciden con las que pide la pauta ({}).",
            numero_js(ev.res.unidades_asignadas),
            numero_js(ev.res.unidades_esperadas)
        );
        ev.bloquear(CodigoBloqueo::UnidadesNoCuadran, texto);
    }

    // ── 3.bis Descripción física confirmada de lo que se usa (regla 2: nada clínico se inventa) ──
    if let Some(medicamentos) = &entrada.medicamentos {
        // `new Map(...)`: con CN repetidos gana el último.
        let mut por_cn: HashMap<&str, &MedicamentoPreparacion> = HashMap::new();
        for m in medicamentos {
            por_cn.insert(m.cn.as_str(), m);
        }
        let mut avisadas: HashSet<&str> = HashSet::new();
        for caja in &lotes_usados {
            let m = por_cn.get(caja.cn.as_str());
            if m.is_some_and(|m| m.descripcion_confirmada) || avisadas.contains(caja.cn.as_str()) {
                continue;
            }
            avisadas.insert(caja.cn.as_str());
            let quien = m.map_or_else(|| format!("CN {}", caja.cn), |m| m.nombre.clone());
            let texto = format!("{quien} (CN {}): su descripción física no está confirmada por un farmacéutico, así que no se puede identificar en el blíster. Confírmala en la ficha del medicamento antes de preparar.", caja.cn);
            ev.bloquear(CodigoBloqueo::DescripcionFisicaSinConfirmar, texto);
        }
    }

    // ── 3.ter Alergias registradas frente al tratamiento (por nombre y por grupo ATC; aviso fuerte + confirmación) ──
    let mut coinc: Vec<crate::alergias_medicacion::CoincidenciaAlergia> = Vec::new();
    if let Some(alergias) = entrada.alergias.as_ref().filter(|a| !a.is_empty()) {
        let para_alergia: Vec<TratamientoParaAlergia> = tratamientos
            .iter()
            .map(|t| TratamientoParaAlergia {
                tratamiento_id: t.tratamiento_id,
                nombre: t.nombre.clone(),
                principio_activo: t
                    .principio_activo
                    .clone()
                    .unwrap_or_else(|| t.nombre.clone()),
            })
            .collect();
        for c in cruzar_alergias(alergias, &para_alergia) {
            ev.avisar(CodigoAviso::PosibleAlergia, texto_posible_alergia(&c));
            coinc.push(c);
        }
    }
    if let Some(grupos) = entrada.alergias_grupo.as_ref().filter(|a| !a.is_empty()) {
        let para_grupo: Vec<TratamientoAtc> = tratamientos
            .iter()
            .map(|t| TratamientoAtc {
                tratamiento_id: t.tratamiento_id,
                nombre: t.nombre.clone(),
                medicamentos: t.medicamentos_atc.clone().unwrap_or_default(),
            })
            .collect();
        let cruce = cruzar_alergias_grupo(grupos, &para_grupo);
        for p in &cruce.prefijos_no_validos {
            ev.avisar(
                CodigoAviso::AlergiaGrupoNoComprobable,
                texto_prefijo_no_valido(p),
            );
        }
        for s in &cruce.sin_comprobar {
            ev.avisar(
                CodigoAviso::AlergiaGrupoNoComprobable,
                texto_no_comprobable(s),
            );
        }
        for c in cruce.coincidencias {
            ev.avisar(CodigoAviso::PosibleAlergia, texto_posible_alergia_grupo(&c));
            coinc.push(c);
        }
    }
    if !coinc.is_empty() && entrada.alergias_confirmadas != Some(true) {
        let mut unicas: Vec<String> = Vec::new();
        for c in &coinc {
            let x = format!("{}: «{}»", c.nombre, c.alergia);
            if !unicas.contains(&x) {
                unicas.push(x);
            }
        }
        let cuantas = if coinc.len() == 1 {
            "una posible alergia".to_string()
        } else {
            format!("{} posibles alergias", coinc.len())
        };
        let texto = format!(
            "Hay {cuantas} sin confirmar ({}). Un farmacéutico tiene que revisarlo y confirmarlo para validar.",
            unicas.join("; ")
        );
        ev.bloquear(CodigoBloqueo::AlergiaSinConfirmar, texto);
    }

    // ── 4. Caducidad del SPD y encaje del periodo ──
    let dias_validez = entrada.dias_validez.unwrap_or(DIAS_VALIDEZ_ESTANDAR as f64);
    if lotes_usados.is_empty() {
        if esperadas_c > 0.0 {
            ev.bloquear(
                CodigoBloqueo::SinLotesUsados,
                "No se ha usado ningún lote: no se puede calcular la caducidad del SPD."
                    .to_string(),
            );
        }
    } else if preparacion_ok {
        let mut caducidades_lotes: Vec<String> =
            lotes_usados.iter().map(|c| c.caducidad.clone()).collect();
        // la medicación aparte también acota la caducidad
        caducidades_lotes.extend(
            cajas_aparte
                .iter()
                .filter(|c| es_fecha(&c.caducidad))
                .map(|c| c.caducidad.clone()),
        );
        let cad = calcular_caducidad_spd(&EntradaCaducidad {
            caducidades_lotes,
            fecha_preparacion: fecha_preparacion.to_string(),
            dias_validez,
            validez_extendida_permitida: entrada.validez_extendida_permitida.unwrap_or(false),
            justificacion: entrada.justificacion.clone(),
        });
        if !cad.ok {
            for e in &cad.errores {
                let codigo = if e.contains("no activada") {
                    CodigoBloqueo::ValidezExtendidaNoActivada
                } else if e.contains("justificación") {
                    CodigoBloqueo::JustificacionFalta
                } else {
                    CodigoBloqueo::CaducidadInvalida
                };
                ev.bloquear(codigo, e.clone());
            }
        } else if let (Some(fin), Some(c)) = (&fin, &cad.caducidad_spd) {
            if !periodo_cabe(fin, c) {
                let mut texto = format!("El último día de administración ({}) es posterior a la caducidad del SPD ({}). El SPD cubre como máximo {} días naturales contando el de la preparación ({}), o menos si un lote caduca antes.", fecha_es(fin), fecha_es(c), numero_js(dias_validez), fecha_es(fecha_preparacion));
                // Si sólo es pronto, se dice cuándo. Si lo acorta un lote, esperar no arregla nada: no se promete un día.
                if cad.limitada_por == Some(LimitadaPor::Validez) {
                    if let Some(d) = primer_dia_preparacion(fin, dias_validez) {
                        texto.push_str(&format!(
                            " Podrás prepararlo a partir del {}.",
                            fecha_es(&d)
                        ));
                    }
                }
                ev.bloquear(CodigoBloqueo::PeriodoNoCabe, texto);
            }
        }
        if cad.fuera_de_estandar {
            ev.avisar(
                CodigoAviso::ValidezFueraDeEstandar,
                format!("Validez superior a {DIAS_VALIDEZ_ESTANDAR} días: queda marcada como desviación y exige su justificación."),
            );
        }
        for x in &cad.avisos {
            ev.avisar(CodigoAviso::CaducidadAviso, x.clone());
        }
        ev.res.caducidad_spd = Some(cad);
    }

    // ── 5. Quién valida y consentimiento del servicio ──
    if !entrada.rol_valida.is_some_and(puede_validar) {
        ev.bloquear(
            CodigoBloqueo::RolNoPuedeValidar,
            "Sólo un farmacéutico o el titular puede validar un SPD.".to_string(),
        );
    }
    let c = &entrada.consentimiento;
    match c {
        Value::Bool(true) => {} // vigente
        Value::Object(o) if matches!(o.get("completo"), Some(Value::Bool(_))) => {
            if o.get("completo") == Some(&Value::Bool(false)) {
                let partes: Vec<String> = [
                    parte_consentimiento(c, "faltan", "sin firmar")?,
                    parte_consentimiento(c, "desactualizados", "desactualizados")?,
                    parte_consentimiento(c, "revocados", "revocados")?,
                ]
                .into_iter()
                .filter(|p| !p.is_empty())
                .collect();
                let entre = if partes.is_empty() {
                    String::new()
                } else {
                    format!(" ({})", partes.join("; "))
                };
                if o.get("exigido") != Some(&Value::Bool(false)) {
                    ev.bloquear(
                        CodigoBloqueo::ConsentimientoNoVigente,
                        format!("Los consentimientos del paciente no están vigentes{entre}."),
                    );
                } else {
                    // El titular desactivó la exigencia: queda como información, nunca como bloqueo.
                    ev.avisar(
                        CodigoAviso::ConsentimientoNoExigido,
                        format!("Consentimientos pendientes{entre}: la farmacia no los exige para validar y asume su gestión fuera del programa."),
                    );
                }
            }
        }
        _ => ev.bloquear(
            CodigoBloqueo::ConsentimientoNoVigente,
            "No consta un consentimiento del servicio vigente: no se puede validar.".to_string(),
        ),
    }
    Ok(())
}

/// Cajas de medicación que va aparte / a demanda: caducidad y alertas se comprueban igual que las del blíster.
fn revisar_aparte<'e>(
    ev: &mut Evaluacion,
    cajas_aparte: &mut Vec<&'e Envase>,
    nombre: &str,
    t: &'e TratamientoPreparacion,
    fin: Option<&str>,
    alertas: &[AlertaCalidad],
) {
    for e in &t.envases {
        if e.estado != EstadoEnvase::EnUso
            || e.unidades_restantes.partial_cmp(&0.0) != Some(Ordering::Greater)
        {
            continue;
        }
        if e.tratamiento_id != t.tratamiento_id {
            ev.bloquear(
                CodigoBloqueo::EnvaseDeOtroTratamiento,
                format!(
                    "{nombre}: la caja {} (lote {}) pertenece al tratamiento {}; no se usa.",
                    e.id, e.lote, e.tratamiento_id
                ),
            );
            continue;
        }
        cajas_aparte.push(e);
        if !es_fecha(&e.caducidad) {
            ev.bloquear(
                CodigoBloqueo::CaducidadInvalida,
                format!(
                    "{nombre} (aparte): la caja {} (lote {}) no tiene una caducidad válida.",
                    e.id, e.lote
                ),
            );
        } else if let Some(fin) = fin.filter(|f| menor(&e.caducidad, f)) {
            let texto = format!("{nombre} (aparte): la caja {} (lote {}) caduca el {}, antes del fin del periodo ({}): no se entrega.", e.id, e.lote, fecha_es(&e.caducidad), fecha_es(fin));
            ev.bloquear(CodigoBloqueo::AparteCajaCaducada, texto);
        }
    }
    let en_uso: Vec<Envase> = t
        .envases
        .iter()
        .filter(|e| e.estado == EstadoEnvase::EnUso)
        .cloned()
        .collect();
    for a in envases_afectados(&en_uso, alertas).afectados {
        let refs: Vec<&str> = a.alertas.iter().map(|x| x.referencia.as_str()).collect();
        let texto = format!("{nombre} (aparte): la caja {} (lote {}) tiene una alerta de calidad ({}): apártala y no la entregues.", a.envase.id, a.envase.lote, refs.join(", "));
        ev.bloquear(CodigoBloqueo::AparteAlertaCalidad, texto);
    }
}

/// Avisos de las versiones de pauta que tocan el periodo (sin repetir texto).
fn avisos_de_pauta(versiones: &[Pauta], desde: &str, fin: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for v in versiones {
        if !validar_pauta(v).is_empty() {
            continue;
        }
        if mayor(&v.vigente_desde, fin)
            || v.vigente_hasta.as_deref().is_some_and(|h| menor(h, desde))
        {
            continue;
        }
        for a in avisos_pauta(v, None) {
            if !out.contains(&a) {
                out.push(a);
            }
        }
    }
    out
}
