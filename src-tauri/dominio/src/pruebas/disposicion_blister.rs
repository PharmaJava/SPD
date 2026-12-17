//! Traducción de `tests/disposicion-blister.test.ts`.

use crate::disposicion_blister::{
    buscar_celda, construir_mapas, orden_llenado, ubicar_toma, InicioDia, MapaBlister,
    OpcionesDisposicionParcial, PosicionInicial, SentidoTomas, DISPOSICION_POR_DEFECTO,
};
use crate::tipos::MomentoToma;

fn mom(id: i64, nombre: &str, orden: f64) -> MomentoToma {
    MomentoToma {
        id,
        nombre: nombre.into(),
        orden,
        hora: None,
    }
}
fn m_() -> Vec<MomentoToma> {
    vec![
        mom(1, "Desayuno", 1.0),
        mom(2, "Comida", 2.0),
        mom(3, "Cena", 3.0),
        mom(4, "Noche", 4.0),
    ]
}
// 2026-11-04 es miércoles; 2026-11-02 es lunes
const MIE: &str = "2026-11-04";
const LUN: &str = "2026-11-02";

/// Días fijos de la semana, pedido explícitamente (ya no es lo de por defecto).
fn op() -> OpcionesDisposicionParcial {
    OpcionesDisposicionParcial {
        inicio_dia: Some(InicioDia::Convencional),
        ..OpcionesDisposicionParcial::default()
    }
}
fn crono() -> OpcionesDisposicionParcial {
    OpcionesDisposicionParcial {
        inicio_dia: Some(InicioDia::Cronologico),
        ..OpcionesDisposicionParcial::default()
    }
}
fn fechas(m: &MapaBlister) -> Vec<Option<String>> {
    m.filas.iter().map(|f| f.fecha.clone()).collect()
}
fn sv(xs: &[&str]) -> Vec<Option<String>> {
    xs.iter().map(|x| Some(x.to_string())).collect()
}

#[test]
fn convencional_filas_lunes_a_domingo_periodo_que_empieza_en_miercoles() {
    let m = &construir_mapas(MIE, 7.0, &m_(), op()).unwrap()[0];
    assert_eq!(
        m.filas.iter().map(|f| f.dia_semana).collect::<Vec<_>>(),
        (1..=7).map(Some).collect::<Vec<_>>()
    );
    assert_eq!(
        fechas(m),
        sv(&[
            "2026-11-09",
            "2026-11-10",
            "2026-11-04",
            "2026-11-05",
            "2026-11-06",
            "2026-11-07",
            "2026-11-08"
        ])
    );
    assert_eq!(m.celdas.len(), 28);
}

#[test]
fn cronologico_la_primera_fila_es_el_primer_dia() {
    let m = &construir_mapas(MIE, 7.0, &m_(), crono()).unwrap()[0];
    assert_eq!(
        fechas(m),
        sv(&[
            "2026-11-04",
            "2026-11-05",
            "2026-11-06",
            "2026-11-07",
            "2026-11-08",
            "2026-11-09",
            "2026-11-10"
        ])
    );
    assert_eq!(m.filas[0].dia_semana, Some(3));
}

#[test]
fn semana_que_empieza_en_lunes_ambos_modos_coinciden() {
    let a = fechas(&construir_mapas(LUN, 7.0, &m_(), op()).unwrap()[0]);
    let b = fechas(&construir_mapas(LUN, 7.0, &m_(), crono()).unwrap()[0]);
    assert_eq!(a, b);
}

#[test]
fn sentido_de_las_tomas_derecha_a_izquierda_invierte_columnas() {
    let o = OpcionesDisposicionParcial {
        sentido_tomas: Some(SentidoTomas::DerechaIzquierda),
        ..op()
    };
    let m = &construir_mapas(LUN, 7.0, &m_(), o).unwrap()[0];
    assert_eq!(
        m.columnas
            .iter()
            .map(|c| c.nombre.as_str())
            .collect::<Vec<_>>(),
        ["Noche", "Cena", "Comida", "Desayuno"]
    );
}

#[test]
fn rotar_180_invierte_filas_y_columnas_no_pierde_ninguna_toma() {
    let normal = construir_mapas(LUN, 7.0, &m_(), op()).unwrap().remove(0);
    let o = OpcionesDisposicionParcial {
        rotar180: Some(true),
        ..op()
    };
    let rot = construir_mapas(LUN, 7.0, &m_(), o).unwrap().remove(0);
    let mut inv = fechas(&normal);
    inv.reverse();
    assert_eq!(fechas(&rot), inv);
    let mut ids: Vec<i64> = normal.columnas.iter().map(|c| c.id).collect();
    ids.reverse();
    assert_eq!(rot.columnas.iter().map(|c| c.id).collect::<Vec<_>>(), ids);
    assert_eq!(rot.celdas.len(), normal.celdas.len());
}

#[test]
fn rotar_y_derecha_izquierda_se_anulan_en_las_columnas() {
    let o = OpcionesDisposicionParcial {
        rotar180: Some(true),
        sentido_tomas: Some(SentidoTomas::DerechaIzquierda),
        ..op()
    };
    let m = &construir_mapas(LUN, 7.0, &m_(), o).unwrap()[0];
    assert_eq!(
        m.columnas.iter().map(|c| c.id).collect::<Vec<_>>(),
        [1, 2, 3, 4]
    );
}

#[test]
fn periodo_de_14_dias_dos_blisteres_cada_fecha_una_sola_vez() {
    for modo in [InicioDia::Convencional, InicioDia::Cronologico] {
        let o = OpcionesDisposicionParcial {
            inicio_dia: Some(modo),
            ..op()
        };
        let mapas = construir_mapas(MIE, 14.0, &m_(), o).unwrap();
        assert_eq!(mapas.len(), 2);
        let fs: Vec<String> = mapas
            .iter()
            .flat_map(|m| m.filas.iter().filter_map(|f| f.fecha.clone()))
            .collect();
        assert_eq!(fs.len(), 14);
        assert_eq!(
            fs.iter().collect::<std::collections::HashSet<_>>().len(),
            14
        );
        assert_eq!(mapas[1].desde, "2026-11-11");
        assert_eq!(mapas[1].hasta, "2026-11-17");
    }
}

#[test]
fn periodo_parcial_filas_sin_usar_quedan_marcadas() {
    let m = &construir_mapas(LUN, 3.0, &m_(), crono()).unwrap()[0];
    assert_eq!(m.celdas.iter().filter(|c| c.usada).count(), 12);
    assert_eq!(m.celdas.iter().filter(|c| !c.usada).count(), 16);
    let c = &construir_mapas(LUN, 3.0, &m_(), op()).unwrap()[0];
    assert_eq!(c.filas.iter().filter(|f| f.fecha.is_none()).count(), 4); // jue-dom sin usar
}

#[test]
fn buscar_celda_y_ubicar_toma_encuentran_la_celda_correcta() {
    let mapas = construir_mapas(MIE, 14.0, &m_(), op()).unwrap();
    let u = ubicar_toma(&mapas, "2026-11-12", 3).unwrap();
    assert_eq!(u.mapa.indice, 1);
    assert_eq!(u.celda.fecha.as_deref(), Some("2026-11-12"));
    assert_eq!(u.celda.momento_id, 3);
    assert!(ubicar_toma(&mapas, "2026-12-25", 3).is_none());
    assert!(buscar_celda(&mapas[0], "2026-11-04", 99).is_none());
}

#[test]
fn orden_llenado_empieza_por_el_lado_elegido() {
    let m = &construir_mapas(LUN, 7.0, &m_(), op()).unwrap()[0];
    let izq = orden_llenado(m, PosicionInicial::Izquierda);
    let der = orden_llenado(m, PosicionInicial::Derecha);
    assert_eq!(izq[0].columna, 0);
    assert_eq!(der[0].columna, 3);
    assert_eq!(izq.len(), 28);
    assert_eq!(izq[0].fila, der[0].fila);
}

#[test]
fn momentos_desordenados_se_ordenan_por_orden() {
    let m0 = m_();
    let desordenados = [m0[2].clone(), m0[0].clone(), m0[3].clone(), m0[1].clone()];
    let m = &construir_mapas(LUN, 7.0, &desordenados, op()).unwrap()[0];
    assert_eq!(
        m.columnas.iter().map(|c| c.id).collect::<Vec<_>>(),
        [1, 2, 3, 4]
    );
}

#[test]
fn un_solo_momento_de_toma() {
    let m = &construir_mapas(LUN, 7.0, &m_()[..1], op()).unwrap()[0];
    assert_eq!(m.celdas.len(), 7);
}

#[test]
fn cruce_de_ano_y_bisiesto() {
    let m = &construir_mapas("2027-12-27", 7.0, &m_(), crono()).unwrap()[0];
    assert_eq!(m.hasta, "2028-01-02");
    let b = &construir_mapas("2028-02-26", 7.0, &m_(), crono()).unwrap()[0];
    assert!(b
        .filas
        .iter()
        .any(|f| f.fecha.as_deref() == Some("2028-02-29")));
}

#[test]
fn entradas_invalidas_lanzan_error() {
    let m = m_();
    assert!(construir_mapas("2026-02-30", 7.0, &m, op())
        .unwrap_err()
        .contains("Fecha"));
    assert!(construir_mapas(LUN, 0.0, &m, op())
        .unwrap_err()
        .contains("días"));
    assert!(construir_mapas(LUN, 7.5, &m, op())
        .unwrap_err()
        .contains("días"));
    assert!(construir_mapas(LUN, 400.0, &m, op())
        .unwrap_err()
        .contains("días"));
    assert!(construir_mapas(LUN, 7.0, &[], op())
        .unwrap_err()
        .contains("momento"));
    assert!(
        construir_mapas(LUN, 7.0, &[m[0].clone(), m[0].clone()], op())
            .unwrap_err()
            .contains("repetidos")
    );
}

#[test]
fn la_disposicion_por_defecto_empieza_en_el_primer_dia_del_periodo_sin_rotar() {
    // Decisión del farmacéutico: la primera fila es el primer día de la toma.
    let d = DISPOSICION_POR_DEFECTO;
    assert_eq!(d.inicio_dia, InicioDia::Cronologico);
    assert!(!d.rotar180);
    // Sin opciones: un periodo que empieza en miércoles pone el miércoles en la primera fila.
    let m = &construir_mapas(MIE, 7.0, &m_(), OpcionesDisposicionParcial::default()).unwrap()[0];
    assert_eq!(m.filas[0].fecha.as_deref(), Some(MIE));
}
