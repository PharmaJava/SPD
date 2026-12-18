//! Lote de residencia: estado de cada blíster, orden de trabajo, siguiente paciente y entrega por lotes.

use crate::lote_residencia::*;
use crate::preparacion::{Bloqueo, CodigoBloqueo};

use EstadoBlisterLote as E;
use EstadoPreparacionLote as P;

fn b(codigo: CodigoBloqueo, texto: &str) -> Bloqueo {
    Bloqueo {
        codigo,
        texto: texto.into(),
    }
}

fn fila(id: i64, nombre: &str, planta: Option<&str>, hab: Option<&str>, estado: E) -> FilaLote {
    FilaLote {
        paciente_id: id,
        nombre: nombre.into(),
        planta: planta.map(str::to_string),
        habitacion: hab.map(str::to_string),
        estado,
        preparacion_id: matches!(
            estado,
            E::Listo | E::Entregado | E::PorValidar | E::PorLlenar
        )
        .then_some(id * 10),
        id_publico: None,
        motivos: if estado == E::Bloqueado {
            vec!["Faltan 3 unidades de Omeprazol.".into()]
        } else {
            vec![]
        },
        pendientes_validar: vec![],
    }
}

#[test]
fn sin_preparacion_sin_bloqueos_es_sin_empezar() {
    let c = clasificar(None, &[], &[]);
    assert_eq!(c.estado, E::SinEmpezar);
    assert!(c.motivos.is_empty());
}

#[test]
fn un_bloqueo_que_impide_preparar_bloquea_con_su_motivo() {
    let c = clasificar(
        None,
        &[
            b(CodigoBloqueo::UnidadesInsuficientes, "Faltan 3 unidades."),
            b(CodigoBloqueo::UnidadesInsuficientes, "Faltan 3 unidades."),
        ],
        &[],
    );
    assert_eq!(c.estado, E::Bloqueado);
    assert_eq!(c.motivos, ["Faltan 3 unidades."]);
    // También a medio llenar y ya preparado: el bloqueo manda.
    for p in [P::Borrador, P::Preparado] {
        let c = clasificar(
            Some(p),
            &[b(CodigoBloqueo::CajaCaducaEnPeriodo, "La caja caduca.")],
            &[],
        );
        assert_eq!(c.estado, E::Bloqueado, "{p:?}");
    }
}

#[test]
fn el_bloqueo_por_rol_no_cuenta_es_de_quien_mira() {
    let r = [b(
        CodigoBloqueo::RolNoPuedeValidar,
        "Sólo un farmacéutico valida.",
    )];
    assert_eq!(clasificar(None, &r, &[]).estado, E::SinEmpezar);
    assert_eq!(clasificar(Some(P::Borrador), &r, &[]).estado, E::PorLlenar);
    assert_eq!(
        clasificar(Some(P::Preparado), &r, &[]).estado,
        E::PorValidar
    );
}

#[test]
fn consentimiento_pendiente_deja_preparar_pero_bloquea_al_ir_a_validar() {
    let cons = [b(
        CodigoBloqueo::ConsentimientoNoVigente,
        "Falta el consentimiento.",
    )];
    let c = clasificar(None, &cons, &[]);
    assert_eq!(c.estado, E::SinEmpezar);
    assert_eq!(c.pendientes_validar, ["Falta el consentimiento."]);
    assert_eq!(
        clasificar(Some(P::Borrador), &cons, &[]).estado,
        E::PorLlenar
    );
    let c = clasificar(Some(P::Preparado), &cons, &[]);
    assert_eq!(c.estado, E::Bloqueado);
    assert_eq!(c.motivos, ["Falta el consentimiento."]);
}

#[test]
fn posible_alergia_no_bloquea_la_lista_la_revisa_el_farmaceutico_al_validar() {
    let al = [b(
        CodigoBloqueo::AlergiaSinConfirmar,
        "Posible alergia a amoxicilina.",
    )];
    let c = clasificar(Some(P::Preparado), &al, &[]);
    assert_eq!(c.estado, E::PorValidar);
    assert_eq!(c.pendientes_validar, ["Posible alergia a amoxicilina."]);
}

#[test]
fn validado_es_listo_salvo_alerta_de_calidad_y_entregado_es_entregado() {
    assert_eq!(clasificar(Some(P::Validado), &[], &[]).estado, E::Listo);
    let c = clasificar(
        Some(P::Validado),
        &[],
        &["Alerta R_1/2026 sobre el lote X.".into()],
    );
    assert_eq!(c.estado, E::Bloqueado);
    assert_eq!(c.motivos, ["Alerta R_1/2026 sobre el lote X."]);
    // Los bloqueos de evaluación no tocan a un validado ni a un entregado.
    let x = [b(CodigoBloqueo::UnidadesInsuficientes, "Faltan.")];
    assert_eq!(clasificar(Some(P::Validado), &x, &[]).estado, E::Listo);
    assert_eq!(
        clasificar(Some(P::Entregado), &x, &["a".into()]).estado,
        E::Entregado
    );
}

#[test]
fn orden_natural_de_plantas_y_habitaciones() {
    use std::cmp::Ordering::*;
    assert_eq!(comparar_natural("2", "10"), Less);
    assert_eq!(comparar_natural("Hab. 10", "hab. 9"), Greater);
    assert_eq!(comparar_natural("12b", "12a"), Greater);
    assert_eq!(comparar_natural("3", "planta"), Less);
    // Iguales sin tildes ni mayúsculas: no se dan por iguales (orden estable), pero van juntos.
    assert_ne!(comparar_natural("Ático", "atico"), Equal);
    assert_eq!(comparar_natural("Ático 2", "atico 10"), Less);
    assert_eq!(comparar_natural("007", "8"), Less);
}

#[test]
fn agrupa_por_planta_ordena_por_habitacion_y_deja_sin_planta_al_final() {
    let filas = vec![
        fila(1, "Zoe", None, Some("3"), E::SinEmpezar),
        fila(2, "Luis", Some("1"), Some("10"), E::Listo),
        fila(3, "Ana", Some("1"), Some("2"), E::PorLlenar),
        fila(4, "Eva", Some("Baja"), Some("1"), E::Bloqueado),
        fila(5, "Pepe", Some(" baja "), None, E::SinEmpezar),
        fila(6, "Berta", Some("1"), Some("2"), E::Listo),
        fila(7, "Carla", Some(""), Some("1"), E::Listo),
    ];
    let g = ordenar_y_agrupar(filas);
    let resumen: Vec<(Option<String>, Vec<i64>)> = g
        .iter()
        .map(|g| {
            (
                g.planta.clone(),
                g.filas.iter().map(|f| f.paciente_id).collect(),
            )
        })
        .collect();
    assert_eq!(
        resumen,
        vec![
            (Some("1".into()), vec![3, 6, 2]), // hab. 2 (Ana, Berta) antes que la 10
            (Some("Baja".into()), vec![4, 5]), // «Baja» y « baja » son la misma; sin habitación al final
            (None, vec![7, 1]),                // planta vacía = sin planta
        ]
    );
    // La planta y la habitación quedan limpias.
    assert_eq!(g[1].filas[1].planta.as_deref(), Some("baja"));
    assert_eq!(g[2].filas[0].planta, None);
}

#[test]
fn siguiente_por_preparar_salta_bloqueados_y_listos_y_da_la_vuelta() {
    let filas = vec![
        fila(1, "A", None, None, E::Listo),
        fila(2, "B", None, None, E::SinEmpezar),
        fila(3, "C", None, None, E::Bloqueado),
        fila(4, "D", None, None, E::PorValidar),
        fila(5, "E", None, None, E::Entregado),
        fila(6, "F", None, None, E::PorLlenar),
    ];
    assert_eq!(siguiente_por_preparar(&filas, None), Some(2));
    assert_eq!(siguiente_por_preparar(&filas, Some(2)), Some(4));
    assert_eq!(siguiente_por_preparar(&filas, Some(4)), Some(6));
    assert_eq!(siguiente_por_preparar(&filas, Some(6)), Some(2));
    // Desde uno que no tiene trabajo (o que no está en la lista), el primero pendiente después de él.
    assert_eq!(siguiente_por_preparar(&filas, Some(3)), Some(4));
    assert_eq!(siguiente_por_preparar(&filas, Some(99)), Some(2));
    // Nunca vuelve al mismo.
    let uno = vec![
        fila(1, "A", None, None, E::SinEmpezar),
        fila(2, "B", None, None, E::Listo),
    ];
    assert_eq!(siguiente_por_preparar(&uno, Some(1)), None);
    assert_eq!(siguiente_por_preparar(&[], None), None);
}

#[test]
fn la_entrega_por_lotes_solo_lleva_los_listos_y_dice_por_que_no_los_demas() {
    let mut sin_prep = fila(7, "G", None, None, E::Listo);
    sin_prep.preparacion_id = None;
    let filas = vec![
        fila(1, "A", None, None, E::Listo),
        fila(2, "B", None, None, E::SinEmpezar),
        fila(3, "C", None, None, E::Bloqueado),
        fila(4, "D", None, None, E::PorValidar),
        fila(5, "E", None, None, E::Entregado),
        fila(6, "F", None, None, E::PorLlenar),
        sin_prep,
    ];
    let (entran, fuera) = seleccion_entrega(&filas);
    assert_eq!(entran, [10]);
    let f: Vec<(i64, E)> = fuera.iter().map(|x| (x.paciente_id, x.estado)).collect();
    assert_eq!(
        f,
        [
            (2, E::SinEmpezar),
            (3, E::Bloqueado),
            (4, E::PorValidar),
            (6, E::PorLlenar),
            (7, E::Listo)
        ]
    );
    assert!(
        fuera[1].motivo.contains("Faltan 3 unidades"),
        "{}",
        fuera[1].motivo
    );
    assert!(fuera[2].motivo.contains("no está validado"));
    assert!(fuera.iter().all(|x| !x.motivo.is_empty()));
}

#[test]
fn estados_como_texto_y_etiqueta() {
    for e in [
        E::SinEmpezar,
        E::Bloqueado,
        E::PorLlenar,
        E::PorValidar,
        E::Listo,
        E::Entregado,
    ] {
        assert_eq!(serde_json::to_value(e).unwrap(), e.como_str());
        assert!(!e.etiqueta().is_empty());
    }
    assert!(E::SinEmpezar.pendiente_de_preparar());
    assert!(!E::Bloqueado.pendiente_de_preparar());
    assert!(!E::Listo.pendiente_de_preparar());
}

#[test]
fn medicamento_omitido_no_bloquea_la_lista_lo_acepta_el_farmaceutico_al_validar() {
    let om = [b(
        CodigoBloqueo::OmisionSinAceptar,
        "Este blíster sale SIN Inventadol (sin existencias).",
    )];
    let c = clasificar(Some(P::Preparado), &om, &[]);
    assert_eq!(c.estado, E::PorValidar);
    assert_eq!(
        c.pendientes_validar,
        ["Este blíster sale SIN Inventadol (sin existencias)."]
    );
    // Una omisión mal hecha (sin motivo) sí bloquea.
    let mal = [b(CodigoBloqueo::OmisionInvalida, "Falta el motivo.")];
    assert_eq!(
        clasificar(Some(P::Preparado), &mal, &[]).estado,
        E::Bloqueado
    );
}
