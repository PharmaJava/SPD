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
use spd_dominio::etiqueta_blister::{plantillas_elegibles, PlantillaElegible, LOGO_MAX_BYTES};
use spd_dominio::etiquetas_hoja::{
    componer_impresion, hoja_de_prueba, libres_desde, nombre_modo, normalizar_config_impresion,
    plantillas_hoja, tam_etiqueta_por_defecto, tamano_de_etiqueta, validar_ajustable,
    validar_posicion_libre, validar_rejilla, validar_rollo, ConfigImpresion, ModoImpresion,
    PlantillaHoja, PosicionLibre, RejillaHoja, TamanoEtiqueta, COPIAS_MAX, ESCALA_MAX_PCT,
    ESCALA_MIN_PCT, MODOS_IMPRESION,
};
use spd_dominio::gs1::{normalizar_cn, parsear_gs1, OpcionesGS1, GS};
use spd_dominio::indicaciones::explicar_pauta;
use spd_dominio::llenado::{comprobar_caja_escaneada, CajaLeida, PasoLlenado};
use spd_dominio::mesa_luz::{dibujo_mesa, CeldaIluminada};
use spd_dominio::origen_paciente::{
    buscar_centro_igual, etiqueta_tipo_centro, sugerir_centros, ConIdNombre, ConNombre, TipoCentro,
    MAX_SUGERENCIAS, TIPOS_CENTRO,
};
use spd_dominio::otra_caja::conciliar_llenado;
use spd_dominio::preparacion::{bloqueos_para_mostrar, Bloqueo, UnidadesParaMostrar};
use spd_dominio::situacion_paciente::proponer_proxima_revision;
use spd_dominio::tipo_blister::{
    componer_en_tarjeta, hoja_calibracion, normalizar_tipo_blister, tipo_blister_de_partida,
    validar_tipo_blister, Calibracion, TipoBlister, CALIBRACION_MAX_MM,
};
use spd_dominio::tipos::Pauta;
use spd_servicios::error::{ErrorSpd, ResultadoSpd};
use std::collections::BTreeMap;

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
    "explicarPauta",
    "normalizarConfigImpresion",
    "tamanoDeEtiqueta",
    "componerImpresion",
    "hojaDePrueba",
    "bloqueosParaMostrar",
    "ordenLlenado",
    "sugerirCentros",
    "buscarCentroIgual",
    "resumenDescripcion",
    "validarRejilla",
    "validarPosicionLibre",
    "validarRollo",
    "validarAjustable",
    "libresDesde",
    "comprobarCajaLlenado",
    "conciliarLlenado",
    "validarTipoBlister",
    "componerEnTarjeta",
    "hojaCalibracion",
    "dibujoMesaLuz",
    "proponerRevision",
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
    /// Nombre de cada tipo de centro tal como se enseña (`ETIQUETA_TIPO_CENTRO`).
    pub etiqueta_tipo_centro: BTreeMap<&'static str, &'static str>,
    /// Separador de grupos GS1 (carácter 29).
    pub separador_gs: String,
    pub modos_impresion: Vec<ModoImpresion>,
    /// `NOMBRE_MODO`.
    pub nombre_modo: BTreeMap<String, &'static str>,
    /// `PLANTILLAS_HOJA`.
    pub plantillas_hoja: Vec<PlantillaHoja>,
    pub escala_min_pct: f64,
    pub escala_max_pct: f64,
    /// Plantillas de etiqueta que se pueden elegir (la de siempre y las de la tarjeta semanal).
    pub plantillas_etiqueta: Vec<PlantillaElegible>,
    /// Tipo de tarjeta de partida para el editor de Ajustes.
    pub tipo_blister_de_partida: TipoBlister,
    pub calibracion_max_mm: f64,
    pub logo_max_bytes: usize,
}

pub fn constantes() -> ConstantesDominio {
    ConstantesDominio {
        max_unidades_por_toma: MAX_UNIDADES_POR_TOMA,
        max_unidades_envase: MAX_UNIDADES_ENVASE,
        dias_aviso_caducidad_por_defecto: DIAS_AVISO_CADUCIDAD_POR_DEFECTO,
        copias_max: COPIAS_MAX,
        tam_etiqueta_por_defecto: tam_etiqueta_por_defecto(),
        gestionables_sin_firma: GESTIONABLES_SIN_FIRMA
            .iter()
            .map(|s| s.to_string())
            .collect(),
        tipos_centro: TIPOS_CENTRO.to_vec(),
        etiqueta_tipo_centro: TIPOS_CENTRO
            .iter()
            .map(|t| (t.como_str(), etiqueta_tipo_centro(*t)))
            .collect(),
        separador_gs: GS.to_string(),
        modos_impresion: MODOS_IMPRESION.to_vec(),
        nombre_modo: MODOS_IMPRESION
            .iter()
            .map(|m| (texto_modo(*m), nombre_modo(*m)))
            .collect(),
        plantillas_hoja: plantillas_hoja(),
        escala_min_pct: ESCALA_MIN_PCT,
        escala_max_pct: ESCALA_MAX_PCT,
        plantillas_etiqueta: plantillas_elegibles(),
        tipo_blister_de_partida: tipo_blister_de_partida(),
        calibracion_max_mm: CALIBRACION_MAX_MM,
        logo_max_bytes: LOGO_MAX_BYTES,
    }
}

/// El tipo de tarjeta que llega de la interfaz, ya validado: si no vale, el error de la regla con sus motivos.
fn tipo_valido(v: &Value) -> ResultadoSpd<TipoBlister> {
    let motivos = validar_tipo_blister(v);
    if !motivos.is_empty() {
        return Err(ErrorSpd::new(motivos.join(" "), COD_DOMINIO));
    }
    normalizar_tipo_blister(v)
        .ok_or_else(|| ErrorSpd::new("El tipo de blíster no es válido.", COD_DOMINIO))
}

/// El literal JSON de un modo (`'rollo'`…): el que escribe serde, sin una segunda lista.
fn texto_modo(m: ModoImpresion) -> String {
    match serde_json::to_value(m) {
        Ok(Value::String(s)) => s,
        _ => unreachable!("un ModoImpresion se escribe siempre como texto"),
    }
}

/// `Pick<RejillaHoja, 'filas' | 'columnas'>` de `validarPosicionLibre`.
#[derive(Debug, Clone, Deserialize)]
struct FilasColumnas {
    filas: f64,
    columnas: f64,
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

/// Argumento `unknown` del TS: lo que llegue, tal cual (ausente = `null`); la regla dice si no vale.
fn valor(args: &[Value], i: usize) -> Value {
    args.get(i).cloned().unwrap_or(Value::Null)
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
        // explicarPauta(pauta, emblistable, hoy) → { fin?, avisos }
        "explicarPauta" => responder(|| {
            let pauta: Pauta = arg(args, 0)?;
            let emblistable: bool = arg(args, 1)?;
            let hoy: String = arg(args, 2)?;
            // Las instrucciones no son parte de la pauta que se calcula: vienen en el mismo objeto.
            let instrucciones = args[0].get("instrucciones").and_then(Value::as_str);
            regla(explicar_pauta(&pauta, instrucciones, emblistable, &hoy))
        }),
        // normalizarConfigImpresion(raw: unknown) → ConfigImpresion
        "normalizarConfigImpresion" => responder(|| {
            let raw = args.first().cloned().unwrap_or(Value::Null);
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
            Ok(buscar_centro_igual(&centros, nombre.as_deref().unwrap_or(""), excluir).cloned())
        }),
        // resumenDescripcion(p) → string
        "resumenDescripcion" => responder(|| {
            let p: Option<PropuestaDescripcion> = arg_opcional(args, 0)?;
            Ok(resumen_descripcion(p.as_ref()))
        }),
        // validarRejilla(r: unknown) → string[]
        "validarRejilla" => responder(|| Ok(validar_rejilla(&valor(args, 0)))),
        // validarPosicionLibre(p: unknown, rejilla: { filas, columnas }) → string[]
        "validarPosicionLibre" => responder(|| {
            let r: FilasColumnas = arg(args, 1)?;
            Ok(validar_posicion_libre(&valor(args, 0), r.filas, r.columnas))
        }),
        // validarRollo(r: unknown) → string[]
        "validarRollo" => responder(|| Ok(validar_rollo(&valor(args, 0)))),
        // validarAjustable(a: unknown) → string[]
        "validarAjustable" => responder(|| Ok(validar_ajustable(&valor(args, 0)))),
        // libresDesde(rejilla, primera) → number
        "libresDesde" => responder(|| {
            let r: RejillaHoja = arg(args, 0)?;
            let primera: PosicionLibre = arg(args, 1)?;
            Ok(libres_desde(&r, &primera))
        }),
        // comprobarCajaLlenado(paso, caja) → envaseId
        "comprobarCajaLlenado" => responder(|| {
            let paso: PasoLlenado = arg(args, 0)?;
            let caja: CajaLeida = arg(args, 1)?;
            regla(comprobar_caja_escaneada(&paso, &caja))
        }),
        // conciliarLlenado(antes: PasoLlenado[], despues: PasoLlenado[], hechos: string[], lineasHechas: string[]) → ConciliacionLlenado
        "conciliarLlenado" => responder(|| {
            let antes: Vec<PasoLlenado> = arg(args, 0)?;
            let despues: Vec<PasoLlenado> = arg(args, 1)?;
            let hechos: Vec<String> = arg(args, 2)?;
            let lineas: Vec<String> = arg(args, 3)?;
            Ok(conciliar_llenado(&antes, &despues, &hechos, &lineas))
        }),
        // validarTipoBlister(tipo: unknown) → string[] (motivos; vacío = vale)
        "validarTipoBlister" => responder(|| Ok(validar_tipo_blister(&valor(args, 0)))),
        // componerEnTarjeta(html: string, tipo: TipoBlister, calibracion?: Calibracion) → HtmlComponer
        "componerEnTarjeta" => responder(|| {
            let html: String = arg(args, 0)?;
            let tipo = tipo_valido(&valor(args, 1))?;
            let cal: Option<Calibracion> = arg_opcional(args, 2)?;
            Ok(componer_en_tarjeta(&html, &tipo, &cal.unwrap_or_default()))
        }),
        // hojaCalibracion(tipo: TipoBlister, calibracion?: Calibracion) → HtmlComponer
        "hojaCalibracion" => responder(|| {
            let tipo = tipo_valido(&valor(args, 0))?;
            let cal: Option<Calibracion> = arg_opcional(args, 1)?;
            Ok(hoja_calibracion(&tipo, &cal.unwrap_or_default()))
        }),
        // dibujoMesaLuz(tipo: TipoBlister, celdas: { fila; columna; cantidad }[]) → DibujoMesa
        "dibujoMesaLuz" => responder(|| {
            let tipo = tipo_valido(&valor(args, 0))?;
            let celdas: Vec<CeldaIluminada> = arg(args, 1)?;
            let caz = tipo.cazoleta.as_ref().ok_or_else(|| {
                ErrorSpd::new(
                    "Faltan las medidas de la cazoleta en el tipo de blíster (Ajustes → Disposición del blíster).",
                    COD_DOMINIO,
                )
            })?;
            regla(dibujo_mesa(
                caz,
                tipo.filas as usize,
                tipo.columnas as usize,
                &celdas,
            ))
        }),
        // proponerRevision(hoy: string) → string
        "proponerRevision" => responder(|| {
            let hoy: String = arg(args, 0)?;
            proponer_proxima_revision(&hoy)
                .ok_or_else(|| ErrorSpd::new("La fecha de hoy no es válida.", COD_DOMINIO))
        }),
        _ => return None,
    })
}

#[cfg(test)]
mod pruebas {
    //! Cada método se compara con la función de `spd_dominio` que sirve: el grupo sólo traduce argumentos y
    //! resultado, no decide nada. Un error de la regla llega como `{ok:false, codigo:'DOMINIO'}` con su texto.

    use super::*;
    use serde_json::json;
    use spd_dominio::descripcion_fisica::analizar_descripcion;
    use spd_dominio::disposicion_blister::{construir_mapas, OpcionesDisposicionParcial};
    use spd_dominio::tipos::MomentoToma;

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

    /// `{ok:true, datos}` con lo que devuelve la función del dominio.
    fn igual_que<T: Serialize>(r: &Value, esperado: T) {
        assert_eq!(r["ok"], true, "{r}");
        assert_eq!(r["datos"], serde_json::to_value(esperado).unwrap(), "{r}");
    }

    fn pauta() -> Value {
        json!({"vigenteDesde": "2026-01-01", "patron": "cada_n_dias", "cadaNDias": 2, "fechaAncla": "2026-01-01",
               "dosis": [{"momentoId": 1, "unidades": 1}, {"momentoId": 3, "unidades": 0.5}]})
    }

    fn mapa() -> spd_dominio::disposicion_blister::MapaBlister {
        let m = |id: i64, nombre: &str, orden: f64| MomentoToma {
            id,
            nombre: nombre.into(),
            orden,
            hora: None,
        };
        construir_mapas(
            "2026-11-04",
            7.0,
            &[
                m(1, "Desayuno", 1.0),
                m(2, "Comida", 2.0),
                m(3, "Cena", 3.0),
            ],
            OpcionesDisposicionParcial::default(),
        )
        .unwrap()
        .remove(0)
    }

    #[test]
    fn todos_los_metodos_se_despachan() {
        for m in METODOS {
            let r = llamar(m, json!([]));
            assert!(r["ok"].is_boolean(), "{m}: {r}");
        }
        let e = EstadoApp::con(
            spd_servicios::almacen::OpcionesAlmacen::new(tempfile::tempdir().unwrap().path()),
            "1.0.5",
            Box::new(chrono::Utc::now),
        );
        assert!(despachar(&e, "noEsDeDominio", &[]).is_none());
    }

    #[test]
    fn tarjeta_semanal() {
        let t = tipo_blister_de_partida();
        let tj = serde_json::to_value(&t).unwrap();
        igual_que(
            &llamar("validarTipoBlister", json!([tj])),
            validar_tipo_blister(&tj),
        );
        let mut malo = tj.clone();
        malo["filas"] = json!(5);
        let r = llamar("validarTipoBlister", json!([malo]));
        assert!(!r["datos"].as_array().unwrap().is_empty());
        let cal = Calibracion {
            dx_mm: 1.0,
            dy_mm: -0.5,
        };
        let html = "<!doctype html><html><head><style>@page{size:190mm 88mm}</style></head><body><p>x</p></body></html>";
        igual_que(
            &llamar("componerEnTarjeta", json!([html, tj, cal])),
            componer_en_tarjeta(html, &t, &cal),
        );
        igual_que(
            &llamar("hojaCalibracion", json!([tj])),
            hoja_calibracion(&t, &Calibracion::default()),
        );
        // Con un tipo que no vale no se compone nada: error de la regla, nunca un tipo por defecto.
        let r = llamar("hojaCalibracion", json!([malo]));
        assert_eq!(
            (r["ok"].clone(), r["codigo"].clone()),
            (json!(false), json!(COD_DOMINIO))
        );
        let r = llamar("componerEnTarjeta", json!([html, malo]));
        assert_eq!(r["ok"], false);
        let d = &llamar("constantesDominio", json!([]))["datos"];
        assert_eq!(d["tipoBlisterDePartida"], tj);
        assert_eq!(
            d["plantillasEtiqueta"],
            serde_json::to_value(plantillas_elegibles()).unwrap()
        );
    }

    #[test]
    fn mesa_de_luz() {
        let t = tipo_blister_de_partida();
        let tj = serde_json::to_value(&t).unwrap();
        let celdas = json!([{"fila": 0, "columna": 1, "cantidad": "½"}]);
        let caz = t.cazoleta.clone().unwrap();
        let c: Vec<CeldaIluminada> = serde_json::from_value(celdas.clone()).unwrap();
        igual_que(
            &llamar("dibujoMesaLuz", json!([tj, celdas])),
            dibujo_mesa(&caz, 7, 4, &c).unwrap(),
        );
        let r = llamar(
            "dibujoMesaLuz",
            json!([tj, [{"fila": 9, "columna": 0, "cantidad": "1"}]]),
        );
        assert_eq!(
            (r["ok"].clone(), r["codigo"].clone()),
            (json!(false), json!(COD_DOMINIO))
        );
        let mut sin = tj.clone();
        sin.as_object_mut().unwrap().remove("cazoleta");
        let r = llamar("dibujoMesaLuz", json!([sin, []]));
        assert!(r["error"].as_str().unwrap().contains("cazoleta"), "{r}");
    }

    #[test]
    fn la_proxima_revision_se_propone_a_seis_meses() {
        let r = llamar("proponerRevision", json!(["2026-08-31"]));
        assert_eq!(r["datos"], "2027-02-28", "{r}");
        assert_eq!(llamar("proponerRevision", json!(["ayer"]))["ok"], false);
    }

    #[test]
    fn constantes_son_las_del_dominio() {
        let r = llamar("constantesDominio", json!([]));
        igual_que(&r, constantes());
        let d = &r["datos"];
        assert_eq!(d["maxUnidadesPorToma"], MAX_UNIDADES_POR_TOMA);
        assert_eq!(d["maxUnidadesEnvase"], MAX_UNIDADES_ENVASE);
        assert_eq!(
            d["diasAvisoCaducidadPorDefecto"],
            DIAS_AVISO_CADUCIDAD_POR_DEFECTO
        );
        assert_eq!(d["copiasMax"], COPIAS_MAX);
        assert_eq!(d["separadorGs"], "\u{1d}");
        assert_eq!(
            d["gestionablesSinFirma"],
            json!(["consentimiento_spd", "info_rgpd", "comunicacion_medico"])
        );
        assert_eq!(
            d["tiposCentro"],
            serde_json::to_value(TIPOS_CENTRO).unwrap()
        );
        for t in TIPOS_CENTRO {
            assert_eq!(
                d["etiquetaTipoCentro"][t.como_str()],
                etiqueta_tipo_centro(t)
            );
        }
        assert_eq!(d["etiquetaTipoCentro"].as_object().unwrap().len(), 8);
        assert_eq!(d["modosImpresion"], json!(["rollo", "hoja", "ajustable"]));
        for m in MODOS_IMPRESION {
            assert_eq!(d["nombreModo"][texto_modo(m)], nombre_modo(m));
        }
        assert_eq!(
            d["plantillasHoja"],
            serde_json::to_value(plantillas_hoja()).unwrap()
        );
        assert_eq!(d["plantillasHoja"][0]["rejilla"]["margenSupMm"], 15.15);
        assert_eq!(d["escalaMinPct"], ESCALA_MIN_PCT);
        assert_eq!(d["escalaMaxPct"], ESCALA_MAX_PCT);
        assert_eq!(
            d["tamEtiquetaPorDefecto"],
            serde_json::to_value(tam_etiqueta_por_defecto()).unwrap()
        );
    }

    #[test]
    fn gs1_y_cn() {
        for e in ["704751.3", "7047513", "abc", "", "CN 704751"] {
            igual_que(&llamar("normalizarCN", json!([e])), normalizar_cn(e));
        }
        assert_eq!(
            llamar("normalizarCN", json!(["704751.3"]))["datos"],
            "704751"
        );
        let dm = "0108470007047513172812311012AB\u{1d}21SERIE";
        let op = OpcionesGS1 {
            separadores: None,
            hoy: None,
        };
        igual_que(&llamar("parsearGS1", json!([dm])), parsear_gs1(dm, &op));
        let con_sep = "0108470007047513172812311012AB|21SERIE";
        let op = OpcionesGS1 {
            separadores: Some(vec!["|".into()]),
            hoy: None,
        };
        let r = llamar("parsearGS1", json!([con_sep, {"separadores": ["|"]}]));
        igual_que(&r, parsear_gs1(con_sep, &op));
        assert_eq!(r["datos"]["lote"], "12AB");
        assert_eq!(r["datos"]["cn"], "704751");
        // Sin el texto, ARGUMENTOS: nunca una lectura vacía inventada.
        assert_eq!(llamar("parsearGS1", json!([]))["codigo"], "ARGUMENTOS");
        assert_eq!(llamar("normalizarCN", json!([5]))["codigo"], "ARGUMENTOS");
    }

    #[test]
    fn pauta_tomas_y_avisos() {
        let p: Pauta = serde_json::from_value(pauta()).unwrap();
        let r = llamar(
            "tomasDelPeriodo",
            json!([pauta(), "2026-01-01", "2026-01-07"]),
        );
        igual_que(
            &r,
            tomas_del_periodo(&p, "2026-01-01", "2026-01-07").unwrap(),
        );
        assert_eq!(r["datos"].as_array().unwrap().len(), 8, "{r}");
        igual_que(
            &llamar("avisosPauta", json!([pauta(), "metotrexato"])),
            avisos_pauta(&p, Some("metotrexato")),
        );
        igual_que(
            &llamar("avisosPauta", json!([pauta()])),
            avisos_pauta(&p, None),
        );
        let mut alta = pauta();
        alta["dosis"][0]["unidades"] = json!(12);
        let pa: Pauta = serde_json::from_value(alta.clone()).unwrap();
        let r = llamar("avisosPauta", json!([alta]));
        igual_que(&r, avisos_pauta(&pa, None));
    }

    #[test]
    fn explicar_la_pauta_lee_las_instrucciones_del_mismo_objeto() {
        let mut v = pauta();
        v["vigenteHasta"] = json!("2026-01-10");
        let p: Pauta = serde_json::from_value(v.clone()).unwrap();
        let r = llamar("explicarPauta", json!([v, false, "2026-01-02"]));
        igual_que(&r, explicar_pauta(&p, None, false, "2026-01-02").unwrap());
        assert_eq!(r["datos"]["avisos"].as_array().unwrap().len(), 1, "{r}");
        assert!(r["datos"]["fin"]["texto"].is_string(), "{r}");
        v["instrucciones"] = json!("un sobre en agua");
        let r = llamar("explicarPauta", json!([v, false, "2026-01-02"]));
        assert_eq!(r["datos"]["avisos"], json!([]), "{r}");
        let r = llamar("explicarPauta", json!([v, false, "ayer"]));
        assert_eq!(r["codigo"], COD_DOMINIO);
    }

    #[test]
    fn un_error_de_la_regla_llega_como_fallo_dominio_con_su_texto() {
        let p: Pauta = serde_json::from_value(pauta()).unwrap();
        for (desde, hasta) in [
            ("2026-01-05", "2026-01-01"),
            ("2026-13-01", "2026-01-02"),
            ("2026-01-01", "2027-06-01"),
        ] {
            let esperado = tomas_del_periodo(&p, desde, hasta).unwrap_err();
            let r = llamar("tomasDelPeriodo", json!([pauta(), desde, hasta]));
            assert_eq!(
                r,
                json!({"ok": false, "error": esperado, "codigo": COD_DOMINIO}),
                "{desde}..{hasta}"
            );
        }
        // Un argumento que no es una pauta no llega a la regla: ARGUMENTOS, no DOMINIO.
        let r = llamar(
            "tomasDelPeriodo",
            json!([{"patron": "diario"}, "2026-01-01", "2026-01-02"]),
        );
        assert_eq!(r["ok"], false);
        assert_eq!(r["codigo"], "ARGUMENTOS");
    }

    #[test]
    fn configuracion_de_impresion() {
        for raw in [
            json!(null),
            json!({"modo": "hoja"}),
            json!({"modo": "ajustable", "ajustable": {"escalaPct": 90, "dxMm": 2, "dyMm": -1}}),
            json!({"modo": "inventado", "rollo": {"anchoMm": "x"}}),
        ] {
            igual_que(
                &llamar("normalizarConfigImpresion", json!([raw])),
                normalizar_config_impresion(&raw),
            );
        }
        assert_eq!(
            llamar("normalizarConfigImpresion", json!([])),
            llamar("normalizarConfigImpresion", json!([null]))
        );
        let c = normalizar_config_impresion(&json!({"modo": "hoja"}));
        let cj = serde_json::to_value(&c).unwrap();
        for modo in [None, Some(ModoImpresion::Rollo), Some(ModoImpresion::Hoja)] {
            let m = modo.unwrap_or(c.modo);
            igual_que(
                &llamar("tamanoDeEtiqueta", json!([cj, modo])),
                tamano_de_etiqueta(&c, m),
            );
            igual_que(
                &llamar("hojaDePrueba", json!([cj, modo])),
                hoja_de_prueba(&c, m),
            );
        }
        let html =
            "<!doctype html><html><head><title>x</title></head><body><p>etiqueta</p></body></html>";
        igual_que(
            &llamar("componerImpresion", json!([html, cj])),
            componer_impresion(html, &c, c.modo, 1.0),
        );
        igual_que(
            &llamar("componerImpresion", json!([html, cj, "rollo", 3])),
            componer_impresion(html, &c, ModoImpresion::Rollo, 3.0),
        );
        let r = llamar("componerImpresion", json!(["no es html", cj]));
        igual_que(&r, componer_impresion("no es html", &c, c.modo, 1.0));
        assert!(!r["datos"]["problemas"].as_array().unwrap().is_empty());
        // Copias fuera de rango: lo dice la regla (problemas), no se corrige en silencio.
        let r = llamar("componerImpresion", json!([html, cj, null, 0]));
        igual_que(&r, componer_impresion(html, &c, c.modo, 0.0));
        // Una configuración con un campo vacío no se compone: ARGUMENTOS, nunca un valor por defecto.
        let mut mala = cj.clone();
        mala["ajustable"]["escalaPct"] = Value::Null;
        assert_eq!(
            llamar("componerImpresion", json!([html, mala]))["codigo"],
            "ARGUMENTOS"
        );
    }

    #[test]
    fn validaciones_de_la_configuracion() {
        let c = serde_json::to_value(normalizar_config_impresion(&Value::Null)).unwrap();
        let mut rejilla_mala = c["hoja"].clone();
        rejilla_mala["columnas"] = json!(1.5);
        rejilla_mala["anchoMm"] = json!(300);
        for r in [
            c["hoja"].clone(),
            rejilla_mala,
            json!(null),
            json!("x"),
            json!({"columnas": ""}),
        ] {
            let res = llamar("validarRejilla", json!([r]));
            igual_que(&res, validar_rejilla(&r));
        }
        assert!(!llamar("validarRejilla", json!([{"columnas": 0}]))["datos"]
            .as_array()
            .unwrap()
            .is_empty());
        for (p, f, co) in [
            (json!({"fila": 1, "columna": 1}), 7.0, 3.0),
            (json!({"fila": 8, "columna": 4}), 7.0, 3.0),
            (json!({"fila": 1.5, "columna": 1}), 7.0, 3.0),
            (json!(null), 7.0, 3.0),
        ] {
            let res = llamar(
                "validarPosicionLibre",
                json!([p, {"filas": f, "columnas": co}]),
            );
            igual_que(&res, validar_posicion_libre(&p, f, co));
        }
        assert_eq!(
            llamar("validarPosicionLibre", json!([{"fila": 1, "columna": 1}]))["codigo"],
            "ARGUMENTOS"
        );
        for r in [
            c["rollo"].clone(),
            json!({"anchoMm": 10, "altoMm": 400}),
            json!(null),
        ] {
            igual_que(&llamar("validarRollo", json!([r])), validar_rollo(&r));
        }
        for a in [
            c["ajustable"].clone(),
            json!({"escalaPct": 500, "dxMm": 0, "dyMm": -101}),
            json!({"escalaPct": null}),
        ] {
            igual_que(
                &llamar("validarAjustable", json!([a])),
                validar_ajustable(&a),
            );
        }
        let rejilla: RejillaHoja = serde_json::from_value(c["hoja"].clone()).unwrap();
        for (f, co) in [(1.0, 1.0), (3.0, 2.0)] {
            let primera = PosicionLibre {
                fila: f,
                columna: co,
            };
            igual_que(
                &llamar("libresDesde", json!([c["hoja"], primera])),
                libres_desde(&rejilla, &primera),
            );
        }
    }

    #[test]
    fn bloqueos_para_mostrar_igual_que_el_dominio() {
        let b = json!([
            {"codigo": "UNIDADES_INSUFICIENTES", "texto": "Faltan 2 unidades de A."},
            {"codigo": "UNIDADES_INSUFICIENTES", "texto": "Faltan 2 unidades de A."},
            {"codigo": "UNIDADES_NO_CUADRAN", "texto": "Las unidades no cuadran."}
        ]);
        let bloqueos: Vec<Bloqueo> = serde_json::from_value(b.clone()).unwrap();
        igual_que(
            &llamar("bloqueosParaMostrar", json!([b])),
            bloqueos_para_mostrar(&bloqueos, None),
        );
        for (esperadas, asignadas) in [(10.0, 8.0), (10.0, 5.0)] {
            let u = json!({"unidadesEsperadas": esperadas, "unidadesAsignadas": asignadas, "faltantes": [{"faltan": 2, "otro": 1}]});
            let r = llamar("bloqueosParaMostrar", json!([b, u]));
            igual_que(
                &r,
                bloqueos_para_mostrar(
                    &bloqueos,
                    Some(&UnidadesParaMostrar {
                        unidades_esperadas: esperadas,
                        unidades_asignadas: asignadas,
                        faltantes: vec![2.0],
                    }),
                ),
            );
        }
        // Explicada (10 − 8 = 2): sólo «faltan»; sin explicar: se mantienen los dos.
        let u =
            json!({"unidadesEsperadas": 10, "unidadesAsignadas": 8, "faltantes": [{"faltan": 2}]});
        assert_eq!(
            llamar("bloqueosParaMostrar", json!([b, u]))["datos"]
                .as_array()
                .unwrap()
                .len(),
            1
        );
    }

    #[test]
    fn la_caja_del_llenado_por_medicamento_la_comprueba_el_dominio() {
        let paso = json!({
            "tratamientoId": 1, "nombre": "Inventadol", "resumen": "1 × 1", "unidadesTotal": 1,
            "celdas": [{ "mapa": 0, "fila": 0, "columna": 0, "fecha": "2026-11-02", "momentoId": 1, "unidades": 1,
                         "cantidad": "1", "envaseId": 11, "lote": "A-1" }],
            "lotes": [{ "envaseId": 11, "cn": "700001", "lote": "A-1", "caducidad": "2027-06-30", "celdas": 1 }],
        });
        let bien = json!({ "cn": "700001", "lote": "A1", "caducidad": "2027-06-30" });
        assert_eq!(
            llamar("comprobarCajaLlenado", json!([paso, bien]))["datos"],
            11
        );
        let otra = json!({ "cn": "700001", "lote": "B-9", "caducidad": "2027-06-30" });
        let r = llamar("comprobarCajaLlenado", json!([paso, otra]));
        assert_eq!(r["ok"], false);
        assert_eq!(r["codigo"], COD_DOMINIO);
        let p: PasoLlenado = serde_json::from_value(paso).unwrap();
        let c: CajaLeida = serde_json::from_value(otra).unwrap();
        assert_eq!(r["error"], comprobar_caja_escaneada(&p, &c).unwrap_err());
    }

    #[test]
    fn la_conciliacion_del_llenado_la_hace_el_dominio() {
        let celda = |fila: usize, envase: i64, lote: &str| {
            json!({ "mapa": 0, "fila": fila, "columna": 0, "fecha": format!("2026-11-0{}", fila + 2), "momentoId": 1,
                    "unidades": 1, "cantidad": "1", "envaseId": envase, "lote": lote })
        };
        let paso = |celdas: Vec<Value>| {
            json!([{ "tratamientoId": 1, "nombre": "Inventadol", "resumen": "1 × 2", "unidadesTotal": 2,
                     "celdas": celdas, "lotes": [] }])
        };
        let antes = paso(vec![celda(0, 11, "A-1"), celda(1, 11, "A-1")]);
        let despues = paso(vec![celda(0, 11, "A-1"), celda(1, 12, "A-2")]);
        let r = llamar(
            "conciliarLlenado",
            json!([antes, despues, ["0:0:0:1", "0:1:0:1"], []]),
        );
        assert_eq!(r["ok"], true);
        assert_eq!(r["datos"]["hechos"], json!(["0:0:0:1"]));
        assert_eq!(r["datos"]["reabiertos"][0]["clave"], "0:1:0:1");
        assert_eq!(r["datos"]["reabiertos"][0]["ahora"][0]["lote"], "A-2");
        let a: Vec<PasoLlenado> = serde_json::from_value(antes).unwrap();
        let d: Vec<PasoLlenado> = serde_json::from_value(despues).unwrap();
        let k = ["0:0:0:1".to_string(), "0:1:0:1".to_string()];
        assert_eq!(
            r["datos"],
            serde_json::to_value(conciliar_llenado(&a, &d, &k, &[])).unwrap()
        );
    }

    #[test]
    fn orden_de_llenado_igual_que_el_dominio() {
        let m = mapa();
        let mj = serde_json::to_value(&m).unwrap();
        for (p, pos) in [
            ("izquierda", PosicionInicial::Izquierda),
            ("derecha", PosicionInicial::Derecha),
        ] {
            let r = llamar("ordenLlenado", json!([mj, p]));
            igual_que(&r, orden_llenado(&m, pos));
            assert!(!r["datos"].as_array().unwrap().is_empty());
        }
        assert_eq!(
            llamar("ordenLlenado", json!([mj, "arriba"]))["codigo"],
            "ARGUMENTOS"
        );
    }

    #[test]
    fn centros_vuelven_enteros() {
        let centros = json!([
            {"id": 1, "nombre": "Residencia San José", "tipo": "residencia_mayores", "activo": true},
            {"id": 2, "nombre": "Hospital Norte", "tipo": "hospital", "activo": true}
        ]);
        let r = llamar(
            "buscarCentroIgual",
            json!([centros, "residencia  san jose."]),
        );
        assert_eq!(r["datos"], centros[0]);
        let r = llamar(
            "buscarCentroIgual",
            json!([centros, "residencia san jose", 1]),
        );
        assert_eq!(r["datos"], Value::Null);
        let r = llamar("buscarCentroIgual", json!([centros, "otro"]));
        assert_eq!(r, json!({"ok": true, "datos": null}));
        let r = llamar("sugerirCentros", json!([centros, "hosp"]));
        assert_eq!(r["datos"], json!([centros[1]]));
        // Lo mismo que el dominio con los mismos centros.
        let lista: Vec<CentroEntrada> = serde_json::from_value(centros.clone()).unwrap();
        for escrito in ["", "r", "san", "norte", "zzz"] {
            let r = llamar("sugerirCentros", json!([centros, escrito]));
            igual_que(&r, sugerir_centros(&lista, escrito, MAX_SUGERENCIAS));
            let r = llamar("buscarCentroIgual", json!([centros, escrito]));
            igual_que(&r, buscar_centro_igual(&lista, escrito, None));
        }
    }

    #[test]
    fn resumen_de_la_descripcion() {
        assert_eq!(llamar("resumenDescripcion", json!([null]))["datos"], "");
        for t in [
            "Comprimido recubierto con película, blanco, redondo, biconvexo, ranurado.",
            "Cápsula dura de color amarillo y azul.",
            "",
        ] {
            let p = analizar_descripcion(Some(t));
            let r = llamar("resumenDescripcion", json!([p]));
            igual_que(&r, resumen_descripcion(Some(&p)));
        }
    }
}
