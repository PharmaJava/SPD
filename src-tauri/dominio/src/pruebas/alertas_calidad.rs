//! Traducción de `tests/alertas-calidad.test.ts`.
use std::time::Instant;

use crate::alertas_calidad::*;
use crate::consumo_envases::{
    repartir_tomas, repartir_unidades, Asignacion, OpcionesReparto, TomaPedida,
};
use crate::tipos::{Envase, EstadoEnvase};

fn caja(id: i64, lote: &str, cn: &str) -> Envase {
    Envase {
        id,
        tratamiento_id: 1,
        cn: cn.to_string(),
        lote: lote.to_string(),
        caducidad: "2028-01-31".to_string(),
        numero_serie: None,
        unidades_restantes: 30.0,
        estado: EstadoEnvase::EnUso,
        paciente_id: None,
        aparte: None,
    }
}
fn c(id: i64, lote: &str) -> Envase {
    caja(id, lote, "654321")
}
fn al(referencia: &str) -> AlertaCalidad {
    AlertaCalidad {
        referencia: referencia.to_string(),
        ..Default::default()
    }
}
fn al_cn(referencia: &str, cn: &str) -> AlertaCalidad {
    AlertaCalidad {
        cn: Some(cn.to_string()),
        ..al(referencia)
    }
}
fn al_lote(referencia: &str, lote: &str) -> AlertaCalidad {
    AlertaCalidad {
        lote: Some(lote.to_string()),
        ..al(referencia)
    }
}
fn al_cn_lote(referencia: &str, cn: &str, lote: &str) -> AlertaCalidad {
    AlertaCalidad {
        cn: Some(cn.to_string()),
        lote: Some(lote.to_string()),
        ..al(referencia)
    }
}
fn ids(r: &ResultadoAfectados) -> Vec<i64> {
    r.afectados.iter().map(|a| a.envase.id).collect()
}

// ── Coincidencias ───────────────────────────────────────────────────────────
#[test]
fn cn_lote_casa_solo_la_caja_con_ambos() {
    let r = envases_afectados(
        &[c(1, "A1"), caja(2, "A1", "111111"), c(3, "B2")],
        &[al_cn_lote("R1", "654321", "A1")],
    );
    assert_eq!(ids(&r), vec![1]);
}
#[test]
fn lote_sin_distinguir_mayusculas() {
    assert_eq!(
        ids(&envases_afectados(
            &[c(1, "ab12")],
            &[al_cn_lote("R1", "654321", "AB12")]
        )),
        vec![1]
    );
}
#[test]
fn lote_con_espacios_sobrantes_en_alerta_y_en_caja() {
    assert_eq!(
        ids(&envases_afectados(
            &[c(1, " ab12 ")],
            &[al_lote("R1", "  AB12")]
        )),
        vec![1]
    );
}
#[test]
fn solo_lote_casa_en_cualquier_medicamento() {
    let r = envases_afectados(
        &[c(1, "X"), caja(2, "X", "111111"), c(3, "Y")],
        &[al_lote("R1", "x")],
    );
    assert_eq!(ids(&r), vec![1, 2]);
}
#[test]
fn cn_sin_lote_todos_los_lotes_de_ese_cn() {
    let r = envases_afectados(
        &[c(1, "X"), c(2, "Y"), caja(3, "X", "111111")],
        &[al_cn("R1", "654321")],
    );
    assert_eq!(ids(&r), vec![1, 2]);
}
#[test]
fn cn_de_la_alerta_con_digito_de_control_o_formato_cn_tambien_casa() {
    assert_eq!(
        ids(&envases_afectados(
            &[c(1, "X")],
            &[al_cn("R1", "C.N. 654321.7")]
        )),
        vec![1]
    );
}
#[test]
fn lote_parecido_no_casa() {
    assert_eq!(
        ids(&envases_afectados(
            &[c(1, "AB12"), c(2, "AB123")],
            &[al_lote("R1", "AB12")]
        )),
        vec![1]
    );
}
#[test]
fn cn_distinto_con_mismo_lote_no_casa_si_la_alerta_trae_cn() {
    assert_eq!(
        envases_afectados(
            &[caja(1, "A", "111111")],
            &[al_cn_lote("R1", "654321", "A")]
        )
        .afectados
        .len(),
        0
    );
}
#[test]
fn ninguna_alerta_nada_afectado_ni_avisos() {
    let r = envases_afectados(&[c(1, "A")], &[]);
    assert_eq!(
        r,
        ResultadoAfectados {
            afectados: vec![],
            avisos: vec![]
        }
    );
}
#[test]
fn alerta_sin_cn_ni_lote_se_ignora_y_se_avisa() {
    let r = envases_afectados(&[c(1, "A")], &[al("R9"), al_lote("R8", "   ")]);
    assert_eq!(r.afectados.len(), 0);
    assert_eq!(r.avisos.len(), 2);
    assert!(r.avisos[0].contains("R9"));
}
#[test]
fn cn_ilegible_no_casa_y_se_avisa() {
    let r = envases_afectados(&[c(1, "A")], &[al_cn("R7", "abc")]);
    assert_eq!(r.afectados.len(), 0);
    assert!(r.avisos[0].contains("R7"));
}
#[test]
fn cn_ilegible_mas_lote_coincidente_no_bloquea_por_lote() {
    assert_eq!(
        envases_afectados(&[c(1, "A")], &[al_cn_lote("R7", "abc", "A")])
            .afectados
            .len(),
        0
    );
}
#[test]
fn una_caja_con_dos_alertas_aparece_una_vez_con_las_dos() {
    let r = envases_afectados(&[c(1, "A")], &[al_lote("R1", "A"), al_cn("R2", "654321")]);
    assert_eq!(r.afectados.len(), 1);
    let refs: Vec<&str> = r.afectados[0]
        .alertas
        .iter()
        .map(|a| a.referencia.as_str())
        .collect();
    assert_eq!(refs, vec!["R1", "R2"]);
}
#[test]
fn incluye_cajas_de_cualquier_estado() {
    let e = Envase {
        estado: EstadoEnvase::Agotado,
        ..c(1, "A")
    };
    assert_eq!(
        ids(&envases_afectados(&[e], &[al_lote("R1", "A")])),
        vec![1]
    );
}
#[test]
fn clave_lote_basica() {
    assert_eq!(clave_lote(Some(" ab ")), "AB");
    assert_eq!(clave_lote(None), "");
}

// ── Trazabilidad inversa ────────────────────────────────────────────────────
fn prep(id: i64, paciente_id: i64, estado: &str) -> PreparacionRef {
    PreparacionRef {
        id,
        paciente_id,
        estado: estado.to_string(),
        fecha_inicio: "2026-11-02".to_string(),
        fecha_fin: "2026-11-15".to_string(),
    }
}
fn lin(preparacion_id: i64, envase_id: i64) -> LineaPreparacionRef {
    let mut extra = serde_json::Map::new();
    extra.insert("unidades".to_string(), serde_json::json!(1));
    LineaPreparacionRef {
        preparacion_id,
        envase_id,
        extra,
    }
}
fn entrega(preparacion_id: i64, entregado_en: &str) -> EntregaRef {
    EntregaRef {
        preparacion_id,
        entregado_en: entregado_en.to_string(),
    }
}
fn ctx_base() -> ContextoTrazabilidad {
    ContextoTrazabilidad {
        envases: vec![
            c(1, "MALO"),
            Envase {
                estado: EstadoEnvase::Agotado,
                ..c(2, "MALO")
            },
            c(3, "BUENO"),
        ],
        lineas_preparacion: vec![
            lin(10, 1),
            lin(10, 1),
            lin(11, 2),
            lin(12, 2),
            lin(13, 1),
            lin(14, 3),
        ],
        preparaciones: vec![
            prep(10, 100, "preparado"),
            prep(11, 101, "entregado"),
            prep(12, 102, "anulado"),
            prep(13, 103, "validado"),
            prep(14, 104, "entregado"),
        ],
        entregas: vec![
            entrega(11, "2026-11-03 10:00"),
            entrega(14, "2026-11-03 11:00"),
        ],
    }
}
fn traza(c: &ContextoTrazabilidad) -> TrazabilidadAlerta {
    trazabilidad_inversa(&[al_lote("R1", "MALO")], c).remove(0)
}
fn p_de(t: &TrazabilidadAlerta, id: i64) -> &PreparacionAfectada {
    t.preparaciones
        .iter()
        .find(|p| p.preparacion_id == id)
        .unwrap()
}

#[test]
fn traza_envase_en_custodia_retirar() {
    let t = traza(&ctx_base());
    assert_eq!(
        t.envases.iter().map(|e| e.id).collect::<Vec<_>>(),
        vec![1, 2]
    );
    assert_eq!(t.envases_a_retirar, vec![1]);
}
#[test]
fn traza_preparada_validada_no_entregada_rehacer() {
    let t = traza(&ctx_base());
    assert_eq!(
        p_de(&t, 10).actuacion,
        Some(Actuacion::RehacerBlisterNoEntregado)
    );
    assert_eq!(
        p_de(&t, 13).actuacion,
        Some(Actuacion::RehacerBlisterNoEntregado)
    );
    assert!(!p_de(&t, 10).entregado);
}
#[test]
fn traza_entregada_avisar_al_paciente() {
    let t = traza(&ctx_base());
    let p11 = p_de(&t, 11);
    assert_eq!(p11.actuacion, Some(Actuacion::AvisarPacienteEntregado));
    assert!(p11.entregado);
    assert_eq!(p11.entregado_en.as_deref(), Some("2026-11-03 10:00"));
    assert_eq!(t.pacientes_a_avisar, vec![101]);
}
#[test]
fn traza_anulada_sin_entrega_sin_actuacion() {
    let t = traza(&ctx_base());
    assert_eq!(p_de(&t, 12).actuacion, None);
}
#[test]
fn traza_no_incluye_preparaciones_de_cajas_no_afectadas() {
    let t = traza(&ctx_base());
    assert!(!t.preparaciones.iter().any(|p| p.preparacion_id == 14));
}
#[test]
fn traza_una_preparacion_con_varias_lineas_del_mismo_envase_sale_una_vez() {
    let t = traza(&ctx_base());
    assert_eq!(
        t.preparaciones
            .iter()
            .filter(|p| p.preparacion_id == 10)
            .count(),
        1
    );
    assert_eq!(p_de(&t, 10).envase_ids, vec![1]);
}
#[test]
fn traza_preparacion_con_dos_envases_afectados_lista_ambos() {
    let mut c = ctx_base();
    c.lineas_preparacion.push(lin(10, 2));
    let t = traza(&c);
    assert_eq!(p_de(&t, 10).envase_ids, vec![1, 2]);
}
#[test]
fn traza_entrega_registrada_con_estado_no_entregado_se_trata_como_entregada_y_avisa() {
    let mut c = ctx_base();
    c.entregas.push(entrega(10, "2026-11-04 09:00"));
    let t = traza(&c);
    assert_eq!(
        p_de(&t, 10).actuacion,
        Some(Actuacion::AvisarPacienteEntregado)
    );
    assert!(t.avisos.iter().any(|a| a.contains("preparación 10")));
}
#[test]
fn traza_anulada_pero_con_entrega_avisar() {
    let mut c = ctx_base();
    c.entregas.push(entrega(12, "2026-11-04 09:00"));
    let t = traza(&c);
    assert_eq!(
        p_de(&t, 12).actuacion,
        Some(Actuacion::AvisarPacienteEntregado)
    );
}
#[test]
fn traza_estado_entregado_sin_registro_de_entrega_entregada_y_avisa() {
    let mut c = ctx_base();
    c.entregas.clear();
    let t = traza(&c);
    let p = p_de(&t, 11);
    assert!(p.entregado);
    assert_eq!(p.entregado_en, None);
    assert!(t.avisos.iter().any(|a| a.contains("11")));
}
#[test]
fn traza_varias_entregas_la_mas_reciente() {
    let mut c = ctx_base();
    c.entregas.push(entrega(11, "2026-11-05 10:00"));
    let t = traza(&c);
    assert_eq!(
        p_de(&t, 11).entregado_en.as_deref(),
        Some("2026-11-05 10:00")
    );
}
#[test]
fn traza_linea_de_preparacion_inexistente_aviso_no_revienta() {
    let mut c = ctx_base();
    c.lineas_preparacion.push(lin(99, 1));
    let t = traza(&c);
    assert!(t.avisos.iter().any(|a| a.contains("preparación 99")));
}
#[test]
fn traza_alerta_sin_datos_sin_nada_y_con_aviso() {
    let t = trazabilidad_inversa(&[al("R0")], &ctx_base()).remove(0);
    assert!(t.envases.is_empty());
    assert!(t.preparaciones.is_empty());
    assert_eq!(t.avisos.len(), 1);
}
#[test]
fn traza_alerta_que_no_casa_vacia_sin_avisos() {
    let t = trazabilidad_inversa(&[al_lote("R1", "NOEXISTE")], &ctx_base()).remove(0);
    assert!(t.envases_a_retirar.is_empty());
    assert!(t.avisos.is_empty());
}
#[test]
fn traza_ninguna_alerta_vacio() {
    assert!(trazabilidad_inversa(&[], &ctx_base()).is_empty());
}
#[test]
fn traza_un_resultado_por_alerta_en_orden() {
    let r = trazabilidad_inversa(
        &[al_lote("R1", "MALO"), al_lote("R2", "BUENO")],
        &ctx_base(),
    );
    assert_eq!(
        r.iter()
            .map(|t| t.alerta.referencia.as_str())
            .collect::<Vec<_>>(),
        vec!["R1", "R2"]
    );
    assert_eq!(r[1].pacientes_a_avisar, vec![104]);
}
#[test]
fn traza_un_paciente_con_dos_blisteres_entregados_sale_una_vez() {
    let mut c = ctx_base();
    c.preparaciones.push(prep(15, 101, "entregado"));
    c.lineas_preparacion.push(lin(15, 1));
    let t = traza(&c);
    assert_eq!(t.pacientes_a_avisar, vec![101]);
}
#[test]
fn traza_no_muta_la_entrada() {
    let c = ctx_base();
    let copia = serde_json::to_string(&c).unwrap();
    trazabilidad_inversa(&[al_lote("R1", "MALO")], &c);
    assert_eq!(serde_json::to_string(&c).unwrap(), copia);
}

// ── Rendimiento ─────────────────────────────────────────────────────────────
#[test]
fn rendimiento_10000_envases_y_5000_alertas_en_menos_de_3_s() {
    let mut envases = Vec::new();
    let mut lineas = Vec::new();
    let mut preps = Vec::new();
    for i in 1..=10000_i64 {
        envases.push(caja(
            i,
            &format!("L{}", i % 3000),
            &(100000 + (i % 500)).to_string(),
        ));
        lineas.push(lin(i, i));
        preps.push(prep(
            i,
            i % 700,
            if i % 3 == 0 { "entregado" } else { "preparado" },
        ));
    }
    let alertas: Vec<AlertaCalidad> = (0..5000_i64)
        .map(|i| {
            if i % 2 == 1 {
                al_lote(&format!("R{i}"), &format!("l{}", i % 3000))
            } else {
                al_cn_lote(
                    &format!("R{i}"),
                    &(100000 + (i % 500)).to_string(),
                    &format!("L{}", i % 3000),
                )
            }
        })
        .collect();
    let t0 = Instant::now();
    let ctx = ContextoTrazabilidad {
        envases: envases.clone(),
        lineas_preparacion: lineas,
        preparaciones: preps,
        entregas: vec![],
    };
    let r = trazabilidad_inversa(&alertas, &ctx);
    let a = envases_afectados(&envases, &alertas);
    let ms = t0.elapsed().as_millis();
    assert_eq!(r.len(), 5000);
    assert!(!a.afectados.is_empty());
    assert!(ms < 3000, "tardó {ms} ms");
}

// ── Consumo con alertas ─────────────────────────────────────────────────────
fn op() -> OpcionesReparto {
    OpcionesReparto {
        fecha_preparacion: "2026-11-02".into(),
        fecha_fin_periodo: "2026-11-15".into(),
        alertas: None,
    }
}
fn op_con(alertas: Vec<AlertaCalidad>) -> OpcionesReparto {
    OpcionesReparto {
        alertas: Some(alertas),
        ..op()
    }
}
fn asig(envase_id: i64, unidades: f64) -> Asignacion {
    Asignacion {
        envase_id,
        unidades,
    }
}

#[test]
fn consumo_sin_la_opcion_no_cambia_nada() {
    let r = repartir_unidades(&[c(1, "MALO"), c(2, "BUENO")], 10.0, &op());
    assert!(r.ok);
    assert_eq!(r.asignaciones, vec![asig(1, 10.0)]);
    assert!(r.avisos.is_empty());
}
#[test]
fn consumo_alertas_vacias_igual_que_sin_opcion() {
    let r = repartir_unidades(&[c(1, "MALO")], 10.0, &op_con(vec![]));
    assert_eq!(r.asignaciones, vec![asig(1, 10.0)]);
}
#[test]
fn consumo_excluye_la_caja_con_alerta_y_cita_la_referencia() {
    let r = repartir_unidades(
        &[c(1, "MALO"), c(2, "BUENO")],
        10.0,
        &op_con(vec![al_lote("R_21/2026", "malo")]),
    );
    assert!(r.ok);
    assert_eq!(r.asignaciones, vec![asig(2, 10.0)]);
    assert!(r
        .avisos
        .iter()
        .any(|a| a.contains("R_21/2026") && a.contains("caja 1")));
}
#[test]
fn consumo_si_por_la_alerta_faltan_unidades_ok_false() {
    let b = Envase {
        unidades_restantes: 4.0,
        ..c(2, "BUENO")
    };
    let r = repartir_unidades(
        &[c(1, "MALO"), b],
        10.0,
        &op_con(vec![al_lote("R1", "MALO")]),
    );
    assert!(!r.ok);
    assert_eq!(r.faltan, 6.0);
    assert_eq!(r.asignaciones, vec![asig(2, 4.0)]);
}
#[test]
fn consumo_todas_las_cajas_con_alerta_nada_asignado_faltan_todas() {
    let r = repartir_unidades(&[c(1, "MALO")], 5.0, &op_con(vec![al_cn("R1", "654321")]));
    assert!(!r.ok);
    assert!(r.asignaciones.is_empty());
    assert_eq!(r.faltan, 5.0);
}
#[test]
fn consumo_alerta_que_no_casa_no_cambia_el_reparto() {
    let r = repartir_unidades(&[c(1, "A")], 5.0, &op_con(vec![al_lote("R1", "Z")]));
    assert!(r.ok);
}
#[test]
fn consumo_alerta_sin_datos_avisa_y_no_excluye() {
    let r = repartir_unidades(&[c(1, "A")], 5.0, &op_con(vec![al("R5")]));
    assert!(r.ok);
    assert!(r.avisos.iter().any(|a| a.contains("R5")));
}
fn toma(fecha: &str, unidades: f64) -> TomaPedida {
    TomaPedida {
        fecha: fecha.to_string(),
        momento_id: 1,
        unidades,
    }
}
#[test]
fn consumo_tomas_excluye_la_caja_con_alerta() {
    let tomas = [toma("2026-11-02", 1.0), toma("2026-11-03", 1.0)];
    let r = repartir_tomas(
        &[c(1, "MALO"), c(2, "BUENO")],
        &tomas,
        &op_con(vec![al_lote("R1", "MALO")]),
    );
    assert!(r.ok);
    assert!(r.lineas.iter().all(|l| l.envase_id == 2));
    assert!(r.avisos.iter().any(|a| a.contains("R1")));
}
#[test]
fn consumo_tomas_sin_la_opcion_usa_la_caja_con_alerta() {
    let r = repartir_tomas(
        &[c(1, "MALO"), c(2, "BUENO")],
        &[toma("2026-11-02", 1.0)],
        &op(),
    );
    assert_eq!(r.lineas[0].envase_id, 1);
}
#[test]
fn consumo_tomas_faltan_unidades_por_la_alerta_ok_false() {
    let r = repartir_tomas(
        &[c(1, "MALO")],
        &[toma("2026-11-02", 2.0)],
        &op_con(vec![al_lote("R1", "MALO")]),
    );
    assert!(!r.ok);
    assert_eq!(r.faltan, 2.0);
}
