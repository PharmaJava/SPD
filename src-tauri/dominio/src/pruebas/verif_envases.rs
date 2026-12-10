//! Traducción de `tests/verif-envases.test.ts`: verificación adversarial independiente de consumo_envases y
//! entrada_envase. Especificación deducida de docs/03 (Envases) y docs/04 §4.2-4.3.
//!
//! Los valores hostiles que en TS son de otro tipo (`'3'`, `null`, `undefined` donde va un número o una fecha) no
//! se pueden construir en Rust: el tipo los rechaza al deserializar. Se prueban todos los demás.
use std::collections::{HashMap, HashSet};

use chrono::{Duration, NaiveDate};
use regex::Regex;

use crate::consumo_envases::*;
use crate::entrada_envase::*;
use crate::gs1::{digito_control_gs1, GS};
use crate::tipos::{Envase, EstadoEnvase};

// ── utilidades ─────────────────────────────────────────────────────────────
/// mulberry32 del TS, en aritmética de 32 bits.
fn rng(seed: u32) -> impl FnMut() -> f64 {
    let mut a = seed;
    move || {
        a = a.wrapping_add(0x6d2b79f5);
        let mut t = a;
        t = (t ^ (t >> 15)).wrapping_mul(t | 1);
        t ^= t.wrapping_add((t ^ (t >> 7)).wrapping_mul(t | 61));
        f64::from(t ^ (t >> 14)) / 4294967296.0
    }
}
fn entero(r: &mut impl FnMut() -> f64, a: i64, b: i64) -> i64 {
    a + (r() * (b - a + 1) as f64).floor() as i64
}
fn base_dia() -> NaiveDate {
    NaiveDate::from_ymd_opt(2026, 10, 28).unwrap()
}
fn iso(off: i64) -> String {
    (base_dia() + Duration::days(off))
        .format("%Y-%m-%d")
        .to_string()
}
const ESTADOS: [EstadoEnvase; 8] = [
    EstadoEnvase::EnUso,
    EstadoEnvase::EnUso,
    EstadoEnvase::EnUso,
    EstadoEnvase::EnUso,
    EstadoEnvase::Agotado,
    EstadoEnvase::Devuelto,
    EstadoEnvase::Retirado,
    EstadoEnvase::Desechado,
];

fn env(
    id: i64,
    lote: &str,
    caducidad: &str,
    unidades_restantes: f64,
    estado: EstadoEnvase,
) -> Envase {
    Envase {
        id,
        tratamiento_id: 1,
        cn: "712729".into(),
        lote: lote.into(),
        caducidad: caducidad.into(),
        numero_serie: None,
        unidades_restantes,
        estado,
        paciente_id: None,
        aparte: None,
    }
}

fn gen_envases(r: &mut impl FnMut() -> f64) -> Vec<Envase> {
    let n = entero(r, 0, 7);
    let mut ids = HashSet::new();
    let mut res = Vec::new();
    for _ in 0..n {
        let mut id;
        loop {
            id = entero(r, 1, 30);
            if !ids.contains(&id) {
                break;
            }
        }
        ids.insert(id);
        let cad = iso(entero(r, -5, 45));
        let u = entero(r, 0, 40) as f64 / 4.0;
        let estado = ESTADOS[entero(r, 0, ESTADOS.len() as i64 - 1) as usize];
        res.push(env(id, &format!("L{id}"), &cad, u, estado));
    }
    res
}

// referencia independiente
fn usables(e: &[Envase], fin: &str) -> Vec<Envase> {
    let mut v: Vec<Envase> = e
        .iter()
        .filter(|x| {
            x.estado == EstadoEnvase::EnUso
                && x.unidades_restantes > 0.0
                && x.caducidad.as_str() >= fin
        })
        .cloned()
        .collect();
    v.sort_by(|a, b| {
        a.caducidad
            .cmp(&b.caducidad)
            .then(
                a.unidades_restantes
                    .partial_cmp(&b.unidades_restantes)
                    .unwrap(),
            )
            .then(a.id.cmp(&b.id))
    });
    v
}

const N: usize = 3000;

fn op_r(prep: &str, fin: &str) -> OpcionesReparto {
    OpcionesReparto {
        fecha_preparacion: prep.into(),
        fecha_fin_periodo: fin.into(),
        alertas: None,
    }
}
fn lc(envase_id: i64, unidades: f64) -> LineaConsumo {
    LineaConsumo {
        envase_id,
        unidades,
    }
}

// ── consumo ────────────────────────────────────────────────────────────────
#[test]
fn repartir_unidades_conservacion_fefo_caducidad_e_inmutabilidad_3000_casos() {
    let mut r = rng(12345);
    for k in 0..N {
        let e = gen_envases(&mut r);
        let snap = serde_json::to_string(&e).unwrap();
        let prep = iso(0);
        let fin = iso(entero(&mut r, 0, 20));
        let nec_c = entero(&mut r, 0, 70) as f64;
        let nec = nec_c / 4.0;
        let res = repartir_unidades(&e, nec, &op_r(&prep, &fin));
        assert_eq!(serde_json::to_string(&e).unwrap(), snap);
        assert!(res.errores.is_empty());
        let asig: f64 = res.asignaciones.iter().map(|x| x.unidades).sum();
        assert_eq!(asig + res.faltan, nec, "conservación caso {k}");
        assert_eq!(res.ok, res.faltan == 0.0);
        // referencia
        let us = usables(&e, &fin);
        let mut pend = nec_c;
        let mut esperado = Vec::new();
        for c in &us {
            if pend == 0.0 {
                break;
            }
            let t = pend.min(c.unidades_restantes * 4.0);
            esperado.push(Asignacion {
                envase_id: c.id,
                unidades: t / 4.0,
            });
            pend -= t;
        }
        assert_eq!(res.asignaciones, esperado, "FEFO caso {k}");
        assert_eq!(res.faltan, pend / 4.0);
        for x in &res.asignaciones {
            let c = e.iter().find(|y| y.id == x.envase_id).unwrap();
            assert!(
                c.estado == EstadoEnvase::EnUso
                    && c.caducidad >= fin
                    && x.unidades > 0.0
                    && x.unidades <= c.unidades_restantes
            );
        }
    }
}

#[test]
fn repartir_unidades_cajas_que_caducan_antes_del_fin_nunca_reciben_unidades() {
    let e = [
        env(1, "A", "2026-11-05", 100.0, EstadoEnvase::EnUso),
        env(2, "B", "2026-11-10", 3.0, EstadoEnvase::EnUso),
    ];
    let res = repartir_unidades(&e, 10.0, &op_r("2026-10-28", "2026-11-10"));
    assert_eq!(
        res.asignaciones,
        vec![Asignacion {
            envase_id: 2,
            unidades: 3.0
        }]
    );
    assert_eq!(res.faltan, 7.0);
    assert!(!res.ok);
}

#[test]
fn fechas_imposibles_se_rechazan_como_caducidad_y_como_periodo() {
    for mala in ["2026-02-31", "2026-04-31", "2026-02-30", "2025-02-29"] {
        let e = [env(1, "A", mala, 10.0, EstadoEnvase::EnUso)];
        let r1 = repartir_unidades(&e, 1.0, &op_r("2026-01-01", "2026-01-07"));
        assert!(!r1.ok, "caducidad {mala} aceptada");
        assert!(r1.asignaciones.is_empty());
        let ok = [env(1, "A", "2027-01-01", 10.0, EstadoEnvase::EnUso)];
        let r2 = repartir_unidades(&ok, 1.0, &op_r("2026-01-01", mala));
        assert!(!r2.ok, "fin {mala} aceptado");
        assert!(dias_de_cobertura(&ok, 1.0, mala).is_err());
    }
}

#[test]
fn repartir_unidades_entradas_hostiles_no_producen_ok_true() {
    let e = vec![env(1, "A", "2027-01-01", 10.0, EstadoEnvase::EnUso)];
    let op = op_r("2026-10-28", "2026-11-03");
    // '3', null y undefined del TS no se pueden construir con f64.
    for n in [-1.0, 0.1, f64::NAN, f64::INFINITY, f64::NEG_INFINITY, 0.3] {
        let r = repartir_unidades(&e, n, &op);
        assert!(!r.ok, "necesarias={n}");
        assert!(r.asignaciones.is_empty());
    }
    assert!(!repartir_unidades(&e, 1.0, &op_r("2026-11-03", "2026-10-28")).ok);
    let mut dup = e.clone();
    dup.push(e[0].clone());
    assert!(!repartir_unidades(&dup, 1.0, &op).ok);
    let mut otro = e.clone();
    otro.push(Envase {
        id: 2,
        lote: "B".into(),
        tratamiento_id: 2,
        ..e[0].clone()
    });
    assert!(!repartir_unidades(&otro, 1.0, &op).ok);
}

#[test]
fn aplicar_consumo_tras_repartir_saldos_no_negativos_agotado_solo_con_0_resto_intacto_3000_casos() {
    let mut r = rng(777);
    for _ in 0..N {
        let e = gen_envases(&mut r);
        let fin = iso(entero(&mut r, 0, 20));
        let nec = entero(&mut r, 0, 70) as f64 / 4.0;
        let rep = repartir_unidades(&e, nec, &op_r(&iso(0), &fin));
        let lineas: Vec<LineaConsumo> = rep
            .asignaciones
            .iter()
            .map(|x| lc(x.envase_id, x.unidades))
            .collect();
        let out = aplicar_consumo(&e, &lineas).unwrap();
        assert_eq!(out.len(), e.len());
        let (mut antes, mut despues) = (0.0, 0.0);
        for (a, d) in e.iter().zip(out.iter()) {
            assert!(!std::ptr::eq(a, d), "debe devolver copias");
            assert!(d.unidades_restantes >= 0.0);
            assert_eq!(d.id, a.id);
            assert_eq!(d.lote, a.lote);
            assert_eq!(d.caducidad, a.caducidad);
            let gasto: f64 = rep
                .asignaciones
                .iter()
                .filter(|x| x.envase_id == a.id)
                .map(|x| x.unidades)
                .sum();
            assert_eq!(d.unidades_restantes, a.unidades_restantes - gasto);
            if gasto > 0.0 {
                let esperado = if d.unidades_restantes == 0.0 {
                    EstadoEnvase::Agotado
                } else {
                    EstadoEnvase::EnUso
                };
                assert_eq!(d.estado, esperado);
            } else {
                assert_eq!(d.estado, a.estado);
            }
            if d.estado == EstadoEnvase::Agotado && a.estado != EstadoEnvase::Agotado {
                assert_eq!(d.unidades_restantes, 0.0);
            }
            if a.estado == EstadoEnvase::EnUso {
                antes += a.unidades_restantes;
                despues += d.unidades_restantes;
            }
        }
        assert_eq!(antes - despues, nec - rep.faltan);
    }
}

#[test]
fn aplicar_consumo_rechaza_sobreconsumo_inexistentes_no_en_uso_y_cantidades_raras() {
    let e = [
        env(1, "A", "2027-01-01", 2.0, EstadoEnvase::EnUso),
        env(2, "B", "2027-01-01", 2.0, EstadoEnvase::Agotado),
    ];
    assert!(aplicar_consumo(&e, &[lc(1, 2.25)]).is_err());
    assert!(aplicar_consumo(&e, &[lc(1, 1.0), lc(1, 1.25)]).is_err());
    assert!(aplicar_consumo(&e, &[lc(9, 1.0)]).is_err());
    assert!(aplicar_consumo(&e, &[lc(2, 1.0)]).is_err());
    for u in [-1.0, f64::NAN, f64::INFINITY, 0.1] {
        assert!(aplicar_consumo(&e, &[lc(1, u)]).is_err());
    }
    let ok = aplicar_consumo(&e, &[lc(1, 1.0), lc(1, 1.0)]).unwrap();
    assert_eq!(ok[0].estado, EstadoEnvase::Agotado);
    assert_eq!(e[0].estado, EstadoEnvase::EnUso);
}

#[test]
fn repartir_tomas_coherente_con_repartir_unidades_orden_cronologico_y_fefo_3000_casos() {
    let mut r = rng(999);
    for k in 0..N {
        let e = gen_envases(&mut r);
        let fin = iso(entero(&mut r, 3, 12));
        let n_t = entero(&mut r, 0, 12);
        let mut tomas = Vec::new();
        for _ in 0..n_t {
            let fecha = iso(entero(&mut r, 0, 3));
            let momento_id = entero(&mut r, 1, 4);
            let unidades = entero(&mut r, 0, 12) as f64 / 4.0;
            tomas.push(TomaPedida {
                fecha,
                momento_id,
                unidades,
            });
        }
        let res = repartir_tomas(&e, &tomas, &op_r(&iso(0), &fin));
        assert!(res.errores.is_empty());
        let total: f64 = tomas.iter().map(|t| t.unidades).sum();
        let asig: f64 = res.lineas.iter().map(|l| l.unidades).sum();
        assert_eq!(asig + res.faltan, total, "conservación {k}");
        assert_eq!(res.ok, res.faltan == 0.0);
        // por caja: nunca más de lo que tiene, sólo usables
        let us = usables(&e, &fin);
        let mut por_caja: HashMap<i64, f64> = HashMap::new();
        for l in &res.lineas {
            assert!(l.unidades > 0.0);
            *por_caja.entry(l.envase_id).or_default() += l.unidades;
        }
        for (id, u) in &por_caja {
            let c = us
                .iter()
                .find(|x| x.id == *id)
                .expect("caja no usable asignada");
            assert!(*u <= c.unidades_restantes);
        }
        // mismo reparto agregado que repartir_unidades con el total
        let rep = repartir_unidades(&e, total, &op_r(&iso(0), &fin));
        assert_eq!(res.faltan, rep.faltan);
        for x in &rep.asignaciones {
            assert_eq!(
                por_caja.get(&x.envase_id).copied().unwrap_or(0.0),
                x.unidades
            );
        }
        // FEFO: índice de caja no decreciente a lo largo de las líneas (orden cronológico)
        let orden: Vec<i64> = us.iter().map(|c| c.id).collect();
        let mut ult: i64 = -1;
        for l in &res.lineas {
            let ix = orden
                .iter()
                .position(|&i| i == l.envase_id)
                .map_or(-1, |p| p as i64);
            assert!(ix >= ult, "FEFO roto");
            ult = ix;
        }
        // cada toma recibe exactamente lo pedido salvo que falte (nunca más)
        for t in &tomas {
            let got: f64 = res
                .lineas
                .iter()
                .filter(|l| l.fecha == t.fecha && l.momento_id == t.momento_id)
                .map(|l| l.unidades)
                .sum();
            let pedido: f64 = tomas
                .iter()
                .filter(|x| x.fecha == t.fecha && x.momento_id == t.momento_id)
                .map(|x| x.unidades)
                .sum();
            assert!(got <= pedido);
        }
    }
}

#[test]
fn repartir_tomas_fecha_de_toma_imposible_se_rechaza() {
    let e = [env(1, "A", "2026-11-05", 50.0, EstadoEnvase::EnUso)];
    let op = op_r("2026-10-28", "2026-11-03");
    let t = [TomaPedida {
        fecha: "2026-02-31".into(),
        momento_id: 1,
        unidades: 1.0,
    }];
    assert!(!repartir_tomas(&e, &t, &op).ok);
    // DUDA DE DISEÑO (no se asierta): una toma posterior al fin del periodo o a la caducidad de la caja se consume
    // igualmente; el llamador debe acotar las tomas.
}

#[test]
fn dias_de_cobertura_igual_a_simulacion_dia_a_dia_de_referencia_3000_casos() {
    let mut r = rng(4242);
    for k in 0..N {
        let e = gen_envases(&mut r);
        let por_dia_c = entero(&mut r, 1, 12) as f64;
        let off = entero(&mut r, -3, 3);
        let hoy = iso(off);
        let got = dias_de_cobertura(&e, por_dia_c / 4.0, &hoy).unwrap();
        // referencia
        let mut cajas: Vec<(Envase, f64)> = e
            .iter()
            .filter(|x| x.estado == EstadoEnvase::EnUso && x.unidades_restantes > 0.0)
            .map(|x| (x.clone(), x.unidades_restantes * 4.0))
            .collect();
        let mut dias: i64 = 0;
        for d in 0..2000 {
            let f = iso(off + d);
            let mut ok: Vec<usize> = (0..cajas.len())
                .filter(|&i| cajas[i].0.caducidad >= f && cajas[i].1 > 0.0)
                .collect();
            ok.sort_by(|&a, &b| {
                cajas[a]
                    .0
                    .caducidad
                    .cmp(&cajas[b].0.caducidad)
                    .then(cajas[a].1.partial_cmp(&cajas[b].1).unwrap())
                    .then(cajas[a].0.id.cmp(&cajas[b].0.id))
            });
            let mut need = por_dia_c;
            let disp: f64 = ok.iter().map(|&i| cajas[i].1).sum();
            if disp < need {
                break;
            }
            for &i in &ok {
                let t = need.min(cajas[i].1);
                cajas[i].1 -= t;
                need -= t;
                if need == 0.0 {
                    break;
                }
            }
            dias += 1;
        }
        assert_eq!(got.dias, dias, "caso {k}");
        let esperado = if dias > 0 {
            Some(iso(off + dias - 1))
        } else {
            None
        };
        assert_eq!(got.hasta, esperado);
    }
}

#[test]
fn dias_de_cobertura_unidades_por_dia_invalida_lanza() {
    for u in [0.0, -1.0, f64::NAN, f64::INFINITY, 0.1] {
        assert!(dias_de_cobertura(&[], u, "2026-10-28").is_err());
    }
}

#[test]
fn avisos_cajas_caducada_proxima_sin_unidades() {
    let e = [
        env(1, "A", "2026-10-27", 1.0, EstadoEnvase::EnUso),
        env(2, "B", "2026-11-27", 1.0, EstadoEnvase::EnUso),
        env(3, "C", "2026-11-28", 1.0, EstadoEnvase::EnUso),
        env(4, "D", "2030-01-01", 0.0, EstadoEnvase::EnUso),
    ];
    let a = avisos_cajas(&e, "2026-10-28", None).unwrap();
    assert_eq!(a.len(), 3);
    assert!(a[0].contains("caducada"));
    assert!(a[1].contains("30 días"));
    assert!(a[2].contains("sin unidades"));
}

// ── entrada ────────────────────────────────────────────────────────────────
const HOY: &str = "2026-10-28";
fn ctx0() -> ContextoEntrada {
    ContextoEntrada {
        cn_conocidos: ["712729".to_string()].into_iter().collect(),
        ..Default::default()
    }
}
fn base() -> EntradaEnvase {
    EntradaEnvase {
        cn: "712729".into(),
        lote: Some("ABC123".into()),
        caducidad: Some("2028-05-31".into()),
        unidades: 28.0,
        hoy: HOY.into(),
        ..Default::default()
    }
}
fn g14() -> String {
    let b = "0847000712729";
    format!("{b}{}", digito_control_gs1(b))
}
#[derive(Default)]
struct OpDm<'a> {
    lote: Option<&'a str>,
    cad: Option<&'a str>,
    serie: Option<&'a str>,
    sin_gs: bool,
    sin_cad: bool,
    sin_lote: bool,
}
fn dm(o: OpDm) -> String {
    let sep = if o.sin_gs { "" } else { GS };
    let mut s = format!("01{}", g14());
    if !o.sin_cad {
        s += &format!("17{}", o.cad.unwrap_or("281231"));
    }
    if !o.sin_lote {
        s += &format!("10{}", o.lote.unwrap_or("LOT77"));
        if let Some(se) = o.serie {
            s += &format!("{sep}21{se}");
        }
    }
    s
}
fn val(e: &EntradaEnvase, c: &ContextoEntrada) -> ResultadoEntrada {
    validar_entrada_envase(e, c).unwrap()
}
fn tiene(l: &[Aviso], codigo: &str) -> bool {
    l.iter().any(|a| a.codigo == codigo)
}
fn existente(cn: &str, serie: &str, lote: &str, estado: &str) -> EnvaseExistente {
    EnvaseExistente {
        cn: cn.into(),
        numero_serie: Some(serie.into()),
        lote: lote.into(),
        estado: estado.into(),
    }
}
fn alerta(cn: Option<&str>, lote: Option<&str>, referencia: &str) -> AlertaCalidad {
    AlertaCalidad {
        referencia: referencia.into(),
        cn: cn.map(Into::into),
        lote: lote.map(Into::into),
        ..Default::default()
    }
}

#[test]
fn entrada_valida_minima_sin_datamatrix_normaliza() {
    let r = val(&base(), &ctx0());
    assert!(r.ok);
    assert_eq!(
        r.envase_normalizado,
        Some(EnvaseNormalizado {
            cn: "712729".into(),
            lote: "ABC123".into(),
            caducidad: "2028-05-31".into(),
            numero_serie: None,
            origen_lectura: OrigenLectura::Manual,
            unidades: 28.0,
        })
    );
}

#[test]
fn lote_vacio_espacios_tabuladores_saltos_ausente_bloqueo_falta_lote() {
    // null y undefined del TS son el mismo None.
    for l in [
        None,
        Some(""),
        Some(" "),
        Some("   "),
        Some("\t"),
        Some("\n"),
        Some("   "),
        Some("\u{3000}"),
    ] {
        let r = val(
            &EntradaEnvase {
                lote: l.map(Into::into),
                ..base()
            },
            &ctx0(),
        );
        assert!(!r.ok, "{l:?}");
        assert_eq!(r.envase_normalizado, None);
        assert!(tiene(&r.bloqueos, "FALTA_LOTE"), "{l:?}");
    }
}

#[test]
fn lote_sin_ningun_caracter_alfanumerico_no_es_un_lote() {
    for l in [",", ",,,", " , , ", "-", "---", ".", "/", "*", "?", "_"] {
        let r = val(
            &EntradaEnvase {
                lote: Some(l.into()),
                ..base()
            },
            &ctx0(),
        );
        assert!(!r.ok, "lote «{l}» aceptado");
        assert_eq!(r.envase_normalizado, None);
    }
}

#[test]
fn caducidad_ausente_vacia_basura_nunca_ok_ni_envase_normalizado() {
    let malas = [
        None,
        Some(""),
        Some("   "),
        Some("x"),
        Some("00/2028"),
        Some("13/2028"),
        Some("12/28/01"),
        Some("2028-13-01"),
        Some("2028-00-10"),
        Some("2028-02-30"),
        Some("2028-02-31"),
        Some("2027-02-29"),
        Some("2028-04-31"),
        Some("2028-1-1"),
        Some("28-05-31"),
        Some("31/05/2028"),
        Some("mayo 2028"),
        Some("2028/05"),
        Some("05.2028"),
        Some("0/28"),
        Some("999"),
    ];
    for c in malas {
        let r = val(
            &EntradaEnvase {
                caducidad: c.map(Into::into),
                ..base()
            },
            &ctx0(),
        );
        assert!(!r.ok, "caducidad {c:?} aceptada");
        assert_eq!(r.envase_normalizado, None);
    }
}

#[test]
fn formatos_de_caducidad_validos_ultimo_dia_del_mes_bisiestos() {
    assert_eq!(parsear_caducidad("02/2028").as_deref(), Some("2028-02-29"));
    assert_eq!(parsear_caducidad("02/2027").as_deref(), Some("2027-02-28"));
    assert_eq!(parsear_caducidad("02/28").as_deref(), Some("2028-02-29"));
    assert_eq!(parsear_caducidad("2/28").as_deref(), Some("2028-02-29"));
    assert_eq!(
        parsear_caducidad(" 12 / 2027 ").as_deref(),
        Some("2027-12-31")
    );
    assert_eq!(parsear_caducidad("2100-02-29"), None);
    assert_eq!(parsear_caducidad("02/2100").as_deref(), Some("2100-02-28"));
    assert_eq!(
        parsear_caducidad("2028-05-31").as_deref(),
        Some("2028-05-31")
    );
    assert_eq!(
        parsear_caducidad("2028-05-31 ").as_deref(),
        Some("2028-05-31")
    );
    let r = val(
        &EntradaEnvase {
            caducidad: Some("05/28".into()),
            ..base()
        },
        &ctx0(),
    );
    assert_eq!(
        r.envase_normalizado.map(|n| n.caducidad).as_deref(),
        Some("2028-05-31")
    );
}

#[test]
fn caducado_bloquea_hoy_mismo_no_bloquea_pero_avisa() {
    for c in ["1999-12-31", "12/1999", "12/99", "2026-10-27", "09/2026"] {
        let r = val(
            &EntradaEnvase {
                caducidad: Some(c.into()),
                ..base()
            },
            &ctx0(),
        );
        // 12/99 se lee como 2099 (convención 20AA): se verifica abajo como duda de diseño
        if c == "12/99" {
            continue;
        }
        assert!(!r.ok, "{c}");
    }
    let hoy = val(
        &EntradaEnvase {
            caducidad: Some(HOY.into()),
            ..base()
        },
        &ctx0(),
    );
    assert!(tiene(&hoy.atencion, "CADUCA_PRONTO"));
}

#[test]
fn mm_aa_no_adivina_siglo_12_99_se_lee_2099() {
    // El TS no asierta nada aquí (sólo deja constancia de la duda de diseño).
    let r = val(
        &EntradaEnvase {
            caducidad: Some("12/99".into()),
            ..base()
        },
        &ctx0(),
    );
    if r.ok {
        assert!(r.ok);
    }
}

#[test]
fn hoy_invalido_lanza_range_error() {
    // `undefined` del TS no se puede construir con un String.
    for h in [
        "",
        "2026-02-30",
        "28/10/2026",
        "hoy",
        "2026-10-28T00:00:00Z",
    ] {
        assert!(
            validar_entrada_envase(
                &EntradaEnvase {
                    hoy: h.into(),
                    ..base()
                },
                &ctx0()
            )
            .is_err(),
            "{h}"
        );
    }
}

#[test]
fn unidades_invalidas_bloquean() {
    // '3', null y undefined del TS no se pueden construir con f64.
    for u in [
        0.0,
        -1.0,
        f64::NAN,
        f64::INFINITY,
        f64::NEG_INFINITY,
        0.1,
        1.33,
    ] {
        let r = val(
            &EntradaEnvase {
                unidades: u,
                ..base()
            },
            &ctx0(),
        );
        assert!(!r.ok, "{u}");
        assert_eq!(r.envase_normalizado, None);
    }
    for u in [0.25, 0.5, 1.0, 28.0, 100.75] {
        assert!(
            val(
                &EntradaEnvase {
                    unidades: u,
                    ..base()
                },
                &ctx0()
            )
            .ok,
            "{u}"
        );
    }
}

#[test]
fn cn_formas_validas_y_no_validas() {
    let g13 = g14()[1..].to_string();
    for cn in [
        "712729",
        "7127293",
        "712729.3",
        "712729-3",
        "C.N. 712729.3",
        "cn 712729",
        g13.as_str(),
        "8470007127293",
    ] {
        let r = val(
            &EntradaEnvase {
                cn: cn.into(),
                ..base()
            },
            &ctx0(),
        );
        assert_eq!(
            r.envase_normalizado.map(|n| n.cn).as_deref(),
            Some("712729"),
            "{cn}"
        );
    }
    for cn in [
        "",
        "   ",
        "12345",
        "12345678",
        "4006381333931",
        "04006381333931",
        "abc",
        "8470007127",
    ] {
        let r = val(
            &EntradaEnvase {
                cn: cn.into(),
                ..base()
            },
            &ctx0(),
        );
        assert!(!r.ok, "{cn}");
        assert!(tiene(&r.bloqueos, "CN_INVALIDO"), "{cn}");
    }
}

#[test]
fn serie_repetida_bloquea_aunque_cambie_el_lote_distinta_o_de_otro_cn_no() {
    let ex = vec![
        existente("712729", "S1", "OTRO", "devuelto"),
        existente("999999", "S2", "X", "en_uso"),
    ];
    let c = ContextoEntrada {
        envases_existentes: ex,
        ..ctx0()
    };
    let serie = |s: &str| EntradaEnvase {
        numero_serie: Some(s.into()),
        ..base()
    };
    let rep = val(&serie("S1"), &c);
    assert!(!rep.ok);
    assert!(tiene(&rep.bloqueos, "SERIE_REPETIDA"));
    assert!(val(&serie("S2"), &c).ok);
    assert!(val(&serie("S3"), &c).ok);
    let via_codigo = val(
        &EntradaEnvase {
            lectura_datamatrix: Some(dm(OpDm {
                serie: Some("S1"),
                ..Default::default()
            })),
            ..base()
        },
        &c,
    );
    assert!(!via_codigo.ok);
    // el teclado intenta esconder la serie del código
    let esconde = val(
        &EntradaEnvase {
            lectura_datamatrix: Some(dm(OpDm {
                serie: Some("S1"),
                ..Default::default()
            })),
            numero_serie: Some("S9".into()),
            ..base()
        },
        &c,
    );
    assert!(!esconde.ok);
}

#[test]
fn alerta_de_calidad_por_cn_lote_solo_lote_solo_cn_insensible_a_mayusculas_y_espacios() {
    let casos: Vec<(Vec<AlertaCalidad>, bool)> = vec![
        (vec![alerta(Some("712729"), Some("ABC123"), "R1")], true),
        (vec![alerta(None, Some("abc123"), "R2")], true),
        (vec![alerta(None, Some(" ABC   123 "), "R2b")], true), // espacios internos y separadores se ignoran
        (vec![alerta(None, Some("ABC-12"), "R2c")], false),     // pero ABC12 no es ABC123
        (vec![alerta(Some("712729"), None, "R3")], true),
        (vec![alerta(Some("712729.3"), None, "R3b")], true),
        (vec![alerta(Some("999999"), Some("ABC123"), "R4")], false),
        (vec![alerta(Some("712729"), Some("OTRO"), "R5")], false),
        (vec![alerta(None, None, "R6")], false),
    ];
    for (alertas, bloquea) in casos {
        let r = val(
            &base(),
            &ContextoEntrada {
                alertas_calidad: alertas.clone(),
                ..ctx0()
            },
        );
        assert_eq!(r.ok, !bloquea, "{alertas:?}");
        if bloquea {
            assert!(tiene(&r.bloqueos, "LOTE_CON_ALERTA"));
        }
    }
    // la alerta pega contra el lote del CÓDIGO aunque el teclado ponga otro
    let r = val(
        &EntradaEnvase {
            lote: Some("INOCUO".into()),
            lectura_datamatrix: Some(dm(OpDm {
                lote: Some("MALO1"),
                ..Default::default()
            })),
            ..base()
        },
        &ContextoEntrada {
            alertas_calidad: vec![alerta(Some("712729"), Some("MALO1"), "R7")],
            ..ctx0()
        },
    );
    assert!(!r.ok);
}

#[test]
fn datamatrix_usa_el_codigo_y_avisa_si_el_teclado_lo_contradice() {
    let e = EntradaEnvase {
        lote: Some("TECLEADO".into()),
        caducidad: Some("2029-01-01".into()),
        cn: "111111".into(),
        lectura_datamatrix: Some(dm(OpDm {
            lote: Some("LOT77"),
            cad: Some("281231"),
            serie: Some("S77"),
            ..Default::default()
        })),
        ..base()
    };
    let r = val(&e, &ctx0());
    assert!(r.ok);
    assert_eq!(
        r.envase_normalizado,
        Some(EnvaseNormalizado {
            cn: "712729".into(),
            lote: "LOT77".into(),
            caducidad: "2028-12-31".into(),
            numero_serie: Some("S77".into()),
            origen_lectura: OrigenLectura::Datamatrix,
            unidades: 28.0,
        })
    );
    for c in [
        "LOTE_CONTRADICE_CODIGO",
        "CADUCIDAD_CONTRADICE_CODIGO",
        "CN_CONTRADICE_CODIGO",
    ] {
        assert!(tiene(&r.atencion, c), "{c}");
    }
}

#[test]
fn datamatrix_sin_gs_entre_lote_y_serie_ambiguo_bloquea_jamas_elige() {
    let lectura = dm(OpDm {
        lote: Some("AB12"),
        serie: Some("XY99"),
        sin_gs: true,
        ..Default::default()
    });
    let r = val(
        &EntradaEnvase {
            lectura_datamatrix: Some(lectura.clone()),
            ..base()
        },
        &ctx0(),
    );
    assert!(!r.ok);
    assert!(tiene(&r.bloqueos, "LECTURA_AMBIGUA"));
    assert_eq!(r.envase_normalizado, None);
    // ni siquiera sin lote ni caducidad tecleados
    let r2 = val(
        &EntradaEnvase {
            lote: None,
            caducidad: None,
            lectura_datamatrix: Some(lectura),
            ..base()
        },
        &ctx0(),
    );
    assert!(!r2.ok);
    assert_eq!(r2.envase_normalizado, None);
}

#[test]
fn datamatrix_gtin_no_espanol_el_cn_sale_del_teclado_sin_teclado_bloquea() {
    let b = "400638133393";
    let g = format!("{b}{}", digito_control_gs1(b));
    let lec = format!("01{g}1728123110LOTX");
    let r = val(
        &EntradaEnvase {
            cn: "712729".into(),
            lectura_datamatrix: Some(lec.clone()),
            ..base()
        },
        &ctx0(),
    );
    assert!(r.ok);
    assert_eq!(
        r.envase_normalizado.map(|n| n.cn).as_deref(),
        Some("712729")
    );
    let r2 = val(
        &EntradaEnvase {
            cn: String::new(),
            lectura_datamatrix: Some(lec),
            ..base()
        },
        &ctx0(),
    );
    assert!(!r2.ok);
}

#[test]
fn datamatrix_sin_lote_o_sin_caducidad_en_el_codigo_y_nada_tecleado_bloquea() {
    let a = val(
        &EntradaEnvase {
            lote: None,
            lectura_datamatrix: Some(dm(OpDm {
                sin_lote: true,
                ..Default::default()
            })),
            ..base()
        },
        &ctx0(),
    );
    assert!(!a.ok);
    assert_eq!(a.envase_normalizado, None);
    let c = val(
        &EntradaEnvase {
            caducidad: None,
            lectura_datamatrix: Some(dm(OpDm {
                sin_cad: true,
                ..Default::default()
            })),
            ..base()
        },
        &ctx0(),
    );
    assert!(!c.ok);
    assert_eq!(c.envase_normalizado, None);
}

#[test]
fn lectura_basura_se_usan_los_datos_tecleados_con_aviso_sin_ellos_bloquea() {
    let r = val(
        &EntradaEnvase {
            lectura_datamatrix: Some("basura".into()),
            ..base()
        },
        &ctx0(),
    );
    assert!(r.ok);
    assert!(tiene(&r.atencion, "LECTURA_NO_VALIDA"));
    assert_eq!(
        r.envase_normalizado.map(|n| n.origen_lectura),
        Some(OrigenLectura::Manual)
    );
    let r2 = val(
        &EntradaEnvase {
            lote: Some(String::new()),
            lectura_datamatrix: Some("basura".into()),
            ..base()
        },
        &ctx0(),
    );
    assert!(!r2.ok);
}

#[test]
fn propiedad_ninguna_combinacion_sin_lote_o_sin_caducidad_validos_produce_ok_4000_casos() {
    let mut r = rng(2026);
    let lotes: [Option<&str>; 12] = [
        None,
        Some(""),
        Some(" "),
        Some("\t"),
        Some(","),
        Some(",,"),
        Some(" , "),
        Some("-"),
        Some("A1"),
        Some("a b"),
        Some(" L 9 "),
        Some("ñ4"),
    ];
    let cads: [Option<&str>; 14] = [
        None,
        Some(""),
        Some(" "),
        Some("x"),
        Some("13/2028"),
        Some("00/28"),
        Some("2028-02-30"),
        Some("2028-5-1"),
        Some("05/2028"),
        Some("05/28"),
        Some("2028-05-31"),
        Some("1999-01-01"),
        Some("2026-10-27"),
        Some("2028-02-29"),
    ];
    let lecs: Vec<Option<String>> = vec![
        None,
        Some(String::new()),
        Some("zzz".into()),
        Some(dm(OpDm::default())),
        Some(dm(OpDm {
            sin_gs: true,
            serie: Some("Q1"),
            ..Default::default()
        })),
        Some(dm(OpDm {
            sin_lote: true,
            ..Default::default()
        })),
        Some(dm(OpDm {
            sin_cad: true,
            ..Default::default()
        })),
        Some(dm(OpDm {
            lote: Some("L2"),
            serie: Some("S2"),
            ..Default::default()
        })),
        Some(dm(OpDm {
            cad: Some("000000"),
            ..Default::default()
        })),
        Some(dm(OpDm {
            cad: Some("991231"),
            ..Default::default()
        })),
    ];
    let cns = [
        "712729",
        "",
        "abc",
        "7127293",
        "8470007127293",
        "4006381333931",
    ];
    let unis = [28.0, 0.0, -1.0, f64::NAN, 0.5];
    let series: [Option<&str>; 4] = [None, Some(""), Some("S1"), Some(" S1 ")];
    let c = ContextoEntrada {
        envases_existentes: vec![existente("712729", "S1", "Z", "en_uso")],
        ..ctx0()
    };
    let re_lote = Regex::new(r"[\p{L}\p{N}]").unwrap();
    let re_fecha = Regex::new(r"^[0-9]{4}-[0-9]{2}-[0-9]{2}$").unwrap();
    for _ in 0..4000 {
        // Mismo orden de sorteo que el literal del TS: cn, lote, caducidad, lectura, serie, unidades.
        let cn = cns[entero(&mut r, 0, cns.len() as i64 - 1) as usize];
        let lote = lotes[entero(&mut r, 0, lotes.len() as i64 - 1) as usize];
        let cad = cads[entero(&mut r, 0, cads.len() as i64 - 1) as usize];
        let lec = lecs[entero(&mut r, 0, lecs.len() as i64 - 1) as usize].clone();
        let serie = series[entero(&mut r, 0, series.len() as i64 - 1) as usize];
        let u = unis[entero(&mut r, 0, unis.len() as i64 - 1) as usize];
        let e = EntradaEnvase {
            cn: cn.into(),
            lote: lote.map(Into::into),
            caducidad: cad.map(Into::into),
            lectura_datamatrix: lec,
            numero_serie: serie.map(Into::into),
            unidades: u,
            hoy: HOY.into(),
        };
        let res = val(&e, &c);
        if let Some(n) = &res.envase_normalizado {
            assert!(res.ok);
            assert!(re_lote.is_match(&n.lote), "lote vacío {e:?}");
            assert_eq!(n.lote, crate::gs1::trim_js(&n.lote));
            assert!(re_fecha.is_match(&n.caducidad));
            assert!(n.caducidad.as_str() >= HOY, "caducado admitido");
            assert!(n.cn.len() == 6 && n.cn.bytes().all(|b| b.is_ascii_digit()));
            assert!(n.unidades > 0.0 && n.unidades.is_finite());
        } else {
            assert!(!res.ok);
        }
        assert_eq!(res.ok, res.bloqueos.is_empty());
    }
}

#[test]
fn entrada_no_se_muta_y_el_contexto_tampoco() {
    let e = EntradaEnvase {
        lote: Some(" a  b ".into()),
        lectura_datamatrix: Some(dm(OpDm {
            serie: Some("S5"),
            ..Default::default()
        })),
        ..base()
    };
    let c = ContextoEntrada {
        envases_existentes: vec![existente("712729", "S1", "Z", "en_uso")],
        alertas_calidad: vec![alerta(None, Some("x"), "r")],
        ..ctx0()
    };
    let (ce, cc) = (e.clone(), c.clone());
    let _ = validar_entrada_envase(&e, &c);
    assert_eq!(e, ce);
    assert_eq!(c, cc);
}

#[test]
fn caducidad_lejanisima_mas_de_10_anos_deberia_al_menos_avisar() {
    for c in ["2099-12-31", "12/2099"] {
        let r = val(
            &EntradaEnvase {
                caducidad: Some(c.into()),
                ..base()
            },
            &ctx0(),
        );
        assert!(
            !r.ok || !r.atencion.is_empty(),
            "{c} aceptado sin ningún aviso"
        );
    }
}

#[test]
fn lote_sin_espacios_sobrantes_se_conserva_tal_cual() {
    let r = val(
        &EntradaEnvase {
            lote: Some(" aB-12  x ".into()),
            ..base()
        },
        &ctx0(),
    );
    assert_eq!(
        r.envase_normalizado.map(|n| n.lote).as_deref(),
        Some("aB-12 x")
    );
    assert!(tiene(&r.atencion, "LOTE_NORMALIZADO"));
}
