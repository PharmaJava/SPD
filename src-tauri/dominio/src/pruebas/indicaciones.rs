//! Cómo y hasta cuándo se toma: tramos de la pauta en el periodo del blíster, fin de la pauta y los textos fechados que
//! se imprimen.
use serde_json::{json, Value};

use crate::indicaciones::*;
use crate::tipos::Pauta;

fn p(v: Value) -> Pauta {
    serde_json::from_value(v).expect("pauta")
}
fn diaria(desde: &str, hasta: Option<&str>) -> Pauta {
    let mut v = json!({ "vigenteDesde": desde, "patron": "diario", "dosis": [{ "momentoId": 1, "unidades": 1 }] });
    if let Some(h) = hasta {
        v["vigenteHasta"] = json!(h);
    }
    p(v)
}
fn lunes(desde: &str, hasta: Option<&str>) -> Pauta {
    Pauta {
        patron: crate::tipos::PatronPauta::DiasSemana,
        dias_semana: Some(vec![1.0]),
        ..diaria(desde, hasta)
    }
}
fn si_precisa(hasta: Option<&str>) -> Pauta {
    Pauta {
        patron: crate::tipos::PatronPauta::SiPrecisa,
        dosis: vec![],
        ..diaria("2027-01-02", hasta)
    }
}
fn tramo(i: usize, d: &str, h: &str) -> TramoPauta {
    TramoPauta {
        indice: i,
        desde: d.into(),
        hasta: h.into(),
    }
}
fn dias(v: &[(&str, Option<&str>)]) -> Vec<(String, Option<String>)> {
    v.iter()
        .map(|(f, t)| (f.to_string(), t.map(String::from)))
        .collect()
}

#[test]
fn fechas_para_leer() {
    assert_eq!(fecha_es("2027-01-08"), "08/01/2027");
    assert_eq!(fecha_dia_es("2027-01-08"), "vie 08/01/2027");
    assert_eq!(fecha_dia_es("2027-01-10"), "dom 10/01/2027");
    assert_eq!(fecha_dia_es("2027-01-11"), "lun 11/01/2027");
    // Lo que no es una fecha se ve tal cual, no se disfraza.
    assert_eq!(fecha_es("2027-02-30"), "2027-02-30");
    assert_eq!(fecha_dia_es("ayer"), "ayer");
}

#[test]
fn tramos_manda_la_version_vigente_cada_dia_y_un_hueco_los_separa() {
    let v = [
        diaria("2026-01-01", Some("2027-01-05")),
        diaria("2027-01-06", Some("2027-01-07")),
        diaria("2027-01-09", None),
    ];
    assert_eq!(
        tramos_de_pauta(&v, "2027-01-04", "2027-01-10").unwrap(),
        [
            tramo(0, "2027-01-04", "2027-01-05"),
            tramo(1, "2027-01-06", "2027-01-07"),
            tramo(2, "2027-01-09", "2027-01-10"),
        ]
    );
    // La misma versión a los dos lados de un hueco son dos tramos (una versión corta tapa a la larga no: es otra).
    let w = [
        diaria("2026-01-01", None),
        diaria("2027-01-06", Some("2027-01-07")),
    ];
    assert_eq!(
        tramos_de_pauta(&w, "2027-01-04", "2027-01-10").unwrap(),
        [
            tramo(0, "2027-01-04", "2027-01-05"),
            tramo(1, "2027-01-06", "2027-01-07"),
            tramo(0, "2027-01-08", "2027-01-10"),
        ]
    );
    assert!(tramos_de_pauta(&w, "2027-01-10", "2027-01-04").is_err());
    assert!(tramos_de_pauta(&w, "2027-01-01", "2029-01-01").is_err());
    assert!(tramos_de_pauta(&w, "ayer", "2027-01-04").is_err());
}

#[test]
fn vigencia_en_el_periodo_sin_pauta_terminada_sin_empezar_o_vigente() {
    let v = |x: &[Pauta]| vigencia_en_periodo(x, "2027-01-04", "2027-01-10").unwrap();
    assert_eq!(v(&[]), VigenciaPeriodo::SinPauta);
    // Terminó el día ANTES del blíster: no vale ningún día.
    assert_eq!(
        v(&[
            diaria("2026-12-01", Some("2026-12-20")),
            diaria("2026-12-27", Some("2027-01-03"))
        ]),
        VigenciaPeriodo::Terminada {
            el: "2027-01-03".into()
        }
    );
    // El último día es el primero del blíster: ese día sí.
    assert_eq!(
        v(&[diaria("2026-12-27", Some("2027-01-04"))]),
        VigenciaPeriodo::Vigente(vec![tramo(0, "2027-01-04", "2027-01-04")])
    );
    assert_eq!(
        v(&[diaria("2027-02-01", None), diaria("2027-01-11", None)]),
        VigenciaPeriodo::SinEmpezar {
            el: "2027-01-11".into()
        }
    );
    // Acabó una y la siguiente empieza después del blíster: lo que importa es cuándo vuelve a empezar.
    assert_eq!(
        v(&[
            diaria("2026-12-01", Some("2026-12-20")),
            diaria("2027-01-20", None)
        ]),
        VigenciaPeriodo::SinEmpezar {
            el: "2027-01-20".into()
        }
    );
}

#[test]
fn fin_de_la_pauta_sale_de_todas_las_versiones() {
    let fin = |x: &[Pauta], hoy: &str| fin_de_pauta(x, hoy).unwrap();
    assert_eq!(fin(&[], "2027-01-08"), None);
    assert_eq!(fin(&[diaria("2027-01-02", None)], "2027-01-08"), None);
    // Una temporal que sustituyó a la de siempre y ya hay otra detrás sin fin: no termina.
    assert_eq!(
        fin(
            &[
                diaria("2027-01-02", Some("2027-01-08")),
                diaria("2027-01-09", None)
            ],
            "2027-01-20"
        ),
        None
    );
    let v = [
        diaria("2026-01-01", Some("2027-01-01")),
        diaria("2027-01-02", Some("2027-01-08")),
    ];
    let f = |t| {
        Some(FinPauta {
            hasta: "2027-01-08".into(),
            terminada: t,
        })
    };
    // El último día todavía se toma: no ha terminado hasta el siguiente.
    assert_eq!(fin(&v, "2027-01-08"), f(false));
    assert_eq!(fin(&v, "2027-01-09"), f(true));
}

#[test]
fn ultima_toma_es_el_ultimo_dia_que_toca() {
    let u = |x: &Pauta| ultima_toma(x).unwrap();
    assert_eq!(
        u(&diaria("2027-01-02", Some("2027-01-08"))).as_deref(),
        Some("2027-01-08")
    );
    // 08/01/2027 es viernes: la última de los lunes es el 4.
    assert_eq!(
        u(&lunes("2027-01-02", Some("2027-01-08"))).as_deref(),
        Some("2027-01-04")
    );
    assert_eq!(u(&lunes("2027-01-05", Some("2027-01-08"))), None);
    assert_eq!(u(&diaria("2027-01-02", None)), None);
    assert_eq!(u(&si_precisa(Some("2027-01-08"))), None);
}

#[test]
fn instrucciones_iguales_todo_el_periodo_salen_tal_cual_y_si_cambian_llevan_fecha() {
    let t = |v: &[(&str, Option<&str>)]| textos_con_fechas(&dias(v));
    assert_eq!(
        t(&[
            ("2027-01-04", Some(" con el desayuno ")),
            ("2027-01-04", Some("con el desayuno")),
            ("2027-01-05", Some("con el desayuno"))
        ]),
        ["con el desayuno"]
    );
    assert_eq!(
        t(&[("2027-01-04", None), ("2027-01-05", Some("  "))]).len(),
        0
    );
    assert_eq!(
        t(&[
            ("2027-01-04", Some("con el desayuno")),
            ("2027-01-05", Some("con el desayuno")),
            ("2027-01-06", Some("en ayunas"))
        ]),
        [
            "Del 04/01/2027 al 05/01/2027: con el desayuno",
            "El 06/01/2027: en ayunas"
        ]
    );
    // Sólo unos días la tienen: se dice cuáles, no vale para todos.
    assert_eq!(
        t(&[
            ("2027-01-04", None),
            ("2027-01-05", Some("en ayunas")),
            ("2027-01-06", Some("en ayunas"))
        ]),
        ["Del 05/01/2027 al 06/01/2027: en ayunas"]
    );
}

#[test]
fn posologia_de_lo_que_va_aparte_dice_desde_y_hasta_cuando() {
    let (d, h) = ("2027-01-04", "2027-01-10");
    let t = |tr: &[TramoPauta], tx: &[&str], fin: Option<&str>| {
        let tx: Vec<String> = tx.iter().map(|x| x.to_string()).collect();
        posologia_con_vigencia(tr, &tx, d, h, fin)
    };
    assert_eq!(
        t(&[tramo(0, d, h)], &["1 cena, a diario"], None),
        "1 cena, a diario"
    );
    // Termina después de este blíster: el paciente tiene la caja en casa, se lo decimos ya.
    assert_eq!(
        t(&[tramo(0, d, h)], &["1 cena"], Some("2027-01-15")),
        "1 cena (hasta el 15/01/2027)"
    );
    assert_eq!(
        t(
            &[tramo(0, d, "2027-01-08")],
            &["1 cena"],
            Some("2027-01-08")
        ),
        "1 cena (hasta el 08/01/2027)"
    );
    assert_eq!(
        t(&[tramo(0, "2027-01-06", h)], &["1 cena"], None),
        "1 cena (desde el 06/01/2027)"
    );
    assert_eq!(
        t(&[tramo(0, "2027-01-06", "2027-01-08")], &["1 cena"], None),
        "1 cena (del 06/01/2027 al 08/01/2027)"
    );
    assert_eq!(
        t(&[tramo(0, "2027-01-06", "2027-01-06")], &["1 cena"], None),
        "1 cena (sólo el 06/01/2027)"
    );
    // Cambia a mitad del blíster: las dos, cada una con sus fechas.
    assert_eq!(
        t(
            &[tramo(0, d, "2027-01-06"), tramo(1, "2027-01-07", h)],
            &["1 cena", "2 cena"],
            None
        ),
        "1 cena (hasta el 06/01/2027); después, 2 cena (desde el 07/01/2027)"
    );
    assert_eq!(t(&[], &[], None), "");
}

#[test]
fn explicar_una_pauta_con_fin_dice_la_ultima_toma_y_lo_que_pasa_despues() {
    let e = |x: &Pauta, emb: bool, hoy: &str| {
        explicar_pauta(x, Some("con agua"), emb, hoy)
            .unwrap()
            .fin
            .expect("con fin")
    };
    let a = diaria("2027-01-02", Some("2027-01-08"));
    let f = e(&a, true, "2027-01-02");
    assert_eq!(
        f.texto,
        "Última toma: vie 08/01/2027. Después deja de entrar en el blíster."
    );
    assert!(!f.atencion);
    assert!(
        !e(&a, true, "2027-01-08").atencion,
        "el último día aún vale"
    );
    let f = e(&a, true, "2027-01-09");
    assert_eq!(
        f.texto,
        "Última toma: vie 08/01/2027. Ya ha pasado: no entrará en ningún blíster nuevo."
    );
    assert!(f.atencion);
    assert_eq!(
        e(&a, false, "2027-01-02").texto,
        "Última toma: vie 08/01/2027. Después deja de salir en la etiqueta y en la hoja del paciente."
    );
    assert_eq!(
        e(&lunes("2027-01-02", Some("2027-01-08")), true, "2027-01-02").texto,
        "Última toma: lun 04/01/2027 (la pauta vale hasta el vie 08/01/2027). Después deja de entrar en el blíster."
    );
    let nada = e(&lunes("2027-01-05", Some("2027-01-08")), true, "2027-01-02");
    assert!(
        nada.atencion && nada.texto.contains("no toca ninguna toma"),
        "{nada:?}"
    );
    assert_eq!(
        e(&si_precisa(Some("2027-01-08")), true, "2027-01-02").texto,
        "Vale hasta el vie 08/01/2027. Después deja de salir en la etiqueta y en la hoja del paciente."
    );
    assert!(e(&si_precisa(Some("2027-01-08")), true, "2027-01-09").atencion);
    // Sin fin no se dice nada.
    let sin = explicar_pauta(&diaria("2027-01-02", None), None, true, "2027-01-02").unwrap();
    assert_eq!(sin, ExplicacionPauta::default());
    // Mal configurada: error, no una frase inventada.
    let mala = Pauta {
        dias_semana: None,
        ..lunes("2027-01-02", Some("2027-01-08"))
    };
    assert!(explicar_pauta(&mala, None, true, "2027-01-02").is_err());
}

#[test]
fn explicar_avisa_de_lo_que_le_faltaria_a_la_hoja() {
    let a = |x: &Pauta, i: Option<&str>, emb: bool| {
        explicar_pauta(x, i, emb, "2027-01-02").unwrap().avisos
    };
    let d = diaria("2027-01-02", None);
    assert!(
        a(&d, None, true).is_empty(),
        "en el blíster se ve lo que hay"
    );
    assert_eq!(a(&d, None, false), [AVISO_APARTE_SIN_UNIDAD]);
    assert_eq!(a(&d, Some("  "), false), [AVISO_APARTE_SIN_UNIDAD]);
    assert!(a(&d, Some("sobres"), false).is_empty());
    for emb in [true, false] {
        assert_eq!(
            a(&si_precisa(None), None, emb),
            [AVISO_SI_PRECISA_SIN_CUANTO]
        );
        assert!(a(&si_precisa(None), Some("1 si dolor, máximo 3 al día"), emb).is_empty());
    }
}

#[test]
fn aparte_sin_pauta_ni_nota_avisa_y_no_inventa_ninguna_posologia() {
    let av = |v: &[Pauta], n: Option<&str>| aviso_aparte_sin_posologia("Jarabe X", v, n);
    let t = av(&[], None).expect("avisa");
    assert!(t.starts_with("Jarabe X: se da aparte sin decir cómo se toma: la hoja del paciente saldrá sin su posología."), "{t}");
    assert!(av(&[], Some("   ")).is_some());
    assert!(av(&[], Some("5 ml con la cena")).is_none());
    assert!(av(&[diaria("2027-01-02", None)], None).is_none());
}

// ───────────────────────── en la evaluación del blíster (paso Revisar) ─────────────────────────

use crate::preparacion::{
    evaluar_preparacion, CodigoAviso, EntradaPreparacion, ResultadoPreparacion,
};

/// Blíster del 04/01/2027 (lunes) al 10/01/2027 con un comprimido de siempre y el tratamiento que se pasa.
fn evaluar_con(t: Value) -> ResultadoPreparacion {
    let caja = |id: i64, trat: i64| json!({ "id": id, "tratamientoId": trat, "cn": "712729", "lote": "L1", "caducidad": "2028-12-31", "unidadesRestantes": 60, "estado": "en_uso" });
    let mut t = t;
    t["tratamientoId"] = json!(2);
    t["envases"] = json!([caja(20, 2)]);
    let e: EntradaPreparacion = serde_json::from_value(json!({
        "desde": "2027-01-04", "dias": 7, "fechaPreparacion": "2027-01-04", "rolValida": "farmaceutico", "consentimiento": true,
        "momentos": [{ "id": 1, "nombre": "Desayuno", "orden": 1 }],
        "tratamientos": [
            { "tratamientoId": 1, "nombre": "Enalapril", "versiones": [diaria("2026-01-01", None)], "envases": [caja(10, 1)] },
            t,
        ],
    }))
    .expect("entrada");
    evaluar_preparacion(&e)
}
fn avisos_de(r: &ResultadoPreparacion, c: CodigoAviso) -> Vec<&str> {
    r.avisos
        .iter()
        .filter(|a| a.codigo == c)
        .map(|a| a.texto.as_str())
        .collect()
}
fn lleva(r: &ResultadoPreparacion, trat: i64) -> usize {
    r.tomas.iter().filter(|t| t.tratamiento_id == trat).count()
}

#[test]
fn revisar_avisa_del_que_va_aparte_sin_posologia_y_no_bloquea() {
    let aparte = |x: Value| {
        let mut t = json!({ "nombre": "Jarabe X", "emblistable": false, "versiones": [] });
        for (k, v) in x.as_object().unwrap() {
            t[k] = v.clone();
        }
        evaluar_con(t)
    };
    let r = aparte(json!({}));
    assert!(r.validable, "{:?}", r.bloqueos);
    assert_eq!(avisos_de(&r, CodigoAviso::AparteSinPosologia).len(), 1);
    assert_eq!(
        CodigoAviso::AparteSinPosologia.as_str(),
        "APARTE_SIN_POSOLOGIA"
    );
    assert_eq!(
        r.aparte.len(),
        1,
        "sale en la hoja aunque no diga cómo se toma"
    );
    for x in [
        json!({ "nota": "5 ml con la cena" }),
        json!({ "versiones": [diaria("2026-01-01", None)] }),
    ] {
        let r = aparte(x);
        assert!(avisos_de(&r, CodigoAviso::AparteSinPosologia).is_empty());
        assert_eq!(r.aparte.len(), 1);
        // Tener pauta no lo mete en el blíster.
        assert_eq!(lleva(&r, 2), 0);
        assert_eq!(lleva(&r, 1), 7);
    }
}

#[test]
fn la_pauta_terminada_de_lo_que_va_aparte_no_sale_como_si_siguiera() {
    let con = |p: Pauta| {
        evaluar_con(json!({ "nombre": "Jarabe X", "emblistable": false, "versiones": [p] }))
    };
    let r = con(diaria("2026-12-01", Some("2027-01-03")));
    assert!(r.aparte.is_empty(), "no va a la etiqueta ni a la hoja");
    assert!(avisos_de(&r, CodigoAviso::PautaTerminada)[0].contains("terminó el 03/01/2027"));
    assert!(r.validable);
    let r = con(diaria("2027-01-11", None));
    assert!(r.aparte.is_empty());
    assert!(avisos_de(&r, CodigoAviso::SinTomasEnPeriodo)[0].contains("empieza el 11/01/2027"));
    // Vale un solo día del blíster: sí sale.
    let r = con(diaria("2026-12-01", Some("2027-01-04")));
    assert_eq!(r.aparte.len(), 1);
    assert!(avisos_de(&r, CodigoAviso::PautaTerminada).is_empty());
}

#[test]
fn la_pauta_con_fin_deja_de_entrar_en_el_blister_al_dia_siguiente() {
    let con = |p: Pauta| evaluar_con(json!({ "nombre": "Antibiótico", "versiones": [p] }));
    let r = con(diaria("2027-01-02", Some("2027-01-08")));
    assert_eq!(lleva(&r, 2), 5, "del lunes 4 al viernes 8");
    assert!(r
        .tomas
        .iter()
        .all(|t| t.tratamiento_id != 2 || t.fecha.as_str() <= "2027-01-08"));
    let av = avisos_de(&r, CodigoAviso::PautaSinCobertura);
    assert!(
        av[0].contains("termina el 08/01/2027") && av[0].contains("09/01/2027 a 10/01/2027"),
        "{av:?}"
    );
    // Terminó antes: ni una, y se dice que terminó.
    let r = con(diaria("2026-12-20", Some("2027-01-03")));
    assert_eq!(lleva(&r, 2), 0);
    assert!(avisos_de(&r, CodigoAviso::PautaTerminada)[0].contains("no entra en este blíster"));
    assert!(avisos_de(&r, CodigoAviso::SinTomasEnPeriodo).is_empty());
}

#[test]
fn si_precisa_vale_sin_dosis_y_las_demas_no() {
    use crate::calendario_pauta::validar_pauta;
    assert!(validar_pauta(&si_precisa(None)).is_empty());
    let sin = Pauta {
        dosis: vec![],
        ..diaria("2027-01-02", None)
    };
    assert_eq!(validar_pauta(&sin), ["la pauta no tiene dosis"]);
    let r = evaluar_con(json!({ "nombre": "Paracetamol", "versiones": [si_precisa(None)] }));
    assert_eq!(r.aparte.len(), 1);
    assert_eq!(r.aparte[0].ademanda, Some(true));
}
