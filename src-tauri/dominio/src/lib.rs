//! Dominio de SPD: reglas puras (sin disco, red ni interfaz). Única copia de la lógica (regla 5 de CLAUDE.md).
//! Cada módulo es el port del antiguo `src/dominio/<nombre>.ts` (TypeScript, retirado con Electron: está en el historial
//! de git); sus pruebas viven en `pruebas/`.

pub mod actualizaciones;
pub mod agenda;
pub mod alergias_atc;
pub mod alergias_medicacion;
pub mod alertas_calidad;
pub mod alta_alerta;
pub mod aptitud_spd;
pub mod auditoria;
pub mod blisteres_afectados;
pub mod caducidad_spd;
pub mod calendario_pauta;
pub mod cambios_blister;
pub mod clave_recuperacion;
pub mod consulta_blisteres;
pub mod consumo_envases;
pub mod correccion_blister;
pub mod descripcion_fisica;
pub mod disposicion_blister;
pub mod documento_identidad;
pub mod documentos;
pub mod documentos_gestion;
pub mod entrada_envase;
pub mod etiqueta_blister;
pub mod etiquetas;
pub mod etiquetas_hoja;
pub mod gestion_usuarios;
pub mod gs1;
pub mod indicaciones;
pub mod js;
pub mod llenado;
pub mod llenado_guardado;
pub mod lote_residencia;
pub mod mesa_luz;
pub mod origen_paciente;
pub mod otra_caja;
pub mod pedido;
pub mod preparacion;
pub mod recogida;
pub mod situacion_paciente;
pub mod tipo_blister;
pub mod tipos;
pub mod trazabilidad_lote;
pub mod vigencia_blister;

#[cfg(test)]
mod pruebas;
