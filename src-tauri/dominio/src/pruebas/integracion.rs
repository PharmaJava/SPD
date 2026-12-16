//! Traducción de `tests/integracion.test.ts`.
//!
//! Pruebas de INTEGRACIÓN entre módulos del dominio: pauta → tomas → blíster → reparto a cajas → caducidad del SPD →
//! etiqueta → entrada de cajas (DataMatrix real) → auditoría.
//!
//! Convención (la del TS):
//!  - prueba normal = comportamiento que HOY encaja y debe seguir encajando;
//!  - `{ todo }` del TS = DESAJUSTE conocido: aquí `#[ignore]` con el mismo motivo (describe lo que debería pasar y
//!    hoy falla). La de `tomasVersionadas` ya no es un desajuste: la función existe y la prueba se ejecuta;
//!  - `BRECHA: …` = fija el comportamiento actual de un desajuste.
//!
//! El «pegamento» (glue) que ningún módulo ofrece vive aquí, en funciones marcadas con `GLUE:`.
use std::collections::{BTreeMap, HashMap, HashSet};

use chrono::{Datelike, NaiveDate};
use serde_json::{json, Value};

use crate::auditoria::{
    crear_entrada, verificar_cadena, DatosEntrada, EntradaAuditoria, MotivoError, HASH_GENESIS,
};
use crate::caducidad_spd::{
    calcular_caducidad_spd, periodo_cabe, puede_validar, EntradaCaducidad, LimitadaPor,
    ResultadoCaducidad, Rol,
};
use crate::calendario_pauta::{
    avisos_pauta, pauta_vigente_en, tomas_del_periodo, tomas_del_periodo_versiones,
    unidades_totales, validar_pauta,
};
use crate::consumo_envases::{
    aplicar_consumo, repartir_tomas, LineaConsumo, OpcionesReparto, ResultadoTomas,
};
use crate::disposicion_blister::{
    construir_mapas, ubicar_toma, InicioDia, MapaBlister, OpcionesDisposicionParcial,
};
use crate::entrada_envase::{
    validar_entrada_envase, ContextoEntrada, EntradaEnvase, EnvaseExistente, EnvaseNormalizado,
    ResultadoEntrada,
};
use crate::etiquetas::{
    filas_tabla_tomas, renderizar_etiqueta, validar_plantilla, MedicamentoToma, Plantilla,
    ResultadoRender, TomaEntrada,
};
use crate::gs1::{digito_control_gs1, GS};
use crate::js::{numero_js, round_js};
use crate::tipos::{Envase, EstadoEnvase, MomentoToma, Pauta, TomaDia};

// ───────────────────────── datos comunes ─────────────────────────

const HOY: &str = "2026-10-28"; // miércoles
const INICIO: &str = "2026-11-04"; // miércoles (día de la semana 3)
const FIN_14: &str = "2026-11-17"; // INICIO + 13 días
const PREPARACION: &str = "2026-11-04"; // el día de preparación cuenta como primer día de validez

fn momentos() -> Vec<MomentoToma> {
    serde_json::from_value(json!([
        { "id": 1, "nombre": "Desayuno", "orden": 1 },
        { "id": 2, "nombre": "Comida", "orden": 2 },
        { "id": 3, "nombre": "Cena", "orden": 3 },
    ]))
    .unwrap()
}
fn nombre_momento(id: i64) -> Option<String> {
    momentos()
        .into_iter()
        .find(|m| m.id == id)
        .map(|m| m.nombre)
}

fn fecha(f: &str) -> NaiveDate {
    NaiveDate::parse_from_str(f, "%Y-%m-%d").unwrap()
}
fn sumar(f: &str, n: i64) -> String {
    (fecha(f) + chrono::Duration::days(n))
        .format("%Y-%m-%d")
        .to_string()
}
fn rango(desde: &str, dias: i64) -> Vec<String> {
    (0..dias).map(|i| sumar(desde, i)).collect()
}
fn dow(f: &str) -> u32 {
    fecha(f).weekday().number_from_monday()
}

/// DataMatrix GS1 real: ]d2 + (01)GTIN-14 español + (17)AAMMDD + (10)lote [+ GS (21)serie].
fn dm(cn: &str, lote: &str, caducidad_aammdd: &str, serie: Option<&str>) -> String {
    let base = format!("0847000{cn}");
    let mut s = format!(
        "]d201{base}{}17{caducidad_aammdd}10{lote}",
        digito_control_gs1(&base)
    );
    if let Some(serie) = serie {
        s.push_str(&format!("{GS}21{serie}"));
    }
    s
}

fn pauta(v: Value) -> Pauta {
    serde_json::from_value(v).unwrap()
}
fn envase(id: i64, lote: &str, caducidad: &str, unidades: f64) -> Envase {
    Envase {
        id,
        tratamiento_id: 1,
        cn: CN_METFORMINA.to_string(),
        lote: lote.to_string(),
        caducidad: caducidad.to_string(),
        numero_serie: None,
        unidades_restantes: unidades,
        estado: EstadoEnvase::EnUso,
        paciente_id: None,
        aparte: None,
    }
}

// ───────────────────────── GLUE (candidato al dominio) ─────────────────────────

#[derive(Clone)]
struct Med {
    nombre: String,
    tratamiento_id: i64,
    versiones: Vec<Pauta>,
    envases: Vec<Envase>,
}

/// GLUE: tomas de un medicamento con VERSIONES de pauta (la vigente cada día).
fn tomas_versionadas(versiones: &[Pauta], desde: &str, dias: i64) -> Vec<TomaDia> {
    let mut out = Vec::new();
    for f in rango(desde, dias) {
        if let Some(p) = pauta_vigente_en(versiones, &f).unwrap() {
            out.extend(tomas_del_periodo(p, &f, &f).unwrap());
        }
    }
    out
}

/// GLUE: de las cajas del medicamento, la caja y el lote de cada línea.
fn caja_de(med: &Med, id: i64) -> &Envase {
    med.envases
        .iter()
        .find(|x| x.id == id)
        .unwrap_or_else(|| panic!("caja {id} no existe"))
}

struct Preparacion {
    desde: String,
    fin: String,
    tomas: Vec<Vec<TomaDia>>,
    repartos: Vec<ResultadoTomas>,
    mapas: Vec<MapaBlister>,
    celdas_sin_ubicar: Vec<String>,
    caducidad: ResultadoCaducidad,
    cabe: bool,
    validable: bool,
    motivos: Vec<String>,
    tomas_etiqueta: Vec<TomaEntrada>,
}

struct CfgPrep<'a> {
    desde: &'a str,
    dias: i64,
    fecha_preparacion: &'a str,
    meds: &'a [Med],
    dias_validez: Option<f64>,
    validez_extendida_permitida: Option<bool>,
    justificacion: Option<String>,
    rol: Option<Rol>,
    inicio_dia: Option<InicioDia>,
}

impl<'a> CfgPrep<'a> {
    fn nueva(dias: i64, meds: &'a [Med]) -> Self {
        CfgPrep {
            desde: INICIO,
            dias,
            fecha_preparacion: PREPARACION,
            meds,
            dias_validez: None,
            validez_extendida_permitida: None,
            justificacion: None,
            rol: None,
            inicio_dia: None,
        }
    }
}

/// GLUE: orquesta todo el flujo y decide si la preparación es VALIDABLE.
fn preparar(cfg: &CfgPrep) -> Preparacion {
    let fin = sumar(cfg.desde, cfg.dias - 1);
    let tomas: Vec<Vec<TomaDia>> = cfg
        .meds
        .iter()
        .map(|m| tomas_versionadas(&m.versiones, cfg.desde, cfg.dias))
        .collect();
    let repartos: Vec<ResultadoTomas> = cfg
        .meds
        .iter()
        .enumerate()
        .map(|(i, m)| {
            repartir_tomas(
                &m.envases,
                &tomas[i],
                &OpcionesReparto {
                    fecha_preparacion: cfg.fecha_preparacion.into(),
                    fecha_fin_periodo: fin.clone(),
                    alertas: None,
                },
            )
        })
        .collect();
    let mapas = construir_mapas(
        cfg.desde,
        cfg.dias as f64,
        &momentos(),
        OpcionesDisposicionParcial {
            inicio_dia: Some(cfg.inicio_dia.unwrap_or(InicioDia::Convencional)),
            ..Default::default()
        },
    )
    .unwrap();
    let mut celdas_sin_ubicar = Vec::new();
    for (i, ts) in tomas.iter().enumerate() {
        for t in ts {
            if ubicar_toma(&mapas, &t.fecha, t.momento_id).is_none() {
                celdas_sin_ubicar.push(format!(
                    "{} {} m{}",
                    cfg.meds[i].nombre, t.fecha, t.momento_id
                ));
            }
        }
    }

    let mut lotes_usados: HashSet<String> = HashSet::new();
    let mut caducidades: Vec<String> = Vec::new();
    for (i, r) in repartos.iter().enumerate() {
        for l in &r.lineas {
            let c = caja_de(&cfg.meds[i], l.envase_id);
            if lotes_usados.insert(format!("{i}|{}", c.lote)) {
                caducidades.push(c.caducidad.clone());
            }
        }
    }
    let caducidad = if caducidades.is_empty() {
        ResultadoCaducidad {
            ok: false,
            fuera_de_estandar: false,
            avisos: vec![],
            errores: vec!["No se ha usado ningún lote.".into()],
            caducidad_spd: None,
            limitada_por: None,
        }
    } else {
        calcular_caducidad_spd(&EntradaCaducidad {
            caducidades_lotes: caducidades,
            fecha_preparacion: cfg.fecha_preparacion.into(),
            dias_validez: cfg.dias_validez.unwrap_or(14.0),
            validez_extendida_permitida: cfg.validez_extendida_permitida.unwrap_or(false),
            justificacion: cfg.justificacion.clone(),
        })
    };
    let cabe = caducidad.ok
        && caducidad
            .caducidad_spd
            .as_deref()
            .is_some_and(|c| periodo_cabe(&fin, c));

    let mut motivos = Vec::new();
    for (i, r) in repartos.iter().enumerate() {
        if !r.ok {
            motivos.push(format!(
                "{}: faltan {}",
                cfg.meds[i].nombre,
                numero_js(r.faltan)
            ));
        }
    }
    if !caducidad.ok {
        motivos.extend(caducidad.errores.clone());
    } else if !cabe {
        motivos.push("El periodo no cabe en la caducidad del SPD.".into());
    }
    if !celdas_sin_ubicar.is_empty() {
        motivos.push(format!("Tomas sin celda: {}", celdas_sin_ubicar.join(", ")));
    }
    if !puede_validar(cfg.rol.unwrap_or(Rol::Farmaceutico)) {
        motivos.push("El rol no puede validar.".into());
    }

    // Etiqueta: una entrada por (fecha, momento) con TODAS las líneas (lotes múltiples incluidos).
    let mut grupos: BTreeMap<String, TomaEntrada> = BTreeMap::new();
    for (i, r) in repartos.iter().enumerate() {
        for l in &r.lineas {
            let k = format!("{}|{:0>3}", l.fecha, l.momento_id);
            let c = caja_de(&cfg.meds[i], l.envase_id);
            let g = grupos.entry(k).or_insert_with(|| TomaEntrada {
                fecha: l.fecha.clone(),
                momento_nombre: nombre_momento(l.momento_id)
                    .unwrap_or_else(|| format!("?{}", l.momento_id)),
                medicamentos: vec![],
            });
            g.medicamentos.push(MedicamentoToma {
                nombre: cfg.meds[i].nombre.clone(),
                unidades: l.unidades,
                lote: c.lote.clone(),
                caducidad: c.caducidad.clone(),
                descripcion: None,
            });
        }
    }
    let tomas_etiqueta: Vec<TomaEntrada> = grupos.into_values().collect();

    Preparacion {
        desde: cfg.desde.into(),
        fin,
        tomas,
        repartos,
        mapas,
        celdas_sin_ubicar,
        caducidad,
        cabe,
        validable: motivos.is_empty(),
        motivos,
        tomas_etiqueta,
    }
}

/// GLUE: unidades (en cuartos) de una lista.
fn suma_unidades(xs: impl IntoIterator<Item = f64>) -> f64 {
    xs.into_iter().map(|u| round_js(u * 4.0)).sum::<f64>() / 4.0
}

// ───────────────────────── plantilla de etiqueta (docs/07 §7.3) ─────────────────────────

fn plantilla_doc07() -> Value {
    json!({
        "pagina": { "ancho_mm": 100, "alto_mm": 150, "orientacion": "vertical" },
        "plancha": null,
        "margenes_mm": [3, 3, 3, 3],
        "fuente_base_pt": 7,
        "bloques": [
            { "tipo": "texto", "x": 0, "y": 0, "w": 94, "h": 8, "contenido": "{{farmacia.nombre}} · {{farmacia.telefono}}", "negrita": true },
            { "tipo": "texto", "x": 0, "y": 9, "w": 94, "h": 6, "contenido": "{{paciente.nombre_completo}}", "tam_pt": 10 },
            { "tipo": "tabla_tomas", "x": 0, "y": 16, "w": 94, "h": 80, "columnas": ["medicamento", "descripcion", "momentos", "lote_caducidad"] },
            { "tipo": "aparte", "x": 0, "y": 98, "w": 70, "h": 20 },
            { "tipo": "codigo", "simbologia": "qrcode", "x": 74, "y": 98, "w": 20, "h": 20, "contenido": "{{preparacion.id_publico}}" },
            { "tipo": "texto", "x": 0, "y": 120, "w": 94, "h": 20,
              "contenido": "Del {{periodo.inicio}} al {{periodo.fin}} · Caduca {{preparacion.caducidad}} · Prep. {{prep.iniciales}} / Val. {{val.iniciales}}" },
        ],
    })
}

/// Misma estructura que docs/07 pero en A4 (la de 100×150 no admite 14 días de tomas: ver BRECHA).
fn plantilla_a4() -> Value {
    let mut p = plantilla_doc07();
    p["pagina"] = json!({ "ancho_mm": 210, "alto_mm": 297, "orientacion": "vertical" });
    p["bloques"] = json!([
        { "tipo": "texto", "x": 0, "y": 0, "w": 204, "h": 8, "contenido": "{{farmacia.nombre}} · {{farmacia.telefono}}", "negrita": true },
        { "tipo": "texto", "x": 0, "y": 9, "w": 204, "h": 6, "contenido": "{{paciente.nombre_completo}}", "tam_pt": 10 },
        { "tipo": "tabla_tomas", "x": 0, "y": 16, "w": 204, "h": 200, "columnas": ["medicamento", "descripcion", "momentos", "lote_caducidad"] },
        { "tipo": "aparte", "x": 0, "y": 218, "w": 150, "h": 20 },
        { "tipo": "codigo", "simbologia": "qrcode", "x": 160, "y": 218, "w": 20, "h": 20, "contenido": "{{preparacion.id_publico}}" },
        { "tipo": "texto", "x": 0, "y": 240, "w": 204, "h": 20,
          "contenido": "Del {{periodo.inicio}} al {{periodo.fin}} · Caduca {{preparacion.caducidad}} · Prep. {{prep.iniciales}} / Val. {{val.iniciales}}" },
    ]);
    p
}

fn plantilla(v: &Value) -> Plantilla {
    serde_json::from_value(v.clone()).unwrap()
}

fn render(p: &Value, datos: &Value) -> ResultadoRender {
    renderizar_etiqueta(&plantilla(p), datos)
}

fn datos_etiqueta(p: &Preparacion, caducidad_spd: &str, tomas: Option<&[TomaEntrada]>) -> Value {
    json!({
        "farmacia": { "nombre": "Farmacia Ñandú", "telefono": "954 000 000", "direccion": "C/ Sierpes 1" },
        "paciente": { "nombre_completo": "María Peña Núñez", "id_corto": "MPN-01" },
        "preparacion": { "id_publico": "SPD-8F3K", "caducidad": caducidad_spd },
        "periodo": { "inicio": p.desde, "fin": p.fin },
        "prep": { "iniciales": "AB" }, "val": { "iniciales": "CD" },
        "tomas": serde_json::to_value(tomas.unwrap_or(&p.tomas_etiqueta)).unwrap(),
        "aparte": [],
        // Lo que espera la PAUTA (todas las tomas del periodo), como hace el servicio: así una caja que no llega se ve.
        "unidadesEsperadas": suma_unidades(p.tomas.iter().flatten().map(|t| t.unidades)),
    })
}

// ───────────────────────── escenario (a): entrada de cajas con DataMatrix ─────────────────────────

const CN_METFORMINA: &str = "712729";
const CN_ALENDRONATO: &str = "654321";
const CN_CICLO: &str = "501234";

struct Libro {
    existentes: Vec<EnvaseExistente>,
    cn: HashSet<String>,
}

fn libro(cns: &[&str]) -> Libro {
    Libro {
        existentes: vec![],
        cn: cns.iter().map(|s| s.to_string()).collect(),
    }
}

fn contexto(l: &Libro, alertas: Value) -> ContextoEntrada {
    ContextoEntrada {
        envases_existentes: l.existentes.clone(),
        cn_conocidos: l.cn.clone(),
        alertas_calidad: serde_json::from_value(alertas).unwrap(),
        fin_previsto_periodo: Some(FIN_14.into()),
        ..Default::default()
    }
}

fn ent(v: Value) -> EntradaEnvase {
    serde_json::from_value(v).unwrap()
}

fn validar(e: Value, ctx: &ContextoEntrada) -> ResultadoEntrada {
    validar_entrada_envase(&ent(e), ctx).unwrap()
}

/// GLUE: de una entrada validada a un Envase de custodia (id y tratamiento los pone la capa de datos).
fn a_envase(n: &EnvaseNormalizado, id: i64, tratamiento_id: i64) -> Envase {
    Envase {
        id,
        tratamiento_id,
        cn: n.cn.clone(),
        lote: n.lote.clone(),
        caducidad: n.caducidad.clone(),
        numero_serie: n.numero_serie.clone().filter(|s| !s.is_empty()),
        unidades_restantes: n.unidades,
        estado: EstadoEnvase::EnUso,
        paciente_id: None,
        aparte: None,
    }
}

fn entrar_caja(l: &mut Libro, id: i64, trat: i64, e: Value) -> Envase {
    let r = validar(e, &contexto(l, json!([])));
    assert!(
        r.ok,
        "entrada rechazada: {}",
        serde_json::to_string(&r.bloqueos).unwrap()
    );
    let env = a_envase(r.envase_normalizado.as_ref().unwrap(), id, trat);
    l.existentes.push(EnvaseExistente {
        cn: env.cn.clone(),
        numero_serie: env.numero_serie.clone(),
        lote: env.lote.clone(),
        estado: "en_uso".into(),
    });
    env
}

fn pauta_metformina() -> Pauta {
    pauta(
        json!({ "vigenteDesde": INICIO, "patron": "diario", "dosis": [{ "momentoId": 1, "unidades": 1.5 }, { "momentoId": 3, "unidades": 1 }] }),
    )
}
fn pauta_alendronato() -> Pauta {
    pauta(
        json!({ "vigenteDesde": INICIO, "patron": "dias_semana", "diasSemana": [1], "dosis": [{ "momentoId": 1, "unidades": 1 }] }),
    )
}
fn pauta_ciclo() -> Pauta {
    pauta(
        json!({ "vigenteDesde": INICIO, "patron": "ciclo", "cicloOn": 5, "cicloOff": 2, "fechaAncla": INICIO, "dosis": [{ "momentoId": 3, "unidades": 1 }] }),
    )
}
fn diaria(momento: i64, u: f64) -> Pauta {
    pauta(
        json!({ "vigenteDesde": INICIO, "patron": "diario", "dosis": [{ "momentoId": momento, "unidades": u }] }),
    )
}

struct EscenarioA {
    libro: Libro,
    metformina: Med,
    alendronato: Med,
    ciclo: Med,
}
impl EscenarioA {
    fn meds(&self) -> Vec<Med> {
        vec![
            self.metformina.clone(),
            self.alendronato.clone(),
            self.ciclo.clone(),
        ]
    }
}

/// Escenario (a): 3 medicamentos, metformina con 3 cajas de lotes distintos (una entrada MANUAL).
fn escenario_a() -> EscenarioA {
    let mut l = libro(&[CN_METFORMINA, CN_ALENDRONATO, CN_CICLO]);
    let metformina = Med {
        nombre: "Metformina 850 mg".into(),
        tratamiento_id: 1,
        versiones: vec![pauta_metformina()],
        envases: vec![
            entrar_caja(
                &mut l,
                11,
                1,
                json!({ "cn": "", "unidades": 12, "hoy": HOY, "lecturaDatamatrix": dm(CN_METFORMINA, "M-A", "270228", Some("SA1")) }),
            ),
            // Manual, sin DataMatrix: MM/AAAA → último día del mes
            entrar_caja(
                &mut l,
                12,
                1,
                json!({ "cn": CN_METFORMINA, "lote": "M-B", "caducidad": "12/2026", "unidades": 8.5, "hoy": HOY }),
            ),
            entrar_caja(
                &mut l,
                13,
                1,
                json!({ "cn": "", "unidades": 20, "hoy": HOY, "lecturaDatamatrix": dm(CN_METFORMINA, "M-C", "280131", Some("SC1")) }),
            ),
        ],
    };
    let alendronato = Med {
        nombre: "Alendronato 70 mg".into(),
        tratamiento_id: 2,
        versiones: vec![pauta_alendronato()],
        envases: vec![entrar_caja(
            &mut l,
            21,
            2,
            json!({ "cn": "", "unidades": 4, "hoy": HOY, "lecturaDatamatrix": dm(CN_ALENDRONATO, "AL1", "271130", Some("SD1")) }),
        )],
    };
    let ciclo = Med {
        nombre: "Medicamento en ciclo 5+2".into(),
        tratamiento_id: 3,
        versiones: vec![pauta_ciclo()],
        envases: vec![entrar_caja(
            &mut l,
            31,
            3,
            json!({ "cn": "", "unidades": 30, "hoy": HOY, "lecturaDatamatrix": dm(CN_CICLO, "CI1", "270930", Some("SE1")) }),
        )],
    };
    EscenarioA {
        libro: l,
        metformina,
        alendronato,
        ciclo,
    }
}

fn con_unidades_13(m: &Med, u: f64) -> Med {
    let mut c = m.clone();
    for e in &mut c.envases {
        if e.id == 13 {
            e.unidades_restantes = u;
        }
    }
    c
}

#[allow(clippy::too_many_arguments)]
fn datos_auditoria(
    momento: String,
    usuario: i64,
    accion: &str,
    entidad: &str,
    id: Option<String>,
    antes: Value,
    despues: Value,
    motivo: Option<String>,
) -> DatosEntrada {
    DatosEntrada {
        momento,
        usuario_id: Some(usuario),
        accion: accion.into(),
        entidad: entidad.into(),
        entidad_id: id,
        antes,
        despues,
        motivo,
        campos_ocultos: None,
    }
}

// ════════════════════════════ ESCENARIO (a) ════════════════════════════

#[test]
fn a_entrada_de_cajas_datamatrix_real_y_entrada_manual_normalizan_a_los_mismos_tipos() {
    let EscenarioA { metformina, .. } = escenario_a();
    let [a, b, c] = [
        &metformina.envases[0],
        &metformina.envases[1],
        &metformina.envases[2],
    ];
    assert_eq!(
        (
            a.cn.as_str(),
            a.lote.as_str(),
            a.caducidad.as_str(),
            a.numero_serie.as_deref()
        ),
        (CN_METFORMINA, "M-A", "2027-02-28", Some("SA1"))
    );
    // manual: MM/AAAA → fin de mes, sin serie
    assert_eq!(
        (
            b.cn.as_str(),
            b.lote.as_str(),
            b.caducidad.as_str(),
            b.numero_serie.as_deref()
        ),
        (CN_METFORMINA, "M-B", "2026-12-31", None)
    );
    assert_eq!(
        (c.lote.as_str(), c.caducidad.as_str()),
        ("M-C", "2028-01-31")
    );
    assert!([a, b, c].iter().all(|e| e.estado == EstadoEnvase::EnUso));
}

#[test]
fn a_pauta_tomas_35_2_10_unidades_y_coherencia_con_unidades_totales() {
    let esc = escenario_a();
    let meds = esc.meds();
    let p = preparar(&CfgPrep::nueva(14, &meds));
    assert_eq!(
        p.tomas
            .iter()
            .map(|ts| suma_unidades(ts.iter().map(|t| t.unidades)))
            .collect::<Vec<_>>(),
        [35.0, 2.0, 10.0]
    );
    assert_eq!(
        meds.iter()
            .map(|m| unidades_totales(&m.versiones[0], INICIO, FIN_14).unwrap())
            .collect::<Vec<_>>(),
        [35.0, 2.0, 10.0]
    );
    // alendronato semanal: sólo los dos lunes del periodo, en el momento 1
    assert_eq!(
        p.tomas[1]
            .iter()
            .map(|t| t.fecha.as_str())
            .collect::<Vec<_>>(),
        ["2026-11-09", "2026-11-16"]
    );
    assert!(p.tomas[1]
        .iter()
        .all(|t| dow(&t.fecha) == 1 && t.momento_id == 1));
    // ciclo 5+2 anclado al inicio: 4-8 y 11-15 → 10 tomas
    assert_eq!(p.tomas[2].len(), 10);
    assert!(avisos_pauta(&pauta_alendronato(), None)
        .iter()
        .any(|a| a.contains("PAUTA SEMANAL")));
}

#[test]
fn a_invariante_unidades_en_celdas_del_mapa_igual_a_unidades_totales_igual_a_suma_asignada_a_cajas()
{
    let meds = escenario_a().meds();
    let p = preparar(&CfgPrep::nueva(14, &meds));
    assert!(p.celdas_sin_ubicar.is_empty());
    assert_eq!(p.mapas.len(), 2);

    for modo in [InicioDia::Convencional, InicioDia::Cronologico] {
        let mapas = construir_mapas(
            INICIO,
            14.0,
            &momentos(),
            OpcionesDisposicionParcial {
                inicio_dia: Some(modo),
                ..Default::default()
            },
        )
        .unwrap();
        let mut en_celdas = 0.0;
        let mut por_celda: HashMap<String, f64> = HashMap::new();
        for t in p.tomas.iter().flatten() {
            let u = ubicar_toma(&mapas, &t.fecha, t.momento_id).unwrap_or_else(|| {
                panic!("{modo:?}: toma sin celda {} m{}", t.fecha, t.momento_id)
            });
            assert_eq!(u.celda.fecha.as_deref(), Some(t.fecha.as_str()));
            assert_eq!(u.celda.momento_id, t.momento_id);
            assert!(u.celda.usada);
            en_celdas += round_js(t.unidades * 4.0);
            *por_celda
                .entry(format!(
                    "{}|{}|{}",
                    u.mapa.indice, u.celda.fila, u.celda.columna
                ))
                .or_insert(0.0) += round_js(t.unidades * 4.0);
        }
        // celdas distintas ↔ (fecha,momento) distintos: dos medicamentos en la misma celda se suman
        let distintas: HashSet<String> = p
            .tomas
            .iter()
            .flatten()
            .map(|t| format!("{}|{}", t.fecha, t.momento_id))
            .collect();
        assert_eq!(
            por_celda.len(),
            distintas.len(),
            "{modo:?}: una celda por (fecha,momento)"
        );
        let total = en_celdas / 4.0;
        let pauta: f64 = meds
            .iter()
            .map(|m| unidades_totales(&m.versiones[0], INICIO, FIN_14).unwrap())
            .sum();
        let asignado: f64 = p
            .repartos
            .iter()
            .map(|r| suma_unidades(r.lineas.iter().map(|l| l.unidades)))
            .sum();
        assert_eq!(total, 47.0);
        assert_eq!(total, pauta);
        assert_eq!(total, asignado);
    }
    // por medicamento
    for (i, r) in p.repartos.iter().enumerate() {
        assert_eq!(
            suma_unidades(r.lineas.iter().map(|l| l.unidades)),
            unidades_totales(&meds[i].versiones[0], INICIO, FIN_14).unwrap()
        );
    }
}

#[test]
fn a_reparto_fefo_entre_3_lotes_y_una_toma_con_dos_lotes() {
    let meds = vec![escenario_a().metformina];
    let p = preparar(&CfgPrep::nueva(14, &meds));
    let r = &p.repartos[0];
    assert!(r.ok);
    let mut por_caja: HashMap<i64, f64> = HashMap::new();
    for l in &r.lineas {
        *por_caja.entry(l.envase_id).or_insert(0.0) += l.unidades;
    }
    // M-B (2026-12-31) primero, luego M-A, luego M-C
    assert_eq!(por_caja[&12], 8.5);
    assert_eq!(por_caja[&11], 12.0);
    assert_eq!(por_caja[&13], 14.5);
    // exactamente dos tomas partidas entre lotes (8,5 y 20,5 caen a mitad de toma de 1,5)
    let claves: Vec<String> = r
        .lineas
        .iter()
        .map(|l| format!("{}|{}", l.fecha, l.momento_id))
        .collect();
    let unicas: HashSet<&String> = claves.iter().collect();
    let partidas = unicas
        .iter()
        .filter(|k| claves.iter().filter(|x| *x == **k).count() == 2)
        .count();
    assert_eq!(partidas, 2);
    assert_eq!(
        r.avisos
            .iter()
            .filter(|a| a.starts_with("Toma con dos lotes"))
            .count(),
        2
    );
}

#[test]
fn a_caducidad_del_spd_14_dias_limitada_por_el_lote_que_antes_caduca_y_periodo_cabe() {
    let meds = escenario_a().meds();
    let p = preparar(&CfgPrep::nueva(14, &meds));
    // todos los lotes caducan después → manda la validez: preparación + 14
    assert!(p.caducidad.ok);
    assert_eq!(p.caducidad.caducidad_spd.as_deref(), Some("2026-11-17"));
    assert_eq!(p.caducidad.limitada_por, Some(LimitadaPor::Validez));
    assert!(!p.caducidad.fuera_de_estandar);
    assert_eq!(p.fin, FIN_14);
    assert!(p.cabe);
    assert!(!periodo_cabe(
        "2026-11-18",
        p.caducidad.caducidad_spd.as_deref().unwrap()
    ));
    assert!(p.validable, "{}", p.motivos.join(" | "));
}

#[test]
fn a_consumo_aplicar_consumo_acepta_las_lineas_del_reparto_y_deja_las_cajas_coherentes() {
    let metformina = escenario_a().metformina;
    let meds = vec![metformina.clone()];
    let p = preparar(&CfgPrep::nueva(14, &meds));
    let lineas: Vec<LineaConsumo> = p.repartos[0]
        .lineas
        .iter()
        .map(|l| LineaConsumo {
            envase_id: l.envase_id,
            unidades: l.unidades,
        })
        .collect();
    let despues = aplicar_consumo(&metformina.envases, &lineas).unwrap();
    let antes: f64 = metformina
        .envases
        .iter()
        .map(|e| e.unidades_restantes)
        .sum();
    let resto: f64 = despues.iter().map(|e| e.unidades_restantes).sum();
    assert_eq!(antes - resto, 35.0);
    let de = |id: i64| despues.iter().find(|e| e.id == id).unwrap();
    assert_eq!(de(12).estado, EstadoEnvase::Agotado);
    assert_eq!(de(11).estado, EstadoEnvase::Agotado);
    assert_eq!(de(13).unidades_restantes, 5.5);
    // no muta los originales
    assert_eq!(
        metformina
            .envases
            .iter()
            .find(|e| e.id == 12)
            .unwrap()
            .estado,
        EstadoEnvase::EnUso
    );
}

#[test]
fn a_etiqueta_muestra_todos_los_lotes_usados_incluida_la_toma_con_dos_lotes_plantilla_docs07_en_a4()
{
    let meds = escenario_a().meds();
    let p = preparar(&CfgPrep::nueva(14, &meds));
    assert_eq!(validar_plantilla(&plantilla_a4()), Vec::<String>::new());
    let r = render(
        &plantilla_a4(),
        &datos_etiqueta(&p, p.caducidad.caducidad_spd.as_deref().unwrap(), None),
    );
    assert!(r.cabe, "{}", r.problemas.join(" | "));
    assert!(r.faltan.is_empty());
    assert!(r.imprimible);
    // todos los lotes de todas las cajas usadas
    for lote in ["M-A", "M-B", "M-C", "AL1", "CI1"] {
        assert!(
            r.html.contains(&format!("Lote {lote}")),
            "falta el lote {lote}"
        );
    }
    // la etiqueta lleva la caducidad del SPD y el periodo
    assert!(r.html.contains("Caduca 2026-11-17"));
    assert!(r.html.contains(&format!("Del {INICIO} al {FIN_14}")));

    // cada línea de la etiqueta cuadra con el reparto
    let filas = filas_tabla_tomas(&p.tomas_etiqueta);
    let lineas: Vec<_> = p.repartos.iter().flat_map(|x| x.lineas.iter()).collect();
    assert_eq!(filas.len(), lineas.len());
    assert_eq!(
        suma_unidades(filas.iter().map(|f| f.unidades)),
        suma_unidades(lineas.iter().map(|l| l.unidades))
    );
    assert_eq!(r.html.matches("<tr>").count(), filas.len());
    for (i, rep) in p.repartos.iter().enumerate() {
        for l in &rep.lineas {
            let c = caja_de(&meds[i], l.envase_id);
            assert!(
                filas.iter().any(|f| f.fecha == l.fecha
                    && Some(&f.momento) == nombre_momento(l.momento_id).as_ref()
                    && f.medicamento == meds[i].nombre
                    && f.unidades == l.unidades
                    && f.lote == c.lote
                    && f.caducidad == c.caducidad),
                "línea sin fila en la etiqueta: {}",
                serde_json::to_string(l).unwrap()
            );
        }
    }
    // la toma con dos lotes: dos filas del mismo (fecha, momento, medicamento) con lotes distintos
    let mut dobles: HashMap<String, HashSet<String>> = HashMap::new();
    for f in &filas {
        dobles
            .entry(format!("{}|{}|{}", f.fecha, f.momento, f.medicamento))
            .or_default()
            .insert(f.lote.clone());
    }
    assert_eq!(dobles.values().filter(|s| s.len() == 2).count(), 2);
    // por (fecha, momento, medicamento) la suma de unidades de la etiqueta == la dosis de la pauta
    let mut por_toma: HashMap<String, f64> = HashMap::new();
    for f in &filas {
        *por_toma
            .entry(format!("{}|{}|{}", f.fecha, f.momento, f.medicamento))
            .or_insert(0.0) += round_js(f.unidades * 4.0);
    }
    for (i, ts) in p.tomas.iter().enumerate() {
        for t in ts {
            let k = format!(
                "{}|{}|{}",
                t.fecha,
                nombre_momento(t.momento_id).unwrap(),
                meds[i].nombre
            );
            assert_eq!(por_toma.get(&k).copied().unwrap_or(0.0) / 4.0, t.unidades);
        }
    }
}

#[test]
fn a_auditoria_cada_paso_queda_registrado_y_la_cadena_verifica_manipular_un_paso_la_rompe() {
    let esc = escenario_a();
    let meds = esc.meds();
    let p = preparar(&CfgPrep::nueva(14, &meds));
    let mut cadena: Vec<EntradaAuditoria> = Vec::new();
    let mut t = 0;
    let mut reg = |accion: &str, entidad: &str, id: String, antes: Value, despues: Value| {
        let previo = cadena
            .last()
            .map_or(HASH_GENESIS.to_string(), |e| e.hash.clone());
        let momento = format!("2026-11-03T09:00:{t:02}.000Z");
        t += 1;
        cadena.push(
            crear_entrada(
                &datos_auditoria(momento, 7, accion, entidad, Some(id), antes, despues, None),
                &previo,
            )
            .unwrap(),
        );
    };
    for m in &meds {
        for e in &m.envases {
            reg(
                "envase.entrada",
                "envase",
                e.id.to_string(),
                Value::Null,
                serde_json::to_value(e).unwrap(),
            );
        }
    }
    for (i, r) in p.repartos.iter().enumerate() {
        reg(
            "preparacion.reparto",
            "tratamiento",
            meds[i].tratamiento_id.to_string(),
            Value::Null,
            serde_json::to_value(r).unwrap(),
        );
    }
    reg(
        "preparacion.caducidad",
        "preparacion",
        "SPD-8F3K".into(),
        Value::Null,
        serde_json::to_value(&p.caducidad).unwrap(),
    );
    reg(
        "preparacion.etiqueta",
        "preparacion",
        "SPD-8F3K".into(),
        Value::Null,
        json!({ "filas": filas_tabla_tomas(&p.tomas_etiqueta).len() }),
    );
    reg(
        "preparacion.validar",
        "preparacion",
        "SPD-8F3K".into(),
        json!({ "validable": false }),
        json!({ "validable": p.validable }),
    );
    assert_eq!(cadena.len(), 5 + 3 + 3);
    let v = verificar_cadena(&cadena);
    assert!(v.ok && v.primer_error.is_none());
    assert_eq!(esc.libro.existentes.len(), 5);

    let mut rota = cadena.clone();
    rota[6].despues["ok"] = json!(false); // alguien «corrige» un reparto
    let v = verificar_cadena(&rota);
    assert!(!v.ok);
    let e = v.primer_error.unwrap();
    assert_eq!(e.indice, 6);
    assert_eq!(e.motivo, MotivoError::HashIncorrecto);
}

// ════════════════════════════ ESCENARIO (b) ════════════════════════════

#[test]
fn b_cambio_de_pauta_a_mitad_de_periodo_pauta_vigente_en_por_dia_totales_y_mapa() {
    let v1 = pauta(
        json!({ "vigenteDesde": INICIO, "vigenteHasta": "2026-11-10", "patron": "diario", "dosis": [{ "momentoId": 1, "unidades": 1 }] }),
    );
    let v2 = pauta(
        json!({ "vigenteDesde": "2026-11-11", "patron": "diario", "dosis": [{ "momentoId": 1, "unidades": 1 }, { "momentoId": 3, "unidades": 0.5 }] }),
    );
    let med = Med {
        nombre: "Cambio de pauta".into(),
        tratamiento_id: 1,
        versiones: vec![v1.clone(), v2.clone()],
        envases: vec![envase(1, "X1", "2027-06-30", 20.0)],
    };
    let meds = vec![med];
    let p = preparar(&CfgPrep::nueva(14, &meds));
    // 7 días × 1 + 7 días × 1,5
    assert_eq!(
        suma_unidades(p.tomas[0].iter().map(|t| t.unidades)),
        7.0 + 10.5
    );
    assert_eq!(
        suma_unidades(p.repartos[0].lineas.iter().map(|l| l.unidades)),
        17.5
    );
    assert_eq!(p.tomas[0].iter().filter(|t| t.momento_id == 3).count(), 7);
    assert!(p.tomas[0]
        .iter()
        .filter(|t| t.momento_id == 3)
        .all(|t| t.fecha.as_str() >= "2026-11-11"));
    let vs = [v1.clone(), v2.clone()];
    assert!(std::ptr::eq(
        pauta_vigente_en(&vs, "2026-11-10").unwrap().unwrap(),
        &vs[0]
    ));
    assert!(std::ptr::eq(
        pauta_vigente_en(&vs, "2026-11-11").unwrap().unwrap(),
        &vs[1]
    ));
    assert_eq!(p.celdas_sin_ubicar.len(), 0);
    assert!(p.validable, "{}", p.motivos.join(" | "));
    assert!(validar_pauta(&v1).is_empty() && validar_pauta(&v2).is_empty());
}

#[test]
fn b_brecha_unidades_totales_por_version_sin_vigente_hasta_duplica_el_tramo_de_la_version_siguiente(
) {
    let v1 = diaria(1, 1.0); // sin vigenteHasta
    let v2 = pauta(
        json!({ "vigenteDesde": "2026-11-11", "patron": "diario", "dosis": [{ "momentoId": 1, "unidades": 2 }] }),
    );
    let correcto = suma_unidades(
        tomas_versionadas(&[v1.clone(), v2.clone()], INICIO, 14)
            .iter()
            .map(|t| t.unidades),
    ); // 7×1 + 7×2 = 21
    let ingenuo = unidades_totales(&v1, INICIO, FIN_14).unwrap()
        + unidades_totales(&v2, INICIO, FIN_14).unwrap(); // 14 + 14 = 28
    assert_eq!(correcto, 21.0);
    assert_eq!(ingenuo, 28.0);
    assert_ne!(ingenuo, correcto);
}

/// Era un `todo` en el TS («falta tomasDelPeriodoVersiones en calendario-pauta»). La función ya existe, así que
/// la comprobación de que existe se cumple (en Rust la hace el compilador).
#[test]
fn b_tomas_versionadas_deberia_ser_una_funcion_del_dominio() {
    type Firma = fn(&[Pauta], &str, &str) -> Result<Vec<TomaDia>, String>;
    let f: Firma = tomas_del_periodo_versiones;
    assert!(f(&[], INICIO, FIN_14).unwrap().is_empty());
}

// ════════════════════════════ ESCENARIO (c) ════════════════════════════

#[test]
fn c_caja_que_caduca_a_mitad_del_periodo_se_excluye_se_avisa_y_el_spd_sale_del_resto() {
    let metformina = escenario_a().metformina;
    // M-B pasa a caducar el 10-nov (mitad del periodo 4–17)
    let mut med = metformina.clone();
    for e in &mut med.envases {
        if e.id == 12 {
            e.caducidad = "2026-11-10".into();
        }
    }
    // la entrada ya avisaba de ello (atención, no bloqueo)
    let ctx = ContextoEntrada {
        envases_existentes: vec![],
        cn_conocidos: [CN_METFORMINA.to_string()].into(),
        alertas_calidad: vec![],
        fin_previsto_periodo: Some(FIN_14.into()),
        ..Default::default()
    };
    let e = validar(
        json!({ "cn": CN_METFORMINA, "lote": "M-B", "caducidad": "2026-11-10", "unidades": 8.5, "hoy": HOY }),
        &ctx,
    );
    assert!(e.ok);
    assert!(e
        .atencion
        .iter()
        .any(|a| a.codigo == "CADUCA_ANTES_DEL_PERIODO"));

    let meds = vec![med.clone()];
    let p = preparar(&CfgPrep::nueva(14, &meds));
    let r = &p.repartos[0];
    assert!(r
        .avisos
        .iter()
        .any(|a| a.contains("lote M-B") && a.contains("no se usa")));
    assert!(!r.lineas.iter().any(|l| l.envase_id == 12));
    // quedan 12 + 20 = 32 ≥ 35? no: faltan 3 → no validable
    assert!(!r.ok);
    assert_eq!(r.faltan, 3.0);
    assert!(!p.validable);
    // con una caja más, sí
    let mut med2 = med.clone();
    med2.envases.push(envase(14, "M-D", "2027-05-31", 10.0));
    let meds2 = vec![med2];
    let p2 = preparar(&CfgPrep::nueva(14, &meds2));
    assert!(p2.repartos[0].ok);
    assert!(!p2.repartos[0].lineas.iter().any(|l| l.envase_id == 12));
    assert!(p2.repartos[0].avisos.iter().any(|a| a.contains("M-B")));
    assert!(p2.validable, "{}", p2.motivos.join(" | "));
    // el lote excluido NO aparece en la etiqueta
    let html = render(
        &plantilla_a4(),
        &datos_etiqueta(&p2, p2.caducidad.caducidad_spd.as_deref().unwrap(), None),
    )
    .html;
    assert!(!html.contains("M-B"));
}

#[test]
fn c_caja_que_caduca_exactamente_el_ultimo_dia_se_usa_y_limita_la_caducidad_del_spd() {
    let med = Med {
        nombre: "Límite".into(),
        tratamiento_id: 1,
        versiones: vec![diaria(1, 1.0)],
        envases: vec![envase(1, "LIM", FIN_14, 14.0)],
    };
    let meds = vec![med.clone()];
    let p = preparar(&CfgPrep::nueva(14, &meds));
    assert!(p.repartos[0].ok);
    assert_eq!(p.caducidad.caducidad_spd.as_deref(), Some(FIN_14));
    assert_eq!(p.caducidad.caducidad_spd.as_deref(), Some("2026-11-17")); // coincide con preparación+14
    assert!(p.cabe);
    // misma situación con caducidad un día antes: la caja se excluye
    let meds2 = vec![Med {
        envases: vec![envase(1, "LIM", "2026-11-16", 14.0)],
        ..med
    }];
    let p2 = preparar(&CfgPrep::nueva(14, &meds2));
    assert!(!p2.repartos[0].ok);
    assert!(!p2.validable);
}

// ════════════════════════════ ESCENARIO (d) ════════════════════════════

#[test]
fn d_falta_de_unidades_no_se_puede_marcar_validable_y_se_dice_cuantas_faltan() {
    let EscenarioA {
        metformina,
        alendronato,
        ciclo,
        ..
    } = escenario_a();
    let corta = con_unidades_13(&metformina, 10.0);
    let meds = vec![corta, alendronato.clone(), ciclo.clone()];
    let p = preparar(&CfgPrep::nueva(14, &meds));
    assert!(!p.repartos[0].ok);
    assert_eq!(p.repartos[0].faltan, 4.5); // 35 − (8,5 + 12 + 10)
    assert!(!p.validable);
    assert!(p.motivos.iter().any(|m| m.contains("faltan 4.5")));
    // los demás medicamentos sí están completos
    assert!(p.repartos[1].ok && p.repartos[2].ok);
    // ni el rol correcto lo arregla
    assert!(puede_validar(Rol::Farmaceutico));
    // un técnico no puede validar aunque todo cuadre
    let bien_meds = vec![metformina, alendronato, ciclo];
    let bien = preparar(&CfgPrep {
        rol: Some(Rol::Tecnico),
        ..CfgPrep::nueva(14, &bien_meds)
    });
    assert!(!bien.validable);
    assert!(bien.motivos.iter().any(|m| m == "El rol no puede validar."));
}

#[test]
fn d_con_unidades_que_faltan_la_etiqueta_no_es_imprimible() {
    let meds = vec![con_unidades_13(&escenario_a().metformina, 10.0)];
    let p = preparar(&CfgPrep::nueva(14, &meds));
    assert!(!p.validable);
    let total = suma_unidades(p.tomas[0].iter().map(|t| t.unidades));
    let en_etiqueta = suma_unidades(
        filas_tabla_tomas(&p.tomas_etiqueta)
            .iter()
            .map(|f| f.unidades),
    );
    assert!(
        en_etiqueta < total,
        "la etiqueta lleva menos unidades que la pauta"
    );
    let r = render(&plantilla_a4(), &datos_etiqueta(&p, "2026-11-17", None));
    // Cerrada en la migración: en el TS la etiqueta salía imprimible aunque faltaran tomas (no conocía lo esperado).
    // Ahora recibe lo que espera la pauta y no es imprimible.
    assert!(!r.imprimible);
    assert!(
        r.problemas.iter().any(|x| x.contains("faltan tomas")),
        "{:?}",
        r.problemas
    );
}

/// `todo` del TS: describe lo que DEBERÍA pasar y hoy falla.
/// Era un `todo` del TS; cerrado en la migración (la etiqueta recibe lo que espera la pauta).
#[test]
fn d_la_etiqueta_deberia_rechazarse_si_lleva_menos_unidades_que_la_pauta() {
    let meds = vec![con_unidades_13(&escenario_a().metformina, 10.0)];
    let p = preparar(&CfgPrep::nueva(14, &meds));
    let r = render(&plantilla_a4(), &datos_etiqueta(&p, "2026-11-17", None));
    assert!(!r.imprimible);
}

#[test]
fn d_toma_de_una_pauta_cuyo_momento_no_existe_en_el_blister_se_detecta_celda_sin_ubicar() {
    let med = Med {
        nombre: "Momento fantasma".into(),
        tratamiento_id: 1,
        versiones: vec![diaria(99, 1.0)],
        envases: vec![envase(1, "Z1", "2027-06-30", 30.0)],
    };
    let meds = vec![med];
    let p = preparar(&CfgPrep::nueva(14, &meds));
    assert_eq!(p.celdas_sin_ubicar.len(), 14);
    assert!(!p.validable);
    // BRECHA: ningún módulo del dominio lo comprueba por sí solo; sólo este glue.
    assert!(p.repartos[0].ok);
    assert!(p.caducidad.ok);
}

// ════════════════════════════ ESCENARIO (e) ════════════════════════════

#[test]
fn e_lote_con_alerta_de_calidad_la_entrada_se_bloquea_cn_mas_lote_solo_lote_y_todo_el_cn() {
    let l = libro(&[CN_METFORMINA]);
    let base = json!({ "cn": "", "unidades": 10, "hoy": HOY, "lecturaDatamatrix": dm(CN_METFORMINA, "M-ALERTA", "280131", Some("S9")) });
    for alerta in [
        json!({ "cn": CN_METFORMINA, "lote": "M-ALERTA", "referencia": "R_21/2026" }),
        json!({ "lote": "m-alerta", "referencia": "R_22/2026" }), // por lote en cualquier CN, sin importar mayúsculas
        json!({ "cn": "7127290", "referencia": "R_23/2026" }), // todo el CN (con dígito de control)
    ] {
        let r = validar(base.clone(), &contexto(&l, json!([alerta])));
        assert!(!r.ok, "{alerta}");
        assert!(r.bloqueos.iter().any(|b| b.codigo == "LOTE_CON_ALERTA"));
        assert!(r.envase_normalizado.is_none());
    }
    // otro lote del mismo CN: pasa
    let mut otro = base.clone();
    otro["lecturaDatamatrix"] = json!(dm(CN_METFORMINA, "M-OK", "280131", Some("S10")));
    let ok = validar(
        otro,
        &contexto(
            &l,
            json!([{ "cn": CN_METFORMINA, "lote": "M-ALERTA", "referencia": "R_21/2026" }]),
        ),
    );
    assert!(ok.ok);
}

#[test]
fn e_la_alerta_bloquea_tambien_la_entrada_manual_y_no_usa_un_lote_contradictorio_del_teclado() {
    let l = libro(&[CN_METFORMINA]);
    let alertas = json!([{ "cn": CN_METFORMINA, "lote": "M-ALERTA", "referencia": "R_21/2026" }]);
    let manual = validar(
        json!({ "cn": CN_METFORMINA, "lote": " M-ALERTA ", "caducidad": "2028-01-31", "unidades": 5, "hoy": HOY }),
        &contexto(&l, alertas.clone()),
    );
    assert!(!manual.ok);
    // teclado dice lote OK pero el DataMatrix (manda el código) es el alertado
    let contradice = validar(
        json!({ "cn": CN_METFORMINA, "lote": "M-OK", "unidades": 5, "hoy": HOY, "lecturaDatamatrix": dm(CN_METFORMINA, "M-ALERTA", "280131", None) }),
        &contexto(&l, alertas),
    );
    assert!(!contradice.ok);
    assert!(contradice
        .atencion
        .iter()
        .any(|a| a.codigo == "LOTE_CONTRADICE_CODIGO"));
}

#[test]
fn e_brecha_una_alerta_posterior_sobre_una_caja_ya_en_uso_no_la_excluye_del_reparto() {
    let metformina = escenario_a().metformina;
    let alertas = [json!({ "cn": CN_METFORMINA, "lote": "M-A", "referencia": "R_30/2026" })];
    // el reparto (del glue) no conoce las alertas: sigue usando la caja con alerta
    let meds = vec![metformina.clone()];
    let p = preparar(&CfgPrep::nueva(14, &meds));
    assert!(p.repartos[0]
        .lineas
        .iter()
        .any(|l| caja_de(&metformina, l.envase_id).lote == "M-A"));
    assert!(p.validable);
    assert_eq!(alertas.len(), 1);
}

/// `todo` del TS: busca `envasesAfectadosPorAlertas` en entrada-envase, que no existe. El cruce existe hoy en
/// `alertas_calidad::envases_afectados` (y `evaluar_preparacion` lo usa), pero la prueba del TS sigue fallando
/// porque mira en otro módulo; aquí no se puede ni escribir (no compila), así que queda ignorada con su motivo.
#[test]
#[ignore = "todo (igual que en el TS): ningún módulo cruza alertasCalidad con Envase[] ya custodiados (busca entrada_envase::envases_afectados_por_alertas)"]
fn e_deberia_existir_un_cruce_alertas_por_cajas_en_uso_antes_de_validar() {
    panic!("entrada_envase no tiene envases_afectados_por_alertas");
}

// ════════════════════════════ ESCENARIO (f) ════════════════════════════

#[test]
fn f_etiqueta_bloqueada_si_falta_el_lote_o_la_caducidad_de_cualquier_medicamento() {
    let meds = escenario_a().meds();
    let p = preparar(&CfgPrep::nueva(14, &meds));
    let cad = p.caducidad.caducidad_spd.clone().unwrap();
    // control: completa, imprimible
    assert!(render(&plantilla_a4(), &datos_etiqueta(&p, &cad, None)).imprimible);

    for nombre in meds.iter().map(|m| m.nombre.clone()) {
        for campo in ["lote", "caducidad"] {
            let mut tomas = p.tomas_etiqueta.clone();
            let t = tomas
                .iter_mut()
                .find(|x| x.medicamentos.iter().any(|m| m.nombre == nombre))
                .unwrap();
            let m = t
                .medicamentos
                .iter_mut()
                .find(|m| m.nombre == nombre)
                .unwrap();
            if campo == "lote" {
                m.lote = String::new();
            } else {
                m.caducidad = String::new();
            }
            let r = render(&plantilla_a4(), &datos_etiqueta(&p, &cad, Some(&tomas)));
            assert!(!r.imprimible, "{nombre} sin {campo}");
            assert!(
                r.faltan.iter().any(|f| f.contains("lote_caducidad")),
                "{nombre} sin {campo}: faltan={:?}",
                r.faltan
            );
            assert!(r.html.contains(if campo == "lote" {
                "⟦lote⟧"
            } else {
                "⟦caducidad⟧"
            }));
        }
    }
    // lote en blanco con espacios también cuenta como falta
    let mut tomas = p.tomas_etiqueta.clone();
    tomas[0].medicamentos[0].lote = "   ".into();
    assert!(!render(&plantilla_a4(), &datos_etiqueta(&p, &cad, Some(&tomas))).imprimible);
    // y sin caducidad del SPD (variable de la plantilla)
    assert!(!render(&plantilla_a4(), &datos_etiqueta(&p, "", None)).imprimible);
}

#[test]
fn f_la_entrada_de_envase_nunca_deja_pasar_un_envase_sin_lote_o_sin_caducidad() {
    let l = libro(&[CN_METFORMINA]);
    let codigos = |r: &ResultadoEntrada| {
        r.bloqueos
            .iter()
            .map(|b| b.codigo.clone())
            .collect::<Vec<_>>()
    };
    let sin_lote = validar(
        json!({ "cn": CN_METFORMINA, "caducidad": "2028-01-31", "unidades": 10, "hoy": HOY }),
        &contexto(&l, json!([])),
    );
    assert_eq!(codigos(&sin_lote), ["FALTA_LOTE"]);
    let sin_cad = validar(
        json!({ "cn": CN_METFORMINA, "lote": "X", "unidades": 10, "hoy": HOY }),
        &contexto(&l, json!([])),
    );
    assert_eq!(codigos(&sin_cad), ["FALTA_CADUCIDAD"]);
    let caducada = validar(
        json!({ "cn": CN_METFORMINA, "lote": "X", "caducidad": "2026-10-01", "unidades": 10, "hoy": HOY }),
        &contexto(&l, json!([])),
    );
    assert!(caducada.bloqueos.iter().any(|b| b.codigo == "CADUCADO"));
    // lectura ambigua (sin GS entre lote y serie): bloquea y no inventa
    let ambiguo = validar(
        json!({ "cn": "", "unidades": 10, "hoy": HOY, "lecturaDatamatrix": dm(CN_METFORMINA, "AB12", "280131", None) + "21SER9" }),
        &contexto(&l, json!([])),
    );
    assert!(!ambiguo.ok);
    assert!(ambiguo
        .bloqueos
        .iter()
        .any(|b| b.codigo == "LECTURA_AMBIGUA"));
    // serie duplicada
    let mut dup_libro = libro(&[CN_METFORMINA]);
    dup_libro.existentes.push(EnvaseExistente {
        cn: CN_METFORMINA.into(),
        numero_serie: Some("SA1".into()),
        lote: "M-A".into(),
        estado: "en_uso".into(),
    });
    let dup = validar(
        json!({ "cn": "", "unidades": 10, "hoy": HOY, "lecturaDatamatrix": dm(CN_METFORMINA, "M-A", "270228", Some("SA1")) }),
        &contexto(&dup_libro, json!([])),
    );
    assert!(dup.bloqueos.iter().any(|b| b.codigo == "SERIE_REPETIDA"));
}

#[test]
fn f_brecha_la_plantilla_de_docs07_100x150_no_admite_las_tomas_de_14_dias() {
    let meds = escenario_a().meds();
    let p = preparar(&CfgPrep::nueva(14, &meds));
    assert_eq!(validar_plantilla(&plantilla_doc07()), Vec::<String>::new());
    let r = render(&plantilla_doc07(), &datos_etiqueta(&p, "2026-11-17", None));
    assert!(!r.cabe);
    assert!(!r.imprimible);
    assert!(r.problemas.iter().any(|x| x.contains("no cabe")));
    // con 3 días sí cabe (la plantilla funciona; es una cuestión de tamaño)
    let meds3 = vec![meds[0].clone()];
    let p3 = preparar(&CfgPrep::nueva(3, &meds3));
    let r3 = render(&plantilla_doc07(), &datos_etiqueta(&p3, "2026-11-17", None));
    assert!(r3.imprimible, "{}", r3.problemas.join(" | "));
}

#[test]
fn f_brecha_la_columna_descripcion_de_la_plantilla_docs07_no_se_imprime_en_ningun_sitio() {
    let meds = vec![escenario_a().metformina];
    let p = preparar(&CfgPrep::nueva(3, &meds));
    let filas = filas_tabla_tomas(&p.tomas_etiqueta);
    assert!(
        serde_json::to_value(&filas[0])
            .unwrap()
            .get("descripcion")
            .is_none(),
        "FilaTomas no tiene descripción física"
    );
    let r = render(&plantilla_doc07(), &datos_etiqueta(&p, "2026-11-17", None));
    assert!(!regex::Regex::new("(?i)blanc|redond|ranur|descripci")
        .unwrap()
        .is_match(&r.html));
}

// ════════════════════════════ ESCENARIO (g) ════════════════════════════

#[test]
fn g_periodo_que_empieza_en_miercoles_inicio_convencional_vs_cronologico() {
    assert_eq!(dow(INICIO), 3);
    let op = |m| OpcionesDisposicionParcial {
        inicio_dia: Some(m),
        ..Default::default()
    };
    let conv = construir_mapas(INICIO, 14.0, &momentos(), op(InicioDia::Convencional)).unwrap();
    let cron = construir_mapas(INICIO, 14.0, &momentos(), op(InicioDia::Cronologico)).unwrap();
    assert_eq!(conv.len(), 2);
    assert_eq!(cron.len(), 2);

    // convencional: filas = lunes … domingo; la fila del lunes lleva el lunes SIGUIENTE (9-nov)
    assert_eq!(
        conv[0]
            .filas
            .iter()
            .map(|f| f.dia_semana)
            .collect::<Vec<_>>(),
        (1..=7).map(Some).collect::<Vec<_>>()
    );
    assert_eq!(
        conv[0]
            .filas
            .iter()
            .map(|f| f.fecha.clone().unwrap())
            .collect::<Vec<_>>(),
        [
            "2026-11-09",
            "2026-11-10",
            "2026-11-04",
            "2026-11-05",
            "2026-11-06",
            "2026-11-07",
            "2026-11-08"
        ]
    );
    // cronológico: la primera fila es el miércoles de inicio
    assert_eq!(
        cron[0]
            .filas
            .iter()
            .map(|f| f.fecha.clone().unwrap())
            .collect::<Vec<_>>(),
        rango(INICIO, 7)
    );
    assert_eq!(cron[0].filas[0].dia_semana, Some(3));

    // la misma toma cae en filas distintas según el modo, pero SIEMPRE en una celda con su fecha y momento
    let lunes9 = ubicar_toma(&conv, "2026-11-09", 1).unwrap();
    let lunes9c = ubicar_toma(&cron, "2026-11-09", 1).unwrap();
    assert_eq!(lunes9.mapa.indice, 0);
    assert_eq!(lunes9.celda.fila, 0); // fila del lunes
    assert_eq!(lunes9c.celda.fila, 5); // sexta fila cronológica
                                       // segundo blíster: 11-nov (miércoles) en ambos modos
    assert_eq!(ubicar_toma(&conv, "2026-11-11", 1).unwrap().mapa.indice, 1);
    assert_eq!(ubicar_toma(&cron, "2026-11-11", 1).unwrap().mapa.indice, 1);

    // unidades por celda == pauta, en ambos modos y sumando todos los medicamentos
    let meds = escenario_a().meds();
    for inicio_dia in [InicioDia::Convencional, InicioDia::Cronologico] {
        let p = preparar(&CfgPrep {
            inicio_dia: Some(inicio_dia),
            ..CfgPrep::nueva(14, &meds)
        });
        assert!(p.celdas_sin_ubicar.is_empty());
        let usadas = p
            .mapas
            .iter()
            .flat_map(|m| m.celdas.iter().filter(|c| c.usada))
            .count();
        assert_eq!(usadas, 14 * 3);
        assert!(p.validable, "{}", p.motivos.join(" | "));
    }
}

#[test]
fn g_convencional_con_periodo_de_10_dias_desde_un_miercoles_el_segundo_blister_solo_rellena_3_filas(
) {
    let conv = construir_mapas(
        INICIO,
        10.0,
        &momentos(),
        OpcionesDisposicionParcial {
            inicio_dia: Some(InicioDia::Convencional),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(conv.len(), 2);
    assert_eq!(conv[1].desde, "2026-11-11");
    assert_eq!(conv[1].hasta, "2026-11-13");
    assert_eq!(
        conv[1].filas.iter().filter(|f| f.fecha.is_some()).count(),
        3
    );
    assert_eq!(conv[1].celdas.iter().filter(|c| c.usada).count(), 3 * 3);
    // el semanal (lunes) del 9-nov cae en el primer blíster, el del 16 queda fuera del periodo de 10 días
    let tomas = tomas_del_periodo(&pauta_alendronato(), INICIO, &sumar(INICIO, 9)).unwrap();
    assert_eq!(
        tomas.iter().map(|t| t.fecha.as_str()).collect::<Vec<_>>(),
        ["2026-11-09"]
    );
}

// ════════════════════════════ CADUCIDAD: modo 30 días ════════════════════════════

#[test]
fn modo_30_dias_exige_ajuste_activo_y_justificacion_queda_marcado_como_fuera_de_estandar() {
    let meds = escenario_a().meds();
    // 28 días de periodo; cajas suficientes (se amplía metformina)
    let ampliadas: Vec<Med> = meds
        .iter()
        .map(|m| {
            let mut c = m.clone();
            for e in &mut c.envases {
                e.unidades_restantes = e.unidades_restantes * 2.0 + 4.0;
            }
            c
        })
        .collect();
    let base = || CfgPrep::nueva(28, &ampliadas);
    let fin28 = sumar(INICIO, 27);

    // 14 días de validez no alcanzan para 28 días de periodo
    let p14 = preparar(&base());
    assert!(p14.caducidad.ok);
    assert!(!p14.cabe);
    assert!(!p14.validable);

    // 30 días sin activar el ajuste
    let sin_ajuste = preparar(&CfgPrep {
        dias_validez: Some(30.0),
        ..base()
    });
    assert!(!sin_ajuste.caducidad.ok);
    assert!(!sin_ajuste.validable);

    // activado pero sin justificación
    let sin_just = preparar(&CfgPrep {
        dias_validez: Some(30.0),
        validez_extendida_permitida: Some(true),
        ..base()
    });
    assert!(!sin_just.caducidad.ok);
    assert!(sin_just
        .caducidad
        .errores
        .iter()
        .any(|e| e.contains("justificación")));
    assert!(!sin_just.validable);

    // activado y justificado
    let justificacion = "Paciente en residencia, reposición mensual coordinada con el centro.";
    let ok = preparar(&CfgPrep {
        dias_validez: Some(30.0),
        validez_extendida_permitida: Some(true),
        justificacion: Some(justificacion.into()),
        ..base()
    });
    assert!(ok.caducidad.ok);
    assert!(ok.caducidad.fuera_de_estandar);
    assert_eq!(ok.caducidad.caducidad_spd, Some(sumar(PREPARACION, 29)));
    assert_eq!(ok.fin, fin28);
    assert!(ok.cabe);
    assert_eq!(ok.mapas.len(), 4);
    assert!(ok.validable, "{}", ok.motivos.join(" | "));
    assert!(!ok.caducidad.avisos.is_empty());

    // el invariante de unidades se mantiene en 4 blísteres
    let mut en_celdas = 0.0;
    for t in ok.tomas.iter().flatten() {
        assert!(ubicar_toma(&ok.mapas, &t.fecha, t.momento_id).is_some());
        en_celdas += round_js(t.unidades * 4.0);
    }
    assert_eq!(
        en_celdas / 4.0,
        ok.repartos
            .iter()
            .map(|r| suma_unidades(r.lineas.iter().map(|l| l.unidades)))
            .sum::<f64>()
    );

    // la desviación y su justificación quedan en la auditoría
    let e = crear_entrada(
        &datos_auditoria(
            "2026-11-03T09:00:00.000Z".into(),
            7,
            "preparacion.validez_extendida",
            "preparacion",
            Some("SPD-8F3K".into()),
            Value::Null,
            json!({ "diasValidez": 30, "fueraDeEstandar": ok.caducidad.fuera_de_estandar, "caducidadSpd": ok.caducidad.caducidad_spd }),
            Some(justificacion.into()),
        ),
        HASH_GENESIS,
    )
    .unwrap();
    let v = verificar_cadena(std::slice::from_ref(&e));
    assert!(v.ok && v.primer_error.is_none());
    assert_eq!(e.motivo.as_deref(), Some(justificacion));
}

#[test]
fn limite_de_caducidad_un_lote_que_caduca_durante_el_periodo_hace_imposible_el_periodo_completo() {
    // si el reparto usa una caja, su caducidad >= fin; por tanto la caducidad del SPD >= fin siempre que validez >= periodo
    let meds = escenario_a().meds();
    let p = preparar(&CfgPrep::nueva(14, &meds));
    let mut cads: Vec<String> = p
        .repartos
        .iter()
        .enumerate()
        .flat_map(|(i, r)| r.lineas.iter().map(move |l| (i, l.envase_id)))
        .map(|(i, id)| caja_de(&meds[i], id).caducidad.clone())
        .collect();
    cads.sort();
    assert!(cads[0] >= p.fin);
    assert!(p.cabe);
}

#[test]
fn convencion_14_dias_estricta_el_dia_de_preparacion_cuenta_15_dias_de_periodo_no_caben_con_validez_14(
) {
    // preparación 4-nov: caducidad = 4+13 = 17-nov (14 días naturales: 4…17)
    let c = calcular_caducidad_spd(&EntradaCaducidad {
        caducidades_lotes: vec!["2027-12-31".into()],
        fecha_preparacion: INICIO.into(),
        dias_validez: 14.0,
        validez_extendida_permitida: false,
        justificacion: None,
    });
    assert_eq!(c.caducidad_spd.as_deref(), Some("2026-11-17"));
    assert!(periodo_cabe(
        "2026-11-17",
        c.caducidad_spd.as_deref().unwrap()
    ));
    assert!(!periodo_cabe(
        "2026-11-18",
        c.caducidad_spd.as_deref().unwrap()
    ));
}

// ════════════════════════════ ENTRADA ↔ REPARTO ════════════════════════════

#[test]
fn dos_cajas_del_mismo_lote_habitual_entran_por_la_entrada_y_el_reparto_las_acepta_series_distintas(
) {
    let mut l = libro(&[CN_METFORMINA]);
    let e1 = entrar_caja(
        &mut l,
        1,
        1,
        json!({ "cn": CN_METFORMINA, "lote": "L-REPE", "caducidad": "2028-01-31", "unidades": 10, "hoy": HOY }),
    );
    let e2 = entrar_caja(
        &mut l,
        2,
        1,
        json!({ "cn": CN_METFORMINA, "lote": "L-REPE", "caducidad": "2028-01-31", "unidades": 10, "hoy": HOY }),
    ); // sin serie: pasa
    let e3 = entrar_caja(
        &mut l,
        3,
        1,
        json!({ "cn": "", "unidades": 10, "hoy": HOY, "lecturaDatamatrix": dm(CN_METFORMINA, "L-REPE", "280131", Some("S-OTRA")) }),
    );
    assert!(e1.lote == e2.lote && e1.lote == e3.lote);
    let meds = vec![Med {
        nombre: "Mismo lote".into(),
        tratamiento_id: 1,
        versiones: vec![diaria(1, 1.0)],
        envases: vec![e1, e2, e3],
    }];
    let p = preparar(&CfgPrep::nueva(14, &meds));
    assert!(p.repartos[0].ok, "{}", p.repartos[0].errores.join(" | "));
    assert_eq!(
        suma_unidades(p.repartos[0].lineas.iter().map(|l| l.unidades)),
        14.0
    );
    // dos cajas distintas con el mismo lote → la etiqueta lo lista (por línea), sin fusionar ni perder unidades
    let filas = filas_tabla_tomas(&p.tomas_etiqueta);
    assert_eq!(suma_unidades(filas.iter().map(|f| f.unidades)), 14.0);
    assert!(filas.iter().all(|f| f.lote == "L-REPE"));
}

#[test]
fn cn_datamatrix_cn_con_digito_de_control_y_cn_a_secas_dan_el_mismo_cn_de_6_digitos() {
    let l = libro(&[CN_METFORMINA]);
    for cn in [CN_METFORMINA.to_string(), format!("{CN_METFORMINA}0")] {
        let r = validar(
            json!({ "cn": cn, "lote": "A", "caducidad": "2028-01-31", "unidades": 1, "hoy": HOY }),
            &contexto(&l, json!([])),
        );
        assert_eq!(
            r.envase_normalizado.as_ref().map(|e| e.cn.as_str()),
            Some(CN_METFORMINA),
            "cn={cn}: {}",
            serde_json::to_string(&r.bloqueos).unwrap()
        );
    }
    let d = validar(
        json!({ "cn": "", "unidades": 1, "hoy": HOY, "lecturaDatamatrix": dm(CN_METFORMINA, "A", "280131", None) }),
        &contexto(&l, json!([])),
    );
    assert_eq!(
        d.envase_normalizado.map(|e| e.cn),
        Some(CN_METFORMINA.to_string())
    );
    // un CN que no es de 6 dígitos nunca llega al reparto
    let mal = validar(
        json!({ "cn": "12345", "lote": "A", "caducidad": "2028-01-31", "unidades": 1, "hoy": HOY }),
        &contexto(&l, json!([])),
    );
    assert!(!mal.ok);
}

#[test]
fn cantidades_en_cuartos_unidades_0_25_viajan_intactas_de_pauta_a_reparto_a_etiqueta_a_auditoria() {
    let med = Med {
        nombre: "Fraccionable".into(),
        tratamiento_id: 1,
        versiones: vec![pauta(
            json!({ "vigenteDesde": INICIO, "patron": "diario", "dosis": [{ "momentoId": 1, "unidades": 0.25 }, { "momentoId": 3, "unidades": 0.75 }] }),
        )],
        envases: vec![
            envase(1, "Q1", "2027-06-30", 3.25),
            envase(2, "Q2", "2027-09-30", 20.0),
        ],
    };
    let meds = vec![med.clone()];
    let p = preparar(&CfgPrep::nueva(14, &meds));
    assert_eq!(suma_unidades(p.tomas[0].iter().map(|t| t.unidades)), 14.0);
    assert_eq!(
        suma_unidades(p.repartos[0].lineas.iter().map(|l| l.unidades)),
        14.0
    );
    assert_eq!(
        suma_unidades(
            filas_tabla_tomas(&p.tomas_etiqueta)
                .iter()
                .map(|f| f.unidades)
        ),
        14.0
    );
    assert!(validar_pauta(&med.versiones[0]).is_empty());
    assert!(avisos_pauta(&med.versiones[0], None)
        .iter()
        .any(|a| a.contains("fracciones")));
    let r = render(&plantilla_a4(), &datos_etiqueta(&p, "2026-11-17", None));
    // BRECHA menor: la etiqueta imprime el decimal con punto («×0.25») en un documento en español
    assert!(r.html.contains("×0.25"));
    let crear = crear_entrada(
        &datos_auditoria(
            "2026-11-03T09:00:00.000Z".into(),
            1,
            "x",
            "e",
            None,
            Value::Null,
            serde_json::to_value(&p.repartos[0]).unwrap(),
            None,
        ),
        HASH_GENESIS,
    );
    assert!(crear.is_ok());
}

// ════════════════════════════ AUDITORÍA ↔ RESULTADOS ════════════════════════════

#[test]
fn auditar_el_resultado_de_un_spd_no_valido_deberia_funcionar_un_rechazo_tambien_se_audita() {
    let fallo = calcular_caducidad_spd(&EntradaCaducidad {
        caducidades_lotes: vec!["2026-10-01".into()],
        fecha_preparacion: PREPARACION.into(),
        dias_validez: 14.0,
        validez_extendida_permitida: false,
        justificacion: None,
    });
    assert!(crear_entrada(
        &datos_auditoria(
            "2026-11-03T09:00:00.000Z".into(),
            1,
            "preparacion.caducidad",
            "preparacion",
            Some("x".into()),
            Value::Null,
            serde_json::to_value(&fallo).unwrap(),
            None
        ),
        HASH_GENESIS,
    )
    .is_ok());
}

#[test]
fn auditoria_resultados_de_entrada_ok_y_bloqueo_reparto_y_etiqueta_son_serializables() {
    let l = libro(&[CN_METFORMINA]);
    let ok = validar(
        json!({ "cn": "", "unidades": 10, "hoy": HOY, "lecturaDatamatrix": dm(CN_METFORMINA, "M-A", "280131", Some("S1")) }),
        &contexto(&l, json!([])),
    );
    let bloq = validar(
        json!({ "cn": CN_METFORMINA, "caducidad": "2028-01-31", "unidades": 10, "hoy": HOY }),
        &contexto(&l, json!([])),
    );
    let meds = escenario_a().meds();
    let p = preparar(&CfgPrep::nueva(14, &meds));
    let etq = render(&plantilla_a4(), &datos_etiqueta(&p, "2026-11-17", None));
    let mut cadena: Vec<EntradaAuditoria> = Vec::new();
    let despueses = [
        serde_json::to_value(&ok).unwrap(),
        serde_json::to_value(&bloq).unwrap(),
        serde_json::to_value(&p.repartos[0]).unwrap(),
        serde_json::to_value(&p.caducidad).unwrap(),
        json!({ "problemas": etq.problemas, "faltan": etq.faltan, "imprimible": etq.imprimible }),
    ];
    for (i, despues) in despueses.into_iter().enumerate() {
        let previo = cadena
            .last()
            .map_or(HASH_GENESIS.to_string(), |e| e.hash.clone());
        cadena.push(
            crear_entrada(
                &datos_auditoria(
                    format!("2026-11-03T09:00:0{i}.000Z"),
                    1,
                    "a",
                    "e",
                    Some((i + 1).to_string()),
                    Value::Null,
                    despues,
                    None,
                ),
                &previo,
            )
            .unwrap(),
        );
    }
    let v = verificar_cadena(&cadena);
    assert!(v.ok && v.primer_error.is_none());
}

#[test]
fn auditoria_los_datos_clinicos_del_reparto_no_se_enmascaran_por_error_y_los_secretos_si() {
    let e = crear_entrada(
        &DatosEntrada {
            campos_ocultos: Some(vec!["hash_clave".into()]),
            ..datos_auditoria(
                "2026-11-03T09:00:00.000Z".into(),
                1,
                "usuario.cambio_clave",
                "usuario",
                Some("1".into()),
                json!({ "hash_clave": "abc" }),
                json!({ "hash_clave": "def", "lote": "M-A" }),
                None,
            )
        },
        HASH_GENESIS,
    )
    .unwrap();
    assert_eq!(e.antes, json!({ "hash_clave": "***" }));
    assert_eq!(e.despues, json!({ "hash_clave": "***", "lote": "M-A" }));
}
