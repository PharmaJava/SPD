//! Muestras de las etiquetas de la tarjeta semanal con DATOS INVENTADOS, para revisarlas a tamaño real.
//!
//!   cargo run -p spd-dominio --example muestras_etiquetas -- <carpeta> [logo.png]
//!
//! Escribe en <carpeta> los HTML (cabecera, contenido, contenido A4, ambos colocados en la tarjeta y la hoja de
//! calibración) y `medidas.json` con el tamaño de página de cada uno. `tests/etiquetas-tarjeta.mjs` los pasa a PDF
//! y a imagen con Chromium. Es una herramienta de revisión: el programa no la usa.

use std::path::PathBuf;

use serde_json::{json, Value};
use spd_dominio::disposicion_blister::{construir_mapas, InicioDia, OpcionesDisposicionParcial};
use spd_dominio::etiqueta_blister::*;
use spd_dominio::etiquetas::renderizar_etiqueta;
use spd_dominio::tipo_blister::{
    componer_en_tarjeta, hoja_calibracion, tipo_blister_de_partida, Calibracion,
};
use spd_dominio::tipos::MomentoToma;

fn main() {
    let mut args = std::env::args().skip(1);
    let dir = PathBuf::from(args.next().expect("falta la carpeta de salida"));
    let logo = args.next().map(|p| {
        let b = std::fs::read(&p).expect("no se pudo leer el logo");
        format!("data:image/png;base64,{}", base64(&b))
    });
    std::fs::create_dir_all(&dir).expect("carpeta");
    let mut tipo = tipo_blister_de_partida();
    tipo.lote_material = "TB-2611-07".into();
    let momentos: Vec<MomentoToma> = ["Desayuno", "Comida", "Cena", "Noche"]
        .iter()
        .enumerate()
        .map(|(i, n)| MomentoToma {
            id: i as i64 + 1,
            nombre: n.to_string(),
            orden: i as f64,
            hora: None,
        })
        .collect();
    // Empieza en miércoles: con días impresos la fila «Lun» lleva el lunes siguiente.
    let mapas = construir_mapas(
        "2026-12-16",
        7.0,
        &momentos,
        OpcionesDisposicionParcial {
            inicio_dia: Some(InicioDia::Convencional),
            ..Default::default()
        },
    )
    .expect("mapas");
    let mapa = &mapas[0];
    let fechas: Vec<String> = mapa.filas.iter().filter_map(|f| f.fecha.clone()).collect();
    let mut tomas = Vec::new();
    let mut toma = |clave: i64,
                    nombre: &str,
                    m: i64,
                    u: f64,
                    lote: &str,
                    cad: &str,
                    desc: Option<&str>,
                    f: &str| {
        tomas.push(TomaTarjeta {
            clave,
            nombre: nombre.into(),
            fecha: f.into(),
            momento_id: m,
            unidades: u,
            lote: lote.into(),
            caducidad: cad.into(),
            descripcion: desc.map(String::from),
            saltado: false,
        })
    };
    for (i, f) in fechas.iter().enumerate() {
        toma(
            1,
            "METFORMINA FICTICIA 850 MG COMPRIMIDOS RECUBIERTOS CON PELICULA EFG",
            1,
            1.0,
            "MF2611A",
            "2028-05-31",
            Some("Oblonga Blanco Ranura simple"),
            f,
        );
        toma(
            1,
            "METFORMINA FICTICIA 850 MG COMPRIMIDOS RECUBIERTOS CON PELICULA EFG",
            3,
            1.0,
            if i < 4 { "MF2611A" } else { "MF2702B" },
            if i < 4 { "2028-05-31" } else { "2027-11-30" },
            Some("Oblonga Blanco Ranura simple"),
            f,
        );
        toma(
            2,
            "Enalapril Inventado 5 mg comprimidos",
            1,
            0.5,
            "EN77Q",
            "2027-09-30",
            Some("Redonda Blanco Ranura simple"),
            f,
        );
        toma(
            3,
            "Simvastatina de Prueba 20 mg comprimidos recubiertos",
            4,
            1.0,
            "SV0042",
            "2028-01-31",
            None,
            f,
        );
        if i % 2 == 0 {
            toma(
                4,
                "Furosemida Imaginaria 40 mg comprimidos",
                1,
                1.0,
                "FU5521",
                "2027-06-30",
                Some("Redonda Blanco"),
                f,
            );
        }
    }
    let mut filas = filas_contenido(&tomas, &[1, 2, 3, 4], &fechas).expect("filas");
    filas[2].marcas.push(MarcaEtiqueta::Saltado);
    let esperadas: f64 = tomas.iter().map(|t| t.unidades).sum();
    let datos = json!({
        "farmacia": { "nombre": "Farmacia de Pruebas", "telefono": "900 000 000", "logo": logo },
        "paciente": { "apellidos_nombre": "Ficticio, Uno", "tarjeta_sanitaria": "FICT000000000001", "nombre_completo": "Uno Ficticio" },
        "periodo": { "inicio": mapa.desde, "fin": mapa.hasta },
        "preparacion": { "fecha": "2026-12-15", "id_publico": "muestra" },
        "val": { "nombre": "Farmacéutica Inventada" },
        "blister": {
            "id": "1042", "indice": "1 de 1", "tipo": tipo.nombre, "lote": tipo.lote_material,
            "filas": texto_filas_dias(&mapa.filas), "rotulos": tipo.rotulos_tomas.join("-"),
        },
        "contenido": filas,
        "fuera": [
            { "medicamento": "Paracetamol Inventado 1 g sobres", "posologia": "1 sobre cada 8 horas si dolor o fiebre", "marcas": ["SP"] },
            { "medicamento": "Salbutamol de Prueba inhalador", "posologia": "2 inhalaciones si precisa", "marcas": ["SP"] },
            { "medicamento": "Colecalciferol Ficticio ampollas", "posologia": "1 ampolla cada 15 días (domingo)" },
        ],
        "unidadesEsperadas": esperadas,
    });
    let z = &tipo.zona_etiqueta;
    let mut medidas = serde_json::Map::new();
    let mut escribir = |nombre: &str, html: &str, ancho: f64, alto: f64| {
        std::fs::write(dir.join(format!("{nombre}.html")), html).expect("escribir");
        medidas.insert(nombre.into(), json!({ "anchoMm": ancho, "altoMm": alto }));
    };
    for (nombre, id) in [
        ("cabecera", PLANTILLA_CABECERA),
        ("contenido", PLANTILLA_CONTENIDO),
        ("contenido-a4", PLANTILLA_CONTENIDO_A4),
    ] {
        let p = plantilla_tarjeta(id, z.ancho_mm, z.alto_mm).expect("plantilla");
        // Como el servicio: la cabecera no lleva la tabla de contenido, así que no recibe las unidades esperadas
        // (se comprueban en la del contenido).
        let mut d = datos.clone();
        if id == PLANTILLA_CABECERA {
            if let Some(o) = d.as_object_mut() {
                o.remove("unidadesEsperadas");
            }
        }
        let r = renderizar_etiqueta(&p, &d);
        assert!(r.imprimible, "{nombre}: {:?}", r.problemas);
        eprintln!(
            "{nombre}: imprimible={} problemas={:?} avisos={:?}",
            r.imprimible, r.problemas, r.avisos
        );
        escribir(nombre, &r.html, p.pagina.ancho_mm, p.pagina.alto_mm);
        if id != PLANTILLA_CONTENIDO_A4 {
            let c = componer_en_tarjeta(&r.html, &tipo, &Calibracion::default());
            assert!(c.problemas.is_empty(), "{:?}", c.problemas);
            escribir(
                &format!("{nombre}-en-tarjeta"),
                &c.html,
                c.ancho_mm,
                c.alto_mm,
            );
        }
    }
    let h = hoja_calibracion(
        &tipo,
        &Calibracion {
            dx_mm: 0.0,
            dy_mm: 0.0,
        },
    );
    escribir("hoja-calibracion", &h.html, h.ancho_mm, h.alto_mm);
    std::fs::write(dir.join("medidas.json"), Value::Object(medidas).to_string()).expect("medidas");
}

fn base64(b: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut s = String::new();
    for c in b.chunks(3) {
        let n = (u32::from(c[0]) << 16)
            | (u32::from(*c.get(1).unwrap_or(&0)) << 8)
            | u32::from(*c.get(2).unwrap_or(&0));
        for i in 0..4 {
            if i <= c.len() {
                s.push(T[((n >> (18 - 6 * i)) & 63) as usize] as char);
            } else {
                s.push('=');
            }
        }
    }
    s
}
