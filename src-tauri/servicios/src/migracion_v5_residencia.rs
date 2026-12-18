//! Migración 5: residencias por lotes y registro de quién recoge el SPD.
//!
//! SÓLO AÑADE (columnas que admiten nulo o tienen valor por defecto, y un índice): nada se borra ni se reescribe, y
//! las filas anteriores quedan tal cual (sus columnas nuevas, vacías).
//!
//! - `paciente.planta`: para agrupar a los residentes por planta (la habitación ya existía).
//! - `entrega`: documento de quien recoge (y su tipo: DNI, NIE o extranjero sin validar), relación con el paciente y
//!   si se confirmó que recogía alguien no autorizado. La firma ya tenía su columna (`entrega.firma`, BLOB):
//!   se guarda en ella, como PNG, dentro de la base cifrada.
//! - `albaran_entrega` (ya existía para agrupar blísteres de un centro): periodo del lote, documento y relación de
//!   quien recoge y la confirmación de no autorizado.
//! - Índice `preparacion(paciente_id, fecha_inicio)`: el lote busca el blíster del periodo de cada residente.

use crate::bd::{Bd, Migracion};
use crate::error::ResultadoSpd;

pub const SQL_V5: &str = "
ALTER TABLE paciente ADD COLUMN planta TEXT;

ALTER TABLE entrega ADD COLUMN recoge_documento TEXT;
ALTER TABLE entrega ADD COLUMN recoge_tipo_documento TEXT
  CHECK (recoge_tipo_documento IS NULL OR recoge_tipo_documento IN ('dni','nie','extranjero'));
ALTER TABLE entrega ADD COLUMN recoge_relacion TEXT
  CHECK (recoge_relacion IS NULL OR recoge_relacion IN ('paciente','familiar','cuidador','residencia','otra'));
ALTER TABLE entrega ADD COLUMN recoge_no_autorizado INTEGER NOT NULL DEFAULT 0
  CHECK (recoge_no_autorizado IN (0,1));

ALTER TABLE albaran_entrega ADD COLUMN periodo_desde TEXT;
ALTER TABLE albaran_entrega ADD COLUMN periodo_dias INTEGER;
ALTER TABLE albaran_entrega ADD COLUMN recibido_documento TEXT;
ALTER TABLE albaran_entrega ADD COLUMN recibido_tipo_documento TEXT
  CHECK (recibido_tipo_documento IS NULL OR recibido_tipo_documento IN ('dni','nie','extranjero'));
ALTER TABLE albaran_entrega ADD COLUMN recibido_relacion TEXT
  CHECK (recibido_relacion IS NULL OR recibido_relacion IN ('paciente','familiar','cuidador','residencia','otra'));
ALTER TABLE albaran_entrega ADD COLUMN recibido_no_autorizado INTEGER NOT NULL DEFAULT 0
  CHECK (recibido_no_autorizado IN (0,1));

CREATE INDEX IF NOT EXISTS preparacion_paciente_inicio ON preparacion(paciente_id, fecha_inicio);
";

fn aplicar(bd: &Bd) -> ResultadoSpd<()> {
    bd.exec(SQL_V5)
}

/// La migración 5 (ver el comentario del módulo).
pub const MIGRACION_V5: Migracion = Migracion {
    version: 5,
    aplicar,
};

#[cfg(test)]
mod pruebas {
    use crate::bd::{Bd, MIGRACIONES};
    use crate::llave::nueva_clave_datos;

    /// Una base de la versión 3 (el esquema de `db/schema.sql`, sin migraciones) con datos de todas las tablas que
    /// toca la migración.
    fn base_v3(ruta: &std::path::Path, clave: &[u8; 32]) {
        let bd = Bd::crear_con(ruta, clave, &[]).unwrap();
        assert_eq!(bd.version().unwrap(), 3);
        bd.exec(
            "INSERT INTO usuario(id,nombre,iniciales,rol,hash_clave) VALUES (1,'Farma Inventada','FI','farmaceutico','x');
             INSERT INTO centro(id,nombre,tipo,nombre_norm) VALUES (1,'Residencia Inventada','residencia_mayores','residencia inventada');
             INSERT INTO paciente(id,id_publico,nombre,apellido1,dni_nie,centro_id,habitacion) VALUES (1,'p-1','Ana','Inventada','12345678Z',1,'Planta 2 · 14');
             INSERT INTO contacto(id,paciente_id,tipo,nombre,autorizado_recoger) VALUES (1,1,'familiar','Luis Inventado',1);
             INSERT INTO preparacion(id,id_publico,paciente_id,fecha_inicio,fecha_fin,caducidad_spd,estado) VALUES (1,'b-1',1,'2026-11-02','2026-11-08','2026-11-15','entregado');
             INSERT INTO entrega(id,preparacion_id,entregado_a,contacto_id,entregado_por,entregado_en,firma,observaciones) VALUES (1,1,'Luis Inventado',1,1,'2026-11-02T10:00:00Z',X'89504E47','con prospectos');
             INSERT INTO albaran_entrega(id,id_publico,centro_id,fecha,entregado_por,recibido_por) VALUES (1,'a-1',1,'2026-11-02',1,'Recepción');
             INSERT INTO albaran_linea(albaran_id,entrega_id) VALUES (1,1);",
        )
        .unwrap();
        bd.cerrar().unwrap();
    }

    #[test]
    fn la_lista_de_migraciones_lleva_la_5_despues_de_la_4() {
        let v: Vec<i64> = MIGRACIONES.iter().map(|m| m.version).collect();
        // Las siguientes (6…) van detrás.
        assert_eq!(v[..2], [4, 5]);
    }

    #[test]
    fn una_base_v3_con_datos_pasa_a_la_5_sin_perder_nada() {
        let d = tempfile::tempdir().unwrap();
        let ruta = d.path().join("spd.db");
        let clave = nueva_clave_datos();
        base_v3(&ruta, &clave);
        comprobar_migrada(&ruta, &clave);
    }

    #[test]
    fn una_base_v4_con_datos_pasa_a_la_5_sin_perder_nada() {
        let d = tempfile::tempdir().unwrap();
        let ruta = d.path().join("spd.db");
        let clave = nueva_clave_datos();
        base_v3(&ruta, &clave);
        // La versión anterior del programa (sólo la migración 4) la deja en la 4.
        let bd = Bd::abrir_con(&ruta, &clave, &[crate::migracion_v4::MIGRACION_V4]).unwrap();
        assert_eq!(bd.version().unwrap(), 4);
        // Un dato propio de la 4 (ATC de un medicamento) también tiene que seguir.
        bd.exec("INSERT INTO medicamento(cn,nombre,atc,atc_estado) VALUES ('600001','Medicamento Inventado','J01CA04','sin_datos');")
            .unwrap();
        bd.cerrar().unwrap();
        comprobar_migrada(&ruta, &clave);
        let bd = Bd::abrir_con(&ruta, &clave, MIGRACIONES).unwrap();
        let atc: String = bd
            .query_row("SELECT atc FROM medicamento WHERE cn = '600001'", [], |r| {
                r.get(0)
            })
            .unwrap();
        assert_eq!(atc, "J01CA04");
    }

    /// Abre con las migraciones del programa y comprueba que todo sigue y que lo nuevo está.
    fn comprobar_migrada(ruta: &std::path::Path, clave: &[u8; 32]) {
        let (ruta, clave) = (ruta, *clave);
        let bd = Bd::abrir_con(ruta, &clave, MIGRACIONES).unwrap();
        assert_eq!(bd.version().unwrap(), crate::bd::version_esquema());
        // Lo anterior sigue igual.
        let (a, c, f, o): (String, i64, Vec<u8>, String) = bd
            .query_row(
                "SELECT entregado_a, contacto_id, firma, observaciones FROM entrega WHERE id = 1",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
            )
            .unwrap();
        assert_eq!(
            (a.as_str(), c, f.as_slice(), o.as_str()),
            (
                "Luis Inventado",
                1,
                &[0x89, 0x50, 0x4E, 0x47][..],
                "con prospectos"
            )
        );
        let (hab, dni): (String, String) = bd
            .query_row(
                "SELECT habitacion, dni_nie FROM paciente WHERE id = 1",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert_eq!((hab.as_str(), dni.as_str()), ("Planta 2 · 14", "12345678Z"));
        let n: i64 = bd
            .query_row(
                "SELECT (SELECT count(*) FROM preparacion) + (SELECT count(*) FROM albaran_linea) + (SELECT count(*) FROM contacto)",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(n, 3);
        // Lo nuevo, vacío (o con su valor por defecto) en las filas que ya estaban.
        let (doc, tipo, rel, noaut): (Option<String>, Option<String>, Option<String>, i64) = bd
            .query_row(
                "SELECT recoge_documento, recoge_tipo_documento, recoge_relacion, recoge_no_autorizado FROM entrega WHERE id = 1",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
            )
            .unwrap();
        assert_eq!((doc, tipo, rel, noaut), (None, None, None, 0));
        let planta: Option<String> = bd
            .query_row("SELECT planta FROM paciente WHERE id = 1", [], |r| r.get(0))
            .unwrap();
        assert_eq!(planta, None);
        let (desde, recibido): (Option<String>, String) = bd
            .query_row(
                "SELECT periodo_desde, recibido_por FROM albaran_entrega WHERE id = 1",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert_eq!((desde, recibido.as_str()), (None, "Recepción"));
        // Las columnas nuevas aceptan lo que deben y rechazan lo que no.
        bd.exec("UPDATE entrega SET recoge_documento='12345678Z', recoge_tipo_documento='dni', recoge_relacion='familiar', recoge_no_autorizado=1 WHERE id = 1").unwrap();
        assert!(bd
            .exec("UPDATE entrega SET recoge_tipo_documento='pasaporte' WHERE id = 1")
            .is_err());
        assert!(bd
            .exec("UPDATE entrega SET recoge_relacion='vecino' WHERE id = 1")
            .is_err());
        assert!(bd
            .exec("UPDATE albaran_entrega SET recibido_no_autorizado=2 WHERE id = 1")
            .is_err());
        let indice: i64 = bd
            .query_row(
                "SELECT count(*) FROM sqlite_master WHERE type='index' AND name='preparacion_paciente_inicio'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(indice, 1);
        bd.cerrar().unwrap();

        // Volver a abrir no vuelve a migrar (las columnas ya existen: un segundo ALTER fallaría).
        let bd = Bd::abrir_con(ruta, &clave, MIGRACIONES).unwrap();
        assert_eq!(bd.version().unwrap(), crate::bd::version_esquema());
    }

    #[test]
    fn una_base_nueva_tiene_las_columnas_de_la_5() {
        let bd = Bd::en_memoria().unwrap();
        for (tabla, col) in [
            ("paciente", "planta"),
            ("entrega", "recoge_documento"),
            ("entrega", "recoge_tipo_documento"),
            ("entrega", "recoge_relacion"),
            ("entrega", "recoge_no_autorizado"),
            ("albaran_entrega", "periodo_desde"),
            ("albaran_entrega", "recibido_documento"),
            ("albaran_entrega", "recibido_relacion"),
            ("albaran_entrega", "recibido_no_autorizado"),
        ] {
            let n: i64 = bd
                .query_row(
                    &format!("SELECT count(*) FROM pragma_table_info('{tabla}') WHERE name = ?"),
                    [col],
                    |r| r.get(0),
                )
                .unwrap();
            assert_eq!(n, 1, "{tabla}.{col}");
        }
    }
}
