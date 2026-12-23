//! La barrera de la entrega: lo validado frente a la pauta de hoy, la caducidad y el estado del paciente.
//! Datos inventados.
use serde_json::json;

use crate::tipos::Pauta;
use crate::vigencia_blister::*;

const D: [&str; 3] = ["2026-11-03", "2026-11-04", "2026-11-05"];

fn momento(id: i64) -> String {
    match id {
        1 => "Desayuno",
        3 => "Cena",
        _ => "?",
    }
    .to_string()
}

fn t(fecha: &str, momento_id: i64, unidades: f64) -> TomaPauta {
    TomaPauta {
        fecha: fecha.into(),
        momento_id,
        unidades,
        si_precisa: false,
    }
}

fn med(id: i64, nombre: &str, destino: Destino, tomas: Vec<TomaPauta>) -> PautaDeMedicamento {
    PautaDeMedicamento {
        tratamiento_id: id,
        nombre: nombre.into(),
        destino,
        tomas: Some(tomas),
    }
}

/// Inventadol 500 mg: 1 en el desayuno los tres días.
fn inventadol() -> PautaDeMedicamento {
    med(
        1,
        "Inventadol 500 mg",
        Destino::Blister,
        D.iter().map(|d| t(d, 1, 1.0)).collect(),
    )
}

fn comparar(a: &[PautaDeMedicamento], b: &[PautaDeMedicamento]) -> Vec<CambioPauta> {
    comparar_pautas(a, b, &momento)
}

#[test]
fn si_la_pauta_es_la_misma_no_hay_cambios() {
    assert!(comparar(&[inventadol()], &[inventadol()]).is_empty());
    // Una toma repartida en dos cajas (dos líneas de media) es la misma toma de una unidad: no se comparan cajas.
    let mut dos_cajas = inventadol();
    dos_cajas.tomas = Some(
        D.iter()
            .flat_map(|d| [t(d, 1, 0.5), t(d, 1, 0.5)])
            .collect(),
    );
    assert!(comparar(&[dos_cajas], &[inventadol()]).is_empty());
}

#[test]
fn un_cambio_de_dosis_dice_el_medicamento_y_desde_que_dia() {
    let mut hoy = inventadol();
    hoy.tomas.as_mut().unwrap()[1].unidades = 0.5;
    let c = comparar(&[inventadol()], &[hoy]);
    assert_eq!(c.len(), 1);
    assert_eq!(c[0].tipo, TipoCambioPauta::Cambiado);
    assert_eq!(c[0].desde.as_deref(), Some("2026-11-04"));
    assert_eq!(
        c[0].texto,
        "Inventadol 500 mg: la pauta ha cambiado desde el 04/11/2026. El blíster lleva 1 en desayuno; ahora toca ½ en desayuno."
    );
    // Cambiar de momento con la misma cantidad también es un cambio.
    let mut otra_hora = inventadol();
    otra_hora.tomas.as_mut().unwrap()[0].momento_id = 3;
    let c = comparar(&[inventadol()], &[otra_hora]);
    assert!(
        c[0].texto
            .contains("lleva 1 en desayuno; ahora toca 1 en cena"),
        "{}",
        c[0].texto
    );
}

#[test]
fn un_medicamento_nuevo_o_retirado_tambien_es_un_cambio() {
    let nuevo = med(2, "Otrozol 5 mg", Destino::Blister, vec![t(D[2], 3, 1.0)]);
    let c = comparar(&[inventadol()], &[inventadol(), nuevo.clone()]);
    assert_eq!(c[0].tipo, TipoCambioPauta::Nuevo);
    assert_eq!(c[0].desde.as_deref(), Some(D[2]));
    assert!(c[0].texto.contains("Otrozol 5 mg") && c[0].texto.contains("05/11/2026"));
    // Retirado del todo (tratamiento finalizado) y retirado a partir de un día.
    let c = comparar(&[inventadol()], &[]);
    assert_eq!(
        (c[0].tipo, c[0].desde.as_deref()),
        (TipoCambioPauta::Retirado, Some(D[0]))
    );
    let mut corta = inventadol();
    corta.tomas.as_mut().unwrap().truncate(2);
    let c = comparar(&[inventadol()], &[corta]);
    assert_eq!(
        (c[0].tipo, c[0].desde.as_deref()),
        (TipoCambioPauta::Retirado, Some(D[2]))
    );
    // Un tratamiento nuevo cuya pauta no toca ningún día del blíster no cambia nada.
    let sin_tomas = med(3, "Lejanol 1 mg", Destino::Blister, vec![]);
    assert!(comparar(&[inventadol()], &[inventadol(), sin_tomas]).is_empty());
}

#[test]
fn lo_que_va_aparte_tambien_cuenta_porque_sale_en_la_etiqueta() {
    let gotas = |u: f64| {
        med(
            7,
            "Gotazol 1 mg/ml",
            Destino::Aparte,
            D.iter().map(|d| t(d, 1, u)).collect(),
        )
    };
    let c = comparar(&[], &[gotas(1.0)]);
    assert_eq!(
        (c[0].tipo, c[0].destino),
        (TipoCambioPauta::Nuevo, Destino::Aparte)
    );
    let c = comparar(&[gotas(1.0)], &[]);
    assert_eq!(c[0].tipo, TipoCambioPauta::Retirado);
    let c = comparar(&[gotas(1.0)], &[gotas(2.0)]);
    assert!(c[0]
        .texto
        .contains("La etiqueta dice 1 en desayuno; ahora toca 2 en desayuno"));
    // Un blíster validado con una versión anterior no guardó las tomas de lo aparte: sólo se mira si sigue.
    let mut antiguo = gotas(1.0);
    antiguo.tomas = None;
    assert!(comparar(std::slice::from_ref(&antiguo), &[gotas(2.0)]).is_empty());
    assert_eq!(comparar(&[antiguo], &[]).len(), 1);
}

#[test]
fn cambiar_el_nombre_o_la_dosis_del_medicamento_es_un_cambio_pero_las_mayusculas_no() {
    let con = |n: &str| {
        let mut p = inventadol();
        p.nombre = n.into();
        p
    };
    let c = comparar(&[inventadol()], &[con("Inventadol 1000 mg")]);
    assert_eq!(c[0].tipo, TipoCambioPauta::Renombrado);
    assert!(c[0].texto.contains("Inventadol 500 mg") && c[0].texto.contains("Inventadol 1000 mg"));
    assert!(comparar(&[inventadol()], &[con(" INVENTADOL  500 mg ")]).is_empty());
}

#[test]
fn los_cambios_salen_por_dia_y_los_que_no_dependen_del_dia_al_final() {
    let ap = med(1, "Apartol", Destino::Aparte, vec![]);
    let tarde = med(2, "Tardol", Destino::Blister, vec![t(D[2], 1, 1.0)]);
    let pronto = med(3, "Prontol", Destino::Blister, vec![t(D[0], 1, 1.0)]);
    let nombres: Vec<String> = comparar(&[ap], &[tarde, pronto])
        .into_iter()
        .map(|c| c.nombre)
        .collect();
    assert_eq!(nombres, ["Prontol", "Tardol", "Apartol"]);
}

fn pauta(patron: &str, desde: &str, hasta: Option<&str>, unidades: f64) -> Pauta {
    serde_json::from_value(json!({
        "vigenteDesde": desde, "vigenteHasta": hasta, "patron": patron,
        "dosis": [{ "momentoId": 1, "unidades": unidades }],
    }))
    .unwrap()
}

#[test]
fn lo_si_precisa_cuenta_cada_dia_que_esta_vigente() {
    let dias: Vec<String> = D.iter().map(|d| d.to_string()).collect();
    let v = [
        pauta("si_precisa", "2026-01-01", Some(D[0]), 1.0),
        pauta("si_precisa", D[1], None, 2.0),
    ];
    let r = tomas_a_comparar(&v, D[0], D[2], &dias).unwrap();
    assert_eq!(
        r.iter()
            .map(|x| (x.fecha.as_str(), x.unidades, x.si_precisa))
            .collect::<Vec<_>>(),
        [(D[0], 1.0, true), (D[1], 2.0, true), (D[2], 2.0, true)]
    );
    // Una pauta normal no se marca como «si precisa».
    let r = tomas_a_comparar(
        &[pauta("diario", "2026-01-01", None, 1.0)],
        D[0],
        D[2],
        &dias,
    )
    .unwrap();
    assert!(r.len() == 3 && r.iter().all(|x| !x.si_precisa));
}

fn datos<'a>(cambios: &'a [CambioPauta], alertas: &'a [String]) -> DatosEntrega<'a> {
    DatosEntrega {
        hoy: "2026-11-02",
        fecha_inicio: D[0],
        caducidad_spd: "2026-11-16",
        estado_paciente: "activo",
        cambios,
        pauta_no_comprobable: None,
        alertas,
    }
}

fn codigos(r: &RevisionEntrega) -> Vec<&'static str> {
    r.impedimentos.iter().map(|i| i.codigo.como_str()).collect()
}

#[test]
fn si_todo_sigue_igual_se_entrega() {
    let r = revisar_entrega(&datos(&[], &[]));
    assert!(r.entregable());
    assert_eq!(r.salida, None);
}

#[test]
fn vale_el_ultimo_dia_y_caduca_al_siguiente() {
    let mut d = datos(&[], &[]);
    d.hoy = "2026-11-16";
    assert!(revisar_entrega(&d).entregable());
    d.hoy = "2026-11-17";
    let r = revisar_entrega(&d);
    assert_eq!(codigos(&r), ["SPD_CADUCADO"]);
    assert!(
        r.mensaje().contains("caducó el 16/11/2026"),
        "{}",
        r.mensaje()
    );
}

#[test]
fn solo_se_entrega_a_un_paciente_activo() {
    for e in ["baja", "fallecido", "pausado", "otra_cosa"] {
        let mut d = datos(&[], &[]);
        d.estado_paciente = e;
        let r = revisar_entrega(&d);
        assert_eq!(codigos(&r), ["PACIENTE_NO_ACTIVO"], "{e}");
        assert_eq!(r.salida, Some(SalidaEntrega::Anular));
    }
}

#[test]
fn dice_todos_los_problemas_y_no_solo_el_primero() {
    let cambios = comparar(&[inventadol()], &[]);
    let alertas = ["La caja 3 tiene una alerta.".to_string()];
    let mut d = datos(&cambios, &alertas);
    d.pauta_no_comprobable = Some("Rarol: pauta sin días.");
    let r = revisar_entrega(&d);
    assert_eq!(
        codigos(&r),
        ["PAUTA_CAMBIADA", "PAUTA_CAMBIADA", "ALERTA_CALIDAD"]
    );
    let m = r.mensaje();
    assert!(m.starts_with("No se puede entregar: "), "{m}");
    assert!(
        m.contains("Rarol") && m.contains("Inventadol") && m.contains("alerta"),
        "{m}"
    );
    assert!(m.contains("Corregir este blíster"), "{m}");
}

#[test]
fn con_el_periodo_empezado_no_se_ofrece_corregir() {
    // Un blíster nuevo no puede empezar antes de prepararse: «Corregir» fallaría.
    let alertas = ["Alerta.".to_string()];
    let mut d = datos(&[], &alertas);
    d.hoy = D[0]; // el mismo día que empieza todavía se puede corregir
    assert_eq!(revisar_entrega(&d).salida, Some(SalidaEntrega::Corregir));
    d.hoy = D[1];
    let r = revisar_entrega(&d);
    assert_eq!(r.salida, Some(SalidaEntrega::AnularYPreparar));
    assert!(r.mensaje().contains("los días que quedan"));
}
