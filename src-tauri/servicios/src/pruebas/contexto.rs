//! Contexto y auditoría encadenada: la cadena que escribe `auditar_en` la verifica el dominio.
use rusqlite::OptionalExtension;
use serde_json::json;
use spd_dominio::auditoria::{verificar_cadena, HASH_GENESIS};

use crate::contexto::*;
use crate::contexto_pruebas::*;
use crate::contrato::RolUsuario;

#[test]
fn contexto_de_pruebas_como_el_ts() {
    let ctx = ContextoPruebas::por_defecto();
    let s = ctx.sesion().unwrap();
    assert_eq!(s.rol, RolUsuario::Farmaceutico);
    assert_eq!(s.nombre, "Farma Prueba");
    assert_eq!(s.iniciales, "FA");
    assert_eq!(s.id, ctx.id_de(RolUsuario::Farmaceutico));
    assert_eq!(iso_js(ctx.ahora()), "2026-11-02T09:00:00.000Z");
    let bd = ctx.bd().unwrap();
    let usuarios: i64 = bd
        .query_row("SELECT count(*) FROM usuario", [], |r| r.get(0))
        .unwrap();
    assert_eq!(usuarios, 4);
    let momentos: Vec<String> = bd
        .prepare("SELECT nombre FROM momento_toma ORDER BY orden")
        .unwrap()
        .query_map([], |r| r.get(0))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    assert_eq!(momentos, ["Desayuno", "Comida", "Cena", "Acostarse"]);
    let farmacia: String = bd
        .query_row("SELECT nombre FROM farmacia WHERE id = 1", [], |r| r.get(0))
        .unwrap();
    assert_eq!(farmacia, "Farmacia de Prueba");

    assert_eq!(
        ctx.cambiar_usuario(Some(RolUsuario::Titular))
            .unwrap()
            .iniciales,
        "TI"
    );
    assert_eq!(ctx.sesion().unwrap().rol, RolUsuario::Titular);
    assert!(ctx.cambiar_usuario(None).is_none());
    assert!(ctx.sesion().is_none());
    assert!(crear_contexto_pruebas(None, FECHA_PRUEBAS)
        .sesion()
        .is_none());

    ctx.persistir();
    ctx.persistir();
    assert_eq!(ctx.persistencias(), 2);
    // Sin `identificarValidador`: vale la sesión (lo decide quien llama).
    assert!(ctx.identificar_validador(Some(1.0)).is_none());
}

#[test]
fn la_cadena_que_se_escribe_verifica() {
    let ctx = crear_contexto_pruebas(Some(RolUsuario::Tecnico), "2026-11-02T09:00:00.123Z");
    // El TS pone los milisegundos a .000Z.
    assert_eq!(ctx.momento(), "2026-11-02T09:00:00.000Z");
    ctx.auditar(
        DatosAuditoria::new("crear", "paciente")
            .con_id(7)
            .con_despues(json!({"nombre": "Rosa", "peso": 70.0})),
    )
    .unwrap();
    *ctx.reloj.borrow_mut() += chrono::Duration::minutes(5);
    ctx.auditar(
        DatosAuditoria::new("modificar", "usuario")
            .con_id("3")
            .con_antes(json!({"pin": "1234", "nombre": "A"}))
            .con_despues(json!({"pin": "9999", "nombre": "B"}))
            .con_motivo("cambio"),
    )
    .unwrap();
    // A nombre de otro (quien valida sin PIN) y de nadie.
    let farma = ctx.id_de(RolUsuario::Farmaceutico);
    ctx.auditar(
        DatosAuditoria::new("validar", "preparacion")
            .con_id(1)
            .a_nombre_de(Some(farma)),
    )
    .unwrap();
    ctx.auditar(DatosAuditoria::new("desbloquear", "sistema").a_nombre_de(None))
        .unwrap();
    assert_eq!(ctx.auditadas.borrow().len(), 4);

    let bd = ctx.bd().unwrap();
    let entradas = leer_auditoria(bd).unwrap();
    assert_eq!(entradas.len(), 4);
    assert!(
        verificar_cadena(&entradas).ok,
        "{:?}",
        verificar_cadena(&entradas)
    );
    assert_eq!(entradas[0].hash_previo, HASH_GENESIS);
    assert_eq!(entradas[0].momento, "2026-11-02T09:00:00.000Z");
    assert_eq!(entradas[1].momento, "2026-11-02T09:05:00.000Z");
    assert_eq!(entradas[0].usuario_id, Some(ctx.id_de(RolUsuario::Tecnico)));
    assert_eq!(entradas[0].entidad_id.as_deref(), Some("7"));
    assert_eq!(entradas[2].usuario_id, Some(farma));
    assert_eq!(entradas[3].usuario_id, None);
    assert_eq!(entradas[3].antes, serde_json::Value::Null);
    // Los campos ocultos no llegan a la base.
    assert_eq!(entradas[1].antes, json!({"pin": "***", "nombre": "A"}));
    // El JSON guardado es el de JSON.stringify (70, no 70.0).
    let texto: String = bd
        .query_row(
            "SELECT despues FROM auditoria ORDER BY id LIMIT 1",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(texto, r#"{"nombre":"Rosa","peso":70}"#);
    let nulo: String = bd
        .query_row("SELECT antes FROM auditoria ORDER BY id LIMIT 1", [], |r| {
            r.get(0)
        })
        .unwrap();
    assert_eq!(nulo, "null");
    // Testigo del último eslabón.
    let testigo: Option<String> = bd
        .query_row(
            "SELECT valor FROM ajuste WHERE clave = ?",
            [ULTIMO_HASH],
            |r| r.get(0),
        )
        .optional()
        .unwrap();
    assert_eq!(testigo.as_deref(), Some(entradas[3].hash.as_str()));
}

#[test]
fn una_entrada_alterada_rompe_la_cadena() {
    let ctx = ContextoPruebas::por_defecto();
    for i in 0..3 {
        ctx.auditar(DatosAuditoria::new("ver", "paciente").con_id(i))
            .unwrap();
    }
    let mut e = leer_auditoria(ctx.bd().unwrap()).unwrap();
    assert!(verificar_cadena(&e).ok);
    e[1].accion = "crear".into();
    assert!(!verificar_cadena(&e).ok);
}

#[test]
fn usuario_efectivo_como_el_ts() {
    let ctx = ContextoPruebas::por_defecto();
    let s = ctx.sesion().unwrap();
    assert_eq!(
        DatosAuditoria::new("a", "b").usuario_efectivo(Some(&s)),
        Some(s.id)
    );
    assert_eq!(DatosAuditoria::new("a", "b").usuario_efectivo(None), None);
    assert_eq!(
        DatosAuditoria::new("a", "b")
            .a_nombre_de(None)
            .usuario_efectivo(Some(&s)),
        None
    );
    assert_eq!(
        DatosAuditoria::new("a", "b")
            .a_nombre_de(Some(99))
            .usuario_efectivo(Some(&s)),
        Some(99)
    );
}

#[test]
fn iso_y_json_como_js() {
    let f = chrono::DateTime::parse_from_rfc3339("2026-03-29T01:02:03.4Z")
        .unwrap()
        .with_timezone(&chrono::Utc);
    assert_eq!(iso_js(f), "2026-03-29T01:02:03.400Z");
    assert_eq!(
        json_js(&json!({"b": 1.0, "a": [2.5, 3.0, -0.0], "c": null})),
        r#"{"b":1,"a":[2.5,3,0],"c":null}"#
    );
}
