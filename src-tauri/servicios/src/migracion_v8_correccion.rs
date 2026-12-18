//! Migración 8: corrección de un blíster validado (versión 2.4).
//!
//! SÓLO AÑADE (una tabla, un índice y disparadores): nada se borra ni se reescribe.
//!
//! - `preparacion_correccion`: una fila por corrección. Qué blíster se corrigió (`original_id`), cuál lo corrige
//!   (`nueva_id`, el mismo enlace que `preparacion.corrige_preparacion_id`, de la migración 6), el motivo, en qué
//!   estado estaba el original (validado, entregado o ya anulado por una corrección anterior que se anuló), si se
//!   confirmó la retirada del blíster físico entregado, si se devolvieron las unidades a las cajas, quién (y con qué
//!   rol) y cuándo. No se modifica ni se borra.
//! - Un disparador impide cambiar `preparacion.corrige_preparacion_id` una vez puesto: el enlace de una corrección
//!   no se rehace.

use crate::bd::{Bd, Migracion};
use crate::error::ResultadoSpd;

pub const SQL_V8: &str = "
CREATE TABLE preparacion_correccion (
  id                   INTEGER PRIMARY KEY,
  original_id          INTEGER NOT NULL REFERENCES preparacion(id),
  nueva_id             INTEGER NOT NULL UNIQUE REFERENCES preparacion(id),
  motivo               TEXT NOT NULL CHECK (length(trim(motivo)) >= 5),
  estado_original      TEXT NOT NULL CHECK (estado_original IN ('validado','entregado','anulado')),
  retirada_confirmada  INTEGER NOT NULL DEFAULT 0 CHECK (retirada_confirmada IN (0,1)),
  unidades_devueltas   INTEGER NOT NULL DEFAULT 0 CHECK (unidades_devueltas IN (0,1)),
  registrado_por       INTEGER NOT NULL REFERENCES usuario(id),
  rol                  TEXT NOT NULL CHECK (rol IN ('titular','farmaceutico')),
  registrado_en        TEXT NOT NULL,
  CHECK (original_id <> nueva_id),
  CHECK (estado_original <> 'entregado' OR retirada_confirmada = 1),
  CHECK (estado_original = 'validado' OR unidades_devueltas = 0)
);
CREATE INDEX IF NOT EXISTS preparacion_correccion_original ON preparacion_correccion(original_id);
CREATE TRIGGER preparacion_correccion_sin_delete BEFORE DELETE ON preparacion_correccion
  BEGIN SELECT RAISE(ABORT, 'Una corrección registrada no se borra'); END;
CREATE TRIGGER preparacion_correccion_sin_update BEFORE UPDATE ON preparacion_correccion
  BEGIN SELECT RAISE(ABORT, 'Una corrección registrada no se modifica'); END;
CREATE TRIGGER preparacion_corrige_fijo BEFORE UPDATE OF corrige_preparacion_id ON preparacion
  WHEN OLD.corrige_preparacion_id IS NOT NULL AND NEW.corrige_preparacion_id IS NOT OLD.corrige_preparacion_id
  BEGIN SELECT RAISE(ABORT, 'El blíster al que corrige una corrección no se cambia'); END;
";

fn aplicar(bd: &Bd) -> ResultadoSpd<()> {
    bd.exec(SQL_V8)
}

/// La migración 8 (ver el comentario del módulo).
pub const MIGRACION_V8: Migracion = Migracion {
    version: 8,
    aplicar,
};

#[cfg(test)]
mod pruebas {
    use crate::bd::{Bd, MIGRACIONES};
    use crate::llave::nueva_clave_datos;

    #[test]
    fn la_lista_de_migraciones_lleva_la_8_despues_de_la_7() {
        let v: Vec<i64> = MIGRACIONES.iter().map(|m| m.version).collect();
        assert_eq!(v[..5], [4, 5, 6, 7, 8]);
    }

    /// Una base de la versión 7 (la de la 2.3) con datos: pasa a la 8 sin perder nada y la tabla nueva cumple sus
    /// reglas.
    #[test]
    fn una_base_v7_con_datos_pasa_a_la_8_sin_perder_nada() {
        let d = tempfile::tempdir().unwrap();
        let ruta = d.path().join("spd.db");
        let clave = nueva_clave_datos();
        let bd = Bd::crear_con(&ruta, &clave, &MIGRACIONES[..4]).unwrap();
        assert_eq!(bd.version().unwrap(), 7);
        bd.exec(
            "INSERT INTO usuario(id,nombre,iniciales,rol,hash_clave) VALUES (1,'Farmacéutica Inventada','FI','farmaceutico','x');
             INSERT INTO paciente(id,id_publico,nombre,apellido1) VALUES (1,'p-1','Uno','Ficticio');
             INSERT INTO preparacion(id,id_publico,paciente_id,fecha_inicio,fecha_fin,caducidad_spd,estado,validado_por,blister_tipo)
               VALUES (1,'b-1',1,'2026-12-16','2026-12-22','2026-12-29','entregado',1,'Standard');",
        )
        .unwrap();
        bd.cerrar().unwrap();

        let bd = Bd::abrir_con(&ruta, &clave, &MIGRACIONES[..5]).unwrap();
        assert_eq!(bd.version().unwrap(), 8);
        let (estado, tipo): (String, String) = bd
            .query_row(
                "SELECT estado, blister_tipo FROM preparacion WHERE id = 1",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert_eq!((estado.as_str(), tipo.as_str()), ("entregado", "Standard"));

        bd.exec("INSERT INTO preparacion(id,id_publico,paciente_id,fecha_inicio,fecha_fin,caducidad_spd,estado,corrige_preparacion_id) VALUES (2,'b-2',1,'2026-12-16','2026-12-22','2026-12-29','borrador',1)").unwrap();
        let fila = |motivo: &str, estado: &str, retirada: i64, devueltas: i64, rol: &str| {
            format!("INSERT INTO preparacion_correccion(original_id,nueva_id,motivo,estado_original,retirada_confirmada,unidades_devueltas,registrado_por,rol,registrado_en) VALUES (1,2,'{motivo}','{estado}',{retirada},{devueltas},1,'{rol}','2026-12-18T10:00:00Z')")
        };
        // Motivo corto, entregado sin retirada, entregado con unidades devueltas o un técnico: no entran.
        assert!(bd
            .exec(&fila("mal", "entregado", 1, 0, "farmaceutico"))
            .is_err());
        assert!(bd
            .exec(&fila("alvéolo mal", "entregado", 0, 0, "farmaceutico"))
            .is_err());
        assert!(bd
            .exec(&fila("alvéolo mal", "entregado", 1, 1, "farmaceutico"))
            .is_err());
        assert!(bd
            .exec(&fila("alvéolo mal", "entregado", 1, 0, "tecnico"))
            .is_err());
        assert!(bd
            .exec(&fila("alvéolo mal", "borrador", 0, 0, "farmaceutico"))
            .is_err());
        bd.exec(&fila("alvéolo mal", "entregado", 1, 0, "titular"))
            .unwrap();
        // Una sola corrección por blíster nuevo; ni se cambia ni se borra.
        assert!(bd
            .exec(&fila("otra vez", "entregado", 1, 0, "titular"))
            .is_err());
        assert!(bd
            .exec("UPDATE preparacion_correccion SET motivo = 'otro motivo'")
            .is_err());
        assert!(bd.exec("DELETE FROM preparacion_correccion").is_err());
        // El enlace de la corrección no se rehace (pero el resto de la fila sigue su ciclo).
        assert!(bd
            .exec("UPDATE preparacion SET corrige_preparacion_id = NULL WHERE id = 2")
            .is_err());
        bd.exec("UPDATE preparacion SET estado = 'preparado' WHERE id = 2")
            .unwrap();
        bd.cerrar().unwrap();

        // Volver a abrir no vuelve a migrar (un segundo CREATE TABLE fallaría).
        let bd = Bd::abrir_con(&ruta, &clave, &MIGRACIONES[..5]).unwrap();
        assert_eq!(bd.version().unwrap(), 8);
    }

    #[test]
    fn una_base_nueva_tiene_la_tabla_de_la_8() {
        let bd = Bd::en_memoria().unwrap();
        let n: i64 = bd
            .query_row(
                "SELECT count(*) FROM sqlite_master WHERE type='table' AND name = 'preparacion_correccion'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(n, 1);
    }
}
