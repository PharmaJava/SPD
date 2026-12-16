//! Bloque 2: usuarios, sesión y PIN (sistema.test.ts).

use super::*;
use crate::contexto::leer_auditoria;

pub fn nuevo(nombre: &str, iniciales: &str, rol: RolUsuario, pin: &str) -> NuevoUsuario {
    NuevoUsuario {
        nombre: nombre.into(),
        iniciales: iniciales.into(),
        rol,
        num_colegiado: None,
        pin: pin.into(),
    }
}

fn acciones(e: &mut Entorno, entidad: &str) -> Vec<(String, Option<String>)> {
    leer_auditoria(e.s().bd().unwrap())
        .unwrap()
        .into_iter()
        .filter(|x| x.entidad == entidad)
        .map(|x| (x.accion, x.entidad_id))
        .collect()
}

#[test]
fn listar_usuarios_solo_activos_y_sin_hashes() {
    let mut e = con_primer_uso();
    e.s()
        .crear_usuario(&nuevo("Luis", "lu", RolUsuario::Tecnico, "1111"))
        .unwrap();
    let l = e.s().listar_usuarios().unwrap();
    let v: Vec<(String, String, RolUsuario)> = l
        .iter()
        .map(|u| (u.nombre.clone(), u.iniciales.clone(), u.rol))
        .collect();
    assert_eq!(
        v,
        vec![
            ("Marta Etxeberria".into(), "ME".into(), RolUsuario::Titular),
            ("Luis".into(), "LU".into(), RolUsuario::Tecnico)
        ]
    );
    let j = serde_json::to_value(&l[0]).unwrap();
    let mut claves: Vec<&String> = j.as_object().unwrap().keys().collect();
    claves.sort();
    assert_eq!(claves, ["id", "iniciales", "nombre", "rol"]);
    e.s()
        .bd()
        .unwrap()
        .exec("UPDATE usuario SET activo = 0 WHERE id = 2")
        .unwrap();
    assert_eq!(e.s().listar_usuarios().unwrap().len(), 1);
}

#[test]
fn iniciar_sesion_con_pin_bueno_entra_y_queda_en_la_auditoria_malo_no() {
    let mut e = con_primer_uso();
    let u = e
        .s()
        .crear_usuario(&nuevo("Luis", "LU", RolUsuario::Tecnico, "1111"))
        .unwrap()
        .usuario;
    mal(
        e.s().iniciar_sesion(u.id as f64, Some("0000")),
        "PIN_INCORRECTO",
    );
    assert_eq!(e.sesion.as_ref().unwrap().iniciales, "ME");
    let s = e.s().iniciar_sesion(u.id as f64, Some("1111")).unwrap();
    assert_eq!(s, u);
    assert_eq!(e.s().estado().sesion.unwrap().id, u.id);
    mal(
        e.s().iniciar_sesion(999.0, Some("1111")),
        "USUARIO_NO_ENCONTRADO",
    );
    mal(e.s().iniciar_sesion(u.id as f64, None), "PIN_INCORRECTO");
    e.s().iniciar_sesion(1.0, Some(PIN)).unwrap();
    let acc = acciones(&mut e, "usuario");
    assert!(acc.iter().any(|x| x.0 == "login_fallido"));
    assert!(acc
        .iter()
        .any(|x| x.0 == "login" && x.1 == Some(u.id.to_string())));
    e.s().cerrar_sesion().unwrap();
    e.s().iniciar_sesion(1.0, Some(PIN)).unwrap();
    assert!(acciones(&mut e, "usuario").iter().any(|x| x.0 == "logout"));
}

#[test]
fn cinco_fallos_de_pin_bloquean_30_s_y_otro_usuario_no_se_ve_afectado() {
    let mut e = con_primer_uso();
    let u = e
        .s()
        .crear_usuario(&nuevo("Luis", "LU", RolUsuario::Tecnico, "1111"))
        .unwrap()
        .usuario;
    let id = u.id as f64;
    for _ in 0..4 {
        mal(e.s().iniciar_sesion(id, Some("0000")), "PIN_INCORRECTO");
    }
    mal(e.s().iniciar_sesion(id, Some("0000")), "USUARIO_BLOQUEADO");
    mal(e.s().iniciar_sesion(id, Some("1111")), "USUARIO_BLOQUEADO");
    e.s().iniciar_sesion(1.0, Some(PIN)).unwrap();
    e.avanzar_ms(29_000);
    mal(e.s().iniciar_sesion(id, Some("1111")), "USUARIO_BLOQUEADO");
    e.avanzar_ms(1_000);
    e.s().iniciar_sesion(id, Some("1111")).unwrap();
}

#[test]
fn un_acierto_de_pin_pone_a_cero_los_fallos() {
    let mut e = con_primer_uso();
    for _ in 0..2 {
        for _ in 0..4 {
            mal(e.s().iniciar_sesion(1.0, Some("0000")), "PIN_INCORRECTO");
        }
        e.s().iniciar_sesion(1.0, Some(PIN)).unwrap();
    }
}

#[test]
fn el_bloqueo_de_pin_sobrevive_a_bloquear_y_desbloquear() {
    let mut e = con_primer_uso();
    for _ in 0..5 {
        let _ = e.s().iniciar_sesion(1.0, Some("0000"));
    }
    e.s().bloqueo(None, false).unwrap();
    e.s().desbloqueo(PASS).unwrap();
    mal(e.s().iniciar_sesion(1.0, Some(PIN)), "USUARIO_BLOQUEADO");
}

#[test]
fn crear_usuario_el_titular_puede_los_demas_y_sin_sesion_no() {
    let mut e = con_primer_uso();
    let mut rosa = nuevo("Rosa", "ro", RolUsuario::Farmaceutico, "2222");
    rosa.num_colegiado = Some("12345".into());
    e.s().crear_usuario(&rosa).unwrap();
    let intruso = nuevo("Intruso", "IN", RolUsuario::Titular, "5555");
    for rol in [
        RolUsuario::Farmaceutico,
        RolUsuario::Tecnico,
        RolUsuario::Administrativo,
    ] {
        e.s().cerrar_sesion().unwrap();
        let u = match e
            .s()
            .listar_usuarios()
            .unwrap()
            .into_iter()
            .find(|x| x.rol == rol)
        {
            Some(u) => u,
            None => {
                e.s().iniciar_sesion(1.0, Some(PIN)).unwrap();
                e.s()
                    .crear_usuario(&nuevo(rol.como_str(), "XX", rol, "3333"))
                    .unwrap()
                    .usuario
            }
        };
        let pin = if rol == RolUsuario::Farmaceutico {
            "2222"
        } else {
            "3333"
        };
        e.s().iniciar_sesion(u.id as f64, Some(pin)).unwrap();
        mal(e.s().crear_usuario(&intruso), "SIN_PERMISO");
    }
    e.s().cerrar_sesion().unwrap();
    mal(e.s().crear_usuario(&intruso), "SIN_SESION");
    assert!(!e
        .s()
        .listar_usuarios()
        .unwrap()
        .iter()
        .any(|u| u.nombre == "Intruso"));
}

#[test]
fn crear_usuario_valida_y_no_deja_el_pin_en_ningun_sitio() {
    let mut e = con_primer_uso();
    mal(
        e.s()
            .crear_usuario(&nuevo("", "XX", RolUsuario::Tecnico, "1234")),
        "USUARIO_INVALIDO",
    );
    mal(
        e.s()
            .crear_usuario(&nuevo("A", "ABCDE", RolUsuario::Tecnico, "1234")),
        "USUARIO_INVALIDO",
    );
    // Rol «jefe»: no llega (el despachador lo rechaza al leer el argumento, ARGUMENTOS).
    mal(
        e.s()
            .crear_usuario(&nuevo("A", "A", RolUsuario::Tecnico, "12")),
        "PIN_INVALIDO",
    );
    e.s()
        .crear_usuario(&nuevo("Luis", "LU", RolUsuario::Tecnico, "6543"))
        .unwrap();
    let h: String = e
        .s()
        .bd()
        .unwrap()
        .query_row(
            "SELECT hash_clave FROM usuario WHERE nombre = 'Luis'",
            [],
            |f| f.get(0),
        )
        .unwrap();
    assert!(h.starts_with("argon2id$"));
    assert!(!h.contains("6543"));
    let crudas = serde_json::to_string(
        &leer_auditoria(e.s().bd().unwrap())
            .unwrap()
            .iter()
            .map(|a| (a.antes.clone(), a.despues.clone(), a.motivo.clone()))
            .collect::<Vec<_>>(),
    )
    .unwrap();
    assert!(!crudas.contains("6543") && !crudas.contains("argon2id"));
}

#[test]
fn hash_del_pin_argon2id_rechaza_hashes_mal_formados_y_parametros_hostiles() {
    use crate::sistema::usuarios::{hash_pin, verificar_pin};
    let h = hash_pin("4821", &KDF).unwrap();
    assert!(verificar_pin("4821", &h));
    assert!(!verificar_pin("4822", &h));
    assert!(!verificar_pin("4821", "scrypt$1$2$3$4$5"));
    let hostil = h.replacen("$64$", "$999999999$", 1);
    assert!(!verificar_pin("4821", &hostil));
}
