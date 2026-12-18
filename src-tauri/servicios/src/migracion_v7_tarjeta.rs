//! Migración 7: material de la tarjeta de blíster usada en cada preparación (trazabilidad).
//!
//! SÓLO AÑADE tres columnas que admiten nulo: nada se borra ni se reescribe. Las preparaciones anteriores quedan sin
//! tipo ni lote de tarjeta (no se sabe qué tarjeta se usó y NO se rellena a ojo): su etiqueta de tarjeta lo dirá como
//! dato que falta.
//!
//! - `preparacion.blister_tipo`: nombre del tipo de tarjeta en uso al crear la preparación.
//! - `preparacion.blister_lote`: lote del material de la tarjeta en uso al crear la preparación.
//! - `preparacion.disposicion`: JSON de la disposición del blíster (primer día, giro, sentido de las tomas) con la
//!   que se creó. El mapa de una preparación ya empezada se reconstruye con ESTA, no con la de Ajustes, que puede
//!   haber cambiado después: el cartón ya está lleno así. Sin ella (preparaciones anteriores), con la que se usaba
//!   entonces.
//!
//! El tipo de tarjeta (medidas, rótulos, días impresos, lote en uso) vive en Ajustes (clave `tipo_blister`) y cada
//! cambio queda en la auditoría con el antes y el después; aquí se guarda la copia de lo que se usó.

use crate::bd::{Bd, Migracion};
use crate::error::ResultadoSpd;

pub const SQL_V7: &str = "
ALTER TABLE preparacion ADD COLUMN blister_tipo TEXT;
ALTER TABLE preparacion ADD COLUMN blister_lote TEXT;
ALTER TABLE preparacion ADD COLUMN disposicion TEXT;
";

fn aplicar(bd: &Bd) -> ResultadoSpd<()> {
    bd.exec(SQL_V7)
}

/// La migración 7 (ver el comentario del módulo).
pub const MIGRACION_V7: Migracion = Migracion {
    version: 7,
    aplicar,
};

#[cfg(test)]
mod pruebas {
    use crate::bd::{Bd, MIGRACIONES};
    use crate::llave::nueva_clave_datos;
    use crate::migracion_v4::MIGRACION_V4;
    use crate::migracion_v5_residencia::MIGRACION_V5;
    use crate::migracion_v6_flujo::MIGRACION_V6;

    #[test]
    fn la_lista_de_migraciones_lleva_la_7_despues_de_la_6() {
        let v: Vec<i64> = MIGRACIONES.iter().map(|m| m.version).collect();
        // Las que vengan detrás (8…) no cambian que la 7 vaya justo después de la 6.
        assert_eq!(v[..4], [4, 5, 6, 7]);
    }

    /// Una base de la versión 6 (la del programa anterior) con datos: pasa a la 7 sin perder nada.
    #[test]
    fn una_base_v6_con_datos_pasa_a_la_7_sin_perder_nada() {
        let d = tempfile::tempdir().unwrap();
        let ruta = d.path().join("spd.db");
        let clave = nueva_clave_datos();
        let bd = Bd::crear_con(&ruta, &clave, &[MIGRACION_V4, MIGRACION_V5, MIGRACION_V6]).unwrap();
        assert_eq!(bd.version().unwrap(), 6);
        bd.exec(
            "INSERT INTO usuario(id,nombre,iniciales,rol,hash_clave) VALUES (1,'Farmacéutica Inventada','FI','farmaceutico','x');
             INSERT INTO paciente(id,id_publico,nombre,apellido1,planta) VALUES (1,'p-1','Uno','Ficticio','2');
             INSERT INTO preparacion(id,id_publico,paciente_id,fecha_inicio,fecha_fin,caducidad_spd,estado,validado_por) VALUES (1,'b-1',1,'2026-12-16','2026-12-22','2026-12-29','validado',1);
             INSERT INTO ajuste(clave,valor) VALUES ('inicio_dia','convencional');",
        )
        .unwrap();
        bd.cerrar().unwrap();

        let bd = Bd::abrir_con(&ruta, &clave, &MIGRACIONES[..4]).unwrap();
        assert_eq!(bd.version().unwrap(), 7);
        let (estado, val, planta): (String, i64, String) = bd
            .query_row(
                "SELECT p.estado, p.validado_por, pa.planta FROM preparacion p JOIN paciente pa ON pa.id = p.paciente_id WHERE p.id = 1",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .unwrap();
        assert_eq!(
            (estado.as_str(), val, planta.as_str()),
            ("validado", 1, "2")
        );
        // Lo nuevo, vacío en lo que ya estaba: no se inventa qué tarjeta se usó.
        let (tipo, lote, disp): (Option<String>, Option<String>, Option<String>) = bd
            .query_row(
                "SELECT blister_tipo, blister_lote, disposicion FROM preparacion WHERE id = 1",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .unwrap();
        assert_eq!((tipo, lote, disp), (None, None, None));
        let aj: String = bd
            .query_row(
                "SELECT valor FROM ajuste WHERE clave = 'inicio_dia'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(aj, "convencional");
        bd.exec(
            "UPDATE preparacion SET blister_tipo = 'Standard', blister_lote = 'TB-1' WHERE id = 1",
        )
        .unwrap();
        bd.cerrar().unwrap();
        // Volver a abrir no vuelve a migrar (un segundo ALTER fallaría).
        let bd = Bd::abrir_con(&ruta, &clave, &MIGRACIONES[..4]).unwrap();
        assert_eq!(bd.version().unwrap(), 7);
    }

    #[test]
    fn una_base_nueva_tiene_las_columnas_de_la_7() {
        let bd = Bd::en_memoria().unwrap();
        for col in ["blister_tipo", "blister_lote", "disposicion"] {
            let n: i64 = bd
                .query_row(
                    "SELECT count(*) FROM pragma_table_info('preparacion') WHERE name = ?",
                    [col],
                    |r| r.get(0),
                )
                .unwrap();
            assert_eq!(n, 1, "{col}");
        }
    }
}
