//! Migración 9: el llenado a medias se guarda y la pauta con la que se preparó un blíster también.
//!
//! SÓLO AÑADE (dos tablas, dos índices y disparadores): nada se borra ni se reescribe.
//!
//! - `llenado_en_curso`: el avance de un blíster que se está llenando (alvéolos marcados, cajas comprobadas, pila para
//!   deshacer, modo), para no perderlo al bloquearse la pantalla o cerrarse el programa: con un blíster físico medio
//!   lleno y la pantalla a cero se duplicarían dosis. Una sola fila ABIERTA por paciente y periodo. Va dentro de la base
//!   cifrada, nunca en el almacén del navegador. Al terminar (preparado, anulado o descartado) la fila se CIERRA con
//!   quién, cuándo y por qué; no se borra ni se vuelve a tocar.
//!   `huella` identifica el reparto con el que se marcó y `reparto` lo describe: si la pauta o las cajas cambian, no se
//!   recupera a ciegas y se puede decir qué cambió.
//! - `preparacion_pauta`: cómo se llamaba cada medicamento del blíster al prepararlo y, de lo que se toma «aparte», qué
//!   mandaba su pauta (lo que va dentro ya está en `preparacion_linea`). Es lo que se compara al validar y al entregar.
//!   Los blísteres anteriores no lo tienen: de ellos se compara lo que sí se guardaba. Se rehace mientras es borrador;
//!   después no se toca.

use crate::bd::{Bd, Migracion};
use crate::error::ResultadoSpd;

pub const SQL_V9: &str = "
CREATE TABLE llenado_en_curso (
  id              INTEGER PRIMARY KEY,
  paciente_id     INTEGER NOT NULL REFERENCES paciente(id),
  fecha_inicio    TEXT NOT NULL,
  dias            INTEGER NOT NULL CHECK (dias >= 1),
  preparacion_id  INTEGER REFERENCES preparacion(id),
  huella          TEXT NOT NULL,
  reparto         TEXT NOT NULL,
  parametros      TEXT NOT NULL,
  avance          TEXT NOT NULL,
  hechos          INTEGER NOT NULL CHECK (hechos >= 0),
  total           INTEGER NOT NULL CHECK (total >= hechos),
  con_marcas      INTEGER NOT NULL CHECK (con_marcas IN (0,1)),
  empezado_por    INTEGER NOT NULL REFERENCES usuario(id),
  empezado_en     TEXT NOT NULL,
  guardado_por    INTEGER NOT NULL REFERENCES usuario(id),
  guardado_en     TEXT NOT NULL,
  cierre          TEXT CHECK (cierre IN ('preparado','anulado','descartado')),
  cerrado_por     INTEGER REFERENCES usuario(id),
  cerrado_en      TEXT,
  motivo_cierre   TEXT,
  CHECK ((cierre IS NULL) = (cerrado_en IS NULL)),
  CHECK ((cierre IS NULL) = (cerrado_por IS NULL)),
  CHECK (cierre IS NOT 'descartado' OR length(trim(COALESCE(motivo_cierre,''))) >= 5)
);
CREATE UNIQUE INDEX llenado_abierto ON llenado_en_curso(paciente_id, fecha_inicio, dias) WHERE cierre IS NULL;
CREATE INDEX llenado_preparacion ON llenado_en_curso(preparacion_id);
CREATE TRIGGER llenado_sin_delete BEFORE DELETE ON llenado_en_curso
  BEGIN SELECT RAISE(ABORT, 'Un llenado registrado no se borra: se cierra'); END;
CREATE TRIGGER llenado_cerrado_fijo BEFORE UPDATE ON llenado_en_curso WHEN OLD.cierre IS NOT NULL
  BEGIN SELECT RAISE(ABORT, 'Un llenado cerrado no se modifica'); END;

CREATE TABLE preparacion_pauta (
  id              INTEGER PRIMARY KEY,
  preparacion_id  INTEGER NOT NULL REFERENCES preparacion(id),
  tratamiento_id  INTEGER NOT NULL REFERENCES tratamiento(id),
  destino         TEXT NOT NULL CHECK (destino IN ('blister','aparte')),
  nombre          TEXT NOT NULL,
  tomas           TEXT,
  UNIQUE (preparacion_id, tratamiento_id, destino)
);
CREATE TRIGGER preparacion_pauta_sin_delete BEFORE DELETE ON preparacion_pauta
  WHEN (SELECT estado FROM preparacion WHERE id = OLD.preparacion_id) <> 'borrador'
  BEGIN SELECT RAISE(ABORT, 'La pauta con la que se preparó un blíster no se borra'); END;
CREATE TRIGGER preparacion_pauta_sin_update BEFORE UPDATE ON preparacion_pauta
  BEGIN SELECT RAISE(ABORT, 'La pauta con la que se preparó un blíster no se modifica'); END;
";

fn aplicar(bd: &Bd) -> ResultadoSpd<()> {
    bd.exec(SQL_V9)
}

/// La migración 9 (ver el comentario del módulo).
pub const MIGRACION_V9: Migracion = Migracion {
    version: 9,
    aplicar,
};

#[cfg(test)]
mod pruebas {
    use crate::bd::{Bd, MIGRACIONES};
    use crate::llave::nueva_clave_datos;

    #[test]
    fn la_lista_de_migraciones_lleva_la_9_despues_de_la_8() {
        let v: Vec<i64> = MIGRACIONES.iter().map(|m| m.version).collect();
        assert_eq!(v[..6], [4, 5, 6, 7, 8, 9]);
    }

    /// Una base de la versión 8 (la de la 2.4) con datos: pasa a la 9 sin perder nada y las tablas nuevas cumplen sus
    /// reglas.
    #[test]
    fn una_base_v8_con_datos_pasa_a_la_9_sin_perder_nada() {
        let d = tempfile::tempdir().unwrap();
        let ruta = d.path().join("spd.db");
        let clave = nueva_clave_datos();
        let bd = Bd::crear_con(&ruta, &clave, &MIGRACIONES[..5]).unwrap();
        assert_eq!(bd.version().unwrap(), 8);
        bd.exec(
            "INSERT INTO usuario(id,nombre,iniciales,rol,hash_clave) VALUES (1,'Farmacéutica Inventada','FI','farmaceutico','x');
             INSERT INTO paciente(id,id_publico,nombre,apellido1) VALUES (1,'p-1','Uno','Ficticio');
             INSERT INTO tratamiento(id,paciente_id,principio_activo,emblistable) VALUES (1,1,'Inventadol',1);
             INSERT INTO preparacion(id,id_publico,paciente_id,fecha_inicio,fecha_fin,caducidad_spd,estado,validado_por)
               VALUES (1,'b-1',1,'2026-12-16','2026-12-22','2026-12-29','validado',1);
             INSERT INTO preparacion_aparte(preparacion_id,tratamiento_id,texto) VALUES (1,1,'Inventadol aparte');",
        )
        .unwrap();
        bd.cerrar().unwrap();

        let bd = Bd::abrir_con(&ruta, &clave, &MIGRACIONES[..6]).unwrap();
        assert_eq!(bd.version().unwrap(), 9);
        let (estado, aparte): (String, String) = bd
            .query_row(
                "SELECT estado, (SELECT texto FROM preparacion_aparte WHERE preparacion_id = 1) FROM preparacion WHERE id = 1",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert_eq!(
            (estado.as_str(), aparte.as_str()),
            ("validado", "Inventadol aparte")
        );

        // Un solo llenado abierto por paciente y periodo.
        let abrir = "INSERT INTO llenado_en_curso(paciente_id,fecha_inicio,dias,huella,reparto,parametros,avance,hechos,total,con_marcas,empezado_por,empezado_en,guardado_por,guardado_en)
             VALUES (1,'2027-01-04',7,'h','{}','{}','{}',3,14,1,1,'2026-12-30T10:00:00Z',1,'2026-12-30T10:01:00Z')";
        bd.exec(abrir).unwrap();
        assert!(bd.exec(abrir).is_err());
        // Descartar exige motivo y quién; cerrado, ni se toca ni se borra, y se puede empezar otro.
        assert!(bd
            .exec("UPDATE llenado_en_curso SET cierre='descartado', cerrado_por=1, cerrado_en='x'")
            .is_err());
        assert!(bd
            .exec("UPDATE llenado_en_curso SET cierre='preparado', cerrado_en='x'")
            .is_err());
        assert!(bd.exec("DELETE FROM llenado_en_curso").is_err());
        bd.exec("UPDATE llenado_en_curso SET cierre='descartado', cerrado_por=1, cerrado_en='x', motivo_cierre='blíster vaciado'")
            .unwrap();
        assert!(bd.exec("UPDATE llenado_en_curso SET hechos=0").is_err());
        assert!(bd.exec("DELETE FROM llenado_en_curso").is_err());
        bd.exec(abrir).unwrap();

        // La pauta con la que se preparó sólo se rehace mientras es borrador.
        bd.exec("INSERT INTO preparacion_pauta(preparacion_id,tratamiento_id,destino,nombre) VALUES (1,1,'aparte','Inventadol')")
            .unwrap();
        assert!(bd.exec("DELETE FROM preparacion_pauta").is_err());
        assert!(bd
            .exec("UPDATE preparacion_pauta SET nombre='Otro'")
            .is_err());
        bd.exec("INSERT INTO preparacion(id,id_publico,paciente_id,fecha_inicio,fecha_fin,caducidad_spd,estado) VALUES (2,'b-2',1,'2027-01-04','2027-01-10','2027-01-13','borrador');
             INSERT INTO preparacion_pauta(preparacion_id,tratamiento_id,destino,nombre) VALUES (2,1,'blister','Inventadol');
             DELETE FROM preparacion_pauta WHERE preparacion_id = 2;")
            .unwrap();
        bd.cerrar().unwrap();

        // Volver a abrir no vuelve a migrar (un segundo CREATE TABLE fallaría).
        let bd = Bd::abrir_con(&ruta, &clave, &MIGRACIONES[..6]).unwrap();
        assert_eq!(bd.version().unwrap(), 9);
    }

    #[test]
    fn una_base_nueva_tiene_las_tablas_de_la_9() {
        let bd = Bd::en_memoria().unwrap();
        let n: i64 = bd
            .query_row(
                "SELECT count(*) FROM sqlite_master WHERE type='table' AND name IN ('llenado_en_curso','preparacion_pauta')",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(n, 2);
    }
}
