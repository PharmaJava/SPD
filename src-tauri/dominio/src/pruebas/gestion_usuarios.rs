//! Quién puede cambiar a quién (datos inventados).

use crate::caducidad_spd::Rol;
use crate::gestion_usuarios::CambioUsuario::*;
use crate::gestion_usuarios::*;

fn u(id: i64, rol: Rol, activo: bool) -> Usuario {
    Usuario { id, rol, activo }
}

/// 1 titular, 2 farmacéutico, 3 técnico, 4 técnico desactivado.
fn plantilla() -> Vec<Usuario> {
    vec![
        u(1, Rol::Titular, true),
        u(2, Rol::Farmaceutico, true),
        u(3, Rol::Tecnico, true),
        u(4, Rol::Tecnico, false),
    ]
}

fn cod(l: &[Usuario], quien: i64, sobre: i64, c: CambioUsuario) -> &'static str {
    match comprobar_cambio(l, quien, sobre, c) {
        Ok(()) => "OK",
        Err(p) => p.codigo,
    }
}

#[test]
fn solo_un_titular_activo_gestiona_usuarios() {
    let l = plantilla();
    for c in [Desactivar, CambiarRol(Rol::Administrativo), RestablecerPin] {
        assert_eq!(cod(&l, 1, 3, c), "OK", "{c:?}");
        for quien in [2, 3, 4, 99] {
            assert_eq!(cod(&l, quien, 3, c), "SIN_PERMISO", "{quien} {c:?}");
        }
    }
    assert_eq!(cod(&l, 1, 4, Reactivar), "OK");
    assert_eq!(cod(&l, 2, 4, Reactivar), "SIN_PERMISO");
    // Un titular desactivado ya no manda.
    let l = vec![
        u(1, Rol::Titular, false),
        u(5, Rol::Titular, true),
        u(3, Rol::Tecnico, true),
    ];
    assert_eq!(cod(&l, 1, 3, Desactivar), "SIN_PERMISO");
}

#[test]
fn nadie_se_desactiva_a_si_mismo_aunque_haya_otro_titular() {
    let mut l = plantilla();
    assert_eq!(cod(&l, 1, 1, Desactivar), "USUARIO_PROPIO");
    l.push(u(5, Rol::Titular, true));
    assert_eq!(cod(&l, 1, 1, Desactivar), "USUARIO_PROPIO");
}

#[test]
fn siempre_queda_un_titular_activo() {
    let mut l = plantilla();
    assert_eq!(
        cod(&l, 1, 1, CambiarRol(Rol::Farmaceutico)),
        "ULTIMO_TITULAR"
    );
    // Uno desactivado no cuenta como «otro titular».
    l.push(u(5, Rol::Titular, false));
    assert_eq!(
        cod(&l, 1, 1, CambiarRol(Rol::Farmaceutico)),
        "ULTIMO_TITULAR"
    );
    // Con otro activo, sí.
    l.push(u(6, Rol::Titular, true));
    assert_eq!(cod(&l, 1, 1, CambiarRol(Rol::Farmaceutico)), "OK");
    assert_eq!(cod(&l, 1, 6, Desactivar), "OK");
    assert_eq!(cod(&l, 1, 6, CambiarRol(Rol::Tecnico)), "OK");
}

#[test]
fn el_propio_pin_no_se_restablece_se_cambia_sabiendo_el_actual() {
    let l = plantilla();
    assert_eq!(cod(&l, 1, 1, RestablecerPin), "USUARIO_PROPIO");
    assert_eq!(cod(&l, 1, 4, RestablecerPin), "USUARIO_DESACTIVADO");
}

#[test]
fn lo_que_no_cambia_nada_o_no_existe_se_dice() {
    let l = plantilla();
    assert_eq!(cod(&l, 1, 4, Desactivar), "USUARIO_SIN_CAMBIOS");
    assert_eq!(cod(&l, 1, 3, Reactivar), "USUARIO_SIN_CAMBIOS");
    assert_eq!(
        cod(&l, 1, 3, CambiarRol(Rol::Tecnico)),
        "USUARIO_SIN_CAMBIOS"
    );
    assert_eq!(
        cod(&l, 1, 4, CambiarRol(Rol::Farmaceutico)),
        "USUARIO_DESACTIVADO"
    );
    assert_eq!(cod(&l, 1, 99, Desactivar), "USUARIO_NO_ENCONTRADO");
}
