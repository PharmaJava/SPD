//! Parte de clínica de `tests/endurecimiento.test.ts` (punto 7: auditoría de los listados de pacientes).
use chrono::Duration;
use serde_json::json;

use super::*;

#[test]
fn listar_pacientes_audita_la_consulta_de_listado_una_vez_por_sesion_y_minuto_sin_el_texto_buscado()
{
    let m = farma();
    let n = || m.n("SELECT count(*) FROM auditoria WHERE entidad = 'listado_pacientes'");
    let listar = |f: Value| m.api().llamar("listarPacientes", json!([f])).unwrap();
    listar(json!({}));
    listar(json!({}));
    listar(json!({ "estado": "todos" }));
    assert_eq!(n(), 1);
    listar(json!({ "texto": "García López" }));
    listar(json!({ "texto": "otra" }));
    assert_eq!(n(), 2); // la búsqueda es otro tipo
    let mut st = m
        .bd()
        .prepare("SELECT coalesce(antes,'') || coalesce(despues,'') || coalesce(motivo,'') FROM auditoria WHERE entidad = 'listado_pacientes'")
        .unwrap();
    let filas: Vec<String> = st
        .query_map([], |r| r.get::<_, String>(0))
        .unwrap()
        .map(Result::unwrap)
        .collect();
    assert!(!filas.iter().any(|f| f.contains("Garc")), "{filas:?}");
    let ahora = *m.t.reloj.borrow();
    *m.t.reloj.borrow_mut() = ahora + Duration::milliseconds(61_000);
    listar(json!({}));
    assert_eq!(n(), 3);
    m.t.cambiar_usuario(Some(RolUsuario::Titular));
    listar(json!({}));
    assert_eq!(n(), 4); // otra sesión
}
