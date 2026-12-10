//! Traducción de `tests/auditoria.test.ts`.
//!
//! Las aserciones sobre valores que JS puede tener y `serde_json::Value` no (`NaN`, `Infinity`, `undefined`,
//! funciones, `BigInt`, `Symbol`, `Date`, `Map`) se traducen comprobando que esos valores NO pueden llegar al
//! dominio: es la garantía equivalente en Rust. Lo representable se comprueba igual que en el TS.

use std::collections::HashSet;
use std::time::Instant;

use serde_json::{json, Value};

use crate::auditoria::*;

const T0_ISO_BASE: i64 = 1_793_181_600_000; // Date.UTC(2026, 9, 28, 10, 0, 0, 0)

/// `new Date(ms).toISOString()`.
fn iso(ms: i64) -> String {
    let dt = chrono::DateTime::from_timestamp_millis(ms).expect("fecha");
    dt.format("%Y-%m-%dT%H:%M:%S%.3fZ").to_string()
}

fn datos(i: i64) -> DatosEntrada {
    DatosEntrada {
        momento: iso(T0_ISO_BASE + i * 1000),
        usuario_id: Some(1),
        accion: "modificar".into(),
        entidad: "paciente".into(),
        entidad_id: Some(i.to_string()),
        antes: json!({ "dosis": i }),
        despues: json!({ "dosis": i + 1 }),
        motivo: Some("ajuste".into()),
        campos_ocultos: None,
    }
}

fn cadena(n: i64) -> Vec<EntradaAuditoria> {
    let mut r = Vec::new();
    let mut prev = HASH_GENESIS.to_string();
    for i in 0..n {
        let e = crear_entrada(&datos(i), &prev).unwrap();
        prev = e.hash.clone();
        r.push(e);
    }
    r
}

fn resto(e: &EntradaAuditoria) -> EntradaSinHash {
    EntradaSinHash {
        momento: e.momento.clone(),
        usuario_id: e.usuario_id,
        accion: e.accion.clone(),
        entidad: e.entidad.clone(),
        entidad_id: e.entidad_id.clone(),
        antes: e.antes.clone(),
        despues: e.despues.clone(),
        motivo: e.motivo.clone(),
        hash_previo: e.hash_previo.clone(),
    }
}

fn error(indice: usize, motivo: MotivoError) -> Option<PrimerError> {
    Some(PrimerError { indice, motivo })
}

fn ocultos(xs: &[&str]) -> Vec<String> {
    xs.iter().map(|s| s.to_string()).collect()
}

fn dif(campo: &str, antes: Option<Value>, despues: Option<Value>) -> Diferencia {
    Diferencia {
        campo: campo.into(),
        antes,
        despues,
    }
}

// ── SHA-256 ──
#[test]
fn sha256_de_abc_coincide_con_el_vector_conocido() {
    assert_eq!(
        sha256_hex("abc"),
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );
}

#[test]
fn sha256_de_cadena_vacia() {
    assert_eq!(
        sha256_hex(""),
        "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
    );
}

#[test]
fn hash_genesis_son_64_ceros() {
    assert_eq!(HASH_GENESIS, "0".repeat(64));
}

// ── canónico ──
#[test]
fn canonico_el_orden_de_claves_no_importa() {
    assert_eq!(
        serializar_canonico(&json!({"b": 1, "a": 2})),
        serializar_canonico(&json!({"a": 2, "b": 1}))
    );
    assert_eq!(
        serializar_canonico(&json!({"b": 1, "a": 2})),
        r#"{"a":2,"b":1}"#
    );
}

#[test]
fn canonico_anidados_ordenados_recursivamente() {
    assert_eq!(
        serializar_canonico(&json!({"z": {"y": 1, "x": [{"b": 1, "a": 2}]}, "a": null})),
        r#"{"a":null,"z":{"x":[{"a":2,"b":1}],"y":1}}"#
    );
}

#[test]
fn canonico_el_orden_de_un_array_si_importa() {
    assert_ne!(
        serializar_canonico(&json!([1, 2])),
        serializar_canonico(&json!([2, 1]))
    );
}

#[test]
fn canonico_unicode_y_escapes() {
    assert_eq!(serializar_canonico(&json!("ñ€😀")), "\"ñ€😀\"");
    assert_eq!(serializar_canonico(&json!("a\"b\n")), "\"a\\\"b\\n\"");
    assert_ne!(
        serializar_canonico(&json!({"ñ": 1})),
        serializar_canonico(&json!({"n": 1}))
    );
}

#[test]
fn canonico_null_distinto_de_ausente() {
    assert_ne!(
        serializar_canonico(&json!({"a": null})),
        serializar_canonico(&json!({}))
    );
    assert_ne!(
        serializar_canonico(&json!({"a": null, "b": 1})),
        serializar_canonico(&json!({"b": 1}))
    );
}

#[test]
fn canonico_cadena_null_distinta_de_null_1_distinto_de_1() {
    assert_ne!(
        serializar_canonico(&json!("null")),
        serializar_canonico(&Value::Null)
    );
    assert_ne!(
        serializar_canonico(&json!("1")),
        serializar_canonico(&json!(1))
    );
    assert_ne!(
        serializar_canonico(&json!(true)),
        serializar_canonico(&json!("true"))
    );
}

#[test]
fn canonico_menos_0_y_0_dan_lo_mismo_decimales_estables() {
    assert_eq!(serializar_canonico(&json!(-0.0)), "0");
    assert_eq!(serializar_canonico(&json!(0.5)), "0.5");
}

#[test]
fn canonico_rechaza_nan_infinity_undefined_funcion_bigint_symbol() {
    // NaN e ±Infinity no se pueden meter en un `Value`: no llegan a serializarse.
    assert!(serde_json::Number::from_f64(f64::NAN).is_none());
    assert!(serde_json::Number::from_f64(f64::INFINITY).is_none());
    assert!(serde_json::Number::from_f64(f64::NEG_INFINITY).is_none());
    assert!(serde_json::from_str::<Value>("NaN").is_err());
    // undefined / función / BigInt / Symbol no existen en JSON. Lo que sí se puede comprobar: la clave con
    // undefined del TS no aparece, y en Rust una clave ausente tampoco.
    assert_eq!(
        serializar_canonico(&json!({"a": {"c": 1}})),
        r#"{"a":{"c":1}}"#
    );
}

#[test]
fn canonico_rechaza_objetos_no_planos_date_map() {
    // Un `Value` no puede ser un Date ni un Map: el sistema de tipos lo rechaza. Una fecha llega como cadena.
    let fecha = json!("2026-10-28T10:00:00.000Z");
    assert_eq!(serializar_canonico(&fecha), "\"2026-10-28T10:00:00.000Z\"");
}

// ── hash sin ambigüedad ──
#[test]
fn sin_ambiguedad_mover_texto_entre_campos_contiguos_cambia_el_hash() {
    let base = DatosEntrada {
        antes: Value::Null,
        despues: Value::Null,
        motivo: None,
        ..datos(0)
    };
    let h = |accion: &str, entidad: &str| {
        crear_entrada(
            &DatosEntrada {
                accion: accion.into(),
                entidad: entidad.into(),
                ..base.clone()
            },
            HASH_GENESIS,
        )
        .unwrap()
        .hash
    };
    let hs: HashSet<String> = [h("ab", "c"), h("a", "bc"), h("a|b", "c"), h("a", "b|c")]
        .into_iter()
        .collect();
    assert_eq!(hs.len(), 4);
}

#[test]
fn sin_ambiguedad_null_vs_cadena_vacia_vs_null_en_motivo() {
    let h = |motivo: Option<&str>| {
        crear_entrada(
            &DatosEntrada {
                motivo: motivo.map(String::from),
                ..datos(0)
            },
            HASH_GENESIS,
        )
        .unwrap()
        .hash
    };
    let hs: HashSet<String> = [h(None), h(Some("")), h(Some("null"))]
        .into_iter()
        .collect();
    assert_eq!(hs.len(), 3);
}

#[test]
fn sin_ambiguedad_usuario_id_null_vs_0_entidad_id_null_vs_vacio() {
    let h = |u: Option<i64>, e: Option<&str>| {
        crear_entrada(
            &DatosEntrada {
                usuario_id: u,
                entidad_id: e.map(String::from),
                ..datos(0)
            },
            HASH_GENESIS,
        )
        .unwrap()
        .hash
    };
    assert_ne!(h(None, Some("x")), h(Some(0), Some("x")));
    assert_ne!(h(Some(1), None), h(Some(1), Some("")));
}

#[test]
fn calcular_hash_es_determinista_y_de_64_hex() {
    let e = &cadena(1)[0];
    assert_eq!(calcular_hash(&resto(e)), e.hash);
    assert_eq!(e.hash.len(), 64);
    assert!(e
        .hash
        .bytes()
        .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c)));
}

#[test]
fn el_orden_de_claves_de_antes_despues_no_cambia_el_hash() {
    let a = crear_entrada(
        &DatosEntrada {
            antes: json!({"x": 1, "y": 2}),
            ..datos(0)
        },
        HASH_GENESIS,
    )
    .unwrap();
    let b = crear_entrada(
        &DatosEntrada {
            antes: json!({"y": 2, "x": 1}),
            ..datos(0)
        },
        HASH_GENESIS,
    )
    .unwrap();
    assert_eq!(a.hash, b.hash);
}

// ── crearEntrada ──
#[test]
fn crear_entrada_exige_momento_iso_con_ms() {
    for m in ["2026-10-28", "2026-10-28T10:00:00Z"] {
        let err = crear_entrada(
            &DatosEntrada {
                momento: m.into(),
                ..datos(0)
            },
            HASH_GENESIS,
        )
        .unwrap_err();
        assert!(err.contains("Momento inválido"), "{err}");
    }
}

#[test]
fn crear_entrada_exige_hash_previo_de_64_hex() {
    let err = crear_entrada(&datos(0), "abc").unwrap_err();
    assert!(err.contains("hashPrevio"), "{err}");
}

#[test]
fn crear_entrada_no_guarda_campos_ocultos_y_enmascara_antes_de_hashear() {
    let d = DatosEntrada {
        antes: json!({"hash_clave": "secreto1", "n": 1}),
        despues: json!({"hash_clave": "secreto2", "n": 2}),
        campos_ocultos: Some(ocultos(&["hash_clave"])),
        ..datos(0)
    };
    let e = crear_entrada(&d, HASH_GENESIS).unwrap();
    assert_eq!(e.antes, json!({"hash_clave": "***", "n": 1}));
    let s = serde_json::to_string(&e).unwrap();
    assert!(!s.contains("secreto"));
    assert!(serde_json::to_value(&e)
        .unwrap()
        .get("camposOcultos")
        .is_none());
    assert!(verificar_cadena(&[e]).ok);
}

#[test]
fn el_secreto_distinto_con_misma_mascara_da_el_mismo_hash() {
    let h = |s: &str| {
        crear_entrada(
            &DatosEntrada {
                despues: json!({"hash_clave": s}),
                campos_ocultos: Some(ocultos(&["hash_clave"])),
                ..datos(0)
            },
            HASH_GENESIS,
        )
        .unwrap()
        .hash
    };
    assert_eq!(h("a"), h("b"));
}

// ── verificarCadena ──
#[test]
fn cadena_vacia_ok() {
    assert_eq!(
        verificar_cadena(&[]),
        ResultadoCadena {
            ok: true,
            primer_error: None
        }
    );
}

#[test]
fn cadena_valida_de_5_entradas() {
    assert_eq!(
        verificar_cadena(&cadena(5)),
        ResultadoCadena {
            ok: true,
            primer_error: None
        }
    );
}

#[test]
fn una_sola_entrada_valida() {
    assert!(verificar_cadena(&cadena(1)).ok);
}

#[test]
fn primera_que_no_enlaza_con_genesis() {
    let c = cadena(3);
    let e = crear_entrada(&datos(0), &"a".repeat(64)).unwrap();
    let mut v = vec![e];
    v.extend_from_slice(&c[1..]);
    assert_eq!(
        verificar_cadena(&v).primer_error,
        error(0, MotivoError::Genesis)
    );
}

#[test]
fn modificar_un_campo_de_una_entrada_intermedia_hash_incorrecto() {
    let mut c = cadena(5);
    c[2].despues = json!({"dosis": 999});
    assert_eq!(
        verificar_cadena(&c),
        ResultadoCadena {
            ok: false,
            primer_error: error(2, MotivoError::HashIncorrecto)
        }
    );
}

#[test]
fn modificar_cada_campo_individualmente_se_detecta() {
    type Cambio = Box<dyn Fn(&mut EntradaAuditoria)>;
    let cambios: Vec<Cambio> = vec![
        Box::new(|e| e.momento = iso(T0_ISO_BASE + 2500)),
        Box::new(|e| e.usuario_id = Some(99)),
        Box::new(|e| e.accion = "borrar".into()),
        Box::new(|e| e.entidad = "x".into()),
        Box::new(|e| e.entidad_id = Some("zz".into())),
        Box::new(|e| e.antes = json!({"dosis": 5})),
        Box::new(|e| e.despues = Value::Null),
        Box::new(|e| e.motivo = Some("otro".into())),
    ];
    for (n, cambio) in cambios.iter().enumerate() {
        let mut c = cadena(4);
        cambio(&mut c[2]);
        let r = verificar_cadena(&c);
        assert!(!r.ok, "cambio {n}");
        assert_eq!(r.primer_error.map(|p| p.indice), Some(2));
    }
}

#[test]
fn modificar_la_primera_entrada() {
    let mut c = cadena(3);
    c[0].accion = "x".into();
    assert_eq!(
        verificar_cadena(&c).primer_error,
        error(0, MotivoError::HashIncorrecto)
    );
}

#[test]
fn modificar_y_recalcular_su_hash_rompe_la_siguiente_cadena_rota() {
    let mut c = cadena(4);
    c[1].motivo = Some("falsificado".into());
    c[1].hash = calcular_hash(&resto(&c[1]));
    assert_eq!(
        verificar_cadena(&c).primer_error,
        error(2, MotivoError::CadenaRota)
    );
}

#[test]
fn borrar_una_entrada_intermedia_cadena_rota() {
    let mut c = cadena(5);
    c.remove(2);
    assert_eq!(
        verificar_cadena(&c).primer_error,
        error(2, MotivoError::CadenaRota)
    );
}

#[test]
fn borrar_la_primera_genesis() {
    let mut c = cadena(4);
    c.remove(0);
    assert_eq!(
        verificar_cadena(&c).primer_error,
        error(0, MotivoError::Genesis)
    );
}

#[test]
fn borrar_la_ultima_no_se_detecta_limitacion_conocida() {
    let mut c = cadena(4);
    c.pop();
    assert!(verificar_cadena(&c).ok);
}

#[test]
fn reordenar_dos_entradas_cadena_rota() {
    let mut c = cadena(5);
    c.swap(1, 2);
    assert!(!verificar_cadena(&c).ok);
    assert_eq!(verificar_cadena(&c).primer_error.map(|p| p.indice), Some(1));
}

#[test]
fn insertar_una_entrada_ajena_en_medio() {
    let mut c = cadena(4);
    let intrusa = crear_entrada(&datos(50), &c[1].hash).unwrap(); // enlaza bien con la 1…
    c.insert(2, intrusa); // …pero la 2 ya no la sigue
    assert_eq!(
        verificar_cadena(&c).primer_error,
        error(3, MotivoError::CadenaRota)
    );
}

#[test]
fn duplicar_una_entrada() {
    let mut c = cadena(3);
    let d = c[1].clone();
    c.insert(1, d);
    assert!(!verificar_cadena(&c).ok);
}

#[test]
fn momentos_decrecientes_con_hashes_consistentes_orden_temporal() {
    let a = crear_entrada(
        &DatosEntrada {
            momento: iso(T0_ISO_BASE + 5000),
            ..datos(0)
        },
        HASH_GENESIS,
    )
    .unwrap();
    let b = crear_entrada(
        &DatosEntrada {
            momento: iso(T0_ISO_BASE + 1000),
            ..datos(1)
        },
        &a.hash,
    )
    .unwrap();
    assert_eq!(
        verificar_cadena(&[a, b]),
        ResultadoCadena {
            ok: false,
            primer_error: error(1, MotivoError::OrdenTemporal)
        }
    );
}

#[test]
fn mismo_momento_en_entradas_consecutivas_es_valido() {
    let a = crear_entrada(&datos(0), HASH_GENESIS).unwrap();
    let b = crear_entrada(
        &DatosEntrada {
            momento: a.momento.clone(),
            ..datos(1)
        },
        &a.hash,
    )
    .unwrap();
    assert!(verificar_cadena(&[a, b]).ok);
}

#[test]
fn entrada_con_valor_no_serializable_no_lanza_hash_incorrecto() {
    // NaN no cabe en un `Value` (ver arriba). El equivalente representable: un valor cambiado por otro que no se
    // hasheó (aquí, el `null` que JSON.stringify da a NaN) se detecta sin lanzar.
    assert!(serde_json::Number::from_f64(f64::NAN).is_none());
    let mut c = cadena(2);
    c[1].antes = Value::Null;
    assert_eq!(
        verificar_cadena(&c).primer_error,
        error(1, MotivoError::HashIncorrecto)
    );
}

#[test]
fn cadena_larga_de_1000_entradas_se_verifica_en_menos_de_1_s() {
    let c = cadena(1000);
    let t = Instant::now();
    let r = verificar_cadena(&c);
    assert!(r.ok);
    assert!(t.elapsed().as_millis() < 1000);
}

#[test]
fn en_una_cadena_de_1000_una_alteracion_en_la_777_se_localiza() {
    let mut c = cadena(1000);
    c[777].motivo = Some("x".into());
    assert_eq!(
        verificar_cadena(&c).primer_error.map(|p| p.indice),
        Some(777)
    );
}

// ── enmascarar y diferencias ──
#[test]
fn enmascarar_a_cualquier_profundidad_en_arrays_sin_mutar() {
    let orig =
        json!({"a": {"hash_clave": "x", "b": [{"hash_clave": "y", "c": 1}]}, "hash_clave": "z"});
    let copia = orig.clone();
    assert_eq!(
        enmascarar(&orig, &ocultos(&["hash_clave"])),
        json!({"a": {"hash_clave": "***", "b": [{"hash_clave": "***", "c": 1}]}, "hash_clave": "***"})
    );
    assert_eq!(orig, copia);
}

#[test]
fn enmascarar_sin_campos_devuelve_el_valor_tal_cual_primitivos_intactos() {
    assert_eq!(enmascarar(&json!(5), &ocultos(&["a"])), json!(5));
    assert_eq!(enmascarar(&Value::Null, &ocultos(&["a"])), Value::Null);
    let o = json!({"a": 1});
    assert_eq!(enmascarar(&o, &[]), o);
}

#[test]
fn diferencias_sin_cambios_vacio() {
    assert_eq!(
        diferencias(
            &json!({"a": 1, "b": {"c": [1, 2]}}),
            &json!({"b": {"c": [1, 2]}, "a": 1}),
            &[]
        ),
        vec![]
    );
}

#[test]
fn diferencias_campo_cambiado_anadido_y_quitado_con_rutas_anidadas() {
    let d = diferencias(
        &json!({"a": 1, "b": {"c": 2, "d": 3}}),
        &json!({"a": 1, "b": {"c": 5, "e": 4}}),
        &[],
    );
    assert_eq!(
        d,
        vec![
            dif("b.c", Some(json!(2)), Some(json!(5))),
            dif("b.d", Some(json!(3)), None),
            dif("b.e", None, Some(json!(4))),
        ]
    );
}

#[test]
fn diferencias_arrays_por_indice() {
    let d = diferencias(
        &json!({"pauta": [1, 2, 3]}),
        &json!({"pauta": [1, 9, 3, 4]}),
        &[],
    );
    assert_eq!(
        d,
        vec![
            dif("pauta.1", Some(json!(2)), Some(json!(9))),
            dif("pauta.3", None, Some(json!(4)))
        ]
    );
}

#[test]
fn diferencias_null_distinto_de_ausente() {
    assert_eq!(
        diferencias(&json!({"a": null}), &json!({}), &[]),
        vec![dif("a", Some(Value::Null), None)]
    );
    assert_eq!(
        diferencias(&json!({"a": null}), &json!({"a": null}), &[]),
        vec![]
    );
}

#[test]
fn diferencias_antes_null_alta_y_despues_null_baja() {
    assert_eq!(
        diferencias(&Value::Null, &json!({"a": 1}), &[]),
        vec![dif("a", None, Some(json!(1)))]
    );
    assert_eq!(
        diferencias(&json!({"a": 1}), &Value::Null, &[]),
        vec![dif("a", Some(json!(1)), None)]
    );
    assert_eq!(diferencias(&Value::Null, &Value::Null, &[]), vec![]);
}

#[test]
fn diferencias_raiz_vacia_no_genera_campos() {
    assert_eq!(diferencias(&json!({}), &json!({}), &[]), vec![]);
    assert_eq!(
        diferencias(&json!({}), &json!({"a": 1}), &[]),
        vec![dif("a", None, Some(json!(1)))]
    );
}

#[test]
fn diferencias_objeto_array_vacio_anidado_es_hoja() {
    assert_eq!(
        diferencias(&json!({"a": []}), &json!({"a": [1]}), &[]),
        vec![
            dif("a", Some(json!([])), None),
            dif("a.0", None, Some(json!(1)))
        ]
    );
}

#[test]
fn diferencias_campos_ocultos_enmascara_y_no_filtra_el_secreto() {
    let d = diferencias(
        &json!({"hash_clave": "viejo", "nombre": "A"}),
        &json!({"hash_clave": "nuevo", "nombre": "B"}),
        &ocultos(&["hash_clave"]),
    );
    assert_eq!(d, vec![dif("nombre", Some(json!("A")), Some(json!("B")))]);
    let d2 = diferencias(
        &json!({"x": {"hash_clave": "v"}}),
        &Value::Null,
        &ocultos(&["hash_clave"]),
    );
    assert_eq!(d2, vec![dif("x.hash_clave", Some(json!("***")), None)]);
    assert!(!serde_json::to_string(&d2).unwrap().contains("\"v\""));
}

// ── Compatibilidad byte a byte con el TS (no está en el .test.ts: vectores calculados con Node) ──
#[test]
fn numeros_como_json_stringify_de_js() {
    for (x, s) in [
        (1.0, "1"),
        (0.1, "0.1"),
        (1e21, "1e+21"),
        (1e20, "100000000000000000000"),
        (1.5e-7, "1.5e-7"),
        (0.000001, "0.000001"),
        (-2.5, "-2.5"),
        (123456.789, "123456.789"),
    ] {
        assert_eq!(serializar_canonico(&json!(x)), s);
    }
}

#[test]
fn claves_ordenadas_por_unidades_utf16_como_sort_de_js() {
    // U+1F600 (sustitutos D83D…) va ANTES que U+FF61 en UTF-16, aunque su punto de código sea mayor.
    assert_eq!(
        serializar_canonico(&json!({"b\u{FF61}": 2, "b😀": 1})),
        "{\"b😀\":1,\"b\u{FF61}\":2}"
    );
}

#[test]
fn hash_identico_al_del_ts() {
    // Valor calculado con `crearEntrada` del TS (Node) para la misma entrada.
    let e = crear_entrada(
        &DatosEntrada {
            momento: "2026-10-28T10:00:00.000Z".into(),
            usuario_id: Some(7),
            accion: "modificar".into(),
            entidad: "pauta".into(),
            entidad_id: Some("42".into()),
            antes: json!({"b😀": 1, "b\u{FF61}": [0.1, 1e21, -0.0, "ñ\u{1}"], "a": null}),
            despues: json!({"x": 1.5e-7, "hash_clave": "secreto"}),
            motivo: Some("ajuste «dosis»".into()),
            campos_ocultos: Some(ocultos(&["hash_clave"])),
        },
        HASH_GENESIS,
    )
    .unwrap();
    assert_eq!(
        e.hash,
        "1d753dfb6a8e024fc91905889151cb249d614ae88fe393a60b34d5b07df2cb98"
    );
}
