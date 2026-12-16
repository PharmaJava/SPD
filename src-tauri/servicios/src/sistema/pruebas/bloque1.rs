//! Bloque 1: estado, primer uso, desbloquear, bloquear y recuperar (sistema.test.ts).

use super::*;
use crate::contexto::leer_auditoria;
use spd_dominio::auditoria::verificar_cadena;

#[test]
fn estado_antes_del_primer_uso_no_inicializado_bloqueado_sin_sesion() {
    let mut e = entorno();
    let s = e.s().estado();
    assert!(!s.inicializado && !s.desbloqueado && s.sesion.is_none());
    assert_eq!(s.version, "1.0.5");
    assert_eq!(s.espera_intento, 0.0);
    assert_eq!(s.modo_acceso, None);
    assert!(!s.acceso_sistema_disponible);
    assert_eq!(s.ruta_datos, e.ruta.display().to_string());
}

#[test]
fn estado_nunca_lanza_ni_con_una_carpeta_imposible() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("fichero"), "x").unwrap();
    let ruta = dir.path().join("fichero").join("dentro");
    let mut e = entorno_en(ruta, dir);
    assert!(!e.s().estado().inicializado);
}

#[test]
fn primer_uso_completo_clave_uri_base_desbloqueada_y_titular_con_sesion() {
    let mut e = entorno();
    let r = e.s().primer_uso(&primer_uso()).unwrap();
    let grupos: Vec<&str> = r.clave_recuperacion.split('-').collect();
    assert_eq!(grupos.len(), 14);
    assert!(grupos[..13].iter().all(|g| g.len() == 4) && grupos[13].len() == 2);
    assert!(
        r.uri_autenticador.starts_with("otpauth://totp/")
            && r.uri_autenticador.contains("&issuer=SPD")
    );
    let s = e.s().estado();
    assert!(s.inicializado && s.desbloqueado);
    let ses = s.sesion.unwrap();
    assert_eq!(
        (ses.rol, ses.iniciales.as_str()),
        (RolUsuario::Titular, "ME")
    );
    assert_eq!(
        e.s().obtener_farmacia().unwrap().nombre,
        "Farmacia Luz del Sur"
    );
    let m: Vec<(String, Option<String>, i64, bool)> = e
        .s()
        .listar_momentos()
        .unwrap()
        .into_iter()
        .map(|m| (m.nombre, m.hora, m.orden, m.activo))
        .collect();
    assert_eq!(
        m,
        vec![
            ("Desayuno".into(), Some("08:00".into()), 1, true),
            ("Comida".into(), Some("14:00".into()), 2, true),
            ("Cena".into(), Some("21:00".into()), 3, true),
            ("Acostarse".into(), None, 4, true),
        ]
    );
    assert!(e.existe("spd.db"));
}

#[test]
fn primer_uso_validaciones_y_si_falla_no_deja_nada_creado() {
    let mut e = entorno();
    type Parche = fn(&mut PrimerUso);
    let casos: Vec<(Parche, &str)> = vec![
        (|p| p.contrasena = Some("corta".into()), "CONTRASENA_DEBIL"),
        (|p| p.titular.pin = "12".into(), "PIN_INVALIDO"),
        (|p| p.titular.pin = "abcd".into(), "PIN_INVALIDO"),
        (|p| p.titular.nombre = " ".into(), "TITULAR_INVALIDO"),
        (
            |p| p.titular.iniciales = "ABCDEF".into(),
            "TITULAR_INVALIDO",
        ),
        (|p| p.momentos.clear(), "MOMENTOS_INVALIDOS"),
        (
            |p| {
                p.momentos = vec![
                    MomentoPrimerUso {
                        nombre: "Desayuno".into(),
                        hora: None,
                    },
                    MomentoPrimerUso {
                        nombre: "desayuno".into(),
                        hora: None,
                    },
                ]
            },
            "MOMENTOS_INVALIDOS",
        ),
        (
            |p| {
                p.momentos = vec![MomentoPrimerUso {
                    nombre: "Desayuno".into(),
                    hora: Some("25:00".into()),
                }]
            },
            "MOMENTOS_INVALIDOS",
        ),
        (|p| p.farmacia.nombre = String::new(), "FARMACIA_INVALIDA"),
        (
            |p| p.farmacia.email = Some("sin-arroba".into()),
            "FARMACIA_INVALIDA",
        ),
    ];
    for (parche, codigo) in casos {
        let mut p = primer_uso();
        parche(&mut p);
        mal(e.s().primer_uso(&p), codigo);
        assert!(!e.existe("spd.db"), "{codigo}");
    }
    assert!(!e.s().estado().inicializado);
}

#[test]
fn primer_uso_dos_veces_ya_inicializado() {
    let mut e = con_primer_uso();
    mal(e.s().primer_uso(&primer_uso()), "YA_INICIALIZADO");
}

#[test]
fn primer_uso_deja_la_auditoria_encadenada_y_valida() {
    let mut e = con_primer_uso();
    let s = e.s();
    let a = leer_auditoria(s.bd().unwrap()).unwrap();
    assert!(verificar_cadena(&a).ok);
    let l: Vec<String> = a
        .iter()
        .map(|x| format!("{}:{}", x.accion, x.entidad))
        .collect();
    assert_eq!(
        l,
        [
            "crear:farmacia",
            "crear:usuario",
            "crear:momentos_toma",
            "login:usuario"
        ]
    );
}

#[test]
fn nada_en_claro_en_los_ficheros() {
    let mut e = con_primer_uso();
    e.s()
        .crear_usuario(&NuevoUsuario {
            nombre: "Paciente-Falso-Urrutia".into(),
            iniciales: "PF".into(),
            rol: RolUsuario::Tecnico,
            num_colegiado: None,
            pin: "7777".into(),
        })
        .unwrap();
    e.s().bloqueo(Some("cierre del programa"), true).unwrap();
    for f in std::fs::read_dir(&e.ruta).unwrap() {
        let f = f.unwrap().path();
        if f.is_dir() {
            continue;
        }
        let b = std::fs::read(&f).unwrap();
        for secreto in [
            "Luz del Sur",
            "Etxeberria",
            "Vitoria",
            "Desayuno",
            "Urrutia",
            PASS,
            "SQLite format",
            "farmacia",
        ] {
            for bytes in [
                secreto.as_bytes().to_vec(),
                secreto.chars().map(|c| c as u8).collect(),
            ] {
                assert!(
                    !b.windows(bytes.len()).any(|w| w == bytes),
                    "{} contiene «{secreto}»",
                    f.display()
                );
            }
        }
    }
}

#[test]
fn cerrar_reabrir_y_desbloquear_estan_los_datos_sin_sesion_hasta_el_pin() {
    let mut e = con_primer_uso();
    e.reabrir();
    let antes = e.s().estado();
    assert!(antes.inicializado && !antes.desbloqueado && antes.sesion.is_none());
    mal(e.s().obtener_farmacia(), "BLOQUEADO");
    mal(e.s().listar_usuarios(), "BLOQUEADO");
    let d = e.s().desbloqueo(PASS).unwrap().estado;
    assert!(d.desbloqueado && d.sesion.is_none());
    assert_eq!(
        e.s().obtener_farmacia().unwrap().titular,
        "Marta Etxeberria"
    );
    let ini: Vec<String> = e
        .s()
        .listar_usuarios()
        .unwrap()
        .into_iter()
        .map(|u| u.iniciales)
        .collect();
    assert_eq!(ini, ["ME"]);
    assert_eq!(e.s().listar_momentos().unwrap().len(), 4);
}

#[test]
fn contrasena_incorrecta_y_espera_creciente_hasta_60() {
    let mut e = con_primer_uso();
    e.s().bloqueo(None, false).unwrap();
    for esperada in [1, 2, 4, 8, 16, 32, 60, 60] {
        mal(e.s().desbloqueo("equivocada"), "CONTRASENA_INCORRECTA");
        assert_eq!(e.s().estado().espera_intento, esperada as f64);
        e.avanzar_ms(esperada * 1000);
        assert_eq!(e.s().estado().espera_intento, 0.0);
    }
}

#[test]
fn durante_la_espera_ni_la_buena_entra_y_el_contador_se_reinicia() {
    let mut e = con_primer_uso();
    e.s().bloqueo(None, false).unwrap();
    mal(e.s().desbloqueo("mala-mala-mala"), "CONTRASENA_INCORRECTA");
    mal(e.s().desbloqueo(PASS), "ESPERA_ACTIVA");
    assert!(!e.s().estado().desbloqueado);
    e.avanzar_ms(1000);
    mal(e.s().desbloqueo("mala-mala-mala"), "CONTRASENA_INCORRECTA");
    e.avanzar_ms(2000);
    e.s().desbloqueo(PASS).unwrap();
    e.s().bloqueo(None, false).unwrap();
    mal(e.s().desbloqueo("mala-mala-mala"), "CONTRASENA_INCORRECTA");
    assert_eq!(e.s().estado().espera_intento, 1.0);
}

#[test]
fn desbloquear_sin_datos_creados() {
    let mut e = entorno();
    mal(e.s().desbloqueo(PASS), "NO_INICIALIZADO");
    mal(e.s().recuperacion("x", Some(PASS)), "NO_INICIALIZADO");
    // `undefined` y 42 no llegan: el despachador los rechaza (ARGUMENTOS). Una cadena vacía falla sin excepción.
    let mut f = con_primer_uso();
    f.s().bloqueo(None, false).unwrap();
    mal(f.s().desbloqueo(""), "CONTRASENA_INCORRECTA");
}

#[test]
fn bloquear_descarta_la_base_cierra_la_sesion_y_guarda() {
    let mut e = con_primer_uso();
    e.s()
        .guardar_ajustes(&AjustesParciales {
            bloqueo_minutos: Some(9.0),
            ..Default::default()
        })
        .unwrap();
    assert!(e.s().bd().is_ok());
    let b = e.s().bloqueo(None, false).unwrap();
    assert!(!b.desbloqueado && b.sesion.is_none());
    assert_eq!(
        mal(e.s().bd(), "BLOQUEADO").mensaje.contains("bloqueado"),
        true
    );
    assert!(e.sesion.is_none());
    mal(
        e.s().guardar_ajustes(&AjustesParciales {
            bloqueo_minutos: Some(3.0),
            ..Default::default()
        }),
        "BLOQUEADO",
    );
    e.s().bloqueo(None, false).unwrap(); // dos veces no es un error
    e.s().desbloqueo(PASS).unwrap();
    assert_eq!(e.s().leer_ajustes().unwrap().bloqueo_minutos, 9.0);
}

fn entorno_con_clave() -> (Entorno, String) {
    let mut e = entorno();
    let r = e.s().primer_uso(&primer_uso()).unwrap();
    (e, r.clave_recuperacion)
}

#[test]
fn recuperar_con_la_clave_contrasena_nueva_y_la_vieja_deja_de_valer() {
    let (mut e, clave) = entorno_con_clave();
    e.s().bloqueo(None, false).unwrap();
    let r = e
        .s()
        .recuperacion(
            &clave.to_lowercase().replace('-', " "),
            Some("mi-contraseña-nueva-1"),
        )
        .unwrap();
    assert!(r.estado.desbloqueado);
    assert_eq!(
        e.s().obtener_farmacia().unwrap().nombre,
        "Farmacia Luz del Sur"
    );
    e.s().bloqueo(None, false).unwrap();
    mal(e.s().desbloqueo(PASS), "CONTRASENA_INCORRECTA");
    e.avanzar_ms(5000);
    e.s().desbloqueo("mi-contraseña-nueva-1").unwrap();
    let a = leer_auditoria(e.s().bd().unwrap()).unwrap();
    assert!(a
        .iter()
        .any(|x| x.accion == "recuperar" && x.entidad == "sistema"));
}

#[test]
fn recuperar_con_una_errata_clave_invalida_y_sigue_bloqueado() {
    let (mut e, clave) = entorno_con_clave();
    e.s().bloqueo(None, false).unwrap();
    let mut c: Vec<char> = clave.chars().collect();
    let i = c.iter().position(|x| x.is_ascii_uppercase()).unwrap();
    c[i] = if c[i] == 'A' { 'B' } else { 'A' };
    let c: String = c.into_iter().collect();
    mal(
        e.s().recuperacion(&c, Some("mi-contraseña-nueva-1")),
        "CLAVE_RECUPERACION_INVALIDA",
    );
    mal(
        e.s()
            .recuperacion(&clave[..20], Some("mi-contraseña-nueva-1")),
        "CLAVE_RECUPERACION_INVALIDA",
    );
    assert!(!e.s().estado().desbloqueado);
    e.s().desbloqueo(PASS).unwrap();
}

#[test]
fn recuperar_con_la_clave_de_otra_farmacia_cuenta_como_fallo() {
    let mut a = con_primer_uso();
    let (_otra, ajena) = entorno_con_clave();
    a.s().bloqueo(None, false).unwrap();
    mal(
        a.s().recuperacion(&ajena, Some("mi-contraseña-nueva-1")),
        "CLAVE_RECUPERACION_INCORRECTA",
    );
    assert_eq!(a.s().estado().espera_intento, 1.0);
    assert!(!a.s().estado().desbloqueado);
}

#[test]
fn recuperar_con_contrasena_nueva_debil() {
    let (mut e, clave) = entorno_con_clave();
    e.s().bloqueo(None, false).unwrap();
    mal(e.s().recuperacion(&clave, Some("123")), "CONTRASENA_DEBIL");
}
