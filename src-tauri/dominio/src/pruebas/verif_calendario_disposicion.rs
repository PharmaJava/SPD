//! Traducción de `tests/verif-calendario-disposicion.test.ts`.
//!
//! El PRNG (mulberry32, misma semilla) se crea en cada prueba porque en Rust las pruebas no comparten estado
//! ni orden; y el barajado de `diasSemana` usa Fisher-Yates en vez de `sort(() => R() - 0.5)` (no se puede
//! reproducir el algoritmo de ordenación de V8). Las secuencias aleatorias no coinciden con las del TS; las
//! propiedades comprobadas, sí.

use crate::calendario_pauta::{
    dia_toca, pauta_vigente_en, tomas_del_periodo, unidades_totales, validar_pauta,
};
use crate::disposicion_blister::{
    buscar_celda, construir_mapas, orden_llenado, ubicar_toma, InicioDia,
    OpcionesDisposicionParcial, PosicionInicial, SentidoTomas,
};
use crate::tipos::{DosisMomento, MomentoToma, PatronPauta, Pauta, TomaDia};
use chrono::{Datelike, Duration, NaiveDate};
use std::collections::HashSet;

// ---- PRNG determinista (mulberry32), semilla propia
struct Rng(u32);
impl Rng {
    fn nuevo() -> Self {
        Rng(20261028)
    }
    fn r(&mut self) -> f64 {
        self.0 = self.0.wrapping_add(0x6D2B79F5);
        let mut t = self.0;
        t = (t ^ (t >> 15)).wrapping_mul(t | 1);
        t ^= t.wrapping_add((t ^ (t >> 7)).wrapping_mul(t | 61));
        f64::from(t ^ (t >> 14)) / 4294967296.0
    }
    fn ri(&mut self, a: i64, b: i64) -> i64 {
        a + (self.r() * (b - a + 1) as f64).floor() as i64
    }
}

// ---- Referencia ingenua: fechas día a día
fn fecha(s: &str) -> NaiveDate {
    NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap()
}
fn iso(d: NaiveDate) -> String {
    format!("{:04}-{:02}-{:02}", d.year(), d.month(), d.day())
}
fn sumar(s: &str, n: i64) -> String {
    iso(fecha(s) + Duration::days(n))
}
fn dif_dias(a: &str, b: &str) -> i64 {
    // días de a a b, contando por bucle (ingenuo)
    let mut n = 0;
    let mut c = a.to_string();
    if a <= b {
        while c.as_str() < b {
            c = sumar(&c, 1);
            n += 1;
        }
        return n;
    }
    while c.as_str() > b {
        c = sumar(&c, -1);
        n -= 1;
    }
    n
}
fn dow(s: &str) -> i64 {
    i64::from(fecha(s).weekday().number_from_monday())
}
fn md(a: i64, b: i64) -> i64 {
    let mut r = a % b;
    if r < 0 {
        r += b;
    }
    r
}

fn ref_toca(p: &Pauta, f: &str) -> bool {
    if f < p.vigente_desde.as_str() {
        return false;
    }
    if let Some(h) = &p.vigente_hasta {
        if f > h.as_str() {
            return false;
        }
    }
    let anc = p
        .fecha_ancla
        .clone()
        .unwrap_or_else(|| p.vigente_desde.clone());
    match p.patron {
        PatronPauta::Diario => true,
        PatronPauta::DiasSemana => p.dias_semana.as_ref().unwrap().contains(&(dow(f) as f64)),
        PatronPauta::CadaNDias => md(dif_dias(&anc, f), p.cada_n_dias.unwrap() as i64) == 0,
        PatronPauta::Ciclo => {
            let on = p.ciclo_on.unwrap() as i64;
            md(dif_dias(&anc, f), on + p.ciclo_off.unwrap() as i64) < on
        }
        PatronPauta::SiPrecisa => false,
    }
}
fn ref_tomas(p: &Pauta, a: &str, b: &str) -> Vec<TomaDia> {
    let mut out = Vec::new();
    let mut dosis = p.dosis.clone();
    dosis.sort_by_key(|x| x.momento_id);
    let mut c = a.to_string();
    while c.as_str() <= b {
        if ref_toca(p, &c) {
            for d in &dosis {
                out.push(TomaDia {
                    fecha: c.clone(),
                    momento_id: d.momento_id,
                    unidades: d.unidades,
                });
            }
        }
        c = sumar(&c, 1);
    }
    out
}

const BASES: [&str; 11] = [
    "2023-12-20",
    "2024-02-15",
    "2024-12-25",
    "2027-02-20",
    "2028-02-10",
    "2028-12-28",
    "2099-12-20",
    "2100-02-20",
    "2100-12-25",
    "2024-03-28",
    "2024-10-20",
];
const UNI: [f64; 7] = [0.25, 0.5, 0.75, 1.0, 1.5, 2.0, 3.0];

fn pauta_vacia(desde: &str, patron: PatronPauta) -> Pauta {
    Pauta {
        vigente_desde: desde.into(),
        vigente_hasta: None,
        patron,
        dias_semana: None,
        cada_n_dias: None,
        ciclo_on: None,
        ciclo_off: None,
        fecha_ancla: None,
        dosis: vec![DosisMomento {
            momento_id: 1,
            unidades: 1.0,
        }],
    }
}

fn pauta_aleatoria(r: &mut Rng) -> Pauta {
    let base = BASES[r.ri(0, BASES.len() as i64 - 1) as usize];
    let desde = sumar(base, r.ri(-40, 40));
    let mut p = pauta_vacia(&desde, PatronPauta::Diario);
    let n = r.ri(1, 4);
    p.dosis = (0..n)
        .map(|i| {
            let momento_id = r.ri(1, 20) * 10 + i;
            DosisMomento {
                momento_id,
                unidades: UNI[r.ri(0, UNI.len() as i64 - 1) as usize],
            }
        })
        .collect();
    if r.r() < 0.4 {
        p.vigente_hasta = Some(sumar(&desde, r.ri(0, 200)));
    }
    let t = r.ri(0, 3);
    if t == 1 {
        p.patron = PatronPauta::DiasSemana;
        let mut s: Vec<f64> = Vec::new();
        let k = r.ri(1, 7) as usize;
        while s.len() < k {
            let d = r.ri(1, 7) as f64;
            if !s.contains(&d) {
                s.push(d);
            }
        }
        for i in (1..s.len()).rev() {
            let j = r.ri(0, i as i64) as usize;
            s.swap(i, j);
        }
        p.dias_semana = Some(s);
    }
    if t == 2 {
        p.patron = PatronPauta::CadaNDias;
        p.cada_n_dias = Some(r.ri(1, 40) as f64);
        p.fecha_ancla = Some(sumar(&desde, r.ri(-120, 120)));
    }
    if t == 3 {
        p.patron = PatronPauta::Ciclo;
        p.ciclo_on = Some(r.ri(1, 21) as f64);
        p.ciclo_off = Some(r.ri(0, 14) as f64);
        p.fecha_ancla = Some(sumar(&desde, r.ri(-120, 120)));
    }
    p
}

#[test]
fn contra_referencia_ingenua_2500_pautas_aleatorias() {
    let mut r = Rng::nuevo();
    let mut n = 0;
    for _ in 0..2500 {
        let p = pauta_aleatoria(&mut r);
        let a = sumar(&p.vigente_desde, r.ri(-60, 60));
        let b = sumar(&a, r.ri(0, 120));
        assert_eq!(
            tomas_del_periodo(&p, &a, &b).unwrap(),
            ref_tomas(&p, &a, &b),
            "{p:?} {a} {b}"
        );
        n += 1;
    }
    assert_eq!(n, 2500);
}

#[test]
fn dia_toca_coincide_con_referencia() {
    let mut r = Rng::nuevo();
    for _ in 0..1500 {
        let p = pauta_aleatoria(&mut r);
        let f = sumar(&p.vigente_desde, r.ri(-100, 400));
        assert_eq!(dia_toca(&p, &f).unwrap(), ref_toca(&p, &f), "{p:?} {f}");
    }
}

#[test]
fn aditividad_tomas_y_unidades_totales() {
    let mut r = Rng::nuevo();
    for _ in 0..1500 {
        let p = pauta_aleatoria(&mut r);
        let a = sumar(&p.vigente_desde, r.ri(-30, 30));
        let b = sumar(&a, r.ri(1, 150));
        let tope = dif_dias(&a, &b) - 1;
        let m = sumar(&a, r.ri(0, tope));
        let todo = tomas_del_periodo(&p, &a, &b).unwrap();
        let mut partes = tomas_del_periodo(&p, &a, &m).unwrap();
        partes.extend(tomas_del_periodo(&p, &sumar(&m, 1), &b).unwrap());
        assert_eq!(todo, partes);
        let suma: f64 = todo.iter().map(|t| t.unidades).sum();
        assert!((unidades_totales(&p, &a, &b).unwrap() - suma).abs() < 1e-9);
        assert_eq!(
            unidades_totales(&p, &a, &b).unwrap(),
            unidades_totales(&p, &a, &m).unwrap()
                + unidades_totales(&p, &sumar(&m, 1), &b).unwrap()
        );
    }
}

#[test]
fn cruce_de_anos_y_bisiestos_explicitos() {
    let rangos = [
        ("2024-02-27", "2024-03-02"),
        ("2028-02-27", "2028-03-02"),
        ("2100-02-27", "2100-03-02"),
        ("2023-12-30", "2024-01-02"),
        ("2024-12-31", "2025-12-31"),
        ("2099-12-31", "2100-12-31"),
    ];
    for (a, b) in rangos {
        for patron in [
            PatronPauta::Diario,
            PatronPauta::CadaNDias,
            PatronPauta::Ciclo,
            PatronPauta::DiasSemana,
        ] {
            let ancla = sumar(a, -9);
            let p = Pauta {
                dias_semana: Some(vec![1.0, 7.0]),
                cada_n_dias: Some(3.0),
                ciclo_on: Some(2.0),
                ciclo_off: Some(3.0),
                fecha_ancla: Some(ancla.clone()),
                ..pauta_vacia(&ancla, patron)
            };
            assert_eq!(tomas_del_periodo(&p, a, b).unwrap(), ref_tomas(&p, a, b));
        }
    }
    // 2100 no es bisiesto
    let p = pauta_vacia("2100-02-27", PatronPauta::Diario);
    assert_eq!(
        tomas_del_periodo(&p, "2100-02-27", "2100-03-01")
            .unwrap()
            .into_iter()
            .map(|t| t.fecha)
            .collect::<Vec<_>>(),
        ["2100-02-27", "2100-02-28", "2100-03-01"]
    );
    assert!(dia_toca(&p, "2100-02-29").is_err());
    assert!(dia_toca(&p, "2024-02-30").is_err());
}

/// La pauta con `patron: 'raro'` del TS no se puede construir: `PatronPauta` es un enum y serde la rechaza al
/// deserializar (ver el informe del port).
#[test]
fn hostiles_pautas_invalidas_lanzan_nunca_adivinan() {
    let base = || pauta_vacia("2026-01-01", PatronPauta::Diario);
    let dm = |u: f64| {
        vec![DosisMomento {
            momento_id: 1,
            unidades: u,
        }]
    };
    let sem = |ds: Option<Vec<f64>>| Pauta {
        patron: PatronPauta::DiasSemana,
        dias_semana: ds,
        ..base()
    };
    let cada = |n: f64, ancla: Option<&str>| Pauta {
        patron: PatronPauta::CadaNDias,
        cada_n_dias: Some(n),
        fecha_ancla: ancla.map(String::from),
        ..base()
    };
    let ciclo = |on: f64, off: Option<f64>| Pauta {
        patron: PatronPauta::Ciclo,
        ciclo_on: Some(on),
        ciclo_off: off,
        ..base()
    };
    let malas: Vec<Pauta> = vec![
        Pauta {
            vigente_desde: "2026-02-30".into(),
            ..base()
        },
        Pauta {
            vigente_desde: "26-01-01".into(),
            ..base()
        },
        Pauta {
            vigente_hasta: Some("2025-12-31".into()),
            ..base()
        },
        Pauta {
            vigente_hasta: Some("x".into()),
            ..base()
        },
        sem(Some(vec![])),
        sem(Some(vec![0.0])),
        sem(Some(vec![8.0])),
        sem(Some(vec![1.5])),
        sem(Some(vec![1.0, 1.0])),
        sem(None),
        cada(0.0, None),
        cada(-3.0, None),
        cada(2.5, None),
        cada(f64::NAN, None),
        cada(3.0, Some("2026-13-01")),
        ciclo(0.0, Some(1.0)),
        ciclo(2.0, Some(-1.0)),
        ciclo(2.5, Some(1.0)),
        ciclo(2.0, None),
        Pauta {
            dosis: dm(0.3),
            ..base()
        },
        Pauta {
            dosis: dm(0.0),
            ..base()
        },
        Pauta {
            dosis: dm(-1.0),
            ..base()
        },
        Pauta {
            dosis: dm(f64::INFINITY),
            ..base()
        },
        Pauta {
            dosis: dm(f64::NAN),
            ..base()
        },
        Pauta {
            dosis: vec![],
            ..base()
        },
        Pauta {
            dosis: vec![
                DosisMomento {
                    momento_id: 1,
                    unidades: 1.0,
                },
                DosisMomento {
                    momento_id: 1,
                    unidades: 1.0,
                },
            ],
            ..base()
        },
    ];
    for p in &malas {
        assert!(
            !validar_pauta(p).is_empty(),
            "validarPauta debía rechazar {p:?}"
        );
        assert!(
            tomas_del_periodo(p, "2026-01-01", "2026-01-10").is_err(),
            "{p:?}"
        );
        assert!(
            unidades_totales(p, "2026-01-01", "2026-01-10").is_err(),
            "{p:?}"
        );
    }
    // si_precisa válido: nunca toca
    let sp = Pauta {
        patron: PatronPauta::SiPrecisa,
        ..base()
    };
    assert_eq!(
        tomas_del_periodo(&sp, "2026-01-01", "2026-03-01").unwrap(),
        Vec::<TomaDia>::new()
    );
    assert_eq!(
        unidades_totales(&sp, "2026-01-01", "2026-03-01").unwrap(),
        0.0
    );
    // rangos
    let ok = base();
    assert!(tomas_del_periodo(&ok, "2026-01-10", "2026-01-01").is_err());
    assert!(tomas_del_periodo(&ok, "2026-01-01", "2027-01-02").is_err());
    assert_eq!(
        tomas_del_periodo(&ok, "2026-01-01", "2027-01-01")
            .unwrap()
            .len(),
        366
    );
    assert!(tomas_del_periodo(&ok, "2026-1-1", "2026-01-02").is_err());
    assert!(tomas_del_periodo(&ok, "", "2026-01-02").is_err());
}

/// En el TS el `catch` vacío también se traga el fallo del `assert` interior; aquí la aserción sí cuenta.
#[test]
fn hostil_fechas_con_ano_menor_que_100_o_formato_raro() {
    let p = pauta_vacia("2026-01-01", PatronPauta::Diario);
    for f in [
        "0099-01-01",
        "0000-01-01",
        "2026-01-01T00:00",
        " 2026-01-01",
        "2026-01-01 ",
        "２０２６-01-01",
    ] {
        // o devuelve resultado correcto o lanza; nunca resultado de otro año
        if let Ok(r) = tomas_del_periodo(&p, f, f) {
            assert!(r.is_empty(), "año <2026 no debe tocar: {f}");
        }
    }
}

#[test]
fn hostil_10000_versiones_y_pauta_vigente_en() {
    let mut r = Rng::nuevo();
    let mut vs: Vec<Pauta> = Vec::new();
    for i in 0..10000 {
        let d = sumar("2000-01-01", i * 2);
        vs.push(Pauta {
            vigente_hasta: Some(sumar(&d, 1)),
            ..pauta_vacia(&d, PatronPauta::Diario)
        });
    }
    for _ in 0..300 {
        let f = sumar("2000-01-01", r.ri(-10, 20100));
        let mut esperado: Option<&Pauta> = None;
        for v in &vs {
            if v.vigente_desde <= f
                && v.vigente_hasta.as_ref().is_none_or(|h| *h >= f)
                && esperado.is_none_or(|e| v.vigente_desde >= e.vigente_desde)
            {
                esperado = Some(v);
            }
        }
        let obtenido = pauta_vigente_en(&vs, &f).unwrap();
        assert!(mismo(obtenido, esperado), "{f}");
    }
    // más reciente gana con solapes; hasta anterior a desde nunca vigente
    let a = pauta_vacia("2026-01-01", PatronPauta::Diario);
    let b = Pauta {
        vigente_desde: "2026-03-01".into(),
        vigente_hasta: Some("2026-03-10".into()),
        ..a.clone()
    };
    let ab = [a.clone(), b.clone()];
    let ba = [b.clone(), a.clone()];
    assert!(mismo(
        pauta_vigente_en(&ab, "2026-03-05").unwrap(),
        Some(&ab[1])
    ));
    assert!(mismo(
        pauta_vigente_en(&ba, "2026-03-05").unwrap(),
        Some(&ba[0])
    ));
    assert!(mismo(
        pauta_vigente_en(&ab, "2026-03-11").unwrap(),
        Some(&ab[0])
    ));
    let rara = Pauta {
        vigente_desde: "2026-05-01".into(),
        vigente_hasta: Some("2026-04-01".into()),
        ..a.clone()
    };
    assert!(pauta_vigente_en(std::slice::from_ref(&rara), "2026-05-01")
        .unwrap()
        .is_none());
    let a_rara = [a, rara];
    assert!(mismo(
        pauta_vigente_en(&a_rara, "2026-05-01").unwrap(),
        Some(&a_rara[0])
    ));
    assert!(pauta_vigente_en(&[], "2026-05-01").unwrap().is_none());
}

fn mismo(a: Option<&Pauta>, b: Option<&Pauta>) -> bool {
    match (a, b) {
        (None, None) => true,
        (Some(x), Some(y)) => std::ptr::eq(x, y),
        _ => false,
    }
}

// ================= disposición blíster =================
fn momentos() -> Vec<MomentoToma> {
    let m = |id: i64, nombre: &str, orden: f64| MomentoToma {
        id,
        nombre: nombre.into(),
        orden,
        hora: None,
    };
    vec![
        m(7, "Noche", 4.0),
        m(3, "Desayuno", 1.0),
        m(9, "Comida", 2.0),
        m(5, "Cena", 3.0),
    ]
}

#[test]
fn blister_cada_fecha_exactamente_una_vez_en_filas_celdas_coherentes() {
    let mut r = Rng::nuevo();
    let todos = momentos();
    let mut casos = 0;
    for inicio_dia in [InicioDia::Convencional, InicioDia::Cronologico] {
        for rotar180 in [false, true] {
            for sentido_tomas in [
                SentidoTomas::IzquierdaDerecha,
                SentidoTomas::DerechaIzquierda,
            ] {
                for posicion_inicial in [PosicionInicial::Izquierda, PosicionInicial::Derecha] {
                    for dias in 1..=60i64 {
                        let base = BASES[r.ri(0, BASES.len() as i64 - 1) as usize];
                        let desde = sumar(base, r.ri(0, 400));
                        let k = r.ri(1, 4) as usize;
                        let moms = &todos[..k];
                        let op = OpcionesDisposicionParcial {
                            inicio_dia: Some(inicio_dia),
                            rotar180: Some(rotar180),
                            sentido_tomas: Some(sentido_tomas),
                            posicion_inicial: Some(posicion_inicial),
                        };
                        let mapas = construir_mapas(&desde, dias as f64, moms, op).unwrap();
                        assert_eq!(mapas.len() as i64, (dias + 6) / 7);
                        let mut vistas: Vec<String> = Vec::new();
                        for (mi, m) in mapas.iter().enumerate() {
                            assert_eq!(m.indice, mi);
                            assert_eq!(m.filas.len(), 7);
                            assert_eq!(m.celdas.len(), 7 * k);
                            for f in &m.filas {
                                if let Some(x) = &f.fecha {
                                    vistas.push(x.clone());
                                    assert_eq!(f.dia_semana, Some(dow(x)));
                                }
                            }
                            if inicio_dia == InicioDia::Convencional {
                                let orden: Vec<Option<i64>> = if rotar180 {
                                    (1..=7).rev().map(Some).collect()
                                } else {
                                    (1..=7).map(Some).collect()
                                };
                                assert_eq!(
                                    m.filas.iter().map(|f| f.dia_semana).collect::<Vec<_>>(),
                                    orden
                                );
                            }
                            // desde/hasta del mapa
                            let mut fs: Vec<String> =
                                m.filas.iter().filter_map(|f| f.fecha.clone()).collect();
                            fs.sort();
                            assert_eq!(m.desde, fs[0]);
                            assert_eq!(&m.hasta, fs.last().unwrap());
                            // celdas consistentes
                            for c in &m.celdas {
                                assert_eq!(c.fecha, m.filas[c.fila].fecha);
                                assert_eq!(c.momento_id, m.columnas[c.columna].id);
                                assert_eq!(c.usada, c.fecha.is_some());
                            }
                            let llen = orden_llenado(m, posicion_inicial);
                            assert_eq!(llen.len(), fs.len() * k);
                            assert_eq!(
                                llen.iter()
                                    .map(|c| (c.fila, c.columna))
                                    .collect::<HashSet<_>>()
                                    .len(),
                                llen.len()
                            );
                            assert!(llen.iter().all(|c| c.usada));
                            // orden: filas no decrecientes, y columnas monótonas dentro de fila
                            for i in 1..llen.len() {
                                assert!(llen[i].fila >= llen[i - 1].fila);
                                if llen[i].fila == llen[i - 1].fila {
                                    assert!(if posicion_inicial == PosicionInicial::Izquierda {
                                        llen[i].columna > llen[i - 1].columna
                                    } else {
                                        llen[i].columna < llen[i - 1].columna
                                    });
                                }
                            }
                        }
                        let esperadas: Vec<String> = (0..dias).map(|i| sumar(&desde, i)).collect();
                        vistas.sort();
                        assert_eq!(vistas, esperadas);
                        // buscarCelda/ubicarToma para cada toma
                        for f in &esperadas {
                            for m in moms {
                                let u = ubicar_toma(&mapas, f, m.id)
                                    .unwrap_or_else(|| panic!("{f} {}", m.id));
                                assert_eq!(u.celda.fecha.as_deref(), Some(f.as_str()));
                                assert_eq!(u.celda.momento_id, m.id);
                                assert_eq!(
                                    u.mapa.filas[u.celda.fila].fecha.as_deref(),
                                    Some(f.as_str())
                                );
                                assert_eq!(u.mapa.columnas[u.celda.columna].id, m.id);
                                assert!(std::ptr::eq(
                                    buscar_celda(u.mapa, f, m.id).unwrap(),
                                    u.celda
                                ));
                            }
                        }
                        assert!(ubicar_toma(&mapas, &sumar(&desde, dias), moms[0].id).is_none());
                        assert!(ubicar_toma(&mapas, &desde, 999).is_none());
                        // orden de columnas
                        let mut por_orden = moms.to_vec();
                        por_orden.sort_by(|a, b| a.orden.partial_cmp(&b.orden).unwrap());
                        let mut esperadas_cols: Vec<i64> = por_orden.iter().map(|m| m.id).collect();
                        if sentido_tomas == SentidoTomas::DerechaIzquierda {
                            esperadas_cols.reverse();
                        }
                        if rotar180 {
                            esperadas_cols.reverse();
                        }
                        assert_eq!(
                            mapas[0].columnas.iter().map(|c| c.id).collect::<Vec<_>>(),
                            esperadas_cols
                        );
                        casos += 1;
                    }
                }
            }
        }
    }
    assert_eq!(casos, 8 * 60 + 8 * 60);
}

#[test]
fn blister_convencional_fila_del_lunes_es_lunes_siguiente() {
    // 2026-01-07 es miércoles
    let m = &construir_mapas(
        "2026-01-07",
        7.0,
        &momentos()[..1],
        OpcionesDisposicionParcial {
            inicio_dia: Some(InicioDia::Convencional),
            ..OpcionesDisposicionParcial::default()
        },
    )
    .unwrap()[0];
    assert_eq!(dow("2026-01-07"), 3);
    assert_eq!(m.filas[0].fecha.as_deref(), Some("2026-01-12"));
    assert_eq!(m.filas[2].fecha.as_deref(), Some("2026-01-07"));
    assert_eq!(m.filas[6].fecha.as_deref(), Some("2026-01-11"));
}

#[test]
fn blister_hostiles() {
    let m1 = &momentos()[..1];
    let op = OpcionesDisposicionParcial::default;
    for d in [0.0, -1.0, 1.5, f64::NAN, 367.0, f64::INFINITY] {
        assert!(construir_mapas("2026-01-01", d, m1, op()).is_err(), "{d}");
    }
    for f in ["2026-02-30", "2026-1-1", "", "hoy", "2026-01-01T00:00:00Z"] {
        assert!(construir_mapas(f, 7.0, m1, op()).is_err(), "{f}");
    }
    assert!(construir_mapas("2026-01-01", 7.0, &[], op()).is_err());
    let todos = momentos();
    assert!(construir_mapas(
        "2026-01-01",
        7.0,
        &[todos[0].clone(), todos[0].clone()],
        op()
    )
    .is_err());
    assert_eq!(
        construir_mapas("2026-01-01", 366.0, m1, op())
            .unwrap()
            .len(),
        53
    );
    // el máximo no puede salirse del año 9999 con salida corrupta
    let r = construir_mapas("9999-12-01", 7.0, m1, op()).unwrap();
    for f in &r[0].filas {
        if let Some(x) = &f.fecha {
            let b = x.as_bytes();
            let ok = b.len() == 10
                && b.iter().enumerate().all(|(i, c)| {
                    if i == 4 || i == 7 {
                        *c == b'-'
                    } else {
                        c.is_ascii_digit()
                    }
                });
            assert!(ok, "fecha fuera de rango corrupta: {x}");
        }
    }
}

#[test]
fn coherencia_entre_modulos_toda_toma_del_calendario_tiene_celda() {
    let mut r = Rng::nuevo();
    for _ in 0..200 {
        let p = pauta_aleatoria(&mut r);
        let dias = r.ri(1, 60);
        let desde = sumar(&p.vigente_desde, r.ri(-5, 20));
        let hasta = sumar(&desde, dias - 1);
        let mut ids: Vec<i64> = Vec::new();
        for d in &p.dosis {
            if !ids.contains(&d.momento_id) {
                ids.push(d.momento_id);
            }
        }
        let moms: Vec<MomentoToma> = ids
            .iter()
            .enumerate()
            .map(|(o, &id)| MomentoToma {
                id,
                nombre: format!("m{id}"),
                orden: o as f64,
                hora: None,
            })
            .collect();
        let inicio_dia = if r.r() < 0.5 {
            InicioDia::Convencional
        } else {
            InicioDia::Cronologico
        };
        let rotar180 = r.r() < 0.5;
        let op = OpcionesDisposicionParcial {
            inicio_dia: Some(inicio_dia),
            rotar180: Some(rotar180),
            ..Default::default()
        };
        let mapas = construir_mapas(&desde, dias as f64, &moms, op).unwrap();
        for t in tomas_del_periodo(&p, &desde, &hasta).unwrap() {
            assert!(ubicar_toma(&mapas, &t.fecha, t.momento_id).is_some());
        }
    }
}

#[test]
fn regresion_periodos_que_salen_del_ano_9999_lanzan() {
    let m1 = &momentos()[..1];
    assert!(construir_mapas("9999-12-30", 7.0, m1, OpcionesDisposicionParcial::default()).is_err());
    assert_eq!(
        construir_mapas("9999-12-25", 7.0, m1, OpcionesDisposicionParcial::default()).unwrap()[0]
            .hasta,
        "9999-12-31"
    );
    let p = pauta_vacia("9999-12-30", PatronPauta::Diario);
    assert!(tomas_del_periodo(&p, "9999-12-30", "10000-01-02").is_err());
    assert_eq!(
        tomas_del_periodo(&p, "9999-12-30", "9999-12-31")
            .unwrap()
            .len(),
        2
    );
}
