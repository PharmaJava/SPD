//! `finalizarTratamiento` con blísteres ya preparados (procedencia: `tests/clinica-preparacion.test.ts`). Un
//! medicamento suspendido que sigue dentro de un blíster hecho tiene que avisarse: es seguridad del paciente.
use super::*;
use crate::clinica::tratamientos::finalizar_tratamiento;

#[test]
fn finalizar_tratamiento_devuelve_los_blisteres_preparados_que_aun_contienen_el_medicamento() {
    let t = montar_f();
    let p = preparada(&t); // blíster preparado 3-9 nov con metformina y enalapril
    let r = ok(finalizar_tratamiento(
        &t,
        1.0,
        Some("Suspendido por el médico"),
    ));
    let af = r.blisteres_afectados.clone().unwrap_or_default();
    assert_eq!(af.len(), 1);
    assert_eq!(af[0]["estado"], "preparado");
    assert_eq!(af[0]["fechaFin"], "2026-11-09");
    let id_publico: String =
        t.bd.query_row(
            "SELECT id_publico FROM preparacion WHERE id = ?",
            [p.id],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(af[0]["idPublico"], id_publico.as_str());
    assert!(r
        .avisos
        .unwrap_or_default()
        .iter()
        .any(|a| a.contains("todavía contiene este medicamento")));
    // un tratamiento que no está en ningún blíster activo no avisa de nada
    t.bd.exec("INSERT INTO tratamiento(id, paciente_id, principio_activo, emblistable) VALUES (7,1,'Otro',1)")
        .unwrap();
    let sin = ok(finalizar_tratamiento(&t, 7.0, Some("Fin")));
    assert_eq!(sin.blisteres_afectados.unwrap_or_default().len(), 0);
}

#[test]
fn finalizar_tratamiento_la_medicacion_aparte_tambien_cuenta_como_contenida_en_el_blister() {
    let t = montar_f();
    t.bd.exec("INSERT INTO tratamiento(id, paciente_id, principio_activo, dosis_texto, emblistable, motivo_no_emblistable) VALUES (3,1,'Insulina','100 UI',0,'nevera')")
        .unwrap();
    pauta_simple(&t, 3, &[(1, 1.0)]);
    preparada(&t);
    let r = ok(finalizar_tratamiento(&t, 3.0, Some("Fin")));
    assert_eq!(r.blisteres_afectados.unwrap_or_default().len(), 1);
}
