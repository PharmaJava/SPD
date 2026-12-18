//! Migración 4 sobre una base REAL de versión 3 con datos (cifrada en disco): sólo añade, no toca lo que había y
//! deja el ATC sin dar por bueno. Datos inventados.
use std::path::PathBuf;

use crate::bd::*;
use crate::llave::nueva_clave_datos;
use crate::migracion_v4::MIGRACION_V4;

fn temp() -> (tempfile::TempDir, PathBuf) {
    let d = tempfile::tempdir().unwrap();
    let r = d.path().join("spd.db");
    (d, r)
}

fn base_v3_con_datos(r: &std::path::Path, k: &[u8; 32]) {
    let bd = Bd::crear_con(r, k, &[]).unwrap();
    assert_eq!(bd.version().unwrap(), 3);
    bd.exec(
        "INSERT INTO usuario(id,nombre,iniciales,rol,hash_clave) VALUES (1,'Farmacéutica Prueba','FP','farmaceutico','x');
         INSERT INTO paciente(id,id_publico,nombre,apellido1) VALUES (1,'00000000-0000-4000-8000-000000000001','Ana','Inventada');
         INSERT INTO medicamento(cn,nombre,descripcion_estado,color,forma) VALUES ('600001','Amoxicilina Ejemplo 500 mg','confirmada','blanco','redondo');
         INSERT INTO salud_dato(paciente_id,tipo,descripcion,registrado_por) VALUES (1,'alergia','Penicilinas',1);
         INSERT INTO salud_dato(paciente_id,tipo,descripcion,valor,registrado_por) VALUES (1,'peso','Peso','70',1);
         INSERT INTO ajuste(clave,valor) VALUES ('dias_validez_spd','14');",
    )
    .unwrap();
    bd.cerrar().unwrap();
}

fn uno<T: rusqlite::types::FromSql>(bd: &Bd, sql: &str) -> T {
    bd.query_row(sql, [], |f| f.get(0)).unwrap()
}

#[test]
fn la_4_se_aplica_a_una_base_v3_con_datos_sin_tocar_lo_que_habia() {
    let (_d, r) = temp();
    let k = nueva_clave_datos();
    base_v3_con_datos(&r, &k);

    // Sólo la 4 (las siguientes tienen su propia prueba).
    let bd = Bd::abrir_con(&r, &k, &[MIGRACION_V4]).unwrap();
    assert_eq!(bd.version().unwrap(), 4);
    // Lo de antes, igual.
    assert_eq!(
        uno::<String>(&bd, "SELECT nombre FROM medicamento WHERE cn='600001'"),
        "Amoxicilina Ejemplo 500 mg"
    );
    assert_eq!(
        uno::<String>(&bd, "SELECT descripcion_estado FROM medicamento"),
        "confirmada"
    );
    assert_eq!(uno::<i64>(&bd, "SELECT count(*) FROM salud_dato"), 2);
    assert_eq!(
        uno::<String>(
            &bd,
            "SELECT valor FROM ajuste WHERE clave='dias_validez_spd'"
        ),
        "14"
    );
    // Lo nuevo, sin dar nada por bueno.
    assert_eq!(
        uno::<String>(&bd, "SELECT atc_estado FROM medicamento"),
        "sin_datos"
    );
    assert_eq!(
        uno::<Option<String>>(&bd, "SELECT atc FROM medicamento"),
        None
    );
    assert_eq!(
        uno::<Option<String>>(&bd, "SELECT atc_origen FROM medicamento"),
        None
    );
    assert_eq!(
        uno::<Option<String>>(
            &bd,
            "SELECT atc_prefijo FROM salud_dato WHERE tipo='alergia'"
        ),
        None
    );
    bd.cerrar().unwrap();

    // Reabrir no la vuelve a aplicar (fallaría: las columnas ya existen).
    let bd = Bd::abrir_con(&r, &k, &[MIGRACION_V4]).unwrap();
    assert_eq!(bd.version().unwrap(), 4);
    assert_eq!(uno::<i64>(&bd, "SELECT count(*) FROM salud_dato"), 2);
}

#[test]
fn las_restricciones_nuevas_se_cumplen() {
    let (_d, r) = temp();
    let k = nueva_clave_datos();
    base_v3_con_datos(&r, &k);
    let bd = Bd::abrir(&r, &k).unwrap();
    // Un grupo ATC sólo en una alergia.
    assert!(bd
        .exec("UPDATE salud_dato SET atc_prefijo='J01C' WHERE tipo='peso'")
        .is_err());
    bd.exec("UPDATE salud_dato SET atc_prefijo='J01C', atc_grupo_nombre='Penicilinas', atc_grupo_fuente='farmaceutico' WHERE tipo='alergia'").unwrap();
    assert!(
        bd.exec("UPDATE salud_dato SET atc_prefijo='J01CA04X' WHERE tipo='alergia'")
            .is_err(),
        "más de 7"
    );
    assert!(bd
        .exec("UPDATE salud_dato SET atc_grupo_fuente='internet' WHERE tipo='alergia'")
        .is_err());
    assert!(bd
        .exec("UPDATE medicamento SET atc_estado='inventado'")
        .is_err());
    assert!(bd.exec("UPDATE medicamento SET atc_origen='otro'").is_err());
    assert!(
        bd.exec("UPDATE medicamento SET atc_confirmado_por=99")
            .is_err(),
        "usuario inexistente"
    );
    bd.exec("UPDATE medicamento SET atc='J01CA04', atc_origen='cima', atc_estado='confirmada', atc_confirmado_por=1").unwrap();
}

#[test]
fn una_base_nueva_sale_igual_que_una_migrada() {
    let (_d, r) = temp();
    let (_d2, r2) = temp();
    let k = nueva_clave_datos();
    base_v3_con_datos(&r, &k);
    let migrada = Bd::abrir(&r, &k).unwrap();
    let nueva = Bd::crear(&r2, &k).unwrap();
    let columnas = |bd: &Bd, t: &str| -> Vec<(String, String, i64, Option<String>)> {
        let mut st = bd
            .prepare(&format!("SELECT name, type, \"notnull\", dflt_value FROM pragma_table_info('{t}') ORDER BY cid"))
            .unwrap();
        st.query_map([], |f| Ok((f.get(0)?, f.get(1)?, f.get(2)?, f.get(3)?)))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap()
    };
    for t in ["medicamento", "salud_dato"] {
        assert_eq!(columnas(&migrada, t), columnas(&nueva, t), "{t}");
    }
    assert!(MIGRACIONES
        .iter()
        .any(|m| m.version == MIGRACION_V4.version));
}
