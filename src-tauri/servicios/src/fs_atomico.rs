//! Escritura atómica de ficheros (port del antiguo `src/servicios/fs-atomico.ts`): temporal → fsync → rename.
//! Un corte de luz deja el fichero anterior entero o el nuevo entero, nunca uno a medias.

use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

/// Ruta del temporal de `ruta` (`<ruta>.tmp`).
pub fn ruta_temporal(ruta: &Path) -> PathBuf {
    let mut s = ruta.as_os_str().to_owned();
    s.push(".tmp");
    PathBuf::from(s)
}

pub fn escribir_atomico(ruta: &Path, bytes: &[u8]) -> io::Result<()> {
    let tmp = ruta_temporal(ruta);
    {
        let mut f = OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .open(&tmp)?;
        f.write_all(bytes)?;
        f.sync_all()?;
    }
    if let Err(e) = fs::rename(&tmp, ruta) {
        let _ = fs::remove_file(&tmp);
        return Err(e);
    }
    sincronizar_carpeta(ruta);
    Ok(())
}

/// En Unix, el `rename` no es duradero hasta que se sincroniza la carpeta. En Windows no hace falta (ni se puede abrir).
pub fn sincronizar_carpeta(ruta: &Path) {
    #[cfg(unix)]
    if let Some(dir) = ruta.parent() {
        let dir = if dir.as_os_str().is_empty() {
            Path::new(".")
        } else {
            dir
        };
        if let Ok(d) = fs::File::open(dir) {
            let _ = d.sync_all();
        }
    }
    #[cfg(not(unix))]
    let _ = ruta;
}
