//! Bloque 4: bloqueo por inactividad y auditoría (sistema.test.ts), con el hueco de la última entrada cerrado.

use super::bloque3::{aj, entrar_como};
use super::*;
use crate::contexto::{auditar_en, DatosAuditoria};
use serde_json::json;

fn filtro(entidad: Option<&str>, id: Option<&str>, limite: Option<f64>) -> FiltroAuditoria {
    FiltroAuditoria {
        entidad: entidad.map(str::to_string),
        entidad_id: id.map(str::to_string),
        limite,
    }
}

/// `sinTriggers`: quita los disparadores que impiden tocar la auditoría.
fn sin_triggers(e: &mut Entorno) {
    e.s()
        .bd()
        .unwrap()
        .exec("DROP TRIGGER auditoria_sin_update; DROP TRIGGER auditoria_sin_delete;")
        .unwrap();
}

fn sql(e: &mut Entorno, q: &str) {
    e.s().bd().unwrap().exec(q).unwrap();
}

fn verificar(e: &mut Entorno) -> VerificacionAuditoria {
    e.s().verificar_auditoria().unwrap()
}

#[test]
fn bloquear_por_inactividad_equivale_a_bloquear_y_queda_en_la_auditoria() {
    let mut e = con_primer_uso();
    let b = e.s().bloqueo(Some("inactividad"), false).unwrap();
    assert!(!b.desbloqueado && b.sesion.is_none());
    e.s().desbloqueo(PASS).unwrap();
    e.s().iniciar_sesion(1.0, Some(PIN)).unwrap();
    let l = e
        .s()
        .listar_auditoria(&filtro(Some("sistema"), None, None))
        .unwrap();
    assert!(l
        .iter()
        .any(|x| x.accion == "bloquear" && x.motivo.as_deref() == Some("inactividad")));
}

#[test]
fn auditoria_resumen_filtros_orden_y_limite() {
    let mut e = con_primer_uso();
    e.s()
        .guardar_ajustes(&aj(json!({"bloqueoMinutos": 7})))
        .unwrap();
    let l = e
        .s()
        .listar_auditoria(&filtro(Some("ajustes"), None, None))
        .unwrap();
    assert_eq!(l.len(), 1);
    assert_eq!(l[0].usuario.as_deref(), Some("Marta Etxeberria"));
    assert_eq!(l[0].accion, "modificar");
    assert_eq!(l[0].resumen, "modificar ajustes: bloqueoMinutos: 5 → 7");
    let todas = e.s().listar_auditoria(&filtro(None, None, None)).unwrap();
    assert!(todas.len() >= 5);
    assert!(todas.windows(2).all(|w| w[1].id < w[0].id));
    assert_eq!(
        e.s()
            .listar_auditoria(&filtro(None, None, Some(2.0)))
            .unwrap()
            .len(),
        2
    );
    assert!(e
        .s()
        .listar_auditoria(&filtro(Some("usuario"), Some("1"), None))
        .unwrap()
        .iter()
        .all(|x| x.entidad_id.as_deref() == Some("1")));
    assert!(e
        .s()
        .listar_auditoria(&filtro(Some("no-existe"), None, None))
        .unwrap()
        .is_empty());
}

#[test]
fn auditoria_solo_titular_y_farmaceutico() {
    let mut e = con_primer_uso();
    entrar_como(&mut e, RolUsuario::Tecnico);
    mal(
        e.s().listar_auditoria(&filtro(None, None, None)),
        "SIN_PERMISO",
    );
    mal(e.s().verificar_auditoria(), "SIN_PERMISO");
    e.s().cerrar_sesion().unwrap();
    mal(
        e.s().listar_auditoria(&filtro(None, None, None)),
        "SIN_SESION",
    );
}

#[test]
fn primer_uso_deja_cuatro_entradas_validas_en_orden() {
    let mut e = con_primer_uso();
    let v = verificar(&mut e);
    assert!(v.ok);
    assert_eq!(v.entradas, 4);
    let l: Vec<String> = e
        .s()
        .listar_auditoria(&filtro(None, None, None))
        .unwrap()
        .iter()
        .rev()
        .map(|x| format!("{}:{}", x.accion, x.entidad))
        .collect();
    assert_eq!(
        l,
        [
            "crear:farmacia",
            "crear:usuario",
            "crear:momentos_toma",
            "login:usuario"
        ]
    );
}

#[test]
fn la_cadena_sana_verifica() {
    let mut e = con_primer_uso();
    for i in 0..4 {
        e.s()
            .guardar_ajustes(&aj(json!({"bloqueoMinutos": 10 + i})))
            .unwrap();
    }
    let v = verificar(&mut e);
    assert!(v.ok && v.entradas >= 8 && v.primer_error.is_none());
}

#[test]
fn modificar_una_entrada_se_detecta() {
    let mut e = con_primer_uso();
    e.s()
        .guardar_ajustes(&aj(json!({"bloqueoMinutos": 12})))
        .unwrap();
    sin_triggers(&mut e);
    sql(
        &mut e,
        "UPDATE auditoria SET motivo = 'cambiado a mano' WHERE id = 2",
    );
    let v = verificar(&mut e);
    assert!(!v.ok);
    let m = v.primer_error.unwrap();
    assert!(
        m.starts_with("Entrada nº 2") && m.contains("hash_incorrecto"),
        "{m}"
    );
}

#[test]
fn borrar_una_entrada_del_medio_se_detecta() {
    let mut e = con_primer_uso();
    e.s()
        .guardar_ajustes(&aj(json!({"bloqueoMinutos": 12})))
        .unwrap();
    sin_triggers(&mut e);
    sql(&mut e, "DELETE FROM auditoria WHERE id = 2");
    let v = verificar(&mut e);
    assert!(!v.ok && v.primer_error.unwrap().contains("cadena_rota"));
}

#[test]
fn borrar_la_primera_entrada_se_detecta() {
    let mut e = con_primer_uso();
    sin_triggers(&mut e);
    sql(&mut e, "DELETE FROM auditoria WHERE id = 1");
    assert!(!verificar(&mut e).ok);
}

#[test]
fn borrar_la_ultima_entrada_se_detecta_con_el_sello_guardado_aparte() {
    let mut e = con_primer_uso();
    e.s()
        .guardar_ajustes(&aj(json!({"bloqueoMinutos": 12})))
        .unwrap();
    sin_triggers(&mut e);
    sql(
        &mut e,
        "DELETE FROM auditoria WHERE id = (SELECT max(id) FROM auditoria)",
    );
    let v = verificar(&mut e);
    assert!(!v.ok && v.primer_error.unwrap().contains("sello"));
}

/// El hueco heredado del TS: borrar la última Y rehacer el testigo de dentro de la base. Lo ve `spd.estado`.
#[test]
fn borrar_la_ultima_y_rehacer_el_testigo_de_la_base_tambien_se_detecta() {
    let mut e = con_primer_uso();
    e.s()
        .guardar_ajustes(&aj(json!({"bloqueoMinutos": 12})))
        .unwrap();
    sin_triggers(&mut e);
    sql(
        &mut e,
        "DELETE FROM auditoria WHERE id = (SELECT max(id) FROM auditoria)",
    );
    sql(
        &mut e,
        "UPDATE ajuste SET valor = (SELECT hash FROM auditoria ORDER BY id DESC LIMIT 1) WHERE clave = 'auditoria_ultimo_hash'",
    );
    let v = verificar(&mut e);
    assert!(
        !v.ok,
        "la cadena es coherente y el testigo cuadra: sólo lo ve el sello de fuera"
    );
    let m = v.primer_error.unwrap();
    assert!(m.contains("sello guardado fuera de la base"), "{m}");
    // Y al reabrir se avisa como posible copia antigua (el cierre reescribe la entrada con el mismo id: otra historia).
    e.reabrir();
    let d = e.s().desbloqueo(PASS).unwrap().estado;
    assert!(d.aviso_seguridad.unwrap().contains("copia antigua"));
}

/// …y también si se borra la última y se escribe otra en su lugar (mismo número de entradas, otra historia).
#[test]
fn sustituir_la_ultima_entrada_por_otra_coherente_se_detecta() {
    let mut e = con_primer_uso();
    e.s()
        .guardar_ajustes(&aj(json!({"bloqueoMinutos": 12})))
        .unwrap();
    sin_triggers(&mut e);
    sql(
        &mut e,
        "DELETE FROM auditoria WHERE id = (SELECT max(id) FROM auditoria)",
    );
    let s = e.s();
    auditar_en(
        s.bd().unwrap(),
        &DatosAuditoria::new("ver", "nada"),
        Some(1),
        "2026-11-02T09:00:00.000Z",
    )
    .unwrap();
    let v = s.verificar_auditoria().unwrap();
    assert!(!v.ok);
}

#[test]
fn vaciarla_entera_o_quitar_el_sello_se_detecta() {
    let mut e = con_primer_uso();
    sin_triggers(&mut e);
    sql(&mut e, "DELETE FROM auditoria");
    assert!(!verificar(&mut e).ok);
    let mut f = con_primer_uso();
    sql(
        &mut f,
        "DELETE FROM ajuste WHERE clave = 'auditoria_ultimo_hash'",
    );
    let v = verificar(&mut f);
    assert!(!v.ok && v.primer_error.unwrap().contains("sello"));
}

#[test]
fn la_manipulacion_sobrevive_y_se_detecta_tras_reabrir() {
    let mut e = con_primer_uso();
    e.s()
        .guardar_ajustes(&aj(json!({"bloqueoMinutos": 12})))
        .unwrap();
    sin_triggers(&mut e);
    sql(&mut e, "UPDATE auditoria SET accion = 'otra' WHERE id = 1");
    e.s().persistir();
    e.reabrir();
    e.s().desbloqueo(PASS).unwrap();
    e.s().iniciar_sesion(1.0, Some(PIN)).unwrap();
    assert!(!verificar(&mut e).ok);
}

#[test]
fn auditar_escribe_con_el_usuario_enmascara_secretos_y_respeta_el_rollback() {
    let mut e = con_primer_uso();
    let s = e.s();
    let bd = s.bd().unwrap();
    bd.transaccion(|_| {
        s.auditar(
            DatosAuditoria::new("modificar", "paciente")
                .con_id(7)
                .con_antes(json!({"dosis": 1, "hash_clave": "secreto-1"}))
                .con_despues(json!({"dosis": 2, "pin": "1234"}))
                .con_motivo("ajuste"),
            s.sesion.as_ref().map(|x| x.id),
        )
    })
    .unwrap();
    let (u, antes, despues, id): (i64, String, String, String) = bd
        .query_row(
            "SELECT usuario_id, antes, despues, entidad_id FROM auditoria ORDER BY id DESC LIMIT 1",
            [],
            |f| Ok((f.get(0)?, f.get(1)?, f.get(2)?, f.get(3)?)),
        )
        .unwrap();
    assert_eq!((u, id.as_str()), (1, "7"));
    assert!(!antes.contains("secreto-1") && !despues.contains("1234"));
    let n: i64 = bd
        .query_row("SELECT count(*) FROM auditoria", [], |f| f.get(0))
        .unwrap();
    let r: ResultadoSpd<()> = bd.transaccion(|_| {
        s.auditar(DatosAuditoria::new("x", "y"), None)?;
        Err(ErrorSpd::simple("revertir"))
    });
    assert!(r.is_err());
    let n2: i64 = bd
        .query_row("SELECT count(*) FROM auditoria", [], |f| f.get(0))
        .unwrap();
    assert_eq!(n, n2);
    assert!(s.verificar_auditoria().unwrap().ok);
}
