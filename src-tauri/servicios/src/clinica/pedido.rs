//! «Qué cajas pedir»: lo que hace falta para cubrir los próximos N días con las pautas activas y las cajas en custodia.
//!
//! Una sola fuente de verdad: las pautas y las cajas se cargan con lo mismo que la cobertura (`cargar_pautas`,
//! `cargar_envases_en_uso`), la cobertura de cada tratamiento es la de `cobertura_de_tratamientos`
//! ([`CoberturaTratamiento`]) y lo que falta lo calcula el dominio (`spd_dominio::pedido`) con el mismo criterio. Si
//! las dos cuentas no cuadran (la cobertura dice que llega y el pedido que falta, o al revés) el tratamiento NO se
//! lista como pedido: va a «revisar a mano». Ante la duda, se dice.
//!
//! Es una LISTA para el farmacéutico: no se pide nada a nadie ni se escribe nada en la base.
//!
//! DECISIONES PENDIENTES DEL FARMACÉUTICO (anotadas, no tomadas): N por defecto 14 días; sólo pacientes «activos»
//! (los «en pausa» se cuentan en un aviso); de la medicación «aparte» se dice que hay que mirarla, sin calcular cajas (sus
//! unidades pueden ser inhalaciones o ml, y las cajas que ya tiene el paciente no se descuentan); las cajas aproximadas se cuentan por
//! paciente (cada paciente tiene sus cajas en custodia) y se suman.

use std::collections::BTreeMap;

use spd_dominio::pedido::{
    cajas_aproximadas, csv_pedido, dias_pedido_valido, necesidad_tratamiento, FilaCsvPedido,
    ResultadoNecesidad, DIAS_PEDIDO_MAX, DIAS_PEDIDO_MIN,
};
use spd_dominio::tipos::Pauta;

use super::cobertura::{cargar_envases_en_uso, cobertura_de_tratamientos, CoberturaTratamiento};
use super::comun::*;
use super::pautas::{cargar_pautas, pauta_a_dominio};
use crate::contexto::Contexto;
use crate::contrato::{LineaPedido, LineaPedidoPaciente, PedidoSemanal, RevisarPedido};
use crate::error::ResultadoSpd;
use crate::sistema::ajustes::leer_ajustes;

struct Fila {
    id: i64,
    paciente_id: i64,
    paciente: String,
    principio_activo: String,
    dosis: Option<String>,
    cn_preferente: Option<String>,
    emblistable: bool,
    med_nombre: Option<String>,
    med_unidades: Option<f64>,
}

fn nombre_tratamiento(f: &Fila) -> String {
    match f.dosis.as_deref().filter(|d| !d.trim().is_empty()) {
        Some(d) => format!("{} {}", f.principio_activo, d.trim()),
        None => f.principio_activo.clone(),
    }
}

pub fn necesidades_pedido(ctx: &dyn Contexto, dias: Option<f64>) -> ResultadoSpd<PedidoSemanal> {
    exigir_sesion(ctx)?;
    let bd = bd(ctx)?;
    let dias = match dias {
        Some(d) => d,
        None => leer_ajustes(bd)?.dias_pedido,
    };
    if !dias_pedido_valido(dias) {
        return Err(invalido(format!(
            "Los días que tiene que cubrir la lista deben ser un número entero entre {DIAS_PEDIDO_MIN} y {DIAS_PEDIDO_MAX}."
        )));
    }
    let n = dias as i64;
    let hoy = hoy_iso(ctx);
    let hasta = sumar_dias(&hoy, n - 1)?;

    let filas = todas(
        bd,
        "SELECT t.id, t.paciente_id, t.principio_activo, t.dosis_texto, t.cn_preferente, t.emblistable,
                p.nombre, p.apellido1, p.apellido2, m.nombre AS med_nombre, m.unidades_envase
           FROM tratamiento t JOIN paciente p ON p.id = t.paciente_id
           LEFT JOIN medicamento m ON m.cn = t.cn_preferente
          WHERE t.finalizado_en IS NULL AND p.estado = 'activo'
          ORDER BY p.apellido1 COLLATE NOCASE, p.apellido2 COLLATE NOCASE, p.nombre COLLATE NOCASE, t.id",
        [],
        |r| {
            let partes: Vec<Option<String>> = vec![r.get(6)?, r.get(7)?, r.get(8)?];
            Ok(Fila {
                id: r.get(0)?,
                paciente_id: r.get(1)?,
                principio_activo: r.get(2)?,
                dosis: r.get(3)?,
                cn_preferente: r.get::<_, Option<String>>(4)?.filter(|c| !c.is_empty()),
                emblistable: r.get::<_, i64>(5)? != 0,
                paciente: partes
                    .into_iter()
                    .flatten()
                    .filter(|s| !s.trim().is_empty())
                    .collect::<Vec<_>>()
                    .join(" "),
                med_nombre: r.get(9)?,
                med_unidades: r.get(10)?,
            })
        },
    )?;
    let ids: Vec<i64> = filas.iter().map(|f| f.id).collect();
    let cobertura = cobertura_de_tratamientos(bd, &hoy, &ids)?;
    let pautas = cargar_pautas(bd, &ids)?;
    let envases = cargar_envases_en_uso(bd, "", &[])?;

    // Agrupado por medicamento: clave = CN, o «pa:» + principio activo y dosis si el tratamiento no tiene CN preferente.
    let mut lineas: BTreeMap<String, LineaPedido> = BTreeMap::new();
    let mut revisar: Vec<RevisarPedido> = Vec::new();
    for f in &filas {
        let tratamiento = nombre_tratamiento(f);
        let mut a_mano = |motivo: String| {
            revisar.push(RevisarPedido {
                paciente_id: f.paciente_id,
                paciente: f.paciente.clone(),
                tratamiento_id: f.id,
                tratamiento: tratamiento.clone(),
                motivo,
            })
        };
        let versiones: Vec<Pauta> = pautas
            .get(&f.id)
            .map(|v| v.iter().map(pauta_a_dominio).collect())
            .unwrap_or_default();
        let cajas = envases.get(&f.id).map(Vec::as_slice).unwrap_or(&[]);
        let cob = cobertura
            .get(&f.id)
            .copied()
            .unwrap_or(CoberturaTratamiento {
                dias: None,
                cajas: 0,
            });
        let nec = match necesidad_tratamiento(&versiones, cajas, &hoy, n) {
            Err(e) => {
                a_mano(format!("No se ha podido calcular ({e})."));
                continue;
            }
            Ok(ResultadoNecesidad::SinPauta) => continue,
            Ok(ResultadoNecesidad::SiPrecisa) => {
                a_mano(
                    "Pauta «si precisa»: no se calcula. Decide a mano si hace falta caja."
                        .to_string(),
                );
                continue;
            }
            Ok(ResultadoNecesidad::Calculada(x)) => x,
        };
        if let Some(d) = cob.dias {
            if (d >= n) != (nec.faltan == 0.0) {
                a_mano(format!(
                    "La cobertura ({d} días) y lo que falta ({} unidades) no cuadran: revísalo a mano.",
                    num_js(nec.faltan)
                ));
                continue;
            }
        }
        if nec.faltan == 0.0 {
            continue;
        }
        // «2 inhalaciones al día» no son 2 unidades de una caja de 1 inhalador: la cuenta saldría disparatada.
        if !f.emblistable {
            a_mano(
                "Va aparte: no se calcula cuántas cajas. Decide a mano si le hace falta otra."
                    .to_string(),
            );
            continue;
        }
        let (clave, cn, nombre, ud) = match &f.cn_preferente {
            Some(cn) => (
                cn.clone(),
                Some(cn.clone()),
                f.med_nombre.clone().unwrap_or_else(|| format!("CN {cn}")),
                f.med_unidades,
            ),
            None => (
                format!("pa:{}", tratamiento.to_lowercase()),
                None,
                format!("{tratamiento} (sin medicamento preferente: elige la presentación)"),
                None,
            ),
        };
        let cajas_aprox = cajas_aproximadas(nec.faltan, ud);
        let linea = lineas.entry(clave).or_insert_with(|| LineaPedido {
            cn,
            nombre,
            unidades_envase: ud,
            unidades_faltan: 0.0,
            cajas_aprox: Some(0),
            pacientes: Vec::new(),
        });
        linea.unidades_faltan += nec.faltan;
        linea.cajas_aprox = match (linea.cajas_aprox, cajas_aprox) {
            (Some(a), Some(b)) => Some(a + b),
            _ => None,
        };
        linea.pacientes.push(LineaPedidoPaciente {
            paciente_id: f.paciente_id,
            paciente: f.paciente.clone(),
            tratamiento_id: f.id,
            tratamiento: tratamiento.clone(),
            aparte: !f.emblistable,
            unidades_necesarias: nec.necesarias,
            unidades_cubiertas: nec.cubiertas,
            unidades_faltan: nec.faltan,
            unidades_caducan_sin_usar: nec.caducan_sin_usar,
            cobertura_dias: cob.dias,
            cajas_en_uso: cob.cajas,
            cajas_aprox,
        });
    }
    let mut medicamentos: Vec<LineaPedido> = lineas.into_values().collect();
    medicamentos.sort_by(|a, b| {
        a.nombre
            .to_lowercase()
            .cmp(&b.nombre.to_lowercase())
            .then(a.cn.cmp(&b.cn))
    });

    let mut avisos = Vec::new();
    let pausados: i64 = bd.query_row(
        "SELECT count(DISTINCT p.id) FROM paciente p JOIN tratamiento t ON t.paciente_id = p.id
          WHERE p.estado = 'pausado' AND t.finalizado_en IS NULL",
        [],
        |r| r.get(0),
    )?;
    if pausados > 0 {
        avisos.push(format!(
            "{pausados} paciente{} en pausa no se {} en la lista: si vuelven en estos días, revísalos a mano.",
            if pausados == 1 { "" } else { "s" },
            if pausados == 1 { "incluye" } else { "incluyen" }
        ));
    }
    if medicamentos.iter().any(|l| l.cajas_aprox.is_none()) {
        avisos.push("De algún medicamento no se conoce cuántas unidades trae la caja: no se dice cuántas cajas. Complétalo en su ficha.".to_string());
    }
    let csv = csv_pedido(
        &medicamentos
            .iter()
            .map(|l| FilaCsvPedido {
                cn: l.cn.clone(),
                nombre: l.nombre.clone(),
                unidades_faltan: l.unidades_faltan,
                unidades_envase: l.unidades_envase,
                cajas_aprox: l.cajas_aprox,
            })
            .collect::<Vec<_>>(),
    );
    Ok(PedidoSemanal {
        hoy,
        dias,
        hasta,
        medicamentos,
        revisar_a_mano: revisar,
        avisos,
        csv,
    })
}
