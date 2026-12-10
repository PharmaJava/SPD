//! Traducción de `tests/contexto-pruebas.test.ts`.
//!
//! El TS usa `tests/ayudas/contexto-pruebas.ts` (servicios: base en memoria, `ctx.auditar`). Aquí sólo se prueba la
//! parte de dominio: se reproduce lo que hace `ctx.auditar` (momento del reloj con `.000Z`, usuario de la sesión,
//! `antes ?? null`, encadenado con el último hash) y lo que hace la prueba al leer las filas (`JSON.stringify` al
//! guardar, `JSON.parse` al leer), y se verifica la cadena. Lo de la base lo prueba `spd-servicios`.

use serde_json::{json, Value};

use crate::auditoria::*;

#[test]
fn el_contexto_de_pruebas_audita_con_la_cadena_de_hash_valida() {
    let momento = "2026-11-02T09:00:00.000Z";
    let usuario_farmaceutico = Some(2); // el segundo usuario que crea la ayuda
    let llamadas = [
        ("crear", Value::Null, json!({"nombre": "A"})),
        ("modificar", json!({"nombre": "A"}), json!({"nombre": "B"})),
    ];
    // Filas como las guarda la ayuda: antes/despues como texto JSON.
    let mut filas: Vec<(EntradaAuditoria, String, String)> = Vec::new();
    for (accion, antes, despues) in llamadas {
        let previo = filas
            .last()
            .map_or(HASH_GENESIS.to_string(), |f| f.0.hash.clone());
        let e = crear_entrada(
            &DatosEntrada {
                momento: momento.into(),
                usuario_id: usuario_farmaceutico,
                accion: accion.into(),
                entidad: "paciente".into(),
                entidad_id: Some("1".into()),
                antes,
                despues,
                motivo: None,
                campos_ocultos: None,
            },
            &previo,
        )
        .unwrap();
        let a = serde_json::to_string(&e.antes).unwrap();
        let d = serde_json::to_string(&e.despues).unwrap();
        filas.push((e, a, d));
    }
    assert_eq!(filas.len(), 2);
    let entradas: Vec<EntradaAuditoria> = filas
        .into_iter()
        .map(|(e, a, d)| EntradaAuditoria {
            antes: serde_json::from_str(&a).unwrap(),
            despues: serde_json::from_str(&d).unwrap(),
            ..e
        })
        .collect();
    assert!(verificar_cadena(&entradas).ok);
}
