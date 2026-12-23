//! Bloque 7: gestión de usuarios por el titular y PIN propio.

use super::bloque2::nuevo;
use super::bloque3::{aj, entrar_como};
use serde_json::json;

use super::*;

const MOTIVO: Option<&str> = Some("Deja la farmacia");

fn crear(e: &mut Entorno, nombre: &str, rol: RolUsuario, pin: &str) -> f64 {
    e.s()
        .crear_usuario(&nuevo(nombre, "XX", rol, pin))
        .unwrap()
        .usuario
        .id as f64
}

fn auditoria(e: &mut Entorno) -> Vec<EntradaAuditoriaDto> {
    e.s().listar_auditoria(&FiltroAuditoria::default()).unwrap()
}

#[test]
fn un_usuario_desactivado_no_entra_no_sale_al_elegir_y_su_nombre_sigue_en_el_historial() {
    let mut e = con_primer_uso();
    let id = crear(&mut e, "Marta Inventada", RolUsuario::Farmaceutico, "1111");
    e.s().iniciar_sesion(id, Some("1111")).unwrap();
    e.s().iniciar_sesion(1.0, Some(PIN)).unwrap();

    let r = e.s().desactivar_usuario(id, MOTIVO).unwrap();
    assert!(!r.usuario.activo && r.usuario.baja_en.is_some() && r.avisos.is_none());
    mal(
        e.s().iniciar_sesion(id, Some("1111")),
        "USUARIO_NO_ENCONTRADO",
    );
    assert!(e
        .s()
        .listar_usuarios()
        .unwrap()
        .iter()
        .all(|u| u.id as f64 != id));
    let g = e.s().listar_usuarios_gestion().unwrap();
    assert!(g.iter().any(|u| u.usuario.id as f64 == id && !u.activo));

    // El historial conserva quién hizo qué, y dice quién la desactivó y por qué.
    let a = auditoria(&mut e);
    assert!(a
        .iter()
        .any(|x| x.accion == "login" && x.usuario.as_deref() == Some("Marta Inventada")));
    let d = a.iter().find(|x| x.accion == "desactivar").unwrap();
    assert!(d.resumen.contains("Deja la farmacia"), "{}", d.resumen);
    assert!(d.usuario.is_some() && d.usuario.as_deref() != Some("Marta Inventada"));

    // Y se puede volver atrás: entra con el PIN que tenía.
    assert!(
        e.s()
            .reactivar_usuario(id, Some("Vuelve de la baja"))
            .unwrap()
            .usuario
            .activo
    );
    e.s().iniciar_sesion(id, Some("1111")).unwrap();
}

#[test]
fn ni_uno_mismo_ni_el_ultimo_titular_y_siempre_con_motivo() {
    let mut e = con_primer_uso();
    mal(e.s().desactivar_usuario(1.0, MOTIVO), "USUARIO_PROPIO");
    mal(
        e.s()
            .cambiar_rol_usuario(1.0, RolUsuario::Farmaceutico, MOTIVO),
        "ULTIMO_TITULAR",
    );
    let id = crear(&mut e, "Luis Inventado", RolUsuario::Tecnico, "1111");
    for m in [None, Some(""), Some("  ab ")] {
        mal(e.s().desactivar_usuario(id, m), "MOTIVO_OBLIGATORIO");
        mal(
            e.s().cambiar_rol_usuario(id, RolUsuario::Farmaceutico, m),
            "MOTIVO_OBLIGATORIO",
        );
        mal(e.s().restablecer_pin(id, "2222", m), "MOTIVO_OBLIGATORIO");
    }
    mal(
        e.s().desactivar_usuario(id + 0.5, MOTIVO),
        "USUARIO_NO_ENCONTRADO",
    );
    // Nada de lo anterior ha cambiado nada.
    e.s().iniciar_sesion(id, Some("1111")).unwrap();
}

#[test]
fn solo_el_titular_gestiona_usuarios() {
    for rol in [
        RolUsuario::Farmaceutico,
        RolUsuario::Tecnico,
        RolUsuario::Administrativo,
    ] {
        let mut e = con_primer_uso();
        let id = crear(&mut e, "Luis Inventado", RolUsuario::Tecnico, "1111");
        entrar_como(&mut e, rol);
        mal(e.s().listar_usuarios_gestion(), "SIN_PERMISO");
        mal(e.s().desactivar_usuario(id, MOTIVO), "SIN_PERMISO");
        mal(e.s().reactivar_usuario(id, MOTIVO), "SIN_PERMISO");
        mal(
            e.s().cambiar_rol_usuario(id, RolUsuario::Titular, MOTIVO),
            "SIN_PERMISO",
        );
        mal(e.s().restablecer_pin(id, "2222", MOTIVO), "SIN_PERMISO");
    }
}

#[test]
fn si_el_programa_se_abria_con_su_cuenta_deja_de_hacerlo_y_no_vuelve_al_reactivarlo() {
    let mut e = con_primer_uso();
    let id = crear(&mut e, "Luis Inventado", RolUsuario::Tecnico, "1111");
    e.s()
        .guardar_ajustes(&aj(json!({
            "pedirPin": false, "pedirUsuarioAlArrancar": false, "usuarioPredeterminadoId": id as i64,
            "motivo": "Un solo puesto"
        })))
        .unwrap();
    let g = e.s().listar_usuarios_gestion().unwrap();
    assert!(g.iter().any(|u| u.usuario.id as f64 == id && u.entra_solo));

    let r = e.s().desactivar_usuario(id, MOTIVO).unwrap();
    assert!(r.avisos.unwrap()[0].contains("pedirá elegir usuario"));
    let a = e.s().leer_ajustes().unwrap();
    assert!(a.pedir_usuario_al_arrancar && a.usuario_predeterminado_id.is_none());
    assert!(auditoria(&mut e)
        .iter()
        .any(|x| x.entidad == "ajustes" && x.resumen.contains("con el que se abría el programa")));

    // Reactivarlo no le devuelve la entrada automática.
    e.s().reactivar_usuario(id, MOTIVO).unwrap();
    let a = e.s().leer_ajustes().unwrap();
    assert!(a.pedir_usuario_al_arrancar && a.usuario_predeterminado_id.is_none());
}

#[test]
fn cambiar_la_funcion_cuenta_desde_ya_tambien_en_la_sesion_abierta() {
    let mut e = con_primer_uso();
    let id = crear(&mut e, "Ana Inventada", RolUsuario::Farmaceutico, "1111");
    let r = e
        .s()
        .cambiar_rol_usuario(id, RolUsuario::Titular, Some("Nueva titular"))
        .unwrap();
    assert_eq!(r.usuario.usuario.rol, RolUsuario::Titular);
    // Con otro titular activo, quien era titular puede dejar de serlo: su sesión abierta deja de mandar en el acto.
    e.s()
        .cambiar_rol_usuario(1.0, RolUsuario::Farmaceutico, Some("Cambio de titular"))
        .unwrap();
    mal(e.s().listar_usuarios_gestion(), "SIN_PERMISO");
    mal(
        e.s().cambiar_rol_usuario(1.0, RolUsuario::Titular, MOTIVO),
        "SIN_PERMISO",
    );
}

#[test]
fn restablecer_el_pin_de_otra_persona_no_perdona_los_intentos_ni_se_ve_en_la_auditoria() {
    let mut e = con_primer_uso();
    let id = crear(&mut e, "Luis Inventado", RolUsuario::Tecnico, "1111");
    for _ in 0..5 {
        let _ = e.s().iniciar_sesion(id, Some("0000"));
    }
    mal(
        e.s().restablecer_pin(id, "12", Some("Lo ha olvidado")),
        "PIN_INVALIDO",
    );
    mal(
        e.s().restablecer_pin(1.0, "2222", Some("Lo he olvidado")),
        "USUARIO_PROPIO",
    );
    e.s()
        .restablecer_pin(id, "73915", Some("Lo ha olvidado"))
        .unwrap();
    // El bloqueo de 30 s sigue contando.
    mal(e.s().iniciar_sesion(id, Some("73915")), "USUARIO_BLOQUEADO");
    e.avanzar_ms(30_000);
    mal(e.s().iniciar_sesion(id, Some("1111")), "PIN_INCORRECTO");
    e.s().iniciar_sesion(id, Some("73915")).unwrap();
    // Ni el PIN ni su resumen salen en la auditoría.
    let crudo: String = e
        .s()
        .bd()
        .unwrap()
        .query_row(
            "SELECT group_concat(coalesce(antes,'') || coalesce(despues,'') || coalesce(motivo,'')) FROM auditoria",
            [],
            |f| f.get(0),
        )
        .unwrap();
    assert!(!crudo.contains("73915") && !crudo.contains("$argon2"));
}

#[test]
fn cambiar_mi_pin_exige_el_actual_y_tiene_el_mismo_limite_de_intentos_que_entrar() {
    let mut e = con_primer_uso();
    mal(e.s().cambiar_mi_pin("0000", "5555"), "PIN_INCORRECTO");
    mal(e.s().cambiar_mi_pin(PIN, "12"), "PIN_INVALIDO");
    mal(e.s().cambiar_mi_pin(PIN, PIN), "PIN_INVALIDO");
    // (El acierto anterior ha puesto a cero los fallos.) Cinco seguidos bloquean, también para entrar.
    for _ in 0..4 {
        mal(e.s().cambiar_mi_pin("0000", "5555"), "PIN_INCORRECTO");
    }
    mal(e.s().cambiar_mi_pin("0000", "5555"), "USUARIO_BLOQUEADO");
    mal(e.s().cambiar_mi_pin(PIN, "5555"), "USUARIO_BLOQUEADO");
    mal(e.s().iniciar_sesion(1.0, Some(PIN)), "USUARIO_BLOQUEADO");
    e.avanzar_ms(30_000);
    e.s().cambiar_mi_pin(PIN, "5555").unwrap();
    mal(e.s().iniciar_sesion(1.0, Some(PIN)), "PIN_INCORRECTO");
    e.s().iniciar_sesion(1.0, Some("5555")).unwrap();
    let a = auditoria(&mut e);
    assert_eq!(
        a.iter()
            .filter(|x| x.accion == "cambio_pin_fallido")
            .count(),
        6
    );
    assert_eq!(a.iter().filter(|x| x.accion == "cambiar_pin").count(), 1);
    // Sin sesión no hay «mi PIN».
    e.s().cerrar_sesion().unwrap();
    assert!(e.s().cambiar_mi_pin("5555", "6666").is_err());
}
