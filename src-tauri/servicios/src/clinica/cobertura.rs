//! Cobertura en días de las cajas en uso (port de `clinica/cobertura.ts`). Usa el calendario de la pauta y el reparto
//! por caducidad del dominio.
//!
//! Una caja deja de contar el día siguiente a su caducidad. Si la pauta es diaria y constante se usa
//! `dias_de_cobertura` del dominio; si no, se simula día a día con el mismo criterio (primero la que caduca antes).

use std::collections::HashMap;

use rusqlite::ToSql;
use spd_dominio::calendario_pauta::{
    pauta_vigente_en, tomas_del_periodo_versiones, MAX_DIAS_PERIODO,
};
use spd_dominio::consumo_envases::dias_de_cobertura;
use spd_dominio::tipos::{Envase, EstadoEnvase, PatronPauta, Pauta};

use super::comun::{interno, sumar_dias, todas};
use super::pautas::{cargar_pautas, pauta_a_dominio};
use crate::bd::Bd;
use crate::error::ResultadoSpd;

/// `Math.round(u * 4)` de JS (las mitades suben hacia +∞).
fn a_cuartos(u: f64) -> f64 {
    (u * 4.0 + 0.5).floor()
}

pub fn estado_envase(s: &str) -> Option<EstadoEnvase> {
    Some(match s {
        "en_uso" => EstadoEnvase::EnUso,
        "agotado" => EstadoEnvase::Agotado,
        "devuelto" => EstadoEnvase::Devuelto,
        "retirado" => EstadoEnvase::Retirado,
        "desechado" => EstadoEnvase::Desechado,
        _ => return None,
    })
}

/// Días completos cubiertos; `None` si no se puede calcular (sin pauta vigente o «si precisa»). `Err` = lo que lanzaría
/// el dominio (el llamador lo trata como «no se sabe»).
pub fn dias_cobertura(
    versiones: &[Pauta],
    envases: &[Envase],
    hoy: &str,
) -> Result<Option<i64>, String> {
    let Some(vigente) = pauta_vigente_en(versiones, hoy)? else {
        return Ok(None);
    };
    if vigente.patron == PatronPauta::SiPrecisa {
        return Ok(None);
    }
    let en_uso: Vec<&Envase> = envases
        .iter()
        .filter(|e| e.estado == EstadoEnvase::EnUso && e.unidades_restantes > 0.0)
        .collect();
    if en_uso.is_empty() {
        return Ok(Some(0));
    }
    let hay_cambio_futuro = versiones.iter().any(|v| v.vigente_desde.as_str() > hoy);
    if vigente.patron == PatronPauta::Diario
        && vigente.vigente_hasta.is_none()
        && !hay_cambio_futuro
    {
        let por_dia: f64 = vigente.dosis.iter().map(|d| d.unidades).sum();
        return Ok(Some(dias_de_cobertura(envases, por_dia, hoy)?.dias));
    }
    // Simulación día a día (hasta un año).
    let fin = sumar_dias(hoy, MAX_DIAS_PERIODO - 1).map_err(|e| e.mensaje)?;
    let tomas = tomas_del_periodo_versiones(versiones, hoy, &fin)?;
    let mut necesidad: HashMap<String, f64> = HashMap::new();
    for t in tomas {
        *necesidad.entry(t.fecha).or_insert(0.0) += a_cuartos(t.unidades);
    }
    struct Caja {
        id: i64,
        caducidad: String,
        cuartos: f64,
    }
    let mut cajas: Vec<Caja> = en_uso
        .iter()
        .map(|e| Caja {
            id: e.id,
            caducidad: e.caducidad.clone(),
            cuartos: a_cuartos(e.unidades_restantes),
        })
        .collect();
    cajas.sort_by(|a, b| {
        a.caducidad
            .cmp(&b.caducidad)
            .then(
                a.cuartos
                    .partial_cmp(&b.cuartos)
                    .unwrap_or(std::cmp::Ordering::Equal),
            )
            .then(a.id.cmp(&b.id))
    });
    for d in 0..MAX_DIAS_PERIODO {
        let fecha = sumar_dias(hoy, d).map_err(|e| e.mensaje)?;
        let mut pendiente = necesidad.get(&fecha).copied().unwrap_or(0.0);
        for c in cajas.iter_mut() {
            if pendiente == 0.0 {
                break;
            }
            if c.caducidad < fecha || c.cuartos == 0.0 {
                continue;
            }
            let toma = c.cuartos.min(pendiente);
            c.cuartos -= toma;
            pendiente -= toma;
        }
        if pendiente > 0.0 {
            return Ok(Some(d));
        }
    }
    Ok(Some(MAX_DIAS_PERIODO))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CoberturaTratamiento {
    pub dias: Option<i64>,
    pub cajas: usize,
}

/// Envases en uso (con tratamiento asignado) en formato del dominio, agrupados por tratamiento.
pub fn cargar_envases_en_uso(
    bd: &Bd,
    sql_where: &str,
    params: &[&dyn ToSql],
) -> ResultadoSpd<HashMap<i64, Vec<Envase>>> {
    let filas = todas(
        bd,
        &format!(
            "SELECT id, tratamiento_id, cn, lote, caducidad, numero_serie, unidades_restantes, estado FROM envase
      WHERE estado = 'en_uso' AND tratamiento_id IS NOT NULL {sql_where}"
        ),
        params,
        |r| {
            let estado: String = r.get("estado")?;
            Ok(Envase {
                id: r.get("id")?,
                tratamiento_id: r.get("tratamiento_id")?,
                cn: r.get("cn")?,
                lote: r.get("lote")?,
                caducidad: r.get("caducidad")?,
                numero_serie: r.get::<_, Option<String>>("numero_serie")?.filter(|s| !s.is_empty()),
                unidades_restantes: r.get("unidades_restantes")?,
                estado: estado_envase(&estado).unwrap_or(EstadoEnvase::EnUso),
                paciente_id: None,
                aparte: None,
            })
        },
    )?;
    let mut mapa: HashMap<i64, Vec<Envase>> = HashMap::new();
    for e in filas {
        mapa.entry(e.tratamiento_id).or_default().push(e);
    }
    Ok(mapa)
}

/// Cobertura de cada tratamiento dado (que se supone emblistable y vigente).
pub fn cobertura_de_tratamientos(
    bd: &Bd,
    hoy: &str,
    ids: &[i64],
) -> ResultadoSpd<HashMap<i64, CoberturaTratamiento>> {
    let pautas = cargar_pautas(bd, ids)?;
    let envases = cargar_envases_en_uso(bd, "", &[])?;
    let mut salida = HashMap::new();
    for &id in ids {
        let cajas = envases.get(&id).map(Vec::as_slice).unwrap_or(&[]);
        let versiones: Vec<Pauta> = pautas
            .get(&id)
            .map(|v| v.iter().map(pauta_a_dominio).collect())
            .unwrap_or_default();
        let dias = dias_cobertura(&versiones, cajas, hoy).unwrap_or(None);
        salida.insert(
            id,
            CoberturaTratamiento {
                dias,
                cajas: cajas.len(),
            },
        );
    }
    Ok(salida)
}

/// Cobertura por paciente: el MÍNIMO de sus tratamientos emblistables activos (la misma cifra que la ficha,
/// `CoberturaTratamiento::dias`). Un tratamiento con pauta vigente y SIN cajas cuenta 0 días: antes se saltaba y el
/// paciente salía cubierto en la lista y en «Hoy» mientras su ficha decía «Sin cobertura». `None` si ningún
/// tratamiento tiene una cifra (sin tratamientos, sin pauta vigente o sólo «si precisa»).
pub fn cobertura_por_paciente(bd: &Bd, hoy: &str) -> ResultadoSpd<HashMap<i64, Option<i64>>> {
    let trat = todas(
        bd,
        "SELECT t.id, t.paciente_id FROM tratamiento t JOIN paciente p ON p.id = t.paciente_id
      WHERE t.finalizado_en IS NULL AND t.emblistable = 1 AND p.estado IN ('activo','pausado')",
        [],
        |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?)),
    )?;
    let ids: Vec<i64> = trat.iter().map(|t| t.0).collect();
    let cob = cobertura_de_tratamientos(bd, hoy, &ids)?;
    let mut mapa: HashMap<i64, Option<i64>> = HashMap::new();
    for (id, paciente) in trat {
        let c = cob.get(&id).ok_or_else(|| interno("cobertura"))?;
        match c.dias {
            None => {
                mapa.entry(paciente).or_insert(None);
            }
            Some(d) => {
                let previo = mapa.get(&paciente).copied().flatten();
                mapa.insert(paciente, Some(previo.map_or(d, |p| p.min(d))));
            }
        }
    }
    Ok(mapa)
}
