//! Blísteres hechos que ya no coinciden con el tratamiento de hoy (docs/04 §4.6): se ven hasta que se corrigen, no hasta
//! que alguien pulsa «Entendido». Datos inventados.
use serde_json::json;

use super::*;
use crate::clinica::afectados::{blisteres_afectados, listar_blisteres_afectados};
use crate::clinica::tratamientos::{finalizar_tratamiento, guardar_pauta, guardar_tratamiento};
use crate::contrato::{BlisterAfectadoDto, EntregaEntrada, PautaDto, TratamientoDto};
use crate::contrato::{OpcionesCorreccion, RelacionRecoge, TratamientoEntrada};
use crate::preparacion::{correccion, entrega};

fn nueva_pauta(t: &ContextoPruebas, trat: i64, desde: &str, extra: Value) -> TratamientoDto {
    let mut v = json!({ "vigenteDesde": desde, "patron": "diario", "origen": "receta", "dosis": [{ "momentoId": 1, "unidades": 1 }] });
    for (k, x) in extra.as_object().unwrap() {
        v[k] = x.clone();
    }
    let p: PautaDto = serde_json::from_value(v).unwrap();
    ok(guardar_pauta(t, trat as f64, &p))
}
fn nuevo(t: &ContextoPruebas, emblistable: bool) -> TratamientoDto {
    let e: TratamientoEntrada = serde_json::from_value(json!({ "pacienteId": 1, "principioActivo": "Ibuprofeno", "dosisTexto": "600 mg",
        "emblistable": emblistable, "motivoNoEmblistable": if emblistable { Value::Null } else { json!("es un sobre") } }))
    .unwrap();
    ok(guardar_tratamiento(t, &e))
}
fn dos() -> Value {
    json!({ "dosis": [{ "momentoId": 1, "unidades": 2 }] })
}
fn ver(t: &ContextoPruebas) -> Vec<BlisterAfectadoDto> {
    ok(listar_blisteres_afectados(t, Some(1.0)))
}
fn textos_de(l: &[BlisterAfectadoDto]) -> Vec<&str> {
    l.iter()
        .flat_map(|b| b.desajustes.iter().map(|d| d.texto.as_str()))
        .collect()
}
fn entregada(t: &ContextoPruebas) -> PreparacionDto {
    let p = validada(t);
    ok(entrega::registrar_entrega(
        t,
        p.id as f64,
        Some(&EntregaEntrada {
            entregado_a: "Ana López Pérez".into(),
            contacto_id: None,
            observaciones: None,
            relacion: Some(RelacionRecoge::Paciente),
            documento: Some("12345678Z".into()),
            documento_extranjero: None,
            firma_png: None,
            confirmar_no_autorizado: None,
        }),
    ))
}

#[test]
fn el_blister_entregado_con_la_pauta_anterior_se_ve_hasta_que_se_corrige() {
    let t = montar_f();
    let p = entregada(&t); // 3 a 9 de noviembre
    assert!(ver(&t).is_empty(), "recién hecho coincide: {:?}", ver(&t));
    let r = nueva_pauta(&t, 2, "2026-11-05", dos());
    let af = r.blisteres_afectados.unwrap();
    assert_eq!(af.len(), 1);
    assert_eq!(af[0].preparacion_id, p.id);
    assert!(r.avisos.unwrap().iter().any(|a| a.contains(
        "contiene la pauta anterior de Enalapril 10 mg del jue 05/11/2026 al lun 09/11/2026"
    ) && a.contains("(entregado)")));

    assert!(af[0].que_hacer.starts_with("Corrígelo"));

    // Nadie lo ha marcado en ninguna parte: sigue ahí al volver a preguntar.
    let l = ver(&t);
    assert_eq!(l, af);
    assert_eq!(
        (l[0].estado.as_str(), l[0].paciente.as_str()),
        ("entregado", "Ana López Pérez")
    );
    // Se corrige: el original queda anulado y el nuevo se hace con la pauta de hoy.
    let c = ok(correccion::corregir_preparacion(
        &t,
        p.id as f64,
        Some(&OpcionesCorreccion {
            motivo: "Cambio de pauta de enalapril".into(),
            confirmar_retirada: Some(true),
        }),
    ));
    ok(ciclo::marcar_preparada(&t, c.id as f64));
    assert!(ver(&t).is_empty(), "{:?}", ver(&t));
}

#[test]
fn un_blister_empezado_no_se_corrige_se_anula_y_se_hace_otro_desde_hoy() {
    let t = montar_f();
    let p = entregada(&t);
    nueva_pauta(&t, 2, "2026-11-05", dos());
    mover_reloj(&t, "2026-11-06T09:00:00Z");
    let l = ver(&t);
    assert_eq!(
        textos_de(&l),
        ["contiene la pauta anterior de Enalapril 10 mg del vie 06/11/2026 al lun 09/11/2026"]
    );
    assert!(l[0].que_hacer.contains("anúlalo y prepara otro desde hoy"));
    // Por eso no se manda a «Corregir»: el programa no prepara para días pasados.
    let e = ko(correccion::corregir_preparacion(
        &t,
        p.id as f64,
        Some(&OpcionesCorreccion {
            motivo: "Cambio de pauta de enalapril".into(),
            confirmar_retirada: Some(true),
        }),
    ));
    assert_eq!(e.codigo, "BLOQUEOS");
    ok(ciclo::anular_preparacion(
        &t,
        p.id as f64,
        "Cambio de pauta: retirado",
    ));
    assert!(ver(&t).is_empty());
    let mut nuevo = con("2026-11-06", 7.0);
    nuevo.evaluacion.fecha_preparacion = "2026-11-06".into();
    let b = prep_con(&t, &nuevo);
    ok(ciclo::marcar_preparada(&t, b.id as f64));
    assert!(ver(&t).is_empty(), "{:?}", ver(&t));
}

#[test]
fn deja_de_verse_al_acabarse_el_blister_o_al_volver_a_la_pauta_que_llevaba() {
    let t = montar_f();
    entregada(&t);
    nueva_pauta(&t, 2, "2026-11-05", dos());
    mover_reloj(&t, "2026-11-09T09:00:00Z");
    assert_eq!(ver(&t).len(), 1, "el último día todavía cuenta");
    mover_reloj(&t, "2026-11-10T09:00:00Z");
    assert!(ver(&t).is_empty());
    mover_reloj(&t, "2026-11-05T09:00:00Z");
    nueva_pauta(
        &t,
        2,
        "2026-11-05",
        json!({ "origen": "correccion", "origenDetalle": "No se cambió: era de otro paciente" }),
    );
    assert!(ver(&t).is_empty(), "{:?}", ver(&t));
}

#[test]
fn anadir_un_medicamento_nuevo_avisa_si_hay_blisteres_que_cubren_hoy_o_despues() {
    let t = montar_f();
    entregada(&t);
    let n = nuevo(&t, true);
    assert_eq!(n.blisteres_afectados.as_ref().map(Vec::len), Some(1));
    assert!(n.avisos.unwrap()[0].contains("NO lleva Ibuprofeno 600 mg, que todavía no tiene pauta"));
    let r = nueva_pauta(&t, n.id, "2026-11-04", json!({}));
    assert!(r
        .avisos
        .unwrap()
        .iter()
        .any(|a| a.contains("NO lleva Ibuprofeno 600 mg, que toca desde el mié 04/11/2026")));
    assert_eq!(ver(&t).len(), 1);
    // Empieza cuando el blíster ya se ha acabado: no le falta nada.
    let r = nueva_pauta(&t, n.id, "2026-11-10", json!({}));
    let r2 = r.blisteres_afectados.unwrap();
    assert_eq!(textos_de(&r2).len(), 1, "del 4 al 9 sigue faltando");
    ok(finalizar_tratamiento(&t, n.id as f64, Some("Error")));
    let otro = nuevo(&t, true);
    let r = nueva_pauta(&t, otro.id, "2026-11-10", json!({}));
    assert!(r.blisteres_afectados.unwrap().is_empty());
    assert!(ver(&t).is_empty());
}

#[test]
fn sin_blisteres_hechos_anadir_no_avisa_de_nada() {
    let t = montar_f();
    prep(&t); // un borrador todavía no es un blíster hecho
    let n = nuevo(&t, true);
    assert_eq!(n.blisteres_afectados, Some(vec![]));
    assert_eq!(n.avisos, Some(vec![]));
}

#[test]
fn lo_que_va_aparte_y_se_anade_despues_falta_en_la_etiqueta_y_en_la_hoja() {
    let t = montar_f();
    entregada(&t);
    let n = nuevo(&t, false);
    assert!(n.avisos.unwrap()[0]
        .contains("no dice en su etiqueta ni en su hoja que toma Ibuprofeno 600 mg"));
}

#[test]
fn finalizar_sigue_a_la_vista_mientras_el_blister_lo_lleve() {
    let t = montar_f();
    entregada(&t);
    ok(finalizar_tratamiento(
        &t,
        2.0,
        Some("Suspendido por el médico"),
    ));
    let l = ver(&t);
    assert_eq!(
        textos_de(&l),
        ["todavía contiene este medicamento, ya finalizado: Enalapril 10 mg"]
    );
}

#[test]
fn la_lista_de_todos_es_de_los_pacientes_activos_y_dice_de_quien_es() {
    let t = montar_f();
    entregada(&t);
    nueva_pauta(&t, 2, "2026-11-05", dos());
    let todos = |t: &ContextoPruebas| ok(blisteres_afectados(&t.bd, "2026-11-02", None));
    let l = todos(&t);
    assert_eq!(
        (l.len(), l[0].paciente_id, l[0].paciente.as_str()),
        (1, 1, "Ana López Pérez")
    );
    t.bd.exec("UPDATE paciente SET estado = 'pausado' WHERE id = 1")
        .unwrap();
    assert!(todos(&t).is_empty());
    assert_eq!(ver(&t).len(), 1, "en su ficha se sigue viendo");
    // Sin sesión no se dice nada de nadie.
    t.cambiar_usuario(None);
    assert_eq!(
        ko(listar_blisteres_afectados(&t, None)).codigo,
        "SIN_SESION"
    );
}
