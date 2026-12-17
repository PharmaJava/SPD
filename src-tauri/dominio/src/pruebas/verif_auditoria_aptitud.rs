//! Traducción de `tests/verif-auditoria-aptitud.test.ts`.
//!
//! El PRNG (mulberry32, misma semilla) se crea en cada prueba: en Rust las pruebas no comparten estado ni orden,
//! así que las secuencias aleatorias no coinciden con las del TS; las propiedades comprobadas, sí.
//!
//! Lo que en el TS eran valores imposibles en Rust (`undefined`, `NaN`, `Symbol`, `Date`, `Map`, arrays con huecos,
//! sustitutos sueltos, un `usuarioId` de texto…) se comprueba que NO puede llegar al dominio: o no se puede
//! construir como `serde_json::Value`, o lo rechaza la deserialización. En el fuzz, las mutaciones de tipo que Rust
//! no puede representar se sustituyen por mutaciones del mismo tipo.
use std::time::Instant;

use serde_json::{json, Map, Number, Value};

use crate::aptitud_spd::{
    clasificar_medicamento, clasificar_por_forma, evaluar_idoneidad, normalizar, DecidePor,
    EntradaMedicamento, EstadoAptitud, NivelIdoneidad, NumeroOTexto, PacienteSPD,
};
use crate::auditoria::{
    crear_entrada, diferencias, enmascarar, serializar_canonico, verificar_cadena, DatosEntrada,
    EntradaAuditoria, HASH_GENESIS, MASCARA,
};
use crate::js::numero_js;

// ---- PRNG determinista (mulberry32), semilla propia
struct Rng(u32);
impl Rng {
    fn nuevo() -> Self {
        Rng(987654321)
    }
    fn r(&mut self) -> f64 {
        self.0 = self.0.wrapping_add(0x6D2B79F5);
        let mut t = self.0;
        t = (t ^ (t >> 15)).wrapping_mul(t | 1);
        t ^= t.wrapping_add((t ^ (t >> 7)).wrapping_mul(t | 61));
        f64::from(t ^ (t >> 14)) / 4294967296.0
    }
    fn ri(&mut self, n: usize) -> usize {
        (self.r() * n as f64).floor() as usize
    }
    fn pick<T: Clone>(&mut self, a: &[T]) -> T {
        a[self.ri(a.len())].clone()
    }
    fn str(&mut self) -> String {
        const ALFABETO: [&str; 25] = [
            "a", "b", "Z", "0", "9", " ", "\"", "\\", "/", "\n", "\t", "ñ", "é", "ß", "€", "😀",
            "\u{0}", "\u{2028}", "{", "}", "[", "]", ",", ":", ".",
        ];
        let mut s = String::new();
        for _ in 0..self.ri(6) {
            s.push_str(self.pick(&ALFABETO));
        }
        s
    }
    #[allow(clippy::approx_constant)] // -3.14 es un dato de prueba del TS, no PI
    fn valor(&mut self, prof: usize) -> Value {
        const NUMS: [f64; 13] = [
            0.0,
            1.0,
            -1.0,
            2.0,
            0.5,
            0.1 + 0.2,
            1e21,
            1e-7,
            123456789012.0,
            -3.14,
            255.0,
            1e300,
            9007199254740991.0,
        ];
        let t = self.ri(if prof > 3 { 5 } else { 8 });
        match t {
            0 => Value::String(self.str()),
            1 => num(self.pick(&NUMS)),
            2 => Value::Bool(self.r() < 0.5),
            3 => Value::Null,
            4 => num(self.ri(1000) as f64),
            5 => {
                let n = self.ri(4);
                Value::Array((0..n).map(|_| self.valor(prof + 1)).collect())
            }
            _ => {
                let mut o = Map::new();
                for _ in 0..self.ri(4) {
                    let k = if self.r() < 0.2 {
                        self.ri(20).to_string()
                    } else {
                        self.str()
                    };
                    let v = self.valor(prof + 1);
                    o.insert(k, v);
                }
                Value::Object(o)
            }
        }
    }
}

fn num(x: f64) -> Value {
    Value::Number(Number::from_f64(x).expect("número finito"))
}

/// Identidad estructural con tipos etiquetados (independiente del serializador).
fn ident(v: &Value) -> String {
    match v {
        Value::Null => "N".into(),
        Value::String(s) => format!("S{}", serde_json::to_string(s).unwrap()),
        Value::Number(n) => format!("D{}", numero_js(n.as_f64().unwrap())),
        Value::Bool(b) => format!("B{b}"),
        Value::Array(a) => format!("A[{}]", a.iter().map(ident).collect::<Vec<_>>().join("|")),
        Value::Object(o) => {
            let mut k: Vec<&String> = o.keys().collect();
            k.sort_by(|a, b| crate::js::cmp_utf16(a, b));
            format!(
                "O{{{}}}",
                k.iter()
                    .map(|k| format!("{}={}", serde_json::to_string(k).unwrap(), ident(&o[*k])))
                    .collect::<Vec<_>>()
                    .join("|")
            )
        }
    }
}

// ─────────────────────────────── AUDITORÍA ──────────────────────────────────

fn iso_ms(ms: i64) -> String {
    chrono::DateTime::from_timestamp_millis(ms)
        .unwrap()
        .format("%Y-%m-%dT%H:%M:%S%.3fZ")
        .to_string()
}

const ENERO_2026: i64 = 1_767_225_600_000; // Date.UTC(2026, 0, 1)

#[allow(clippy::too_many_arguments)]
fn datos(
    momento: &str,
    usuario: Option<i64>,
    accion: &str,
    entidad: &str,
    id: Option<String>,
    antes: Value,
    despues: Value,
    motivo: Option<String>,
) -> DatosEntrada {
    DatosEntrada {
        momento: momento.into(),
        usuario_id: usuario,
        accion: accion.into(),
        entidad: entidad.into(),
        entidad_id: id,
        antes,
        despues,
        motivo,
        campos_ocultos: None,
    }
}

fn cadena(g: &mut Rng, n: usize) -> Vec<EntradaAuditoria> {
    let mut out: Vec<EntradaAuditoria> = Vec::new();
    let mut prev = HASH_GENESIS.to_string();
    let mut t = ENERO_2026;
    for _ in 0..n {
        t += g.ri(5000) as i64;
        let usuario = if g.r() < 0.2 {
            None
        } else {
            Some(g.ri(5) as i64)
        };
        let accion = g.pick(&["crear", "modificar", "ver", "imprimir"]);
        let entidad = g.pick(&["paciente", "pauta", "envase"]);
        let id = if g.r() < 0.2 {
            None
        } else {
            Some(g.ri(100).to_string())
        };
        let antes = g.valor(0);
        let despues = g.valor(0);
        let motivo = if g.r() < 0.5 { None } else { Some(g.str()) };
        let e = crear_entrada(
            &datos(
                &iso_ms(t),
                usuario,
                accion,
                entidad,
                id,
                antes,
                despues,
                motivo,
            ),
            &prev,
        )
        .unwrap();
        prev = e.hash.clone();
        out.push(e);
    }
    out
}

fn hex64(g: &mut Rng) -> String {
    (0..64)
        .map(|_| "0123456789abcdef".as_bytes()[g.ri(16)] as char)
        .collect()
}

#[test]
fn fuzz_cadenas_intactas_verifican_cualquier_mutacion_se_detecta_salvo_borrar_la_ultima() {
    let mut g = Rng::nuevo();
    let mut casos = 0;
    for _ in 0..600 {
        let n = 5 + g.ri(46);
        let c = cadena(&mut g, n);
        assert!(verificar_cadena(&c).ok);
        let mut m = c.clone();
        let tipo = g.ri(7);
        #[allow(clippy::needless_late_init)] // (corregido también en integración)
        let descripcion;
        match tipo {
            0 => {
                // cambiar un campo cualquiera por otro valor distinto (del mismo tipo: Rust no admite otro)
                let i = g.ri(n);
                let campo = g.pick(&[
                    "momento",
                    "usuarioId",
                    "accion",
                    "entidad",
                    "entidadId",
                    "antes",
                    "despues",
                    "motivo",
                    "hashPrevio",
                    "hash",
                ]);
                let orig = serde_json::to_value(&m[i]).unwrap()[campo].clone();
                let mut nuevo;
                let mut k = 0;
                loop {
                    nuevo = match campo {
                        "momento" => json!(iso_ms(ENERO_2026 + g.ri(1_000_000_000) as i64)),
                        "hash" | "hashPrevio" => json!(hex64(&mut g)),
                        "usuarioId" => {
                            let o = [Value::Null, json!(g.ri(9))];
                            g.pick(&o)
                        }
                        "antes" | "despues" => g.valor(0),
                        "accion" | "entidad" => {
                            let o = [json!(g.str()), json!("x")];
                            g.pick(&o)
                        }
                        _ => {
                            let o = [Value::Null, json!(g.str()), json!("x")];
                            g.pick(&o)
                        }
                    };
                    k += 1;
                    if ident(&nuevo) != ident(&orig) || k >= 50 {
                        break;
                    }
                }
                if ident(&nuevo) == ident(&orig) {
                    continue;
                }
                let mut v = serde_json::to_value(&m[i]).unwrap();
                v[campo] = nuevo;
                m[i] = serde_json::from_value(v).unwrap();
                descripcion = format!("campo {campo}@{i}");
            }
            1 => {
                // borrar una intermedia
                let i = g.ri(n - 1);
                m.remove(i);
                descripcion = format!("borrar {i}");
            }
            2 => {
                // intercambiar dos
                let i = g.ri(n);
                let mut j = g.ri(n);
                if i == j {
                    j = (j + 1) % n;
                }
                if c[i].hash == c[j].hash {
                    continue;
                }
                m.swap(i, j);
                descripcion = format!("swap {i},{j}");
            }
            3 => {
                // insertar copia de otra entrada en posición arbitraria
                let i = g.ri(n);
                let p = g.ri(n + 1);
                m.insert(p, c[i].clone());
                descripcion = format!("copia {i}@{p}");
            }
            4 => {
                // truncar el medio (borrar un tramo que NO llega al final)
                let i = g.ri(n - 2);
                let tope = n - 1 - i - 1;
                let len = 1 + g.ri(if tope == 0 { 1 } else { tope });
                if i + len >= n {
                    continue;
                }
                m.drain(i..i + len);
                descripcion = format!("truncar {i}+{len}");
            }
            5 => {
                m.remove(0);
                descripcion = "borrar primera".into();
            }
            _ => {
                let i = g.ri(n);
                m[i].antes = json!({ "x": m[i].antes, "extra": 1 });
                descripcion = format!("envolver antes@{i}");
            }
        }
        casos += 1;
        let r = verificar_cadena(&m);
        assert!(!r.ok, "mutación no detectada: {descripcion}");
    }
    assert!(casos > 500);
}

#[test]
fn borrar_la_ultima_no_es_detectable_limitacion_documentada() {
    let mut g = Rng::nuevo();
    let mut c = cadena(&mut g, 10);
    c.pop();
    assert!(verificar_cadena(&c).ok);
}

#[test]
fn cadena_vacia_ok_basura_estructural_no_lanza_devuelve_ok_false() {
    assert!(verificar_cadena(&[]).ok);
    // [null], [{}], [42], ['x'], [{hash:'a'}]: no son entradas y no llegan al dominio (no deserializan).
    for malo in [
        json!([null]),
        json!([{}]),
        json!([42]),
        json!(["x"]),
        json!([{ "hash": "a" }]),
    ] {
        assert!(serde_json::from_value::<Vec<EntradaAuditoria>>(malo).is_err());
    }
    // segunda posición corrupta: una entrada con datos que no casan con su hash
    let mut g = Rng::nuevo();
    let c = cadena(&mut g, 3);
    let mut corrupta = c[1].clone();
    corrupta.hash = String::new();
    corrupta.hash_previo = String::new();
    assert!(!verificar_cadena(&[c[0].clone(), corrupta]).ok);
}

#[test]
fn serializar_canonico_no_colisiona_entre_valores_distintos_5000_pares() {
    let mut g = Rng::nuevo();
    let mut distintos = 0;
    for i in 0..5000 {
        let a = g.valor(0);
        let b = if i % 3 == 0 { a.clone() } else { g.valor(0) };
        let sa = serializar_canonico(&a);
        let sb = serializar_canonico(&b);
        if ident(&a) == ident(&b) {
            assert_eq!(sa, sb, "iguales deben serializar igual");
        } else {
            distintos += 1;
            assert_ne!(sa, sb, "colisión: {} vs {}", ident(&a), ident(&b));
        }
    }
    assert!(distintos > 3000);
}

#[test]
fn serializar_canonico_orden_de_claves_irrelevante_casos_de_borde() {
    let s = |v: Value| serializar_canonico(&v);
    assert_eq!(s(json!({ "b": 1, "a": 2 })), s(json!({ "a": 2, "b": 1 })));
    assert_eq!(
        s(json!({ "10": 1, "9": 2, "a": 3 })),
        s(json!({ "a": 3, "9": 2, "10": 1 }))
    );
    assert_eq!(s(num(-0.0)), s(num(0.0)));
    assert_eq!(s(num(1e21)), "1e+21");
    assert_eq!(s(num(0.1 + 0.2)), "0.30000000000000004");
    assert_ne!(s(json!("1")), s(json!(1)));
    assert_ne!(s(Value::Null), s(json!("null")));
    assert_ne!(s(json!({ "a": null })), s(json!({})));
    assert_ne!(s(json!([])), s(json!({})));
    assert_ne!(s(json!(["a,b"])), s(json!(["a", "b"])));
    assert_ne!(s(json!("a\"b")), s(json!("a\\\"b")));
    assert_ne!(s(json!({ "a\":1,\"b": 2 })), s(json!({ "a": 1, "b": 2 })));
    // sustitutos sueltos: una String de Rust no puede contenerlos (no llegan al dominio)
    assert!(serde_json::from_str::<Value>(r#""\ud800""#).is_err());
    assert_ne!(s(json!("\u{FFFD}")), s(json!("\u{FFFC}")));
    // orden unicode: astral vs BMP alto — determinista aunque no sea «punto de código»
    let o1 = json!({ "\u{1F600}": 1, "\u{FFFF}": 2 });
    let o2 = json!({ "\u{FFFF}": 2, "\u{1F600}": 1 });
    assert_eq!(s(o1), s(o2));
    // fechas límite en el momento
    let e = crear_entrada(
        &datos(
            "2026-13-01T00:00:00.000Z",
            Some(1),
            "a",
            "e",
            None,
            Value::Null,
            Value::Null,
            None,
        ),
        HASH_GENESIS,
    );
    assert!(e.unwrap_err().contains("Momento"));
    assert!(crear_entrada(
        &datos(
            "9999-12-31T23:59:59.999Z",
            Some(1),
            "a",
            "e",
            None,
            Value::Null,
            Value::Null,
            None
        ),
        HASH_GENESIS
    )
    .is_ok());
}

#[test]
fn serializar_canonico_rechaza_lo_no_inequivoco() {
    // undefined, NaN, ±Infinity, BigInt, funciones, Symbol, Date, Map, [1, undefined] y clases no se pueden
    // construir como `Value`: no llegan a serializar_canonico.
    for x in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        assert!(Number::from_f64(x).is_none());
    }
    for texto in [
        "undefined",
        "NaN",
        "Infinity",
        "-Infinity",
        "1n",
        "[1, undefined]",
    ] {
        assert!(serde_json::from_str::<Value>(texto).is_err(), "{texto}");
    }
}

#[test]
fn arrays_dispersos_huecos_no_producen_json_invalido_silencioso() {
    // `[1, , 3]` no existe en Rust ni en JSON: no se puede construir.
    assert!(serde_json::from_str::<Value>("[1,,3]").is_err());
}

#[test]
fn clave_proto_propia_json_parse_sobrevive_a_enmascarar_y_al_hash() {
    let v: Value = serde_json::from_str(r#"{"__proto__":{"a":1},"b":2}"#).unwrap();
    assert_eq!(serializar_canonico(&v), r#"{"__proto__":{"a":1},"b":2}"#);
    let m = enmascarar(&v, &["zzz".into()]); // sin ocultos devuelve el mismo
    assert_eq!(serializar_canonico(&m), r#"{"__proto__":{"a":1},"b":2}"#);
    let m2 = enmascarar(&v, &["b".into()]);
    assert_eq!(
        serializar_canonico(&m2),
        r#"{"__proto__":{"a":1},"b":"***"}"#
    );
    let m3 = enmascarar(&v, &["a".into()]); // enmascara a profundidad dentro de __proto__
    assert_eq!(
        serializar_canonico(&m3),
        r#"{"__proto__":{"a":"***"},"b":2}"#
    );
}

#[test]
fn enmascarar_profundidad_arrays_no_muta_claves_ocultas_con_valor_objeto() {
    let orig = json!({ "a": { "clave": "x", "l": [{ "clave": 1 }, [{ "hash_clave": { "z": 1 } }]] }, "hash_clave": "sec" });
    let copia = orig.clone();
    let m = enmascarar(&orig, &["clave".into(), "hash_clave".into()]);
    assert_eq!(orig, copia);
    assert_eq!(m["hash_clave"], MASCARA);
    assert_eq!(m["a"]["clave"], MASCARA);
    assert_eq!(m["a"]["l"][0]["clave"], MASCARA);
    assert_eq!(m["a"]["l"][1][0]["hash_clave"], MASCARA);
    // la entrada creada nunca contiene el secreto
    let ocultos = Some(vec!["hash_clave".to_string()]);
    let e = crear_entrada(
        &DatosEntrada {
            campos_ocultos: ocultos.clone(),
            ..datos(
                "2026-01-01T00:00:00.000Z",
                Some(1),
                "m",
                "u",
                Some("1".into()),
                orig.clone(),
                json!({ "hash_clave": "nuevo" }),
                None,
            )
        },
        HASH_GENESIS,
    )
    .unwrap();
    let txt = serde_json::to_string(&e).unwrap();
    assert!(!txt.contains("sec") && !txt.contains("nuevo"));
    // un secreto de otro tipo distinto no cambia el hash (enmascarado antes)
    let e2 = crear_entrada(
        &DatosEntrada {
            campos_ocultos: ocultos,
            ..datos(
                "2026-01-01T00:00:00.000Z",
                Some(1),
                "m",
                "u",
                Some("1".into()),
                orig,
                json!({ "hash_clave": 12345 }),
                None,
            )
        },
        HASH_GENESIS,
    )
    .unwrap();
    assert_eq!(e.hash, e2.hash);
}

#[test]
fn enmascarar_no_deja_pasar_claves_ocultas_dentro_de_objetos_no_planos_fallan_no_se_filtran() {
    // Un objeto no plano (`new Date()`) no se puede construir como `Value`: en Rust todo objeto es plano y su
    // clave oculta se enmascara.
    let e = crear_entrada(
        &DatosEntrada {
            campos_ocultos: Some(vec!["hash_clave".into()]),
            ..datos(
                "2026-01-01T00:00:00.000Z",
                Some(1),
                "m",
                "u",
                None,
                json!({ "f": {}, "hash_clave": "x" }),
                Value::Null,
                None,
            )
        },
        HASH_GENESIS,
    )
    .unwrap();
    assert_eq!(e.antes["hash_clave"], MASCARA);
}

#[test]
fn diferencias_sin_filtrar_secretos_y_sin_perder_cambios_con_puntos_en_claves() {
    let d = diferencias(
        &json!({ "hash_clave": "a", "x": 1 }),
        &json!({ "hash_clave": "b", "x": 2 }),
        &["hash_clave".into()],
    );
    assert_eq!(
        d.iter().map(|x| x.campo.as_str()).collect::<Vec<_>>(),
        ["x"]
    );
    // clave con punto vs anidado: ambos cambian y los dos deben aparecer
    let antes = json!({ "a": { "b": 1 }, "a.b": 10 });
    let despues = json!({ "a": { "b": 2 }, "a.b": 20 });
    let r = diferencias(&antes, &despues, &[]);
    assert!(
        r.len() >= 2,
        "se perdió un cambio por colisión de ruta: {}",
        serde_json::to_string(&r).unwrap()
    );
}

// ─────────────────────────────── APTITUD ────────────────────────────────────

fn est(nombre: &str, forma: Option<&str>, pa: Option<&str>) -> Option<EstadoAptitud> {
    let e = EntradaMedicamento {
        nombre: Some(nombre.into()),
        forma_farmaceutica: forma.map(Into::into),
        principio_activo: pa.map(Into::into),
    };
    clasificar_medicamento(Some(&e)).map(|r| r.estado)
}

#[test]
fn aptitud_100_casos_con_estado_esperado_claro() {
    use EstadoAptitud::{Apto as A, NoApto as N, Precaucion as P};
    type Caso<'a> = (
        &'a str,
        Option<&'a str>,
        Option<&'a str>,
        Option<EstadoAptitud>,
    );
    let casos: Vec<Caso> = vec![
        (
            "Sintrom 4 mg",
            Some("COMPRIMIDO"),
            Some("acenocumarol"),
            Some(N),
        ),
        (
            "Aldocumar 5 mg",
            Some("COMPRIMIDO"),
            Some("warfarina"),
            Some(N),
        ),
        (
            "Methotrexate",
            Some("COMPRIMIDO"),
            Some("metotrexato"),
            Some(N),
        ),
        (
            "Xeloda",
            Some("COMPRIMIDO RECUBIERTO CON PELICULA"),
            Some("capecitabina"),
            Some(N),
        ),
        ("Hydrea", Some("CAPSULA DURA"), Some("hidroxiurea"), Some(N)),
        ("Cafinitrina", Some("COMPRIMIDO"), None, Some(N)),
        ("Vernies", Some("COMPRIMIDO SUBLINGUAL"), None, Some(N)),
        (
            "Efferalgan 1 g",
            Some("COMPRIMIDO EFERVESCENTE"),
            Some("paracetamol"),
            Some(N),
        ),
        (
            "Paracetamol 1 g efervescente",
            None,
            Some("paracetamol"),
            Some(N),
        ),
        ("Adiro efervescente", None, None, Some(N)),
        (
            "Zolmitriptan Flas",
            Some("COMPRIMIDO BUCODISPERSABLE"),
            None,
            Some(N),
        ),
        ("Mirtazapina Flas", None, None, Some(N)),
        (
            "Lamotrigina dispersable",
            Some("COMPRIMIDO DISPERSABLE"),
            None,
            Some(N),
        ),
        (
            "Zomig Rapimelt",
            Some("COMPRIMIDO ORODISPERSABLE"),
            None,
            Some(N),
        ),
        (
            "Olanzapina Velotab",
            Some("LIOFILIZADO ORAL"),
            None,
            Some(N),
        ),
        ("Almax", Some("GRANULADO"), None, Some(N)),
        (
            "Paracetamol 1 g",
            Some("SOBRE"),
            Some("paracetamol"),
            Some(N),
        ),
        ("Gaviscon", Some("SUSPENSION ORAL"), None, Some(N)),
        ("Dolalgial", Some("SOLUCION ORAL"), None, Some(N)),
        ("Apiretal gotas", Some("GOTAS ORALES"), None, Some(N)),
        ("Tobradex", Some("COLIRIO EN SUSPENSION"), None, Some(N)),
        ("Otix", Some("GOTAS OTICAS"), None, Some(N)),
        (
            "Rhinocort",
            Some("SUSPENSION PARA PULVERIZACION NASAL"),
            None,
            Some(N),
        ),
        (
            "Ventolin",
            Some("SUSPENSION PARA INHALACION EN ENVASE A PRESION"),
            None,
            Some(N),
        ),
        ("Symbicort", Some("POLVO PARA INHALACION"), None, Some(N)),
        (
            "Fentanilo Matrix",
            Some("PARCHE TRANSDERMICO"),
            None,
            Some(N),
        ),
        ("Voltaren", Some("EMULGEL"), None, Some(N)),
        ("Fucidine", Some("CREMA"), None, Some(N)),
        ("Diazepam", Some("SUPOSITORIO"), None, Some(N)),
        ("Gine Canesten", Some("COMPRIMIDO VAGINAL"), None, Some(N)),
        (
            "Lantus",
            Some("SOLUCION INYECTABLE EN PLUMA PRECARGADA"),
            Some("insulina glargina"),
            Some(N),
        ),
        ("Enoxaparina", Some("JERINGA PRECARGADA"), None, Some(N)),
        ("Eutirox 50 mcg", Some("COMPRIMIDO"), None, Some(P)),
        ("Levothroid", None, None, Some(P)),
        (
            "Digoxina Kern",
            Some("COMPRIMIDO"),
            Some("digoxina"),
            Some(P),
        ),
        (
            "Plenur 400",
            Some("COMPRIMIDO DE LIBERACION PROLONGADA"),
            None,
            Some(P),
        ),
        ("Carbonato de litio", Some("COMPRIMIDO"), None, Some(P)),
        (
            "Fosamax 70",
            Some("COMPRIMIDO"),
            Some("alendronato"),
            Some(P),
        ),
        (
            "Omeprazol Normon",
            Some("CAPSULA DURA GASTRORRESISTENTE"),
            Some("omeprazol"),
            Some(P),
        ),
        (
            "Pantoprazol",
            Some("COMPRIMIDO GASTRORRESISTENTE"),
            Some("pantoprazol"),
            Some(P),
        ),
        (
            "Adiro 100",
            Some("COMPRIMIDO GASTRORRESISTENTE"),
            None,
            Some(P),
        ),
        (
            "Metformina 850",
            Some("COMPRIMIDO RECUBIERTO"),
            Some("metformina"),
            Some(A),
        ),
        ("Dianben 850", Some("COMPRIMIDO"), None, Some(A)),
        (
            "Enalapril Cinfa 20",
            Some("COMPRIMIDO"),
            Some("enalapril"),
            Some(A),
        ),
        (
            "Amlodipino",
            Some("COMPRIMIDO"),
            Some("amlodipino"),
            Some(A),
        ),
        (
            "Atorvastatina",
            Some("COMPRIMIDO RECUBIERTO CON PELICULA"),
            Some("atorvastatina"),
            Some(A),
        ),
        ("Orfidal 1 mg", Some("COMPRIMIDO"), None, Some(A)),
        ("Nolotil", Some("CAPSULA DURA"), Some("metamizol"), Some(A)),
        (
            "Sertralina",
            Some("COMPRIMIDO"),
            Some("sertralina"),
            Some(A),
        ),
        (
            "Furosemida",
            Some("COMPRIMIDO"),
            Some("furosemida"),
            Some(A),
        ),
        ("Losartan", Some("COMPRIMIDO"), Some("losartan"), Some(A)),
        (
            "Gliclazida",
            Some("COMPRIMIDO"),
            Some("gliclazida"),
            Some(A),
        ),
        // liberación modificada
        ("Tramadol retard", Some("COMPRIMIDO"), None, Some(P)),
        ("Quetiapina XR", Some("COMPRIMIDO"), None, Some(P)),
        ("Quetiapina XL", Some("COMPRIMIDO"), None, Some(P)),
        ("Metformina SR", None, Some("metformina"), Some(P)),
        ("Paroxetina MR", None, None, Some(P)),
        (
            "Concerta",
            Some("COMPRIMIDO DE LIBERACION PROLONGADA"),
            None,
            Some(P),
        ),
        ("Nifedipino OROS", None, None, Some(P)),
        (
            "Diltiazem",
            Some("COMPRIMIDO DE LIBERACION MODIFICADA"),
            None,
            Some(P),
        ),
        (
            "Venlafaxina",
            Some("CAPSULA DE LIBERACION PROLONGADA"),
            None,
            Some(P),
        ),
        (
            "Metformina",
            Some("COMPRIMIDO DE LIBERACION RETARDADA"),
            Some("metformina"),
            Some(P),
        ),
        ("Masticable", Some("COMPRIMIDO MASTICABLE"), None, Some(P)),
        // sin información → None
        ("Fármaco desconocido 5 mg", Some("COMPRIMIDO"), None, None),
        ("", None, None, None),
    ];
    assert!(casos.len() >= 60);
    let mut fallos: Vec<String> = Vec::new();
    for (n, f, pa, esp) in casos {
        let got = est(n, f, pa);
        if got != esp {
            fallos.push(format!(
                "{n} | {f:?} | {pa:?}: esperado {esp:?}, obtenido {got:?}"
            ));
        }
    }
    assert_eq!(fallos, Vec::<String>::new());
}

#[test]
fn aptitud_falsos_positivos_por_subcadena_en_la_forma() {
    // ninguna de estas formas/nombres contiene la palabra de la regla como palabra
    let inocuos = [
        "COMPRIMIDO RECUBIERTO",
        "COMPRIMIDO",
        "CAPSULA DURA",
        "CAPSULA BLANDA",
        "COMPRIMIDO CON LA COMIDA",
        "COMPRIMIDO DE CROMO",
        "COMPRIMIDO CR",
        "COMPRIMIDO LA",
        "ALMA",
        "Salazopyrina",
        "Carvedilol",
        "Melatonina",
        "Gelocatil",
        "Mesalazina",
        "Doxazosina",
        "Bromazepam",
        "Diazepam",
        "Cresemba",
        "Xarelto",
        "Gotas",
    ];
    let esperado_null = [
        "COMPRIMIDO RECUBIERTO",
        "COMPRIMIDO",
        "CAPSULA DURA",
        "CAPSULA BLANDA",
        "COMPRIMIDO CON LA COMIDA",
        "COMPRIMIDO DE CROMO",
        "COMPRIMIDO CR",
        "COMPRIMIDO LA",
        "ALMA",
        "Salazopyrina",
        "Carvedilol",
        "Melatonina",
        "Gelocatil",
        "Mesalazina",
        "Doxazosina",
        "Bromazepam",
        "Diazepam",
        "Cresemba",
        "Xarelto",
    ];
    for t in esperado_null {
        assert_eq!(clasificar_por_forma(t), None, "falso positivo con «{t}»");
    }
    assert!(clasificar_por_forma("Gotas").is_some() && !inocuos.is_empty());
}

#[test]
fn aptitud_falsos_positivos_reales_por_subcadena_otic_soluble() {
    // «antibiótico/probiótico/osmótico/hipnótico» contienen «otic» pero NO son vía ótica
    let re = regex::Regex::new("(?i)ótica|otica").unwrap();
    for t in [
        "Probiotico en capsulas",
        "Laxante osmotico comprimido",
        "Antibiotico oral comprimido",
        "Hipnotico comprimido",
    ] {
        let r = clasificar_por_forma(t);
        assert!(
            r.as_ref().is_none_or(|r| !re.is_match(&r.motivo)),
            "motivo ótico falso con «{t}»: {r:?}"
        );
    }
}

#[test]
fn aptitud_esomeprazol_se_resuelve_a_su_ficha_no_a_la_de_omeprazol() {
    let r = clasificar_medicamento(Some(&EntradaMedicamento {
        principio_activo: Some("esomeprazol magnesio trihidrato".into()),
        ..Default::default()
    }))
    .unwrap();
    assert!(r.motivo.contains("Granulado gastrorresistente: no partir"));
}

#[test]
fn aptitud_nombres_que_coinciden_con_propiedades_de_object_nunca_devuelven_basura() {
    for x in [
        "constructor",
        "__proto__",
        "CONSTRUCTOR",
        "hasOwnProperty",
        "toString",
        "valueOf",
        "__defineGetter__",
        "prototype",
    ] {
        for campo in 0..3 {
            let mut e = EntradaMedicamento::default();
            match campo {
                0 => e.nombre = Some(x.into()),
                1 => e.principio_activo = Some(x.into()),
                _ => e.forma_farmaceutica = Some(x.into()),
            }
            // El estado es un enum: si hay resultado, es uno de los tres.
            let r = clasificar_medicamento(Some(&e));
            assert!(r.is_none_or(|r| matches!(
                r.estado,
                EstadoAptitud::Apto | EstadoAptitud::Precaucion | EstadoAptitud::NoApto
            )));
        }
    }
}

#[test]
fn aptitud_normalizacion_tildes_mayusculas_espacios_entradas_raras() {
    assert_eq!(
        normalizar(Some("  ÁCIDO   Acetilsalicílico \n")),
        "acido acetilsalicilico"
    );
    assert_eq!(normalizar(Some("ñandú")), "nandu");
    assert_eq!(normalizar(None), "");
    // `normalizar(123)` y `normalizar(null)`: en Rust sólo puede llegar texto o nada.
    assert_eq!(
        est("ADIRO 100", None, Some("ÁCIDO ACETILSALICÍLICO")),
        Some(EstadoAptitud::Precaucion)
    );
    assert_eq!(
        est("x", Some("Comprimido   EFERVESCENTE"), None),
        Some(EstadoAptitud::NoApto)
    );
    assert_eq!(
        est("x", Some("Liberación   Prolongada"), None),
        Some(EstadoAptitud::Precaucion)
    );
    assert_eq!(
        est("x", Some("LIBERACIÓN MODIFICADA"), None),
        Some(EstadoAptitud::Precaucion)
    );
    // descompuesto NFD vs compuesto NFC
    assert_eq!(
        est("x", Some("liberacio\u{301}n prolongada"), None),
        Some(EstadoAptitud::Precaucion)
    );
    // entradas inválidas: undefined/null/{} → null; las de tipo equivocado no deserializan
    assert_eq!(clasificar_medicamento(None), None);
    assert_eq!(
        clasificar_medicamento(Some(&EntradaMedicamento::default())),
        None
    );
    let e: EntradaMedicamento = serde_json::from_value(json!({ "nombre": null })).unwrap();
    assert_eq!(clasificar_medicamento(Some(&e)), None);
    for bad in [
        json!({ "nombre": 5 }),
        json!({ "formaFarmaceutica": {} }),
        json!({ "principioActivo": [] }),
    ] {
        assert!(serde_json::from_value::<EntradaMedicamento>(bad).is_err());
    }
}

#[test]
fn aptitud_aas_solo_exacto_alias_cortos_no_disparan_por_subcadena() {
    assert_eq!(est("AAS", None, None), Some(EstadoAptitud::Precaucion));
    assert_eq!(est("Paraasol comprimidos", None, None), None);
    assert_eq!(est("Baasen", None, None), None);
}

#[test]
fn aptitud_rendimiento_y_sin_regex_catastroficas_1_mb() {
    let casos = [
        "a".repeat(1_000_000),
        " ".repeat(1_000_000),
        "comprimido ".repeat(100_000),
        "sobre".repeat(200_000),
        "x".repeat(500_000) + " sobre",
        "é".repeat(500_000),
        "sr ".repeat(300_000),
        "\u{301}".repeat(1_000_000),
    ];
    // Tope ×10 sólo en depuración (decisión de docs/MIGRACION-TAURI.md): sigue detectando un coste cuadrático.
    let tope_ms = if cfg!(debug_assertions) { 10_000 } else { 1000 };
    for t in &casos {
        let t0 = Instant::now();
        clasificar_medicamento(Some(&EntradaMedicamento {
            nombre: Some(t.clone()),
            forma_farmaceutica: Some(t.clone()),
            principio_activo: Some(t.clone()),
        }));
        let dt = t0.elapsed().as_millis();
        assert!(
            dt < tope_ms,
            "lento ({dt} ms) con entrada de {} chars",
            crate::js::longitud_js(t)
        );
    }
}

#[test]
fn aptitud_siempre_decide_por_motor_y_campos_completos() {
    for n in [
        "Sintrom",
        "Eutirox",
        "Dianben",
        "Efferalgan efervescente",
        "Tramadol retard",
        "zzz",
    ] {
        let r = clasificar_medicamento(Some(&EntradaMedicamento {
            nombre: Some(n.into()),
            ..Default::default()
        }));
        if let Some(r) = r {
            assert_eq!(r.decide_por, DecidePor::Motor);
            assert!(!r.motivo.is_empty() && !r.fuente.is_empty() && !r.categoria.is_empty());
        }
    }
}

#[test]
fn aptitud_ordenacion_coherente_la_forma_manda_sobre_el_principio_activo_apto() {
    assert_eq!(
        est("Metformina 850 sobres", None, Some("metformina")),
        Some(EstadoAptitud::NoApto)
    );
    assert_eq!(
        est(
            "Metformina",
            Some("COMPRIMIDO EFERVESCENTE"),
            Some("metformina")
        ),
        Some(EstadoAptitud::NoApto)
    );
    assert_eq!(
        est("Sintrom", Some("SOBRE"), Some("acenocumarol")),
        Some(EstadoAptitud::NoApto)
    );
}

#[test]
fn idoneidad_robustez_de_entradas() {
    let t = |s: &str| Some(NumeroOTexto::Texto(s.into()));
    let pacientes = [
        None,
        Some(PacienteSPD::default()),
        Some(PacienteSPD {
            num_farmacos: t("abc"),
            ..Default::default()
        }),
        Some(PacienteSPD {
            num_farmacos: t("-5"),
            ..Default::default()
        }),
        Some(PacienteSPD {
            num_farmacos: Some(NumeroOTexto::Numero(f64::NAN)),
            ..Default::default()
        }),
        Some(PacienteSPD {
            tomas_dia: Some(NumeroOTexto::Numero(f64::INFINITY)),
            ..Default::default()
        }),
        Some(PacienteSPD {
            num_farmacos: t("12 fármacos"),
            ..Default::default()
        }),
    ];
    for p in &pacientes {
        let r = evaluar_idoneidad(p.as_ref());
        assert!(r.puntuacion >= 0);
        assert!(matches!(
            r.nivel,
            NivelIdoneidad::Alta | NivelIdoneidad::Media | NivelIdoneidad::Baja
        ));
    }
    assert_eq!(
        evaluar_idoneidad(Some(&PacienteSPD {
            num_farmacos: t("12 fármacos"),
            ..Default::default()
        }))
        .puntuacion,
        3
    );
    let p: PacienteSPD = serde_json::from_value(json!({ "numFarmacos": 10 })).unwrap();
    assert_eq!(evaluar_idoneidad(Some(&p)).nivel, NivelIdoneidad::Media);
    let p: PacienteSPD =
        serde_json::from_value(json!({ "numFarmacos": 10, "tomasDia": 4, "olvidos": "frecuente" }))
            .unwrap();
    assert_eq!(evaluar_idoneidad(Some(&p)).nivel, NivelIdoneidad::Alta);
}

// Informe (no aserciones): casos discutibles clínicamente.
#[test]
fn informe_de_casos_discutibles_no_falla() {
    let discutibles: [(&str, Option<&str>, Option<&str>); 12] = [
        ("Metformina LP", None, Some("metformina")),
        ("Diltiazem LP", None, None),
        ("Alprazolam CR", None, None),
        ("Comprimido de acción prolongada", Some("prolongada"), None),
        ("Diclofenaco", Some("COMPRIMIDO GASTRORRESISTENTE"), None),
        (
            "Metformina/Sitagliptina",
            None,
            Some("sitagliptina/metformina"),
        ),
        ("Tramadol/Paracetamol", None, Some("paracetamol")),
        (
            "Paracetamol",
            Some("COMPRIMIDO BUCODISPERSABLE"),
            Some("paracetamol"),
        ),
        ("Fosamax Plus D", None, None),
        ("Levotiroxina", Some("CAPSULA BLANDA"), Some("levotiroxina")),
        ("Alendronato semanal", None, Some("alendronato")),
        (
            "Metotrexato",
            Some("SOLUCION INYECTABLE"),
            Some("metotrexato"),
        ),
    ];
    let lineas: Vec<String> = discutibles
        .iter()
        .map(|(n, f, p)| format!("{n} | {f:?} | {p:?} -> {:?}", est(n, *f, *p)))
        .collect();
    println!("DISCUTIBLES:\n{}", lineas.join("\n"));
}
