//! ¿Sigue siendo este blíster lo que toca? Lo guardado al prepararlo frente a la pauta de AHORA.
//!
//! La regla es del dominio (`spd_dominio::vigencia_blister`): aquí sólo se leen los datos. La usan los tres sitios donde
//! un blíster ya hecho puede haberse quedado viejo, para que no haya dos respuestas distintas:
//!  - al abrir «Validar» (`ciclo::cargado_de`) y al validar (`ciclo::validar_preparacion`);
//!  - al entregar, de uno en uno o por lotes (`entrega::comprobar_entregable`);
//!  - en la fila de la residencia (`residencia::fila_de`).

use serde_json::Value;
use spd_dominio::preparacion::CodigoBloqueo;
use spd_dominio::tipos::MomentoToma;
use spd_dominio::vigencia_blister::{
    comparar_pautas, tomas_a_comparar, CambioPauta, Destino, PautaDeMedicamento, TomaPauta,
};

use super::carga::{leer_momentos, nombre_de, Cargado};
use super::util::*;
use crate::bd::Bd;
use crate::clinica::comun::sumar_dias;
use crate::error::ResultadoSpd;

/// Lo que ha cambiado desde que se preparó.
#[derive(Debug, Clone, Default)]
pub struct Contraste {
    pub cambios: Vec<CambioPauta>,
    /// La pauta de hoy no se puede calcular (sin pauta, pauta mal definida…): no se sabe si coincide.
    pub no_comprobable: Option<String>,
}

impl Contraste {
    pub fn coincide(&self) -> bool {
        self.cambios.is_empty() && self.no_comprobable.is_none()
    }
    /// Los cambios en una frase detrás de otra (vacío si coincide).
    pub fn texto(&self) -> String {
        self.no_comprobable
            .iter()
            .map(String::as_str)
            .chain(self.cambios.iter().map(|c| c.texto.as_str()))
            .collect::<Vec<_>>()
            .join(" ")
    }
}

fn o_numero(nombre: &str, id: i64) -> String {
    if trim(nombre).is_empty() {
        format!("tratamiento {id}")
    } else {
        nombre.to_string()
    }
}

fn trim(s: &str) -> &str {
    spd_dominio::js::trim_js(s)
}

/// Lo que manda la pauta de hoy en el periodo de la evaluación `c`. Un medicamento omitido en este blíster no sale: no
/// llevarlo es una decisión registrada, no un cambio de pauta. `Err` con el texto si algo no se puede calcular.
pub fn pautas_de_hoy(
    c: &Cargado,
    desde: &str,
    dias: i64,
) -> ResultadoSpd<Result<Vec<PautaDeMedicamento>, String>> {
    const NO_SE_SABE: [CodigoBloqueo; 4] = [
        CodigoBloqueo::PautaInvalida,
        CodigoBloqueo::PeriodoInvalido,
        CodigoBloqueo::TratamientoRepetido,
        CodigoBloqueo::ErrorInterno,
    ];
    let problemas: Vec<String> = c
        .res
        .bloqueos
        .iter()
        .filter(|b| NO_SE_SABE.contains(&b.codigo))
        .map(|b| b.texto.clone())
        .collect();
    if !problemas.is_empty() {
        return Ok(Err(problemas.join(" ")));
    }
    let lista_dias = (0..dias)
        .map(|i| sumar_dias(desde, i))
        .collect::<ResultadoSpd<Vec<String>>>()?;
    let hasta = lista_dias
        .last()
        .cloned()
        .unwrap_or_else(|| desde.to_string());
    let nombre = |id: i64| o_numero(c.aux.trat(id).map(|t| t.nombre.as_str()).unwrap_or(""), id);
    let mut out: Vec<PautaDeMedicamento> = Vec::new();
    for t in &c.res.tomas {
        let toma = TomaPauta {
            fecha: t.fecha.clone(),
            momento_id: t.momento_id,
            unidades: t.unidades,
            si_precisa: false,
        };
        anadir_toma(
            &mut out,
            t.tratamiento_id,
            || nombre(t.tratamiento_id),
            toma,
        );
    }
    for a in &c.res.aparte {
        let versiones = c
            .aux
            .trat(a.tratamiento_id)
            .map(|t| t.versiones.as_slice())
            .unwrap_or(&[]);
        let mut tomas = match tomas_a_comparar(versiones, desde, &hasta, &lista_dias) {
            Ok(t) => t,
            Err(e) => return Ok(Err(format!("{}: {e}", nombre(a.tratamiento_id)))),
        };
        if a.ademanda == Some(true) {
            // Lo demás de este medicamento va dentro del blíster: aparte sólo está lo «si precisa».
            tomas.retain(|t| t.si_precisa);
        }
        out.push(PautaDeMedicamento {
            tratamiento_id: a.tratamiento_id,
            nombre: nombre(a.tratamiento_id),
            destino: Destino::Aparte,
            tomas: Some(tomas),
        });
    }
    Ok(Ok(out))
}

fn anadir_toma(
    out: &mut Vec<PautaDeMedicamento>,
    id: i64,
    nombre: impl Fn() -> String,
    toma: TomaPauta,
) {
    let i = out
        .iter()
        .position(|p| p.destino == Destino::Blister && p.tratamiento_id == id)
        .unwrap_or_else(|| {
            out.push(PautaDeMedicamento {
                tratamiento_id: id,
                nombre: nombre(),
                destino: Destino::Blister,
                tomas: Some(Vec::new()),
            });
            out.len() - 1
        });
    if let Some(t) = &mut out[i].tomas {
        t.push(toma);
    }
}

/// Guarda con qué pauta se prepara (nombre de cada medicamento y tomas de lo «aparte»), junto a las líneas. Sustituye
/// lo que hubiera del mismo borrador.
pub fn guardar_pauta_preparada(bd: &Bd, preparacion_id: i64, c: &Cargado) -> ResultadoSpd<()> {
    let e = c
        .aux
        .entrada
        .as_ref()
        .ok_or_else(|| interno("Falta el periodo del blíster que se guarda."))?;
    // Si no se puede calcular, el propio reparto ya está bloqueado: no se llega a guardar nada.
    let pautas = pautas_de_hoy(c, &e.desde, e.dias as i64)?.map_err(interno)?;
    for p in pautas {
        let aparte = p.destino == Destino::Aparte;
        let tomas = if aparte {
            Some(serde_json::to_string(&p.tomas).map_err(|e| interno(e.to_string()))?)
        } else {
            None // están en preparacion_linea
        };
        bd.run(
            "INSERT INTO preparacion_pauta(preparacion_id, tratamiento_id, destino, nombre, tomas) VALUES (?,?,?,?,?)",
            rusqlite::params![
                preparacion_id,
                p.tratamiento_id,
                if aparte { "aparte" } else { "blister" },
                p.nombre,
                tomas
            ],
        )?;
    }
    Ok(())
}

/// Con qué pauta se preparó el blíster: las tomas salen de sus líneas (sumando las cajas de cada toma) y lo «aparte»,
/// de lo guardado. En un blíster anterior a la versión 9 del esquema no consta ni el nombre ni la pauta de lo «aparte»:
/// se toma el nombre de ahora y sólo se compara si el medicamento sigue estando.
pub fn pautas_preparadas(bd: &Bd, preparacion_id: i64) -> ResultadoSpd<Vec<PautaDeMedicamento>> {
    let guardadas = todas(
        bd,
        "SELECT tratamiento_id, destino, nombre, tomas FROM preparacion_pauta WHERE preparacion_id = ?",
        [preparacion_id],
    )?;
    let guardada = |id: i64, destino: &str| {
        guardadas.iter().find(|g| {
            js_num(campo(g, "tratamiento_id")) as i64 == id
                && campo(g, "destino").as_str() == Some(destino)
        })
    };
    let nombre = |f: &R, id: i64, destino: &str| {
        guardada(id, destino).map_or_else(
            || o_numero(&nombre_de(f), id),
            |g| js_texto(campo(g, "nombre")),
        )
    };
    let mut out: Vec<PautaDeMedicamento> = Vec::new();
    for l in todas(
        bd,
        "SELECT l.tratamiento_id, l.fecha, l.momento_id, l.unidades, t.principio_activo, t.dosis_texto
           FROM preparacion_linea l JOIN tratamiento t ON t.id = l.tratamiento_id WHERE l.preparacion_id = ? ORDER BY l.id",
        [preparacion_id],
    )? {
        let id = js_num(campo(&l, "tratamiento_id")) as i64;
        let toma = TomaPauta {
            fecha: js_texto(campo(&l, "fecha")),
            momento_id: js_num(campo(&l, "momento_id")) as i64,
            unidades: js_num(campo(&l, "unidades")),
            si_precisa: false,
        };
        anadir_toma(&mut out, id, || nombre(&l, id, "blister"), toma);
    }
    for a in todas(
        bd,
        "SELECT a.tratamiento_id, t.principio_activo, t.dosis_texto
           FROM preparacion_aparte a JOIN tratamiento t ON t.id = a.tratamiento_id WHERE a.preparacion_id = ? ORDER BY a.tratamiento_id",
        [preparacion_id],
    )? {
        let id = js_num(campo(&a, "tratamiento_id")) as i64;
        let tomas = match guardada(id, "aparte").map(|g| campo(g, "tomas")) {
            Some(Value::String(s)) => serde_json::from_str(s)
                .map_err(|e| interno(format!("La pauta guardada del blíster no se entiende: {e}")))?,
            _ => None,
        };
        out.push(PautaDeMedicamento {
            tratamiento_id: id,
            nombre: nombre(&a, id, "aparte"),
            destino: Destino::Aparte,
            tomas,
        });
    }
    Ok(out)
}

/// Lo preparado en `prep` frente a la evaluación `c`, hecha con los datos de AHORA y los cambios (omisiones y
/// sustituciones) de ese mismo blíster.
pub fn contrastar(bd: &Bd, prep: &R, c: &Cargado) -> ResultadoSpd<Contraste> {
    let desde = js_texto(campo(prep, "fecha_inicio"));
    let dias = dias_entre(&desde, &js_texto(campo(prep, "fecha_fin"))) as i64 + 1;
    let hoy = match pautas_de_hoy(c, &desde, dias)? {
        Ok(p) => p,
        Err(texto) => {
            return Ok(Contraste {
                cambios: Vec::new(),
                no_comprobable: Some(texto),
            })
        }
    };
    let preparada = pautas_preparadas(bd, js_num(campo(prep, "id")) as i64)?;
    let momentos = leer_momentos(bd, false)?;
    Ok(Contraste {
        cambios: comparar_pautas(&preparada, &hoy, &|id| nombre_momento(&momentos, id)),
        no_comprobable: None,
    })
}

pub fn nombre_momento(momentos: &[MomentoToma], id: i64) -> String {
    momentos
        .iter()
        .find(|m| m.id == id)
        .map_or_else(|| format!("momento {id}"), |m| m.nombre.clone())
}
