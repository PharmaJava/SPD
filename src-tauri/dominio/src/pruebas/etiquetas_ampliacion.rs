//! Traducción de `tests/etiquetas-ampliacion.test.ts` (mismas aserciones; una prueba por cada `test(...)`).

use regex::Regex;
use serde_json::{json, Value};

use crate::etiquetas::*;

fn plantilla() -> Plantilla {
    plantilla_doc07_resumible()
}

/// `conTabla(cambios, raiz)`: aplica cambios al bloque `tabla_tomas` y a la raíz de la plantilla.
fn con_tabla(cambios: impl FnOnce(&mut Bloque), raiz: impl FnOnce(&mut Plantilla)) -> Plantilla {
    let mut p = plantilla();
    let b = p
        .bloques
        .iter_mut()
        .find(|x| x.tipo == TipoBloque::TablaTomas)
        .unwrap();
    cambios(b);
    raiz(&mut p);
    p
}

fn dia(n: u32) -> String {
    format!("2026-11-{n:02}")
}

#[derive(Default, Clone, Copy)]
struct Opc {
    alendronato: bool,
    sin_descripcion: bool,
}

/// n días, 2 tomas al día; metformina 1 ud por toma (2 al día), con dos lotes; alendronato opcional.
fn tomas(n: u32, opc: Opc) -> Vec<TomaEntrada> {
    let mut r = Vec::new();
    for d in 1..=n {
        for m in ["Desayuno", "Cena"] {
            let mut meds = vec![MedicamentoToma {
                nombre: "Metformina 850 mg".into(),
                unidades: 1.0,
                lote: if d <= 7 { "L1" } else { "L2" }.into(),
                caducidad: if d <= 7 { "2028-05" } else { "2027-11" }.into(),
                descripcion: if opc.sin_descripcion {
                    None
                } else {
                    Some("Comprimido blanco, redondo".into())
                },
            }];
            if opc.alendronato && m == "Desayuno" {
                meds.push(MedicamentoToma {
                    nombre: "Alendronato 70 mg".into(),
                    unidades: 0.25,
                    lote: "A9".into(),
                    caducidad: "2027-03".into(),
                    descripcion: None,
                });
            }
            r.push(TomaEntrada {
                fecha: dia(d),
                momento_nombre: m.into(),
                medicamentos: meds,
            });
        }
    }
    r
}

fn t_(n: u32) -> Vec<TomaEntrada> {
    tomas(n, Opc::default())
}
fn t_alen(n: u32) -> Vec<TomaEntrada> {
    tomas(
        n,
        Opc {
            alendronato: true,
            ..Opc::default()
        },
    )
}
fn t_sin_desc(n: u32) -> Vec<TomaEntrada> {
    tomas(
        n,
        Opc {
            sin_descripcion: true,
            ..Opc::default()
        },
    )
}

fn datos(t: &[TomaEntrada], extra: &[(&str, Value)]) -> Value {
    let mut d = json!({
        "farmacia": { "nombre": "Farmacia Ñandú", "telefono": "954 000 000" },
        "paciente": { "nombre_completo": "María Peña Núñez" },
        "preparacion": { "id_publico": "SPD-8F3K", "caducidad": "2026-12-01" },
        "periodo": { "inicio": "2026-11-01", "fin": "2026-11-14" },
        "prep": { "iniciales": "AB" }, "val": { "iniciales": "CD" },
        "tomas": serde_json::to_value(t).unwrap(), "aparte": [],
        // Lo que espera la pauta (como lo pasa el servicio); las pruebas que lo quieren distinto lo cambian.
        "unidadesEsperadas": unidades_en_tomas(t),
    });
    for (k, v) in extra {
        d[*k] = v.clone();
    }
    d
}

fn esperadas(n: f64) -> [(&'static str, Value); 1] {
    [("unidadesEsperadas", json!(n))]
}

fn v(p: &Plantilla) -> Value {
    serde_json::to_value(p).unwrap()
}

fn re(patron: &str) -> Regex {
    Regex::new(patron).unwrap()
}

fn algun(lista: &[String], patron: &str) -> bool {
    let r = re(patron);
    lista.iter().any(|x| r.is_match(x))
}

// ───────────────────────── (a) unidades esperadas ─────────────────────────

#[test]
fn a_unidades_esperadas_que_coincide_imprimible() {
    let r = renderizar_etiqueta(&plantilla(), &datos(&t_(3), &esperadas(6.0)));
    assert!(r.imprimible, "{}", r.problemas.join("|"));
}

#[test]
fn a_faltan_unidades_no_imprimible_y_lo_dice() {
    let r = renderizar_etiqueta(&plantilla(), &datos(&t_(3)[..5], &esperadas(6.0)));
    assert!(!r.imprimible);
    assert!(r
        .problemas
        .iter()
        .any(|p| p.contains("faltan tomas") && p.contains('5') && p.contains('6')));
}

#[test]
fn a_sobran_unidades_no_imprimible() {
    let r = renderizar_etiqueta(&plantilla(), &datos(&t_(3), &esperadas(5.0)));
    assert!(!r.imprimible);
    assert!(algun(&r.problemas, "sobran tomas"));
}

/// Cambiado en la migración (seguridad del paciente): en el TS, sin `unidadesEsperadas` la etiqueta era imprimible
/// sin comprobar que llevara todas las tomas («retrocompatible»). Ahora no se puede comprobar → no es imprimible.
#[test]
fn a_sin_unidades_esperadas_no_es_imprimible() {
    let mut d = datos(&t_(3)[..5], &[]);
    d.as_object_mut().unwrap().remove("unidadesEsperadas");
    let r = renderizar_etiqueta(&plantilla(), &d);
    assert!(!r.imprimible);
    assert!(algun(
        &r.problemas,
        "no se puede comprobar que la etiqueta lleve todas las tomas"
    ));
}

#[test]
fn a_unidades_esperadas_invalido_bloquea_nan_negativo_texto() {
    // NaN e Infinity no existen en JSON: por el puente IPC llegan como null (JSON.stringify), que es lo que
    // aquí se prueba en su lugar (json!(f64::NAN) == null).
    for valor in [
        json!(f64::NAN),
        json!(-1),
        json!("6"),
        Value::Null,
        json!(f64::INFINITY),
    ] {
        let r = renderizar_etiqueta(
            &plantilla(),
            &datos(&t_(3), &[("unidadesEsperadas", valor.clone())]),
        );
        assert!(!r.imprimible, "{valor}");
        assert!(
            r.problemas.iter().any(|p| p.contains("unidadesEsperadas")),
            "{valor}"
        );
    }
}

#[test]
fn a_fracciones_0_1_mas_0_2_cuadra_con_0_3() {
    let t = vec![TomaEntrada {
        fecha: dia(1),
        momento_nombre: "Desayuno".into(),
        medicamentos: vec![
            MedicamentoToma {
                nombre: "X".into(),
                unidades: 0.1,
                lote: "L".into(),
                caducidad: "2027-01".into(),
                descripcion: None,
            },
            MedicamentoToma {
                nombre: "Y".into(),
                unidades: 0.2,
                lote: "L".into(),
                caducidad: "2027-01".into(),
                descripcion: None,
            },
        ],
    }];
    assert!(renderizar_etiqueta(&plantilla(), &datos(&t, &esperadas(0.3))).imprimible);
    assert!(!renderizar_etiqueta(&plantilla(), &datos(&t, &esperadas(0.35))).imprimible);
}

#[test]
fn a_plantilla_sin_bloque_de_tomas_no_puede_comprobar_lo_esperado_bloquea() {
    let mut p = plantilla();
    p.bloques.retain(|b| b.tipo != TipoBloque::TablaTomas);
    let r = renderizar_etiqueta(&p, &datos(&t_(3), &esperadas(6.0)));
    assert!(!r.imprimible);
    assert!(algun(&r.problemas, "no tiene bloque de tomas"));
}

#[test]
fn a_tambien_en_modo_resumen_se_comprueba_lo_esperado() {
    let ok = renderizar_etiqueta(&plantilla(), &datos(&t_(14), &esperadas(28.0)));
    assert_eq!(ok.modo, Some(ModoEtiqueta::Resumen));
    assert!(ok.imprimible, "{}", ok.problemas.join("|"));
    let mal = renderizar_etiqueta(&plantilla(), &datos(&t_(14)[..27], &esperadas(28.0)));
    assert_eq!(mal.modo, Some(ModoEtiqueta::Resumen));
    assert!(!mal.imprimible);
}

#[test]
fn a_en_plancha_una_etiqueta_con_tomas_ausentes_bloquea_toda_la_tanda() {
    let mut p = plantilla();
    p.pagina = Pagina {
        ancho_mm: 99.1,
        alto_mm: 38.1,
        orientacion: None,
    };
    p.bloques = vec![Bloque {
        modo: Some(ModoTabla::Auto),
        columnas: Some(vec!["medicamento".into()]),
        ..Bloque::nuevo(TipoBloque::TablaTomas, 0.0, 0.0, 90.0, 30.0)
    }];
    let plancha = Plancha {
        filas: 7.0,
        columnas: 2.0,
        ancho_etiqueta_mm: 99.1,
        alto_etiqueta_mm: 38.1,
        margen_sup_mm: 15.1,
        margen_izq_mm: 4.65,
        paso_h_mm: 101.6,
        paso_v_mm: 38.1,
        primera_libre: None,
    };
    let ok = renderizar_plancha(&p, &[datos(&t_(1), &esperadas(2.0))], &plancha);
    assert!(ok.imprimible, "{}", ok.problemas.join("|"));
    let mal = renderizar_plancha(
        &p,
        &[
            datos(&t_(1), &esperadas(2.0)),
            datos(&t_(1), &esperadas(3.0)),
        ],
        &plancha,
    );
    assert!(!mal.imprimible);
    assert!(mal.problemas.iter().any(|x| x.starts_with("Etiqueta 2")));
}

// ───────────────────────── (b) elegir modo + resumen ─────────────────────────

#[test]
fn b_elegir_modo_etiqueta_3_dias_caben_en_tabla_completa() {
    let d = elegir_modo_etiqueta(&plantilla(), &t_(3));
    assert_eq!(d.modo, ModoEtiqueta::Completa);
    assert!(d.cabe);
}

#[test]
fn b_elegir_modo_etiqueta_14_dias_pasan_a_resumen_y_el_resumen_cabe() {
    let d = elegir_modo_etiqueta(&plantilla(), &t_alen(14));
    assert_eq!(d.modo, ModoEtiqueta::Resumen);
    assert!(!d.cabe_completa);
    assert!(d.cabe_resumen);
    assert!(d.cabe);
    assert!(!d.sin_codigo);
}

#[test]
fn b_la_plantilla_de_docs_07_con_modo_auto_14_dias_son_imprimibles_con_qr() {
    let r = renderizar_etiqueta(&plantilla(), &datos(&t_alen(14), &esperadas(28.0 + 3.5)));
    assert_eq!(r.modo, Some(ModoEtiqueta::Resumen));
    assert!(r.imprimible, "{}", r.problemas.join("|"));
    assert!(r
        .html
        .contains("data-codigo=\"SPD-8F3K\" data-simbologia=\"qrcode\""));
    assert!(r.html.contains("RESUMEN DEL PERIODO"));
}

#[test]
fn b_sin_modo_historico_la_misma_plantilla_no_admite_14_dias_y_no_recorta() {
    let p = con_tabla(|b| b.modo = None, |_| {});
    let r = renderizar_etiqueta(&p, &datos(&t_(14), &[]));
    assert_eq!(r.modo, Some(ModoEtiqueta::Completa));
    assert!(!r.cabe);
    assert!(!r.imprimible);
}

#[test]
fn b_el_resumen_lleva_todos_los_lotes_con_su_caducidad() {
    let r = renderizar_etiqueta(&plantilla(), &datos(&t_(14), &[]));
    assert!(r
        .html
        .contains("Metformina 850 mg — 2 al día — lotes: L1 (cad 05/2028), L2 (cad 11/2027)"));
}

#[test]
fn b_un_mismo_lote_con_otra_caducidad_es_otro_par_no_se_fusiona() {
    let mut t = t_(14);
    t[27].medicamentos[0].lote = "L1".into();
    t[27].medicamentos[0].caducidad = "2026-12".into();
    let g = &resumir_tomas(&filas_tabla_tomas(&t))[0];
    assert_eq!(
        g.lotes
            .iter()
            .map(|l| format!("{}/{}", l.lote, l.caducidad))
            .collect::<Vec<_>>(),
        vec!["L1/2028-05", "L2/2027-11", "L1/2026-12"]
    );
    let r = renderizar_etiqueta(&plantilla(), &datos(&t, &[]));
    assert!(r
        .html
        .contains("L1 (cad 05/2028), L2 (cad 11/2027), L1 (cad 12/2026)"));
}

#[test]
fn b_la_descripcion_fisica_va_en_el_resumen_y_si_falta_se_dice() {
    let r = renderizar_etiqueta(&plantilla(), &datos(&t_alen(14), &[]));
    assert!(r.html.contains("Comprimido blanco, redondo"));
    assert!(re(&format!(
        "Alendronato 70 mg — [^<]*— {TEXTO_SIN_DESCRIPCION}"
    ))
    .is_match(&r.html));
    assert!(r.avisos.iter().any(|a| a.contains("Alendronato")));
}

#[test]
fn b_pauta_variable_no_inventa_un_al_dia() {
    let mut t = t_(14);
    t[0].medicamentos[0].unidades = 2.0;
    let g = &resumir_tomas(&filas_tabla_tomas(&t))[0];
    assert_eq!(g.por_dia, None);
    assert_eq!(g.dias, 14);
    assert_eq!(g.unidades_totales, 29.0);
    let r = renderizar_etiqueta(&plantilla(), &datos(&t, &[]));
    assert!(r.html.contains("29 en 14 días (pauta variable)"));
}

#[test]
fn b_lote_o_caducidad_ausentes_en_el_resumen_marca_y_no_imprimible() {
    let mut t = t_(14);
    t[3].medicamentos[0].lote = String::new();
    let r = renderizar_etiqueta(&plantilla(), &datos(&t, &[]));
    assert!(!r.imprimible);
    assert!(r.html.contains("⟦lote⟧"));
    assert!(r.faltan.iter().any(|f| f.contains("lote_caducidad")));
}

#[test]
fn b_resumen_sin_bloque_codigo_bloquea() {
    let mut p = plantilla();
    p.bloques.retain(|b| b.tipo != TipoBloque::Codigo);
    assert!(elegir_modo_etiqueta(&p, &t_(14)).sin_codigo);
    let r = renderizar_etiqueta(&p, &datos(&t_(14), &[]));
    assert!(!r.imprimible);
    assert!(algun(&r.problemas, "codigo"));
    // con 1 día no hace falta resumen ni código
    assert!(renderizar_etiqueta(&p, &datos(&t_(1), &[])).imprimible);
}

#[test]
fn b_nunca_recorta_si_ni_el_resumen_cabe_cabe_false_y_no_imprimible() {
    let p = con_tabla(|b| b.h = 6.0, |_| {});
    let d = elegir_modo_etiqueta(&p, &t_alen(14));
    assert_eq!(d.modo, ModoEtiqueta::Resumen);
    assert!(!d.cabe);
    let r = renderizar_etiqueta(&p, &datos(&t_alen(14), &[]));
    assert!(!r.imprimible);
    assert!(r.html.contains("nocabe"));
    assert!(
        r.html.contains("L2 (cad 11/2027)"),
        "el texto sigue completo aunque no quepa"
    );
}

#[test]
fn b_modo_resumen_forzado_y_tipo_resumen_periodo_aunque_la_tabla_quepa() {
    let forzado = renderizar_etiqueta(
        &con_tabla(|b| b.modo = Some(ModoTabla::Resumen), |_| {}),
        &datos(&t_(2), &[]),
    );
    assert_eq!(forzado.modo, Some(ModoEtiqueta::Resumen));
    let p = con_tabla(
        |b| {
            b.modo = None;
            b.tipo = TipoBloque::ResumenPeriodo;
        },
        |_| {},
    );
    assert_eq!(validar_plantilla(&v(&p)), Vec::<String>::new());
    assert_eq!(
        renderizar_etiqueta(&p, &datos(&t_(2), &[])).modo,
        Some(ModoEtiqueta::Resumen)
    );
}

#[test]
fn b_elegir_modo_etiqueta_sin_bloque_de_tomas_no_puede_imprimir() {
    let mut p = plantilla();
    p.bloques.retain(|b| b.tipo == TipoBloque::Texto);
    let d = elegir_modo_etiqueta(&p, &t_(1));
    assert!(!d.cabe);
    assert!(d.motivo.contains("bloque de tomas"));
}

#[test]
fn b_el_nombre_del_medicamento_se_escapa_en_el_resumen() {
    let mut t = t_(14);
    for x in &mut t {
        x.medicamentos[0].nombre = "Evil <img src=x onerror=1>".into();
    }
    let r = renderizar_etiqueta(&plantilla(), &datos(&t, &[]));
    assert!(!r.html.contains("<img"));
    assert!(r.html.contains("&lt;img"));
}

#[test]
fn b_resumir_tomas_unidades_totales_y_dias_de_cada_medicamento() {
    let gs = resumir_tomas(&filas_tabla_tomas(&t_alen(14)));
    assert_eq!(
        gs.iter()
            .map(|g| g.medicamento.as_str())
            .collect::<Vec<_>>(),
        vec!["Metformina 850 mg", "Alendronato 70 mg"]
    );
    assert_eq!(gs[0].unidades_totales, 28.0);
    assert_eq!(gs[1].unidades_totales, 3.5);
    assert_eq!(gs[1].por_dia, Some(0.25));
    assert_eq!(gs[1].dias, 14);
}

#[test]
fn b_validar_plantilla_modo_desconocido_o_en_un_bloque_que_no_es_de_tomas() {
    let mut p = v(&plantilla());
    p["bloques"][2]["modo"] = json!("raro");
    assert!(validar_plantilla(&p)
        .iter()
        .any(|e| e.contains("modo desconocido")));
    let mut q = plantilla();
    q.bloques[0].modo = Some(ModoTabla::Auto);
    assert!(validar_plantilla(&v(&q))
        .iter()
        .any(|e| e.contains("sólo es válido en tabla_tomas")));
}

// ───────────────────────── (c) descripción física ─────────────────────────

#[test]
fn c_filas_tabla_tomas_conserva_la_descripcion_y_no_inventa_la_clave_si_falta() {
    let f = filas_tabla_tomas(&t_alen(1));
    assert_eq!(
        f[0].descripcion.as_deref(),
        Some("Comprimido blanco, redondo")
    );
    assert!(f[1].descripcion.is_none());
    let g = filas_tabla_tomas(&[TomaEntrada {
        fecha: dia(1),
        momento_nombre: "D".into(),
        medicamentos: vec![MedicamentoToma {
            nombre: "A".into(),
            unidades: 1.0,
            lote: "l".into(),
            caducidad: "2027-01".into(),
            descripcion: Some("   ".into()),
        }],
    }]);
    assert!(g[0].descripcion.is_none());
    assert!(serde_json::to_value(&g[0])
        .unwrap()
        .get("descripcion")
        .is_none());
}

#[test]
fn c_la_columna_descripcion_se_imprime_en_la_tabla_completa() {
    let r = renderizar_etiqueta(&plantilla(), &datos(&t_(2), &[]));
    assert_eq!(r.modo, Some(ModoEtiqueta::Completa));
    assert!(r.html.contains("<td>Comprimido blanco, redondo</td>"));
}

#[test]
fn c_sin_ninguna_descripcion_y_sin_exigirla_la_columna_no_sale_se_avisa_y_no_bloquea() {
    let r = renderizar_etiqueta(&plantilla(), &datos(&t_sin_desc(2), &[]));
    assert!(r.imprimible);
    assert!(!r.html.contains(TEXTO_SIN_DESCRIPCION));
    assert!(r.avisos.iter().any(|a| a.contains("Metformina")));
}

#[test]
fn c_exigir_descripcion_en_el_bloque_la_ausencia_es_dato_faltante_y_bloquea() {
    let r = renderizar_etiqueta(
        &con_tabla(|b| b.exigir_descripcion = Some(true), |_| {}),
        &datos(&t_sin_desc(2), &[]),
    );
    assert!(!r.imprimible);
    assert!(r.faltan.iter().any(|f| f.ends_with(".descripcion")));
    assert!(r.html.contains("⟦descripcion⟧"));
}

#[test]
fn c_exigir_descripcion_en_la_plantilla_entera_y_tambien_en_el_resumen() {
    let p = con_tabla(|_| {}, |p| p.exigir_descripcion = Some(true));
    assert!(!renderizar_etiqueta(&p, &datos(&t_sin_desc(14), &[])).imprimible);
    assert!(renderizar_etiqueta(&p, &datos(&t_(14), &[])).imprimible);
}

#[test]
fn c_exigir_descripcion_solo_importa_si_la_plantilla_incluye_la_columna() {
    let p = con_tabla(
        |b| {
            b.columnas = Some(vec!["medicamento".into(), "lote_caducidad".into()]);
            b.exigir_descripcion = Some(true);
        },
        |_| {},
    );
    let r = renderizar_etiqueta(&p, &datos(&t_sin_desc(2), &[]));
    assert!(r.imprimible, "{}", r.problemas.join("|"));
    assert_eq!(r.avisos, Vec::<String>::new());
}

#[test]
fn c_mezcla_con_y_sin_descripcion_sin_descripcion_fisica_sin_bloquear() {
    let r = renderizar_etiqueta(&plantilla(), &datos(&t_alen(2), &[]));
    assert!(r.imprimible);
    assert!(r
        .html
        .contains(&format!("<td>{TEXTO_SIN_DESCRIPCION}</td>")));
}

#[test]
fn c_la_descripcion_se_escapa() {
    let mut t = t_(1);
    t[0].medicamentos[0].descripcion = Some("<b>x</b>".into());
    let r = renderizar_etiqueta(&plantilla(), &datos(&t, &[]));
    assert!(!r.html.contains("<b>x</b>"));
}

#[test]
fn c_exigir_descripcion_de_tipo_incorrecto_no_valida() {
    let mut p = v(&plantilla());
    p["bloques"][2]["exigirDescripcion"] = json!("sí");
    assert!(validar_plantilla(&p)
        .iter()
        .any(|e| e.contains("exigirDescripcion")));
    let mut q = v(&plantilla());
    q["exigirDescripcion"] = json!(1);
    assert!(validar_plantilla(&q)
        .iter()
        .any(|e| e.contains("exigirDescripcion")));
}

// ───────────────────────── (d) formato español ─────────────────────────

#[test]
fn d_formatear_fecha_es() {
    assert_eq!(formatear_fecha_es("2026-11-02"), "02/11/2026");
    assert_eq!(formatear_fecha_es("2027-05"), "05/2027");
    assert_eq!(formatear_fecha_es("2026-13-45"), "2026-13-45");
    assert_eq!(formatear_fecha_es("2027-13"), "2027-13");
    assert_eq!(formatear_fecha_es("Lote 2027-05"), "Lote 2027-05");
    assert_eq!(formatear_fecha_es("mañana"), "mañana");
}

#[test]
fn d_formatear_numero_es_y_formatear_unidades() {
    assert_eq!(formatear_numero_es(0.25), "0,25");
    assert_eq!(formatear_numero_es(0.1 + 0.2), "0,3");
    assert_eq!(formatear_unidades(2.0), "2");
    assert_eq!(formatear_unidades(0.25), "0,25 (¼)");
    assert_eq!(formatear_unidades(0.5), "0,5 (½)");
    assert_eq!(formatear_unidades(0.75), "0,75 (¾)");
    assert_eq!(formatear_unidades(1.5), "1,5 (1½)");
    assert_eq!(formatear_unidades(0.3), "0,3");
    assert_eq!(formatear_unidades(f64::NAN), "NaN");
}

#[test]
fn d_etiqueta_con_formato_es_0_25_y_fechas_dd_mm_aaaa() {
    let r = renderizar_etiqueta(&plantilla(), &datos(&t_alen(1), &[]));
    assert!(r.html.contains("×0,25 (¼)"));
    assert!(!r.html.contains("×0.25"));
    assert!(r.html.contains("<td>01/11/2026</td>"));
    assert!(r.html.contains("Cad 03/2027"));
    assert!(r
        .html
        .contains("Del 01/11/2026 al 14/11/2026 · Caduca 01/12/2026"));
}

#[test]
fn d_el_codigo_qr_conserva_el_valor_original() {
    let mut p = plantilla();
    p.bloques
        .iter_mut()
        .find(|b| b.tipo == TipoBloque::Codigo)
        .unwrap()
        .contenido = Some("{{preparacion.caducidad}}".into());
    let r = renderizar_etiqueta(&p, &datos(&t_(1), &[]));
    assert!(r.html.contains("data-codigo=\"2026-12-01\""));
    let entrada = datos(&t_(1), &[]);
    renderizar_etiqueta(&plantilla(), &entrada);
    assert_eq!(entrada["periodo"]["inicio"], "2026-11-01");
}

#[test]
fn d_sin_formato_es_historico_todo_se_imprime_como_antes() {
    let mut p = plantilla();
    p.formato_es = None;
    let r = renderizar_etiqueta(&p, &datos(&t_alen(1), &[]));
    assert!(r.html.contains("×0.25"));
    assert!(r.html.contains("2026-11-01"));
    assert!(r.html.contains("Cad 2027-03"));
}

#[test]
fn d_formato_es_no_espanoliza_un_dato_raro() {
    let mut t = t_(1);
    t[0].fecha = "2026-13-45".into();
    assert!(renderizar_etiqueta(&plantilla(), &datos(&t, &[]))
        .html
        .contains("2026-13-45"));
}

#[test]
fn d_formato_es_de_tipo_incorrecto_no_valida() {
    let mut p = v(&plantilla());
    p["formato_es"] = json!("si");
    assert!(validar_plantilla(&p)
        .iter()
        .any(|e| e.contains("formato_es")));
}

#[test]
fn d_la_plantilla_de_partida_es_valida() {
    assert_eq!(
        validar_plantilla(&v(&plantilla_doc07_resumible())),
        Vec::<String>::new()
    );
}

// ───────────────────────── documentación ─────────────────────────

#[test]
fn docs_07_documenta_la_etiqueta_resumida() {
    // Se incluye al compilar: la prueba sigue sin leer disco en tiempo de ejecución.
    let doc = include_str!("../../../../docs/07-etiquetas-e-impresion.md");
    assert!(doc.contains("Etiqueta resumida"));
    assert!(doc.contains("elegirModoEtiqueta"));
    assert!(doc.contains("unidadesEsperadas"));
    assert!(doc.contains("exigirDescripcion"));
}
