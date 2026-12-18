//! Base SQLCipher: traduce `tests/db.test.ts` y añade lo propio del cifrado en disco.
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::PathBuf;

use crate::bd::*;
use crate::error::*;
use crate::llave::nueva_clave_datos;

fn temp() -> (tempfile::TempDir, PathBuf) {
    let d = tempfile::tempdir().unwrap();
    let r = d.path().join("spd.db");
    (d, r)
}

fn ins(bd: &Bd, nombre: &str) -> ResultadoSpd<Ejecutado> {
    bd.run(
        "INSERT INTO usuario(nombre,iniciales,rol,hash_clave) VALUES (?,?,?,?)",
        (nombre, "X", "tecnico", "x"),
    )
}

fn nombres(bd: &Bd) -> Vec<String> {
    let mut st = bd
        .prepare("SELECT nombre FROM usuario ORDER BY id")
        .unwrap();
    st.query_map([], |r| r.get(0))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap()
}

fn codigo<T>(r: Result<T, ErrorSpd>) -> String {
    r.err()
        .map(|e| e.codigo)
        .unwrap_or_else(|| "SIN_ERROR".into())
}

#[test]
fn el_esquema_es_db_schema_sql_sin_wal() {
    assert!(ESQUEMA_SQL.contains("CREATE TABLE farmacia"));
    assert!(!esquema_aplicable().to_uppercase().contains("JOURNAL_MODE"));
}

#[test]
fn base_nueva_esquema_aplicado_version_y_claves_foraneas() {
    let (_d, r) = temp();
    let bd = Bd::crear(&r, &nueva_clave_datos()).unwrap();
    assert_eq!(bd.version().unwrap(), version_esquema());
    assert_eq!(version_esquema(), 8);
    let n: i64 = bd
        .query_row(
            "SELECT count(*) FROM sqlite_master WHERE type='table'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert!(n >= 28, "{n}");
    assert!(bd
        .exec("INSERT INTO contacto(paciente_id,tipo,nombre) VALUES (999,'cuidador','x')")
        .is_err());
    let modo: String = bd
        .query_row("PRAGMA journal_mode", [], |r| r.get(0))
        .unwrap();
    assert_eq!(modo, "delete");
}

#[test]
fn run_get_all_y_ultimo_id() {
    let bd = Bd::en_memoria().unwrap();
    let a = bd
        .run(
            "INSERT INTO usuario(nombre,iniciales,rol,hash_clave) VALUES (?,?,?,?)",
            ("Ana", "A", "titular", "x"),
        )
        .unwrap();
    assert_eq!(
        a,
        Ejecutado {
            cambios: 1,
            ultimo_id: 1
        }
    );
    let n: String = bd
        .query_row("SELECT nombre FROM usuario WHERE id=?", [1], |r| r.get(0))
        .unwrap();
    assert_eq!(n, "Ana");
    assert_eq!(nombres(&bd).len(), 1);
    assert!(bd
        .query_row("SELECT nombre FROM usuario WHERE id=99", [], |r| r
            .get::<_, String>(0))
        .is_err());
}

#[test]
fn transaccion_confirma_y_revierte_anidada_con_savepoint() {
    let bd = Bd::en_memoria().unwrap();
    bd.transaccion(|bd| ins(bd, "a")).unwrap();
    let r: ResultadoSpd<()> = bd.transaccion(|bd| {
        ins(bd, "b")?;
        Err(ErrorSpd::simple("falla"))
    });
    assert_eq!(r.unwrap_err().mensaje, "falla");
    assert_eq!(nombres(&bd).len(), 1);
    bd.transaccion(|bd| {
        ins(bd, "c")?;
        let interna: ResultadoSpd<()> = bd.transaccion(|bd| {
            ins(bd, "d")?;
            Err(ErrorSpd::simple("interna"))
        });
        assert!(interna.is_err());
        ins(bd, "e")
    })
    .unwrap();
    assert_eq!(nombres(&bd), ["a", "c", "e"]);
    assert!(!bd.en_transaccion());
}

#[test]
fn un_panico_dentro_de_la_transaccion_la_deshace() {
    let bd = Bd::en_memoria().unwrap();
    let r = catch_unwind(AssertUnwindSafe(|| {
        let _: ResultadoSpd<()> = bd.transaccion(|bd| {
            ins(bd, "x")?;
            panic!("boom")
        });
    }));
    assert!(r.is_err());
    assert!(!bd.en_transaccion());
    assert!(nombres(&bd).is_empty());
    bd.transaccion(|bd| ins(bd, "y")).unwrap();
    assert_eq!(nombres(&bd), ["y"]);
}

#[test]
fn cerrar_y_reabrir_conserva_los_datos_y_no_vuelve_a_aplicar_el_esquema() {
    let (_d, r) = temp();
    let k = nueva_clave_datos();
    let bd = Bd::crear(&r, &k).unwrap();
    ins(&bd, "Z").unwrap();
    bd.cerrar().unwrap();
    let bd = Bd::abrir(&r, &k).unwrap();
    assert_eq!(nombres(&bd), ["Z"]);
    assert_eq!(bd.version().unwrap(), version_esquema());
}

#[test]
fn la_auditoria_no_se_puede_modificar_ni_borrar() {
    let bd = Bd::en_memoria().unwrap();
    bd.exec("INSERT INTO auditoria(accion,entidad,hash_previo,hash) VALUES ('x','y','0','1')")
        .unwrap();
    assert!(bd
        .exec("DELETE FROM auditoria")
        .unwrap_err()
        .mensaje
        .contains("no se borra"));
    assert!(bd
        .exec("UPDATE auditoria SET accion='z'")
        .unwrap_err()
        .mensaje
        .contains("no se modifica"));
}

#[test]
fn una_base_de_version_futura_se_rechaza() {
    let (_d, r) = temp();
    let k = nueva_clave_datos();
    let bd = Bd::crear(&r, &k).unwrap();
    bd.exec("PRAGMA user_version = 99;").unwrap();
    bd.cerrar().unwrap();
    let e = Bd::abrir(&r, &k).err().unwrap();
    assert_eq!(e.codigo, COD_VERSION_BASE);
    assert!(e.mensaje.contains("más nueva"));
}

#[test]
fn clave_erronea_o_fichero_ajeno_dan_fichero_corrupto_sin_panico() {
    let (d, r) = temp();
    let k = nueva_clave_datos();
    Bd::crear(&r, &k).unwrap().cerrar().unwrap();
    assert_eq!(codigo(Bd::abrir(&r, &nueva_clave_datos())), COD_FICHERO);
    assert_eq!(codigo(Bd::abrir(&r, &[0u8; 32])), COD_FICHERO);
    let basura = d.path().join("basura.db");
    std::fs::write(&basura, vec![7u8; 8192]).unwrap();
    assert_eq!(codigo(Bd::abrir(&basura, &k)), COD_FICHERO);
    assert_eq!(
        codigo(Bd::abrir(&d.path().join("no.db"), &k)),
        COD_NO_INICIALIZADO
    );
    // y crear encima de algo que ya existe no lo pisa
    assert_eq!(codigo(Bd::crear(&r, &k)), COD_YA_INICIALIZADO);
    assert!(Bd::abrir(&r, &k).is_ok());
}

#[test]
fn una_pagina_manipulada_no_pasa_desapercibida() {
    let (_d, r) = temp();
    let k = nueva_clave_datos();
    let bd = Bd::crear(&r, &k).unwrap();
    for i in 0..200 {
        ins(&bd, &format!("persona-{i}")).unwrap();
    }
    bd.cerrar().unwrap();
    let mut b = std::fs::read(&r).unwrap();
    let n = b.len();
    b[n / 2] ^= 0xff;
    std::fs::write(&r, b).unwrap();
    let res = Bd::abrir(&r, &k).and_then(|bd| {
        let mut st = bd.prepare("SELECT * FROM usuario")?;
        let filas = st.query_map([], |_| Ok(()))?.collect::<Result<Vec<_>, _>>();
        filas.map_err(ErrorSpd::from)?;
        bd.query_row("PRAGMA integrity_check", [], |r| r.get::<_, String>(0))
            .map_err(ErrorSpd::from)
    });
    assert!(!matches!(res.as_deref(), Ok("ok")), "{res:?}");
}

#[test]
fn nada_en_claro_en_disco() {
    let (_d, r) = temp();
    let bd = Bd::crear(&r, &nueva_clave_datos()).unwrap();
    ins(&bd, "Paciente-Secreta-Zubiri").unwrap();
    bd.cerrar().unwrap();
    let b = std::fs::read(&r).unwrap();
    let tiene = |a: &[u8]| b.windows(a.len()).any(|w| w == a);
    assert!(!tiene(b"Secreta"));
    assert!(!tiene(b"SQLite format"));
    assert!(!tiene(b"CREATE TABLE"));
}

#[test]
fn rekey_la_clave_vieja_deja_de_abrir_y_la_nueva_abre() {
    let (_d, r) = temp();
    let (k1, k2) = (nueva_clave_datos(), nueva_clave_datos());
    let bd = Bd::crear(&r, &k1).unwrap();
    ins(&bd, "Ana").unwrap();
    bd.rekey(&k2).unwrap();
    ins(&bd, "Beto").unwrap(); // la conexión sigue viva
    bd.cerrar().unwrap();
    assert_eq!(codigo(Bd::abrir(&r, &k1)), COD_FICHERO);
    assert_eq!(nombres(&Bd::abrir(&r, &k2).unwrap()), ["Ana", "Beto"]);
}

#[test]
fn rekey_dentro_de_una_transaccion_se_rechaza() {
    let (_d, r) = temp();
    let bd = Bd::crear(&r, &nueva_clave_datos()).unwrap();
    let e = bd
        .transaccion(|bd| bd.rekey(&nueva_clave_datos()))
        .unwrap_err();
    assert_eq!(e.codigo, COD_ERROR_INTERNO);
}

// ───────────────────────────── migraciones ─────────────────────────────

fn m4(bd: &Bd) -> ResultadoSpd<()> {
    bd.exec("CREATE TABLE prueba_v4 (x INTEGER)")
}
fn m5(bd: &Bd) -> ResultadoSpd<()> {
    bd.exec("ALTER TABLE prueba_v4 ADD COLUMN y TEXT")
}
fn m5_falla(bd: &Bd) -> ResultadoSpd<()> {
    bd.exec("ALTER TABLE prueba_v4 ADD COLUMN y TEXT")?;
    Err(ErrorSpd::simple("migración rota"))
}

const V4: Migracion = Migracion {
    version: 4,
    aplicar: m4,
};
const V5: Migracion = Migracion {
    version: 5,
    aplicar: m5,
};

#[test]
fn migraciones_numeradas_se_aplican_en_orden_a_una_base_nueva_y_a_una_existente() {
    let (_d, r) = temp();
    let k = nueva_clave_datos();
    // base nueva: esquema (v3) y después 4 y 5
    let (_d2, r2) = temp();
    let bd = Bd::crear_con(&r2, &k, &[V4, V5]).unwrap();
    assert_eq!(bd.version().unwrap(), 5);
    bd.exec("INSERT INTO prueba_v4(x,y) VALUES (1,'a')")
        .unwrap();
    // base existente en v3 → se pone al día al abrir
    Bd::crear_con(&r, &k, &[]).unwrap().cerrar().unwrap();
    let bd = Bd::abrir_con(&r, &k, &[V4]).unwrap();
    assert_eq!(bd.version().unwrap(), 4);
    bd.cerrar().unwrap();
    let bd = Bd::abrir_con(&r, &k, &[V4, V5]).unwrap();
    assert_eq!(bd.version().unwrap(), 5);
    bd.cerrar().unwrap();
    // el programa viejo (sin esas migraciones) rechaza la base nueva
    assert_eq!(codigo(Bd::abrir_con(&r, &k, &[])), COD_VERSION_BASE);
}

#[test]
fn una_migracion_que_falla_no_deja_nada_a_medias() {
    let (_d, r) = temp();
    let k = nueva_clave_datos();
    Bd::crear_con(&r, &k, &[V4]).unwrap().cerrar().unwrap();
    let rota = Migracion {
        version: 5,
        aplicar: m5_falla,
    };
    let e = Bd::abrir_con(&r, &k, &[V4, rota]).err().unwrap();
    assert_eq!(e.mensaje, "migración rota");
    let bd = Bd::abrir_con(&r, &k, &[V4]).unwrap();
    assert_eq!(bd.version().unwrap(), 4);
    let cols: i64 = bd
        .query_row(
            "SELECT count(*) FROM pragma_table_info('prueba_v4')",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(cols, 1);
}

#[test]
fn migraciones_no_consecutivas_se_rechazan() {
    let bd = Bd::en_memoria().unwrap();
    assert_eq!(codigo(migrar_con(&bd, &[V5])), COD_ERROR_INTERNO);
    // Las del programa, consecutivas desde la 4.
    assert!(MIGRACIONES
        .iter()
        .enumerate()
        .all(|(i, m)| m.version == VERSION_ESQUEMA_INICIAL + 1 + i as i64));
    assert_eq!(MIGRACIONES.len(), 5);
    assert_eq!(version_esquema(), 8);
}
