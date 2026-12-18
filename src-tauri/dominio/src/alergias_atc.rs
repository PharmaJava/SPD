//! Alergias por GRUPO de medicamentos, con el código ATC.
//!
//! El cruce por nombre (`alergias_medicacion`) no sabe que la amoxicilina es una penicilina. Aquí la alergia del
//! paciente puede llevar además un PREFIJO ATC (por ejemplo «J01C») que elige el farmacéutico, y se compara con el
//! código ATC CONFIRMADO de cada medicamento que puede llegar al paciente.
//!
//! Reglas (CLAUDE.md):
//!  - Nada clínico se inventa: el programa NO trae listas de grupos ni equivalencias. El prefijo lo escribe el
//!    farmacéutico; el ATC del medicamento viene de CIMA (y lo confirma un farmacéutico) o se escribe a mano.
//!  - Sólo cuenta un ATC CONFIRMADO. Uno propuesto por CIMA y sin revisar no sirve ni para avisar ni para tranquilizar.
//!  - Ante la duda, se dice: si el paciente tiene alergias por grupo y un medicamento no tiene ATC confirmado (o el
//!    tratamiento no tiene ningún medicamento concreto), «no se puede comprobar».
//!
//! FUNCIÓN PURA: sin disco, red ni reloj.

use serde::{Deserialize, Serialize};

use crate::alergias_medicacion::CoincidenciaAlergia;
use crate::js::trim_js;

/// Una alergia registrada contra un grupo ATC.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AlergiaGrupoAtc {
    /// Prefijo ATC que eligió el farmacéutico («J01C»).
    pub prefijo: String,
    /// Lo que escribió el farmacéutico («Penicilinas»).
    pub descripcion: String,
}

/// Un medicamento (CN) que puede llegar al paciente por un tratamiento.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MedicamentoAtc {
    pub cn: String,
    pub nombre: String,
    /// Códigos ATC CONFIRMADOS por un farmacéutico. `None` (o vacío) = sin ATC confirmado.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub atc_confirmado: Option<Vec<String>>,
}

/// Un tratamiento con los medicamentos que puede usar (cajas en custodia y CN preferente).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TratamientoAtc {
    pub tratamiento_id: i64,
    pub nombre: String,
    pub medicamentos: Vec<MedicamentoAtc>,
}

/// Un tratamiento que no se ha podido comprobar contra las alergias por grupo, y por qué.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SinComprobarAtc {
    pub tratamiento_id: i64,
    pub nombre: String,
    pub motivo: String,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ResultadoCruceAtc {
    pub coincidencias: Vec<CoincidenciaAlergia>,
    pub sin_comprobar: Vec<SinComprobarAtc>,
    /// Alergias cuyo prefijo no es un código ATC bien formado (no se puede comprobar nada con ellas).
    pub prefijos_no_validos: Vec<String>,
}

/// Normaliza un código (o prefijo) ATC: mayúsculas, sin espacios. Devuelve `None` si no tiene la forma de uno de
/// los cinco niveles de la clasificación ATC de la OMS:
///   1: letra («J») · 2: letra + 2 cifras («J01») · 3: + letra («J01C») · 4: + letra («J01CA») · 5: + 2 cifras («J01CA04»).
/// Sólo comprueba la FORMA; no sabe si el código existe (eso no se inventa).
pub fn normalizar_codigo_atc(s: &str) -> Option<String> {
    let t: String = trim_js(s)
        .chars()
        .filter(|c| !c.is_whitespace())
        .collect::<String>()
        .to_ascii_uppercase();
    let b = t.as_bytes();
    let letra = |i: usize| b.get(i).is_some_and(u8::is_ascii_uppercase);
    let cifra = |i: usize| b.get(i).is_some_and(u8::is_ascii_digit);
    let ok = match b.len() {
        1 => letra(0),
        3 => letra(0) && cifra(1) && cifra(2),
        4 => letra(0) && cifra(1) && cifra(2) && letra(3),
        5 => letra(0) && cifra(1) && cifra(2) && letra(3) && letra(4),
        7 => letra(0) && cifra(1) && cifra(2) && letra(3) && letra(4) && cifra(5) && cifra(6),
        _ => false,
    };
    ok.then_some(t)
}

/// Lista de códigos ATC escrita a mano o guardada («J01CA04, J01CR02»). Separadores: coma, punto y coma, espacios
/// o saltos de línea. `Err` con el primero que no se entiende (no se guarda nada a medias). Sin repetidos.
pub fn leer_lista_atc(s: &str) -> Result<Vec<String>, String> {
    let mut out: Vec<String> = Vec::new();
    for parte in s.split(|c: char| c == ',' || c == ';' || c.is_whitespace()) {
        if parte.is_empty() {
            continue;
        }
        let Some(c) = normalizar_codigo_atc(parte) else {
            return Err(format!(
                "«{parte}» no es un código ATC (por ejemplo J01CA04: letra, dos cifras, dos letras y dos cifras)."
            ));
        };
        if !out.contains(&c) {
            out.push(c);
        }
    }
    Ok(out)
}

/// ¿Pertenece el código al grupo? Comparación por PREFIJO de códigos ya normalizados.
pub fn pertenece_al_grupo(codigo: &str, prefijo: &str) -> bool {
    match (
        normalizar_codigo_atc(codigo),
        normalizar_codigo_atc(prefijo),
    ) {
        (Some(c), Some(p)) => c.starts_with(&p),
        _ => false,
    }
}

/// Cruza las alergias por grupo con los medicamentos de cada tratamiento.
pub fn cruzar_alergias_grupo(
    alergias: &[AlergiaGrupoAtc],
    tratamientos: &[TratamientoAtc],
) -> ResultadoCruceAtc {
    let mut r = ResultadoCruceAtc::default();
    if alergias.is_empty() {
        return r;
    }
    let mut validas: Vec<(String, &AlergiaGrupoAtc)> = Vec::new();
    for a in alergias {
        match normalizar_codigo_atc(&a.prefijo) {
            Some(p) => validas.push((p, a)),
            None => r.prefijos_no_validos.push(format!(
                "{} (grupo «{}»)",
                trim_js(&a.descripcion),
                trim_js(&a.prefijo)
            )),
        }
    }
    for t in tratamientos {
        if t.medicamentos.is_empty() {
            r.sin_comprobar.push(SinComprobarAtc {
                tratamiento_id: t.tratamiento_id,
                nombre: t.nombre.clone(),
                motivo: "no tiene ningún medicamento concreto (CN) asignado".to_string(),
            });
            continue;
        }
        for m in &t.medicamentos {
            let codigos: Vec<String> = m
                .atc_confirmado
                .iter()
                .flatten()
                .filter_map(|c| normalizar_codigo_atc(c))
                .collect();
            if codigos.is_empty() {
                r.sin_comprobar.push(SinComprobarAtc {
                    tratamiento_id: t.tratamiento_id,
                    nombre: t.nombre.clone(),
                    motivo: format!(
                        "{} (CN {}) no tiene el código ATC confirmado",
                        m.nombre, m.cn
                    ),
                });
                continue;
            }
            for (p, a) in &validas {
                if let Some(c) = codigos.iter().find(|c| c.starts_with(p.as_str())) {
                    let alergia = format!(
                        "{} (grupo ATC {p}; {} es {c})",
                        trim_js(&a.descripcion),
                        m.nombre
                    );
                    let ya = r
                        .coincidencias
                        .iter()
                        .any(|x| x.tratamiento_id == t.tratamiento_id && x.alergia == alergia);
                    if !ya {
                        r.coincidencias.push(CoincidenciaAlergia {
                            tratamiento_id: t.tratamiento_id,
                            nombre: t.nombre.clone(),
                            alergia,
                        });
                    }
                }
            }
        }
    }
    r
}

/// Texto del aviso fuerte por grupo (las mismas palabras «posible alergia» que el cruce por nombre).
pub fn texto_posible_alergia_grupo(c: &CoincidenciaAlergia) -> String {
    format!(
        "Posible alergia: {} pertenece al grupo de la alergia registrada «{}». Un farmacéutico debe confirmar que se puede preparar.",
        c.nombre, c.alergia
    )
}

/// Texto del aviso «no se puede comprobar» (de seguridad: la interfaz no deja ocultarlo).
pub fn texto_no_comprobable(s: &SinComprobarAtc) -> String {
    format!(
        "No se puede comprobar si {} pertenece a un grupo al que el paciente es alérgico: {}. Confirma su código ATC en la ficha del medicamento o revísalo a mano.",
        s.nombre, s.motivo
    )
}

/// Texto del aviso por una alergia con un prefijo mal escrito.
pub fn texto_prefijo_no_valido(p: &str) -> String {
    format!(
        "La alergia {p} tiene un grupo ATC que no se entiende: con ella no se puede comprobar nada. Corrígela en los datos de salud del paciente."
    )
}
