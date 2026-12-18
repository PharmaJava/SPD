//! Etiquetas de la tarjeta semanal (`etiqueta_blister`) y tipo de blíster (`tipo_blister`): formatos, filas de la
//! tabla de contenido, marcas, recorte de nombres, plantillas, regla de los días impresos y colocación a tamaño real.
//! Datos inventados.

use serde_json::{json, Value};

use crate::disposicion_blister::{construir_mapas, InicioDia, OpcionesDisposicionParcial};
use crate::etiqueta_blister::*;
use crate::etiquetas::{renderizar_etiqueta, validar_plantilla};
use crate::tipo_blister::*;
use crate::tipos::MomentoToma;

// ───────────────────────── formatos ─────────────────────────

#[test]
fn posologia_con_guiones_y_medias() {
    assert_eq!(posologia_guiones(&[1.0, 0.0, 0.0, 0.0]), "1-0-0-0");
    assert_eq!(posologia_guiones(&[0.5, 0.0, 1.5, 0.0]), "0,5-0-1,5-0");
    assert_eq!(posologia_guiones(&[0.25, 2.0, 0.0, 1.0]), "0,25-2-0-1");
    // El orden es el de las columnas: no se reordena.
    assert_eq!(posologia_guiones(&[0.0, 0.0, 0.0, 1.0]), "0-0-0-1");
    // Un valor imposible no se disimula.
    assert_eq!(posologia_guiones(&[f64::NAN, -1.0]), "?-?");
}

#[test]
fn caducidad_mes_y_anio_con_dos_cifras() {
    assert_eq!(caducidad_mm_aa("2028-05-31"), "05/28");
    assert_eq!(caducidad_mm_aa("2028-05"), "05/28");
    assert_eq!(caducidad_mm_aa("2031-12-31"), "12/31");
    // Lo que no es una caducidad se ve tal cual.
    assert_eq!(caducidad_mm_aa("2028-13-01"), "2028-13-01");
    assert_eq!(caducidad_mm_aa("05/2028"), "05/2028");
    assert_eq!(caducidad_mm_aa(""), "");
}

#[test]
fn fecha_corta_dia_mes_anio() {
    assert_eq!(fecha_corta_es("2026-12-16"), "16/12/26");
    assert_eq!(fecha_corta_es("2026-12-16T09:30:00Z"), "16/12/26");
    assert_eq!(fecha_corta_es("2026-12-16 09:30:00"), "16/12/26");
    assert_eq!(fecha_corta_es("2026-02-30x"), "2026-02-30x");
    assert_eq!(fecha_corta_es("ayer"), "ayer");
}

#[test]
fn recorte_con_puntos_suspensivos() {
    assert_eq!(
        recortar_con_puntos("Enalapril 5 mg", 20),
        ("Enalapril 5 mg".into(), false)
    );
    let (r, recortado) = recortar_con_puntos("Enalapril Inventado 5 mg comprimidos", 12);
    assert!(recortado);
    assert_eq!(r, "Enalapril I…");
    assert_eq!(r.chars().count(), 12);
    // Por ancho: lo que cabe no se toca; lo que no, acaba en «…» y cabe.
    let (c, x) = recortar_a_ancho("Enalapril 5 mg", 60.0, 10.0);
    assert_eq!((c.as_str(), x), ("Enalapril 5 mg", false));
    let largo = "METFORMINA FICTICIA 850 MG COMPRIMIDOS RECUBIERTOS CON PELICULA EFG";
    let (c, x) = recortar_a_ancho(largo, 40.0, 10.0);
    assert!(x && c.ends_with('…'), "{c}");
    assert!(ancho_texto_mm(&c, 10.0) <= 40.0 + 1e-9, "{c}");
    assert!(largo.starts_with(c.trim_end_matches('…')));
    // Las mayúsculas ocupan más que las minúsculas.
    assert!(ancho_texto_mm("MMMM", 10.0) > ancho_texto_mm("iiii", 10.0));
}

#[test]
fn apellidos_coma_nombre() {
    assert_eq!(apellidos_nombre("Uno", "Ficticio", None), "Ficticio, Uno");
    assert_eq!(
        apellidos_nombre(" Uno ", "Ficticio", Some("Prueba")),
        "Ficticio Prueba, Uno"
    );
    assert_eq!(
        apellidos_nombre("Uno", "Ficticio", Some("  ")),
        "Ficticio, Uno"
    );
}

fn momentos() -> Vec<MomentoToma> {
    ["Desayuno", "Comida", "Cena", "Noche"]
        .iter()
        .enumerate()
        .map(|(i, n)| MomentoToma {
            id: i as i64 + 1,
            nombre: n.to_string(),
            orden: i as f64,
            hora: None,
        })
        .collect()
}

#[test]
fn las_filas_de_dias_fijos_dicen_que_fecha_lleva_cada_fila() {
    // 16/12/2026 es miércoles: la fila impresa «Lun» lleva el lunes SIGUIENTE (21/12).
    let m = construir_mapas(
        "2026-12-16",
        7.0,
        &momentos(),
        OpcionesDisposicionParcial {
            inicio_dia: Some(InicioDia::Convencional),
            ..Default::default()
        },
    )
    .unwrap();
    let t = texto_filas_dias(&m[0].filas);
    assert_eq!(
        t,
        "Lun 21/12 · Mar 22/12 · Mié 16/12 · Jue 17/12 · Vie 18/12 · Sáb 19/12 · Dom 20/12"
    );
    // Periodo corto: las filas sin toma dicen «—».
    let m = construir_mapas(
        "2026-12-16",
        3.0,
        &momentos(),
        OpcionesDisposicionParcial {
            inicio_dia: Some(InicioDia::Convencional),
            ..Default::default()
        },
    )
    .unwrap();
    assert!(texto_filas_dias(&m[0].filas).starts_with("Lun — · Mar — · Mié 16/12"));
}

// ───────────────────────── filas de contenido ─────────────────────────

fn fechas(n: usize) -> Vec<String> {
    (0..n).map(|i| format!("2026-12-{:02}", 16 + i)).collect()
}

fn t(clave: i64, nombre: &str, fecha: &str, m: i64, u: f64) -> TomaTarjeta {
    TomaTarjeta {
        clave,
        nombre: nombre.into(),
        fecha: fecha.into(),
        momento_id: m,
        unidades: u,
        lote: "L1".into(),
        caducidad: "2028-05-31".into(),
        descripcion: Some("Redonda Blanco".into()),
        saltado: false,
    }
}

#[test]
fn misma_dosis_todos_los_dias_da_la_posologia_sin_marcas() {
    let f = fechas(7);
    let tomas: Vec<TomaTarjeta> = f
        .iter()
        .flat_map(|d| [t(1, "A", d, 1, 1.0), t(1, "A", d, 3, 0.5)])
        .collect();
    let r = filas_contenido(&tomas, &[1, 2, 3, 4], &f).unwrap();
    assert_eq!(r.len(), 1);
    assert_eq!(r[0].posologia, "1-0-0,5-0");
    assert!(r[0].marcas.is_empty());
    assert_eq!(r[0].unidades, 10.5);
    assert_eq!(r[0].apariencia.as_deref(), Some("Redonda Blanco"));
}

#[test]
fn dias_sin_toma_marcan_dosis_especial() {
    let f = fechas(7);
    let tomas: Vec<TomaTarjeta> = f.iter().step_by(2).map(|d| t(1, "A", d, 1, 1.0)).collect();
    let r = filas_contenido(&tomas, &[1, 2, 3, 4], &f).unwrap();
    assert_eq!(r[0].posologia, "1-0-0-0");
    assert_eq!(r[0].marcas, vec![MarcaEtiqueta::DosisEspecial]);
}

#[test]
fn dosis_que_cambia_es_variable_y_dosis_especial() {
    let f = fechas(2);
    let tomas = vec![t(1, "A", &f[0], 1, 1.0), t(1, "A", &f[1], 1, 0.5)];
    let r = filas_contenido(&tomas, &[1, 2, 3, 4], &f).unwrap();
    assert_eq!(r[0].posologia, POSOLOGIA_VARIABLE);
    assert_eq!(r[0].marcas, vec![MarcaEtiqueta::DosisEspecial]);
}

#[test]
fn toma_saltada_marca_asterisco() {
    let f = fechas(1);
    let mut x = t(1, "A", &f[0], 1, 1.0);
    x.saltado = true;
    let r = filas_contenido(&[x], &[1, 2, 3, 4], &f).unwrap();
    assert_eq!(r[0].marcas, vec![MarcaEtiqueta::Saltado]);
}

#[test]
fn todos_los_lotes_salen_y_la_apariencia_sin_confirmar_no_se_toma_de_otra_caja() {
    let f = fechas(2);
    let mut b = t(1, "A", &f[1], 1, 1.0);
    b.lote = "L2".into();
    b.caducidad = "2027-11-30".into();
    b.descripcion = None;
    let r = filas_contenido(&[t(1, "A", &f[0], 1, 1.0), b], &[1, 2, 3, 4], &f).unwrap();
    let lotes: Vec<&str> = r[0].lotes.iter().map(|l| l.lote.as_str()).collect();
    assert_eq!(lotes, vec!["L1", "L2"]);
    assert_eq!(r[0].apariencia, None);
}

#[test]
fn una_toma_fuera_de_la_tarjeta_o_de_otro_momento_no_se_reparte_a_ojo() {
    let f = fechas(2);
    assert!(filas_contenido(&[t(1, "A", "2026-12-30", 1, 1.0)], &[1, 2, 3, 4], &f).is_err());
    assert!(filas_contenido(&[t(1, "A", &f[0], 9, 1.0)], &[1, 2, 3, 4], &f).is_err());
    assert!(filas_contenido(&[], &[], &f).is_err());
}

// ───────────────────────── render de las plantillas ─────────────────────────

fn datos() -> Value {
    json!({
        "farmacia": { "nombre": "Farmacia de Pruebas", "telefono": "900 000 000" },
        "paciente": { "apellidos_nombre": "Ficticio, Uno", "tarjeta_sanitaria": "FICT0001" },
        "periodo": { "inicio": "2026-12-16", "fin": "2026-12-22" },
        "preparacion": { "fecha": "2026-12-15" },
        "val": { "nombre": "Farmacéutica Inventada" },
        "blister": { "id": "7", "tipo": "Standard", "lote": "TB-1", "filas": "Lun 21/12 · …", "rotulos": "DESAYUNO-COMIDA-CENA-NOCHE" },
        "contenido": [
            { "medicamento": "Enalapril Inventado 5 mg", "posologia": "0,5-0-0-0", "apariencia": "Redonda Blanco Ranura simple",
              "lotes": [{ "lote": "EN1", "caducidad": "2027-09-30" }], "marcas": [], "unidades": 3.5 },
            { "medicamento": "Simvastatina de Prueba 20 mg", "posologia": "0-0-0-1", "apariencia": null,
              "lotes": [{ "lote": "SV1", "caducidad": "2028-01-31" }, { "lote": "SV2", "caducidad": "2028-03-31" }], "marcas": ["DE"], "unidades": 4 },
        ],
        "fuera": [{ "medicamento": "Paracetamol Inventado 1 g sobres", "posologia": "1 sobre si dolor", "marcas": ["SP"] }],
        "unidadesEsperadas": 7.5,
    })
}

fn con(mut d: Value, ruta: &[&str], v: Value) -> Value {
    let mut x = &mut d;
    for k in &ruta[..ruta.len() - 1] {
        x = &mut x[*k];
    }
    x[ruta[ruta.len() - 1]] = v;
    d
}

#[test]
fn las_plantillas_de_la_tarjeta_son_validas_en_varios_tamanos() {
    for (w, h) in [(190.0, 88.0), (200.0, 99.0), (150.0, 70.0), (120.0, 60.0)] {
        for id in [
            PLANTILLA_CABECERA,
            PLANTILLA_CONTENIDO,
            PLANTILLA_CONTENIDO_A4,
        ] {
            let p = plantilla_tarjeta(id, w, h).unwrap();
            let e = validar_plantilla(&serde_json::to_value(&p).unwrap());
            assert!(e.is_empty(), "{id} {w}×{h}: {e:?}");
        }
    }
    assert!(plantilla_tarjeta(PLANTILLA_ESTANDAR, 190.0, 88.0).is_none());
    let ids: Vec<&str> = plantillas_elegibles().iter().map(|p| p.id).collect();
    assert_eq!(
        ids,
        vec![
            PLANTILLA_ESTANDAR,
            PLANTILLA_CABECERA,
            PLANTILLA_CONTENIDO,
            PLANTILLA_CONTENIDO_A4
        ]
    );
}

#[test]
fn la_cabecera_lleva_todos_los_campos_y_sin_ninguna_marca_del_programa() {
    let p = plantilla_cabecera_tarjeta(190.0, 88.0);
    let mut d = datos();
    d.as_object_mut().unwrap().remove("unidadesEsperadas");
    let r = renderizar_etiqueta(&p, &d);
    assert!(r.imprimible, "{:?}", r.problemas);
    for t in [
        "Ficticio, Uno",
        "Rango: 16/12/26 - 22/12/26",
        "T. Sanitaria: FICT0001",
        "Farmacia de Pruebas",
        "Farmacéutico: Farmacéutica Inventada",
        "Contacto: 900 000 000",
        "Preparación: 15/12/26",
        "ID Blíster: 7",
        "Tipo Blíster: Standard",
        "Lote Blíster: TB-1",
        "Medicamento fuera de blíster",
        "Paracetamol Inventado 1 g sobres <b>(SP)</b>",
        "Si precisa (SP), Dosis especial (DE), Medicamento saltado (*)",
        "fuera de la vista y del alcance de los niños",
        "fresco, seco y protegido de la luz",
        "consulte a su farmacéutico",
    ] {
        assert!(r.html.contains(t), "falta «{t}»");
    }
    assert!(
        !r.html.contains("SPD"),
        "la etiqueta no lleva la marca del programa"
    );
}

#[test]
fn sin_lote_de_la_tarjeta_o_sin_farmaceutico_la_cabecera_no_se_imprime() {
    let p = plantilla_cabecera_tarjeta(190.0, 88.0);
    for ruta in [
        &["blister", "lote"][..],
        &["val", "nombre"],
        &["paciente", "tarjeta_sanitaria"],
        &["blister", "tipo"],
    ] {
        let mut d = con(datos(), ruta, json!(""));
        d.as_object_mut().unwrap().remove("unidadesEsperadas");
        let r = renderizar_etiqueta(&p, &d);
        assert!(!r.imprimible, "{ruta:?}");
        assert!(
            r.faltan.contains(&ruta.join(".")),
            "{ruta:?}: {:?}",
            r.faltan
        );
    }
    // Sin lista de «fuera» (ni vacía) tampoco: no se sabe si hay medicación aparte.
    let mut d = datos();
    d.as_object_mut().unwrap().remove("fuera");
    d.as_object_mut().unwrap().remove("unidadesEsperadas");
    assert!(!renderizar_etiqueta(&p, &d).imprimible);
    // Una lista vacía sí: dice «Ninguno».
    let mut d = con(datos(), &["fuera"], json!([]));
    d.as_object_mut().unwrap().remove("unidadesEsperadas");
    let r = renderizar_etiqueta(&p, &d);
    assert!(r.imprimible, "{:?}", r.problemas);
    assert!(r.html.contains("Ninguno"));
}

#[test]
fn la_tabla_de_contenido_lleva_posologia_apariencia_lote_y_caducidad_mm_aa() {
    let p = plantilla_contenido_tarjeta(190.0, 88.0);
    let r = renderizar_etiqueta(&p, &datos());
    assert!(r.imprimible, "{:?}", r.problemas);
    for t in [
        "0,5-0-0-0",
        "Redonda Blanco Ranura simple",
        "EN1",
        "09/27",
        "SV1<br>SV2",
        "01/28<br>03/28",
        "<b>(DE)</b>",
    ] {
        assert!(r.html.contains(t), "falta «{t}»");
    }
    // Apariencia sin confirmar: lo dice la celda (nunca un texto inventado) y la vista previa lo avisa.
    assert!(r.html.contains("sin confirmar"));
    assert!(
        r.avisos
            .iter()
            .any(|a| a.contains("Apariencia sin confirmar: Simvastatina")),
        "{:?}",
        r.avisos
    );
}

#[test]
fn exigir_la_descripcion_bloquea_si_no_esta_confirmada() {
    let mut p = plantilla_contenido_tarjeta(190.0, 88.0);
    p.exigir_descripcion = Some(true);
    let r = renderizar_etiqueta(&p, &datos());
    assert!(!r.imprimible);
    assert!(
        r.faltan.iter().any(|f| f == "contenido[2].apariencia"),
        "{:?}",
        r.faltan
    );
}

#[test]
fn sin_lote_o_caducidad_la_tabla_no_se_imprime() {
    let p = plantilla_contenido_tarjeta(190.0, 88.0);
    let d = con(
        datos(),
        &["contenido"],
        json!([{ "medicamento": "X", "posologia": "1-0-0-0", "apariencia": "a", "lotes": [{ "lote": "", "caducidad": "2027-01-31" }], "unidades": 7.5 }]),
    );
    let r = renderizar_etiqueta(&p, &d);
    assert!(!r.imprimible);
    assert!(r.faltan.contains(&"contenido[1].lote".to_string()));
    assert!(r.html.contains("⟦lote⟧"));
    let d = con(
        datos(),
        &["contenido"],
        json!([{ "medicamento": "X", "posologia": "1-0-0-0", "apariencia": "a", "lotes": [{ "lote": "L", "caducidad": "" }], "unidades": 7.5 }]),
    );
    assert!(!renderizar_etiqueta(&p, &d).imprimible);
}

#[test]
fn si_faltan_unidades_en_la_tabla_no_se_imprime() {
    let p = plantilla_contenido_tarjeta(190.0, 88.0);
    let r = renderizar_etiqueta(&p, &con(datos(), &["unidadesEsperadas"], json!(9)));
    assert!(!r.imprimible);
    assert!(
        r.problemas
            .iter()
            .any(|x| x.contains("faltan medicamentos")),
        "{:?}",
        r.problemas
    );
    let mut d = datos();
    d.as_object_mut().unwrap().remove("unidadesEsperadas");
    assert!(!renderizar_etiqueta(&p, &d).imprimible);
}

#[test]
fn dos_medicamentos_con_el_mismo_nombre_recortado_bloquean() {
    let p = plantilla_contenido_tarjeta(120.0, 60.0);
    let base = "METFORMINA FICTICIA 850 MG COMPRIMIDOS RECUBIERTOS CON PELICULA";
    let fila = |sufijo: &str| json!({ "medicamento": format!("{base} {sufijo}"), "posologia": "1-0-0-0", "apariencia": "a", "lotes": [{ "lote": "L", "caducidad": "2028-01-31" }], "unidades": 1 });
    let d = con(
        con(datos(), &["contenido"], json!([fila("A"), fila("B")])),
        &["unidadesEsperadas"],
        json!(2),
    );
    let r = renderizar_etiqueta(&p, &d);
    assert!(!r.imprimible);
    assert!(
        r.problemas
            .iter()
            .any(|x| x.contains("mismo nombre recortado")),
        "{:?}",
        r.problemas
    );
    assert!(r.html.contains('…'));
    // Uno solo, recortado: se imprime, avisando.
    let d = con(
        con(datos(), &["contenido"], json!([fila("A")])),
        &["unidadesEsperadas"],
        json!(1),
    );
    let r = renderizar_etiqueta(&p, &d);
    assert!(r.imprimible, "{:?}", r.problemas);
    assert!(r.avisos.iter().any(|a| a.starts_with("Nombre recortado")));
}

#[test]
fn una_tabla_que_no_cabe_no_se_imprime() {
    let p = plantilla_contenido_tarjeta(120.0, 60.0);
    let filas: Vec<Value> = (0..40)
        .map(|i| json!({ "medicamento": format!("Medicamento {i}"), "posologia": "1-0-0-0", "apariencia": "Redonda Blanco", "lotes": [{ "lote": "L", "caducidad": "2028-01-31" }], "unidades": 1 }))
        .collect();
    let d = con(
        con(datos(), &["contenido"], json!(filas)),
        &["unidadesEsperadas"],
        json!(40),
    );
    let r = renderizar_etiqueta(&p, &d);
    assert!(!r.cabe && !r.imprimible);
}

#[test]
fn el_logo_es_opcional_y_solo_png_o_jpeg() {
    let p = plantilla_cabecera_tarjeta(190.0, 88.0);
    let mut d = datos();
    d.as_object_mut().unwrap().remove("unidadesEsperadas");
    let r = renderizar_etiqueta(&p, &d);
    assert!(r.imprimible && !r.html.contains("<img"));
    let d2 = con(
        d.clone(),
        &["farmacia", "logo"],
        json!("data:image/png;base64,iVBORw0KGgo="),
    );
    let r = renderizar_etiqueta(&p, &d2);
    assert!(
        r.imprimible
            && r.html
                .contains("<img alt=\"\" src=\"data:image/png;base64,iVBORw0KGgo=\"")
    );
    let d3 = con(d, &["farmacia", "logo"], json!("javascript:alert(1)"));
    let r = renderizar_etiqueta(&p, &d3);
    assert!(!r.html.contains("<img") && !r.html.contains("javascript"));
    assert!(r.avisos.iter().any(|a| a.contains("logo")));
    assert!(!data_url_imagen_valida(
        "data:image/svg+xml;base64,PHN2Zz4="
    ));
    assert!(!data_url_imagen_valida("data:image/png;base64,\"><script>"));
}

// ───────────────────────── tipo de blíster ─────────────────────────

#[test]
fn el_tipo_de_partida_es_valido() {
    let t = tipo_blister_de_partida();
    assert!(validar_tipo_blister(&serde_json::to_value(&t).unwrap()).is_empty());
    assert!(t.dias_impresos);
    assert_eq!(t.rotulos_tomas.len(), 4);
}

#[test]
fn regla_dias_impresos_exige_dias_fijos_de_la_semana() {
    let t = tipo_blister_de_partida();
    assert!(motivos_disposicion(&t, InicioDia::Convencional, false).is_empty());
    let m = motivos_disposicion(&t, InicioDia::Cronologico, false);
    assert_eq!(m.len(), 1);
    assert!(
        m[0].contains("días fijos de la semana") && m[0].contains("«Lun»"),
        "{m:?}"
    );
    // Girada, la fila «Lun» llevaría el domingo.
    assert_eq!(
        motivos_disposicion(&t, InicioDia::Convencional, true).len(),
        1
    );
    assert_eq!(
        motivos_disposicion(&t, InicioDia::Cronologico, true).len(),
        2
    );
    // Sin días impresos, cualquier disposición vale.
    let libre = TipoBlister {
        dias_impresos: false,
        ..t
    };
    assert!(motivos_disposicion(&libre, InicioDia::Cronologico, true).is_empty());
}

#[test]
fn con_dias_fijos_la_fila_impresa_lun_lleva_siempre_un_lunes() {
    // Para cualquier día de inicio, la fila 0 (impresa «Lun») lleva un lunes y la 6 («Dom») un domingo.
    for d in 14..=20 {
        let m = construir_mapas(
            &format!("2026-12-{d}"),
            7.0,
            &momentos(),
            OpcionesDisposicionParcial {
                inicio_dia: Some(InicioDia::Convencional),
                ..Default::default()
            },
        )
        .unwrap();
        for (i, f) in m[0].filas.iter().enumerate() {
            assert_eq!(f.dia_semana, Some(i as i64 + 1));
        }
    }
}

#[test]
fn el_tipo_rechaza_lo_que_no_cuadra() {
    let base = serde_json::to_value(tipo_blister_de_partida()).unwrap();
    let mal = |k: &str, v: Value| {
        let mut x = base.clone();
        x[k] = v;
        validar_tipo_blister(&x)
    };
    assert!(!mal("filas", json!(6)).is_empty());
    assert!(!mal("columnas", json!(0)).is_empty());
    assert!(
        !mal("columnas", json!(5)).is_empty(),
        "5 columnas con 4 rótulos"
    );
    assert!(!mal("nombre", json!("  ")).is_empty());
    assert!(!mal("rotulosTomas", json!(["A", "", "C", "D"])).is_empty());
    assert!(!mal("diasImpresos", json!("sí")).is_empty());
    assert!(
        !mal(
            "zonaEtiqueta",
            json!({ "xMm": 30, "yMm": 10, "anchoMm": 190, "altoMm": 88 })
        )
        .is_empty(),
        "se sale por la derecha"
    );
    assert!(!mal("loteMaterial", json!("x".repeat(41))).is_empty());
    assert!(normalizar_tipo_blister(&mal_valor()).is_none());
    assert!(normalizar_tipo_blister(&base).is_some());
}

fn mal_valor() -> Value {
    json!({ "nombre": "x" })
}

#[test]
fn columnas_y_momentos_tienen_que_coincidir() {
    let t = tipo_blister_de_partida();
    assert!(motivo_columnas(&t, 4).is_none());
    assert!(motivo_columnas(&t, 5).unwrap().contains("4 columnas"));
}

#[test]
fn la_calibracion_tiene_tope() {
    assert!(validar_calibracion(&json!({ "dxMm": 1.5, "dyMm": -20 })).is_empty());
    assert!(!validar_calibracion(&json!({ "dxMm": 20.5, "dyMm": 0 })).is_empty());
    assert!(!validar_calibracion(&json!({ "dxMm": 0 })).is_empty());
    let c = json!({ "Impresora A": { "dxMm": 1.5, "dyMm": -2 } });
    assert!(validar_calibraciones(&c).is_empty());
    assert_eq!(
        calibracion_de(&c, "Impresora A"),
        Calibracion {
            dx_mm: 1.5,
            dy_mm: -2.0
        }
    );
    assert_eq!(calibracion_de(&c, "Otra"), Calibracion::default());
}

fn etiqueta_html() -> String {
    let p = plantilla_cabecera_tarjeta(190.0, 88.0);
    let mut d = datos();
    d.as_object_mut().unwrap().remove("unidadesEsperadas");
    renderizar_etiqueta(&p, &d).html
}

#[test]
fn en_la_tarjeta_la_etiqueta_cae_en_la_zona_mas_la_calibracion() {
    let t = tipo_blister_de_partida();
    let c = componer_en_tarjeta(
        &etiqueta_html(),
        &t,
        &Calibracion {
            dx_mm: 1.5,
            dy_mm: -2.0,
        },
    );
    assert!(c.problemas.is_empty(), "{:?}", c.problemas);
    assert_eq!((c.ancho_mm, c.alto_mm), (210.0, 297.0));
    assert!(
        c.html
            .contains("left:11.5mm;top:8mm;width:190mm;height:88mm"),
        "{}",
        &c.html[..400]
    );
    assert!(c.html.contains("@page{size:210mm 297mm;margin:0}"));
    // Si se saliera del folio, no se imprime.
    let c = componer_en_tarjeta(
        &etiqueta_html(),
        &t,
        &Calibracion {
            dx_mm: 15.0,
            dy_mm: 0.0,
        },
    );
    assert!(c.html.is_empty() && c.problemas[0].contains("derecha"));
    // Una etiqueta de otro tamaño que la zona, tampoco.
    let mut otro = t.clone();
    otro.zona_etiqueta.alto_mm = 90.0;
    assert!(
        componer_en_tarjeta(&etiqueta_html(), &otro, &Calibracion::default())
            .html
            .is_empty()
    );
}

#[test]
fn la_hoja_de_calibracion_no_lleva_datos_de_nadie_y_marca_la_zona() {
    let t = tipo_blister_de_partida();
    let h = hoja_calibracion(
        &t,
        &Calibracion {
            dx_mm: 2.0,
            dy_mm: 0.0,
        },
    );
    assert!(h.problemas.is_empty());
    assert!(h
        .html
        .contains("<rect x=\"12\" y=\"10\" width=\"190\" height=\"88\" class=\"zona\"/>"));
    assert!(h.html.contains("Zona de la etiqueta · 190 × 88 mm"));
    assert!(h.html.contains("Escala 100 %"));
    assert!(!h.html.contains("Ficticio"));
    assert!(hoja_calibracion(
        &t,
        &Calibracion {
            dx_mm: -11.0,
            dy_mm: 0.0
        }
    )
    .html
    .is_empty());
}

#[test]
fn logo_solo_png_o_jpeg_por_su_firma_y_con_tamano_limitado() {
    use crate::etiqueta_blister::{tipo_imagen_logo, LOGO_MAX_BYTES};
    let mut png = vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
    png.extend_from_slice(&[0; 8]);
    assert_eq!(tipo_imagen_logo(&png), Ok("image/png"));
    assert_eq!(
        tipo_imagen_logo(&[0xFF, 0xD8, 0xFF, 0xE0, 0]),
        Ok("image/jpeg")
    );
    // La extensión no cuenta: un GIF o un texto no pasan.
    assert!(tipo_imagen_logo(b"GIF89a....").is_err());
    assert!(tipo_imagen_logo(b"<svg></svg>").is_err());
    assert!(tipo_imagen_logo(&[]).is_err());
    // Justo en el límite vale; un byte más, no.
    let mut grande = png.clone();
    grande.resize(LOGO_MAX_BYTES, 0);
    assert!(tipo_imagen_logo(&grande).is_ok());
    grande.push(0);
    assert!(tipo_imagen_logo(&grande).unwrap_err().contains("KB"));
}
