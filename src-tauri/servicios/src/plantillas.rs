//! Plantillas de documentos embebidas en el programa (port del antiguo `src/servicios/plantillas-documentos.ts`, que se
//! generaba desde `plantillas/consentimientos/*.md`). Aquí se incluyen los mismos ficheros al compilar: no hay copia
//! que se desincronice.

/// Una plantilla embebida: código (nombre del fichero), título (primer encabezado «# …») y cuerpo.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlantillaEmbebida {
    pub codigo: &'static str,
    pub titulo: String,
    pub cuerpo: String,
}

/// Ficheros en orden alfabético (como `readdirSync(...).sort()`).
const FICHEROS: [(&str, &str); 6] = [
    (
        "autorizacion_terceros",
        include_str!("../../../plantillas/consentimientos/autorizacion_terceros.md"),
    ),
    (
        "comunicacion_medico",
        include_str!("../../../plantillas/consentimientos/comunicacion_medico.md"),
    ),
    (
        "consentimiento_spd",
        include_str!("../../../plantillas/consentimientos/consentimiento_spd.md"),
    ),
    (
        "info_rgpd",
        include_str!("../../../plantillas/consentimientos/info_rgpd.md"),
    ),
    (
        "recibi_devolucion",
        include_str!("../../../plantillas/consentimientos/recibi_devolucion.md"),
    ),
    (
        "revocacion",
        include_str!("../../../plantillas/consentimientos/revocacion.md"),
    ),
];

/// `/^#\s+(.+?)\s*$/m`: la primera línea que empieza por «#» y un espacio.
fn titulo_de(cuerpo: &str) -> String {
    for linea in cuerpo.lines() {
        if let Some(resto) = linea.strip_prefix('#') {
            if resto.starts_with(char::is_whitespace) {
                let t = resto.trim();
                if !t.is_empty() {
                    return t.to_string();
                }
            }
        }
    }
    panic!("una plantilla embebida no tiene título (primer encabezado «# …»)")
}

/// `PLANTILLAS_DOCUMENTOS`.
pub fn plantillas_documentos() -> Vec<PlantillaEmbebida> {
    FICHEROS
        .iter()
        .map(|(codigo, texto)| {
            let cuerpo = texto.replace("\r\n", "\n").replace('\r', "\n");
            PlantillaEmbebida {
                codigo,
                titulo: titulo_de(&cuerpo),
                cuerpo,
            }
        })
        .collect()
}
