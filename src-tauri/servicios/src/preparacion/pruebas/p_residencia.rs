//! Residencias por lotes: estado de cada blíster, siguiente paciente, entrega por lotes y hojas (datos inventados).

use rusqlite::params;

use super::*;
use crate::contrato::{
    EstadoBlisterLote as E, LoteResidenciaDto, PeticionEntregaLote, PeticionLote, RecogeLote,
    RelacionRecoge,
};
use crate::preparacion::residencia;

/// Residencia 1 con: Ana (paciente 1, planta 1, hab. 12, todo en regla), Luis (2, planta 1, hab. 3, igual que Ana),
/// Sin Cajas (3, planta 2: tratamiento sin cajas), Sin Planta (4: sin tratamientos). Y fuera del lote: una paciente
/// de baja y un paciente de otro centro.
pub(super) fn montar_residencia() -> ContextoPruebas {
    let t = montar_f();
    let f = uid(&t, RolUsuario::Farmaceutico);
    let b = &t.bd;
    b.exec("INSERT INTO centro(id,nombre,tipo,nombre_norm) VALUES (1,'Residencia Los Olmos (inventada)','residencia_mayores','residencia los olmos inventada')").unwrap();
    b.exec("INSERT INTO centro(id,nombre,tipo,nombre_norm) VALUES (2,'Otro Centro','otro','otro centro')").unwrap();
    b.exec("UPDATE paciente SET centro_id = 1, planta = '1', habitacion = '12' WHERE id = 1")
        .unwrap();
    // Luis: lo mismo que Ana (metformina y enalapril con cajas y consentimientos).
    b.exec("INSERT INTO paciente(id,id_publico,nombre,apellido1,dni_nie,centro_id,planta,habitacion) VALUES (2,'bbbbbbbb-2222-4222-8222-222222222222','Luis','Gómez','87654321X',1,'1','3')").unwrap();
    b.exec("INSERT INTO tratamiento(id, paciente_id, principio_activo, dosis_texto, cn_preferente, emblistable) VALUES (3,2,'Metformina','850 mg','654321',1)").unwrap();
    pauta_simple(&t, 3, &[(1, 1.0)]);
    b.run("INSERT INTO envase(paciente_id, tratamiento_id, cn, lote, caducidad, origen_lectura, unidades_inicio, unidades_restantes, recibido_por) VALUES (2,3,'654321','MET2','2028-05-31','manual',28,28,?)", [f]).unwrap();
    for (codigo, pid) in [("consentimiento_spd", 2), ("info_rgpd", 2)] {
        let plantilla: i64 = b
            .query_row(
                "SELECT id FROM plantilla_documento WHERE codigo = ? AND vigente = 1",
                [codigo],
                |r| r.get(0),
            )
            .unwrap();
        b.run(
            "INSERT INTO documento_firmado(id_publico, paciente_id, plantilla_id, firmante, firmante_calidad, firmado_en, texto_impreso, hash_texto, registrado_por)
             VALUES (?,?,?, 'Luis Gómez','paciente','2026-10-01T10:00:00Z','x','h',?)",
            params![format!("doc-{codigo}-{pid}"), pid, plantilla, f],
        )
        .unwrap();
    }
    // Sin Cajas: tratamiento con pauta y ninguna caja → bloqueado.
    b.exec("INSERT INTO paciente(id,id_publico,nombre,apellido1,centro_id,planta,habitacion) VALUES (3,'cccccccc-3333-4333-8333-333333333333','Sin','Cajas',1,'2','20')").unwrap();
    b.exec("INSERT INTO tratamiento(id, paciente_id, principio_activo, dosis_texto, cn_preferente, emblistable) VALUES (4,3,'Enalapril','10 mg','123456',1)").unwrap();
    pauta_simple(&t, 4, &[(1, 1.0)]);
    // Sin Planta: sin tratamientos.
    b.exec("INSERT INTO paciente(id,id_publico,nombre,apellido1,centro_id) VALUES (4,'dddddddd-4444-4444-8444-444444444444','Sin','Planta',1)").unwrap();
    // Fuera del lote.
    b.exec("INSERT INTO paciente(id,id_publico,nombre,apellido1,centro_id,estado) VALUES (5,'eeeeeeee-5555-4555-8555-555555555555','De','Baja',1,'baja')").unwrap();
    b.exec("INSERT INTO paciente(id,id_publico,nombre,apellido1,centro_id) VALUES (6,'ffffffff-6666-4666-8666-666666666666','Otro','Centro',2)").unwrap();
    t
}

fn peticion(actual: Option<i64>) -> PeticionLote {
    PeticionLote {
        centro_id: 1.0,
        desde: DESDE.into(),
        dias: 7.0,
        actual_paciente_id: actual.map(|x| x as f64),
        planta: None,
    }
}

pub(super) fn lote(t: &ContextoPruebas) -> LoteResidenciaDto {
    ok(residencia::lote_residencia(t, Some(&peticion(None))))
}

fn estados(l: &LoteResidenciaDto) -> Vec<(i64, E)> {
    l.grupos
        .iter()
        .flat_map(|g| g.filas.iter().map(|f| (f.paciente_id, f.estado)))
        .collect()
}

fn preparar_de(t: &ContextoPruebas, paciente: f64) -> PreparacionDto {
    let mut p = params();
    p.evaluacion.paciente_id = paciente;
    ok(ciclo::crear_preparacion(t, Some(&p)))
}

pub(super) fn validada_de(t: &ContextoPruebas, paciente: f64) -> PreparacionDto {
    let b = preparar_de(t, paciente);
    ok(ciclo::marcar_preparada(t, b.id as f64));
    ok(ciclo::validar_preparacion(t, b.id as f64, None))
}

pub(super) fn recoge(nombre: &str, doc: &str) -> RecogeLote {
    RecogeLote {
        nombre: nombre.into(),
        documento: Some(doc.into()),
        documento_extranjero: None,
        relacion: Some(RelacionRecoge::Residencia),
        firma_png: None,
        confirmar_no_autorizado: None,
    }
}

pub(super) fn pedir_entrega(ids: &[i64], r: RecogeLote) -> PeticionEntregaLote {
    PeticionEntregaLote {
        centro_id: 1.0,
        desde: DESDE.into(),
        dias: 7.0,
        preparacion_ids: ids.iter().map(|x| *x as f64).collect(),
        recoge: r,
        observaciones: None,
    }
}

#[test]
fn el_lote_lista_los_activos_del_centro_por_planta_con_el_estado_de_su_blister() {
    let t = montar_residencia();
    let l = lote(&t);
    assert_eq!(l.centro.id, 1);
    assert_eq!(
        (l.desde.as_str(), l.hasta.as_str(), l.dias),
        (DESDE, "2026-11-09", 7)
    );
    let plantas: Vec<Option<&str>> = l.grupos.iter().map(|g| g.planta.as_deref()).collect();
    assert_eq!(plantas, [Some("1"), Some("2"), None]);
    // Planta 1: hab. 3 (Luis) antes que la 12 (Ana). Ni la de baja ni el del otro centro.
    assert_eq!(
        estados(&l),
        [
            (2, E::SinEmpezar),
            (1, E::SinEmpezar),
            (3, E::Bloqueado),
            (4, E::Bloqueado)
        ]
    );
    let sin_cajas = &l.grupos[1].filas[0];
    assert!(!sin_cajas.motivos.is_empty());
    assert!(
        sin_cajas
            .motivos
            .iter()
            .any(|m| m.to_lowercase().contains("enalapril")),
        "{:?}",
        sin_cajas.motivos
    );
    assert_eq!(l.resumen.total, 4);
    assert_eq!((l.resumen.sin_empezar, l.resumen.bloqueado), (2, 2));
    assert_eq!(l.siguiente_paciente_id, Some(2));
    // Queda rastro de que se ha consultado el lote.
    assert!(t
        .auditadas
        .borrow()
        .iter()
        .any(|a| a.entidad == "centro" && a.accion == "ver"));
}

#[test]
fn cada_paso_del_blister_se_ve_en_el_lote_y_el_siguiente_salta_lo_hecho() {
    let t = montar_residencia();
    let b = preparar_de(&t, 1.0);
    let l = lote(&t);
    assert_eq!(estados(&l)[1], (1, E::PorLlenar));
    assert_eq!(l.grupos[0].filas[1].preparacion_id, Some(b.id));
    ok(ciclo::marcar_preparada(&t, b.id as f64));
    assert_eq!(estados(&lote(&t))[1], (1, E::PorValidar));
    ok(ciclo::validar_preparacion(&t, b.id as f64, None));
    let l = lote(&t);
    assert_eq!(estados(&l)[1], (1, E::Listo));
    assert_eq!(l.resumen.listo, 1);
    // Siguiente después de Luis (2): Ana ya está lista → no hay otro con trabajo que no sea Luis.
    let sig = ok(residencia::lote_residencia(&t, Some(&peticion(Some(2)))));
    assert_eq!(sig.siguiente_paciente_id, None);
    let sig = ok(residencia::lote_residencia(&t, Some(&peticion(Some(1)))));
    assert_eq!(sig.siguiente_paciente_id, Some(2));
}

#[test]
fn una_preparacion_anulada_no_cuenta_y_una_de_otro_periodo_bloquea_por_solape() {
    let t = montar_residencia();
    let b = preparar_de(&t, 1.0);
    ok(ciclo::anular_preparacion(
        &t,
        b.id as f64,
        "Error al elegir el periodo",
    ));
    assert_eq!(estados(&lote(&t))[1], (1, E::SinEmpezar));
    // Un borrador de Ana que empieza otro día no bloquea (tampoco al guardar otro); ya preparado, sí.
    let otro = ok(ciclo::crear_preparacion(&t, Some(&con("2026-11-05", 7.0))));
    assert_eq!(estados(&lote(&t))[1], (1, E::SinEmpezar));
    ok(ciclo::marcar_preparada(&t, otro.id as f64));
    let l = lote(&t);
    let ana = l.grupos[0]
        .filas
        .iter()
        .find(|f| f.paciente_id == 1)
        .unwrap();
    assert_eq!(ana.estado, E::Bloqueado, "{:?}", ana.motivos);
    assert!(
        ana.motivos.join(" ").contains("se solapa"),
        "{:?}",
        ana.motivos
    );
    assert_eq!(ana.preparacion_id, None);
}

#[test]
fn una_alerta_de_calidad_tras_validar_bloquea_en_el_lote() {
    let t = montar_residencia();
    validada_de(&t, 1.0);
    t.bd.exec(
        "INSERT INTO alerta_calidad(referencia, cn, lote) VALUES ('R_9/2026','123456','ENA1')",
    )
    .unwrap();
    let l = lote(&t);
    let ana = l.grupos[0]
        .filas
        .iter()
        .find(|f| f.paciente_id == 1)
        .unwrap();
    assert_eq!(ana.estado, E::Bloqueado);
    assert!(
        ana.motivos.join(" ").contains("R_9/2026"),
        "{:?}",
        ana.motivos
    );
}

#[test]
fn sin_consentimiento_se_puede_preparar_pero_no_validar_y_se_dice() {
    let t = montar_residencia();
    t.bd.exec("DELETE FROM documento_firmado WHERE paciente_id = 2")
        .unwrap();
    let l = lote(&t);
    let luis = &l.grupos[0].filas[0];
    assert_eq!(luis.estado, E::SinEmpezar);
    assert!(!luis.pendientes_validar.is_empty());
    let b = preparar_de(&t, 2.0);
    ok(ciclo::marcar_preparada(&t, b.id as f64));
    let luis = lote(&t).grupos[0].filas[0].clone();
    assert_eq!(luis.estado, E::Bloqueado);
}

#[test]
fn peticiones_de_lote_mal_formadas() {
    let t = montar_residencia();
    let mut p = peticion(None);
    p.centro_id = 99.0;
    assert_eq!(
        ko(residencia::lote_residencia(&t, Some(&p))).codigo,
        "NO_ENCONTRADO"
    );
    let mut p = peticion(None);
    p.desde = "2026-13-01".into();
    assert_eq!(
        ko(residencia::lote_residencia(&t, Some(&p))).codigo,
        "VALIDACION"
    );
    let mut p = peticion(None);
    p.dias = 29.0;
    assert_eq!(
        ko(residencia::lote_residencia(&t, Some(&p))).codigo,
        "VALIDACION"
    );
    assert_eq!(
        ko(residencia::lote_residencia(&t, None)).codigo,
        "VALIDACION"
    );
    usar(&t, RolUsuario::Tecnico);
    // Un técnico también trabaja con el lote (el rol sólo cuenta al validar).
    assert_eq!(estados(&lote(&t))[0], (2, E::SinEmpezar));
}

#[test]
fn entrega_por_lotes_solo_los_listos_cada_uno_con_su_entrega_y_dice_los_que_no() {
    let t = montar_residencia();
    let ana = validada_de(&t, 1.0);
    let luis = validada_de(&t, 2.0);
    let r = recoge("Recepción Inventada", "00000000T");
    // Sin confirmar: quien recoge no es autorizado de ninguno de los dos.
    let e = ko(residencia::entregar_lote(
        &t,
        Some(&pedir_entrega(&[ana.id, luis.id], r.clone())),
    ));
    assert_eq!(e.codigo, "RECOGE_NO_AUTORIZADO");
    assert!(e.mensaje.contains("2 de los 2"), "{}", e.mensaje);
    assert_eq!(cuenta(&t, "entrega"), 0);
    assert_eq!(cuenta(&t, "albaran_entrega"), 0);
    let mut r = r;
    r.confirmar_no_autorizado = Some(true);
    // Se pide también un id que no es del lote (999): no entra y se dice.
    let res = ok(residencia::entregar_lote(
        &t,
        Some(&pedir_entrega(&[ana.id, luis.id, 999], r)),
    ));
    let mut ids: Vec<i64> = res.entregados.iter().map(|x| x.preparacion_id).collect();
    ids.sort();
    assert_eq!(ids, [ana.id, luis.id]);
    assert_eq!(res.no_entregados.len(), 1);
    assert!(
        res.no_entregados[0]
            .motivo
            .contains("No es un blíster de este centro"),
        "{}",
        res.no_entregados[0].motivo
    );
    // Por debajo: una entrega por blíster, con quién recoge, enlazadas al albarán del centro.
    assert_eq!(cuenta(&t, "entrega"), 2);
    assert_eq!(cuenta(&t, "albaran_linea"), 2);
    let filas: Vec<(String, String, String, i64, i64)> = {
        let mut st = t.bd.prepare("SELECT entregado_a, recoge_documento, recoge_relacion, recoge_no_autorizado, entregado_por FROM entrega ORDER BY id").unwrap();
        st.query_map([], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))
        })
        .unwrap()
        .map(|x| x.unwrap())
        .collect()
    };
    for f in &filas {
        assert_eq!(
            f,
            &(
                "Recepción Inventada".into(),
                "00000000T".into(),
                "residencia".into(),
                1,
                uid(&t, RolUsuario::Farmaceutico)
            )
        );
    }
    let (desde, dias, noaut): (String, i64, i64) =
        t.bd.query_row(
            "SELECT periodo_desde, periodo_dias, recibido_no_autorizado FROM albaran_entrega",
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .unwrap();
    assert_eq!((desde.as_str(), dias, noaut), (DESDE, 7, 1));
    // Auditoría: cada blíster, cada paciente y el lote.
    let a = t.auditadas.borrow();
    assert_eq!(
        a.iter()
            .filter(|x| x.entidad == "preparacion" && x.accion == "entregar")
            .count(),
        2
    );
    assert_eq!(
        a.iter()
            .filter(|x| x.entidad == "paciente" && x.accion == "entregar")
            .count(),
        2
    );
    assert_eq!(
        a.iter()
            .filter(|x| x.entidad == "centro" && x.accion == "entregar_lote")
            .count(),
        1
    );
    drop(a);
    // En el lote ya salen entregados, y no se pueden entregar otra vez.
    let l = lote(&t);
    assert_eq!(l.resumen.entregado, 2);
    let mut r = recoge("Recepción Inventada", "00000000T");
    r.confirmar_no_autorizado = Some(true);
    let e = ko(residencia::entregar_lote(
        &t,
        Some(&pedir_entrega(&[ana.id], r)),
    ));
    assert_eq!(e.codigo, "NADA_QUE_ENTREGAR");
}

#[test]
fn en_la_entrega_por_lotes_no_entra_lo_que_no_esta_listo() {
    let t = montar_residencia();
    let ana = validada_de(&t, 1.0);
    let luis = preparar_de(&t, 2.0); // a medio preparar
    let mut r = recoge("Recepción Inventada", "00000000T");
    r.confirmar_no_autorizado = Some(true);
    let res = ok(residencia::entregar_lote(
        &t,
        Some(&pedir_entrega(&[ana.id, luis.id], r.clone())),
    ));
    assert_eq!(res.entregados.len(), 1);
    assert_eq!(res.entregados[0].paciente_id, 1);
    assert_eq!(res.no_entregados.len(), 1);
    assert_eq!(res.no_entregados[0].paciente_id, 2);
    assert_eq!(res.no_entregados[0].estado, E::PorLlenar);
    assert_eq!(
        json(&ok(ciclo::obtener_preparacion(&t, luis.id as f64)).preparacion)["estado"],
        "borrador"
    );
    // Sólo con lo que no está listo: nada.
    let e = ko(residencia::entregar_lote(
        &t,
        Some(&pedir_entrega(&[luis.id], r)),
    ));
    assert_eq!(e.codigo, "NADA_QUE_ENTREGAR");
}

#[test]
fn en_la_entrega_por_lotes_una_alerta_frena_ese_blister_y_los_demas_siguen() {
    let t = montar_residencia();
    let ana = validada_de(&t, 1.0);
    let luis = validada_de(&t, 2.0);
    // Alerta sobre el enalapril de Ana (Luis sólo toma metformina de otro lote).
    t.bd.exec(
        "INSERT INTO alerta_calidad(referencia, cn, lote) VALUES ('R_9/2026','123456','ENA1')",
    )
    .unwrap();
    let mut r = recoge("Recepción Inventada", "00000000T");
    r.confirmar_no_autorizado = Some(true);
    let res = ok(residencia::entregar_lote(
        &t,
        Some(&pedir_entrega(&[ana.id, luis.id], r)),
    ));
    assert_eq!(
        res.entregados
            .iter()
            .map(|x| x.paciente_id)
            .collect::<Vec<_>>(),
        [2]
    );
    assert_eq!(res.no_entregados.len(), 1);
    assert_eq!(res.no_entregados[0].paciente_id, 1);
    assert!(res.no_entregados[0].motivo.contains("R_9/2026"));
    assert_eq!(
        json(&ok(ciclo::obtener_preparacion(&t, ana.id as f64)).preparacion)["estado"],
        "validado"
    );
}

#[test]
fn en_la_entrega_por_lotes_un_autorizado_no_necesita_confirmacion_en_ese_paciente() {
    let t = montar_residencia();
    let ana = validada_de(&t, 1.0);
    let luis = validada_de(&t, 2.0);
    for p in [1, 2] {
        t.bd.run("INSERT INTO contacto(paciente_id,tipo,nombre,dni_nie,autorizado_recoger) VALUES (?, 'centro', 'Recepción Inventada', '00000000T', 1)", [p]).unwrap();
    }
    let r = recoge("Recepción Inventada", "00000000-t");
    let res = ok(residencia::entregar_lote(
        &t,
        Some(&pedir_entrega(&[ana.id, luis.id], r)),
    ));
    assert_eq!(res.entregados.len(), 2);
    let (noaut, contactos): (i64, i64) =
        t.bd.query_row(
            "SELECT sum(recoge_no_autorizado), count(contacto_id) FROM entrega",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap();
    assert_eq!((noaut, contactos), (0, 2));
}

#[test]
fn en_la_entrega_por_lotes_el_documento_es_obligatorio_y_se_comprueba() {
    let t = montar_residencia();
    let ana = validada_de(&t, 1.0);
    let mut r = recoge("Recepción Inventada", "00000000A");
    r.confirmar_no_autorizado = Some(true);
    assert_eq!(
        ko(residencia::entregar_lote(
            &t,
            Some(&pedir_entrega(&[ana.id], r.clone()))
        ))
        .codigo,
        "DOCUMENTO_LETRA_INCORRECTA"
    );
    r.documento = None;
    assert_eq!(
        ko(residencia::entregar_lote(
            &t,
            Some(&pedir_entrega(&[ana.id], r.clone()))
        ))
        .codigo,
        "RECOGE_SIN_DOCUMENTO"
    );
    r.documento = Some("00000000T".into());
    r.relacion = Some(RelacionRecoge::Paciente);
    assert_eq!(
        ko(residencia::entregar_lote(
            &t,
            Some(&pedir_entrega(&[ana.id], r.clone()))
        ))
        .codigo,
        "VALIDACION"
    );
    r.relacion = None; // por defecto, la residencia
    assert_eq!(
        ko(residencia::entregar_lote(
            &t,
            Some(&pedir_entrega(&[], r.clone()))
        ))
        .codigo,
        "VALIDACION"
    );
    ok(residencia::entregar_lote(
        &t,
        Some(&pedir_entrega(&[ana.id], r)),
    ));
    let rel: String =
        t.bd.query_row("SELECT recoge_relacion FROM entrega", [], |r| r.get(0))
            .unwrap();
    assert_eq!(rel, "residencia");
}

#[test]
fn hoja_por_planta_y_justificante_del_lote() {
    let t = montar_residencia();
    let ana = validada_de(&t, 1.0);
    let hoja = ok(residencia::vista_hoja_lote(&t, Some(&peticion(None))));
    assert!(hoja.imprimible);
    assert_eq!(hoja.html.matches("<section class=\"hoja\">").count(), 3);
    assert!(hoja.html.contains("Planta 1"));
    assert!(hoja.html.contains("Sin planta anotada"));
    assert!(hoja.html.contains("Listo para entregar"));
    assert!(hoja.html.contains("Sin empezar"));
    assert!(hoja.html.contains("Bloqueado"));
    let mut p = peticion(None);
    p.planta = Some(" 2 ".into());
    let hoja2 = ok(residencia::vista_hoja_lote(&t, Some(&p)));
    assert_eq!(hoja2.html.matches("<section class=\"hoja\">").count(), 1);
    assert!(hoja2.html.contains("Sin Cajas"));
    assert!(!hoja2.html.contains("Ana López"));
    p.planta = Some("9".into());
    assert_eq!(
        ko(residencia::vista_hoja_lote(&t, Some(&p))).codigo,
        "VALIDACION"
    );

    let mut r = recoge("Recepción Inventada", "00000000T");
    r.confirmar_no_autorizado = Some(true);
    r.firma_png = Some("data:image/png;base64,iVBORw0KGgoAAAAA".into());
    let res = ok(residencia::entregar_lote(
        &t,
        Some(&pedir_entrega(&[ana.id], r)),
    ));
    let j = ok(residencia::vista_justificante_lote(
        &t,
        res.albaran_id as f64,
    ));
    assert!(j.imprimible);
    assert!(j.html.contains("Residencia Los Olmos (inventada)"));
    assert!(j.html.contains("Recepción Inventada"));
    assert!(j.html.contains("Ana López Pérez"));
    assert!(j.html.contains("******00T"));
    assert!(!j.html.contains("00000000T"));
    assert!(j.html.contains("data:image/png;base64,iVBORw0KGgoAAAAA"));
    for prohibido in ["SPD", "borrador", "artículo", "RGPD"] {
        assert!(!j.html.contains(prohibido), "{prohibido}");
    }
    assert_eq!(
        ko(residencia::vista_justificante_lote(&t, 999.0)).codigo,
        "NO_ENCONTRADO"
    );
}

#[test]
fn albaran_de_la_entrega_por_lotes_con_huecos_para_firma_y_sello() {
    use crate::preparacion::flujo;
    let t = montar_residencia();
    let ana = validada_de(&t, 1.0);
    let luis = validada_de(&t, 2.0);
    assert!(ok(flujo::listar_albaranes(&t, None)).is_empty());
    let mut r = recoge("Recepción Inventada", "00000000T");
    r.confirmar_no_autorizado = Some(true);
    let res = ok(residencia::entregar_lote(
        &t,
        Some(&pedir_entrega(&[ana.id, luis.id], r)),
    ));
    let lista = ok(flujo::listar_albaranes(&t, Some(1.0)));
    assert_eq!(lista.len(), 1);
    assert_eq!((lista[0].id, lista[0].blisteres), (res.albaran_id, 2));
    assert!(ok(flujo::listar_albaranes(&t, Some(2.0))).is_empty());
    let a = ok(flujo::vista_albaran_entrega(&t, res.albaran_id as f64));
    assert!(a.imprimible);
    for esperado in [
        "Albarán de entrega",
        "Residencia Los Olmos (inventada)",
        "Recepción Inventada",
        "Ana López Pérez",
        "Luis Gómez",
        "Firma de quien recoge",
        "Sello del centro",
        &ana.id_publico.replace('-', "")[..8].to_uppercase(),
    ] {
        assert!(a.html.contains(esperado), "{esperado}");
    }
    // Texto genérico: sin la marca del programa ni citas legales sin contrastar; el documento no sale.
    for prohibido in ["SPD", "borrador", "artículo", "RGPD", "00000000T"] {
        assert!(!a.html.contains(prohibido), "{prohibido}");
    }
    assert_eq!(
        ko(flujo::vista_albaran_entrega(&t, 999.0)).codigo,
        "NO_ENCONTRADO"
    );
}
