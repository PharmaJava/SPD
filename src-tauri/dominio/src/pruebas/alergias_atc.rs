//! Alergias por grupo ATC. Datos inventados: los códigos se usan sólo por su FORMA (ningún significado clínico
//! sale del programa: el prefijo lo escribe el farmacéutico y el ATC del medicamento lo confirma él).
use crate::alergias_atc::*;

fn alergia(prefijo: &str, descripcion: &str) -> AlergiaGrupoAtc {
    AlergiaGrupoAtc {
        prefijo: prefijo.into(),
        descripcion: descripcion.into(),
    }
}
fn med(cn: &str, nombre: &str, atc: Option<&[&str]>) -> MedicamentoAtc {
    MedicamentoAtc {
        cn: cn.into(),
        nombre: nombre.into(),
        atc_confirmado: atc.map(|a| a.iter().map(|s| s.to_string()).collect()),
    }
}
fn trat(id: i64, nombre: &str, meds: Vec<MedicamentoAtc>) -> TratamientoAtc {
    TratamientoAtc {
        tratamiento_id: id,
        nombre: nombre.into(),
        medicamentos: meds,
    }
}

#[test]
fn forma_de_los_cinco_niveles_atc() {
    for (e, s) in [
        ("J", "J"),
        ("j01", "J01"),
        (" J01C ", "J01C"),
        ("j01ca", "J01CA"),
        ("J01CA04", "J01CA04"),
        ("J 01 CA 04", "J01CA04"),
    ] {
        assert_eq!(normalizar_codigo_atc(e).as_deref(), Some(s), "{e}");
    }
    for malo in [
        "", "1", "JJ", "J0", "J011", "J01C4", "J01CA0", "J01CA044", "J01CAA4", "Ñ01", "J0ICA04",
        "J01-CA04", "01CA04", "J01ca4X",
    ] {
        assert_eq!(normalizar_codigo_atc(malo), None, "{malo}");
    }
}

#[test]
fn lista_de_codigos_escrita_a_mano() {
    assert_eq!(
        leer_lista_atc("J01CA04, j01cr02;J01CA04\nA10BA02").unwrap(),
        vec!["J01CA04", "J01CR02", "A10BA02"]
    );
    assert_eq!(leer_lista_atc("  ").unwrap(), Vec::<String>::new());
    let e = leer_lista_atc("J01CA04, PENICILINA").unwrap_err();
    assert!(e.contains("PENICILINA"), "{e}");
}

#[test]
fn pertenece_por_prefijo_y_nunca_por_trozos() {
    assert!(pertenece_al_grupo("J01CA04", "J01C"));
    assert!(pertenece_al_grupo("J01CA04", "j01ca04"));
    assert!(pertenece_al_grupo("J01CA04", "J"));
    assert!(!pertenece_al_grupo("J01CA04", "J01D"));
    assert!(!pertenece_al_grupo("J01CA04", "CA04"), "no por el medio");
    assert!(
        !pertenece_al_grupo("J01C", "J01CA04"),
        "el grupo no pertenece al código"
    );
    assert!(!pertenece_al_grupo("basura", "J"));
}

#[test]
fn atc_confirmado_dentro_del_grupo_coincide() {
    let r = cruzar_alergias_grupo(
        &[alergia("J01C", "Penicilinas")],
        &[
            trat(
                1,
                "Amoxicilina 500 mg",
                vec![med(
                    "600001",
                    "Amoxicilina Ejemplo 500 mg",
                    Some(&["J01CA04"]),
                )],
            ),
            trat(
                2,
                "Metformina 850 mg",
                vec![med("600002", "Metformina Ejemplo", Some(&["A10BA02"]))],
            ),
        ],
    );
    assert_eq!(r.coincidencias.len(), 1, "{r:?}");
    let c = &r.coincidencias[0];
    assert_eq!(c.tratamiento_id, 1);
    assert!(
        c.alergia.contains("Penicilinas")
            && c.alergia.contains("J01C")
            && c.alergia.contains("J01CA04")
    );
    assert!(r.sin_comprobar.is_empty());
    let t = texto_posible_alergia_grupo(c);
    assert!(t.starts_with("Posible alergia"), "{t}");
}

#[test]
fn sin_atc_confirmado_no_se_puede_comprobar_ni_tranquiliza() {
    let r = cruzar_alergias_grupo(
        &[alergia("J01C", "Penicilinas")],
        &[
            trat(
                1,
                "Amoxicilina",
                vec![med("600001", "Amoxicilina Ejemplo", None)],
            ),
            trat(2, "Otro", vec![med("600003", "Otro Ejemplo", Some(&[]))]),
            trat(3, "Sin CN", vec![]),
        ],
    );
    assert!(r.coincidencias.is_empty());
    let ids: Vec<i64> = r.sin_comprobar.iter().map(|s| s.tratamiento_id).collect();
    assert_eq!(ids, vec![1, 2, 3]);
    assert!(r.sin_comprobar[0].motivo.contains("600001"));
    assert!(r.sin_comprobar[2].motivo.contains("CN"));
    assert!(texto_no_comprobable(&r.sin_comprobar[0]).contains("No se puede comprobar"));
}

#[test]
fn un_medicamento_sin_atc_basta_para_avisar_aunque_otro_del_mismo_tratamiento_lo_tenga() {
    let r = cruzar_alergias_grupo(
        &[alergia("J01C", "Penicilinas")],
        &[trat(
            1,
            "Amoxicilina",
            vec![
                med("600001", "Marca A", Some(&["J01CA04"])),
                med("600004", "Marca B", None),
            ],
        )],
    );
    assert_eq!(r.coincidencias.len(), 1);
    assert_eq!(r.sin_comprobar.len(), 1);
    assert!(r.sin_comprobar[0].motivo.contains("Marca B"));
}

#[test]
fn sin_alergias_por_grupo_no_hay_nada_que_comprobar() {
    let r = cruzar_alergias_grupo(&[], &[trat(1, "X", vec![med("600001", "X", None)])]);
    assert_eq!(r, ResultadoCruceAtc::default());
}

#[test]
fn prefijo_mal_escrito_se_dice_y_no_cuenta_como_comprobado() {
    let r = cruzar_alergias_grupo(
        &[
            alergia("PENICILINA", "Penicilinas"),
            alergia("J01C", "Betalactámicos"),
        ],
        &[trat(
            1,
            "Amoxicilina",
            vec![med("600001", "A", Some(&["J01CA04"]))],
        )],
    );
    assert_eq!(r.prefijos_no_validos.len(), 1);
    assert!(r.prefijos_no_validos[0].contains("PENICILINA"));
    assert_eq!(r.coincidencias.len(), 1, "la buena sí se cruza");
    assert!(texto_prefijo_no_valido(&r.prefijos_no_validos[0]).contains("no se entiende"));
}

#[test]
fn varios_codigos_y_varias_alergias_sin_repetir() {
    let r = cruzar_alergias_grupo(
        &[
            alergia("J01C", "Penicilinas"),
            alergia("J01", "Antibacterianos"),
            alergia("j01c", "Penicilinas"),
        ],
        &[trat(
            1,
            "Combinación",
            vec![med(
                "600005",
                "Combinación Ejemplo",
                Some(&["J01CR02", "J01CA04"]),
            )],
        )],
    );
    // «J01C» escrita dos veces con el mismo texto: una sola coincidencia; «J01»: otra.
    assert_eq!(r.coincidencias.len(), 2, "{r:?}");
}

#[test]
fn un_codigo_confirmado_mal_formado_cuenta_como_sin_atc() {
    let r = cruzar_alergias_grupo(
        &[alergia("J01C", "Penicilinas")],
        &[trat(
            1,
            "X",
            vec![med("600001", "X", Some(&["penicilina"]))],
        )],
    );
    assert!(r.coincidencias.is_empty());
    assert_eq!(r.sin_comprobar.len(), 1);
}
