//! Traducción de `tests/verif-gs1-clave-caducidad.test.ts` (verificación independiente de GS1, clave de recuperación y
//! caducidad del SPD), con las mismas aserciones, semillas y casos.
//!
//! El PRNG (mulberry32, misma semilla) se crea en cada prueba: así salen exactamente los mismos casos que en el TS.
//! Lo que en el TS eran valores imposibles en Rust (`undefined`, `null`, números o `Date` donde va un texto, una
//! `Date` inválida como fecha de referencia) no puede llegar al dominio: se comprueba que no deserializa o que el tipo
//! no lo admite, y se dice en cada prueba.
use chrono::{Datelike, Duration, NaiveDate};
use serde_json::json;

use crate::caducidad_spd::*;
use crate::clave_recuperacion::*;
use crate::gs1::*;

// ---- PRNG determinista (mulberry32), semilla propia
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
fn hoy() -> NaiveDate {
    NaiveDate::from_ymd_opt(2026, 10, 28).unwrap()
}
fn op() -> OpcionesGS1 {
    OpcionesGS1 {
        hoy: Some(hoy()),
        ..Default::default()
    }
}
fn pad(n: i64, l: usize) -> String {
    format!("{n:0l$}")
}
fn gtin_de(cn: &str) -> String {
    let sin = format!("0847000{cn}");
    let d = digito_control_gs1(&sin);
    format!("{sin}{d}")
}
const ALF_LOTE: &[u8] = b"ABCDEFGHJKLMNPQRSTUVWXYZ0123456789";
fn letra(r: &mut impl FnMut() -> f64) -> char {
    ALF_LOTE[(r() * ALF_LOTE.len() as f64).floor() as usize] as char
}
/// Tope de tiempo de las pruebas de rendimiento: ×10 sólo en depuración (sigue detectando un coste cuadrático).
fn tope_ms(ms: u128) -> u128 {
    if cfg!(debug_assertions) {
        ms * 10
    } else {
        ms
    }
}

// ===================== GS1 =====================

#[test]
fn fecha_gs1_todos_los_meses_2020_2060_dia_00_ultimo_dia_bisiestos() {
    for y in 2020..=2060i64 {
        for m in 1..=12u32 {
            let primero_sig = if m == 12 {
                NaiveDate::from_ymd_opt(y as i32 + 1, 1, 1)
            } else {
                NaiveDate::from_ymd_opt(y as i32, m + 1, 1)
            }
            .unwrap();
            let ultimo = i64::from((primero_sig - Duration::days(1)).day());
            let aa = pad(y % 100, 2);
            let mm = pad(i64::from(m), 2);
            let esperado = format!("{y}-{mm}-{}", pad(ultimo, 2));
            assert_eq!(
                fecha_gs1(&format!("{aa}{mm}00"), Some(hoy())).as_deref(),
                Some(esperado.as_str()),
                "{y}-{m}"
            );
            assert_eq!(
                fecha_gs1(&format!("{aa}{mm}{}", pad(ultimo, 2)), Some(hoy())).as_deref(),
                Some(esperado.as_str())
            );
            assert_eq!(
                fecha_gs1(&format!("{aa}{mm}{}", pad(ultimo + 1, 2)), Some(hoy())),
                None,
                "día {} de {y}-{m}",
                ultimo + 1
            );
        }
    }
    assert_eq!(
        fecha_gs1("280229", Some(hoy())).as_deref(),
        Some("2028-02-29")
    );
    for f in ["270229", "260230", "260431", "260001", "261301"] {
        assert_eq!(fecha_gs1(f, Some(hoy())), None, "{f}");
    }
}

#[test]
fn fecha_gs1_ventana_de_siglo_mas_50_menos_49_y_formato() {
    let f = |s: &str| fecha_gs1(s, Some(hoy()));
    assert_eq!(f("760101").as_deref(), Some("2076-01-01")); // +50
    assert_eq!(f("770101").as_deref(), Some("1977-01-01")); // +51 → siglo anterior
    assert_eq!(
        fecha_gs1("770101", NaiveDate::from_ymd_opt(2027, 1, 1)).as_deref(),
        Some("2077-01-01")
    );
    assert_eq!(f("000101").as_deref(), Some("2000-01-01"));
    assert_eq!(f("000229").as_deref(), Some("2000-02-29")); // 2000 bisiesto
    assert_eq!(f("990101").as_deref(), Some("1999-01-01"));
    for mala in [
        "",
        "12345",
        "1234567",
        "abcdef",
        "26-01-01",
        "26010 ",
        " 260101",
        "２６０１０１",
        "26010１",
        "260101\n",
    ] {
        assert_eq!(f(mala), None, "{mala:?}");
    }
}

#[test]
fn gs1_campos_en_todos_los_ordenes_lotes_1_20_con_gs_y_gs_terminal_opcional_500_casos() {
    let mut r = rng(20261028);
    let mut n = 0;
    for _ in 0..500 {
        let cn = pad((r() * 1e6).floor() as i64, 6);
        let gtin = gtin_de(&cn);
        let len = 1 + (r() * 20.0).floor() as usize;
        let lote: String = (0..len).map(|_| letra(&mut r)).collect();
        let serie_len = 1 + (r() * 20.0).floor() as usize;
        let serie: String = (0..serie_len).map(|_| letra(&mut r)).collect();
        let y = 2026 + (r() * 10.0).floor() as i64;
        let m = 1 + (r() * 12.0).floor() as i64;
        let exp = format!("{}{}00", pad(y % 100, 2), pad(m, 2));
        // orden aleatorio de los 4 campos, con GS tras cada variable
        let mut campos: Vec<(&str, String, bool)> = vec![
            ("01", gtin.clone(), false),
            ("17", exp.clone(), false),
            ("10", lote.clone(), true),
            ("21", serie.clone(), true),
        ];
        for k in (1..campos.len()).rev() {
            let j = (r() * (k + 1) as f64).floor() as usize;
            campos.swap(k, j);
        }
        let mut s = String::new();
        let total = campos.len();
        for (idx, (ai, v, vari)) in campos.iter().enumerate() {
            s.push_str(ai);
            s.push_str(v);
            if *vari && (idx < total - 1 || r() < 0.5) {
                s.push_str(GS);
            }
        }
        let prefijos = [String::new(), "]d2".into(), GS.into(), format!("]d2{GS}")];
        let p = prefijos[(r() * 4.0).floor() as usize].clone();
        let fin = if r() < 0.3 { "\r\n" } else { "" };
        let entrada = format!("{p}{s}{fin}");
        let out = parsear_gs1(&entrada, &op());
        assert!(out.errores.is_empty(), "{entrada:?} {:?}", out.errores);
        assert!(!out.ambiguo, "{entrada:?}");
        assert_eq!(out.lote.as_deref(), Some(lote.as_str()), "{entrada:?}");
        assert_eq!(out.serie.as_deref(), Some(serie.as_str()), "{entrada:?}");
        assert_eq!(out.cn.as_deref(), Some(cn.as_str()));
        assert_eq!(out.caducidad, fecha_gs1(&exp, Some(hoy())));
        n += 1;
    }
    assert_eq!(n, 500);
}

#[test]
fn gs1_lote_con_digitos_que_parecen_otro_ai_con_gs_no_se_malinterpreta() {
    let gtin = gtin_de("712729");
    let casos = [
        "A17240131",
        "17240131",
        "1017",
        "21ABC",
        "011234567890123",
        "10",
        "1124010",
        "2121212121212121",
        "X11240101Y",
        "712123456",
    ];
    for lote in casos {
        for orden in 0..3 {
            let partes = [
                format!("01{gtin}"),
                "17280200".to_string(),
                format!("10{lote}{GS}"),
                format!("21SER{GS}"),
            ];
            let s = match orden {
                0 => partes.concat(),
                1 => format!("{}{}{}{}", partes[2], partes[3], partes[0], partes[1]),
                _ => format!("{}{}{}{}", partes[3], partes[0], partes[2], partes[1]),
            };
            let out = parsear_gs1(&s, &op());
            assert!(!out.ambiguo, "{lote}/{orden}");
            assert_eq!(out.lote.as_deref(), Some(lote), "{lote}/{orden}");
            assert_eq!(out.serie.as_deref(), Some("SER"));
            assert_eq!(out.caducidad.as_deref(), Some("2028-02-29"));
        }
    }
}

#[test]
fn gs1_lote_de_20_caracteres_con_un_17_dentro_sin_gs_nunca_se_resuelve_en_silencio_mal() {
    let gtin = gtin_de("712729");
    // lote de 20 con "17" (y fecha válida) dentro, al final de la cadena, SIN serie y sin GS
    let lote = "ABCDEFGHIJKL17270131";
    assert_eq!(lote.len(), 20);
    let s = format!("01{gtin}17280200") + &format!("10{lote}");
    let out = parsear_gs1(&s, &op());
    assert_eq!(out.lote.as_deref(), Some(lote)); // no hay otro 17 permitido (ya hay uno): único
    assert!(!out.ambiguo);
    // Sin el 17 externo: el 17 interno podría ser la caducidad → NO puede salir unívoca con lote cortado
    let o2 = parsear_gs1(&format!("01{gtin}10{lote}"), &op());
    assert!(o2.ambiguo);
    assert!(o2
        .candidatas
        .iter()
        .any(|c| c.get("10").map(String::as_str) == Some(lote)));
    assert!(o2
        .candidatas
        .iter()
        .any(|c| c.get("17").map(String::as_str) == Some("270131")));
}

#[test]
fn gs1_sin_gs_entre_lote_y_serie_ambiguo_y_la_verdad_esta_entre_las_candidatas() {
    let mut r = rng(77);
    let gtin = gtin_de("654321");
    let mut ambiguos = 0;
    for _ in 0..300 {
        let l = 1 + (r() * 12.0).floor() as usize;
        let sl = 1 + (r() * 12.0).floor() as usize;
        let lote: String = (0..l).map(|_| letra(&mut r)).collect();
        let serie: String = (0..sl).map(|_| letra(&mut r)).collect();
        let s = format!("01{gtin}17300600") + &format!("10{lote}") + &format!("21{serie}");
        let out = parsear_gs1(&s, &op());
        assert!(out.errores.is_empty());
        let verdad = if out.candidatas.is_empty() {
            vec![[
                ("10".to_string(), out.lote.clone().unwrap()),
                ("21".to_string(), out.serie.clone().unwrap()),
            ]
            .into_iter()
            .collect()]
        } else {
            out.candidatas.clone()
        };
        assert!(
            verdad
                .iter()
                .any(|c| c.get("10") == Some(&lote) && c.get("21") == Some(&serie)),
            "{lote}|{serie} no está entre candidatas"
        );
        if !out.ambiguo {
            assert_eq!(out.lote.as_deref(), Some(lote.as_str()));
            assert_eq!(out.serie.as_deref(), Some(serie.as_str()));
        } else {
            ambiguos += 1;
        }
        // Seguridad: la caducidad y el CN jamás dependen de la partición lote/serie
        for c in &out.candidatas {
            assert_eq!(c.get("17").map(String::as_str), Some("300600"));
        }
        assert_eq!(out.caducidad.as_deref(), Some("2030-06-30"));
    }
    assert!(ambiguos > 0);
}

#[test]
fn gs1_separador_alternativo_configurado_equivale_a_gs() {
    let gtin = gtin_de("123456");
    let mut a = parsear_gs1(
        &format!("01{gtin}17270300~10L0T~21S1"),
        &OpcionesGS1 {
            hoy: Some(hoy()),
            separadores: Some(vec!["~".into()]),
        },
    );
    let mut b = parsear_gs1(&format!("01{gtin}17270300{GS}10L0T{GS}21S1"), &op());
    assert!(!a.ambiguo);
    a.candidatas.clear();
    b.candidatas.clear();
    assert_eq!(a, b);
    assert_eq!(a.lote.as_deref(), Some("L0T"));
}

#[test]
fn gs1_gtin_con_digito_de_control_incorrecto_no_espanol_sin_17_sin_10() {
    let gtin = gtin_de("123456");
    let ultimo = gtin[13..].parse::<u32>().unwrap();
    let malo = format!("{}{}", &gtin[..13], (ultimo + 1) % 10);
    let o1 = parsear_gs1(&format!("01{malo}17270300{GS}10A"), &op());
    assert!(!o1.errores.is_empty());
    assert_eq!(o1.gtin, None);
    let sin_d = "0500000000001"; // 13 → completar a 14 con control
    let g14 = format!("{sin_d}{}", digito_control_gs1(sin_d));
    assert!(gtin_valido(&g14));
    let o2 = parsear_gs1(&format!("01{g14}17270300{GS}10A"), &op());
    assert_eq!(o2.cn, None);
    assert!(!o2.avisos.is_empty());
    let o3 = parsear_gs1(&format!("01{gtin}10A"), &op());
    assert!(o3
        .errores
        .iter()
        .any(|e| e.to_lowercase().contains("caducidad")));
    assert_eq!(o3.caducidad, None);
    let o4 = parsear_gs1(&format!("01{gtin}17270300"), &op());
    assert!(o4.errores.iter().any(|e| e.to_lowercase().contains("lote")));
}

#[test]
fn gs1_caducidad_con_fecha_imposible_nunca_produce_lectura_valida() {
    let gtin = gtin_de("123456");
    for f in ["270230", "270431", "271301", "270001", "270132"] {
        let o = parsear_gs1(&format!("01{gtin}17{f}{GS}10A"), &op());
        assert!(!o.errores.is_empty(), "{f}");
        assert_eq!(o.caducidad, None);
    }
    assert_eq!(
        parsear_gs1(&format!("01{gtin}17270200{GS}10A"), &op())
            .caducidad
            .as_deref(),
        Some("2027-02-28")
    );
    assert_eq!(
        parsear_gs1(&format!("01{gtin}17280200{GS}10A"), &op())
            .caducidad
            .as_deref(),
        Some("2028-02-29")
    );
}

#[test]
fn gs1_entradas_hostiles_no_lanzan_ni_cuelgan() {
    let g = gtin_de("123456");
    let hostiles = vec![
        String::new(),
        " ".into(),
        GS.into(),
        GS.repeat(3),
        "]d2".into(),
        format!("]d2{GS}"),
        "\u{0}".repeat(100),
        format!("\u{202e}01{g}"),
        "😀".repeat(1000),
        "ñ".repeat(5000),
        "0".repeat(1024 * 1024),
        "1".repeat(1024 * 1024),
        "10".repeat(500000),
        format!("21{}", "A".repeat(18)).repeat(20000),
        format!("01{g}") + &"10".repeat(500000),
        format!("01{g}17270300") + "10" + &"1".repeat(1024 * 1024),
        format!("01{g}17270300{GS}").repeat(10000),
        format!("01{g}17270300{GS}10{}", "A".repeat(21)),
        format!("01{g}17270300{GS}10{GS}21X"),
        format!("01{g}17270300") + "10" + "\n\r\t \u{0}\u{1d}",
    ];
    for h in &hostiles {
        let t0 = std::time::Instant::now();
        let o = parsear_gs1(h, &op());
        assert!(t0.elapsed().as_millis() < tope_ms(3000), "demasiado lento");
        // `typeof o.ambiguo === 'boolean'` y `Array.isArray(o.errores)`: los da el tipo.
        let _: (bool, &Vec<String>) = (o.ambiguo, &o.errores);
    }
}

#[test]
fn gs1_undefined_null_no_string_en_la_entrada_no_lanzan_excepcion_y_bloquean() {
    // `parsearGS1(undefined | null | 123 | {} | [])`: en Rust la entrada es `&str`; lo más parecido que puede llegar
    // es el texto vacío, que bloquea sin lote ni GTIN. Y por el contrato (JSON) esos valores no deserializan.
    let o = parsear_gs1("", &op());
    assert!(!o.errores.is_empty());
    assert_eq!(o.lote, None);
    assert_eq!(o.gtin, None);
    for v in [json!(null), json!(123), json!({}), json!([])] {
        assert!(serde_json::from_value::<String>(v).is_err());
    }
}

#[test]
fn normalizar_cn_formas_validas_e_invalidas() {
    let ok = [
        "712729.3",
        "712729-3",
        "7127293",
        "C.N. 712729.3",
        "cn 712729",
        "8470007127293",
        "08470007127293",
        "8470007127299", // dígito de control NO se valida
        "7127290",
    ];
    for e in ok {
        assert_eq!(normalizar_cn(e).as_deref(), Some("712729"), "{e}");
    }
    for e in [
        "8410007127293",  // EAN no español
        "18470007127293", // indicador ≠ 0
        "",
        "12345",
        "12345678",
        "abc",
    ] {
        assert_eq!(normalizar_cn(e), None, "{e}");
    }
    assert_eq!(normalizar_cn(&"9".repeat(1024 * 1024)), None);
    assert_eq!(cn_desde_gtin("8470007127293").as_deref(), Some("712729"));
    assert_eq!(cn_desde_gtin("x"), None);
}

#[test]
fn normalizar_cn_undefined_null_no_lanzan() {
    // `normalizarCN(undefined | null | 5)`: en Rust sólo llega texto; esos valores no deserializan como texto.
    for v in [json!(null), json!(5)] {
        assert!(serde_json::from_value::<String>(v).is_err());
    }
    assert_eq!(normalizar_cn(""), None);
}

// ===================== Clave de recuperación =====================

fn clave_aleatoria(r: &mut impl FnMut() -> f64) -> Vec<u8> {
    (0..32).map(|_| (r() * 256.0).floor() as u8).collect()
}

#[test]
fn clave_ida_y_vuelta_con_500_claves_aleatorias_y_formato() {
    let re = regex::Regex::new(r"^([A-Z2-7]{4}-){13}[A-Z2-7]{2}$").unwrap();
    let mut r = rng(424242);
    for _ in 0..500 {
        let k = clave_aleatoria(&mut r);
        let t = texto_recuperacion(&k).unwrap();
        assert!(re.is_match(&t), "{t}");
        assert_eq!(clave_desde_texto(&t).unwrap(), k);
        assert_eq!(clave_desde_texto(&t.to_lowercase()).unwrap(), k);
        assert_eq!(clave_desde_texto(&t.replace('-', " ")).unwrap(), k);
        assert_eq!(clave_desde_texto(&t.replace('-', "")).unwrap(), k);
        assert_eq!(clave_desde_texto(&format!("  {t}\n")).unwrap(), k);
    }
}

#[test]
fn clave_claves_extremas_todo_0_todo_ff_y_longitud_incorrecta() {
    for b in [0u8, 255, 1, 128] {
        let k = vec![b; 32];
        assert_eq!(
            clave_desde_texto(&texto_recuperacion(&k).unwrap()).unwrap(),
            k
        );
    }
    for n in [0usize, 1, 16, 31, 33, 64] {
        assert!(texto_recuperacion(&vec![0u8; n]).is_err(), "{n}");
    }
}

#[test]
fn clave_toda_errata_de_un_caracter_y_toda_permutacion_de_dos_se_detectan() {
    let mut r = rng(99);
    let alfa = "ABCDEFGHIJKLMNOPQRSTUVWXYZ234567";
    for _ in 0..20 {
        let k = clave_aleatoria(&mut r);
        let plano: Vec<char> = texto_recuperacion(&k)
            .unwrap()
            .replace('-', "")
            .chars()
            .collect();
        // sustituciones: las 54 posiciones × los 31 caracteres distintos
        for p in 0..plano.len() {
            for c in alfa.chars() {
                if c == plano[p] {
                    continue;
                }
                let mut t = plano.clone();
                t[p] = c;
                let t: String = t.into_iter().collect();
                assert!(clave_desde_texto(&t).is_err(), "sust pos {p} → {c}");
            }
        }
        // intercambio de dos caracteres distintos cualesquiera
        for p in 0..52 {
            for q in p + 1..52 {
                // entre caracteres de datos (datos↔control colisiona 1/1024, inevitable)
                if plano[p] == plano[q] {
                    continue;
                }
                let mut a = plano.clone();
                a.swap(p, q);
                let t: String = a.into_iter().collect();
                assert!(clave_desde_texto(&t).is_err(), "swap {p},{q}");
            }
        }
    }
}

#[test]
fn clave_entradas_hostiles() {
    let buena = texto_recuperacion(&[7u8; 32]).unwrap();
    let sin_ultimo: String = {
        let mut c: Vec<char> = buena.chars().collect();
        c.pop();
        c.into_iter().collect()
    };
    let hostiles = vec![
        String::new(),
        "-".into(),
        "0".repeat(54),
        "1".repeat(54),
        "A".repeat(54),
        format!("{buena}A"),
        sin_ultimo,
        buena.replacen('-', "*", 1),
        "\u{0}".repeat(54),
        "😀".repeat(27),
        "A".repeat(1024 * 1024),
        format!("{buena}\u{0}"),
    ];
    for h in &hostiles {
        assert!(
            clave_desde_texto(h).is_err(),
            "{:?}",
            h.chars().take(30).collect::<String>()
        );
    }
    // `claveDesdeTexto(undefined | null | 5)`: no deserializan como texto, no llegan.
    for v in [json!(null), json!(5)] {
        assert!(serde_json::from_value::<String>(v).is_err());
    }
    assert!(de_base32("AB1").is_err());
    assert!(de_base32("😀").is_err());
}

#[test]
fn clave_base32_coincide_con_rfc_4648_y_ida_y_vuelta_de_longitudes_variadas() {
    let enc = |s: &str| a_base32(s.as_bytes());
    assert_eq!(enc(""), "");
    assert_eq!(enc("f"), "MY");
    assert_eq!(enc("fo"), "MZXQ");
    assert_eq!(enc("foo"), "MZXW6");
    assert_eq!(enc("foob"), "MZXW6YQ");
    assert_eq!(enc("fooba"), "MZXW6YTB");
    assert_eq!(enc("foobar"), "MZXW6YTBOI");
    let mut r = rng(5);
    for len in 0..80usize {
        let k: Vec<u8> = (0..len).map(|_| (r() * 256.0).floor() as u8).collect();
        let d = de_base32(&a_base32(&k)).unwrap();
        assert_eq!(&d[..len], &k[..]);
    }
}

#[test]
fn clave_separadores_unicode_al_copiar_de_un_pdf_o_word() {
    let k: Vec<u8> = (0..32u32).map(|i| ((i * 37 + 5) & 255) as u8).collect();
    let t = texto_recuperacion(&k).unwrap();
    for sep in [
        "\u{2010}", "\u{2011}", "\u{2012}", "\u{2013}", "\u{2014}", "\u{2212}", "\u{a0}",
        "\u{2003}",
    ] {
        assert_eq!(
            clave_desde_texto(&t.replace('-', sep)).unwrap(),
            k,
            "separador U+{:x}",
            sep.chars().next().unwrap() as u32
        );
    }
    let con_invisibles = format!("\u{200b}{}\u{feff}", t.replacen('-', "\u{200b}-", 1));
    assert_eq!(clave_desde_texto(&con_invisibles).unwrap(), k);
}

/// `decodeURIComponent` de lo que hace falta aquí (%XX en UTF-8).
fn decodificar(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            let h = u8::from_str_radix(&s[i + 1..i + 3], 16).unwrap();
            out.push(h);
            i += 3;
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    String::from_utf8(out).unwrap()
}

#[test]
fn clave_uri_del_autenticador() {
    let k = [1u8; 32];
    let u = uri_autenticador(&k, "Farmacia García & Hijos: 1/2");
    assert!(u.starts_with("otpauth://totp/"));
    // new URL(u): protocolo, ruta y parámetros
    let (ruta, consulta) = u["otpauth://totp/".len()..].split_once('?').unwrap();
    assert_eq!(&u[..8], "otpauth:");
    assert_eq!(decodificar(ruta), "SPD Farmacia García & Hijos: 1/2");
    let param = |n: &str| {
        consulta
            .split('&')
            .find_map(|p| p.strip_prefix(&format!("{n}=")))
            .map(decodificar)
    };
    assert_eq!(param("secret"), Some(a_base32(&k)));
    assert_eq!(param("secret").unwrap().len(), 52);
    assert_eq!(param("digits").as_deref(), Some("6"));
    assert_eq!(param("period").as_deref(), Some("30"));
    assert!(!u.contains(' ') && !u.contains("&amp;"));
    assert!(!uri_autenticador(&k, "").contains("SPD%20")); // etiqueta sin espacio colgante
}

// ===================== Caducidad del SPD =====================

fn base() -> EntradaCaducidad {
    EntradaCaducidad {
        caducidades_lotes: vec!["2030-01-01".into()],
        fecha_preparacion: "2026-10-28".into(),
        dias_validez: 14.0,
        validez_extendida_permitida: false,
        justificacion: None,
    }
}
fn con_prep(f: &str) -> EntradaCaducidad {
    EntradaCaducidad {
        fecha_preparacion: f.into(),
        ..base()
    }
}
fn con_lotes(l: &[&str]) -> EntradaCaducidad {
    EntradaCaducidad {
        caducidades_lotes: l.iter().map(|s| s.to_string()).collect(),
        ..base()
    }
}
fn extendida(dias: f64, permitida: bool, just: Option<&str>) -> EntradaCaducidad {
    EntradaCaducidad {
        dias_validez: dias,
        validez_extendida_permitida: permitida,
        justificacion: just.map(Into::into),
        ..base()
    }
}

#[test]
fn caducidad_14_dias_cruces_de_mes_ano_y_bisiesto() {
    let c = |e: EntradaCaducidad| calcular_caducidad_spd(&e).caducidad_spd;
    assert_eq!(c(base()).as_deref(), Some("2026-11-10"));
    assert_eq!(c(con_prep("2026-12-25")).as_deref(), Some("2027-01-07"));
    assert_eq!(c(con_prep("2028-02-20")).as_deref(), Some("2028-03-04"));
    assert_eq!(c(con_prep("2027-02-20")).as_deref(), Some("2027-03-05"));
    let uno = EntradaCaducidad {
        dias_validez: 1.0,
        ..con_prep("2026-03-28")
    };
    assert_eq!(c(uno.clone()).as_deref(), Some("2026-03-28"));
    assert_eq!(
        calcular_caducidad_spd(&uno).limitada_por,
        Some(LimitadaPor::Validez)
    );
}

#[test]
fn caducidad_propiedad_con_1000_casos_aleatorios() {
    let mut r = rng(31337);
    let d0 = NaiveDate::from_ymd_opt(2026, 1, 1).unwrap();
    let iso = |d: NaiveDate| d.format("%Y-%m-%d").to_string();
    for _ in 0..1000 {
        let prep = d0 + Duration::days((r() * 1500.0).floor() as i64);
        let dias = 1 + (r() * 30.0).floor() as i64;
        let n = 1 + (r() * 4.0).floor() as usize;
        let lotes: Vec<String> = (0..n)
            .map(|_| iso(prep + Duration::days((r() * 90.0 - 5.0).floor() as i64)))
            .collect();
        let res = calcular_caducidad_spd(&EntradaCaducidad {
            caducidades_lotes: lotes.clone(),
            fecha_preparacion: iso(prep),
            dias_validez: dias as f64,
            validez_extendida_permitida: true,
            justificacion: Some("paciente institucionalizado".into()),
        });
        let por_validez = iso(prep + Duration::days(dias - 1));
        let mut ordenados = lotes.clone();
        ordenados.sort();
        let menor = ordenados[0].clone();
        if menor < iso(prep) {
            assert!(!res.ok);
            assert_eq!(res.caducidad_spd, None);
            continue;
        }
        assert!(res.ok);
        let esperado = if menor < por_validez {
            menor
        } else {
            por_validez.clone()
        };
        assert_eq!(res.caducidad_spd.as_deref(), Some(esperado.as_str()));
        let cad = res.caducidad_spd.clone().unwrap();
        assert!(cad <= por_validez);
        for l in &lotes {
            assert!(cad <= *l, "nunca más que un lote");
        }
        assert_eq!(res.fuera_de_estandar, dias > 14);
    }
}

#[test]
fn caducidad_lote_limita_lote_que_caduca_el_mismo_dia_lote_ya_caducado() {
    let a = calcular_caducidad_spd(&con_lotes(&["2030-01-01", "2026-11-03", "2027-01-01"]));
    assert_eq!(a.caducidad_spd.as_deref(), Some("2026-11-03"));
    assert_eq!(a.limitada_por, Some(LimitadaPor::Lote));
    let b = calcular_caducidad_spd(&con_lotes(&["2026-10-28"]));
    assert!(b.ok);
    assert_eq!(b.caducidad_spd.as_deref(), Some("2026-10-28"));
    let c = calcular_caducidad_spd(&con_lotes(&["2026-10-27", "2030-01-01"]));
    assert!(!c.ok);
    assert_eq!(c.caducidad_spd, None);
    let d = calcular_caducidad_spd(&con_lotes(&["2026-11-10"]));
    assert_eq!(d.limitada_por, Some(LimitadaPor::Validez)); // empate: gana validez (mismo día)
}

#[test]
fn caducidad_validez_mayor_de_14_exige_ajuste_justificacion_y_tope_30() {
    assert!(!calcular_caducidad_spd(&extendida(15.0, false, None)).ok);
    assert!(!calcular_caducidad_spd(&extendida(15.0, true, None)).ok);
    assert!(!calcular_caducidad_spd(&extendida(15.0, true, Some("         "))).ok);
    assert!(!calcular_caducidad_spd(&extendida(15.0, true, Some("corta"))).ok);
    assert!(!calcular_caducidad_spd(&extendida(15.0, true, Some("  nueve chr  "))).ok);
}

#[test]
fn caducidad_justificacion_de_exactamente_10_caracteres_tras_trim_vale_9_no() {
    let ok = calcular_caducidad_spd(&extendida(30.0, true, Some(" 0123456789 ")));
    assert!(ok.ok);
    assert!(ok.fuera_de_estandar);
    assert_eq!(ok.caducidad_spd.as_deref(), Some("2026-11-26"));
    assert!(!ok.avisos.is_empty());
    let ko = calcular_caducidad_spd(&extendida(30.0, true, Some(" 012345678 ")));
    assert!(!ko.ok);
    assert!(!calcular_caducidad_spd(&extendida(31.0, true, Some("0123456789"))).ok);
    assert!(!calcular_caducidad_spd(&base()).fuera_de_estandar);
}

#[test]
fn caducidad_validez_no_entera_no_numerica_negativa_nan_infinity() {
    for d in [0.0, -1.0, 1.5, f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        let r = calcular_caducidad_spd(&extendida(d, true, Some("justificación larga")));
        assert!(!r.ok, "{d}");
    }
    // '14', null y undefined del TS no se pueden construir con f64: no deserializan.
    for v in [json!("14"), json!(null)] {
        let mut e = serde_json::to_value(base()).unwrap();
        e["diasValidez"] = v;
        assert!(serde_json::from_value::<EntradaCaducidad>(e).is_err());
    }
    let mut e = serde_json::to_value(base()).unwrap();
    e.as_object_mut().unwrap().remove("diasValidez");
    assert!(serde_json::from_value::<EntradaCaducidad>(e).is_err());
}

#[test]
fn caducidad_fechas_imposibles_de_calendario_se_rechazan() {
    for f in [
        "2026-02-30",
        "2026-02-31",
        "2027-02-29",
        "2026-04-31",
        "2026-06-31",
        "2026-09-31",
        "2026-11-31",
    ] {
        assert!(!calcular_caducidad_spd(&con_prep(f)).ok, "preparación {f}");
        assert!(!calcular_caducidad_spd(&con_lotes(&[f])).ok, "lote {f}");
        assert!(
            !calcular_caducidad_spd(&con_lotes(&["2030-01-01", f])).ok,
            "lote 2º {f}"
        );
    }
    assert!(calcular_caducidad_spd(&con_prep("2028-02-29")).ok);
}

#[test]
fn caducidad_formatos_de_fecha_hostiles() {
    for f in [
        "",
        "2026-1-5",
        "2026/10/28",
        "28-10-2026",
        "2026-10-28T00:00:00Z",
        " 2026-10-28",
        "2026-10-28\n",
        "２０２６-10-28",
        "hoy",
        "0000-00-00",
        "2026-13-01",
        "2026-00-10",
        "2026-01-00",
    ] {
        assert!(!calcular_caducidad_spd(&con_prep(f)).ok, "{f:?}");
        assert!(!calcular_caducidad_spd(&con_lotes(&[f])).ok, "{f:?}");
    }
    assert!(!calcular_caducidad_spd(&con_lotes(&[])).ok);
}

#[test]
fn caducidad_undefined_null_en_lugares_inesperados_no_lanzan_y_bloquean() {
    // caducidadesLotes undefined/[null]/[undefined]/[20261111] y fechaPreparacion undefined/null/Date: no se pueden
    // construir en Rust; por el contrato (JSON) no deserializan, así que no llegan al cálculo.
    let b = serde_json::to_value(base()).unwrap();
    let variantes: Vec<(&str, Option<serde_json::Value>)> = vec![
        ("caducidadesLotes", None),
        ("caducidadesLotes", Some(json!([null]))),
        ("caducidadesLotes", Some(json!([20261111]))),
        ("fechaPreparacion", None),
        ("fechaPreparacion", Some(json!(null))),
        ("fechaPreparacion", Some(json!({}))),
    ];
    for (campo, v) in variantes {
        let mut e = b.clone();
        match v {
            Some(v) => e[campo] = v,
            None => {
                e.as_object_mut().unwrap().remove(campo);
            }
        }
        assert!(
            serde_json::from_value::<EntradaCaducidad>(e.clone()).is_err(),
            "{e}"
        );
    }
    let j = calcular_caducidad_spd(&extendida(20.0, true, None));
    assert!(!j.ok);
}

#[test]
fn periodo_cabe_solo_true_si_ambas_fechas_son_validas_y_fin_menor_o_igual_que_caducidad() {
    assert!(periodo_cabe("2026-11-10", "2026-11-10"));
    assert!(!periodo_cabe("2026-11-12", "2026-11-10"));
    assert!(!periodo_cabe("2027-01-01", "2026-12-31"));
    // Entradas inválidas NUNCA pueden decir que cabe
    for f in ["", " ", "x", "2026-1-1", "2026-02-30", "2026-13-01"] {
        assert!(!periodo_cabe(f, "2026-11-10"), "{f:?}");
        assert!(!periodo_cabe("2026-11-10", f), "{f:?}");
    }
    // undefined/null: en Rust sólo llega texto; lo más parecido (vacío) tampoco cabe (arriba).
}

#[test]
fn puede_validar_solo_titular_y_farmaceutico_nada_que_se_le_parezca() {
    assert!(puede_validar(Rol::Titular));
    assert!(puede_validar(Rol::Farmaceutico));
    assert!(!puede_validar(Rol::Tecnico));
    assert!(!puede_validar(Rol::Administrativo));
    // Lo que se le parece no es un rol: no deserializa, así que nunca llega a `puede_validar`.
    for v in [
        json!(""),
        json!("Titular"),
        json!("FARMACEUTICO"),
        json!("farmacéutico"),
        json!(" titular"),
        json!("admin"),
        json!(null),
        json!(0),
    ] {
        assert!(serde_json::from_value::<Rol>(v.clone()).is_err(), "{v}");
    }
}

#[test]
fn fecha_gs1_fecha_de_referencia_invalida_no_produce_nan() {
    // `new Date(NaN)` no se puede construir con `NaiveDate`. Lo que sí puede llegar (sin referencia = hoy del reloj)
    // nunca produce una fecha a medias.
    let f = fecha_gs1("300600", None).unwrap();
    assert!(!f.contains("NaN"));
    assert!(regex::Regex::new(r"^\d{4}-06-30$").unwrap().is_match(&f));
}

#[test]
fn gs1_caracterizacion_lectura_ambigua_marca_ambiguo_y_trae_la_verdadera_entre_las_candidatas() {
    let g = gtin_de("123456");
    let o = parsear_gs1(&(format!("01{g}17300600") + "10AB" + "21CD"), &op());
    assert!(o.ambiguo);
    assert!(o
        .candidatas
        .iter()
        .any(|c| c.get("10").map(String::as_str) == Some("AB")
            && c.get("21").map(String::as_str) == Some("CD")));
    assert_eq!(o.caducidad.as_deref(), Some("2030-06-30"));
}
