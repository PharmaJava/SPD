//! Traducción de `tests/consumo-envases.test.ts`.
use crate::consumo_envases::*;
use crate::tipos::{Envase, EstadoEnvase};

pub(super) fn caja(id: i64, lote: &str, caducidad: &str, unidades_restantes: f64) -> Envase {
    Envase {
        id,
        tratamiento_id: 1,
        cn: "654321".into(),
        lote: lote.into(),
        caducidad: caducidad.into(),
        numero_serie: None,
        unidades_restantes,
        estado: EstadoEnvase::EnUso,
        paciente_id: None,
        aparte: None,
    }
}
fn con_estado(e: Envase, estado: EstadoEnvase) -> Envase {
    Envase { estado, ..e }
}
fn op() -> OpcionesReparto {
    OpcionesReparto {
        fecha_preparacion: "2026-11-02".into(),
        fecha_fin_periodo: "2026-11-15".into(),
        alertas: None,
    }
}
fn a(envase_id: i64, unidades: f64) -> Asignacion {
    Asignacion {
        envase_id,
        unidades,
    }
}
fn lc(envase_id: i64, unidades: f64) -> LineaConsumo {
    LineaConsumo {
        envase_id,
        unidades,
    }
}

#[test]
fn fefo_primero_la_que_caduca_antes() {
    let r = repartir_unidades(
        &[
            caja(1, "A", "2028-01-31", 30.0),
            caja(2, "B", "2027-06-30", 30.0),
        ],
        10.0,
        &op(),
    );
    assert!(r.ok);
    assert_eq!(r.asignaciones, vec![a(2, 10.0)]);
}

#[test]
fn fefo_con_dos_lotes_agota_la_primera_y_sigue_con_la_segunda() {
    let r = repartir_unidades(
        &[
            caja(1, "A", "2028-01-31", 30.0),
            caja(2, "B", "2027-06-30", 6.0),
        ],
        10.0,
        &op(),
    );
    assert_eq!(r.asignaciones, vec![a(2, 6.0), a(1, 4.0)]);
}

#[test]
fn desempate_misma_caducidad_menos_unidades_restantes_primero() {
    let r = repartir_unidades(
        &[
            caja(1, "A", "2027-06-30", 20.0),
            caja(2, "B", "2027-06-30", 5.0),
        ],
        3.0,
        &op(),
    );
    assert_eq!(r.asignaciones, vec![a(2, 3.0)]);
}

#[test]
fn desempate_final_mismas_caducidad_y_unidades_id_menor() {
    let r = repartir_unidades(
        &[
            caja(7, "A", "2027-06-30", 5.0),
            caja(3, "B", "2027-06-30", 5.0),
        ],
        2.0,
        &op(),
    );
    assert_eq!(r.asignaciones, vec![a(3, 2.0)]);
}

#[test]
fn caja_que_caduca_a_mitad_del_periodo_se_excluye_y_se_explica() {
    let r = repartir_unidades(
        &[
            caja(1, "A", "2026-11-10", 30.0),
            caja(2, "B", "2027-06-30", 30.0),
        ],
        10.0,
        &op(),
    );
    assert_eq!(r.asignaciones, vec![a(2, 10.0)]);
    let t = r.avisos.join(" ");
    let i = t.find("caduca el 2026-11-10").expect("aviso");
    assert!(t[i..].contains("no se usa"));
}

#[test]
fn caja_que_caduca_exactamente_el_fin_del_periodo_si_se_usa() {
    assert!(repartir_unidades(&[caja(1, "A", "2026-11-15", 30.0)], 5.0, &op()).ok);
}

#[test]
fn blister_con_dos_lotes_14_unidades_3_en_a_y_11_en_b() {
    let r = repartir_unidades(
        &[
            caja(1, "A", "2027-01-31", 3.0),
            caja(2, "B", "2027-09-30", 40.0),
        ],
        14.0,
        &op(),
    );
    assert!(r.ok);
    assert_eq!(r.asignaciones, vec![a(1, 3.0), a(2, 11.0)]);
    assert_eq!(r.faltan, 0.0);
}

#[test]
fn fracciones_0_5_sin_error_de_coma_flotante() {
    let r = repartir_unidades(
        &[
            caja(1, "A", "2027-01-31", 0.5),
            caja(2, "B", "2027-09-30", 10.0),
        ],
        0.1 + 0.4 + 0.5 - 0.5 + 0.5 - 0.4,
        &op(),
    );
    // 0.1+0.4+0.5-0.5+0.5-0.4 = 0.2 en flotante → no es múltiplo de 0.25
    assert!(!r.ok);
    assert!(r.errores.join(" ").contains("no válidas"));
}

#[test]
fn fracciones_0_25_mas_0_5_mas_0_25_suman_exactamente_1() {
    let r = repartir_unidades(
        &[
            caja(1, "A", "2027-01-31", 0.75),
            caja(2, "B", "2027-09-30", 10.0),
        ],
        1.0,
        &op(),
    );
    assert_eq!(r.asignaciones, vec![a(1, 0.75), a(2, 0.25)]);
    assert!(r
        .asignaciones
        .iter()
        .all(|x| (x.unidades * 4.0).fract() == 0.0));
}

#[test]
fn fracciones_14_dias_de_0_5_igual_a_7() {
    let r = repartir_unidades(&[caja(1, "A", "2027-01-31", 7.5)], 0.5 * 14.0, &op());
    assert_eq!(r.asignaciones, vec![a(1, 7.0)]);
}

#[test]
fn una_cantidad_entrada_como_0_1_mas_0_2_se_rechaza_no_se_redondea() {
    let r = repartir_unidades(&[caja(1, "A", "2027-01-31", 5.0)], 0.1 + 0.2, &op());
    assert!(!r.ok);
    assert!(r.asignaciones.is_empty());
}

#[test]
fn faltan_unidades_ok_false_devuelve_lo_asignable_y_cuanto_falta() {
    let r = repartir_unidades(
        &[
            caja(1, "A", "2027-01-31", 4.0),
            caja(2, "B", "2027-09-30", 3.0),
        ],
        10.0,
        &op(),
    );
    assert!(!r.ok);
    assert_eq!(r.faltan, 3.0);
    assert_eq!(r.asignaciones, vec![a(1, 4.0), a(2, 3.0)]);
    assert!(r.avisos.join(" ").contains("faltan 3"));
}

#[test]
fn sin_cajas_utilizables_faltan_todas() {
    let r = repartir_unidades(&[], 5.0, &op());
    assert!(!r.ok);
    assert_eq!(r.faltan, 5.0);
    assert!(r.asignaciones.is_empty());
}

#[test]
fn necesidad_cero_ok_y_sin_asignaciones() {
    let r = repartir_unidades(&[caja(1, "A", "2027-01-31", 5.0)], 0.0, &op());
    assert!(r.ok);
    assert!(r.asignaciones.is_empty());
}

#[test]
fn agotadas_devueltas_retiradas_y_desechadas_se_ignoran() {
    let envs = [
        con_estado(caja(1, "A", "2027-01-31", 9.0), EstadoEnvase::Agotado),
        con_estado(caja(2, "B", "2027-01-31", 9.0), EstadoEnvase::Devuelto),
        con_estado(caja(3, "C", "2027-01-31", 9.0), EstadoEnvase::Retirado),
        con_estado(caja(4, "D", "2027-01-31", 9.0), EstadoEnvase::Desechado),
        caja(5, "E", "2028-01-31", 9.0),
    ];
    assert_eq!(
        repartir_unidades(&envs, 4.0, &op()).asignaciones,
        vec![a(5, 4.0)]
    );
}

#[test]
fn retirada_con_lote_igual_a_una_en_uso_no_provoca_error_de_lote_repetido() {
    let envs = [
        con_estado(caja(1, "A", "2027-01-31", 9.0), EstadoEnvase::Retirado),
        caja(2, "A", "2028-01-31", 9.0),
    ];
    assert!(repartir_unidades(&envs, 2.0, &op()).ok);
}

#[test]
fn dos_cajas_del_mismo_lote_en_uso_son_validas_y_el_reparto_sigue_fefo() {
    let r = repartir_unidades(
        &[
            caja(2, "A", "2028-01-31", 9.0),
            caja(1, "A", "2027-01-31", 9.0),
        ],
        10.0,
        &op(),
    );
    assert!(r.ok);
    assert_eq!(r.asignaciones, vec![a(1, 9.0), a(2, 1.0)]);
}

#[test]
fn ids_duplicados_es_error() {
    let r = repartir_unidades(
        &[
            caja(1, "A", "2027-01-31", 9.0),
            caja(1, "B", "2028-01-31", 9.0),
        ],
        2.0,
        &op(),
    );
    assert!(!r.ok);
    assert!(r.errores.join(" ").contains("id repetido"));
}

#[test]
fn tratamientos_distintos_es_error() {
    let otro = Envase {
        tratamiento_id: 2,
        ..caja(2, "B", "2028-01-31", 9.0)
    };
    let r = repartir_unidades(&[caja(1, "A", "2027-01-31", 9.0), otro], 2.0, &op());
    assert!(!r.ok);
    assert!(r.errores.join(" ").contains("tratamientos distintos"));
}

#[test]
fn necesidad_negativa_o_nan_es_error() {
    assert!(!repartir_unidades(&[caja(1, "A", "2027-01-31", 9.0)], -1.0, &op()).ok);
    assert!(!repartir_unidades(&[caja(1, "A", "2027-01-31", 9.0)], f64::NAN, &op()).ok);
}

#[test]
fn fechas_no_validas_o_periodo_invertido_es_error() {
    let o1 = OpcionesReparto {
        fecha_preparacion: "x".into(),
        ..op()
    };
    assert!(!repartir_unidades(&[], 1.0, &o1).ok);
    let o2 = OpcionesReparto {
        fecha_preparacion: "2026-11-10".into(),
        fecha_fin_periodo: "2026-11-01".into(),
        alertas: None,
    };
    assert!(!repartir_unidades(&[], 1.0, &o2).ok);
}

#[test]
fn caja_en_uso_sin_unidades_se_ignora_con_aviso() {
    let r = repartir_unidades(
        &[
            caja(1, "A", "2027-01-31", 0.0),
            caja(2, "B", "2028-01-31", 5.0),
        ],
        2.0,
        &op(),
    );
    assert_eq!(r.asignaciones, vec![a(2, 2.0)]);
    assert!(r.avisos.join(" ").contains("sin unidades"));
}

#[test]
fn inmutabilidad_repartir_unidades_no_cambia_la_entrada() {
    let envs = vec![
        caja(2, "B", "2028-01-31", 9.0),
        caja(1, "A", "2027-01-31", 3.0),
    ];
    let copia = envs.clone();
    repartir_unidades(&envs, 5.0, &op());
    assert_eq!(envs, copia);
}

// --- repartir_tomas ---
fn tomas(n: usize, unidades: f64) -> Vec<TomaPedida> {
    (0..n)
        .map(|i| TomaPedida {
            fecha: format!("2026-11-{:02}", 2 + i),
            momento_id: 1,
            unidades,
        })
        .collect()
}
fn tp(fecha: &str, unidades: f64) -> TomaPedida {
    TomaPedida {
        fecha: fecha.into(),
        momento_id: 1,
        unidades,
    }
}

#[test]
fn tomas_cada_alveolo_sabe_de_que_caja_sale() {
    let r = repartir_tomas(
        &[
            caja(1, "A", "2027-01-31", 3.0),
            caja(2, "B", "2027-09-30", 40.0),
        ],
        &tomas(5, 1.0),
        &op(),
    );
    assert!(r.ok);
    assert_eq!(
        r.lineas.iter().map(|l| l.envase_id).collect::<Vec<_>>(),
        vec![1, 1, 1, 2, 2]
    );
    assert!(r.avisos.is_empty());
}

#[test]
fn tomas_una_toma_partida_entre_dos_cajas_avisa_toma_con_dos_lotes() {
    let r = repartir_tomas(
        &[
            caja(1, "A", "2027-01-31", 1.5),
            caja(2, "B", "2027-09-30", 40.0),
        ],
        &tomas(2, 1.0),
        &op(),
    );
    assert!(r.ok);
    let v: Vec<(String, i64, f64)> = r
        .lineas
        .iter()
        .map(|l| (l.fecha.clone(), l.envase_id, l.unidades))
        .collect();
    assert_eq!(
        v,
        vec![
            ("2026-11-02".into(), 1, 1.0),
            ("2026-11-03".into(), 1, 0.5),
            ("2026-11-03".into(), 2, 0.5)
        ]
    );
    assert!(r
        .avisos
        .join(" ")
        .to_lowercase()
        .contains("toma con dos lotes: 2026-11-03"));
}

#[test]
fn tomas_se_ordenan_cronologicamente_aunque_lleguen_desordenadas() {
    let t = [tp("2026-11-04", 1.0), tp("2026-11-02", 1.0)];
    let r = repartir_tomas(
        &[
            caja(1, "A", "2027-01-31", 1.0),
            caja(2, "B", "2027-09-30", 5.0),
        ],
        &t,
        &op(),
    );
    let v: Vec<(String, i64)> = r
        .lineas
        .iter()
        .map(|l| (l.fecha.clone(), l.envase_id))
        .collect();
    assert_eq!(v, vec![("2026-11-02".into(), 1), ("2026-11-04".into(), 2)]);
}

#[test]
fn tomas_faltan_unidades() {
    let r = repartir_tomas(&[caja(1, "A", "2027-01-31", 2.0)], &tomas(5, 1.0), &op());
    assert!(!r.ok);
    assert_eq!(r.faltan, 3.0);
    assert_eq!(r.lineas.len(), 2);
}

#[test]
fn tomas_caja_que_caduca_en_el_periodo_no_se_usa() {
    let r = repartir_tomas(
        &[
            caja(1, "A", "2026-11-05", 50.0),
            caja(2, "B", "2027-09-30", 50.0),
        ],
        &tomas(3, 1.0),
        &op(),
    );
    assert!(r.lineas.iter().all(|l| l.envase_id == 2));
    assert!(r.avisos.join(" ").contains("no se usa"));
}

#[test]
fn tomas_fracciones_0_5_exactas() {
    let r = repartir_tomas(
        &[
            caja(1, "A", "2027-01-31", 1.5),
            caja(2, "B", "2027-09-30", 10.0),
        ],
        &tomas(4, 0.5),
        &op(),
    );
    let suma = r.lineas.iter().map(|l| l.unidades * 4.0).sum::<f64>() / 4.0;
    assert_eq!(suma, 2.0);
    assert!(r.lineas.iter().all(|l| (l.unidades * 4.0).fract() == 0.0));
}

#[test]
fn tomas_unidad_invalida_o_envase_con_id_repetido_es_error_sin_lineas() {
    let x = repartir_tomas(
        &[caja(1, "A", "2027-01-31", 9.0)],
        &[tp("2026-11-02", 0.3)],
        &op(),
    );
    assert!(!x.ok);
    assert!(x.lineas.is_empty());
    let b = repartir_tomas(
        &[
            caja(1, "A", "2027-01-31", 9.0),
            caja(1, "B", "2028-01-31", 9.0),
        ],
        &tomas(1, 1.0),
        &op(),
    );
    assert!(!b.ok);
}

#[test]
fn tomas_inmutabilidad_de_envases_y_tomas() {
    let envs = vec![caja(1, "A", "2027-01-31", 3.0)];
    let t = tomas(2, 1.0);
    let (ce, ct) = (envs.clone(), t.clone());
    repartir_tomas(&envs, &t, &op());
    assert_eq!(envs, ce);
    assert_eq!(t, ct);
}

// --- dias_de_cobertura ---
fn cob(dias: i64, hasta: Option<&str>) -> Cobertura {
    Cobertura {
        dias,
        hasta: hasta.map(Into::into),
    }
}

#[test]
fn cobertura_14_unidades_a_1_dia_igual_a_14_dias() {
    let r = dias_de_cobertura(&[caja(1, "A", "2028-01-31", 14.0)], 1.0, "2026-11-02").unwrap();
    assert_eq!(r, cob(14, Some("2026-11-15")));
}

#[test]
fn cobertura_una_caja_deja_de_contar_el_dia_despues_de_caducar() {
    let r = dias_de_cobertura(&[caja(1, "A", "2026-11-04", 10.0)], 1.0, "2026-11-02").unwrap();
    assert_eq!(r, cob(3, Some("2026-11-04")));
}

#[test]
fn cobertura_pasa_a_la_siguiente_caja() {
    let r = dias_de_cobertura(
        &[
            caja(1, "A", "2026-11-04", 10.0),
            caja(2, "B", "2027-01-01", 4.0),
        ],
        2.0,
        "2026-11-02",
    )
    .unwrap();
    // días 2,3,4 con A (6 u); A caduca el 4 → el día 5 y 6 con B (4 u)
    assert_eq!(r.dias, 5);
    assert_eq!(r.hasta.as_deref(), Some("2026-11-06"));
}

#[test]
fn cobertura_sin_cajas_utilizables_0_dias_y_hasta_null() {
    assert_eq!(
        dias_de_cobertura(&[], 1.0, "2026-11-02").unwrap(),
        cob(0, None)
    );
    assert_eq!(
        dias_de_cobertura(&[caja(1, "A", "2026-11-01", 9.0)], 1.0, "2026-11-02").unwrap(),
        cob(0, None)
    );
}

#[test]
fn cobertura_fracciones_0_5_dia() {
    assert_eq!(
        dias_de_cobertura(&[caja(1, "A", "2028-01-31", 3.5)], 0.5, "2026-11-02")
            .unwrap()
            .dias,
        7
    );
}

#[test]
fn cobertura_unidades_por_dia_menor_o_igual_a_0_lanza_error() {
    assert!(dias_de_cobertura(&[], 0.0, "2026-11-02").is_err());
    assert!(dias_de_cobertura(&[], -1.0, "2026-11-02").is_err());
    assert!(dias_de_cobertura(&[], 0.1, "2026-11-02").is_err());
}

#[test]
fn cobertura_ignora_no_en_uso_y_no_muta_la_entrada() {
    let envs = vec![
        con_estado(caja(1, "A", "2028-01-31", 10.0), EstadoEnvase::Retirado),
        caja(2, "B", "2028-01-31", 3.0),
    ];
    let copia = envs.clone();
    assert_eq!(dias_de_cobertura(&envs, 1.0, "2026-11-02").unwrap().dias, 3);
    assert_eq!(envs, copia);
}

// --- avisos_cajas ---
#[test]
fn avisos_caducada_proxima_y_lejana() {
    let x = avisos_cajas(
        &[
            caja(1, "A", "2026-10-01", 5.0),
            caja(2, "B", "2026-11-20", 5.0),
            caja(3, "C", "2027-12-31", 5.0),
        ],
        "2026-11-02",
        None,
    )
    .unwrap();
    assert_eq!(x.len(), 2);
    assert!(x[0].contains("caducada"));
    assert!(x[1].contains("en 18 días"));
}

#[test]
fn avisos_umbral_configurable_y_limite_inclusivo() {
    assert_eq!(
        avisos_cajas(&[caja(1, "A", "2026-11-12", 5.0)], "2026-11-02", Some(10.0))
            .unwrap()
            .len(),
        1
    );
    assert_eq!(
        avisos_cajas(&[caja(1, "A", "2026-11-13", 5.0)], "2026-11-02", Some(10.0))
            .unwrap()
            .len(),
        0
    );
}

#[test]
fn avisos_en_uso_sin_unidades_es_inconsistencia_no_en_uso_no_avisa() {
    let x = avisos_cajas(
        &[
            caja(1, "A", "2028-01-31", 0.0),
            con_estado(caja(2, "B", "2020-01-01", 5.0), EstadoEnvase::Retirado),
        ],
        "2026-11-02",
        None,
    )
    .unwrap();
    assert_eq!(x.len(), 1);
    assert!(x[0].contains("inconsistencia"));
}

// --- aplicar_consumo ---
#[test]
fn consumo_descuenta_y_devuelve_copias() {
    let envs = vec![
        caja(1, "A", "2027-01-31", 10.0),
        caja(2, "B", "2028-01-31", 10.0),
    ];
    let copia = envs.clone();
    let r = aplicar_consumo(&envs, &[lc(1, 4.0)]).unwrap();
    assert_eq!(r[0].unidades_restantes, 6.0);
    assert_eq!(r[1].unidades_restantes, 10.0);
    assert_eq!(envs, copia);
    // `notEqual` por identidad del TS: en Rust el resultado es siempre un Vec nuevo con valores propios.
    assert!(!std::ptr::eq(&r[0], &envs[0]));
    assert!(!std::ptr::eq(&r[1], &envs[1]));
}

#[test]
fn consumo_llega_a_0_agotado() {
    let r = aplicar_consumo(
        &[caja(1, "A", "2027-01-31", 3.0)],
        &[lc(1, 1.5), lc(1, 1.5)],
    )
    .unwrap();
    assert_eq!(r[0].unidades_restantes, 0.0);
    assert_eq!(r[0].estado, EstadoEnvase::Agotado);
}

#[test]
fn consumo_mas_de_lo_que_hay_negativo_inexistente_o_no_en_uso_lanza_error() {
    let envs = [
        caja(1, "A", "2027-01-31", 3.0),
        con_estado(caja(2, "B", "2027-01-31", 3.0), EstadoEnvase::Retirado),
    ];
    assert!(aplicar_consumo(&envs, &[lc(1, 3.25)]).is_err());
    assert!(aplicar_consumo(&envs, &[lc(1, -1.0)]).is_err());
    assert!(aplicar_consumo(&envs, &[lc(9, 1.0)]).is_err());
    assert!(aplicar_consumo(&envs, &[lc(2, 1.0)]).is_err());
    assert!(aplicar_consumo(&envs, &[lc(1, 2.0), lc(1, 2.0)]).is_err());
}

#[test]
fn consumo_fracciones_exactas_sin_0_1_mas_0_2() {
    let r = aplicar_consumo(
        &[caja(1, "A", "2027-01-31", 1.0)],
        &[lc(1, 0.25), lc(1, 0.5)],
    )
    .unwrap();
    assert_eq!(r[0].unidades_restantes, 0.25);
}

#[test]
fn integracion_repartir_y_aplicar_deja_el_stock_coherente() {
    let envs = [
        caja(1, "A", "2027-01-31", 3.0),
        caja(2, "B", "2027-09-30", 40.0),
    ];
    let r = repartir_unidades(&envs, 14.0, &op());
    let lineas: Vec<LineaConsumo> = r
        .asignaciones
        .iter()
        .map(|x| lc(x.envase_id, x.unidades))
        .collect();
    let despues = aplicar_consumo(&envs, &lineas).unwrap();
    let v: Vec<(f64, EstadoEnvase)> = despues
        .iter()
        .map(|e| (e.unidades_restantes, e.estado))
        .collect();
    assert_eq!(
        v,
        vec![(0.0, EstadoEnvase::Agotado), (29.0, EstadoEnvase::EnUso)]
    );
}

// --- propiedad aleatoria determinista ---
/// LCG de 32 bits del TS (`Math.imul(s, 1664525) + 1013904223 >>> 0`, dividido entre 2^32).
fn generador(semilla: u32) -> impl FnMut() -> f64 {
    let mut s = semilla;
    move || {
        s = s.wrapping_mul(1664525).wrapping_add(1013904223);
        f64::from(s) / 4294967296.0
    }
}

#[test]
fn propiedad_200_casos_nunca_mas_de_lo_restante_y_la_suma_cuadra() {
    let mut rnd = generador(20261028);
    for _ in 0..200 {
        let n = 1 + (rnd() * 5.0).floor() as usize;
        let mut envs = Vec::new();
        for i in 0..n {
            let mes = 1 + (rnd() * 12.0).floor() as u32;
            let anio = 2026 + (rnd() * 3.0).floor() as i64;
            let u = (rnd() * 80.0).floor() / 4.0;
            envs.push(caja(
                i as i64 + 1,
                &format!("L{i}"),
                &format!("{anio}-{mes:02}-28"),
                u,
            ));
        }
        let necesarias = (rnd() * 120.0).floor() / 4.0;
        let r = repartir_unidades(&envs, necesarias, &op());
        assert!(r.errores.is_empty());
        let mut suma_c = 0.0;
        for x in &r.asignaciones {
            let e = envs.iter().find(|e| e.id == x.envase_id).unwrap();
            assert!(x.unidades > 0.0);
            assert!(
                x.unidades <= e.unidades_restantes,
                "no asigna más de lo restante"
            );
            assert!(
                e.caducidad.as_str() >= "2026-11-15",
                "no usa cajas que caducan antes"
            );
            assert_eq!(x.unidades * 4.0, (x.unidades * 4.0).round());
            suma_c += (x.unidades * 4.0).round();
        }
        assert_eq!(
            suma_c + (r.faltan * 4.0).round(),
            (necesarias * 4.0).round(),
            "conservación"
        );
        assert_eq!(r.ok, r.faltan == 0.0);
        // FEFO: las asignadas salen en orden de caducidad
        let cads: Vec<&str> = r
            .asignaciones
            .iter()
            .map(|x| {
                envs.iter()
                    .find(|e| e.id == x.envase_id)
                    .unwrap()
                    .caducidad
                    .as_str()
            })
            .collect();
        let mut ord = cads.clone();
        ord.sort();
        assert_eq!(ord, cads);
        // y por tomas lo mismo
        let total_t = necesarias.ceil() as usize;
        let t: Vec<TomaPedida> = (0..total_t)
            .map(|i| TomaPedida {
                fecha: format!("2026-11-{:02}", 2 + (i % 13)),
                momento_id: i as i64,
                unidades: 1.0_f64.min(necesarias - i as f64),
            })
            .filter(|x| x.unidades > 0.0)
            .collect();
        let rt = repartir_tomas(&envs, &t, &op());
        let total: f64 = t.iter().map(|x| (x.unidades * 4.0).round()).sum();
        let asignado: f64 = rt.lineas.iter().map(|l| (l.unidades * 4.0).round()).sum();
        assert_eq!(asignado + (rt.faltan * 4.0).round(), total);
        let mut por_caja = std::collections::HashMap::<i64, f64>::new();
        for l in &rt.lineas {
            *por_caja.entry(l.envase_id).or_default() += (l.unidades * 4.0).round();
        }
        for (id, c) in por_caja {
            let e = envs.iter().find(|e| e.id == id).unwrap();
            assert!(c <= (e.unidades_restantes * 4.0).round());
        }
    }
}

#[test]
fn ruido_de_coma_flotante_insignificante_se_absorbe_en_cuartos() {
    let r = repartir_unidades(&[caja(1, "A", "2027-01-31", 5.0)], 1.99999999999999, &op());
    assert!(r.ok);
    assert_eq!(r.asignaciones, vec![a(1, 2.0)]);
}
