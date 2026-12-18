//! Pruebas de `correccion_blister`: quién y cuándo se puede corregir un blíster validado, qué se hace con el
//! original y cómo se marcan los documentos. Datos inventados.
use serde_json::json;

use crate::caducidad_spd::Rol;
use crate::correccion_blister::*;
use crate::etiquetas::{plantilla_doc07_resumible, renderizar_etiqueta};

fn sol(estado: &str) -> SolicitudCorreccion<'_> {
    SolicitudCorreccion {
        estado,
        rol: Rol::Farmaceutico,
        motivo: "alvéolo del martes mal llenado",
        correcciones_vigentes: 0,
        corregido_antes: false,
        retirada_confirmada: false,
    }
}

fn codigo(r: Result<PlanCorreccion, ProblemaCorreccion>) -> String {
    r.expect_err("se esperaba que no se pudiera corregir")
        .codigo
}

#[test]
fn un_validado_se_corrige_anulandolo_y_devolviendo_las_unidades() {
    assert_eq!(
        comprobar_correccion(&sol("validado")),
        Ok(PlanCorreccion {
            anular_original: true,
            devolver_unidades: true,
            entregado: false,
        })
    );
}

#[test]
fn un_entregado_exige_confirmar_la_retirada_y_no_devuelve_unidades() {
    assert_eq!(
        codigo(comprobar_correccion(&sol("entregado"))),
        "RETIRADA_SIN_CONFIRMAR"
    );
    let con = SolicitudCorreccion {
        retirada_confirmada: true,
        ..sol("entregado")
    };
    assert_eq!(
        comprobar_correccion(&con),
        Ok(PlanCorreccion {
            anular_original: true,
            devolver_unidades: false,
            entregado: true,
        })
    );
    // En uno sin entregar la confirmación no hace falta (ni cambia nada).
    let validado = SolicitudCorreccion {
        retirada_confirmada: true,
        ..sol("validado")
    };
    assert!(comprobar_correccion(&validado).unwrap().devolver_unidades);
}

#[test]
fn solo_farmaceutico_o_titular() {
    for rol in [Rol::Tecnico, Rol::Administrativo] {
        let s = SolicitudCorreccion {
            rol,
            ..sol("validado")
        };
        let e = comprobar_correccion(&s).unwrap_err();
        assert_eq!(e.codigo, "PERMISO");
        assert!(e.texto.contains("farmacéutico o el titular"));
    }
    let t = SolicitudCorreccion {
        rol: Rol::Titular,
        ..sol("validado")
    };
    assert!(comprobar_correccion(&t).is_ok());
    // El permiso se mira antes que nada: un técnico no se entera de si el blíster se podría corregir.
    let s = SolicitudCorreccion {
        rol: Rol::Tecnico,
        motivo: "",
        ..sol("borrador")
    };
    assert_eq!(codigo(comprobar_correccion(&s)), "PERMISO");
}

#[test]
fn un_borrador_un_preparado_y_un_anulado_no_se_corrigen() {
    for e in ["borrador", "preparado", "anulado", "otra_cosa"] {
        assert_eq!(codigo(comprobar_correccion(&sol(e))), "ESTADO", "{e}");
    }
    let b = comprobar_correccion(&sol("borrador")).unwrap_err();
    assert!(b.texto.contains("se anula"), "{}", b.texto);
}

#[test]
fn un_anulado_por_una_correccion_que_tambien_se_anulo_admite_otra_sin_volver_a_anularlo() {
    let s = SolicitudCorreccion {
        corregido_antes: true,
        ..sol("anulado")
    };
    assert_eq!(
        comprobar_correccion(&s),
        Ok(PlanCorreccion {
            anular_original: false,
            devolver_unidades: false,
            entregado: false,
        })
    );
    // …pero no si esa corrección sigue vigente.
    let v = SolicitudCorreccion {
        correcciones_vigentes: 1,
        ..s
    };
    assert_eq!(codigo(comprobar_correccion(&v)), "CORRECCION_VIGENTE");
}

#[test]
fn solo_una_correccion_vigente() {
    for e in ["validado", "entregado"] {
        let s = SolicitudCorreccion {
            correcciones_vigentes: 1,
            retirada_confirmada: true,
            ..sol(e)
        };
        assert_eq!(
            codigo(comprobar_correccion(&s)),
            "CORRECCION_VIGENTE",
            "{e}"
        );
    }
}

#[test]
fn el_motivo_es_obligatorio_con_el_minimo_de_las_omisiones() {
    for m in ["", "    ", "mal", " malo "] {
        let s = SolicitudCorreccion {
            motivo: m,
            ..sol("validado")
        };
        let e = comprobar_correccion(&s).unwrap_err();
        assert_eq!(e.codigo, "VALIDACION", "«{m}»");
        assert!(e.texto.contains(&MIN_MOTIVO.to_string()));
    }
    let justo = SolicitudCorreccion {
        motivo: " lote ",
        ..sol("validado")
    };
    assert_eq!(codigo(comprobar_correccion(&justo)), "VALIDACION");
    let vale = SolicitudCorreccion {
        motivo: "  lotes ",
        ..sol("validado")
    };
    assert!(comprobar_correccion(&vale).is_ok());
}

#[test]
fn codigo_y_notas() {
    let c = codigo_blister("abcd1234-5678-4abc-8def-000000000000");
    assert_eq!(c, "SPD-ABCD1234");
    assert_eq!(codigo_blister("ab-cd"), "SPD-ABCD");
    assert_eq!(nota_corrige(&c), "Corrige al blíster SPD-ABCD1234");
    assert_eq!(
        nota_sustituido(&c),
        "Sustituido por el blíster SPD-ABCD1234"
    );
    let p = problema_sustituido(&c);
    assert!(p.contains("anulada") && p.contains("SPD-ABCD1234") && p.contains("No se imprime"));
    assert!(MARCA_SUSTITUIDO.contains("SUSTITUIDA"));
}

fn datos(nota: Option<&str>) -> serde_json::Value {
    let mut d = json!({
        "farmacia": { "nombre": "Farmacia Inventada", "telefono": "900 000 000" },
        "paciente": { "nombre_completo": "Ana Inventada Prueba", "id_corto": "aaaa1111" },
        "preparacion": { "id_publico": "abcd1234-5678-4abc-8def-000000000000", "caducidad": "2026-11-16" },
        "periodo": { "inicio": "2026-11-03", "fin": "2026-11-09" },
        "prep": { "iniciales": "TI" }, "val": { "iniciales": "FI" },
        "tomas": [{ "fecha": "2026-11-03", "momentoNombre": "Desayuno",
            "medicamentos": [{ "nombre": "Inventadol 10 mg", "unidades": 1, "lote": "L1", "caducidad": "2027-01-31" }] }],
        "aparte": [],
        "unidadesEsperadas": 1,
    });
    if let Some(n) = nota {
        d["correccion"] = json!({ "nota": n });
    }
    d
}

#[test]
fn la_nota_se_anade_al_bloque_del_periodo_y_sale_en_la_etiqueta() {
    let mut p = plantilla_doc07_resumible();
    assert!(anotar_en_plantilla(&mut p, "{{periodo.inicio}}"));
    let b = p
        .bloques
        .iter()
        .find(|b| {
            b.contenido
                .as_deref()
                .is_some_and(|c| c.contains("{{periodo.inicio}}"))
        })
        .unwrap();
    assert!(b
        .contenido
        .as_deref()
        .unwrap()
        .ends_with("\n{{correccion.nota}}"));
    let r = renderizar_etiqueta(&p, &datos(Some("Corrige al blíster SPD-AAAA0000")));
    assert!(r.imprimible, "{:?}", r.problemas);
    assert!(r.html.contains("Corrige al blíster SPD-AAAA0000"));
    // Sin el dato, la nota falta y la etiqueta NO es imprimible (no sale una corrección sin decirlo).
    let sin = renderizar_etiqueta(&p, &datos(None));
    assert!(!sin.imprimible);
    assert!(
        sin.faltan.iter().any(|f| f.contains("correccion.nota")),
        "{:?}",
        sin.faltan
    );
}

#[test]
fn sin_el_bloque_del_ancla_no_se_anota() {
    let mut p = plantilla_doc07_resumible();
    let antes = p.clone();
    assert!(!anotar_en_plantilla(&mut p, "{{no.existe}}"));
    assert_eq!(p, antes, "la plantilla no cambia");
}
