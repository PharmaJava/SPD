//! Traducción de `tests/principal-externo.test.ts` (la parte de escritorio). `codigoSvg`, `consultarCima` y la red
//! (`fetchExterno`, sesión propia) son del submódulo `red`.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;

use serde_json::{json, Value};

use super::*;
use crate::metodos::externa::escritorio::logica::{ArgumentosImpresion, ArgumentosPdf};

type Imprimir = Box<dyn Fn() -> Result<ResultadoImpresion, String> + Send + Sync>;

#[derive(Default)]
struct Traza {
    escritos: BTreeMap<PathBuf, Vec<u8>>,
    borradas: Vec<PathBuf>,
    ventanas: usize,
    destruidas: usize,
    impresiones: Vec<ArgumentosImpresion>,
    pdfs: Vec<ArgumentosPdf>,
    guardar: Vec<PathBuf>,
    titulos_carpeta: Vec<String>,
    copiados: Vec<String>,
}

struct Doble {
    t: Mutex<Traza>,
    impresoras: Result<Vec<Impresora>, String>,
    guardar: Result<Option<PathBuf>, String>,
    carpeta: Option<PathBuf>,
    imprimir: Option<Imprimir>,
    pdf: Vec<u8>,
    cargar_falla: bool,
    portapapeles: bool,
}

impl Default for Doble {
    fn default() -> Self {
        Doble {
            t: Mutex::default(),
            impresoras: Ok(vec![
                Impresora {
                    nombre: "Zebra ZD220".into(),
                    predeterminada: false,
                },
                Impresora {
                    nombre: "HP".into(),
                    predeterminada: true,
                },
            ]),
            guardar: Ok(Some(PathBuf::from("/docs/Hoja.pdf"))),
            carpeta: Some(PathBuf::from("/copias")),
            imprimir: None,
            pdf: vec![1; 500],
            cargar_falla: false,
            portapapeles: false,
        }
    }
}

struct VentanaDoble<'a>(&'a Doble);

impl VentanaImpresion for VentanaDoble<'_> {
    fn cargar_archivo(&mut self, _ruta: &Path, _tope: Duration) -> Result<(), String> {
        if self.0.cargar_falla {
            Err("no carga".into())
        } else {
            Ok(())
        }
    }
    fn imprimir(
        &mut self,
        a: &ArgumentosImpresion,
        _tope: Duration,
    ) -> Result<ResultadoImpresion, String> {
        if let Some(f) = &self.0.imprimir {
            return f();
        }
        self.0.t.lock().unwrap().impresiones.push(a.clone());
        Ok(ResultadoImpresion {
            ok: true,
            motivo: None,
        })
    }
    fn a_pdf(&mut self, a: &ArgumentosPdf, _tope: Duration) -> Result<Vec<u8>, String> {
        self.0.t.lock().unwrap().pdfs.push(a.clone());
        Ok(self.0.pdf.clone())
    }
    fn destruir(&mut self) {
        self.0.t.lock().unwrap().destruidas += 1;
    }
}

impl Escritorio for Doble {
    fn crear_ventana_impresion(&self) -> Result<Box<dyn VentanaImpresion + '_>, String> {
        self.t.lock().unwrap().ventanas += 1;
        Ok(Box::new(VentanaDoble(self)))
    }
    fn impresoras(&self) -> Result<Vec<Impresora>, String> {
        self.impresoras.clone()
    }
    fn mostrar_guardar(
        &self,
        _titulo: &str,
        ruta_sugerida: &Path,
        _extension: &str,
    ) -> Result<Option<PathBuf>, String> {
        self.t
            .lock()
            .unwrap()
            .guardar
            .push(ruta_sugerida.to_path_buf());
        self.guardar.clone()
    }
    fn mostrar_carpeta(&self, titulo: &str) -> Result<Option<PathBuf>, String> {
        self.t.lock().unwrap().titulos_carpeta.push(titulo.into());
        Ok(self.carpeta.clone())
    }
    fn carpeta_documentos(&self) -> PathBuf {
        PathBuf::from("/docs")
    }
    fn copiar(&self, texto: &str) -> Option<Result<(), String>> {
        if !self.portapapeles {
            return None;
        }
        self.t.lock().unwrap().copiados.push(texto.into());
        Some(Ok(()))
    }
    fn crear_carpeta_temporal(&self) -> Result<PathBuf, String> {
        Ok(PathBuf::from("/tmp/spd-impresion-x"))
    }
    fn escribir(&self, ruta: &Path, datos: &[u8]) -> Result<(), String> {
        self.t
            .lock()
            .unwrap()
            .escritos
            .insert(ruta.to_path_buf(), datos.to_vec());
        Ok(())
    }
    fn borrar_carpeta(&self, ruta: &Path) -> Result<(), String> {
        self.t.lock().unwrap().borradas.push(ruta.to_path_buf());
        Ok(())
    }
}

fn tmp() -> Vec<PathBuf> {
    vec![PathBuf::from("/tmp/spd-impresion-x")]
}
fn codigo(r: &Value) -> &str {
    r["codigo"].as_str().unwrap_or_default()
}

#[test]
fn listar_impresoras_nombre_y_predeterminada() {
    let r = listar_impresoras(&Doble::default());
    assert_eq!(
        r,
        json!({ "ok": true, "datos": [{ "nombre": "Zebra ZD220", "predeterminada": false }, { "nombre": "HP", "predeterminada": true }] })
    );
}

#[test]
fn listar_impresoras_un_fallo_no_se_propaga() {
    let d = Doble {
        impresoras: Err("spooler parado".into()),
        ..Doble::default()
    };
    let r = listar_impresoras(&d);
    assert_eq!(r["ok"], false);
    assert_eq!(codigo(&r), "IMPRESORAS");
}

#[test]
fn imprimir_html_escribe_el_temporal_imprime_con_los_argumentos_correctos_y_borra_el_temporal() {
    let d = Doble::default();
    let r = imprimir_html(
        &d,
        true,
        Some(&json!("<p>Etiqueta</p>")),
        Some(
            &json!({ "impresora": "Zebra ZD220", "anchoMm": 100, "altoMm": 150, "silenciosa": true }),
        ),
    );
    assert_eq!(r, json!({ "ok": true, "datos": null }));
    let t = d.t.lock().unwrap();
    // En Electron se escribía el HTML tal cual y la CSP iba en la cabecera de la sesión de impresión; aquí va delante.
    assert_eq!(
        t.escritos[Path::new("/tmp/spd-impresion-x/documento.html")],
        crate::ventana::documento_con_csp("<p>Etiqueta</p>").into_bytes()
    );
    let escrito =
        String::from_utf8(t.escritos[Path::new("/tmp/spd-impresion-x/documento.html")].clone())
            .unwrap();
    assert!(escrito
        .starts_with("<meta http-equiv=\"Content-Security-Policy\" content=\"default-src 'none'"));
    let a = &t.impresiones[0];
    assert!(a.silenciosa && a.fondos && a.sin_margenes);
    assert_eq!(a.impresora.as_deref(), Some("Zebra ZD220"));
    let p = a.pagina.unwrap();
    assert!((p.ancho - 100.0 / 25.4).abs() < 1e-9 && (p.alto - 150.0 / 25.4).abs() < 1e-9);
    assert_eq!(t.borradas, tmp());
    assert_eq!(t.destruidas, 1);
}

#[test]
fn imprimir_html_impresora_inexistente_fallo_no_se_imprime_ni_se_crea_ventana() {
    let d = Doble::default();
    let r = imprimir_html(
        &d,
        true,
        Some(&json!("<p>x</p>")),
        Some(&json!({ "impresora": "Otra" })),
    );
    assert_eq!(r["ok"], false);
    assert_eq!(codigo(&r), "IMPRESORA_NO_ENCONTRADA");
    let t = d.t.lock().unwrap();
    assert_eq!(t.ventanas, 0);
    assert!(t.impresiones.is_empty());
}

#[test]
fn imprimir_html_entrada_invalida_fallo_sin_tocar_el_disco() {
    let d = Doble::default();
    for (h, o) in [
        (json!(5), json!({})),
        (json!(""), json!({})),
        (json!("<p>x</p>"), json!({ "anchoMm": 100 })),
        (json!("<p>x</p>"), json!("raro")),
    ] {
        let r = imprimir_html(&d, true, Some(&h), Some(&o));
        assert_eq!(r["ok"], false, "{h} {o}");
    }
    let t = d.t.lock().unwrap();
    assert!(t.escritos.is_empty());
    assert_eq!(t.ventanas, 0);
}

#[test]
fn imprimir_html_la_impresion_falla_fallo_con_el_motivo_y_se_limpia_igualmente() {
    let d = Doble {
        imprimir: Some(Box::new(|| {
            Ok(ResultadoImpresion {
                ok: false,
                motivo: Some("Sin papel".into()),
            })
        })),
        ..Doble::default()
    };
    let r = imprimir_html(&d, true, Some(&json!("<p>x</p>")), Some(&json!({})));
    assert_eq!(r["ok"], false);
    assert!(r["error"].as_str().unwrap().contains("Sin papel"));
    let t = d.t.lock().unwrap();
    assert_eq!(t.borradas, tmp());
    assert_eq!(t.destruidas, 1);
}

#[test]
fn imprimir_html_la_carga_lanza_fallo_y_limpieza() {
    let d = Doble {
        cargar_falla: true,
        ..Doble::default()
    };
    let r = imprimir_html(&d, true, Some(&json!("<p>x</p>")), Some(&json!({})));
    assert_eq!(r["ok"], false);
    let t = d.t.lock().unwrap();
    assert_eq!(t.borradas, tmp());
    assert_eq!(t.destruidas, 1);
}

#[test]
fn imprimir_html_sin_impresora_usa_la_predeterminada_del_sistema() {
    let d = Doble::default();
    imprimir_html(
        &d,
        true,
        Some(&json!("<p>x</p>")),
        Some(&json!({ "silenciosa": true })),
    );
    assert_eq!(d.t.lock().unwrap().impresiones[0].impresora, None);
}

#[test]
fn imprimir_y_exportar_bloqueado_se_rechazan() {
    // En el TS no había prueba de esto (lo hacía `estaDesbloqueado`); se añade: sin ella, quitar la guarda no fallaba.
    let d = Doble::default();
    let r = imprimir_html(&d, false, Some(&json!("<p>x</p>")), None);
    assert_eq!(codigo(&r), "BLOQUEADO");
    let r = exportar_pdf(&d, false, Some(&json!("<p>x</p>")), Some(&json!("a")), None);
    assert_eq!(codigo(&r), "BLOQUEADO");
    let t = d.t.lock().unwrap();
    assert_eq!((t.ventanas, t.guardar.len()), (0, 0));
}

#[test]
fn exportar_pdf_dialogo_pdf_escrito_en_la_ruta_elegida_temporal_borrado() {
    let d = Doble::default();
    let r = exportar_pdf(
        &d,
        true,
        Some(&json!("<p>Hoja</p>")),
        Some(&json!("Hoja de Ana.pdf")),
        None,
    );
    assert_eq!(
        r,
        json!({ "ok": true, "datos": { "ruta": "/docs/Hoja.pdf" } })
    );
    let t = d.t.lock().unwrap();
    assert_eq!(t.guardar[0], PathBuf::from("/docs/Hoja de Ana.pdf"));
    assert_eq!(t.escritos[Path::new("/docs/Hoja.pdf")].len(), 500);
    assert_eq!(t.borradas, tmp());
}

#[test]
fn exportar_pdf_si_el_usuario_cancela_devuelve_ok_null_y_no_genera_nada() {
    let d = Doble {
        guardar: Ok(None),
        ..Doble::default()
    };
    assert_eq!(
        exportar_pdf(&d, true, Some(&json!("<p>x</p>")), Some(&json!("a")), None),
        json!({ "ok": true, "datos": null })
    );
    assert_eq!(d.t.lock().unwrap().ventanas, 0);
}

#[test]
fn exportar_pdf_anade_pdf_si_falta_y_rechaza_un_pdf_vacio() {
    let d = Doble {
        guardar: Ok(Some(PathBuf::from("/docs/sin-ext"))),
        ..Doble::default()
    };
    let r = exportar_pdf(&d, true, Some(&json!("<p>x</p>")), Some(&json!("a")), None);
    assert_eq!(
        r,
        json!({ "ok": true, "datos": { "ruta": "/docs/sin-ext.pdf" } })
    );
    assert!(d
        .t
        .lock()
        .unwrap()
        .escritos
        .contains_key(Path::new("/docs/sin-ext.pdf")));
    let v = Doble {
        pdf: vec![],
        ..Doble::default()
    };
    assert_eq!(
        exportar_pdf(&v, true, Some(&json!("<p>x</p>")), Some(&json!("a")), None)["ok"],
        false
    );
}

#[test]
fn exportar_pdf_el_nombre_sugerido_nunca_saca_el_fichero_de_la_carpeta_de_documentos() {
    let d = Doble::default();
    exportar_pdf(
        &d,
        true,
        Some(&json!("<p>x</p>")),
        Some(&json!("../../Windows/System32/x")),
        None,
    );
    let ruta = d.t.lock().unwrap().guardar[0].clone();
    // Con el separador de cada sistema (`\` en Windows): el padre es la carpeta de documentos y el nombre no sube.
    assert_eq!(
        ruta.parent(),
        Some(std::path::Path::new("/docs")),
        "{ruta:?}"
    );
    let nombre = ruta.file_name().unwrap().to_string_lossy();
    assert!(
        !nombre.contains("..") && !nombre.contains('/') && !nombre.contains('\\'),
        "{ruta:?}"
    );
}

#[test]
fn elegir_carpeta_ruta_null_si_cancela_titulo_acotado() {
    assert_eq!(
        elegir_carpeta(&Doble::default(), Some(&json!("Copias"))),
        json!({ "ok": true, "datos": "/copias" })
    );
    let c = Doble {
        carpeta: None,
        ..Doble::default()
    };
    assert_eq!(
        elegir_carpeta(&c, Some(&json!("x"))),
        json!({ "ok": true, "datos": null })
    );
    elegir_carpeta(&c, Some(&json!("x".repeat(500))));
    assert!(c.t.lock().unwrap().titulos_carpeta.last().unwrap().len() <= 120);
}

#[test]
fn copiar_al_portapapeles_escribe_el_texto_rechaza_vacio_o_enorme_y_avisa_si_no_hay_portapapeles() {
    assert_eq!(
        copiar_al_portapapeles(&Doble::default(), Some(&json!("x")))["ok"],
        false
    );
    let d = Doble {
        portapapeles: true,
        ..Doble::default()
    };
    assert_eq!(
        copiar_al_portapapeles(&d, Some(&json!("boarding87@gmail.com"))),
        json!({ "ok": true, "datos": null })
    );
    assert_eq!(copiar_al_portapapeles(&d, Some(&json!("")))["ok"], false);
    assert_eq!(
        copiar_al_portapapeles(&d, Some(&json!("x".repeat(5001))))["ok"],
        false
    );
    assert_eq!(
        d.t.lock().unwrap().copiados,
        vec!["boarding87@gmail.com".to_string()]
    );
}

#[test]
fn exportar_pdf_con_tamano_de_etiqueta_genera_el_pdf_tamano_incoherente_se_rechaza_sin_dialogo() {
    let d = Doble::default();
    let r = exportar_pdf(
        &d,
        true,
        Some(&json!("<p>Etiqueta</p>")),
        Some(&json!("etiqueta-garcia-2026-11-04.pdf")),
        Some(&json!({ "anchoMm": 60, "altoMm": 40 })),
    );
    assert_eq!(
        r,
        json!({ "ok": true, "datos": { "ruta": "/docs/Hoja.pdf" } })
    );
    {
        let t = d.t.lock().unwrap();
        assert_eq!(
            t.guardar[0],
            PathBuf::from("/docs/etiqueta-garcia-2026-11-04.pdf")
        );
        assert!((t.pdfs[0].pagina.ancho - 60.0 / 25.4).abs() < 1e-9);
    }
    let m = Doble::default();
    let mal = exportar_pdf(
        &m,
        true,
        Some(&json!("<p>x</p>")),
        Some(&json!("a")),
        Some(&json!({ "anchoMm": 60 })),
    );
    assert_eq!(mal["ok"], false);
    assert!(m.t.lock().unwrap().guardar.is_empty());
}

// ─── guardarCsv (lista de pedido para el programa de gestión) ───

#[test]
fn guardar_csv_escribe_el_texto_en_la_ruta_elegida_con_extension_csv() {
    let d = Doble {
        guardar: Ok(Some(PathBuf::from("/docs/pedido"))),
        ..Doble::default()
    };
    let r = guardar_csv(
        &d,
        true,
        Some(&json!("CN;Medicamento\r\n600001;X\r\n")),
        Some(&json!("pedido 2026-12-18")),
    );
    assert_eq!(
        r,
        json!({ "ok": true, "datos": { "ruta": "/docs/pedido.csv" } })
    );
    let t = d.t.lock().unwrap();
    assert_eq!(t.guardar[0], PathBuf::from("/docs/pedido 2026-12-18.csv"));
    assert_eq!(
        t.escritos[Path::new("/docs/pedido.csv")],
        b"CN;Medicamento\r\n600001;X\r\n"
    );
    assert_eq!(t.ventanas, 0, "un CSV no pasa por la página de impresión");
}

#[test]
fn guardar_csv_bloqueado_vacio_o_cancelado_no_escribe_nada() {
    let d = Doble::default();
    assert_eq!(
        codigo(&guardar_csv(&d, false, Some(&json!("a;b")), None)),
        "BLOQUEADO"
    );
    assert_eq!(
        codigo(&guardar_csv(&d, true, Some(&json!("  ")), None)),
        "TEXTO_NO_VALIDO"
    );
    assert_eq!(
        codigo(&guardar_csv(&d, true, None, None)),
        "TEXTO_NO_VALIDO"
    );
    let grande = "x".repeat(MAX_CSV + 1);
    assert_eq!(
        codigo(&guardar_csv(&d, true, Some(&json!(grande)), None)),
        "TEXTO_NO_VALIDO"
    );
    assert!(d.t.lock().unwrap().guardar.is_empty());
    let c = Doble {
        guardar: Ok(None),
        ..Doble::default()
    };
    assert_eq!(
        guardar_csv(&c, true, Some(&json!("a;b")), None),
        json!({ "ok": true, "datos": null })
    );
    assert!(c.t.lock().unwrap().escritos.is_empty());
}

#[test]
fn abrir_la_mesa_de_luz_sin_ventanas_aparte_lo_dice() {
    let r = abrir_mesa_luz(&Doble::default());
    assert_eq!(r["ok"], false);
    assert_eq!(r["codigo"], "NO_DISPONIBLE");
}
