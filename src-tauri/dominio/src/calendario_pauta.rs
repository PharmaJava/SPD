//! Port de `src/dominio/calendario-pauta.ts`.
//!
//! Calendario de una pauta: qué días toca toma y cuántas unidades.
//!
//! FUNCIONES PURAS. Fechas ISO AAAA-MM-DD, aritmética en UTC (el cambio de hora no afecta: se trabaja con
//! números de día, no con horas).
//!
//! Decisiones (las mismas que en el TS):
//!   - cada_n_dias y ciclo se extienden también HACIA ATRÁS desde la ancla (la pauta es periódica); lo que
//!     limita es vigenteDesde/vigenteHasta.
//!   - cada_n_dias y ciclo EXIGEN fechaAncla (validar_pauta): nunca se deduce.
//!   - si_precisa NUNCA toca: no va al blíster.
//!   - Una pauta mal configurada devuelve `Err` en dia_toca/tomas_del_periodo: nunca se adivina (regla 1).
//!
//! Detalles de exactitud con el TS:
//!   - Una fecha con año 0000-0099 NO es válida: `Date.UTC` lleva esos años a 1900-1999 y la comprobación
//!     de vuelta la rechaza. Aquí se rechaza igual.
//!   - Las reglas de periodicidad (`modulo`) se calculan en `f64`, como en JS, para que un `cadaNDias`
//!     enorme dé exactamente el mismo resultado.

use crate::tipos::{PatronPauta, Pauta, TomaDia};
use chrono::{Datelike, NaiveDate};

/// Tope defensivo de días por consulta.
pub const MAX_DIAS_PERIODO: i64 = 366;

/// Más de tantas unidades (comprimidos…) en UNA toma es casi seguro un error al teclear («1000» por «1»).
pub const MAX_UNIDADES_POR_TOMA: f64 = 10.0;

/// 9999-12-31: más allá `toISOString` da fechas de seis cifras.
const MAX_DIA: i64 = 2_932_896;

const VENTANA_CONTINUIDAD: i64 = 400;

fn epoca() -> NaiveDate {
    NaiveDate::from_ymd_opt(1970, 1, 1).expect("1970-01-01 existe")
}

/// Lee `AAAA-MM-DD` con dígitos ASCII (el `\d` de JS sin bandera `u`). Devuelve (año, mes, día) sin validar.
pub(crate) fn partes_fecha(fecha: &str) -> Option<(i32, u32, u32)> {
    let b = fecha.as_bytes();
    if b.len() != 10 || b[4] != b'-' || b[7] != b'-' {
        return None;
    }
    let digitos = |r: std::ops::Range<usize>| -> Option<u32> {
        let mut v = 0u32;
        for &c in &b[r] {
            if !c.is_ascii_digit() {
                return None;
            }
            v = v * 10 + u32::from(c - b'0');
        }
        Some(v)
    };
    let a = digitos(0..4)?;
    let m = digitos(5..7)?;
    let d = digitos(8..10)?;
    Some((a as i32, m, d))
}

/// Número de día (desde 1970-01-01 UTC) o None si la fecha no es válida.
fn numero_dia(fecha: &str) -> Option<i64> {
    let (a, m, d) = partes_fecha(fecha)?;
    // Date.UTC(0..99, …) es 1900..1999: la comprobación de vuelta del TS lo rechaza.
    if a < 100 {
        return None;
    }
    let f = NaiveDate::from_ymd_opt(a, m, d)?;
    Some((f - epoca()).num_days())
}

fn exigir_dia(fecha: &str, que: &str) -> Result<i64, String> {
    numero_dia(fecha).ok_or_else(|| format!("{que} no es una fecha válida AAAA-MM-DD: {fecha}"))
}

/// Como `Date.prototype.toISOString().slice(0, 10)` para un número de día.
fn iso_de_dia(n: i64) -> String {
    let f = epoca() + chrono::Duration::days(n);
    let (a, m, d) = (f.year(), f.month(), f.day());
    if a < 0 {
        format!("-{:06}-{m:02}-{d:02}", -a)
    } else if a > 9999 {
        format!("+{a:06}-{m:02}-{d:02}")
    } else {
        format!("{a:04}-{m:02}-{d:02}")
    }
}

fn dia_iso(n: i64) -> Result<String, String> {
    if n > MAX_DIA {
        return Err("El periodo se sale del año 9999.".to_string()); // 9999-12-31
    }
    Ok(iso_de_dia(n))
}

/// 1 = lunes … 7 = domingo.
fn dia_semana(n: i64) -> f64 {
    let d = (n + 4).rem_euclid(7); // 1970-01-01 fue jueves; 0 = domingo
    if d == 0 {
        7.0
    } else {
        d as f64
    }
}

/// `((a % b) + b) % b` en coma flotante, igual que en JS.
fn modulo(a: f64, b: f64) -> f64 {
    ((a % b) + b) % b
}

fn es_entero(x: f64) -> bool {
    x.is_finite() && x.fract() == 0.0
}

fn es_entero_positivo(x: Option<f64>) -> bool {
    matches!(x, Some(v) if es_entero(v) && v >= 1.0)
}

/// `String(numero)` de JS para los números que acaban en un mensaje.
fn num_js(x: f64) -> String {
    if x.is_nan() {
        return "NaN".to_string();
    }
    if x.is_infinite() {
        return if x > 0.0 { "Infinity" } else { "-Infinity" }.to_string();
    }
    if x == 0.0 {
        return "0".to_string();
    }
    let abs = x.abs();
    if (1e-6..1e21).contains(&abs) {
        format!("{x}")
    } else {
        let s = format!("{x:e}");
        match s.split_once('e') {
            Some((m, e)) if !e.starts_with('-') => format!("{m}e+{e}"),
            _ => s,
        }
    }
}

fn ancla_de(pauta: &Pauta) -> Result<i64, String> {
    // Sin ancla NO se adivina (antes se usaba vigenteDesde y una versión nueva desplazaba la fase).
    match &pauta.fecha_ancla {
        None => Err(
            "Pauta cada_n_dias/ciclo sin fechaAncla: la fase de la pauta no está fijada"
                .to_string(),
        ),
        Some(a) => exigir_dia(a, "La fecha ancla"),
    }
}

/// ¿Toca toma ese día? `Err` si el patrón está mal configurado.
pub fn dia_toca(pauta: &Pauta, fecha: &str) -> Result<bool, String> {
    let n = exigir_dia(fecha, "La fecha")?;
    let desde = exigir_dia(&pauta.vigente_desde, "vigenteDesde")?;
    if n < desde {
        return Ok(false);
    }
    if let Some(vh) = &pauta.vigente_hasta {
        let hasta = exigir_dia(vh, "vigenteHasta")?;
        if n > hasta {
            return Ok(false);
        }
    }
    match pauta.patron {
        PatronPauta::Diario => Ok(true),
        PatronPauta::DiasSemana => {
            let ds = match &pauta.dias_semana {
                Some(ds) if !ds.is_empty() => ds,
                _ => return Err("Pauta dias_semana sin diasSemana".to_string()),
            };
            if ds
                .iter()
                .any(|&x| !es_entero(x) || !(1.0..=7.0).contains(&x))
            {
                return Err(
                    "diasSemana debe contener enteros de 1 (lunes) a 7 (domingo)".to_string(),
                );
            }
            let hoy = dia_semana(n);
            Ok(ds.contains(&hoy))
        }
        PatronPauta::CadaNDias => {
            if !es_entero_positivo(pauta.cada_n_dias) {
                return Err("Pauta cada_n_dias sin cadaNDias >= 1".to_string());
            }
            let cada = pauta.cada_n_dias.unwrap_or_default();
            let ancla = ancla_de(pauta)?;
            Ok(modulo((n - ancla) as f64, cada) == 0.0)
        }
        PatronPauta::Ciclo => {
            if !es_entero_positivo(pauta.ciclo_on) {
                return Err("Pauta ciclo sin cicloOn >= 1".to_string());
            }
            let on = pauta.ciclo_on.unwrap_or_default();
            let off = match pauta.ciclo_off {
                Some(off) if es_entero(off) && off >= 0.0 => off,
                _ => return Err("Pauta ciclo sin cicloOff >= 0".to_string()),
            };
            let ancla = ancla_de(pauta)?;
            Ok(modulo((n - ancla) as f64, on + off) < on)
        }
        PatronPauta::SiPrecisa => Ok(false),
    }
}

/// Todas las tomas del rango inclusive, ordenadas por fecha y momentoId.
pub fn tomas_del_periodo(pauta: &Pauta, desde: &str, hasta: &str) -> Result<Vec<TomaDia>, String> {
    let d = exigir_dia(desde, "desde")?;
    let h = exigir_dia(hasta, "hasta")?;
    if h < d {
        return Err(format!("Rango invertido: {desde} es posterior a {hasta}"));
    }
    if h - d + 1 > MAX_DIAS_PERIODO {
        return Err(format!(
            "El periodo supera el máximo de {MAX_DIAS_PERIODO} días ({})",
            h - d + 1
        ));
    }
    let errores = validar_pauta(pauta);
    if !errores.is_empty() {
        return Err(format!("Pauta no válida: {}", errores.join("; ")));
    }
    let mut dosis = pauta.dosis.clone();
    dosis.sort_by_key(|x| x.momento_id); // estable, como Array.prototype.sort
    let mut tomas = Vec::new();
    for n in d..=h {
        let iso = dia_iso(n)?;
        if !dia_toca(pauta, &iso)? {
            continue;
        }
        for x in &dosis {
            tomas.push(TomaDia {
                fecha: iso.clone(),
                momento_id: x.momento_id,
                unidades: x.unidades,
            });
        }
    }
    Ok(tomas)
}

/// Errores de configuración de la pauta. Vacía si es válida.
pub fn validar_pauta(pauta: &Pauta) -> Vec<String> {
    let mut e: Vec<String> = Vec::new();
    let desde = numero_dia(&pauta.vigente_desde);
    if desde.is_none() {
        e.push("vigenteDesde no es una fecha válida".to_string());
    }
    if let Some(vh) = &pauta.vigente_hasta {
        match numero_dia(vh) {
            None => e.push("vigenteHasta no es una fecha válida".to_string()),
            Some(hasta) => {
                if matches!(desde, Some(d) if hasta < d) {
                    e.push("vigenteHasta es anterior a vigenteDesde".to_string());
                }
            }
        }
    }
    if let Some(a) = &pauta.fecha_ancla {
        if numero_dia(a).is_none() {
            e.push("fechaAncla no es una fecha válida".to_string());
        }
    }
    match pauta.patron {
        PatronPauta::Diario | PatronPauta::SiPrecisa => {}
        PatronPauta::DiasSemana => match &pauta.dias_semana {
            None => e.push("dias_semana requiere diasSemana".to_string()),
            Some(ds) if ds.is_empty() => e.push("dias_semana requiere diasSemana".to_string()),
            Some(ds) => {
                if ds
                    .iter()
                    .any(|&x| !es_entero(x) || !(1.0..=7.0).contains(&x))
                {
                    e.push("diasSemana debe ir de 1 (lunes) a 7 (domingo)".to_string());
                } else {
                    // Aquí todos son enteros 1..7: el Set de JS equivale a comparar enteros.
                    let mut vistos = [false; 8];
                    let mut repetido = false;
                    for &x in ds {
                        let i = x as usize;
                        repetido |= vistos[i];
                        vistos[i] = true;
                    }
                    if repetido {
                        e.push("diasSemana tiene días repetidos".to_string());
                    }
                }
            }
        },
        PatronPauta::CadaNDias => {
            if !es_entero_positivo(pauta.cada_n_dias) {
                e.push("cada_n_dias requiere cadaNDias entero >= 1".to_string());
            }
            if pauta.fecha_ancla.is_none() {
                e.push("cada_n_dias requiere fechaAncla (fija la fase: sin ella una versión nueva desplazaría los días de toma)".to_string());
            }
        }
        PatronPauta::Ciclo => {
            if !es_entero_positivo(pauta.ciclo_on) {
                e.push("ciclo requiere cicloOn entero >= 1".to_string());
            }
            if !matches!(pauta.ciclo_off, Some(off) if es_entero(off) && off >= 0.0) {
                e.push("ciclo requiere cicloOff entero >= 0".to_string());
            }
            if pauta.fecha_ancla.is_none() {
                e.push("ciclo requiere fechaAncla (fija la fase: sin ella una versión nueva desplazaría los días de toma)".to_string());
            }
        }
    }
    if pauta.dosis.is_empty() {
        e.push("la pauta no tiene dosis".to_string());
    } else {
        let mut vistos = std::collections::HashSet::new();
        for x in &pauta.dosis {
            if vistos.contains(&x.momento_id) {
                e.push(format!("momentoId repetido: {}", x.momento_id));
            }
            vistos.insert(x.momento_id);
            if !x.unidades.is_finite() || x.unidades <= 0.0 {
                e.push(format!(
                    "unidades inválidas en el momento {}: deben ser > 0",
                    x.momento_id
                ));
            } else if !es_entero(x.unidades * 4.0) {
                e.push(format!(
                    "unidades inválidas en el momento {}: deben ser múltiplo de 0,25",
                    x.momento_id
                ));
            } else if x.unidades > MAX_UNIDADES_POR_TOMA {
                e.push(format!(
                    "unidades inválidas en el momento {}: {} por toma supera el máximo razonable ({}); ¿es un error al teclear?",
                    x.momento_id,
                    num_js(x.unidades),
                    num_js(MAX_UNIDADES_POR_TOMA)
                ));
            }
        }
    }
    e
}

/// Avisos de seguridad (no bloquean).
pub fn avisos_pauta(pauta: &Pauta, nombre_principio_activo: Option<&str>) -> Vec<String> {
    let mut a = Vec::new();
    let med = match nombre_principio_activo {
        Some(n) if !n.is_empty() => format!(" ({n})"),
        _ => String::new(),
    };
    let semanal = (pauta.patron == PatronPauta::DiasSemana
        && matches!(&pauta.dias_semana, Some(ds) if ds.len() == 1))
        || (pauta.patron == PatronPauta::CadaNDias
            && matches!(pauta.cada_n_dias, Some(c) if c >= 7.0));
    if semanal {
        a.push(format!("PAUTA SEMANAL{med}: comprueba que no se prepara a diario. Un error de frecuencia en un medicamento de toma semanal puede ser grave."));
    }
    if pauta.dosis.iter().any(|x| !es_entero(x.unidades)) {
        a.push(format!(
            "Hay fracciones de unidad{med}: solo si el medicamento es divisible (comprueba la ficha técnica)."
        ));
    }
    if pauta.patron == PatronPauta::Ciclo {
        a.push(format!("Pauta por ciclos{med}: comprueba los días de toma y de descanso y la fecha de inicio del ciclo."));
    }
    a
}

/// `Math.round` de JS (los medios redondean hacia +∞).
fn redondeo_js(x: f64) -> f64 {
    let f = x.floor();
    if x - f >= 0.5 {
        f + 1.0
    } else {
        f
    }
}

/// Suma de unidades del periodo (en cuartos, sin error de coma flotante).
pub fn unidades_totales(pauta: &Pauta, desde: &str, hasta: &str) -> Result<f64, String> {
    let mut cuartos = 0.0;
    for t in tomas_del_periodo(pauta, desde, hasta)? {
        cuartos += redondeo_js(t.unidades * 4.0);
    }
    Ok(cuartos / 4.0)
}

/// De varias versiones, la que aplica ese día (la de vigenteDesde más reciente; en empate, la posterior en
/// la lista).
pub fn pauta_vigente_en<'a>(
    versiones: &'a [Pauta],
    fecha: &str,
) -> Result<Option<&'a Pauta>, String> {
    let n = exigir_dia(fecha, "La fecha")?;
    let mut mejor: Option<&'a Pauta> = None;
    let mut mejor_desde = i64::MIN;
    for v in versiones {
        let desde = exigir_dia(&v.vigente_desde, "vigenteDesde")?;
        if desde > n {
            continue;
        }
        if let Some(vh) = &v.vigente_hasta {
            if exigir_dia(vh, "vigenteHasta")? < n {
                continue;
            }
        }
        if desde >= mejor_desde {
            mejor = Some(v);
            mejor_desde = desde;
        }
    }
    Ok(mejor)
}

/// Tomas del rango inclusive de un tratamiento con VARIAS versiones de pauta. Cada día aplica UNA sola
/// versión (la que da `pauta_vigente_en`): una versión antigua sin `vigenteHasta` no duplica el tramo de la
/// siguiente. Ordenadas por fecha y momentoId. Mismas reglas de error que `tomas_del_periodo`. Sin versiones,
/// o sin ninguna vigente en el rango, devuelve [].
pub fn tomas_del_periodo_versiones(
    versiones: &[Pauta],
    desde: &str,
    hasta: &str,
) -> Result<Vec<TomaDia>, String> {
    let d = exigir_dia(desde, "desde")?;
    let h = exigir_dia(hasta, "hasta")?;
    if h < d {
        return Err(format!("Rango invertido: {desde} es posterior a {hasta}"));
    }
    if h - d + 1 > MAX_DIAS_PERIODO {
        return Err(format!(
            "El periodo supera el máximo de {MAX_DIAS_PERIODO} días ({})",
            h - d + 1
        ));
    }
    let mut tomas = Vec::new();
    for n in d..=h {
        let iso = dia_iso(n)?;
        if let Some(pauta) = pauta_vigente_en(versiones, &iso)? {
            tomas.extend(tomas_del_periodo(pauta, &iso, &iso)?);
        }
    }
    Ok(tomas)
}

/// Intervalo mínimo (días) entre dos tomas que la pauta garantiza; 1 si no hay garantía.
fn intervalo_minimo(p: &Pauta) -> f64 {
    if p.patron == PatronPauta::CadaNDias && es_entero_positivo(p.cada_n_dias) {
        return p.cada_n_dias.unwrap_or(1.0);
    }
    if p.patron == PatronPauta::DiasSemana && matches!(&p.dias_semana, Some(ds) if ds.len() == 1) {
        return 7.0;
    }
    1.0
}

fn toca_valida_en(anteriores: &[Pauta], n: i64) -> Result<bool, String> {
    let iso = dia_iso(n)?;
    match pauta_vigente_en(anteriores, &iso)? {
        Some(p) if validar_pauta(p).is_empty() => dia_toca(p, &iso),
        _ => Ok(false),
    }
}

/// Continuidad al sustituir pautas: errores si la secuencia de tomas se rompe en el cambio de versión (p. ej.
/// metotrexato semanal con dos dosis en 3 días, o un ciclo sin respetar su descanso; el ciclo sólo se compara
/// con un ciclo anterior). Compara la última toma de las versiones anteriores (hasta el día antes de
/// `nueva.vigenteDesde`) con la primera de la nueva. Vacía = sin problema (o sin tomas que comparar).
pub fn comprobar_continuidad_pauta(
    anteriores: &[Pauta],
    nueva: &Pauta,
) -> Result<Vec<String>, String> {
    let desde = exigir_dia(&nueva.vigente_desde, "vigenteDesde")?;
    let mut ultima: Option<i64> = None;
    let mut pauta_ultima: Option<&Pauta> = None;
    let mut n = desde - 1;
    while n >= desde - VENTANA_CONTINUIDAD {
        let iso = dia_iso(n)?;
        if let Some(p) = pauta_vigente_en(anteriores, &iso)? {
            if validar_pauta(p).is_empty() && dia_toca(p, &iso)? {
                ultima = Some(n);
                pauta_ultima = Some(p);
                break;
            }
        }
        n -= 1;
    }
    let Some(ultima) = ultima else {
        return Ok(Vec::new());
    };
    let hasta = match &nueva.vigente_hasta {
        Some(vh) => exigir_dia(vh, "vigenteHasta")?,
        None => desde + VENTANA_CONTINUIDAD,
    };
    let mut primera: Option<i64> = None;
    for n in desde..=hasta.min(desde + VENTANA_CONTINUIDAD) {
        if dia_toca(nueva, &dia_iso(n)?)? {
            primera = Some(n);
            break;
        }
    }
    let Some(primera) = primera else {
        return Ok(Vec::new());
    };
    let mut e = Vec::new();
    let hueco = primera - ultima;
    // Sólo si la pauta anterior YA era espaciada (semanal, cada N días): pasar de diaria a semanal es un
    // cambio deliberado; mantener o desplazar una cadencia espaciada no puede juntar dos tomas.
    let minimo = intervalo_minimo(nueva).min(pauta_ultima.map_or(1.0, intervalo_minimo));
    if minimo > 1.0 && (hueco as f64) < minimo {
        e.push(format!(
            "La secuencia se rompe: la última toma de la versión anterior es el {} y la primera de la nueva el {} ({hueco} día(s)), pero la pauta exige al menos {} días entre tomas. Ajusta la fecha de inicio o la fecha ancla.",
            dia_iso(ultima)?,
            dia_iso(primera)?,
            num_js(minimo)
        ));
    }
    let ultima_es_ciclo = pauta_ultima.is_some_and(|p| p.patron == PatronPauta::Ciclo);
    if nueva.patron == PatronPauta::Ciclo && ultima_es_ciclo && es_entero_positivo(nueva.ciclo_on) {
        if let Some(ciclo_off) = nueva.ciclo_off {
            let ciclo_on = nueva.ciclo_on.unwrap_or_default();
            let libres = hueco - 1;
            if libres > 0 && (libres as f64) < ciclo_off {
                e.push(format!(
                    "El ciclo no respeta su descanso: entre la última toma anterior ({}) y la primera de la nueva ({}) hay {libres} día(s) libres y el descanso es de {}.",
                    dia_iso(ultima)?,
                    dia_iso(primera)?,
                    num_js(ciclo_off)
                ));
            }
            if libres == 0 {
                let mut corrida: i64 = 1;
                let mut n = ultima - 1;
                loop {
                    if toca_valida_en(anteriores, n)? {
                        corrida += 1;
                    } else {
                        break;
                    }
                    if corrida > VENTANA_CONTINUIDAD {
                        break;
                    }
                    n -= 1;
                }
                let mut n = primera + 1;
                while n <= hasta && dia_toca(nueva, &dia_iso(n)?)? {
                    corrida += 1;
                    n += 1;
                }
                if (corrida as f64) > ciclo_on {
                    e.push(format!(
                        "El ciclo no respeta sus días de toma: con el cambio habría {corrida} días seguidos de toma y el ciclo permite {}.",
                        num_js(ciclo_on)
                    ));
                }
            }
        }
    }
    Ok(e)
}
