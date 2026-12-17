//! Traducción de `tests/copias.test.ts` (formato de copia nuevo: los bytes van ya compuestos).

use std::fs;

use chrono::{DateTime, Duration, Utc};

use crate::copias::*;

fn f(s: &str) -> DateTime<Utc> {
    s.parse().unwrap()
}

/// Un fichero con la cabecera de copia de SPD.
fn cab() -> Vec<u8> {
    componer_copia(&ContenidoCopia {
        llave: None,
        llave_nueva: None,
        bd: vec![1, 2, 3],
    })
}

fn serie(dias: i64, hasta: &str) -> Vec<CopiaInfo> {
    let fin = f(&format!("{hasta}T00:00:00Z"));
    (0..dias)
        .map(|i| {
            let fecha = fin - Duration::days(i);
            CopiaInfo {
                nombre: nombre_copia(fecha),
                fecha,
                meta: None,
            }
        })
        .collect()
}

#[test]
fn nombre_con_fecha_y_vuelta_a_fecha() {
    let x = f("2026-11-02T09:05:07Z");
    assert_eq!(nombre_copia(x), "spd-20261102-090507.datos");
    assert_eq!(fecha_de_nombre("spd-20261102-090507.datos"), Some(x));
}

#[test]
fn nombres_que_no_son_copias_o_con_fecha_imposible_se_ignoran() {
    for n in [
        "spd.datos",
        "spd-20261302-090507.datos",
        "spd-20260231-090507.datos",
        "spd-20261102-250507.datos",
        "spd-20261102-090507.datos.tmp",
        "otra.datos",
        "x-spd-20261102-090507.datos",
    ] {
        assert_eq!(fecha_de_nombre(n), None, "{n}");
    }
}

#[test]
fn listar_copias_ordena_y_deja_en_paz_lo_demas() {
    let c = tempfile::tempdir().unwrap();
    fs::write(c.path().join("spd-20261103-100000.datos"), "b").unwrap();
    fs::write(c.path().join("spd-20261101-100000.datos"), "a").unwrap();
    fs::write(c.path().join("notas.txt"), "x").unwrap();
    let n: Vec<String> = listar_copias(c.path(), None)
        .into_iter()
        .map(|x| x.nombre)
        .collect();
    assert_eq!(
        n,
        ["spd-20261101-100000.datos", "spd-20261103-100000.datos"]
    );
    assert!(listar_copias(&c.path().join("no-existe"), None).is_empty());
}

#[test]
fn rotacion_60_dias_conserva_10() {
    let mut fechas: Vec<String> = seleccionar_conservar(&serie(60, "2026-11-02"))
        .iter()
        .map(|n| fecha_de_nombre(n).unwrap().format("%Y-%m-%d").to_string())
        .collect();
    fechas.sort();
    assert_eq!(
        fechas,
        [
            "2026-09-30",
            "2026-10-18",
            "2026-10-25",
            "2026-10-27",
            "2026-10-28",
            "2026-10-29",
            "2026-10-30",
            "2026-10-31",
            "2026-11-01",
            "2026-11-02"
        ]
    );
}

#[test]
fn rotacion_de_varias_el_mismo_dia_queda_la_mas_reciente() {
    let copias: Vec<CopiaInfo> = [
        "2026-11-02T08:00:00Z",
        "2026-11-02T20:00:00Z",
        "2026-11-02T12:00:00Z",
    ]
    .iter()
    .map(|s| CopiaInfo {
        nombre: nombre_copia(f(s)),
        fecha: f(s),
        meta: None,
    })
    .collect();
    let c: Vec<String> = seleccionar_conservar(&copias).into_iter().collect();
    assert_eq!(c, [nombre_copia(f("2026-11-02T20:00:00Z"))]);
}

#[test]
fn rotacion_nunca_mas_de_23_y_siempre_la_mas_reciente() {
    let copias = serie(800, "2026-11-02");
    let c = seleccionar_conservar(&copias);
    assert!(c.len() <= 23);
    assert!(c.contains(&copias[0].nombre));
    assert!(seleccionar_conservar(&[]).is_empty());
}

#[test]
fn rotar_borra_solo_lo_que_sobra_y_solo_copias() {
    let c = tempfile::tempdir().unwrap();
    for k in serie(30, "2026-11-02") {
        fs::write(c.path().join(&k.nombre), cab()).unwrap();
    }
    fs::write(c.path().join("importante.txt"), "no tocar").unwrap();
    let borradas = rotar_copias(c.path(), &[], f("2026-11-02T12:00:00Z"));
    assert!(!borradas.is_empty());
    assert!(c.path().join("importante.txt").exists());
    let quedan = listar_copias(c.path(), None);
    assert_eq!(quedan.len(), 30 - borradas.len());
    assert!(borradas
        .iter()
        .all(|b| !quedan.iter().any(|q| &q.nombre == b)));
}

#[test]
fn una_copia_plantada_con_fecha_futura_o_sin_cabecera_ni_cuenta_ni_se_borra() {
    let c = tempfile::tempdir().unwrap();
    fs::write(c.path().join("spd-20991231-000000.datos"), cab()).unwrap();
    fs::write(c.path().join("spd-20261101-000000.datos"), "basura").unwrap();
    let e = estado_de_copias(
        Some(&c.path().display().to_string()),
        f("2026-11-02T00:00:00Z"),
    );
    assert_eq!((e.total, e.atrasada), (0, true));
    rotar_copias(c.path(), &[], f("2026-11-02T00:00:00Z"));
    assert_eq!(fs::read_dir(c.path()).unwrap().count(), 2);
}

#[test]
fn crear_copia_escribe_byte_a_byte_sin_temporales() {
    let c = tempfile::tempdir().unwrap();
    let carpeta = c.path().join("copias").join("sub");
    let bytes = cab();
    let ruta = crear_copia_fichero(&bytes, &carpeta, f("2026-11-02T09:00:00Z"), None, &[]).unwrap();
    assert_eq!(ruta, carpeta.join("spd-20261102-090000.datos"));
    assert_eq!(fs::read(&ruta).unwrap(), bytes);
    let n: Vec<_> = fs::read_dir(&carpeta)
        .unwrap()
        .map(|x| x.unwrap().file_name())
        .collect();
    assert_eq!(n.len(), 1);
    assert_eq!(leer_copia(&bytes).unwrap().bd, vec![1, 2, 3]);
}

#[test]
fn crear_copia_rota_y_no_borra_la_recien_hecha() {
    let c = tempfile::tempdir().unwrap();
    for k in serie(40, "2026-10-20") {
        fs::write(c.path().join(&k.nombre), cab()).unwrap();
    }
    let ruta = crear_copia_fichero(&cab(), c.path(), f("2026-11-02T09:00:00Z"), None, &[]).unwrap();
    assert!(ruta.exists());
    assert!(listar_copias(c.path(), None).len() <= 23);
}

#[test]
fn crear_copia_errores_claros() {
    let c = tempfile::tempdir().unwrap();
    let cod = |r: crate::error::ResultadoSpd<std::path::PathBuf>| r.unwrap_err().codigo;
    assert_eq!(
        cod(crear_copia_fichero(
            &cab(),
            std::path::Path::new("  "),
            Utc::now(),
            None,
            &[]
        )),
        "SIN_CARPETA_COPIAS"
    );
    fs::write(c.path().join("fichero"), "x").unwrap();
    assert_eq!(
        cod(crear_copia_fichero(
            &cab(),
            &c.path().join("fichero").join("dentro"),
            Utc::now(),
            None,
            &[]
        )),
        "CARPETA_COPIAS"
    );
}

#[test]
fn estado_atrasada_sin_carpeta_sin_copias_o_pasados_30_dias() {
    let c = tempfile::tempdir().unwrap();
    let cs = c.path().display().to_string();
    let e = estado_de_copias(None, Utc::now());
    assert_eq!(
        (e.ultima, e.atrasada, e.carpeta, e.total),
        (None, true, None, 0)
    );
    let e = estado_de_copias(Some(&cs), Utc::now());
    assert_eq!(
        (e.ultima, e.atrasada, e.carpeta.as_deref(), e.total),
        (None, true, Some(cs.as_str()), 0)
    );
    fs::write(c.path().join("spd-20261102-100000.datos"), cab()).unwrap();
    fs::write(c.path().join("spd-20261031-100000.datos"), cab()).unwrap();
    let e = estado_de_copias(Some(&cs), f("2026-11-20T10:00:00Z"));
    assert_eq!(
        (e.ultima.as_deref(), e.total, e.atrasada),
        (Some("2026-11-02T10:00:00.000Z"), 2, false)
    );
    assert!(!estado_de_copias(Some(&cs), f("2026-12-02T10:00:00Z")).atrasada);
    assert!(estado_de_copias(Some(&cs), f("2026-12-02T10:00:01Z")).atrasada);
}

#[test]
fn retencion_no_borra_las_ultimas_previas_a_actualizar_ni_restaurar() {
    let c = tempfile::tempdir().unwrap();
    let meta = |o| MetaCopia {
        origen: o,
        motivo: "x".into(),
        version_app: "1".into(),
        esquema: Some(3),
    };
    let base = f("2026-10-01T00:00:00Z");
    for i in 0..6 {
        crear_copia_fichero(
            &cab(),
            c.path(),
            base + Duration::hours(i),
            Some(&meta(crate::contrato::OrigenCopia::AntesActualizar)),
            &[],
        )
        .unwrap();
    }
    let n = listar_copias(c.path(), None)
        .iter()
        .filter(|x| {
            x.meta.as_ref().map(|m| m.origen) == Some(crate::contrato::OrigenCopia::AntesActualizar)
        })
        .count();
    assert_eq!(n, COPIAS_PREACTUALIZACION);
    // Al quitarlas se va también su ficha.
    let fichas = fs::read_dir(c.path())
        .unwrap()
        .filter(|x| {
            x.as_ref()
                .unwrap()
                .file_name()
                .to_string_lossy()
                .ends_with(".json")
        })
        .count();
    assert_eq!(fichas, COPIAS_PREACTUALIZACION);
}

// ── Procedencia: tests/correcciones-funcionales.test.ts, punto 15 (rotación de copias) ──

fn meta15(o: crate::contrato::OrigenCopia) -> MetaCopia {
    MetaCopia {
        origen: o,
        motivo: format!("{o:?}"),
        version_app: "1.0.0".into(),
        esquema: Some(2),
    }
}

#[test]
fn c15_varias_copias_manuales_y_previas_el_mismo_dia_no_se_pisan_solo_las_automaticas_son_una_por_dia(
) {
    use crate::contrato::OrigenCopia::*;
    let c = tempfile::tempdir().unwrap();
    let carpeta = c.path().join("copias");
    let a = |h: &str, o| {
        crear_copia_fichero(
            &cab(),
            &carpeta,
            f(&format!("2026-11-02T{h}Z")),
            Some(&meta15(o)),
            &[],
        )
        .unwrap()
    };
    let auto1 = a("08:00:00", Automatica);
    let man1 = a("09:00:00", Manual);
    let man2 = a("09:00:30", Manual);
    let pre = a("10:00:00", AntesRestaurar);
    let act = a("10:30:00", AntesActualizar);
    let auto2 = a("11:00:00", Automatica); // otra automática el mismo día: sólo la última se queda
    let man3 = a("12:00:00", Manual);
    let nombres: Vec<std::path::PathBuf> = listar_copias(&carpeta, None)
        .iter()
        .map(|x| carpeta.join(&x.nombre))
        .collect();
    for viva in [&man1, &man2, &pre, &act, &auto2, &man3] {
        assert!(nombres.contains(viva), "debe seguir {}", viva.display());
    }
    assert!(
        !nombres.contains(&auto1),
        "la automática anterior del mismo día sí se rota"
    );
    // dos copias en el mismo segundo no se pisan: la segunda avanza un segundo
    let x = a("13:00:00", Manual);
    let y = a("13:00:00", Manual);
    assert_ne!(x, y);
    assert!(x.exists() && y.exists());
}

#[test]
fn c15_solo_se_conservan_las_ultimas_10_manuales_las_copias_sin_ficha_siguen_la_regla_de_siempre() {
    let c = tempfile::tempdir().unwrap();
    let carpeta = c.path();
    let nombre = |i: usize| format!("spd-202611{:02}-090000.datos", i + 1);
    for i in 0..12 {
        fs::write(carpeta.join(nombre(i)), cab()).unwrap();
        fs::write(
            carpeta.join(format!("{}.json", nombre(i))),
            serde_json::json!({ "formato": 1, "origen": "manual", "motivo": "manual", "versionApp": "1.0.0", "esquema": 2 })
                .to_string(),
        )
        .unwrap();
    }
    let borradas = rotar_copias(carpeta, &[], f("2026-11-20T10:00:00Z"));
    assert_eq!(borradas, [nombre(0), nombre(1)]);
    assert_eq!(listar_copias(carpeta, None).len(), 10);
}
