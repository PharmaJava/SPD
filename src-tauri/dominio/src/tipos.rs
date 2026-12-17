//! Tipos compartidos del dominio (fechas ISO AAAA-MM-DD; cantidades en unidades de medicamento, admiten
//! fracciones 0.5 / 0.25). Sin lógica. Port del antiguo `src/dominio/tipos.ts`.
//!
//! Los números que el dominio VALIDA (días de la semana, cada N días, ciclos, unidades) son `f64`, igual que en
//! TypeScript: así un 2,5 llega a la regla y recibe su mensaje en vez de fallar al deserializar.

use serde::{Deserialize, Serialize};

/// Momentos de toma definidos por el farmacéutico.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MomentoToma {
    pub id: i64,
    pub nombre: String,
    pub orden: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hora: Option<String>,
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

/// Unidades de una toma en un momento del día.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DosisMomento {
    pub momento_id: i64,
    pub unidades: f64,
}

/// Una versión de pauta (ver tabla pauta_version + pauta_dosis).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Pauta {
    pub vigente_desde: String,
    /// None = indefinida.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vigente_hasta: Option<String>,
    pub patron: PatronPauta,
    /// 1 = lunes … 7 = domingo (patrón dias_semana).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dias_semana: Option<Vec<f64>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cada_n_dias: Option<f64>,
    /// Patrón ciclo: días con toma.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ciclo_on: Option<f64>,
    /// Patrón ciclo: días de descanso.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ciclo_off: Option<f64>,
    /// Desde dónde se cuentan cada_n_dias y ciclos.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fecha_ancla: Option<String>,
    pub dosis: Vec<DosisMomento>,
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

/// Una caja custodiada.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Envase {
    pub id: i64,
    pub tratamiento_id: i64,
    /// 6 dígitos.
    pub cn: String,
    pub lote: String,
    /// AAAA-MM-DD.
    pub caducidad: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub numero_serie: Option<String>,
    pub unidades_restantes: f64,
    pub estado: EstadoEnvase,
    /// Paciente al que pertenece la caja (la trazabilidad inversa lo necesita para las cajas «aparte»).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub paciente_id: Option<i64>,
    /// true = caja de un tratamiento no emblistable («aparte»: insulina, jarabes…): no pasa por preparacion_linea.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub aparte: Option<bool>,
}

/// Unidades de un día y momento.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TomaDia {
    pub fecha: String,
    pub momento_id: i64,
    pub unidades: f64,
}
