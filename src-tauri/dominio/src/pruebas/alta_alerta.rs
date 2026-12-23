//! Alta a mano de una alerta de calidad (datos inventados).

use crate::alertas_calidad::Actuacion;
use crate::alta_alerta::*;
use crate::tipos::EstadoEnvase;

const HOY: &str = "2026-11-10";

fn alta(cn: Option<&str>, lote: Option<&str>) -> Result<AltaAlerta, String> {
    comprobar_alta("R_34/2026", cn, lote, Some("2026-11-09"), HOY)
}

#[test]
fn el_alcance_depende_de_lo_que_se_escriba() {
    let a = alta(Some("712729.3"), Some(" L-01 ")).unwrap();
    assert_eq!(a.alcance, AlcanceAlerta::LoteDelMedicamento);
    assert_eq!(
        (a.cn.as_deref(), a.lote.as_deref()),
        (Some("712729"), Some("L-01"))
    );
    assert_eq!(
        alta(None, Some("L-01")).unwrap().alcance,
        AlcanceAlerta::LoteDeCualquierMedicamento
    );
    for sin_lote in [None, Some(""), Some("   ")] {
        assert_eq!(
            alta(Some("712729"), sin_lote).unwrap().alcance,
            AlcanceAlerta::TodosLosLotes
        );
    }
}

#[test]
fn un_lote_sin_letras_ni_cifras_no_se_convierte_en_todos_los_lotes() {
    for l in ["---", ".", " / "] {
        let e = alta(Some("712729"), Some(l)).unwrap_err();
        assert!(e.contains("ninguna letra ni cifra"), "{e}");
    }
}

#[test]
fn sin_nada_que_identifique_cajas_no_se_acepta() {
    assert!(alta(None, None).unwrap_err().contains("CN o un lote"));
    assert!(alta(Some(" "), Some(" "))
        .unwrap_err()
        .contains("CN o un lote"));
    for cn in ["12", "abc", "000000", "12345678901234567"] {
        assert!(
            alta(Some(cn), Some("L1"))
                .unwrap_err()
                .contains("no es válido"),
            "{cn}"
        );
    }
    assert!(comprobar_alta("  ", Some("712729"), None, None, HOY)
        .unwrap_err()
        .contains("referencia"));
}

#[test]
fn la_fecha_si_se_pone_existe_y_no_es_futura() {
    let con = |f| comprobar_alta("R", Some("712729"), None, f, HOY);
    assert!(con(None).is_ok() && con(Some("")).is_ok());
    assert!(con(Some(HOY)).is_ok());
    assert!(con(Some("2026-11-11")).unwrap_err().contains("futura"));
    for f in ["2026-02-30", "09/11/2026", "ayer"] {
        assert!(con(Some(f)).unwrap_err().contains("no es válida"), "{f}");
    }
}

#[test]
fn cada_caja_esta_en_la_farmacia_en_casa_o_ya_no_esta() {
    use SituacionCaja::*;
    for (estado, aparte, esperado) in [
        (EstadoEnvase::EnUso, false, EnCustodia),
        (EstadoEnvase::EnUso, true, EnCustodia),
        (EstadoEnvase::Devuelto, false, EnCasa),
        (EstadoEnvase::Agotado, false, Fuera),
        (EstadoEnvase::Agotado, true, EnCasa),
        (EstadoEnvase::Retirado, false, Fuera),
        (EstadoEnvase::Desechado, true, Fuera),
    ] {
        assert_eq!(
            situacion_caja(estado, aparte),
            esperado,
            "{estado:?} {aparte}"
        );
    }
}

#[test]
fn un_blister_entregado_que_aun_se_esta_tomando_se_distingue() {
    let avisar = Some(Actuacion::AvisarPacienteEntregado);
    let entregado = |en_curso| SituacionBlister::Entregado { en_curso };
    assert_eq!(
        situacion_blister(avisar, "2026-11-15", HOY),
        entregado(true)
    );
    assert_eq!(situacion_blister(avisar, HOY, HOY), entregado(true));
    assert_eq!(
        situacion_blister(avisar, "2026-11-09", HOY),
        entregado(false)
    );
    assert_eq!(
        situacion_blister(
            Some(Actuacion::RehacerBlisterNoEntregado),
            "2026-11-01",
            HOY
        ),
        SituacionBlister::SinEntregar
    );
    assert_eq!(
        situacion_blister(None, "2026-11-15", HOY),
        SituacionBlister::SinEfecto
    );
}
