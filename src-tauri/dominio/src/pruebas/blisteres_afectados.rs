//! Blísteres ya hechos que no coinciden con el tratamiento de hoy.
use serde_json::{json, Value};

use crate::blisteres_afectados::*;
use crate::calendario_pauta::{iso_de_dia, numero_dia};
use crate::tipos::Pauta;

const VALIDADO: &str = "2027-01-04T10:00:00.000Z";
const ANTES: &str = "2027-01-01T09:00:00.000Z";
const DESPUES: &str = "2027-01-05T09:00:00.000Z";

/// Blíster entregado del lunes 04/01/2027 al domingo 10/01/2027 con 1 de Enalapril (tratamiento 1) cada mañana.
fn blister() -> BlisterHecho {
    BlisterHecho {
        id_publico: "a1b2c3d4-0000-4000-8000-000000000001".into(),
        estado: "entregado".into(),
        fecha_inicio: "2027-01-04".into(),
        fecha_fin: "2027-01-10".into(),
        papeles_de: Some(VALIDADO.into()),
        tomas: (4..=10)
            .map(|d| TomaHecha {
                tratamiento_id: 1,
                fecha: format!("2027-01-{d:02}"),
                momento_id: 1,
                unidades: 1.0,
                instrucciones: None,
            })
            .collect(),
        aparte: vec![],
        omitidos: vec![],
    }
}
fn pauta(extra: Value) -> Pauta {
    let mut v = json!({ "vigenteDesde": "2026-06-01", "patron": "diario", "dosis": [{ "momentoId": 1, "unidades": 1 }] });
    for (k, x) in extra.as_object().unwrap() {
        v[k] = x.clone();
    }
    serde_json::from_value(v).unwrap()
}
fn version(extra: Value, creada_en: &str) -> PautaHoy {
    PautaHoy {
        pauta: pauta(extra),
        creada_en: creada_en.into(),
        instrucciones: None,
    }
}
fn enalapril(pautas: Vec<PautaHoy>) -> TratamientoHoy {
    TratamientoHoy {
        id: 1,
        nombre: "Enalapril 20 mg".into(),
        aparte: false,
        finalizado: false,
        pautas,
    }
}
fn otro(aparte: bool, pautas: Vec<PautaHoy>) -> TratamientoHoy {
    TratamientoHoy {
        id: 2,
        nombre: "Otro".into(),
        aparte,
        finalizado: false,
        pautas,
    }
}
fn siempre() -> TratamientoHoy {
    enalapril(vec![version(json!({}), ANTES)])
}
fn cambia(desde: &str, extra: Value) -> TratamientoHoy {
    let mut v = extra;
    v["vigenteDesde"] = json!(desde);
    let ayer = iso_de_dia(numero_dia(desde).unwrap() - 1);
    enalapril(vec![
        version(json!({ "vigenteHasta": ayer }), ANTES),
        version(v, DESPUES),
    ])
}
fn d(b: &BlisterHecho, t: &[TratamientoHoy], hoy: &str) -> Vec<(TipoDesajuste, String)> {
    desajustes(b, t, hoy)
        .unwrap()
        .into_iter()
        .map(|x| (x.tipo, x.texto))
        .collect()
}
const DOS: fn() -> Value = || json!({ "dosis": [{ "momentoId": 1, "unidades": 2 }] });

#[test]
fn si_lleva_lo_que_pide_la_pauta_de_hoy_no_hay_nada_que_decir() {
    assert_eq!(d(&blister(), &[siempre()], "2027-01-05"), []);
    // Dos cajas en la misma toma son la misma toma.
    let mut b = blister();
    b.tomas[3].unidades = 0.5;
    b.tomas.push(TomaHecha {
        unidades: 0.5,
        ..b.tomas[3].clone()
    });
    assert_eq!(d(&b, &[siempre()], "2027-01-05"), []);
}

#[test]
fn la_pauta_cambiada_se_dice_con_sus_dias_y_desaparece_sola_cuando_deja_de_importar() {
    let t = [cambia("2027-01-07", DOS())];
    assert_eq!(
        d(&blister(), &t, "2027-01-05"),
        [(
            TipoDesajuste::PautaAnterior,
            "contiene la pauta anterior de Enalapril 20 mg del jue 07/01/2027 al dom 10/01/2027"
                .to_string()
        )]
    );
    // El último día sigue contando; al siguiente el blíster ya no se usa.
    assert_eq!(
        d(&blister(), &t, "2027-01-10")[0].1,
        "contiene la pauta anterior de Enalapril 20 mg el dom 10/01/2027"
    );
    assert_eq!(d(&blister(), &t, "2027-01-11"), []);
    // El cambio empieza cuando el blíster ya se ha acabado.
    assert_eq!(
        d(&blister(), &[cambia("2027-01-11", DOS())], "2027-01-05"),
        []
    );
    // Se vuelve a escribir la misma pauta: el blíster está bien.
    assert_eq!(
        d(&blister(), &[cambia("2027-01-07", json!({}))], "2027-01-05"),
        []
    );
    // Otro momento del día, misma cantidad: también es distinto.
    let cena = json!({ "dosis": [{ "momentoId": 3, "unidades": 1 }] });
    assert_eq!(
        d(&blister(), &[cambia("2027-01-07", cena)], "2027-01-05").len(),
        1
    );
    // La pauta de hoy acaba antes que el blíster.
    let corta = enalapril(vec![version(
        json!({ "vigenteHasta": "2027-01-08" }),
        ANTES,
    )]);
    assert!(d(&blister(), &[corta], "2027-01-05")[0]
        .1
        .ends_with("del sáb 09/01/2027 al dom 10/01/2027"));
}

#[test]
fn el_blister_corregido_deja_de_avisar() {
    let mut b = blister();
    for x in b
        .tomas
        .iter_mut()
        .filter(|x| x.fecha.as_str() >= "2027-01-07")
    {
        x.unidades = 2.0;
    }
    assert_eq!(d(&b, &[cambia("2027-01-07", DOS())], "2027-01-05"), []);
}

#[test]
fn un_medicamento_nuevo_que_toca_en_sus_dias_falta() {
    let n = |x: Vec<PautaHoy>| d(&blister(), &[siempre(), otro(false, x)], "2027-01-05");
    assert_eq!(
        n(vec![version(
            json!({ "vigenteDesde": "2027-01-06" }),
            DESPUES
        )]),
        [(
            TipoDesajuste::Falta,
            "NO lleva Otro, que toca desde el mié 06/01/2027".to_string()
        )]
    );
    assert_eq!(
        n(vec![]),
        [(
            TipoDesajuste::Falta,
            "NO lleva Otro, que todavía no tiene pauta".to_string()
        )]
    );
    // Empieza con el blíster siguiente, o es de los lunes y ya no queda ninguno: no falta nada.
    assert_eq!(
        n(vec![version(
            json!({ "vigenteDesde": "2027-01-11" }),
            DESPUES
        )]),
        []
    );
    let lunes = json!({ "vigenteDesde": "2027-01-05", "patron": "dias_semana", "diasSemana": [1] });
    assert_eq!(n(vec![version(lunes, DESPUES)]), []);
    // Mal configurada: ante la duda, se dice.
    assert_eq!(
        n(vec![version(json!({ "patron": "dias_semana" }), DESPUES)]).len(),
        1
    );
    // Se omitió a propósito en este blíster: sus papeles ya lo dicen.
    let mut b = blister();
    b.omitidos = vec![2];
    assert_eq!(
        d(
            &b,
            &[otro(false, vec![version(json!({}), ANTES)])],
            "2027-01-05"
        ),
        []
    );
}

#[test]
fn el_finalizado_que_sigue_dentro_se_dice() {
    let fin = TratamientoHoy {
        finalizado: true,
        ..siempre()
    };
    let r = d(&blister(), std::slice::from_ref(&fin), "2027-01-05");
    assert_eq!(r[0].0, TipoDesajuste::Finalizado);
    assert!(r[0].1.contains("todavía contiene este medicamento") && r[0].1.contains("Enalapril"));
    // No lo lleva: nada.
    let otro = TratamientoHoy { id: 9, ..fin };
    assert_eq!(d(&blister(), &[otro], "2027-01-05"), []);
}

#[test]
fn las_instrucciones_cambiadas_se_dicen_si_la_hoja_ya_esta_fijada() {
    let mut t = cambia("2027-01-07", json!({}));
    t.pautas[1].instrucciones = Some("en ayunas".into());
    let r = d(&blister(), std::slice::from_ref(&t), "2027-01-05");
    assert_eq!(r[0].0, TipoDesajuste::InstruccionesAnteriores);
    // Sin validar, la hoja saldrá con las de ahora.
    let b = BlisterHecho {
        papeles_de: None,
        ..blister()
    };
    assert_eq!(d(&b, &[t], "2027-01-05"), []);
}

#[test]
fn lo_que_va_aparte_se_mira_en_la_etiqueta_y_la_hoja() {
    let con = |b: &BlisterHecho, t: TratamientoHoy| d(b, &[siempre(), t], "2027-01-05");
    let diario = |creada: &str| vec![version(json!({}), creada)];
    // Nuevo después de hacer el blíster: sus papeles no lo dicen, tenga pauta o no.
    for p in [diario(DESPUES), vec![]] {
        assert_eq!(
            con(&blister(), otro(true, p))[0].0,
            TipoDesajuste::AparteSinDecir
        );
    }
    // «Si precisa» de los que van en el blíster: tampoco va dentro, lo dicen los papeles.
    let sp = version(json!({ "patron": "si_precisa", "dosis": [] }), DESPUES);
    assert_eq!(
        con(&blister(), otro(false, vec![sp]))[0].0,
        TipoDesajuste::AparteSinDecir
    );
    // Su pauta todavía no empieza, o ya acabó: no tenían que decirlo.
    for x in [
        json!({ "vigenteDesde": "2027-01-11" }),
        json!({ "vigenteHasta": "2027-01-04" }),
    ] {
        assert_eq!(con(&blister(), otro(true, vec![version(x, DESPUES)])), []);
    }
    let b = BlisterHecho {
        aparte: vec![2],
        ..blister()
    };
    assert_eq!(con(&b, otro(true, diario(ANTES))), []);
    let r = con(&b, otro(true, diario(DESPUES)));
    assert_eq!(r[0].0, TipoDesajuste::AparteAnterior);
    assert!(r[0].1.contains("contiene la pauta anterior de Otro"));
    // Si aún no está validado, los papeles se ponen al día al validar.
    let sin_validar = BlisterHecho {
        papeles_de: None,
        ..b.clone()
    };
    assert_eq!(con(&sin_validar, otro(true, diario(DESPUES))), []);
    // Ahora va en el blíster, pero en éste iba aparte y sus papeles lo dicen: no falta.
    assert_eq!(con(&b, otro(false, diario(ANTES))), []);
    // Finalizado: los papeles todavía mandan tomarlo… salvo que su pauta ya hubiera acabado.
    let fin = |p| TratamientoHoy {
        finalizado: true,
        ..otro(true, p)
    };
    assert_eq!(con(&b, fin(diario(ANTES)))[0].0, TipoDesajuste::Finalizado);
    assert_eq!(con(&b, fin(vec![]))[0].0, TipoDesajuste::Finalizado);
    let acabada = vec![version(json!({ "vigenteHasta": "2027-01-04" }), ANTES)];
    assert_eq!(con(&b, fin(acabada)), []);
}

#[test]
fn la_frase_completa_dice_que_blister_es_y_que_se_puede_hacer() {
    let b = blister();
    let t = [cambia("2027-01-07", DOS())];
    let x = &desajustes(&b, &t, "2027-01-04").unwrap()[0];
    assert_eq!(
        aviso_de_blister(&b, x, "2027-01-04"),
        "El blíster SPD-A1B2C3D4 (entregado), del 04/01/2027 al 10/01/2027, contiene la pauta anterior de Enalapril 20 mg del jue 07/01/2027 al dom 10/01/2027. Corrígelo o da instrucciones al paciente."
    );
    // Empezado: corregir repetiría días pasados y el programa no lo deja. No se manda a un botón que no funciona.
    assert!(que_hacer(&b, "2027-01-05").contains("anúlalo y prepara otro desde hoy"));
    assert!(se_puede_corregir(&b, "2027-01-04") && !se_puede_corregir(&b, "2027-01-05"));
    let b = BlisterHecho {
        estado: "preparado".into(),
        papeles_de: None,
        ..b
    };
    assert!(aviso_de_blister(&b, x, "2027-01-04").ends_with("Anúlalo y vuelve a prepararlo."));
    assert!(!se_puede_corregir(&b, "2027-01-04"));
}
