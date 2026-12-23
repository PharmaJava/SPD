//! Blísteres YA HECHOS (preparados, validados o entregados) que un cambio de tratamiento deja mal: la pauta cambia, se
//! añade un medicamento nuevo o se finaliza uno. El blíster físico no se entera del cambio: hay que decirlo.
//!
//! REGLAS (seguridad del paciente primero):
//!  - Cuenta todo blíster que cubra algún día desde la fecha del cambio.
//!  - Si lleva el medicamento, sigue llevando lo de antes. Si no lo lleva y la pauta nueva pide tomas en sus días, le
//!    falta. Los dos casos se avisan; no se toca nada en silencio.
//!  - Una pauta nueva que no tiene ninguna toma en los días del blíster (empieza después, o es de los lunes y el
//!    blíster no tiene lunes) no lo deja mal: no se avisa.
//!  - Ante la duda (una pauta que no se puede calcular), se avisa.
//!
//! FUNCIONES PURAS: sin disco, red ni reloj. Fechas ISO, comparables como texto.

use crate::calendario_pauta::tomas_del_periodo;
use crate::indicaciones::fecha_es;
use crate::tipos::{PatronPauta, Pauta};

/// Un blíster preparado, validado o entregado del paciente.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BlisterHecho {
    pub id_publico: String,
    pub estado: String,
    pub fecha_inicio: String,
    pub fecha_fin: String,
    /// Lleva el tratamiento: dentro, o anotado como medicación aparte.
    pub lo_lleva: bool,
}

/// Lo que se ha hecho con el tratamiento.
#[derive(Debug, Clone, Copy)]
pub enum CambioTratamiento<'a> {
    /// Se acaba de añadir (todavía sin pauta), hoy.
    Nuevo { hoy: &'a str },
    /// Se ha guardado una pauta: la primera o una que sustituye a otra.
    Pauta(&'a Pauta),
    /// Se ha finalizado, hoy.
    Fin { hoy: &'a str },
}

/// Blíster afectado (posición en la lista) y lo que hay que decir.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Afectado {
    pub indice: usize,
    pub aviso: String,
}

/// ¿La pauta pide algo en los días de ese blíster desde que empieza?
fn pide_algo(p: &Pauta, b: &BlisterHecho) -> bool {
    let desde = p.vigente_desde.as_str().max(b.fecha_inicio.as_str());
    let hasta = match p.vigente_hasta.as_deref() {
        Some(h) => h.min(b.fecha_fin.as_str()),
        None => b.fecha_fin.as_str(),
    };
    if hasta < desde {
        return false;
    }
    if p.patron == PatronPauta::SiPrecisa {
        return true; // no tiene tomas, pero tiene que salir en la etiqueta y en la hoja
    }
    tomas_del_periodo(p, desde, hasta).map_or(true, |t| !t.is_empty())
}

/// Blísteres hechos que el cambio deja mal, con su aviso. `aparte`: el tratamiento no va en el blíster.
pub fn blisteres_afectados(
    hechos: &[BlisterHecho],
    cambio: CambioTratamiento,
    aparte: bool,
) -> Vec<Afectado> {
    let desde = match cambio {
        CambioTratamiento::Nuevo { hoy } | CambioTratamiento::Fin { hoy } => hoy,
        CambioTratamiento::Pauta(p) => p.vigente_desde.as_str(),
    };
    // Lo que es «si precisa» tampoco va dentro: lo que le falta al blíster es decirlo en la etiqueta y en la hoja.
    let aparte = aparte
        || matches!(cambio, CambioTratamiento::Pauta(p) if p.patron == PatronPauta::SiPrecisa);
    hechos
        .iter()
        .enumerate()
        .filter(|(_, b)| b.fecha_fin.as_str() >= desde)
        .filter_map(|(indice, b)| {
            let blister = format!(
                "{} ({}), del {} al {},",
                b.id_publico.chars().take(8).collect::<String>(),
                b.estado,
                fecha_es(&b.fecha_inicio),
                fecha_es(&b.fecha_fin)
            );
            let falta = if aparte {
                format!("La etiqueta y la hoja del blíster {blister} no dicen este medicamento: rehazlo o da instrucciones al paciente.")
            } else {
                format!("El blíster {blister} NO lleva este medicamento: rehazlo o da instrucciones al paciente.")
            };
            let aviso = match (cambio, b.lo_lleva) {
                (CambioTratamiento::Pauta(_), true) => format!("El blíster {blister} contiene la pauta anterior en las fechas afectadas: rehazlo o da instrucciones al paciente."),
                (CambioTratamiento::Fin { .. }, true) => format!("El blíster {blister} todavía contiene este medicamento: rehazlo o indica al paciente que no lo tome."),
                (CambioTratamiento::Pauta(p), false) if pide_algo(p, b) => falta,
                (CambioTratamiento::Nuevo { .. }, false) => falta,
                _ => return None,
            };
            Some(Afectado { indice, aviso })
        })
        .collect()
}
