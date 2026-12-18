//! Migración 6: cambios de un blíster al llenarlo (medicamento omitido o sustituido), cómo se comprobó cada caja
//! (lector o datos reutilizados) y blíster que corrige a otro.
//!
//! SÓLO AÑADE (tablas nuevas, una columna que admite nulo, índices y disparadores): nada se borra ni se reescribe.
//!
//! - `preparacion_omision`: medicamento que NO va en ese blíster, con su motivo y quién lo registró. Quién lo
//!   aceptó al validar se anota en la misma fila (sólo se rellena; un disparador impide cambiar lo demás o borrarla).
//! - `preparacion_sustitucion`: medicamento sustituido por un equivalente, con el CN original y el sustituto, el
//!   motivo, quién lo autorizó (farmacéutico o titular) y si se confirmó la descripción física. No se modifica ni se
//!   borra.
//! - `preparacion_verificacion`: cada caja del blíster comprobada con el lector o con los datos reutilizados de la
//!   última caja (confirmados a mano). No se modifica ni se borra.
//! - `preparacion.corrige_preparacion_id`: el blíster nuevo que corrige uno anulado (la versión anterior queda en el
//!   historial, enlazada).

use crate::bd::{Bd, Migracion};
use crate::error::ResultadoSpd;

pub const SQL_V6: &str = "
CREATE TABLE preparacion_omision (
  id              INTEGER PRIMARY KEY,
  preparacion_id  INTEGER NOT NULL REFERENCES preparacion(id),
  tratamiento_id  INTEGER NOT NULL REFERENCES tratamiento(id),
  motivo          TEXT NOT NULL CHECK (length(trim(motivo)) >= 5),
  registrado_por  INTEGER NOT NULL REFERENCES usuario(id),
  registrado_en   TEXT NOT NULL,
  aceptada_por    INTEGER REFERENCES usuario(id),
  aceptada_en     TEXT,
  UNIQUE (preparacion_id, tratamiento_id)
);
CREATE TRIGGER preparacion_omision_sin_delete BEFORE DELETE ON preparacion_omision
  BEGIN SELECT RAISE(ABORT, 'Una omisión registrada no se borra'); END;
CREATE TRIGGER preparacion_omision_solo_aceptar BEFORE UPDATE ON preparacion_omision
  WHEN NEW.preparacion_id IS NOT OLD.preparacion_id OR NEW.tratamiento_id IS NOT OLD.tratamiento_id
    OR NEW.motivo IS NOT OLD.motivo OR NEW.registrado_por IS NOT OLD.registrado_por
    OR NEW.registrado_en IS NOT OLD.registrado_en OR OLD.aceptada_por IS NOT NULL
  BEGIN SELECT RAISE(ABORT, 'Una omisión registrada no se modifica (sólo se anota quién la acepta)'); END;

CREATE TABLE preparacion_sustitucion (
  id                     INTEGER PRIMARY KEY,
  preparacion_id         INTEGER NOT NULL REFERENCES preparacion(id),
  tratamiento_id         INTEGER NOT NULL REFERENCES tratamiento(id),
  cn_original            TEXT NOT NULL,
  cn_sustituto           TEXT NOT NULL REFERENCES medicamento(cn),
  motivo                 TEXT NOT NULL CHECK (length(trim(motivo)) >= 5),
  apariencia_cambia      INTEGER NOT NULL CHECK (apariencia_cambia IN (0,1)),
  descripcion_confirmada INTEGER NOT NULL DEFAULT 0 CHECK (descripcion_confirmada IN (0,1)),
  autorizado_por         INTEGER NOT NULL REFERENCES usuario(id),
  rol_autoriza           TEXT NOT NULL CHECK (rol_autoriza IN ('titular','farmaceutico')),
  registrado_en          TEXT NOT NULL,
  CHECK (cn_original <> cn_sustituto),
  CHECK (apariencia_cambia = 0 OR descripcion_confirmada = 1),
  UNIQUE (preparacion_id, tratamiento_id)
);
CREATE TRIGGER preparacion_sustitucion_sin_delete BEFORE DELETE ON preparacion_sustitucion
  BEGIN SELECT RAISE(ABORT, 'Una sustitución registrada no se borra'); END;
CREATE TRIGGER preparacion_sustitucion_sin_update BEFORE UPDATE ON preparacion_sustitucion
  BEGIN SELECT RAISE(ABORT, 'Una sustitución registrada no se modifica'); END;

CREATE TABLE preparacion_verificacion (
  id              INTEGER PRIMARY KEY,
  preparacion_id  INTEGER NOT NULL REFERENCES preparacion(id),
  envase_id       INTEGER NOT NULL REFERENCES envase(id),
  origen          TEXT NOT NULL CHECK (origen IN ('lector','datos_reutilizados')),
  registrado_por  INTEGER NOT NULL REFERENCES usuario(id),
  registrado_en   TEXT NOT NULL,
  UNIQUE (preparacion_id, envase_id, origen)
);
CREATE TRIGGER preparacion_verificacion_sin_delete BEFORE DELETE ON preparacion_verificacion
  BEGIN SELECT RAISE(ABORT, 'Una comprobación de caja no se borra'); END;
CREATE TRIGGER preparacion_verificacion_sin_update BEFORE UPDATE ON preparacion_verificacion
  BEGIN SELECT RAISE(ABORT, 'Una comprobación de caja no se modifica'); END;

ALTER TABLE preparacion ADD COLUMN corrige_preparacion_id INTEGER REFERENCES preparacion(id);

CREATE INDEX IF NOT EXISTS preparacion_estado_inicio ON preparacion(estado, fecha_inicio);
CREATE INDEX IF NOT EXISTS preparacion_corrige ON preparacion(corrige_preparacion_id);
CREATE INDEX IF NOT EXISTS envase_lote_solo ON envase(lote);
";

fn aplicar(bd: &Bd) -> ResultadoSpd<()> {
    bd.exec(SQL_V6)
}

/// La migración 6 (ver el comentario del módulo).
pub const MIGRACION_V6: Migracion = Migracion {
    version: 6,
    aplicar,
};

#[cfg(test)]
mod pruebas {
    use crate::bd::{Bd, MIGRACIONES};
    use crate::llave::nueva_clave_datos;

    /// Una base de la versión 5 (como la deja la v2.2.0) con datos.
    fn base_v5(ruta: &std::path::Path, clave: &[u8; 32]) {
        let bd = Bd::crear_con(
            ruta,
            clave,
            &[
                crate::migracion_v4::MIGRACION_V4,
                crate::migracion_v5_residencia::MIGRACION_V5,
            ],
        )
        .unwrap();
        assert_eq!(bd.version().unwrap(), 5);
        bd.exec(
            "INSERT INTO usuario(id,nombre,iniciales,rol,hash_clave) VALUES (1,'Farma Inventada','FI','farmaceutico','x');
             INSERT INTO paciente(id,id_publico,nombre,apellido1,planta) VALUES (1,'p-1','Ana','Inventada','2');
             INSERT INTO medicamento(cn,nombre) VALUES ('700001','Medicamento Inventado'),('700002','Otro Inventado');
             INSERT INTO momento_toma(id,nombre,orden) VALUES (1,'Desayuno',1);
             INSERT INTO tratamiento(id,paciente_id,principio_activo) VALUES (1,1,'inventadol');
             INSERT INTO pauta_version(id,tratamiento_id,version,vigente_desde,patron,origen,creado_por) VALUES (1,1,1,'2026-11-01','diario','receta',1);
             INSERT INTO envase(id,paciente_id,tratamiento_id,cn,lote,caducidad,origen_lectura,unidades_inicio,unidades_restantes,recibido_por) VALUES (1,1,1,'700001','L1','2027-01-31','manual',28,21,1);
             INSERT INTO preparacion(id,id_publico,paciente_id,fecha_inicio,fecha_fin,caducidad_spd,estado) VALUES (1,'b-1',1,'2026-11-02','2026-11-08','2026-11-15','validado');
             INSERT INTO preparacion_linea(preparacion_id,tratamiento_id,pauta_version_id,envase_id,fecha,momento_id,unidades) VALUES (1,1,1,1,'2026-11-02',1,1);",
        )
        .unwrap();
        bd.cerrar().unwrap();
    }

    #[test]
    fn la_lista_de_migraciones_lleva_la_6_despues_de_la_5() {
        let v: Vec<i64> = MIGRACIONES.iter().map(|m| m.version).collect();
        // Las que vengan detrás (7…) no cambian que la 6 vaya justo después de la 5.
        assert_eq!(v[..3], [4, 5, 6]);
    }

    #[test]
    fn una_base_v5_con_datos_pasa_a_la_6_sin_perder_nada() {
        let d = tempfile::tempdir().unwrap();
        let ruta = d.path().join("spd.db");
        let clave = nueva_clave_datos();
        base_v5(&ruta, &clave);
        let bd = Bd::abrir_con(&ruta, &clave, &MIGRACIONES[..3]).unwrap();
        assert_eq!(bd.version().unwrap(), 6);
        let (estado, corrige): (String, Option<i64>) = bd
            .query_row(
                "SELECT estado, corrige_preparacion_id FROM preparacion WHERE id = 1",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert_eq!((estado.as_str(), corrige), ("validado", None));
        let (lineas, planta): (i64, String) = bd
            .query_row(
                "SELECT (SELECT count(*) FROM preparacion_linea), (SELECT planta FROM paciente WHERE id = 1)",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert_eq!((lineas, planta.as_str()), (1, "2"));

        // Omisión: motivo obligatorio; sólo se anota quién la acepta; no se borra.
        assert!(bd
            .exec("INSERT INTO preparacion_omision(preparacion_id,tratamiento_id,motivo,registrado_por,registrado_en) VALUES (1,1,'no',1,'2026-11-01')")
            .is_err());
        bd.exec("INSERT INTO preparacion_omision(preparacion_id,tratamiento_id,motivo,registrado_por,registrado_en) VALUES (1,1,'sin existencias',1,'2026-11-01')").unwrap();
        assert!(bd
            .exec("UPDATE preparacion_omision SET motivo = 'otro motivo' WHERE id = 1")
            .is_err());
        bd.exec("UPDATE preparacion_omision SET aceptada_por = 1, aceptada_en = '2026-11-01' WHERE id = 1").unwrap();
        assert!(bd
            .exec("UPDATE preparacion_omision SET aceptada_por = NULL WHERE id = 1")
            .is_err());
        assert!(bd.exec("DELETE FROM preparacion_omision").is_err());

        // Sustitución: equivalente distinto, rol que puede, apariencia confirmada; ni se cambia ni se borra.
        let sust = |cn: &str, rol: &str, ap: i64, conf: i64| {
            format!("INSERT INTO preparacion_sustitucion(preparacion_id,tratamiento_id,cn_original,cn_sustituto,motivo,apariencia_cambia,descripcion_confirmada,autorizado_por,rol_autoriza,registrado_en) VALUES (1,1,'700001','{cn}','sin existencias',{ap},{conf},1,'{rol}','2026-11-01')")
        };
        assert!(bd.exec(&sust("700001", "farmaceutico", 0, 0)).is_err());
        assert!(bd.exec(&sust("700002", "tecnico", 0, 0)).is_err());
        assert!(bd.exec(&sust("700002", "farmaceutico", 1, 0)).is_err());
        assert!(bd.exec(&sust("999999", "farmaceutico", 0, 0)).is_err()); // CN fuera del catálogo
        bd.exec(&sust("700002", "farmaceutico", 1, 1)).unwrap();
        assert!(bd
            .exec("UPDATE preparacion_sustitucion SET motivo = 'cambiado'")
            .is_err());
        assert!(bd.exec("DELETE FROM preparacion_sustitucion").is_err());

        // Comprobación de caja.
        assert!(bd
            .exec("INSERT INTO preparacion_verificacion(preparacion_id,envase_id,origen,registrado_por,registrado_en) VALUES (1,1,'a_ojo',1,'2026-11-01')")
            .is_err());
        bd.exec("INSERT INTO preparacion_verificacion(preparacion_id,envase_id,origen,registrado_por,registrado_en) VALUES (1,1,'datos_reutilizados',1,'2026-11-01')").unwrap();
        assert!(bd.exec("DELETE FROM preparacion_verificacion").is_err());

        // Corrección enlazada.
        bd.exec("INSERT INTO preparacion(id,id_publico,paciente_id,fecha_inicio,fecha_fin,caducidad_spd,estado,corrige_preparacion_id) VALUES (2,'b-2',1,'2026-11-02','2026-11-08','2026-11-15','borrador',1)").unwrap();
        assert!(bd
            .exec("INSERT INTO preparacion(id,id_publico,paciente_id,fecha_inicio,fecha_fin,caducidad_spd,estado,corrige_preparacion_id) VALUES (3,'b-3',1,'2026-11-02','2026-11-08','2026-11-15','borrador',99)")
            .is_err());
        bd.cerrar().unwrap();

        // Volver a abrir no vuelve a migrar.
        let bd = Bd::abrir_con(&ruta, &clave, &MIGRACIONES[..3]).unwrap();
        assert_eq!(bd.version().unwrap(), 6);
    }

    #[test]
    fn una_base_nueva_tiene_lo_de_la_6() {
        let bd = Bd::en_memoria().unwrap();
        for t in [
            "preparacion_omision",
            "preparacion_sustitucion",
            "preparacion_verificacion",
        ] {
            let n: i64 = bd
                .query_row(
                    "SELECT count(*) FROM sqlite_master WHERE type='table' AND name = ?",
                    [t],
                    |r| r.get(0),
                )
                .unwrap();
            assert_eq!(n, 1, "{t}");
        }
        let n: i64 = bd
            .query_row(
                "SELECT count(*) FROM pragma_table_info('preparacion') WHERE name = 'corrige_preparacion_id'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(n, 1);
    }
}
