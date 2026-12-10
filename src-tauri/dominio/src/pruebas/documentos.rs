//! Traducción de `tests/documentos.test.ts`.
//!
//! Las plantillas se cargan con `include_str!` desde `plantillas/consentimientos/`. La prueba que lista el
//! directorio lo lee con `std::fs` (sólo en la prueba; el dominio no toca el disco).
//! Las dos pruebas que el TS genera en un bucle por plantilla son aquí una prueba por plantilla (12).

use std::collections::HashSet;

use serde_json::{json, Map, Value};

use crate::auditoria::sha256_hex;
use crate::documentos::*;

const PLANTILLAS: &[(&str, &str)] = &[
    (
        "autorizacion_terceros",
        include_str!("../../../../plantillas/consentimientos/autorizacion_terceros.md"),
    ),
    (
        "comunicacion_medico",
        include_str!("../../../../plantillas/consentimientos/comunicacion_medico.md"),
    ),
    (
        "consentimiento_spd",
        include_str!("../../../../plantillas/consentimientos/consentimiento_spd.md"),
    ),
    (
        "info_rgpd",
        include_str!("../../../../plantillas/consentimientos/info_rgpd.md"),
    ),
    (
        "recibi_devolucion",
        include_str!("../../../../plantillas/consentimientos/recibi_devolucion.md"),
    ),
    (
        "revocacion",
        include_str!("../../../../plantillas/consentimientos/revocacion.md"),
    ),
];

fn plantilla(codigo: &str) -> &'static str {
    PLANTILLAS
        .iter()
        .find(|(c, _)| *c == codigo)
        .map(|(_, t)| *t)
        .expect("plantilla")
}

/// Datos completos para cualquier plantilla.
fn completos() -> Map<String, Value> {
    VARIABLES_DOCUMENTO
        .iter()
        .map(|v| (v.to_string(), Value::String(format!("{v} ok"))))
        .collect()
}

fn datos(v: Value) -> Map<String, Value> {
    v.as_object().cloned().expect("objeto")
}

fn s(xs: &[&str]) -> Vec<String> {
    xs.iter().map(|x| x.to_string()).collect()
}

fn contiene_borrador(t: &str) -> bool {
    t.to_lowercase().contains("borrador")
}

#[test]
fn el_repo_tiene_las_6_plantillas_esperadas() {
    let dir =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../plantillas/consentimientos");
    let mut ficheros: Vec<String> = std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|f| f.ends_with(".md"))
        .collect();
    ficheros.sort();
    assert_eq!(
        ficheros,
        s(&[
            "autorizacion_terceros.md",
            "comunicacion_medico.md",
            "consentimiento_spd.md",
            "info_rgpd.md",
            "recibi_devolucion.md",
            "revocacion.md",
        ])
    );
    let incluidas: Vec<String> = PLANTILLAS.iter().map(|(c, _)| format!("{c}.md")).collect();
    assert_eq!(
        incluidas, ficheros,
        "las plantillas incluidas en la prueba son las del repo"
    );
}

fn variables_declaradas(codigo: &str) {
    let desconocidas: Vec<String> = variables_de(plantilla(codigo))
        .into_iter()
        .filter(|v| !VARIABLES_DOCUMENTO.contains(&v.as_str()))
        .collect();
    assert_eq!(
        desconocidas,
        Vec::<String>::new(),
        "variable no prevista: añádela a VARIABLES_DOCUMENTO y rellénala al imprimir"
    );
}

fn completa_sin_borrador(codigo: &str) {
    let texto = plantilla(codigo);
    let r = renderizar_documento(texto, &completos());
    assert_eq!(r.faltan, Vec::<String>::new());
    assert!(!r.texto.contains('⟦'));
    assert!(!r.texto.contains("{{"));
    assert!(
        !r.texto.contains("<!--"),
        "los comentarios de la plantilla no se imprimen"
    );
    assert!(
        !contiene_borrador(&r.texto),
        "el documento impreso no lleva marca de borrador"
    );
    assert!(
        serde_json::to_value(&r)
            .unwrap()
            .get("esBorrador")
            .is_none(),
        "ya no existe la marca de borrador"
    );
    assert!(
        !contiene_borrador(texto),
        "la plantilla ya no trae el comentario BORRADOR"
    );
}

macro_rules! pruebas_por_plantilla {
    ($($codigo:literal => $vars:ident, $completa:ident;)*) => {$(
        #[test]
        fn $vars() { variables_declaradas($codigo); }
        #[test]
        fn $completa() { completa_sin_borrador($codigo); }
    )*};
}

pruebas_por_plantilla! {
    "autorizacion_terceros" => plantilla_autorizacion_terceros_variables_declaradas, plantilla_autorizacion_terceros_completa_sin_borrador;
    "comunicacion_medico" => plantilla_comunicacion_medico_variables_declaradas, plantilla_comunicacion_medico_completa_sin_borrador;
    "consentimiento_spd" => plantilla_consentimiento_spd_variables_declaradas, plantilla_consentimiento_spd_completa_sin_borrador;
    "info_rgpd" => plantilla_info_rgpd_variables_declaradas, plantilla_info_rgpd_completa_sin_borrador;
    "recibi_devolucion" => plantilla_recibi_devolucion_variables_declaradas, plantilla_recibi_devolucion_completa_sin_borrador;
    "revocacion" => plantilla_revocacion_variables_declaradas, plantilla_revocacion_completa_sin_borrador;
}

#[test]
fn variables_de_distintas_en_orden_y_sin_repetir() {
    assert_eq!(
        variables_de("{{a.b}} y {{ c }} y {{a.b}}"),
        s(&["a.b", "c"])
    );
    assert_eq!(variables_de("nada"), Vec::<String>::new());
}

#[test]
fn variables_de_ignora_las_variables_de_dentro_de_un_comentario() {
    assert_eq!(
        variables_de("<!-- {{oculta}} -->\n{{visible}}"),
        s(&["visible"])
    );
}

#[test]
fn variable_sin_valor_marcador_entra_en_faltan_y_bloquea_el_definitivo() {
    let r = renderizar_documento("Hola {{paciente.nombre_completo}}.", &Map::new());
    assert_eq!(r.texto, "Hola ⟦paciente.nombre_completo⟧.");
    assert_eq!(r.faltan, s(&["paciente.nombre_completo"]));
    assert!(!r.imprimible_definitivo);
}

#[test]
fn valor_vacio_en_blanco_null_o_undefined_cuenta_como_falta() {
    // `d: undefined` del TS = clave ausente.
    let r = renderizar_documento(
        "{{a}} {{b}} {{c}} {{d}}",
        &datos(json!({"a": "", "b": "   ", "c": null})),
    );
    assert_eq!(r.faltan, s(&["a", "b", "c", "d"]));
}

#[test]
fn el_numero_0_es_un_valor_no_una_falta() {
    let r = renderizar_documento(
        "v{{documento.version}}",
        &datos(json!({"documento.version": 0})),
    );
    assert_eq!(r.texto, "v0");
    assert_eq!(r.faltan, Vec::<String>::new());
}

#[test]
fn una_variable_repetida_y_ausente_aparece_una_sola_vez_en_faltan() {
    let r = renderizar_documento("{{x}} {{x}}", &Map::new());
    assert_eq!(r.faltan, s(&["x"]));
    assert_eq!(r.texto, "⟦x⟧ ⟦x⟧");
}

#[test]
fn una_clave_heredada_del_prototipo_no_cuenta_como_dato() {
    let r = renderizar_documento("{{constructor}}", &Map::new());
    assert_eq!(r.faltan, s(&["constructor"]));
}

#[test]
fn inyeccion_dentro_de_un_valor_se_neutraliza_y_no_se_reevalua() {
    let r = renderizar_documento(
        "Paciente: {{a}} / DNI: {{b}}",
        &datos(json!({"a": "{{b}}", "b": "12345678Z"})),
    );
    assert!(!r.texto.contains("{{"));
    assert!(!r.texto.contains("}}"));
    assert_eq!(r.texto, "Paciente: { {b} } / DNI: 12345678Z");
    assert!(r.avisos.iter().any(|a| a.contains("neutralizado")));
    assert_eq!(r.faltan, Vec::<String>::new());
}

#[test]
fn inyeccion_de_un_valor_que_apunta_a_una_variable_inexistente_no_genera_faltas() {
    let r = renderizar_documento("{{a}}", &datos(json!({"a": "{{secreto}}"})));
    assert_eq!(r.faltan, Vec::<String>::new());
    assert!(!r.texto.contains("{{secreto}}"));
}

#[test]
fn saltos_de_linea_en_un_valor_se_neutralizan() {
    let r = renderizar_documento(
        "Nombre: {{a}}",
        &datos(json!({"a": "Ana\n# Título falso\r\n\nresto"})),
    );
    assert!(!r.texto.contains('\n'));
    assert_eq!(r.texto, "Nombre: Ana # Título falso resto");
    assert!(r.avisos.iter().any(|a| a.contains("saltos de línea")));
}

#[test]
fn las_variables_de_tabla_conservan_sus_lineas_pero_tambien_se_neutralizan() {
    let r = renderizar_documento(
        "{{tabla_envases_devueltos}}",
        &datos(json!({"tabla_envases_devueltos": "| a | b |\n| 1 | {{x}} |"})),
    );
    assert_eq!(r.texto, "| a | b |\n| 1 | { {x} } |");
}

#[test]
fn longitud_un_valor_de_mas_de_300_caracteres_se_recorta_y_se_avisa() {
    let largo = "x".repeat(LIMITE_VALOR + 50);
    let r = renderizar_documento("{{a}}", &datos(json!({"a": largo})));
    assert_eq!(r.texto.encode_utf16().count(), LIMITE_VALOR);
    assert!(r.avisos.iter().any(|a| a.contains("recortado")));
    let justo = renderizar_documento("{{a}}", &datos(json!({"a": "y".repeat(LIMITE_VALOR)})));
    assert_eq!(justo.texto.encode_utf16().count(), LIMITE_VALOR);
    assert_eq!(justo.avisos, Vec::<String>::new());
}

#[test]
fn el_valor_se_inserta_tal_cual_en_markdown() {
    let r = renderizar_documento("{{a}}", &datos(json!({"a": "Ana *María* <b>x</b> & co"})));
    assert_eq!(r.texto, "Ana *María* <b>x</b> & co");
}

#[test]
fn un_comentario_de_la_plantilla_no_se_imprime_y_ya_no_marca_nada() {
    let r = renderizar_documento("<!-- BORRADOR v1 — revisar -->\n# Título", &Map::new());
    assert_eq!(r.texto, "# Título");
    assert!(serde_json::to_value(&r)
        .unwrap()
        .get("esBorrador")
        .is_none());
    assert!(r.imprimible_definitivo);
}

#[test]
fn comentario_cualquiera_se_quita_y_el_texto_es_el_mismo() {
    let r = renderizar_documento("<!-- nota interna -->\n# Título", &Map::new());
    assert_eq!(r.texto, "# Título");
}

#[test]
fn sin_comentarios_definitivo_si_no_falta_nada() {
    let r = renderizar_documento("Hola {{a}}", &datos(json!({"a": "mundo"})));
    assert!(r.imprimible_definitivo);
}

#[test]
fn el_hash_es_sha256_hex_del_texto_resultante_y_es_estable() {
    let d = datos(json!({"a": "mundo"}));
    let r1 = renderizar_documento("Hola {{a}}", &d);
    let r2 = renderizar_documento("Hola {{a}}", &d.clone());
    assert_eq!(r1.hash, r2.hash);
    assert_eq!(r1.hash, sha256_hex("Hola mundo"));
    assert_eq!(r1.hash.len(), 64);
    assert!(r1
        .hash
        .bytes()
        .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c)));
}

#[test]
fn un_valor_distinto_da_un_hash_distinto_el_comentario_no_entra_en_el_hash() {
    let a = renderizar_documento("<!-- BORRADOR -->\nHola {{a}}", &datos(json!({"a": "uno"})));
    let b = renderizar_documento("<!-- BORRADOR -->\nHola {{a}}", &datos(json!({"a": "dos"})));
    let c = renderizar_documento("Hola {{a}}", &datos(json!({"a": "uno"})));
    assert_ne!(a.hash, b.hash);
    assert_eq!(a.hash, c.hash);
}

#[test]
fn revocacion_motivo_es_opcional_y_vacio_se_imprime_no_indicado_sin_bloquear() {
    let mut d = completos();
    d.insert("motivo".into(), json!(""));
    let r = renderizar_documento(plantilla("revocacion"), &d);
    assert_eq!(r.faltan, Vec::<String>::new());
    assert!(r.texto.contains("Motivo (opcional): no indicado"));
}

#[test]
fn consentimiento_spd_con_datos_incompletos_faltan_lo_que_falta_y_no_es_definitivo() {
    let mut d = completos();
    d.remove("paciente.dni_nie");
    d.insert("firmante.nombre".into(), json!(""));
    let r = renderizar_documento(plantilla("consentimiento_spd"), &d);
    let mut faltan = r.faltan.clone();
    faltan.sort();
    assert_eq!(faltan, s(&["firmante.nombre", "paciente.dni_nie"]));
    assert!(!r.imprimible_definitivo);
    assert!(r.texto.contains("⟦paciente.dni_nie⟧"));
}

#[test]
fn info_rgpd_los_a_completar_de_la_plantilla_impiden_el_definitivo() {
    let r = renderizar_documento(plantilla("info_rgpd"), &completos());
    assert_eq!(r.faltan, Vec::<String>::new());
    assert!(r.sin_completar.len() >= 2);
    assert!(!r.imprimible_definitivo);
}

#[test]
fn una_plantilla_sin_a_completar_y_con_datos_completos_si_es_definitiva() {
    let r = renderizar_documento(plantilla("comunicacion_medico"), &completos());
    assert!(r.imprimible_definitivo);
    assert!(!contiene_borrador(&r.texto));
}

// ── estadoConsentimientos ────────────────────────────────────────────────

fn vigentes() -> Vec<PlantillaVigente> {
    vec![
        PlantillaVigente {
            codigo: "consentimiento_spd".into(),
            version: 2.0,
        },
        PlantillaVigente {
            codigo: "info_rgpd".into(),
            version: 1.0,
        },
    ]
}

fn f(codigo: &str, version: f64) -> ConsentimientoFirmado {
    ConsentimientoFirmado {
        codigo: codigo.into(),
        version,
        revocado_en: None,
        origen: None,
    }
}

fn rev(codigo: &str, version: f64, en: &str) -> ConsentimientoFirmado {
    ConsentimientoFirmado {
        revocado_en: Some(en.into()),
        ..f(codigo, version)
    }
}

fn con_origen(codigo: &str, version: f64, origen: OrigenDocumento) -> ConsentimientoFirmado {
    ConsentimientoFirmado {
        origen: Some(origen),
        ..f(codigo, version)
    }
}

fn estado(firmados: &[ConsentimientoFirmado], requeridos: &[&str]) -> EstadoConsentimientos {
    estado_consentimientos(
        firmados,
        &vigentes(),
        &s(requeridos),
        &OpcionesEstadoConsentimientos::default(),
    )
}

fn exigir(x: Option<bool>) -> OpcionesEstadoConsentimientos {
    OpcionesEstadoConsentimientos { exigir: x }
}

#[test]
fn estado_todo_firmado_en_la_version_vigente_completo() {
    let e = estado(
        &[f("consentimiento_spd", 2.0), f("info_rgpd", 1.0)], // revocadoEn: null = None
        &["consentimiento_spd", "info_rgpd"],
    );
    assert_eq!(
        e,
        EstadoConsentimientos {
            completo: true,
            faltan: vec![],
            desactualizados: vec![],
            revocados: vec![],
            gestionados: vec![],
            exigido: true
        }
    );
}

#[test]
fn estado_nunca_firmado_falta_y_sin_consentimiento_spd_no_esta_completo() {
    let e = estado(&[], REQUERIDOS_PARA_VALIDAR_SPD);
    assert!(!e.completo);
    assert_eq!(e.faltan, s(&["consentimiento_spd", "info_rgpd"]));
}

#[test]
fn estado_version_vieja_desactualizado() {
    let e = estado(&[f("consentimiento_spd", 1.0)], &["consentimiento_spd"]);
    assert!(!e.completo);
    assert_eq!(e.desactualizados, s(&["consentimiento_spd"]));
    assert_eq!(e.faltan, Vec::<String>::new());
}

#[test]
fn estado_revocado_no_cuenta_como_falta_ni_como_desactualizado() {
    let e = estado(
        &[rev("consentimiento_spd", 2.0, "2026-10-01")],
        &["consentimiento_spd"],
    );
    assert!(!e.completo);
    assert_eq!(e.revocados, s(&["consentimiento_spd"]));
    assert_eq!(e.faltan, Vec::<String>::new());
    assert_eq!(e.desactualizados, Vec::<String>::new());
}

#[test]
fn estado_revoco_la_vieja_y_firmo_la_nueva_completo() {
    let e = estado(
        &[
            rev("consentimiento_spd", 1.0, "2026-05-01"),
            f("consentimiento_spd", 2.0),
        ],
        &["consentimiento_spd"],
    );
    assert!(e.completo);
}

#[test]
fn estado_revoco_la_version_mas_reciente_aunque_quede_una_anterior_sin_revocar() {
    let e = estado(
        &[
            f("consentimiento_spd", 1.0),
            rev("consentimiento_spd", 2.0, "2026-10-02"),
        ],
        &["consentimiento_spd"],
    );
    assert_eq!(e.revocados, s(&["consentimiento_spd"]));
    assert!(!e.completo);
}

#[test]
fn estado_revocacion_con_cadena_vacia_no_cuenta_como_revocado() {
    let e = estado(&[rev("info_rgpd", 1.0, "")], &["info_rgpd"]);
    assert!(e.completo);
}

#[test]
fn estado_firmado_en_una_version_posterior_a_la_vigente_no_se_marca_desactualizado() {
    let e = estado(&[f("info_rgpd", 3.0)], &["info_rgpd"]);
    assert!(e.completo);
}

#[test]
fn estado_solo_se_evaluan_los_requeridos() {
    let e = estado(&[rev("comunicacion_medico", 1.0, "2026-01-01")], &[]);
    assert!(e.completo);
}

#[test]
fn estado_requerido_firmado_pero_sin_plantilla_vigente_conocida_falta() {
    let e = estado(&[f("otro", 1.0)], &["otro"]);
    assert_eq!(e.faltan, s(&["otro"]));
    assert!(!e.completo);
}

#[test]
fn requeridos_para_validar_spd_incluye_siempre_consentimiento_spd() {
    assert!(REQUERIDOS_PARA_VALIDAR_SPD.contains(&"consentimiento_spd"));
}

// ── Consentimientos opcionales y «gestionado sin firma individual» ──────────────

#[test]
fn estado_por_defecto_se_exige_solo_exigir_false_lo_relaja() {
    let req = s(&["info_rgpd"]);
    assert!(estado(&[], &["info_rgpd"]).exigido);
    assert!(estado_consentimientos(&[], &vigentes(), &req, &exigir(None)).exigido);
    assert!(estado_consentimientos(&[], &vigentes(), &req, &exigir(Some(true))).exigido);
    let e = estado_consentimientos(&[], &vigentes(), &req, &exigir(Some(false)));
    assert!(!e.exigido);
    assert!(
        !e.completo,
        "lo pendiente se sigue viendo como pendiente (informativo)"
    );
    assert_eq!(e.faltan, s(&["info_rgpd"]));
}

#[test]
fn consentimientos_bloquean_solo_si_hay_algo_pendiente_y_se_exige() {
    let req = s(&["info_rgpd"]);
    assert!(consentimientos_bloquean(&estado(&[], &["info_rgpd"])));
    assert!(!consentimientos_bloquean(&estado_consentimientos(
        &[],
        &vigentes(),
        &req,
        &exigir(Some(false))
    )));
    assert!(!consentimientos_bloquean(&estado(
        &[f("info_rgpd", 1.0)],
        &["info_rgpd"]
    )));
    // un estado antiguo sin el campo `exigido` se trata como exigido
    let antiguo: EstadoConsentimientos = serde_json::from_value(
        json!({"completo": false, "faltan": ["x"], "desactualizados": [], "revocados": [], "gestionados": []}),
    )
    .unwrap();
    assert!(consentimientos_bloquean(&antiguo));
}

#[test]
fn estado_gestionado_sin_firma_cuenta_como_vigente_y_se_distingue_de_una_firma_real() {
    let e = estado(
        &[
            con_origen(
                "consentimiento_spd",
                2.0,
                OrigenDocumento::GestionadoSinFirma,
            ),
            con_origen("info_rgpd", 1.0, OrigenDocumento::Firma),
        ],
        &["consentimiento_spd", "info_rgpd"],
    );
    assert!(e.completo);
    assert_eq!(e.gestionados, s(&["consentimiento_spd"]));
}

#[test]
fn estado_gestionado_mas_firma_real_vigente_es_firma() {
    let e = estado(
        &[
            con_origen("info_rgpd", 1.0, OrigenDocumento::GestionadoSinFirma),
            con_origen("info_rgpd", 1.0, OrigenDocumento::Firma),
        ],
        &["info_rgpd"],
    );
    assert_eq!(e.gestionados, Vec::<String>::new());
}

#[test]
fn estado_un_gestionado_revocado_deja_de_valer_como_una_firma() {
    let g = ConsentimientoFirmado {
        revocado_en: Some("2026-11-01".into()),
        ..con_origen("info_rgpd", 1.0, OrigenDocumento::GestionadoSinFirma)
    };
    let e = estado(&[g], &["info_rgpd"]);
    assert!(!e.completo);
    assert_eq!(e.revocados, s(&["info_rgpd"]));
    assert_eq!(e.gestionados, Vec::<String>::new());
}

#[test]
fn estado_un_gestionado_de_una_version_vieja_esta_desactualizado() {
    let e = estado(
        &[con_origen(
            "consentimiento_spd",
            1.0,
            OrigenDocumento::GestionadoSinFirma,
        )],
        &["consentimiento_spd"],
    );
    assert_eq!(e.desactualizados, s(&["consentimiento_spd"]));
    assert_eq!(e.gestionados, Vec::<String>::new());
}

#[test]
fn gestionables_sin_firma_solo_consentimiento_e_informacion() {
    let mut g: Vec<&str> = GESTIONABLES_SIN_FIRMA.to_vec();
    g.sort();
    assert_eq!(
        g,
        vec!["comunicacion_medico", "consentimiento_spd", "info_rgpd"]
    );
    for c in ["recibi_devolucion", "revocacion", "autorizacion_terceros"] {
        assert!(!GESTIONABLES_SIN_FIRMA.contains(&c), "{c}");
    }
    for c in REQUERIDOS_PARA_VALIDAR_SPD {
        assert!(
            GESTIONABLES_SIN_FIRMA.contains(c),
            "los obligatorios para validar son gestionables"
        );
    }
}

#[test]
fn texto_gestionado_sin_firma_dice_que_no_hay_firma_con_motivo_quien_y_cuando() {
    use crate::documentos_gestion::DatosGestionadoSinFirma;
    let t = texto_gestionado_sin_firma(&DatosGestionadoSinFirma {
        titulo: "Consentimiento informado SPD".into(),
        version: 2.0,
        motivo: "Consentimiento recogido por el centro".into(),
        usuario: "Ana Titular".into(),
        fecha: "03/11/2026".into(),
        centro: Some("Residencia Sol".into()),
    });
    assert!(t.starts_with("GESTIONADO SIN FIRMA INDIVIDUAL"));
    assert!(t.contains("Consentimiento informado SPD (versión 2)"));
    assert!(t.contains("Residencia Sol"));
    assert!(t.contains("Consentimiento recogido por el centro"));
    assert!(t.contains("Ana Titular el 03/11/2026"));
    assert!(t.contains("No consta firma del paciente"));
    // doesNotMatch(/\bfirmado por\b|\bfdo\b/i)
    let palabras: HashSet<String> = t
        .to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .map(String::from)
        .collect();
    assert!(!palabras.contains("fdo"));
    assert!(!t.to_lowercase().contains("firmado por"));
    assert!(
        !t.contains("Residencia Sol.\nResidencia"),
        "el centro sólo sale una vez"
    );
    // sin centro no deja una línea vacía ni «null»
    let s = texto_gestionado_sin_firma(&DatosGestionadoSinFirma {
        titulo: "X".into(),
        version: 1.0,
        motivo: "motivo largo".into(),
        usuario: "U".into(),
        fecha: "01/01/2026".into(),
        centro: None,
    });
    assert!(!s.contains("null") && !s.contains("undefined") && !s.contains("\n\n"));
}

// ── Compatibilidad con el TS (no está en el .test.ts: resultado calculado con Node) ──
#[test]
fn renderizado_identico_al_del_ts() {
    let r = renderizar_documento(
        "<!-- x -->\nHola {{ a }} y {{b}} {{{c}}} [A completar algo",
        &datos(json!({"a": "Ana\u{a0}\n  López", "b": 2.5})),
    );
    assert_eq!(
        r.texto,
        "Hola Ana\u{a0}   López y 2.5 {⟦c⟧} [A completar algo"
    );
    assert_eq!(
        r.hash,
        "df4e22155cb1d10a7bb97b54fa91a2a23bf9add1b946e210c054c4b625b2f453"
    );
    assert_eq!(r.faltan, s(&["c"]));
    assert_eq!(r.sin_completar, s(&["[A completar algo…"]));
    assert_eq!(
        r.avisos,
        s(&["«a»: se han quitado saltos de línea del valor."])
    );
    assert!(!r.imprimible_definitivo);
}
