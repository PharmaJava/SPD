//! Traducción de `tests/descripcion-fisica.test.ts` (mismas aserciones). Todos los textos son SINTÉTICOS.

use std::time::Instant;

use crate::descripcion_fisica::*;

fn a(t: &str) -> PropuestaDescripcion {
    analizar_descripcion(Some(t))
}

fn res(p: &PropuestaDescripcion) -> String {
    resumen_descripcion(Some(p))
}

fn tiene(avisos: &[String], trozo: &str) -> bool {
    avisos.iter().any(|x| x.contains(trozo))
}

fn incluye(avisos: &[String], aviso: &str) -> bool {
    avisos.iter().any(|x| x == aviso)
}

fn s(v: &[&str]) -> Vec<String> {
    v.iter().map(|x| x.to_string()).collect()
}

#[test]
fn comprimido_con_ranura_en_una_cara_y_grabado_en_la_otra() {
    let r = a("Comprimidos recubiertos con película, blancos, oblongos, biconvexos, con ranura en una cara y grabados con \"M 850\" en la otra.");
    assert_eq!(r.colores, s(&["blanco"]));
    assert_eq!(r.forma.as_deref(), Some("oblongo, biconvexo"));
    assert_eq!(r.ranura, Ranura::UnaCara);
    assert_eq!(r.marcas, s(&["M 850"]));
    assert_eq!(r.tipo, Some(TipoForma::Comprimido));
    assert_eq!(r.recubierto, Some(true));
}

#[test]
fn ranura_divisible_es_siempre_desconocido_y_avisa_si_hay_ranura() {
    for t in [
        "Comprimido redondo blanco, con ranura en una cara",
        "Comprimido blanco ranurado en ambas caras",
        "Comprimido blanco, sin ranura",
        "Comprimido blanco",
    ] {
        assert_eq!(a(t).ranura_divisible, RanuraDivisible::Desconocido);
    }
    assert!(incluye(
        &a("Comprimido blanco ranurado en ambas caras").avisos,
        AVISO_RANURA
    ));
    assert!(!incluye(
        &a("Comprimido blanco, sin ranura").avisos,
        AVISO_RANURA
    ));
}

#[test]
fn capsula_bicolor_cuerpo_y_cabeza() {
    let r = a("Cápsulas duras de gelatina, cuerpo blanco y cabeza azul opaca, con la inscripción \"20\" en tinta negra.");
    assert_eq!(r.tipo, Some(TipoForma::Capsula));
    assert_eq!(r.colores, s(&["blanco", "azul opaco"]));
    assert_eq!(r.marcas, s(&["20"]));
    assert!(r
        .avisos
        .iter()
        .any(|x| x.contains("cuerpo blanco") && x.contains("cabeza azul opaco")));
    assert!(
        !r.colores.contains(&"negro".to_string()),
        "el color de la tinta no es el de la cápsula"
    );
}

#[test]
fn comprimido_redondo_amarillo_claro_ranurado_en_ambas_caras() {
    let r = a("Comprimido redondo, de color amarillo claro, ranurado en ambas caras");
    assert_eq!(r.colores, s(&["amarillo claro"]));
    assert_eq!(r.forma.as_deref(), Some("redondo"));
    assert_eq!(r.ranura, Ranura::AmbasCaras);
}

#[test]
fn comprimidos_oblongos_rosa_con_ranura_marcados_en_una_cara() {
    let r = a("Comprimidos oblongos de color rosa, con ranura, marcados con \"AB 5\" en una cara.");
    assert_eq!(r.colores, s(&["rosa"]));
    assert_eq!(r.ranura, Ranura::SinDato);
    assert!(incluye(&r.avisos, AVISO_RANURA));
    assert!(tiene(&r.avisos, "cuántas caras"));
    assert_eq!(r.marcas, s(&["AB 5"]));
}

#[test]
fn genero_y_plural_se_normalizan() {
    for (t, c) in [
        ("blancos", "blanco"),
        ("Blancas", "blanco"),
        ("BLANCA", "blanco"),
        ("amarillas", "amarillo"),
        ("rojos", "rojo"),
        ("verdes", "verde"),
        ("azules", "azul"),
        ("marrones", "marrón"),
        ("grises", "gris"),
        ("negras", "negro"),
        ("naranjas", "naranja"),
    ] {
        assert_eq!(
            a(&format!("Comprimidos {t}, redondos")).colores,
            s(&[c]),
            "{t}"
        );
    }
    assert_eq!(a("Comprimidos ovalados").forma.as_deref(), Some("ovalado"));
    assert_eq!(a("Comprimidas redondas").forma.as_deref(), Some("redondo"));
    assert_eq!(a("Comprimido oval").forma.as_deref(), Some("ovalado"));
}

#[test]
fn tildes_biconcavo_cilindrico_eliptico_marron() {
    assert_eq!(
        a("Comprimido bicóncavo").forma.as_deref(),
        Some("bicóncavo")
    );
    assert_eq!(
        a("Comprimido biconcavo").forma.as_deref(),
        Some("bicóncavo")
    );
    assert_eq!(
        a("Comprimido CILÍNDRICO").forma.as_deref(),
        Some("cilíndrico")
    );
    assert_eq!(a("Comprimido elíptico").forma.as_deref(), Some("elíptico"));
    assert_eq!(a("Comprimido marron").colores, s(&["marrón"]));
}

#[test]
fn mayusculas_y_minusculas() {
    let r = a("COMPRIMIDOS BLANCOS, REDONDOS, CON RANURA EN UNA CARA");
    assert_eq!(r.colores, s(&["blanco"]));
    assert_eq!(r.forma.as_deref(), Some("redondo"));
    assert_eq!(r.ranura, Ranura::UnaCara);
}

#[test]
fn sin_ranura_y_variantes_negadas() {
    for t in [
        "Comprimido blanco, sin ranura",
        "Comprimido blanco sin ninguna ranura",
        "Comprimido blanco, no ranurado",
        "Comprimido blanco que no presenta ranura",
        "Comprimido blanco, no tiene ranuras",
        "Comprimido blanco sin marca ni ranura",
        "Comprimido blanco, sin grabado ni ranura",
        "Comprimido blanco, carece de ranura",
    ] {
        assert_eq!(a(t).ranura, Ranura::Ninguna, "{t}");
    }
}

#[test]
fn no_ranurado_no_cuenta_como_ranura_ni_avisa_de_divisibilidad() {
    let r = a("Comprimidos blancos, redondos, no ranurados.");
    assert_eq!(r.ranura, Ranura::Ninguna);
    assert!(!incluye(&r.avisos, AVISO_RANURA));
    assert!(!res(&r).contains("ranurado"));
}

#[test]
fn la_negacion_no_se_contagia_a_otra_clausula_ni_a_otra_palabra() {
    assert_eq!(
        a("Comprimido sin recubrir, con ranura en una cara").ranura,
        Ranura::UnaCara
    );
    assert_eq!(
        a("Comprimido no recubierto con ranura en ambas caras").ranura,
        Ranura::AmbasCaras
    );
    assert_eq!(
        a("Comprimidos no ranurados recubiertos").recubierto,
        Some(true)
    );
}

#[test]
fn ranura_afirmada_y_negada_a_la_vez_aviso_y_no_se_esconde() {
    let r = a("Comprimido sin ranura en una cara y con ranura en la otra");
    assert_eq!(r.ranura, Ranura::UnaCara);
    assert!(tiene(&r.avisos, "con y sin"));
}

#[test]
fn ranura_mencionada_en_la_otra_cara() {
    assert_eq!(
        a("Comprimido blanco, grabado con \"X\" en una cara y ranurado en la otra").ranura,
        Ranura::UnaCara
    );
    assert_eq!(
        a("Comprimido blanco con una ranura en cada cara").ranura,
        Ranura::AmbasCaras
    );
    assert_eq!(
        a("Comprimido blanco con ambas caras ranuradas").ranura,
        Ranura::AmbasCaras
    );
}

#[test]
fn el_grabado_en_ambas_caras_no_se_confunde_con_la_ranura() {
    let r = a("Comprimido blanco, con ranura en una cara y grabado \"A\" en ambas caras");
    assert_eq!(r.ranura, Ranura::UnaCara);
}

#[test]
fn linea_de_rotura_surco_y_muesca_cuentan_como_ranura_con_aviso() {
    for t in [
        "Comprimido blanco con línea de rotura en una cara",
        "Comprimido blanco con surco",
        "Comprimido blanco con muesca",
    ] {
        assert!(incluye(&a(t).avisos, AVISO_RANURA), "{t}");
    }
}

#[test]
fn comillas_rectas_tipograficas_latinas_y_simples() {
    assert_eq!(a("Comprimido blanco grabado con \"A1\"").marcas, s(&["A1"]));
    assert_eq!(a("Comprimido blanco grabado con “B2”").marcas, s(&["B2"]));
    assert_eq!(a("Comprimido blanco grabado con «C3»").marcas, s(&["C3"]));
    assert_eq!(a("Comprimido blanco grabado con 'D4'").marcas, s(&["D4"]));
    assert_eq!(a("Comprimido blanco grabado con ‘E5’").marcas, s(&["E5"]));
    assert_eq!(
        a("Comprimido blanco, “F 6” en una cara y «G 7» en la otra").marcas,
        s(&["F 6", "G 7"])
    );
}

#[test]
fn apostrofo_dentro_de_una_palabra_no_abre_una_marca() {
    let r = a("Comprimido blanco, d'un tipo redondo");
    assert!(r.marcas.is_empty());
    assert_eq!(r.forma.as_deref(), Some("redondo"));
}

#[test]
fn comillas_sin_cerrar_aviso_sin_inventar_marca() {
    let r = a("Comprimido blanco grabado con “ABC en una cara");
    assert!(r.marcas.is_empty());
    assert!(tiene(&r.avisos, "comillas sin cerrar"));
}

#[test]
fn el_texto_de_la_marca_no_contamina_color_ni_forma() {
    let r = a("Comprimido blanco, grabado con \"ROJO redondo\"");
    assert_eq!(r.colores, s(&["blanco"]));
    assert_eq!(r.forma, None);
    assert_eq!(r.marcas, s(&["ROJO redondo"]));
}

#[test]
fn marcas_repetidas_se_deduplican_y_las_vacias_se_ignoran() {
    assert_eq!(
        a("Comprimido blanco \"A\" en una cara y \"A\" en la otra, \"\"").marcas,
        s(&["A"])
    );
}

#[test]
fn colores_compuestos_conservan_el_detalle() {
    assert_eq!(
        a("Comprimido de color rosa pálido").colores,
        s(&["rosa pálido"])
    );
    assert_eq!(
        a("Comprimidos amarillo anaranjado").colores,
        s(&["amarillo anaranjado"])
    );
    assert_eq!(a("Comprimidos verde oscuro").colores, s(&["verde oscuro"]));
    assert_eq!(a("Comprimidos azul muy claro").colores, s(&["azul claro"]));
    assert_eq!(a("Comprimidos rosada").colores, s(&["rosa"]));
}

#[test]
fn blanco_o_casi_blanco_se_conserva_y_avisa() {
    let r = a("Comprimidos de color blanco o casi blanco, redondos");
    assert_eq!(r.colores, s(&["blanco o casi blanco"]));
    assert!(tiene(&r.avisos, "color ambiguo"));
}

#[test]
fn blanco_o_amarillento_blanco_o_rosa() {
    assert_eq!(
        a("Comprimido blanco o ligeramente amarillento").colores,
        s(&["blanco o ligeramente amarillento"])
    );
    assert_eq!(
        a("Comprimidos blancos o rosas").colores,
        s(&["blanco o rosa"])
    );
}

#[test]
fn dos_colores_sin_partes_aviso_de_varios_colores() {
    let r = a("Comprimidos bicapa, una capa blanca y otra azul");
    assert_eq!(r.colores, s(&["blanco", "azul"]));
    assert!(tiene(&r.avisos, "varios colores"));
    assert!(tiene(&r.avisos, "motas, capas"));
}

#[test]
fn cuerpo_y_cabeza_blancos_un_solo_color_en_las_dos_partes() {
    let r = a("Cápsulas duras, cuerpo y cabeza blancos");
    assert_eq!(r.colores, s(&["blanco"]));
    assert!(!tiene(&r.avisos, "por partes"));
}

#[test]
fn solo_se_indica_el_color_de_una_parte_de_la_capsula() {
    let r = a("Cápsulas duras con cabeza azul");
    assert_eq!(r.colores, s(&["azul"]));
    assert!(tiene(&r.avisos, "solo para la cabeza"));
}

#[test]
fn tapa_se_trata_como_cabeza() {
    let r = a("Cápsulas con cuerpo rojo y tapa verde");
    assert!(tiene(&r.avisos, "cabeza verde"));
}

#[test]
fn sabor_o_aroma_no_es_un_color() {
    assert_eq!(
        a("Comprimidos masticables blancos, con sabor naranja").colores,
        s(&["blanco"])
    );
}

#[test]
fn texto_sin_color_lista_vacia_y_aviso() {
    let r = a("Comprimidos redondos y biconvexos, ranurados en una cara.");
    assert!(r.colores.is_empty());
    assert!(incluye(&r.avisos, "color no indicado en el texto"));
    assert_eq!(res(&r), "Comprimido, redondo, biconvexo, ranurado");
}

#[test]
fn dos_formas_de_contorno_se_listan_y_se_avisa() {
    let r = a("Comprimidos redondos u oblongos según la dosis");
    assert_eq!(r.forma.as_deref(), Some("redondo, oblongo"));
    assert!(tiene(&r.avisos, "varias formas"));
}

#[test]
fn forma_negada_no_cuenta() {
    assert_eq!(a("Comprimido blanco no biconvexo").forma, None);
}

#[test]
fn forma_de_capsula_es_forma_no_tipo() {
    let r = a("Comprimidos blancos con forma de cápsula");
    assert_eq!(r.tipo, Some(TipoForma::Comprimido));
    assert_eq!(r.forma.as_deref(), Some("capsulado"));
}

#[test]
fn tipo_gragea_otro_y_desconocido() {
    assert_eq!(a("Grageas rojas").tipo, Some(TipoForma::Gragea));
    assert_eq!(
        a("Polvo blanco para solución oral").tipo,
        Some(TipoForma::Otro)
    );
    assert_eq!(a("Blanco y redondo").tipo, None);
    assert!(tiene(
        &a("Comprimidos que se presentan en cápsulas blancas").avisos,
        "varios tipos"
    ));
}

#[test]
fn recubierto_si_no_y_sin_dato() {
    assert_eq!(
        a("Comprimidos recubiertos con película, blancos").recubierto,
        Some(true)
    );
    assert_eq!(
        a("Comprimidos blancos, sin recubrir").recubierto,
        Some(false)
    );
    assert_eq!(
        a("Comprimidos blancos no recubiertos").recubierto,
        Some(false)
    );
    assert_eq!(a("Comprimidos blancos").recubierto, None);
    assert_eq!(
        a("Comprimidos blancos, pelicular y no recubiertos").recubierto,
        None
    );
}

#[test]
fn html_entidades_y_markdown_residuales() {
    let r = a("<p><strong>Comprimidos&nbsp;blancos</strong>,&nbsp;redondos, con ranura en una cara&#44; grabados con &quot;K 9&quot;.</p>");
    assert_eq!(r.colores, s(&["blanco"]));
    assert_eq!(r.forma.as_deref(), Some("redondo"));
    assert_eq!(r.marcas, s(&["K 9"]));
    let m = a("**Comprimidos** __blancos__, `redondos`\n# oblongos");
    assert_eq!(m.colores, s(&["blanco"]));
}

#[test]
fn una_etiqueta_no_cerrada_no_se_traga_el_texto() {
    let r = a("Comprimidos blancos < 5 mg, redondos");
    assert_eq!(r.colores, s(&["blanco"]));
    assert_eq!(r.forma.as_deref(), Some("redondo"));
}

#[test]
fn texto_vacio_espacios_o_sin_informacion_todo_vacio_y_aviso() {
    for t in [
        "",
        "   \n ",
        "Ver composición cualitativa y cuantitativa.",
        "12345",
        "zzzz",
    ] {
        let r = a(t);
        assert!(r.colores.is_empty());
        assert_eq!(r.forma, None);
        assert_eq!(r.ranura, Ranura::SinDato);
        assert!(r.marcas.is_empty());
        assert_eq!(r.tipo, None);
        assert_eq!(r.recubierto, None);
        assert!(incluye(&r.avisos, AVISO_SIN_DESCRIPCION), "{t:?}");
        assert_eq!(res(&r), "");
        assert_eq!(r.texto_original, t);
    }
}

#[test]
fn entradas_que_no_son_texto_no_rompen() {
    // undefined, null y 42 no son texto → None
    assert_eq!(analizar_descripcion(None).texto_original, "");
    assert_eq!(analizar_descripcion(None).avisos[0], AVISO_SIN_DESCRIPCION);
    assert_eq!(analizar_descripcion(None).forma, None);
}

#[test]
fn texto_original_se_conserva_tal_cual() {
    let t = "  <b>Comprimido</b> blanco  ";
    assert_eq!(a(t).texto_original, t);
}

#[test]
fn resumen_comprimido_blanco_oblongo_ranurado() {
    assert_eq!(
        res(&a("Comprimidos blancos, oblongos, con ranura en una cara")),
        "Comprimido blanco, oblongo, ranurado"
    );
}

#[test]
fn resumen_capsula_bicolor_en_femenino() {
    assert_eq!(
        res(&a("Cápsulas duras, cuerpo blanco y cabeza azul opaca")),
        "Cápsula bicolor blanca y azul opaca"
    );
}

#[test]
fn resumen_capsula_nunca_ranurada_y_gragea_en_femenino() {
    assert_eq!(res(&a("Cápsulas rojas, redondas")), "Cápsula roja, redonda");
    assert_eq!(
        res(&a("Grageas blancas, ovaladas")),
        "Gragea blanca, ovalada"
    );
}

#[test]
fn resumen_sin_tipo_conocido_solo_con_color_o_forma_vacio_si_no_hay_ninguno() {
    assert_eq!(res(&a("Blanco y redondo")), "Blanco, redondo");
    assert_eq!(res(&a("Comprimidos recubiertos")), "");
    assert_eq!(res(&a("Comprimidos grabados con \"X\"")), "");
}

#[test]
fn resumen_color_ambiguo_se_conserva() {
    assert_eq!(
        res(&a("Comprimidos blancos o casi blancos, redondos")),
        "Comprimido blanco o casi blanco, redondo"
    );
}

#[test]
fn resumen_robusto_con_objetos_incompletos() {
    // `res(undefined)` → None. `res({})` (objeto sin `colores`) no se puede construir en Rust: el tipo exige los
    // campos; su equivalente más cercano es una propuesta vacía.
    assert_eq!(resumen_descripcion(None), "");
    assert_eq!(res(&analizar_descripcion(Some(""))), "");
}

/// Los tiempos del TS (200 ms / 100 ms) son de Node con JIT. `cargo test` compila en modo depuración (sin
/// optimizar, ~10-30 veces más lento): el tope se escala ×10 sólo en ese modo. Lo que se vigila es que el coste
/// sea lineal: uno cuadrático con 100.000 caracteres tarda segundos, también optimizado.
fn tope_ms(ms_ts: u128) -> u128 {
    if cfg!(debug_assertions) {
        ms_ts * 10
    } else {
        ms_ts
    }
}

#[test]
fn rendimiento_100000_caracteres_de_texto_normal() {
    let t: String = "Comprimidos blancos, redondos, con ranura en una cara y grabados con \"M 850\" en la otra. "
        .repeat(1200)
        .chars()
        .take(100000)
        .collect();
    let t0 = Instant::now();
    let r = a(&t);
    assert!(t0.elapsed().as_millis() < tope_ms(200), "demasiado lento");
    assert_eq!(r.colores, s(&["blanco"]));
}

#[test]
fn rendimiento_entradas_adversarias_de_100000_caracteres() {
    let casos = [
        "<".repeat(100000),
        "<a ".repeat(33000),
        "\"".repeat(100000),
        "'".repeat(100000),
        "“".repeat(100000),
        "a".repeat(100000),
        "sin ".repeat(25000),
        "de ".repeat(33000) + "ranura",
        "&".repeat(100000),
        "&#".repeat(50000),
        " \n".repeat(50000),
        ". ".repeat(50000),
        "blanco ".repeat(14000),
    ];
    for c in &casos {
        let t0 = Instant::now();
        a(c);
        let ms = t0.elapsed().as_millis();
        let inicio: String = c.chars().take(6).collect();
        assert!(ms < tope_ms(200), "{inicio}… tardó {ms} ms");
    }
}

#[test]
fn limitacion_conocida_la_cara_tras_una_coma_no_se_lee_y_se_avisa_sin_dato() {
    let r = a("Comprimido blanco con dos ranuras, una en cada cara");
    assert_eq!(r.ranura, Ranura::SinDato);
    assert!(incluye(&r.avisos, AVISO_RANURA));
}

#[test]
fn los_atributos_html_no_aportan_colores() {
    let r = a("<td class=\"rojo\" style=\"background:azul\">Comprimido blanco</td>");
    assert_eq!(r.colores, s(&["blanco"]));
}

#[test]
fn rendimiento_comillas_de_apertura_sin_cierre_coste_lineal() {
    let t0 = Instant::now();
    a(&"“".repeat(100000));
    assert!(
        t0.elapsed().as_millis() < tope_ms(100),
        "coste no lineal con comillas sin cerrar"
    );
}
