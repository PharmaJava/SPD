//! Bloque 5: contraseña de arranque, copias y restauración (sistema.test.ts, copias-restauracion.test.ts).

use super::bloque2::nuevo;
use super::bloque3::{aj, entrar_como};
use super::*;
use crate::contexto::sello_auditoria;
use crate::protector::doble::ProtectorDoble;
use serde_json::json;
use std::sync::Arc;

fn con_carpeta() -> (Entorno, PathBuf) {
    let mut e = con_primer_uso();
    let c = e.ruta.join("mis-copias");
    std::fs::create_dir_all(&c).unwrap();
    e.s()
        .guardar_ajustes(&aj(json!({"carpetaCopias": c.display().to_string()})))
        .unwrap();
    (e, c)
}

fn nombres(e: &mut Entorno) -> Vec<String> {
    let mut v: Vec<String> = e
        .s()
        .listar_usuarios()
        .unwrap()
        .into_iter()
        .map(|u| u.nombre)
        .collect();
    v.sort();
    v
}

fn usuario(e: &mut Entorno, n: &str) {
    e.s()
        .crear_usuario(&nuevo(n, "XX", RolUsuario::Tecnico, "1111"))
        .unwrap();
}

#[test]
fn cambiar_contrasena_solo_titular_con_la_actual_y_vale_tras_reabrir() {
    let mut e = con_primer_uso();
    mal(
        e.s()
            .cambiar_contrasena("no-es-esta-1", "nueva-contraseña-2"),
        "CONTRASENA_INCORRECTA",
    );
    e.avanzar_ms(2000);
    mal(e.s().cambiar_contrasena(PASS, "corta"), "CONTRASENA_DEBIL");
    e.s()
        .cambiar_contrasena(PASS, "nueva-contraseña-2")
        .unwrap();
    e.reabrir();
    mal(e.s().desbloqueo(PASS), "CONTRASENA_INCORRECTA");
    e.avanzar_ms(2000);
    e.s().desbloqueo("nueva-contraseña-2").unwrap();
    assert_eq!(
        e.s().obtener_farmacia().unwrap().nombre,
        "Farmacia Luz del Sur"
    );
}

#[test]
fn cambiar_contrasena_sin_sesion_o_sin_ser_titular() {
    let mut e = con_primer_uso();
    entrar_como(&mut e, RolUsuario::Farmaceutico);
    mal(
        e.s().cambiar_contrasena(PASS, "nueva-contraseña-2"),
        "SIN_PERMISO",
    );
    e.s().cerrar_sesion().unwrap();
    mal(
        e.s().cambiar_contrasena(PASS, "nueva-contraseña-2"),
        "SIN_SESION",
    );
    e.s().bloqueo(None, false).unwrap();
    mal(
        e.s().cambiar_contrasena(PASS, "nueva-contraseña-2"),
        "BLOQUEADO",
    );
}

#[test]
fn copias_sin_carpeta_atrasada_y_crear_copia_lo_explica() {
    let mut e = con_primer_uso();
    let est = e.s().estado_copias().unwrap();
    assert_eq!(
        (est.ultima, est.atrasada, est.carpeta, est.total),
        (None, true, None, 0)
    );
    mal(e.s().crear_copia(), "SIN_CARPETA_COPIAS");
}

#[test]
fn copia_con_carpeta_abre_con_la_contrasena_trae_los_datos_y_nada_en_claro() {
    let (mut e, c) = con_carpeta();
    let ruta = e.s().crear_copia().unwrap().ruta;
    assert_eq!(
        ruta,
        c.join("spd-20261102-090000.datos").display().to_string()
    );
    let est = e.s().estado_copias().unwrap();
    assert_eq!(est.total, 1);
    assert!(!est.atrasada);
    assert_eq!(est.ultima.as_deref(), Some("2026-11-02T09:00:00.000Z"));
    // La copia trae la envoltura de la clave y la base: se abre con la contraseña.
    let b = std::fs::read(&ruta).unwrap();
    let cont = crate::copias::leer_copia(&b).unwrap();
    let llave = crate::llave::Llave::leer(cont.llave.as_ref().unwrap()).unwrap();
    let k = crate::llave::abrir_con_contrasena(&llave, PASS).unwrap();
    let tmp = e.ruta.join("abrir.db");
    std::fs::write(&tmp, &cont.bd).unwrap();
    let bd = crate::bd::Bd::abrir(&tmp, &k).unwrap();
    let n: String = bd
        .query_row("SELECT nombre FROM farmacia WHERE id = 1", [], |f| f.get(0))
        .unwrap();
    assert_eq!(n, "Farmacia Luz del Sur");
    let cc: String = bd
        .query_row(
            "SELECT valor FROM ajuste WHERE clave = 'carpeta_copias'",
            [],
            |f| f.get(0),
        )
        .unwrap();
    assert_eq!(cc, c.display().to_string());
    let l = e
        .s()
        .listar_auditoria(&FiltroAuditoria {
            entidad: Some("copia".into()),
            ..Default::default()
        })
        .unwrap();
    assert_eq!(l.len(), 1);
    for s in ["Luz del Sur", "Etxeberria", PASS] {
        assert!(!b.windows(s.len()).any(|w| w == s.as_bytes()), "{s}");
    }
}

#[test]
fn copias_aviso_de_atrasada_y_rotacion() {
    let (mut e, c) = con_carpeta();
    for _ in 0..20 {
        e.s().crear_copia().unwrap();
        e.avanzar_ms(24 * 3600 * 1000);
    }
    let l = std::fs::read_dir(&c)
        .unwrap()
        .filter(|f| {
            f.as_ref()
                .unwrap()
                .file_name()
                .to_string_lossy()
                .ends_with(".datos")
        })
        .count();
    assert!((7..20).contains(&l), "quedan {l}");
    assert!(!e.s().estado_copias().unwrap().atrasada);
    // La última copia es de hace 1 día: a los 30 justos todavía no está atrasada; un instante después, sí.
    e.avanzar_ms(29 * 24 * 3600 * 1000);
    assert!(!e.s().estado_copias().unwrap().atrasada);
    e.avanzar_ms(1);
    assert!(e.s().estado_copias().unwrap().atrasada);
}

#[test]
fn copias_el_tecnico_no_puede_y_la_automatica_no_pide_sesion() {
    let (mut e, _c) = con_carpeta();
    entrar_como(&mut e, RolUsuario::Tecnico);
    mal(e.s().crear_copia(), "SIN_PERMISO");
    e.s().cerrar_sesion().unwrap();
    mal(e.s().crear_copia(), "SIN_SESION");
    let r = e.s().crear_copia_automatica().unwrap();
    assert!(std::path::Path::new(&r.ruta).exists());
    e.s().bloqueo(None, false).unwrap();
    mal(e.s().crear_copia_automatica(), "BLOQUEADO");
    mal(e.s().estado_copias(), "BLOQUEADO");
}

#[test]
fn copias_carpeta_imposible_se_rechaza_al_guardar() {
    let mut e = con_primer_uso();
    std::fs::write(e.ruta.join("archivo"), "x").unwrap();
    for c in [
        e.ruta.join("archivo").join("dentro"),
        e.ruta.join("archivo"),
        e.ruta.join("no-existe"),
        PathBuf::from("relativa/copias"),
    ] {
        mal(
            e.s()
                .guardar_ajustes(&aj(json!({"carpetaCopias": c.display().to_string()}))),
            "AJUSTE_INVALIDO",
        );
    }
    assert_eq!(e.s().leer_ajustes().unwrap().carpeta_copias, None);
    mal(e.s().crear_copia(), "SIN_CARPETA_COPIAS");
}

#[test]
fn copia_manual_ficha_con_version_esquema_y_motivo() {
    let (mut e, _c) = con_carpeta();
    e.s().crear_copia().unwrap();
    let l = e.s().listar_copias().unwrap();
    assert_eq!(l.len(), 1);
    assert_eq!(
        (
            l[0].origen,
            l[0].version_app.as_deref(),
            l[0].esquema,
            l[0].restaurable
        ),
        (
            OrigenCopia::Manual,
            Some("1.0.5"),
            Some(crate::bd::version_esquema()),
            true
        )
    );
    assert!(l[0].tamano > 1000 && l[0].motivo.is_some());
}

#[test]
fn restaurar_vuelve_a_la_copia_hace_copia_previa_audita_y_pide_pin() {
    let (mut e, _c) = con_carpeta();
    usuario(&mut e, "Ana");
    e.s().crear_copia().unwrap();
    let nombre = e.s().listar_copias().unwrap()[0].nombre.clone();
    e.avanzar_ms(60_000);
    usuario(&mut e, "Berta");
    e.avanzar_ms(60_000);
    let r = e.s().restaurar_copia(&nombre, PASS, None).unwrap();
    assert!(r.aviso.contains("perdido"));
    assert!(r.entradas_auditoria_perdidas > 0);
    mal(e.s().crear_copia(), "SIN_SESION");
    assert_eq!(nombres(&mut e), ["Ana", "Marta Etxeberria"]);
    e.s().iniciar_sesion(1.0, Some(PIN)).unwrap();
    let previa = e
        .s()
        .listar_copias()
        .unwrap()
        .into_iter()
        .find(|c| c.nombre == r.copia_previa)
        .unwrap();
    assert_eq!(previa.origen, OrigenCopia::AntesRestaurar);
    e.avanzar_ms(60_000);
    e.s().restaurar_copia(&previa.nombre, PASS, None).unwrap();
    assert_eq!(nombres(&mut e), ["Ana", "Berta", "Marta Etxeberria"]);
    e.s().iniciar_sesion(1.0, Some(PIN)).unwrap();
    let aud = e
        .s()
        .listar_auditoria(&FiltroAuditoria {
            entidad: Some("copia".into()),
            limite: Some(20.0),
            ..Default::default()
        })
        .unwrap();
    assert!(aud.iter().any(|a| a.accion == "restaurar"));
    assert!(e.s().verificar_auditoria().unwrap().ok);
    // Sigue abriendo tras reabrir, sin aviso de copia antigua (la restauración es legítima).
    e.reabrir();
    assert!(e
        .s()
        .desbloqueo(PASS)
        .unwrap()
        .estado
        .aviso_seguridad
        .is_none());
}

#[test]
fn restaurar_solo_el_titular_y_con_la_contrasena() {
    let (mut e, _c) = con_carpeta();
    usuario(&mut e, "Ana");
    e.s().crear_copia().unwrap();
    let nombre = e.s().listar_copias().unwrap()[0].nombre.clone();
    usuario(&mut e, "Berta");
    mal(
        e.s().restaurar_copia(&nombre, "otra-contraseña", None),
        "CONTRASENA_INCORRECTA",
    );
    assert!(nombres(&mut e).contains(&"Berta".to_string()));
    e.s().cerrar_sesion().unwrap();
    let ana = e
        .s()
        .listar_usuarios()
        .unwrap()
        .into_iter()
        .find(|u| u.nombre == "Ana")
        .unwrap();
    e.s().iniciar_sesion(ana.id as f64, Some("1111")).unwrap();
    e.avanzar_ms(5000);
    mal(e.s().restaurar_copia(&nombre, PASS, None), "SIN_PERMISO");
    assert!(nombres(&mut e).contains(&"Berta".to_string()));
}

#[test]
fn restaurar_rechaza_rutas_inexistentes_vacias_basura_y_corruptas_sin_tocar_nada() {
    let (mut e, c) = con_carpeta();
    e.s().crear_copia().unwrap();
    for n in [
        "../datos/spd.db",
        "/etc/passwd",
        "spd-20261102-090000.datos/../../x",
        "spd.db",
        "",
    ] {
        mal(e.s().restaurar_copia(n, PASS, None), "COPIA_NO_ENCONTRADA");
    }
    assert!(crate::copias::ruta_de_copia(&c, "..\\x.datos").is_err());
    std::fs::write(c.join("spd-20250101-000000.datos"), "").unwrap();
    mal(
        e.s()
            .restaurar_copia("spd-20250101-000000.datos", PASS, None),
        "COPIA_VACIA",
    );
    std::fs::write(
        c.join("spd-20250102-000000.datos"),
        "esto no es una copia de SPD, ni de lejos, nada de nada",
    )
    .unwrap();
    mal(
        e.s()
            .restaurar_copia("spd-20250102-000000.datos", PASS, None),
        "COPIA_INVALIDA",
    );
    let buena = e
        .s()
        .listar_copias()
        .unwrap()
        .into_iter()
        .find(|x| x.origen == OrigenCopia::Manual)
        .unwrap()
        .nombre;
    let mut b = std::fs::read(c.join(&buena)).unwrap();
    let n = b.len();
    b[n - 5] ^= 0xff;
    std::fs::write(c.join("spd-20250103-000000.datos"), b).unwrap();
    mal(
        e.s()
            .restaurar_copia("spd-20250103-000000.datos", PASS, None),
        "FICHERO_CORRUPTO",
    );
    assert!(e.s().verificar_auditoria().unwrap().ok);
    assert_eq!(e.s().listar_usuarios().unwrap().len(), 1);
}

#[test]
fn restaurar_una_copia_de_antes_de_cambiar_la_contrasena() {
    let (mut e, _c) = con_carpeta();
    usuario(&mut e, "Ana");
    e.s().crear_copia().unwrap();
    let nombre = e.s().listar_copias().unwrap()[0].nombre.clone();
    let nueva = "mi-contraseña-NUEVA-9";
    e.s().cambiar_contrasena(PASS, nueva).unwrap();
    e.avanzar_ms(60_000);
    mal(
        e.s().restaurar_copia(&nombre, nueva, None),
        "CONTRASENA_COPIA",
    );
    mal(
        e.s().restaurar_copia(&nombre, nueva, Some("tampoco")),
        "CONTRASENA_COPIA",
    );
    e.s().restaurar_copia(&nombre, nueva, Some(PASS)).unwrap();
    // Tras restaurar manda la contraseña ACTUAL.
    e.s().bloqueo(None, false).unwrap();
    mal(e.s().desbloqueo(PASS), "CONTRASENA_INCORRECTA");
    e.avanzar_ms(600_000);
    e.s().desbloqueo(nueva).unwrap();
    assert!(nombres(&mut e).contains(&"Ana".to_string()));
}

#[test]
fn restaurar_con_la_clave_de_recuperacion_de_entonces() {
    let mut e = entorno();
    let clave = e.s().primer_uso(&primer_uso()).unwrap().clave_recuperacion;
    let c = e.ruta.join("mis-copias");
    std::fs::create_dir_all(&c).unwrap();
    e.s()
        .guardar_ajustes(&aj(json!({"carpetaCopias": c.display().to_string()})))
        .unwrap();
    e.s().crear_copia().unwrap();
    let nombre = e.s().listar_copias().unwrap()[0].nombre.clone();
    e.s()
        .cambiar_contrasena(PASS, "mi-contraseña-NUEVA-9")
        .unwrap();
    e.avanzar_ms(60_000);
    e.s()
        .restaurar_copia(&nombre, "mi-contraseña-NUEVA-9", Some(&clave))
        .unwrap();
}

#[test]
fn copia_previa_a_actualizar_funciona_bloqueado_y_sin_datos_es_none() {
    let mut vacio = entorno();
    assert!(vacio
        .s()
        .crear_copia_pre_actualizacion("1.2.3")
        .unwrap()
        .is_none());
    mal(
        vacio.s().crear_copia_pre_actualizacion("x"),
        "VERSION_INVALIDA",
    );
    let (mut e, _c) = con_carpeta();
    let r = e
        .s()
        .crear_copia_pre_actualizacion("1.2.3")
        .unwrap()
        .unwrap();
    assert!(r.ruta.contains("mis-copias"));
    e.s().bloqueo(None, false).unwrap();
    let r = e
        .s()
        .crear_copia_pre_actualizacion("1.2.4-beta.1")
        .unwrap()
        .unwrap();
    assert!(std::path::Path::new(&r.ruta).starts_with(e.ruta.join("copias")));
    e.s().desbloqueo(PASS).unwrap();
    e.s().iniciar_sesion(1.0, Some(PIN)).unwrap();
    let l = e.s().listar_copias().unwrap();
    assert_eq!(
        l.iter()
            .filter(|c| c.origen == OrigenCopia::AntesActualizar)
            .count(),
        2
    );
    assert!(l
        .iter()
        .any(|c| c.motivo.as_deref() == Some("Antes de actualizar a v1.2.4-beta.1")));
}

// ───────────────────────────── sin contraseña de arranque ─────────────────────────────

fn entorno_sistema(usuario: &str) -> Entorno {
    let mut e = entorno();
    let mut op = crate::almacen::OpcionesAlmacen::new(&e.ruta);
    op.kdf = KDF;
    op.sello = Some(Box::new(sello_auditoria));
    op.protector = Some(Arc::new(ProtectorDoble::new(usuario)));
    e.almacen = crate::almacen::Almacen::new(op);
    e
}

fn primer_uso_sin_contrasena() -> PrimerUso {
    let mut p = primer_uso();
    p.contrasena = None;
    p.sin_contrasena = Some(true);
    p.reconoce_riesgo_sin_contrasena = Some(true);
    p
}

#[test]
fn sin_contrasena_bloquear_cierra_la_sesion_y_desbloquear_con_sistema_abre() {
    let mut e = entorno_sistema("ana");
    e.s().primer_uso(&primer_uso_sin_contrasena()).unwrap();
    assert_eq!(e.s().estado().modo_acceso, Some(ModoAcceso::Sistema));
    let b = e.s().bloqueo(None, false).unwrap();
    assert!(
        b.desbloqueado && b.sesion.is_none(),
        "sin contraseña, bloquear sólo cierra la sesión"
    );
    e.s().bloqueo(Some("cierre del programa"), true).unwrap();
    let d = e.s().desbloqueo_sistema().unwrap().estado;
    assert!(d.desbloqueado);
    assert_eq!(d.espera_intento, 0.0);
}

#[test]
fn quitar_y_poner_la_contrasena_de_arranque_con_motivo_y_copia_previa() {
    let mut e = entorno_sistema("ana");
    e.s().primer_uso(&primer_uso()).unwrap();
    mal(
        e.s()
            .quitar_contrasena_arranque(PASS, Some("motivo suficiente"), false),
        "RIESGO_NO_RECONOCIDO",
    );
    mal(
        e.s().quitar_contrasena_arranque(PASS, Some("no"), true),
        "MOTIVO_OBLIGATORIO",
    );
    mal(
        e.s()
            .quitar_contrasena_arranque("otra-contraseña", Some("motivo suficiente"), true),
        "CONTRASENA_INCORRECTA",
    );
    e.avanzar_ms(2000);
    let s = e
        .s()
        .quitar_contrasena_arranque(PASS, Some("Equipo en sala cerrada"), true)
        .unwrap();
    assert_eq!(s.modo_acceso, Some(ModoAcceso::Sistema));
    assert!(
        std::fs::read_dir(e.ruta.join("copias")).unwrap().count() >= 1,
        "copia previa en la carpeta del programa"
    );
    mal(
        e.s()
            .quitar_contrasena_arranque(PASS, Some("otra vez más"), true),
        "YA_SIN_CONTRASENA",
    );
    mal(
        e.s().cambiar_contrasena(PASS, "nueva-contraseña-2"),
        "SIN_CONTRASENA",
    );
    e.avanzar_ms(1000);
    let r = e
        .s()
        .poner_contrasena_arranque("nueva-contraseña-2", Some("Vuelve a la sala común"))
        .unwrap();
    assert!(!r.clave_recuperacion.is_empty());
    assert_eq!(e.s().estado().modo_acceso, Some(ModoAcceso::Contrasena));
    mal(
        e.s()
            .poner_contrasena_arranque("nueva-contraseña-3", Some("otra vez más")),
        "YA_CON_CONTRASENA",
    );
    e.reabrir();
    e.s().desbloqueo("nueva-contraseña-2").unwrap();
}

#[test]
fn primer_uso_sin_contrasena_exige_reconocer_el_riesgo_y_almacen_disponible() {
    let mut e = entorno_sistema("ana");
    let mut p = primer_uso_sin_contrasena();
    p.reconoce_riesgo_sin_contrasena = None;
    mal(e.s().primer_uso(&p), "RIESGO_NO_RECONOCIDO");
    let mut p = primer_uso_sin_contrasena();
    p.contrasena = Some(PASS.into());
    mal(e.s().primer_uso(&p), "PRIMER_USO_INVALIDO");
    let mut sin = entorno();
    mal(
        sin.s().primer_uso(&primer_uso_sin_contrasena()),
        "PROTECTOR_NO_DISPONIBLE",
    );
    assert!(!sin.existe("spd.db"));
}
