//! Migración 4: código ATC de los medicamentos (con su fuente y su confirmación) y alergias por grupo ATC.
//!
//! Autocontenida: SÓLO añade columnas (no borra ni reescribe nada). Lo que ya había queda igual:
//!  - los medicamentos quedan sin ATC (`atc_estado = 'sin_datos'`): hasta que alguien lo consulte en CIMA y lo confirme
//!    un farmacéutico, o lo escriba a mano, NO se da por bueno ningún ATC;
//!  - las alergias quedan sin grupo (`atc_prefijo` NULL): siguen cruzándose sólo por nombre, como antes.
//!
//! No se rellena nada a partir de datos antiguos: el programa no guardaba el ATC de CIMA (la columna `cima_json` del
//! esquema nunca se escribía), así que no hay de dónde sacarlo sin inventar.

use crate::bd::{Bd, Migracion};
use crate::error::ResultadoSpd;

/// Sentencias de la versión 4.
pub const SQL_V4: &str = "
-- Código ATC del medicamento. Lo propone CIMA o se escribe a mano; sólo cuenta para las alergias si está CONFIRMADO.
ALTER TABLE medicamento ADD COLUMN atc TEXT;               -- códigos más específicos: «J01CA04» o «J01CA04,J01CR02»
ALTER TABLE medicamento ADD COLUMN atc_niveles TEXT;       -- JSON [{codigo, nombre, nivel}] tal como vino de CIMA (fuente de los nombres)
ALTER TABLE medicamento ADD COLUMN atc_origen TEXT
  CHECK (atc_origen IN ('cima','manual') OR atc_origen IS NULL);
ALTER TABLE medicamento ADD COLUMN atc_estado TEXT NOT NULL DEFAULT 'sin_datos'
  CHECK (atc_estado IN ('sin_datos','propuesta','confirmada'));
ALTER TABLE medicamento ADD COLUMN atc_confirmado_por INTEGER REFERENCES usuario(id);
ALTER TABLE medicamento ADD COLUMN atc_confirmado_en TEXT;

-- Alergia registrada además contra un GRUPO ATC (prefijo que elige el farmacéutico, p. ej. J01C).
ALTER TABLE salud_dato ADD COLUMN atc_prefijo TEXT
  CHECK (atc_prefijo IS NULL OR (tipo = 'alergia' AND length(atc_prefijo) BETWEEN 1 AND 7));
-- Nombre del grupo y de dónde sale: lo escribe el farmacéutico o lo da CIMA (si lo da).
ALTER TABLE salud_dato ADD COLUMN atc_grupo_nombre TEXT;
ALTER TABLE salud_dato ADD COLUMN atc_grupo_fuente TEXT
  CHECK (atc_grupo_fuente IN ('farmaceutico','cima') OR atc_grupo_fuente IS NULL);
";

fn aplicar(bd: &Bd) -> ResultadoSpd<()> {
    bd.exec(SQL_V4)
}

/// La migración 4 para `MIGRACIONES`.
pub const MIGRACION_V4: Migracion = Migracion {
    version: 4,
    aplicar,
};
