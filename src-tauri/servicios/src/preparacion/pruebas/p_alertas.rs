//! Alta a mano de una alerta de calidad: a quién afecta y, de punta a punta, que una vez registrada frena la entrada de
//! cajas, la preparación, la validación y la entrega. Datos inventados.

use super::*;
use crate::clinica::envases;
use crate::contrato::{
    AfectadosAlerta, AlertaCalidadEntrada, EntradaEnvaseParams, EntregaEntrada, PeticionBuscarLote,
    RelacionRecoge,
};
use crate::preparacion::{alertas, flujo};
use spd_dominio::alta_alerta::AlcanceAlerta;

fn alerta(cn: Option<&str>, lote: Option<&str>) -> AlertaCalidadEntrada {
    AlertaCalidadEntrada {
        referencia: "R_34/2026".into(),
        cn: cn.map(Into::into),
        lote: lote.map(Into::into),
        fecha: Some("2026-11-02".into()),
        descripcion: Some("Defecto inventado".into()),
        url: Some("https://www.aemps.gob.es/informa/nota-inventada/".into()),
    }
}

fn registrar(t: &ContextoPruebas, a: &AlertaCalidadEntrada) -> i64 {
    ok(envases::importar_alerta_calidad(t, a));
    t.bd.query_row("SELECT max(id) FROM alerta_calidad", [], |r| r.get(0))
        .unwrap()
}

fn caja_nueva(lote: &str) -> EntradaEnvaseParams {
    EntradaEnvaseParams {
        paciente_id: 1.0,
        tratamiento_id: Some(1.0),
        cn: "654321".into(),
        lote: Some(lote.into()),
        caducidad: Some("2028-05-31".into()),
        numero_serie: None,
        lectura_datamatrix: None,
        unidades: Some(28.0),
        confirmar_duplicado: Some(true),
    }
}

fn recoge() -> EntregaEntrada {
    EntregaEntrada {
        entregado_a: "Ana López".into(),
        contacto_id: None,
        observaciones: None,
        relacion: Some(RelacionRecoge::Paciente),
        documento: Some("12345678Z".into()),
        documento_extranjero: None,
        firma_png: None,
        confirmar_no_autorizado: None,
    }
}

/// Las tres maneras de escribir la misma alerta sobre la caja MET1 de metformina.
fn formas() -> [AlertaCalidadEntrada; 3] {
    [
        alerta(Some("654321.8"), Some("met-01")),
        alerta(None, Some(" MET 1 ")),
        alerta(Some("654321"), None),
    ]
}

#[test]
fn una_alerta_dada_de_alta_frena_entrada_preparacion_validacion_y_entrega() {
    for a in formas() {
        // Entrada: la caja no se admite, y no queda guardada.
        let t = montar_f();
        registrar(&t, &a);
        let antes = cuenta(&t, "envase");
        let r = ok(envases::registrar_envase(&t, &caja_nueva("MET1"), None));
        assert!(!r.ok, "{a:?}");
        assert!(r.bloqueos.iter().any(|b| b.codigo == "LOTE_CON_ALERTA"));
        assert_eq!(cuenta(&t, "envase"), antes);

        // Preparar: la caja afectada no entra en el reparto.
        let e = json(&ok(ciclo::evaluar_preparacion(
            &t,
            Some(&params().evaluacion),
        )));
        assert_eq!(e["validable"], false, "{a:?}");
        assert!(ciclo::crear_preparacion(&t, Some(&params()))
            .and_then(|b| ciclo::marcar_preparada(&t, b.id as f64))
            .is_err());

        // Validar uno ya preparado cuando llega la alerta.
        let t = montar_f();
        let p = preparada(&t);
        registrar(&t, &a);
        assert_eq!(
            ko(ciclo::validar_preparacion(&t, p.id as f64, None)).codigo,
            "BLOQUEOS",
            "{a:?}"
        );

        // Entregar uno ya validado cuando llega la alerta.
        let t = montar_f();
        let v = validada(&t);
        registrar(&t, &a);
        assert_eq!(
            ko(ciclo::registrar_entrega(&t, v.id as f64, Some(&recoge()))).codigo,
            "ALERTA_CALIDAD",
            "{a:?}"
        );
    }
}

#[test]
fn una_alerta_de_otro_lote_no_frena_nada() {
    let t = montar_f();
    registrar(&t, &alerta(Some("654321"), Some("MET2")));
    let v = validada(&t);
    ok(ciclo::registrar_entrega(&t, v.id as f64, Some(&recoge())));
    assert!(ok(envases::registrar_envase(&t, &caja_nueva("MET3"), None)).ok);
}

fn previa(t: &ContextoPruebas, a: &AlertaCalidadEntrada) -> AfectadosAlerta {
    ok(alertas::previsualizar_alerta(t, a))
}

#[test]
fn antes_de_guardar_se_ve_a_quien_afecta_y_no_se_guarda_nada() {
    let t = montar_f();
    t.bd.exec("UPDATE paciente SET telefono = '600 111 222' WHERE id = 1")
        .unwrap();
    let p = preparada(&t);
    let r = previa(&t, &alerta(Some("654321"), Some("MET1")));
    assert_eq!(cuenta(&t, "alerta_calidad"), 0);
    assert_eq!((r.id, r.alcance), (None, AlcanceAlerta::LoteDelMedicamento));
    assert_eq!(
        r.medicamento.as_deref(),
        Some("Metformina Test 850 mg 28 comp")
    );
    assert_eq!(r.cajas.len(), 1);
    assert_eq!(r.cajas[0].paciente.nombre, "Ana López Pérez");
    assert_eq!(r.cajas[0].paciente.telefono.as_deref(), Some("600 111 222"));
    assert_eq!(r.blisteres_sin_entregar.len(), 1);
    assert_eq!(r.blisteres_sin_entregar[0].preparacion_id, p.id);
    assert!(r.blisteres_entregados.is_empty());
    // Queda constancia de quién lo miró.
    let motivo = t.auditadas.borrow().last().unwrap().motivo.clone().unwrap();
    assert!(
        motivo.contains("R_34/2026") && motivo.contains("MET1"),
        "{motivo}"
    );

    // Lo que no se podría guardar tampoco se previsualiza.
    for (a, texto) in [
        (alerta(None, None), "CN o un lote"),
        (alerta(Some("61982"), None), "no es válido"),
        (alerta(Some("654321"), Some("--")), "ninguna letra ni cifra"),
    ] {
        let e = ko(alertas::previsualizar_alerta(&t, &a));
        assert!(e.mensaje.contains(texto), "{}", e.mensaje);
        let e = ko(envases::importar_alerta_calidad(&t, &a));
        assert!(e.mensaje.contains(texto), "{}", e.mensaje);
    }
    // Una vez registrada, se dice que ya lo está.
    let a = alerta(Some("654321"), Some("MET1"));
    let id = registrar(&t, &a);
    assert_eq!(previa(&t, &a).id, Some(id));
}

#[test]
fn sin_lote_afecta_a_todos_los_lotes_de_ese_cn_y_se_dice() {
    let t = montar_f();
    envase(&t, "654321", Some(1), "OTRO9", "2028-05-31", 28.0);
    assert_eq!(
        previa(&t, &alerta(Some("654321"), Some("MET1")))
            .cajas
            .len(),
        1
    );
    let r = previa(&t, &alerta(Some("654321"), None));
    assert_eq!(r.alcance, AlcanceAlerta::TodosLosLotes);
    assert_eq!(r.cajas.len(), 2);
}

#[test]
fn los_ya_entregados_van_aparte_con_a_quien_llamar_y_primero_quien_lo_esta_tomando() {
    let t = montar_f();
    t.bd.exec(
        "UPDATE paciente SET telefono = '600 111 222', telefono2 = '955 333 444' WHERE id = 1",
    )
    .unwrap();
    let v = validada(&t);
    ok(ciclo::registrar_entrega(&t, v.id as f64, Some(&recoge())));
    // Se devuelve la caja: ahora la tiene en casa.
    t.bd.exec("UPDATE envase SET estado = 'devuelto' WHERE id = 1")
        .unwrap();
    let id = registrar(&t, &alerta(Some("654321"), Some("MET1"))) as f64;

    let r = ok(alertas::afectados_alerta(&t, id));
    assert!(r.cajas.is_empty() && r.blisteres_sin_entregar.is_empty());
    assert_eq!(r.cajas_en_casa.len(), 1);
    let b = &r.blisteres_entregados[0];
    assert!(b.en_curso && b.entregado_en.is_some());
    assert_eq!(
        b.paciente.telefono.as_deref(),
        Some("600 111 222 / 955 333 444")
    );
    assert_eq!(b.contenido, "Metformina Test 850 mg 28 comp, lote MET1");
    // Terminado el periodo sigue saliendo, pero ya no como «lo está tomando».
    mover_reloj(&t, "2026-11-20T09:00:00Z");
    let r = ok(alertas::afectados_alerta(&t, id));
    assert!(!r.blisteres_entregados[0].en_curso);

    assert_eq!(
        ko(alertas::afectados_alerta(&t, 999.0)).codigo,
        "NO_ENCONTRADO"
    );
}

#[test]
fn sin_telefono_propio_se_da_el_del_centro_y_si_no_el_de_un_contacto() {
    let t = montar_f();
    t.bd.exec("INSERT INTO contacto(paciente_id, tipo, nombre, telefono) VALUES (1, 'cuidador', 'Luis Inventado', '611 000 000')").unwrap();
    let a = alerta(Some("654321"), Some("MET1"));
    let p = previa(&t, &a).cajas[0].paciente.clone();
    assert_eq!(p.contacto.as_deref(), Some("Luis Inventado: 611 000 000"));
    t.bd.exec("INSERT INTO centro(id, nombre, telefono, tipo) VALUES (1, 'Residencia Inventada', '955 777 888', 'residencia_mayores')").unwrap();
    t.bd.exec("UPDATE paciente SET centro_id = 1, habitacion = '12' WHERE id = 1")
        .unwrap();
    let p = previa(&t, &a).cajas[0].paciente.clone();
    assert_eq!(p.centro_telefono.as_deref(), Some("955 777 888"));
    assert_eq!((p.telefono, p.contacto), (None, None));
}

#[test]
fn la_lista_para_imprimir_lleva_telefonos_escapa_el_html_y_no_lleva_la_marca_del_programa() {
    let t = montar_f();
    t.bd.exec("UPDATE paciente SET telefono = '600 111 222', nombre = 'Ana <b>' WHERE id = 1")
        .unwrap();
    let v = validada(&t);
    ok(ciclo::registrar_entrega(&t, v.id as f64, Some(&recoge())));
    let id = registrar(&t, &alerta(Some("654321"), None)) as f64;
    let r = ok(alertas::vista_afectados_alerta(&t, id));
    assert!(r.imprimible, "{:?}", r.problemas);
    for x in [
        "R_34/2026",
        "todos los lotes",
        "600 111 222",
        "Ana &lt;b&gt;",
        "Lo está tomando",
        "Defecto inventado",
    ] {
        assert!(r.html.contains(x), "falta «{x}»");
    }
    assert!(!r.html.contains("Ana <b>") && !r.html.to_lowercase().contains("spd"));
}

#[test]
fn solo_se_guarda_y_se_ensena_un_enlace_de_la_aemps() {
    let t = montar_f();
    let mut a = alerta(Some("654321"), Some("MET1"));
    for malo in [
        "https://ejemplo.com/aemps.gob.es",
        "https://www.aemps.gob.es.ejemplo.com/x",
        "http://www.aemps.gob.es/x",
    ] {
        a.url = Some(malo.into());
        let e = ko(envases::importar_alerta_calidad(&t, &a));
        assert!(e.mensaje.contains("AEMPS"), "{malo}: {}", e.mensaje);
        assert!(alertas::previsualizar_alerta(&t, &a).is_err());
    }
    // Una guardada antes con otra dirección no la enseña.
    t.bd.exec("INSERT INTO alerta_calidad(referencia, cn, url) VALUES ('VIEJA', '654321', 'https://ejemplo.com/x')").unwrap();
    a.url = Some("https://www.aemps.gob.es/nota".into());
    registrar(&t, &a);
    let l = ok(flujo::listar_alertas_calidad(&t));
    assert_eq!(l[0].url.as_deref(), Some("https://www.aemps.gob.es/nota"));
    assert_eq!(l[1].url, None);
}

#[test]
fn al_buscar_un_lote_salen_tambien_las_alertas_de_todos_los_lotes() {
    let t = montar_f();
    registrar(&t, &alerta(Some("654321"), None));
    registrar(&t, &alerta(None, Some("MET1")));
    registrar(&t, &alerta(Some("123456"), None));
    for cn in [Some("654321"), None] {
        let r = ok(flujo::buscar_por_lote(
            &t,
            Some(&PeticionBuscarLote {
                lote: "MET1".into(),
                cn: cn.map(Into::into),
            }),
        ));
        assert_eq!(r.alertas.len(), 2, "{cn:?}");
    }
}
