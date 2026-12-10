//! Traducción de `tests/origen-paciente.test.ts` (mismas aserciones).

use crate::origen_paciente::*;

#[test]
fn tipos_de_centro_lista_cerrada_y_etiqueta_para_cada_uno() {
    assert_eq!(TIPOS_CENTRO.len(), 8);
    for t in TIPOS_CENTRO {
        assert!(!etiqueta_tipo_centro(t).is_empty());
        assert!(es_tipo_centro(Some(t.como_str())));
    }
    // '', 'residencia', null, undefined, 3, 'Hospital' (null, undefined y 3 no son texto → None)
    for v in [
        Some(""),
        Some("residencia"),
        None,
        None,
        None,
        Some("Hospital"),
    ] {
        assert!(!es_tipo_centro(v));
    }
}

#[test]
fn origen_sin_centro_individual() {
    assert_eq!(origen_de(None), OrigenPaciente::Individual); // null
    assert_eq!(origen_de(None), OrigenPaciente::Individual); // undefined
    assert_eq!(origen_de(Some(7)), OrigenPaciente::Centro);
    assert_eq!(origen_de(Some(0)), OrigenPaciente::Centro); // el id 0 no es «sin centro»
}

#[test]
fn normalizar_nombre_de_centro_mayusculas_tildes_espacios_y_signos_no_crean_duplicados() {
    let k = normalizar_nombre_centro(Some("Residencia San José"));
    for v in [
        "  residencia   san jose ",
        "RESIDENCIA SAN JOSÉ.",
        "Residencia \"San José\"",
        "residencia-san-jose",
    ] {
        assert_eq!(normalizar_nombre_centro(Some(v)), k);
    }
    assert_ne!(normalizar_nombre_centro(Some("Residencia San José II")), k);
    assert_eq!(normalizar_nombre_centro(Some("  . ")), "");
    assert_eq!(normalizar_nombre_centro(None), ""); // null
    assert_eq!(normalizar_nombre_centro(None), ""); // 12 (no es texto)
}

fn c(id: i64, nombre: &str) -> CentroBasico {
    CentroBasico {
        id,
        nombre: nombre.to_string(),
    }
}

#[test]
fn buscar_centro_igual_encuentra_por_clave_normalizada_y_respeta_excluir_id() {
    let cs = [c(1, "Residencia Sol"), c(2, "Hospital Norte")];
    assert_eq!(
        buscar_centro_igual(&cs, " residencia  SOL", None).map(|x| x.id),
        Some(1)
    );
    assert_eq!(buscar_centro_igual(&cs, "Residencia Sol", Some(1)), None);
    assert_eq!(buscar_centro_igual(&cs, "   ", None), None);
    assert_eq!(buscar_centro_igual(&cs, "Residencia Luna", None), None);
}

/// `{ nombre }` sin id.
struct SoloNombre(&'static str);

impl ConNombre for SoloNombre {
    fn nombre(&self) -> &str {
        self.0
    }
}

#[test]
fn sugerir_centros_contiene_lo_escrito_los_que_empiezan_primero_tope() {
    let cs = [
        SoloNombre("Casa Residencia Sol"),
        SoloNombre("Residencia Sol"),
        SoloNombre("Hospital"),
    ];
    let nombres: Vec<&str> = sugerir_centros(&cs, "resid", MAX_SUGERENCIAS)
        .iter()
        .map(|c| c.0)
        .collect();
    assert_eq!(nombres, ["Residencia Sol", "Casa Residencia Sol"]);
    assert_eq!(sugerir_centros(&cs, "", MAX_SUGERENCIAS).len(), 3);
    assert_eq!(sugerir_centros(&cs, "", 2).len(), 2);
    assert_eq!(sugerir_centros(&cs, "zzz", MAX_SUGERENCIAS).len(), 0);
}

fn p(centro_id: Option<i64>) -> PacienteOrigen {
    PacienteOrigen {
        centro_id,
        centro_nombre: None,
        centro_tipo: None,
    }
}

#[test]
fn resumir_origen_individuales_por_tipo_y_por_centro_con_centros_sin_pacientes() {
    let centros = [
        CentroConTipo {
            id: 1,
            nombre: "Sol".into(),
            tipo: TipoCentro::ResidenciaMayores,
        },
        CentroConTipo {
            id: 2,
            nombre: "Luna".into(),
            tipo: TipoCentro::ResidenciaMayores,
        },
        CentroConTipo {
            id: 3,
            nombre: "Mente".into(),
            tipo: TipoCentro::SaludMental,
        },
    ];
    let r = resumir_origen(
        &[p(None), p(None), p(Some(1)), p(Some(1)), p(Some(3))],
        &centros,
    );
    assert_eq!(r.total, 5);
    assert_eq!(r.individuales, 2);
    assert_eq!(r.por_tipo.len(), TIPOS_CENTRO.len());
    let t = |x: TipoCentro| r.por_tipo.iter().find(|p| p.tipo == x).unwrap();
    assert_eq!(
        [
            t(TipoCentro::ResidenciaMayores).pacientes,
            t(TipoCentro::ResidenciaMayores).centros
        ],
        [2, 2]
    );
    assert_eq!(
        [
            t(TipoCentro::SaludMental).pacientes,
            t(TipoCentro::SaludMental).centros
        ],
        [1, 1]
    );
    assert_eq!(
        [
            t(TipoCentro::Hospital).pacientes,
            t(TipoCentro::Hospital).centros
        ],
        [0, 0]
    );
    let pc: Vec<(&str, i64)> = r
        .por_centro
        .iter()
        .map(|c| (c.nombre.as_str(), c.pacientes))
        .collect();
    assert_eq!(pc, [("Sol", 2), ("Mente", 1), ("Luna", 0)]);
    // Suma coherente: individuales + pacientes en centros = total
    assert_eq!(
        r.individuales + r.por_tipo.iter().map(|x| x.pacientes).sum::<i64>(),
        r.total
    );
}

#[test]
fn resumir_origen_un_centro_no_listado_se_cuenta_con_los_datos_del_paciente_y_como_otro_si_no_hay_tipo(
) {
    let r = resumir_origen(
        &[PacienteOrigen {
            centro_id: Some(9),
            centro_nombre: Some("X".into()),
            centro_tipo: None,
        }],
        &[],
    );
    assert_eq!(
        r.por_centro,
        vec![ResumenCentro {
            centro_id: 9,
            nombre: "X".into(),
            tipo: TipoCentro::Otro,
            pacientes: 1
        }]
    );
    assert_eq!(
        r.por_tipo
            .iter()
            .find(|p| p.tipo == TipoCentro::Otro)
            .unwrap()
            .pacientes,
        1
    );
}
