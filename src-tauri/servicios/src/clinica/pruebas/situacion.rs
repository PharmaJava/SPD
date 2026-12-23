//! Volver a activar a un paciente y dar por hecha la revisión del tratamiento (datos inventados).

use serde_json::{json, Value};

use super::clinica_base::{crear_paciente, datos, id};
use super::*;
use crate::contrato::RolUsuario as Rol;

fn salir(m: &Montaje, pid: i64, motivo: &str, estado: &str) -> ResultadoSpd<Value> {
    m.api()
        .llamar("darDeBajaPaciente", json!([pid, motivo, estado]))
}

fn volver(m: &Montaje, pid: i64, motivo: Value, error: Value) -> ResultadoSpd<Value> {
    m.api()
        .llamar("reactivarPaciente", json!([pid, motivo, error]))
}

fn ficha(m: &Montaje, pid: i64) -> Value {
    bien(m.api().llamar("obtenerPaciente", json!([pid])))
}

#[test]
fn pausado_vuelve_con_motivo_auditado_y_sin_tocar_el_resto_de_la_ficha() {
    let m = farma();
    let p = crear_paciente(
        &m,
        json!({ "telefono": "600000000", "notas": "Avisar a la hija" }),
    );
    let pid = id(&p);
    assert!(ficha(&m, pid).get("estadoDesde").is_none());
    bien(salir(&m, pid, "Ingreso en el hospital", "pausado"));
    *m.t.reloj.borrow_mut() = "2026-11-20T09:00:00Z".parse().unwrap();
    let f = ficha(&m, pid);
    assert_eq!(
        f["estadoDesde"], "2026-11-02",
        "el día de la pausa, no el de hoy"
    );
    assert_eq!(f["motivoEstado"], "Ingreso en el hospital");
    mal(
        volver(&m, pid, json!("   "), Value::Null),
        Some("VALIDACION"),
        Some("motivo"),
    );
    assert_eq!(ficha(&m, pid)["estado"], "pausado");
    let r = bien(volver(&m, pid, json!("Alta hospitalaria"), Value::Null));
    assert_eq!(r["estado"], "activo");
    let f = ficha(&m, pid);
    assert_eq!(f["motivoEstado"], Value::Null);
    assert!(f.get("estadoDesde").is_none());
    assert_eq!(f["telefono"], "600000000");
    assert_eq!(f["notas"], "Avisar a la hija");
    assert_eq!(
        m.texto("SELECT motivo FROM auditoria WHERE accion = 'reactivar' AND entidad = 'paciente'")
            .as_deref(),
        Some("Alta hospitalaria")
    );
    // Lo de antes (por qué estaba pausado) no se pierde: queda en el «antes» de la auditoría.
    assert!(m
        .texto("SELECT antes FROM auditoria WHERE accion = 'reactivar'")
        .unwrap()
        .contains("Ingreso en el hospital"));
    mal(
        volver(&m, pid, json!("otra vez"), Value::Null),
        Some("ESTADO"),
        Some("ya está activo"),
    );
}

#[test]
fn de_baja_vuelve_y_pierde_la_fecha_de_baja() {
    let m = farma();
    let pid = id(&crear_paciente(&m, json!({})));
    bien(salir(&m, pid, "Cambia de farmacia", "baja"));
    assert_eq!(ficha(&m, pid)["estadoDesde"], "2026-11-02");
    let r = bien(volver(&m, pid, json!("Ha vuelto"), Value::Null));
    assert_eq!(
        (r["estado"].as_str(), &r["bajaEn"]),
        (Some("activo"), &Value::Null)
    );
}

#[test]
fn un_fallecido_solo_vuelve_confirmando_el_error_por_ningun_camino_se_salta() {
    let m = farma();
    let pid = id(&crear_paciente(&m, json!({})));
    bien(salir(&m, pid, "Fallece", "fallecido"));
    mal(
        volver(&m, pid, json!("Era otro"), json!(false)),
        Some("FALLECIDO_SIN_CONFIRMAR"),
        Some("por error"),
    );
    // Ni al guardar la ficha pidiendo «activo»…
    mal(
        m.api().llamar(
            "guardarPaciente",
            json!([datos(
                json!({ "id": pid, "estado": "activo", "nombre": "Cambiado" })
            )]),
        ),
        Some("FALLECIDO_SIN_CONFIRMAR"),
        None,
    );
    // …ni pasándolo antes a «baja».
    mal(salir(&m, pid, "atajo", "baja"), Some("ESTADO"), None);
    let f = ficha(&m, pid);
    assert_eq!(
        (f["estado"].as_str(), f["nombre"].as_str()),
        (Some("fallecido"), Some("Ana"))
    );
    let r = bien(volver(&m, pid, json!("Era otro paciente"), json!(true)));
    assert_eq!(r["estado"], "activo");
    assert_eq!(
        m.texto("SELECT motivo FROM auditoria WHERE accion = 'reactivar'")
            .as_deref(),
        Some("Se marcó como fallecido por error. Era otro paciente")
    );
}

#[test]
fn sin_sesion_no_se_reactiva_y_si_falla_la_auditoria_no_se_cambia_nada() {
    let m = farma();
    let pid = id(&crear_paciente(&m, json!({})));
    bien(salir(&m, pid, "Vacaciones", "pausado"));
    m.t.cambiar_usuario(None);
    mal(
        volver(&m, pid, json!("x"), Value::Null),
        Some("SIN_SESION"),
        None,
    );
    m.t.cambiar_usuario(Some(Rol::Farmaceutico));
    let rota = Envoltura {
        base: &m.t,
        bloqueada: false,
        auditoria_rota: true,
    };
    let api = Api {
        ctx: &rota,
        listado: &m.listado,
    };
    mal(
        api.llamar("reactivarPaciente", json!([pid, "Vuelve"])),
        Some("ERROR_INTERNO"),
        None,
    );
    assert_eq!(ficha(&m, pid)["estado"], "pausado");
}

fn revisar(m: &Montaje, r: Value) -> ResultadoSpd<Value> {
    m.api().llamar("registrarRevision", json!([r]))
}

#[test]
fn revision_hecha_mueve_la_fecha_y_deja_la_nota_en_la_auditoria() {
    let m = farma();
    let pid = id(&crear_paciente(
        &m,
        json!({ "proximaRevision": "2026-10-15" }),
    ));
    let vencida = |m: &Montaje| {
        bien(m.api().llamar("panelHoy", json!([])))["tareas"]
            .as_array()
            .unwrap()
            .iter()
            .any(|t| t["tipo"] == "revision_vencida")
    };
    assert!(vencida(&m), "antes de revisarla, «Hoy» avisa");
    let r = bien(revisar(
        &m,
        json!({ "pacienteId": pid, "proxima": "2027-05-02", "nota": "Sin cambios; hablado con su médica" }),
    ));
    assert_eq!(r["proximaRevision"], "2027-05-02");
    assert!(!vencida(&m), "y después ya no");
    let motivo = m
        .texto("SELECT motivo FROM auditoria WHERE accion = 'revisar_tratamiento'")
        .unwrap();
    assert_eq!(
        motivo,
        "Revisión del tratamiento hecha el 02/11/2026. Próxima: 02/05/2027. Nota: Sin cambios; hablado con su médica"
    );
    assert_eq!(
        m.texto("SELECT antes FROM auditoria WHERE accion = 'revisar_tratamiento'")
            .as_deref(),
        Some("{\"proximaRevision\":\"2026-10-15\"}")
    );
}

#[test]
fn revision_hecha_solo_farmaceutico_o_titular_y_con_fecha_futura() {
    let m = farma();
    let pid = id(&crear_paciente(
        &m,
        json!({ "proximaRevision": "2026-10-15" }),
    ));
    for f in ["2026-11-02", "2020-01-01", "2072-05-02", "2027-02-30", ""] {
        mal(
            revisar(&m, json!({ "pacienteId": pid, "proxima": f })),
            Some("VALIDACION"),
            None,
        );
    }
    m.t.cambiar_usuario(Some(Rol::Tecnico));
    mal(
        revisar(&m, json!({ "pacienteId": pid, "proxima": "2027-05-02" })),
        Some("PERMISO"),
        None,
    );
    m.t.cambiar_usuario(Some(Rol::Titular));
    assert_eq!(ficha(&m, pid)["proximaRevision"], "2026-10-15");
    bien(revisar(
        &m,
        json!({ "pacienteId": pid, "proxima": "2027-05-02" }),
    ));
    bien(salir(&m, pid, "Se va", "baja"));
    mal(
        revisar(&m, json!({ "pacienteId": pid, "proxima": "2027-06-02" })),
        Some("ESTADO"),
        None,
    );
}
