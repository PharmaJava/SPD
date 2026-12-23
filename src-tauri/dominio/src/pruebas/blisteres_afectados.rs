//! Blísteres ya hechos que un cambio de tratamiento deja mal.
use serde_json::{json, Value};

use crate::blisteres_afectados::*;
use crate::tipos::Pauta;

fn b(id: &str, estado: &str, d: &str, h: &str, lo_lleva: bool) -> BlisterHecho {
    BlisterHecho {
        id_publico: format!("{id}0000000-1111"),
        estado: estado.into(),
        fecha_inicio: d.into(),
        fecha_fin: h.into(),
        lo_lleva,
    }
}
fn pauta(extra: Value) -> Pauta {
    let mut v = json!({ "vigenteDesde": "2027-01-06", "patron": "diario", "dosis": [{ "momentoId": 1, "unidades": 1 }] });
    for (k, x) in extra.as_object().unwrap() {
        v[k] = x.clone();
    }
    serde_json::from_value(v).unwrap()
}
fn textos(x: &[Afectado]) -> Vec<&str> {
    x.iter().map(|a| a.aviso.as_str()).collect()
}

#[test]
fn un_medicamento_nuevo_avisa_de_los_blisteres_que_cubren_hoy_o_despues_y_no_lo_llevan() {
    let hechos = [
        b("a", "entregado", "2026-12-28", "2027-01-03", false), // ya pasó
        b("b", "entregado", "2027-01-04", "2027-01-10", false), // cubre hoy
        b("c", "preparado", "2027-01-11", "2027-01-17", false), // empieza después
    ];
    let hoy = "2027-01-05";
    let r = blisteres_afectados(&hechos, CambioTratamiento::Nuevo { hoy }, false);
    assert_eq!(r.iter().map(|a| a.indice).collect::<Vec<_>>(), [1, 2]);
    assert_eq!(
        r[0].aviso,
        "El blíster b0000000 (entregado), del 04/01/2027 al 10/01/2027, NO lleva este medicamento: rehazlo o da instrucciones al paciente."
    );
    // El último día del blíster todavía cuenta.
    let r = blisteres_afectados(
        &hechos[..2],
        CambioTratamiento::Nuevo { hoy: "2027-01-10" },
        false,
    );
    assert_eq!(r.len(), 1);
    assert!(blisteres_afectados(
        &hechos[..2],
        CambioTratamiento::Nuevo { hoy: "2027-01-11" },
        false
    )
    .is_empty());
    // Lo que va aparte no falta en el blíster: falta en sus papeles.
    let r = blisteres_afectados(&hechos[1..2], CambioTratamiento::Nuevo { hoy }, true);
    assert!(
        r[0].aviso
            .starts_with("La etiqueta y la hoja del blíster b0000000 (entregado)")
            && r[0].aviso.contains("no dicen este medicamento"),
        "{:?}",
        r[0]
    );
}

#[test]
fn la_primera_pauta_solo_avisa_si_pide_tomas_en_los_dias_del_blister() {
    let hechos = [b("b", "validado", "2027-01-04", "2027-01-10", false)]; // lunes a domingo
    let n = |p: Pauta, aparte: bool| {
        blisteres_afectados(&hechos, CambioTratamiento::Pauta(&p), aparte).len()
    };
    assert_eq!(n(pauta(json!({})), false), 1);
    // Empieza el lunes siguiente: este blíster está bien.
    assert_eq!(n(pauta(json!({ "vigenteDesde": "2027-01-11" })), false), 0);
    // Es de los lunes y empieza el miércoles: en este blíster no toca ninguna.
    let lun = json!({ "patron": "dias_semana", "diasSemana": [1] });
    assert_eq!(n(pauta(lun), false), 0);
    assert_eq!(
        n(
            pauta(json!({ "patron": "dias_semana", "diasSemana": [7] })),
            false
        ),
        1
    );
    // Una pauta de un día anterior al blíster.
    assert_eq!(
        n(
            pauta(json!({ "vigenteDesde": "2027-01-02", "vigenteHasta": "2027-01-03" })),
            false
        ),
        0
    );
    // Mal configurada: ante la duda, avisa.
    assert_eq!(n(pauta(json!({ "patron": "dias_semana" })), false), 1);
    // «Si precisa»: no va dentro, pero sus papeles no lo dicen.
    let sp = pauta(json!({ "patron": "si_precisa", "dosis": [] }));
    let r = blisteres_afectados(&hechos, CambioTratamiento::Pauta(&sp), false);
    assert!(textos(&r)[0].contains("no dicen este medicamento"), "{r:?}");
}

#[test]
fn cambiar_la_pauta_o_finalizar_avisa_de_los_que_si_lo_llevan() {
    let hechos = [
        b("a", "entregado", "2026-12-28", "2027-01-03", true),
        b("b", "entregado", "2027-01-04", "2027-01-10", true),
        b("c", "preparado", "2027-01-11", "2027-01-17", true),
        b("d", "validado", "2027-01-11", "2027-01-17", false),
    ];
    let p = pauta(json!({ "vigenteHasta": "2027-01-10" }));
    let r = blisteres_afectados(&hechos, CambioTratamiento::Pauta(&p), false);
    // «c» lo lleva en días en los que la pauta nueva ya ha acabado: también está mal. «d» no lo lleva y no le toca.
    assert_eq!(r.iter().map(|a| a.indice).collect::<Vec<_>>(), [1, 2]);
    assert!(textos(&r)
        .iter()
        .all(|t| t.contains("contiene la pauta anterior")));
    let r = blisteres_afectados(&hechos, CambioTratamiento::Fin { hoy: "2027-01-05" }, false);
    assert_eq!(r.iter().map(|a| a.indice).collect::<Vec<_>>(), [1, 2]);
    assert!(textos(&r)
        .iter()
        .all(|t| t.contains("todavía contiene este medicamento")));
}
