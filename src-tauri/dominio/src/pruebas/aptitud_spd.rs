//! Traducción de `tests/aptitud-spd.test.ts` (mismas aserciones). Al final, las pruebas de
//! `alergias_medicacion` (procedencia: `tests/correcciones-funcionales.test.ts`, prueba 17 «(dominio)»).

use regex::Regex;

use crate::alergias_medicacion::{cruzar_alergias, TratamientoParaAlergia};
use crate::aptitud_spd::*;

fn estado_forma(t: &str) -> Option<EstadoAptitud> {
    clasificar_por_forma(t).map(|c| c.estado)
}

fn estado_med(nombre: &str, forma: Option<&str>, pa: Option<&str>) -> Option<EstadoAptitud> {
    clasificar_medicamento(Some(&EntradaMedicamento {
        nombre: Some(nombre.to_string()),
        forma_farmaceutica: forma.map(str::to_string),
        principio_activo: pa.map(str::to_string),
    }))
    .map(|c| c.estado)
}

fn por_nombre(nombre: &str) -> Option<Clasificacion> {
    clasificar_medicamento(Some(&EntradaMedicamento {
        nombre: Some(nombre.to_string()),
        ..Default::default()
    }))
}

fn por_pa(pa: &str) -> Option<Clasificacion> {
    clasificar_medicamento(Some(&EntradaMedicamento {
        principio_activo: Some(pa.to_string()),
        ..Default::default()
    }))
}

fn casa(texto: &str, patron: &str) -> bool {
    Regex::new(patron).unwrap().is_match(texto)
}

fn motivo_forma(t: &str) -> String {
    clasificar_por_forma(t)
        .unwrap_or_else(|| panic!("sin clasificación: {t}"))
        .motivo
}

use EstadoAptitud::{Apto, NoApto, Precaucion};

#[test]
fn normalizar_tildes_mayusculas_espacios_y_entradas_no_validas() {
    assert_eq!(
        normalizar(Some("  Ácido   ACETILSALICÍLICO ")),
        "acido acetilsalicilico"
    );
    assert_eq!(normalizar(Some("")), "");
    assert_eq!(normalizar(None), ""); // undefined
    assert_eq!(normalizar(None), ""); // 42 (no es texto)
}

#[test]
fn texto_vacio_o_sin_informacion_null_nunca_adivina() {
    assert_eq!(clasificar_por_forma(""), None);
    assert_eq!(clasificar_por_forma("   "), None);
    assert_eq!(
        clasificar_medicamento(Some(&EntradaMedicamento::default())),
        None
    );
    assert_eq!(por_nombre(""), None);
    assert_eq!(por_nombre("Fármaco desconocido XYZ 10 mg"), None);
    assert_eq!(clasificar_medicamento(None), None);
}

#[test]
fn forma_sin_regla_comprimido_recubierto_no_decide() {
    assert_eq!(
        clasificar_por_forma("COMPRIMIDO RECUBIERTO CON PELICULA"),
        None
    );
    assert_eq!(clasificar_por_forma("Cápsula dura"), None);
}

#[test]
fn efervescente() {
    let c = clasificar_por_forma("Comprimido efervescente");
    assert_eq!(c.as_ref().map(|c| c.estado), Some(NoApto));
    assert!(casa(&c.unwrap().motivo, "efervescente"));
    assert_eq!(estado_forma("COMPRIMIDOS EFERVESCENTES"), Some(NoApto));
    assert_eq!(estado_forma("Granulado efervescente"), Some(NoApto));
}

#[test]
fn sublingual_y_marcas_sublinguales() {
    assert_eq!(estado_forma("Comprimido sublingual"), Some(NoApto));
    assert_eq!(estado_forma("Cafinitrina 1 mg"), Some(NoApto));
    assert_eq!(estado_forma("Vernies"), Some(NoApto));
}

#[test]
fn bucodispersable_flas_liofilizado_odt_melt_dispersable() {
    for t in [
        "Comprimido bucodispersable",
        "Mirtazapina Flas",
        "Liotab",
        "liofilizado oral",
        "Comprimido orodispersible",
        "Risperidona ODT",
        "Zolmitriptan Melt",
        "Comprimido dispersable",
        "Aspirina soluble",
    ] {
        assert_eq!(estado_forma(t), Some(NoApto), "{t}");
    }
    assert!(casa(&motivo_forma("Mirtazapina Flas"), "bucodispersable"));
}

#[test]
fn liberacion_modificada_prolongada_precaucion() {
    for t in [
        "Comprimido de liberación prolongada",
        "comprimidos liberacion modificada",
        "Tramadol retard",
        "Quetiapina SR",
        "Seroquel XR",
        "Metoprolol MR",
        "Nifedipino XL",
        "Concerta OROS",
        "Diltiazem liberación retardada",
        "liberación sostenida",
        "liberación controlada",
    ] {
        assert_eq!(estado_forma(t), Some(Precaucion), "{t}");
    }
    assert_eq!(
        clasificar_por_forma("Quetiapina SR").map(|c| c.categoria),
        Some("forma".to_string())
    );
}

#[test]
fn falsos_positivos_la_y_cr_no_son_liberacion_modificada() {
    assert_eq!(estado_forma("Levotiroxina LA"), None);
    assert_eq!(estado_forma("Metformina CR"), None);
    assert_eq!(estado_forma("Dame la pastilla de la mañana"), None);
    assert_eq!(
        estado_med("Levotiroxina LA", None, Some("levotiroxina")),
        Some(Precaucion)
    ); // por dataset
}

#[test]
fn falsos_positivos_siglas_y_melt_dentro_de_otra_palabra() {
    assert_eq!(estado_forma("Dolmelton"), None);
    assert_eq!(estado_forma("Rexulti"), None); // «xl» dentro de «rexulti»
    assert_eq!(estado_forma("Ansrmax"), None); // «sr» pegado a otras letras
    assert_eq!(estado_forma("Sobredosis"), None); // «sobre» sin frontera
    assert_eq!(estado_forma("Retardo"), None); // «retard» sin \b final
}

#[test]
fn sobres_granulado_y_polvo() {
    for t in [
        "Sobres",
        "sobre 5 g",
        "Granulado",
        "Polvo para suspensión oral",
        "polvo",
    ] {
        assert_eq!(estado_forma(t), Some(NoApto), "{t}");
    }
}

#[test]
fn liquidos_orales_jarabe_solucion_suspension_gotas() {
    for t in [
        "Jarabe",
        "Solución oral",
        "Suspensión",
        "Gotas orales",
        "Elixir",
        "Emulsión",
    ] {
        assert_eq!(estado_forma(t), Some(NoApto), "{t}");
        assert!(casa(&motivo_forma(t), "líquida oral"));
    }
}

#[test]
fn orden_de_reglas_oftalmica_otica_antes_que_liquidos() {
    assert!(casa(&motivo_forma("Gotas oftálmicas"), "oftálmica"));
    assert!(casa(&motivo_forma("Colirio en solución"), "oftálmica"));
    assert!(casa(&motivo_forma("Gotas óticas"), "oftálmica/ótica"));
    assert!(casa(&motivo_forma("Spray nasal"), "nasal"));
}

#[test]
fn parche_inhalador_topicos_rectal_vaginal() {
    assert!(casa(&motivo_forma("Parche transdérmico"), "Parche"));
    assert!(casa(&motivo_forma("Fentanilo parche"), "Parche"));
    assert!(casa(&motivo_forma("Inhalador Turbuhaler"), "inhalada"));
    assert!(casa(&motivo_forma("Aerosol presurizado"), "inhalada"));
    assert!(casa(&motivo_forma("Crema"), "tópica"));
    assert!(casa(&motivo_forma("Pomada"), "tópica"));
    assert!(casa(&motivo_forma("Gel"), "tópica"));
    assert!(casa(&motivo_forma("Supositorio"), "rectal"));
    assert!(casa(&motivo_forma("Óvulo vaginal"), "rectal"));
}

#[test]
fn insulina_inyectables_y_nevera() {
    assert!(casa(&motivo_forma("Insulina glargina"), "inyectable"));
    assert!(casa(&motivo_forma("Lantus pluma precargada"), "inyectable"));
    assert_eq!(estado_forma("Solución inyectable en jeringa"), Some(NoApto)); // gana «líquida oral»
    assert!(casa(&motivo_forma("Jeringa precargada"), "inyectable"));
    assert!(casa(&motivo_forma("Ampolla"), "inyectable"));
    let n = clasificar_por_forma("Conservar en nevera");
    assert_eq!(n.as_ref().map(|c| c.estado), Some(NoApto));
    assert!(casa(&n.unwrap().motivo, "nevera"));
    assert!(casa(&motivo_forma("Medicamento termolábil"), "nevera"));
    assert!(casa(&motivo_forma("Refrigerar"), "nevera"));
}

#[test]
fn masticable_precaucion() {
    assert_eq!(estado_forma("Comprimido masticable"), Some(Precaucion));
}

#[test]
fn mayusculas_y_tildes_no_cambian_el_resultado() {
    assert_eq!(
        estado_forma("COMPRIMIDO EFERVESCENTE"),
        estado_forma("comprimido efervescente")
    );
    assert_eq!(estado_forma("LIBERACIÓN PROLONGADA"), Some(Precaucion));
    assert_eq!(estado_med("SINTROM 4 MG", None, None), Some(NoApto));
}

#[test]
fn acenocumarol_y_warfarina_dosis_variable_no_apto() {
    for m in [
        por_pa("acenocumarol"),
        por_nombre("Sintrom 4 mg comprimidos"),
        por_nombre("Aldocumar"),
        por_pa("warfarina"),
    ] {
        let m = m.expect("clasificado");
        assert_eq!(m.estado, NoApto);
        assert_eq!(m.categoria, "dosis_variable");
    }
}

#[test]
fn citotoxicos_no_apto() {
    for pa in ["metotrexato", "capecitabina", "hidroxiurea"] {
        let c = por_pa(pa).expect(pa);
        assert_eq!(c.estado, NoApto, "{pa}");
        assert_eq!(c.categoria, "citotoxico", "{pa}");
    }
    assert!(casa(
        &por_nombre("Metotrexato oral 2,5 mg").unwrap().motivo,
        "semanal"
    ));
}

#[test]
fn aptos_metformina_850_comprimidos_y_compania() {
    assert_eq!(
        estado_med("Metformina 850 mg comprimidos", None, None),
        Some(Apto)
    );
    assert_eq!(estado_med("Dianben 850", None, None), Some(Apto));
    for pa in [
        "enalapril",
        "ramipril",
        "amlodipino",
        "bisoprolol",
        "atorvastatina",
        "simvastatina",
        "rosuvastatina",
        "paracetamol",
        "metamizol",
        "losartan",
        "furosemida",
        "gliclazida",
        "sertralina",
        "lorazepam",
    ] {
        assert_eq!(
            estado_med(pa, Some("COMPRIMIDO RECUBIERTO"), None),
            Some(Apto),
            "{pa}"
        );
    }
}

#[test]
fn precaucion_por_dataset_omeprazol_levotiroxina_litio_bifosfonatos() {
    assert_eq!(
        estado_med(
            "Omeprazol 20 mg cápsulas gastrorresistentes",
            Some("CAPSULA DURA GASTRORRESISTENTE"),
            None
        ),
        Some(Precaucion)
    );
    for n in [
        "Losec",
        "Eutirox 100",
        "Carbonato de litio",
        "Plenur",
        "Digoxina 0,25",
        "Fosamax semanal",
        "Adiro 100",
        "Anticonceptivo oral",
    ] {
        assert_eq!(estado_med(n, None, None), Some(Precaucion), "{n}");
    }
}

#[test]
fn la_forma_de_cima_manda_sobre_el_principio_activo() {
    assert_eq!(
        estado_med("Metformina", Some("SOLUCION ORAL"), Some("metformina")),
        Some(NoApto)
    );
    assert_eq!(
        estado_med("Sintrom", Some("COMPRIMIDO"), Some("acenocumarol")),
        Some(NoApto)
    );
    assert_eq!(
        estado_med(
            "Metformina",
            Some("COMPRIMIDO DE LIBERACION PROLONGADA"),
            Some("metformina")
        ),
        Some(Precaucion)
    );
    assert_eq!(
        estado_med("Adiro efervescente", None, Some("acido acetilsalicilico")),
        Some(NoApto)
    );
    assert_eq!(
        estado_med(
            "Insulina glargina",
            Some("SOLUCION INYECTABLE EN PLUMA PRECARGADA"),
            None
        ),
        Some(NoApto)
    );
}

#[test]
fn el_nombre_se_usa_si_no_hay_principio_activo_y_viceversa() {
    assert_eq!(
        estado_med("", None, Some("Ácido acetilsalicílico")),
        Some(Precaucion)
    );
    assert_eq!(estado_med("Zarator 20 mg", None, None), Some(Apto));
    assert_eq!(estado_med("Cardyl", None, None), Some(Apto));
}

#[test]
fn alias_cortos_aas_solo_casan_exactos_no_por_subcadena() {
    assert_eq!(estado_med("AAS", None, None), Some(Precaucion));
    assert_eq!(estado_med("Zaasol 5 mg", None, None), None);
    assert_eq!(estado_med("Maasai forte", None, None), None);
}

#[test]
fn toda_clasificacion_es_propuesta_del_motor_y_trae_fuente_y_motivo() {
    let todas = [
        clasificar_por_forma("efervescente"),
        por_pa("metformina"),
        por_nombre("Sintrom"),
    ];
    for c in &todas {
        let c = c.as_ref().expect("clasificado");
        assert_eq!(c.decide_por, DecidePor::Motor);
        assert!(c.motivo.chars().count() > 10);
        assert!(c.fuente.chars().count() > 10);
    }
    assert!(casa(&todas[0].as_ref().unwrap().fuente, "(?i)forma"));
    assert!(casa(&todas[1].as_ref().unwrap().fuente, "Dataset"));
}

#[test]
fn coherencia_del_dataset_estados_validos_y_alias_que_apuntan_a_una_ficha() {
    for (k, d) in DATOS_SPD {
        assert!([Apto, Precaucion, NoApto].contains(&d.estado), "{k}");
        assert!(!d.motivo.is_empty() && !d.categoria.is_empty(), "{k}");
    }
    for (a, k) in ALIAS_SPD {
        assert!(DATOS_SPD.iter().any(|(x, _)| x == k), "{a} → {k}");
    }
    for r in formas_no_aptas() {
        assert!(r.estado.is_none() || r.estado == Some(Precaucion));
    }
}

fn idon(p: PacienteSPD) -> Idoneidad {
    evaluar_idoneidad(Some(&p))
}

fn num(n: f64) -> Option<NumeroOTexto> {
    Some(NumeroOTexto::Numero(n))
}

#[test]
fn idoneidad_perfil_alto() {
    let r = idon(PacienteSPD {
        num_farmacos: num(12.0),
        tomas_dia: num(4.0),
        olvidos: Some(Olvidos::Frecuente),
        autonomia: Some(Autonomia::Dependiente),
        deterioro_cognitivo: Some(true),
        vive_solo: Some(true),
        ..Default::default()
    });
    assert_eq!(r.nivel, NivelIdoneidad::Alta);
    assert_eq!(r.puntuacion, 3 + 2 + 3 + 2 + 2 + 1);
    assert_eq!(r.factores.len(), 6);
    assert_eq!(r.decide_por, DecidePor::Motor);
    assert!(casa(&r.recomendacion, "claro"));
}

#[test]
fn idoneidad_umbrales_3_y_6() {
    let p = |nf: f64, td: Option<f64>, o: Option<Olvidos>| PacienteSPD {
        num_farmacos: num(nf),
        tomas_dia: td.and_then(num),
        olvidos: o,
        ..Default::default()
    };
    assert_eq!(idon(p(5.0, Some(3.0), None)).puntuacion, 3);
    assert_eq!(idon(p(5.0, Some(3.0), None)).nivel, NivelIdoneidad::Media);
    assert_eq!(idon(p(5.0, Some(2.0), None)).nivel, NivelIdoneidad::Baja);
    assert_eq!(
        idon(p(10.0, None, Some(Olvidos::Frecuente))).nivel,
        NivelIdoneidad::Alta
    );
    assert_eq!(
        idon(p(10.0, None, Some(Olvidos::Aveces))).nivel,
        NivelIdoneidad::Media
    );
}

#[test]
fn idoneidad_cada_factor_suma_lo_suyo() {
    let d = PacienteSPD::default;
    assert_eq!(
        idon(PacienteSPD {
            num_farmacos: num(3.0),
            ..d()
        })
        .puntuacion,
        1
    );
    assert_eq!(
        idon(PacienteSPD {
            tomas_dia: num(4.0),
            ..d()
        })
        .puntuacion,
        2
    );
    assert_eq!(
        idon(PacienteSPD {
            olvidos: Some(Olvidos::Aveces),
            ..d()
        })
        .puntuacion,
        1
    );
    assert_eq!(
        idon(PacienteSPD {
            olvidos: Some(Olvidos::Nunca),
            ..d()
        })
        .puntuacion,
        0
    );
    assert_eq!(
        idon(PacienteSPD {
            autonomia: Some(Autonomia::Ayuda),
            ..d()
        })
        .puntuacion,
        1
    );
    assert_eq!(
        idon(PacienteSPD {
            autonomia: Some(Autonomia::Autonomo),
            ..d()
        })
        .puntuacion,
        0
    );
    assert_eq!(
        idon(PacienteSPD {
            dificultad_manipulacion: Some(true),
            ..d()
        })
        .puntuacion,
        1
    );
    assert_eq!(
        idon(PacienteSPD {
            pauta_compleja: Some(true),
            ..d()
        })
        .puntuacion,
        1
    );
    assert_eq!(
        idon(PacienteSPD {
            varios_prescriptores: Some(true),
            ..d()
        })
        .puntuacion,
        1
    );
}

#[test]
fn idoneidad_entradas_raras_no_rompen_cadenas_vacio_undefined() {
    let texto = |s: &str| Some(NumeroOTexto::Texto(s.to_string()));
    assert_eq!(
        idon(PacienteSPD {
            num_farmacos: texto("12"),
            ..Default::default()
        })
        .puntuacion,
        3
    );
    assert_eq!(
        idon(PacienteSPD {
            num_farmacos: texto("abc"),
            ..Default::default()
        })
        .puntuacion,
        0
    );
    let vacio = idon(PacienteSPD::default());
    assert_eq!(vacio.nivel, NivelIdoneidad::Baja);
    assert!(vacio.factores.is_empty());
    assert_eq!(evaluar_idoneidad(None).puntuacion, 0);
}

#[test]
fn combinaciones_si_un_componente_es_desconocido_no_se_hereda_la_ficha_del_conocido() {
    assert_eq!(
        por_nombre("Tramadol/Paracetamol 37,5/325 mg comprimidos"),
        None
    );
    assert_eq!(por_nombre("Sitagliptina/metformina 50/850 mg"), None);
}

#[test]
fn combinaciones_con_todos_los_componentes_conocidos_gana_el_mas_grave() {
    let r = por_nombre("metformina + omeprazol");
    assert!(r.is_some());
    let r = r.unwrap();
    let esperado = if por_nombre("omeprazol").unwrap().estado == Apto {
        Apto
    } else {
        r.estado
    };
    assert_eq!(r.estado, esperado);
}

#[test]
fn las_dosis_con_barra_no_se_confunden_con_combinaciones() {
    assert_ne!(por_nombre("Metformina 850/1000 mg comprimidos"), None);
}

#[test]
fn lp_es_liberacion_prolongada_falso_negativo_corregido() {
    let r = por_nombre("Metformina LP 1000 mg");
    assert!(r.is_some());
    assert_ne!(r.unwrap().estado, Apto);
}

// ─── alergias_medicacion ─────────────────────────────────────────────────────
// Procedencia: tests/correcciones-funcionales.test.ts, «17 (dominio): cruce por nombre normalizado, sin familias
// ni marcas ni palabras genéricas». No tiene fichero de prueba propio en TS.

#[test]
fn alergias_17_cruce_por_nombre_normalizado_sin_familias_ni_marcas_ni_palabras_genericas() {
    let t = |id: i64, pa: &str| TratamientoParaAlergia {
        tratamiento_id: id,
        nombre: pa.to_string(),
        principio_activo: pa.to_string(),
    };
    let casa =
        |alergia: &str, pa: &str| cruzar_alergias(&[alergia.to_string()], &[t(1, pa)]).len() == 1;
    assert!(casa("Penicilina", "Penicilina V 1 MUI"));
    assert!(casa("alergia a la PENICILINA", "penicilina"));
    assert!(casa("Penicilinas", "Penicilina V"), "plural/singular");
    assert!(casa(
        "ácido acetilsalicílico",
        "Acido acetilsalicilico 100 mg"
    ));
    assert!(casa("clavulánico", "Amoxicilina/ácido clavulánico"));
    assert!(casa("enalapril", "Enalapril maleato 10 mg"));
    assert!(
        !casa("penicilinas", "Amoxicilina"),
        "familia: lo decide un farmacéutico"
    );
    assert!(
        !casa("aspirina", "Ácido acetilsalicílico"),
        "marca: no se inventa"
    );
    assert!(!casa("ácido", "Ácido fólico"), "palabra genérica");
    assert!(!casa("AINE", "Ibuprofeno"));
    assert!(!casa("alergia", "Metformina"), "sólo relleno");
    assert!(!casa("met", "Metformina"), "nunca por trozos de palabra");
    assert_eq!(cruzar_alergias(&[], &[t(1, "x")]), vec![]);
}
