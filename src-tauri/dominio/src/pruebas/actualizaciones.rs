//! Traducción de `tests/actualizaciones.test.ts` (mismas aserciones).

use std::collections::HashMap;

use serde_json::{json, Value};

use crate::actualizaciones::*;

fn h() -> String {
    "a".repeat(64)
}

fn url(tag: &str, n: &str) -> String {
    format!("https://github.com/PharmaJava/SPD/releases/download/{tag}/{n}")
}

fn rel_con(tag: &str, extra: Value) -> ReleasePublicada {
    let v = &tag[1..];
    let mut j = json!({
        "tag_name": tag, "name": format!("SPD {tag}"), "body": "Notas\r\n\u{0007}x", "published_at": "2026-10-01T10:00:00Z",
        "assets": [
            { "name": format!("SPD-{v}-x64-setup.exe"), "browser_download_url": url(tag, &format!("SPD-{v}-x64-setup.exe")), "size": 100 },
            { "name": format!("SPD-{v}-portable.exe"), "browser_download_url": url(tag, &format!("SPD-{v}-portable.exe")), "size": 100 },
            { "name": "SHA256SUMS.txt", "browser_download_url": url(tag, "SHA256SUMS.txt"), "size": 10 },
        ],
    });
    if let (Value::Object(o), Value::Object(e)) = (&mut j, extra) {
        for (k, val) in e {
            o.insert(k, val);
        }
    }
    interpretar_release(&j).unwrap().unwrap()
}

fn rel(tag: &str) -> ReleasePublicada {
    rel_con(tag, json!({}))
}

#[test]
fn semver_orden_prerelease_y_basura() {
    assert_eq!(comparar_versiones(Some("1.2.3"), Some("v1.2.4")), Some(-1));
    assert_eq!(comparar_versiones(Some("1.10.0"), Some("1.9.9")), Some(1));
    assert_eq!(
        comparar_versiones(Some("1.0.0"), Some("1.0.0-rc.1")),
        Some(1)
    );
    assert_eq!(
        comparar_versiones(Some("1.0.0-rc.2"), Some("1.0.0-rc.10")),
        Some(-1)
    );
    assert_eq!(
        comparar_versiones(Some("1.0.0+a"), Some("1.0.0+b")),
        Some(0)
    );
    // '1.2', 'latest', '', null, '1.2.3.4', 'x1.2.3', '1.2.3-', 7 (null y 7 no son texto → None)
    for x in [
        Some("1.2"),
        Some("latest"),
        Some(""),
        None,
        Some("1.2.3.4"),
        Some("x1.2.3"),
        Some("1.2.3-"),
        None,
    ] {
        assert_eq!(parsear_version(x), None, "{x:?}");
        assert_eq!(comparar_versiones(x, Some("1.0.0")), None);
    }
}

#[test]
fn urls_solo_github_pharmajava_spd_releases_download_redirecciones_solo_a_github() {
    assert!(es_url_descarga_permitida(Some(&url("v1.0.0", "a.exe"))));
    for u in [
        Some("http://github.com/PharmaJava/SPD/releases/download/v1/a.exe"),
        Some("https://github.com/otro/SPD/releases/download/v1/a.exe"),
        Some("https://github.com.evil.com/PharmaJava/SPD/releases/download/v1/a.exe"),
        Some("https://evil.com/PharmaJava/SPD/releases/download/v1/a.exe"),
        Some("https://github.com/PharmaJava/SPD/releases/download/v1/../x"),
        Some("https://x@github.com/PharmaJava/SPD/releases/download/v1/a.exe"),
        Some("https://github.com:8443/PharmaJava/SPD/releases/download/v1/a.exe"),
        Some("https://github.com/PharmaJava/SPD/archive/v1.zip"),
        None, // 5
        None, // null
    ] {
        assert!(!es_url_descarga_permitida(u), "{u:?}");
    }
    assert!(es_url_redireccion_permitida(Some(
        "https://objects.githubusercontent.com/x"
    )));
    for u in [
        "http://objects.githubusercontent.com/x",
        "https://evilgithubusercontent.com/x",
        "https://evil.com/x",
    ] {
        assert!(!es_url_redireccion_permitida(Some(u)), "{u}");
    }
}

#[test]
fn redireccion_con_firma_larga_de_github_se_acepta_y_el_tope_y_el_host_siguen_mandando() {
    // Forma real: release-assets.githubusercontent.com con la firma en la consulta (908-914 caracteres).
    let con = |host: &str, n: usize| {
        let base = format!("https://{host}/github-production-release-asset/1?sp=r&jwt=");
        format!("{base}{}", "a".repeat(n - base.len()))
    };
    let bueno = "release-assets.githubusercontent.com";
    assert!(es_url_redireccion_permitida(Some(&con(bueno, 914))));
    assert!(es_url_redireccion_permitida(Some(&con(bueno, 4096))));
    assert!(!es_url_redireccion_permitida(Some(&con(bueno, 4097))));
    assert!(!es_url_redireccion_permitida(Some(&con("evil.com", 914))));
    // La dirección inicial de descarga conserva su tope.
    let larga = url("v1.0.0", &format!("{}.exe", "a".repeat(600)));
    assert!(!es_url_descarga_permitida(Some(&larga)));
}

#[test]
fn release_borrador_fuera_assets_de_otra_release_o_url_ajena_descartados_notas_saneadas() {
    assert_eq!(
        interpretar_release(&json!({ "tag_name": "v1.0.0", "draft": true })),
        Ok(None)
    );
    assert_eq!(
        interpretar_release(&json!({ "tag_name": "nightly" })),
        Ok(None)
    );
    let r = interpretar_release(
        &json!({ "tag_name": "v1.0.0", "body": "a\u{0000}b", "assets": [
        { "name": "a.exe", "browser_download_url": url("v0.9.0", "a.exe") }, // de otra etiqueta
        { "name": "b.exe", "browser_download_url": "https://evil.com/b.exe" },
        { "name": "c.exe", "browser_download_url": url("v1.0.0", "c.exe") },
    ] }),
    )
    .unwrap()
    .unwrap();
    let nombres: Vec<&str> = r.assets.iter().map(|a| a.nombre.as_str()).collect();
    assert_eq!(nombres, ["c.exe"]);
    assert_eq!(r.notas, "ab");
    assert_eq!(
        r.url_pagina,
        "https://github.com/PharmaJava/SPD/releases/tag/v1.0.0"
    );
}

#[test]
fn instalador_el_nsis_de_esa_version_nunca_el_portable_sumas() {
    let r = rel("v1.2.0");
    assert_eq!(
        elegir_instalador(&r).unwrap().nombre,
        "SPD-1.2.0-x64-setup.exe"
    );
    assert_eq!(elegir_sumas(&r).unwrap().nombre, "SHA256SUMS.txt");
    let sin = rel_con(
        "v1.2.0",
        json!({ "assets": [{ "name": "SPD-1.2.0-portable.exe", "browser_download_url": url("v1.2.0", "SPD-1.2.0-portable.exe") }] }),
    );
    assert_eq!(elegir_instalador(&sin), None);
}

#[test]
fn sumas_formatos_bom_crlf_ambiguas_y_hashes_invalidos() {
    let hh = h();
    let texto = format!(
        "\u{FEFF}{hh}  SPD-1.0.0-x64-setup.exe\r\n{} *SPD-1.0.0-portable.exe\r\nbasura\r\n{}  corto.exe\r\n{hh}  dup.exe\r\n{}  dup.exe\r\n",
        "B".repeat(64),
        "c".repeat(63),
        "d".repeat(64)
    );
    let m = parsear_sumas(&texto);
    assert_eq!(m.get("SPD-1.0.0-x64-setup.exe"), Some(hh.as_str()));
    assert_eq!(
        m.get("SPD-1.0.0-portable.exe"),
        Some("b".repeat(64).as_str())
    );
    assert!(!m.has("corto.exe"));
    assert!(!m.has("dup.exe"));
    assert!(coincide_suma(Some(&hh), &"A".repeat(64)));
    assert!(!coincide_suma(None, &hh));
    assert!(!coincide_suma(Some("zz"), "zz"));
}

#[test]
fn decidir_sin_downgrade_sin_prerelease_ignorada_solo_en_automatico_sin_instalador_no_se_ofrece() {
    let d =
        |actual: &str, release: Option<ReleasePublicada>, ignorada: Option<&str>, manual: bool| {
            decidir_actualizacion(&OpcionesDecision {
                actual: actual.to_string(),
                release,
                version_ignorada: ignorada.map(str::to_string),
                manual,
            })
            .estado
        };
    use EstadoBusqueda::*;
    assert_eq!(d("1.0.0", Some(rel("v1.1.0")), None, false), Disponible);
    assert_eq!(d("1.1.0", Some(rel("v1.1.0")), None, false), AlDia);
    assert_eq!(d("1.2.0", Some(rel("v1.1.0")), None, false), AlDia);
    assert_eq!(d("1.0.0", None, None, false), AlDia);
    assert_eq!(
        d(
            "1.0.0",
            Some(rel_con("v1.1.0", json!({ "prerelease": true }))),
            None,
            false
        ),
        AlDia
    );
    assert_eq!(
        d("1.0.0", Some(rel("v1.1.0")), Some("1.1.0"), false),
        Ignorada
    );
    assert_eq!(
        d("1.0.0", Some(rel("v1.1.0")), Some("1.1.0"), true),
        Disponible
    );
    assert_eq!(
        d("1.0.0", Some(rel("v1.2.0")), Some("1.1.0"), false),
        Disponible
    );
    assert_eq!(
        d(
            "1.0.0",
            Some(rel_con("v1.1.0", json!({ "assets": [] }))),
            None,
            false
        ),
        SinInstalador
    );
}

/// Añadida (2.0): una release que sólo trae el instalador con el nombre de la 1.x (`SPD-<v>-win-x64.exe`) NO tiene
/// instalador para la 2.x: `sin_instalador`, no se instala. Y al revés: el de la 2.x se reconoce sin mayúsculas.
#[test]
fn el_instalador_con_el_nombre_de_la_1x_no_se_instala() {
    let solo_1x = rel_con(
        "v2.1.0",
        json!({ "assets": [
            { "name": "SPD-2.1.0-win-x64.exe", "browser_download_url": url("v2.1.0", "SPD-2.1.0-win-x64.exe") },
            { "name": "SHA256SUMS.txt", "browser_download_url": url("v2.1.0", "SHA256SUMS.txt") },
        ] }),
    );
    assert_eq!(elegir_instalador(&solo_1x), None);
    let d = decidir_actualizacion(&OpcionesDecision {
        actual: "2.0.0".into(),
        release: Some(solo_1x),
        version_ignorada: None,
        manual: true,
    });
    assert_eq!(d.estado, EstadoBusqueda::SinInstalador);
    assert!(d.instalador.is_none());
    let mayusculas = rel_con(
        "v2.1.0",
        json!({ "assets": [
            { "name": "spd-2.1.0-X64-SETUP.EXE", "browser_download_url": url("v2.1.0", "spd-2.1.0-X64-SETUP.EXE") },
            { "name": "SHA256SUMS.txt", "browser_download_url": url("v2.1.0", "SHA256SUMS.txt") },
        ] }),
    );
    assert_eq!(
        elegir_instalador(&mayusculas).unwrap().nombre,
        "spd-2.1.0-X64-SETUP.EXE"
    );
}

#[test]
fn preferencias_y_lista_de_versiones() {
    assert_eq!(
        normalizar_preferencias(&Value::Null),
        PreferenciasActualizacion {
            comprobar_al_arrancar: true,
            version_ignorada: None,
            ultima_comprobacion: None
        }
    );
    assert_eq!(
        normalizar_preferencias(
            &json!({ "comprobarAlArrancar": false, "versionIgnorada": "v2.0.0" })
        )
        .version_ignorada,
        Some("2.0.0".to_string())
    );
    assert_eq!(
        normalizar_preferencias(&json!({ "versionIgnorada": "evil" })).version_ignorada,
        None
    );
    let mut sumas = MapaSumas::default();
    sumas.set("SPD-1.0.0-x64-setup.exe", &h());
    let por_etiqueta: HashMap<String, MapaSumas> = HashMap::from([("v1.0.0".to_string(), sumas)]);
    let l = listar_versiones_publicadas(
        &[
            rel("v1.0.0"),
            rel("v1.2.0"),
            rel("v1.1.0"),
            rel_con("v1.3.0-rc.1", json!({ "prerelease": true })),
        ],
        "1.1.0",
        &por_etiqueta,
    );
    let versiones: Vec<&str> = l.iter().map(|v| v.version.as_str()).collect();
    assert_eq!(versiones, ["1.2.0", "1.1.0", "1.0.0"]);
    let marcas: Vec<[bool; 2]> = l.iter().map(|v| [v.es_actual, v.es_anterior]).collect();
    assert_eq!(marcas, [[false, false], [true, false], [false, true]]);
    assert_eq!(l[2].instalador.as_ref().unwrap().sha256, Some(h()));
    assert_eq!(l[0].instalador.as_ref().unwrap().sha256, None);
}
