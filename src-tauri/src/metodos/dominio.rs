//! Grupo «Dominio» del contrato: `ApiDominio` de `src/servicios/api.ts`. Las reglas que la interfaz necesita
//! mientras se teclea o se compone algo en pantalla (leer un DataMatrix, la vista previa de la pauta, componer la
//! página de la etiqueta…), servidas por `spd_dominio`: la regla existe UNA sola vez (regla 5 de CLAUDE.md).
//!
//! Son funciones puras: no tocan la base ni la sesión, así que no pasan por `con_contexto`. Un error de la regla
//! (`Err(String)` del dominio) llega a la interfaz como `{ok:false}` con el mismo texto; la interfaz lo enseña y
//! bloquea, nunca sustituye el resultado por un valor por defecto.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use spd_dominio::calendario_pauta::{avisos_pauta, tomas_del_periodo, MAX_UNIDADES_POR_TOMA};
use spd_dominio::descripcion_fisica::{resumen_descripcion, PropuestaDescripcion};
use spd_dominio::disposicion_blister::{orden_llenado, CeldaBlister, MapaBlister, PosicionInicial};
use spd_dominio::documentos_gestion::GESTIONABLES_SIN_FIRMA;
use spd_dominio::entrada_envase::{DIAS_AVISO_CADUCIDAD_POR_DEFECTO, MAX_UNIDADES_ENVASE};
use spd_dominio::etiquetas_hoja::{
    componer_impresion, hoja_de_prueba, normalizar_config_impresion, tam_etiqueta_por_defecto,
    tamano_de_etiqueta, ConfigImpresion, ModoImpresion, TamanoEtiqueta, COPIAS_MAX,
};
use spd_dominio::gs1::{normalizar_cn, parsear_gs1, OpcionesGS1, GS};
use spd_dominio::origen_paciente::{
    buscar_centro_igual, sugerir_centros, ConIdNombre, ConNombre, TipoCentro, MAX_SUGERENCIAS,
    TIPOS_CENTRO,
};
use spd_dominio::preparacion::{bloqueos_para_mostrar, Bloqueo, UnidadesParaMostrar};
use spd_dominio::tipos::Pauta;
use spd_servicios::error::{ErrorSpd, ResultadoSpd};

use super::{arg, arg_opcional, responder};
use crate::estado::EstadoApp;

/// Código de un error que devuelve la regla (el texto es el del dominio).
pub const COD_DOMINIO: &str = "DOMINIO";

/// Métodos del grupo, en el orden de `src/servicios/metodos.ts`.
pub const METODOS: &[&str] = &[
    "constantesDominio",
    "parsearGS1",
    "normalizarCN",
    "tomasDelPeriodo",
    "avisosPauta",
    "normalizarConfigImpresion",
    "tamanoDeEtiqueta",
    "componerImpresion",
    "hojaDePrueba",
    "bloqueosParaMostrar",
    "ordenLlenado",
    "sugerirCentros",
    "buscarCentroIgual",
    "resumenDescripcion",
];

/// Constantes de regla que la interfaz enseña (topes en la ayuda de un campo, listas de opciones…).
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ConstantesDominio {
    pub max_unidades_por_toma: f64,
    pub max_unidades_envase: f64,
    pub dias_aviso_caducidad_por_defecto: f64,
    pub copias_max: f64,
    pub tam_etiqueta_por_defecto: TamanoEtiqueta,
    pub gestionables_sin_firma: Vec<String>,
    pub tipos_centro: Vec<TipoCentro>,
    /// Separador de grupos GS1 (carácter 29).
    pub separador_gs: String,
}

pub fn constantes() -> ConstantesDominio {
    ConstantesDominio {
        max_unidades_por_toma: MAX_UNIDADES_POR_TOMA,
        max_unidades_envase: MAX_UNIDADES_ENVASE,
        dias_aviso_caducidad_por_defecto: DIAS_AVISO_CADUCIDAD_POR_DEFECTO,
        copias_max: COPIAS_MAX,
        tam_etiqueta_por_defecto: tam_etiqueta_por_defecto(),
        gestionables_sin_firma: GESTIONABLES_SIN_FIRMA.iter().map(|s| s.to_string()).collect(),
        tipos_centro: TIPOS_CENTRO.to_vec(),
        separador_gs: GS.to_string(),
    }
}

/// Un centro tal como llega de la interfaz: `id` y `nombre` para la regla, el resto se devuelve sin tocar
/// (el TS es genérico: devuelve los mismos objetos que recibe).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CentroEntrada {
    pub id: i64,
    pub nombre: String,
    #[serde(flatten)]
    pub resto: Map<String, Value>,
}

impl ConNombre for CentroEntrada {
    fn nombre(&self) -> &str {
        &self.nombre
    }
}

impl ConIdNombre for CentroEntrada {
    fn id(&self) -> i64 {
        self.id
    }
}

/// `{ faltan }` de cada faltante (lo que manda la interfaz: la evaluación entera o sólo lo necesario).
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Faltante {
    faltan: f64,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct UnidadesEntrada {
    unidades_esperadas: f64,
    unidades_asignadas: f64,
    faltantes: Vec<Faltante>,
}

/// Opciones de lectura que la interfaz puede pasar (la fecha de hoy la pone siempre el programa).
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct OpcionesLectura {
    #[serde(default)]
    separadores: Option<Vec<String>>,
}

fn regla<T>(r: Result<T, String>) -> ResultadoSpd<T> {
    r.map_err(|e| ErrorSpd::new(e, COD_DOMINIO))
}

/// Atiende `metodo` si es de este grupo (`None` si no lo es).
pub fn despachar(_estado: &EstadoApp, metodo: &str, args: &[Value]) -> Option<Value> {
    Some(match metodo {
        // constantesDominio() → ConstantesDominio
        "constantesDominio" => responder(|| Ok(constantes())),
        // parsearGS1(entrada: string, opciones?: { separadores?: string[] }) → LecturaGS1
        "parsearGS1" => responder(|| {
            let entrada: String = arg(args, 0)?;
            let o: Option<OpcionesLectura> = arg_opcional(args, 1)?;
            let op = OpcionesGS1 {
                separadores: o.and_then(|o| o.separadores),
                hoy: None,
            };
            Ok(parsear_gs1(&entrada, &op))
        }),
        // normalizarCN(entrada: string) → string | null
        "normalizarCN" => responder(|| {
            let entrada: String = arg(args, 0)?;
            Ok(normalizar_cn(&entrada))
        }),
        // tomasDelPeriodo(pauta, desde, hasta) → TomaDia[]
        "tomasDelPeriodo" => responder(|| {
            let pauta: Pauta = arg(args, 0)?;
            let desde: String = arg(args, 1)?;
            let hasta: String = arg(args, 2)?;
            regla(tomas_del_periodo(&pauta, &desde, &hasta))
        }),
        // avisosPauta(pauta, principioActivo?) → string[]
        "avisosPauta" => responder(|| {
            let pauta: Pauta = arg(args, 0)?;
            let pa: Option<String> = arg_opcional(args, 1)?;
            Ok(avisos_pauta(&pauta, pa.as_deref()))
        }),
        // normalizarConfigImpresion(raw: unknown) → ConfigImpresion
        "normalizarConfigImpresion" => responder(|| {
            let raw = args.get(0).cloned().unwrap_or(Value::Null);
            Ok(normalizar_config_impresion(&raw))
        }),
        // tamanoDeEtiqueta(config, modo?) → { anchoMm, altoMm }
        "tamanoDeEtiqueta" => responder(|| {
            let c: ConfigImpresion = arg(args, 0)?;
            let modo: Option<ModoImpresion> = arg_opcional(args, 1)?;
            Ok(tamano_de_etiqueta(&c, modo.unwrap_or(c.modo)))
        }),
        // componerImpresion(html, config, modo?, copias?) → HtmlComponer
        "componerImpresion" => responder(|| {
            let html: String = arg(args, 0)?;
            let c: ConfigImpresion = arg(args, 1)?;
            let modo: Option<ModoImpresion> = arg_opcional(args, 2)?;
            let copias: Option<f64> = arg_opcional(args, 3)?;
            Ok(componer_impresion(
                &html,
                &c,
                modo.unwrap_or(c.modo),
                copias.unwrap_or(1.0),
            ))
        }),
        // hojaDePrueba(config, modo?) → HtmlComponer
        "hojaDePrueba" => responder(|| {
            let c: ConfigImpresion = arg(args, 0)?;
            let modo: Option<ModoImpresion> = arg_opcional(args, 1)?;
            Ok(hoja_de_prueba(&c, modo.unwrap_or(c.modo)))
        }),
        // bloqueosParaMostrar(bloqueos, unidades?) → Bloqueo[]
        "bloqueosParaMostrar" => responder(|| {
            let bloqueos: Vec<Bloqueo> = arg(args, 0)?;
            let u: Option<UnidadesEntrada> = arg_opcional(args, 1)?;
            let u = u.map(|u| UnidadesParaMostrar {
                unidades_esperadas: u.unidades_esperadas,
                unidades_asignadas: u.unidades_asignadas,
                faltantes: u.faltantes.into_iter().map(|f| f.faltan).collect(),
            });
            Ok(bloqueos_para_mostrar(&bloqueos, u.as_ref()))
        }),
        // ordenLlenado(mapa, posicionInicial) → CeldaBlister[]
        "ordenLlenado" => responder(|| {
            let mapa: MapaBlister = arg(args, 0)?;
            let pos: PosicionInicial = arg(args, 1)?;
            Ok(orden_llenado(&mapa, pos)
                .into_iter()
                .cloned()
                .collect::<Vec<CeldaBlister>>())
        }),
        // sugerirCentros(centros, escrito) → CentroDto[]
        "sugerirCentros" => responder(|| {
            let centros: Vec<CentroEntrada> = arg(args, 0)?;
            let escrito: Option<String> = arg_opcional(args, 1)?;
            Ok(
                sugerir_centros(&centros, escrito.as_deref().unwrap_or(""), MAX_SUGERENCIAS)
                    .into_iter()
                    .cloned()
                    .collect::<Vec<_>>(),
            )
        }),
        // buscarCentroIgual(centros, nombre, excluirId?) → CentroDto | null
        "buscarCentroIgual" => responder(|| {
            let centros: Vec<CentroEntrada> = arg(args, 0)?;
            let nombre: Option<String> = arg_opcional(args, 1)?;
            let excluir: Option<i64> = arg_opcional(args, 2)?;
            Ok(
                buscar_centro_igual(&centros, nombre.as_deref().unwrap_or(""), excluir)
                    .cloned(),
            )
        }),
        // resumenDescripcion(p) → string
        "resumenDescripcion" => responder(|| {
            let p: Option<PropuestaDescripcion> = arg_opcional(args, 0)?;
            Ok(resumen_descripcion(p.as_ref()))
        }),
        _ => return None,
    })
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use serde_json::json;

    fn llamar(metodo: &str, args: Value) -> Value {
        let dir = tempfile::tempdir().unwrap();
        let op = spd_servicios::almacen::OpcionesAlmacen::new(dir.path());
        let reloj = || {
            "2026-11-02T09:00:00Z"
                .parse::<chrono::DateTime<chrono::Utc>>()
                .unwrap()
        };
        let e = EstadoApp::con(op, "1.0.5", Box::new(reloj));
        despachar(&e, metodo, args.as_array().unwrap()).unwrap()
    }

    #[test]
    fn constantes_son_las_del_dominio() {
        let r = llamar("constantesDominio", json!([]));
        assert_eq!(r["ok"], true);
        let d = &r["datos"];
        assert_eq!(d["maxUnidadesPorToma"], 10.0);
        assert_eq!(d["maxUnidadesEnvase"], 9999.0);
        assert_eq!(d["diasAvisoCaducidadPorDefecto"], 60.0);
        assert_eq!(d["copiasMax"], 100.0);
        assert_eq!(d["separadorGs"], "\u{1d}");
        assert_eq!(
            d["gestionablesSinFirma"],
            json!(["consentimiento_spd", "info_rgpd", "comunicacion_medico"])
        );
        assert_eq!(d["tiposCentro"].as_array().unwrap().len(), 8);
        assert_eq!(d["tiposCentro"][0], "residencia_mayores");
        assert!(d["tamEtiquetaPorDefecto"]["anchoMm"].is_number());
    }

    #[test]
    fn normalizar_cn_y_gs1() {
        assert_eq!(
            llamar("normalizarCN", json!(["704751.3"]))["datos"],
            "704751"
        );
        assert_eq!(llamar("normalizarCN", json!(["abc"]))["datos"], Value::Null);
        let r = llamar("parsearGS1", json!(["0108470007047513172812311012AB", {}]));
        assert_eq!(r["ok"], true, "{r}");
        assert_eq!(r["datos"]["cn"], "704751");
        // Sin el texto, ARGUMENTOS: nunca una lectura vacía inventada.
        assert_eq!(llamar("parsearGS1", json!([]))["codigo"], "ARGUMENTOS");
    }

    #[test]
    fn un_error_de_la_regla_llega_como_fallo() {
        let pauta = json!({"vigenteDesde": "2026-01-01", "patron": "diario", "dosis": [{"momentoId": 1, "unidades": 1}]});
        let r = llamar("tomasDelPeriodo", json!([pauta, "2026-01-05", "2026-01-01"]));
        assert_eq!(r["ok"], false, "{r}");
        assert_eq!(r["codigo"], COD_DOMINIO);
        let ok = llamar("tomasDelPeriodo", json!([pauta, "2026-01-01", "2026-01-03"]));
        assert_eq!(ok["datos"].as_array().unwrap().len(), 3, "{ok}");
    }

    #[test]
    fn centros_vuelven_enteros() {
        let centros = json!([
            {"id": 1, "nombre": "Residencia San José", "tipo": "residencia_mayores", "activo": true},
            {"id": 2, "nombre": "Hospital Norte", "tipo": "hospital", "activo": true}
        ]);
        let r = llamar("buscarCentroIgual", json!([centros, "residencia  san jose."]));
        assert_eq!(r["datos"]["id"], 1);
        assert_eq!(r["datos"]["tipo"], "residencia_mayores");
        let r = llamar("buscarCentroIgual", json!([centros, "residencia san jose", 1]));
        assert_eq!(r["datos"], Value::Null);
        let r = llamar("sugerirCentros", json!([centros, "hosp"]));
        assert_eq!(r["datos"], json!([centros[1]]));
    }

    #[test]
    fn config_impresion_y_hoja_de_prueba() {
        let c = llamar("normalizarConfigImpresion", json!([null]));
        assert_eq!(c["ok"], true);
        let t = llamar("tamanoDeEtiqueta", json!([c["datos"]]));
        assert_eq!(t["ok"], true);
        let h = llamar("hojaDePrueba", json!([c["datos"]]));
        assert_eq!(h["ok"], true);
        assert!(h["datos"]["html"].as_str().unwrap().contains("<html"));
        let comp = llamar("componerImpresion", json!(["no es html", c["datos"]]));
        assert_eq!(comp["ok"], true);
        assert!(!comp["datos"]["problemas"].as_array().unwrap().is_empty());
    }

    #[test]
    fn resumen_descripcion_ausente_es_vacio() {
        assert_eq!(llamar("resumenDescripcion", json!([null]))["datos"], "");
    }
}
