//! Lote de una residencia o centro: la LISTA DE TRABAJO de los blísteres de sus pacientes para un periodo. Dominio puro.
//!
//! ⚠️ El lote sólo ordena el trabajo. Cada blíster sigue su propio camino (Revisar → Llenar → Validar → Entrega) con
//! TODAS sus comprobaciones, uno a uno: aquí nada se valida en bloque ni se salta un bloqueo. Lo único «en bloque» es
//! la entrega, y por debajo es una entrega por blíster, cada una con sus comprobaciones.
//!
//! - `clasificar`: en qué punto está el blíster de un paciente (sin empezar, bloqueado con su motivo, por llenar, por
//!   validar, listo o entregado).
//! - `ordenar_y_agrupar`: por planta y habitación (orden natural: «2» antes que «10»), y por nombre.
//! - `siguiente_por_preparar`: a qué paciente pasar al terminar uno, sin volver a buscar.
//! - `seleccion_entrega`: qué blísteres entran en una entrega por lotes (sólo los listos) y cuáles no, con el motivo.

use std::cmp::Ordering;

use serde::{Deserialize, Serialize};

use crate::aptitud_spd::normalizar;
use crate::js::trim_js;
use crate::preparacion::{Bloqueo, CodigoBloqueo};

/// Estado de la preparación guardada del periodo (las anuladas no cuentan: es como si no hubiera).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EstadoPreparacionLote {
    Borrador,
    Preparado,
    Validado,
    Entregado,
}

/// En qué punto está el blíster de un paciente dentro del lote.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EstadoBlisterLote {
    SinEmpezar,
    Bloqueado,
    PorLlenar,
    PorValidar,
    Listo,
    Entregado,
}

impl EstadoBlisterLote {
    pub fn como_str(self) -> &'static str {
        match self {
            EstadoBlisterLote::SinEmpezar => "sin_empezar",
            EstadoBlisterLote::Bloqueado => "bloqueado",
            EstadoBlisterLote::PorLlenar => "por_llenar",
            EstadoBlisterLote::PorValidar => "por_validar",
            EstadoBlisterLote::Listo => "listo",
            EstadoBlisterLote::Entregado => "entregado",
        }
    }
    /// Cómo se enseña (pantalla y hoja impresa).
    pub fn etiqueta(self) -> &'static str {
        match self {
            EstadoBlisterLote::SinEmpezar => "Sin empezar",
            EstadoBlisterLote::Bloqueado => "Bloqueado",
            EstadoBlisterLote::PorLlenar => "Por llenar",
            EstadoBlisterLote::PorValidar => "Por validar",
            EstadoBlisterLote::Listo => "Listo para entregar",
            EstadoBlisterLote::Entregado => "Entregado",
        }
    }
    /// ¿Queda trabajo de preparación en él? (lo que recorre «Siguiente paciente»).
    pub fn pendiente_de_preparar(self) -> bool {
        matches!(
            self,
            EstadoBlisterLote::SinEmpezar
                | EstadoBlisterLote::PorLlenar
                | EstadoBlisterLote::PorValidar
        )
    }
}

/// Resultado de clasificar el blíster de un paciente.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Clasificacion {
    pub estado: EstadoBlisterLote,
    /// Por qué está bloqueado (vacío si no lo está).
    pub motivos: Vec<String>,
    /// Lo que no impide preparar pero sí validar (consentimiento, posible alergia que revisará el farmacéutico).
    pub pendientes_validar: Vec<String>,
}

/// No dependen del blíster sino de quién está delante (el rol): no cuentan para el estado.
const NO_CUENTAN: [CodigoBloqueo; 1] = [CodigoBloqueo::RolNoPuedeValidar];

/// Se pueden dejar para la validación mientras se prepara (los resuelve el farmacéutico al validar o antes).
fn solo_para_validar(c: CodigoBloqueo, estado: Option<EstadoPreparacionLote>) -> bool {
    match c {
        // La posible alergia la revisa y confirma el farmacéutico en el propio paso de validar.
        CodigoBloqueo::AlergiaSinConfirmar => true,
        // El medicamento omitido lo acepta (o no) el farmacéutico en el propio paso de validar.
        CodigoBloqueo::OmisionSinAceptar => true,
        // Sin consentimiento se puede preparar, pero un blíster ya preparado no se puede validar: ahí sí bloquea.
        CodigoBloqueo::ConsentimientoNoVigente => {
            !matches!(estado, Some(EstadoPreparacionLote::Preparado))
        }
        _ => false,
    }
}

/// En qué punto está el blíster de un paciente.
///
/// - `preparacion`: estado de la preparación guardada del periodo (`None` = no hay).
/// - `bloqueos`: los de la evaluación con los datos de AHORA (para lo que aún no está validado).
/// - `impedimentos_entrega`: lo que impide entregar un blíster ya validado (la pauta ha cambiado, ha caducado, una
///   alerta de calidad sobre sus cajas…; ver `vigencia_blister`).
pub fn clasificar(
    preparacion: Option<EstadoPreparacionLote>,
    bloqueos: &[Bloqueo],
    impedimentos_entrega: &[String],
) -> Clasificacion {
    let sin = |estado| Clasificacion {
        estado,
        motivos: Vec::new(),
        pendientes_validar: Vec::new(),
    };
    match preparacion {
        Some(EstadoPreparacionLote::Entregado) => return sin(EstadoBlisterLote::Entregado),
        Some(EstadoPreparacionLote::Validado) => {
            if impedimentos_entrega.is_empty() {
                return sin(EstadoBlisterLote::Listo);
            }
            return Clasificacion {
                estado: EstadoBlisterLote::Bloqueado,
                motivos: impedimentos_entrega.to_vec(),
                pendientes_validar: Vec::new(),
            };
        }
        _ => {}
    }
    let mut motivos: Vec<String> = Vec::new();
    let mut pendientes: Vec<String> = Vec::new();
    for b in bloqueos {
        if NO_CUENTAN.contains(&b.codigo) {
            continue;
        }
        let lista = if solo_para_validar(b.codigo, preparacion) {
            &mut pendientes
        } else {
            &mut motivos
        };
        if !lista.contains(&b.texto) {
            lista.push(b.texto.clone());
        }
    }
    let estado = if !motivos.is_empty() {
        EstadoBlisterLote::Bloqueado
    } else {
        match preparacion {
            None => EstadoBlisterLote::SinEmpezar,
            Some(EstadoPreparacionLote::Borrador) => EstadoBlisterLote::PorLlenar,
            _ => EstadoBlisterLote::PorValidar,
        }
    };
    Clasificacion {
        estado,
        motivos,
        pendientes_validar: pendientes,
    }
}

/// Una fila del lote: un paciente activo del centro y su blíster del periodo.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FilaLote {
    pub paciente_id: i64,
    pub nombre: String,
    #[serde(default)]
    pub planta: Option<String>,
    #[serde(default)]
    pub habitacion: Option<String>,
    pub estado: EstadoBlisterLote,
    #[serde(default)]
    pub preparacion_id: Option<i64>,
    #[serde(default)]
    pub id_publico: Option<String>,
    #[serde(default)]
    pub motivos: Vec<String>,
    #[serde(default)]
    pub pendientes_validar: Vec<String>,
}

/// Grupo de filas de una planta (`None` = sin planta anotada; va al final).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GrupoLote {
    pub planta: Option<String>,
    pub filas: Vec<FilaLote>,
}

fn limpio(s: &Option<String>) -> Option<String> {
    s.as_deref()
        .map(trim_js)
        .filter(|t| !t.is_empty())
        .map(str::to_string)
}

/// Trozos de texto y de número («Planta 10b» → «planta », 10, «b»), para el orden natural.
fn trozos(s: &str) -> Vec<(bool, String)> {
    let mut v: Vec<(bool, String)> = Vec::new();
    for c in normalizar(Some(s)).chars() {
        let num = c.is_ascii_digit();
        match v.last_mut() {
            Some((n, t)) if *n == num => t.push(c),
            _ => v.push((num, c.to_string())),
        }
    }
    v
}

/// Orden natural: los números se comparan por su valor («2» < «10»), el texto sin tildes ni mayúsculas.
pub fn comparar_natural(a: &str, b: &str) -> Ordering {
    let (x, y) = (trozos(a), trozos(b));
    for ((na, ta), (nb, tb)) in x.iter().zip(y.iter()) {
        let o = match (na, nb) {
            (true, true) => {
                let (ca, cb) = (ta.trim_start_matches('0'), tb.trim_start_matches('0'));
                ca.len().cmp(&cb.len()).then_with(|| ca.cmp(cb))
            }
            (true, false) => Ordering::Less,
            (false, true) => Ordering::Greater,
            (false, false) => ta.cmp(tb),
        };
        if o != Ordering::Equal {
            return o;
        }
    }
    x.len().cmp(&y.len()).then_with(|| a.cmp(b))
}

/// Lo vacío va al final.
fn comparar_opcional(a: &Option<String>, b: &Option<String>) -> Ordering {
    match (a, b) {
        (Some(x), Some(y)) => comparar_natural(x, y),
        (Some(_), None) => Ordering::Less,
        (None, Some(_)) => Ordering::Greater,
        (None, None) => Ordering::Equal,
    }
}

/// Orden de trabajo: planta, habitación, nombre (y el id, para que el orden sea siempre el mismo).
pub fn ordenar(filas: &mut [FilaLote]) {
    filas.sort_by(|a, b| {
        comparar_opcional(&limpio(&a.planta), &limpio(&b.planta))
            .then_with(|| comparar_opcional(&limpio(&a.habitacion), &limpio(&b.habitacion)))
            .then_with(|| comparar_natural(&a.nombre, &b.nombre))
            .then_with(|| a.paciente_id.cmp(&b.paciente_id))
    });
}

/// Ordena y agrupa por planta (sin tildes ni mayúsculas: «Baja» y «baja» son la misma planta).
pub fn ordenar_y_agrupar(mut filas: Vec<FilaLote>) -> Vec<GrupoLote> {
    for f in filas.iter_mut() {
        f.planta = limpio(&f.planta);
        f.habitacion = limpio(&f.habitacion);
    }
    ordenar(&mut filas);
    let mut grupos: Vec<GrupoLote> = Vec::new();
    for f in filas {
        let clave = f.planta.as_deref().map(|p| normalizar(Some(p)));
        match grupos.last_mut() {
            Some(g) if g.planta.as_deref().map(|p| normalizar(Some(p))) == clave => g.filas.push(f),
            _ => grupos.push(GrupoLote {
                planta: f.planta.clone(),
                filas: vec![f],
            }),
        }
    }
    grupos
}

/// El siguiente paciente con trabajo de preparación, en el orden del lote y después de `actual` (vuelve al
/// principio). Los bloqueados y los ya listos se saltan: siguen en la lista, pero no hay nada que preparar en ellos
/// hasta resolverlos.
pub fn siguiente_por_preparar(filas_en_orden: &[FilaLote], actual: Option<i64>) -> Option<i64> {
    let n = filas_en_orden.len();
    if n == 0 {
        return None;
    }
    let inicio = actual
        .and_then(|id| filas_en_orden.iter().position(|f| f.paciente_id == id))
        .map_or(0, |i| i + 1);
    (0..n)
        .map(|k| &filas_en_orden[(inicio + k) % n])
        .find(|f| Some(f.paciente_id) != actual && f.estado.pendiente_de_preparar())
        .map(|f| f.paciente_id)
}

/// Un blíster que no entra en la entrega por lotes, con el motivo.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FueraDeEntrega {
    pub paciente_id: i64,
    pub nombre: String,
    pub estado: EstadoBlisterLote,
    pub motivo: String,
}

/// Qué entra en la entrega por lotes (las preparaciones listas) y qué no (con su motivo). Los ya entregados no se
/// cuentan como «fuera»: no tienen nada pendiente.
pub fn seleccion_entrega(filas: &[FilaLote]) -> (Vec<i64>, Vec<FueraDeEntrega>) {
    let mut entran = Vec::new();
    let mut fuera = Vec::new();
    for f in filas {
        match (f.estado, f.preparacion_id) {
            (EstadoBlisterLote::Listo, Some(id)) => entran.push(id),
            (EstadoBlisterLote::Entregado, _) => {}
            (estado, _) => fuera.push(FueraDeEntrega {
                paciente_id: f.paciente_id,
                nombre: f.nombre.clone(),
                estado,
                motivo: motivo_fuera(f),
            }),
        }
    }
    (entran, fuera)
}

fn motivo_fuera(f: &FilaLote) -> String {
    match f.estado {
        EstadoBlisterLote::SinEmpezar => "Su blíster no se ha preparado.".into(),
        EstadoBlisterLote::PorLlenar => "Su blíster está a medio preparar.".into(),
        EstadoBlisterLote::PorValidar => "Su blíster no está validado.".into(),
        EstadoBlisterLote::Bloqueado if !f.motivos.is_empty() => {
            format!("Bloqueado: {}", f.motivos.join(" "))
        }
        EstadoBlisterLote::Bloqueado => "Bloqueado.".into(),
        // Una fila «lista» sin preparación es un dato incoherente: no entra.
        EstadoBlisterLote::Listo => "No se encuentra su preparación.".into(),
        EstadoBlisterLote::Entregado => "Ya estaba entregado.".into(),
    }
}
