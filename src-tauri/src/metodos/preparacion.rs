//! Grupo «Preparación y documentos» del contrato: `ApiClinica` de `evaluarPreparacion` en adelante: preparaciones,
//! vistas imprimibles, documentos y consentimientos.
//!
//! Cada método tiene UNA entrada en `despachar`; mientras no esté portado responde `NO_IMPLEMENTADO`. Para portar
//! uno, sustituye su `no_implementado()` (ver el ejemplo en `metodos/mod.rs`). Este fichero es sólo de este grupo.

use serde_json::Value;

use super::no_implementado;
use crate::estado::EstadoApp;

/// Métodos del grupo, en el orden de `src/servicios/metodos.ts`.
pub const METODOS: &[&str] = &[
    "evaluarPreparacion",
    "crearPreparacion",
    "marcarPreparada",
    "validarPreparacion",
    "registrarEntrega",
    "anularPreparacion",
    "listarPreparaciones",
    "obtenerPreparacion",
    "vistaEtiqueta",
    "vistaHojaPaciente",
    "listarPlantillasDocumento",
    "vistaDocumento",
    "registrarDocumentoFirmado",
    "revocarDocumento",
    "estadoConsentimientos",
    "gestionarDocumentosSinFirma",
];

/// Estado propio del grupo. Lo que el grupo necesite guardar entre llamadas (hoy, nada).
#[derive(Default)]
pub struct EstadoGrupo {}

/// Atiende `metodo` si es de este grupo (`None` si no lo es).
pub fn despachar(estado: &EstadoApp, metodo: &str, args: &[Value]) -> Option<Value> {
    let _ = (estado, args);
    Some(match metodo {
        // evaluarPreparacion(p: EvaluarPreparacionParams) → EvaluacionPreparacion
        "evaluarPreparacion" => no_implementado(),
        // crearPreparacion(p: EvaluarPreparacionParams & { temperatura?: number; humedad?: number; observaciones?: string }) → PreparacionDto
        "crearPreparacion" => no_implementado(),
        // marcarPreparada(id: number) → PreparacionDto
        "marcarPreparada" => no_implementado(),
        // validarPreparacion(id: number, opciones?: { confirmarAlergias?: boolean; validadorId?: number }) → PreparacionDto
        "validarPreparacion" => no_implementado(),
        // registrarEntrega(id: number, e: { entregadoA: string; contactoId?: number; observaciones?: string }) → PreparacionDto
        "registrarEntrega" => no_implementado(),
        // anularPreparacion(id: number, motivo: string) → PreparacionDto
        "anularPreparacion" => no_implementado(),
        // listarPreparaciones(filtro?: { pacienteId?: number; estado?: EstadoPreparacion | 'todas' }) → PreparacionDto[]
        "listarPreparaciones" => no_implementado(),
        // obtenerPreparacion(id: number) → { preparacion: PreparacionDto; evaluacion: EvaluacionPreparacion }
        "obtenerPreparacion" => no_implementado(),
        // vistaEtiqueta(preparacionId: number, tamano?: { anchoMm: number; altoMm: number }) → VistaImprimible
        "vistaEtiqueta" => no_implementado(),
        // vistaHojaPaciente(preparacionId: number) → VistaImprimible
        "vistaHojaPaciente" => no_implementado(),
        // listarPlantillasDocumento() → PlantillaDocumentoDto[]
        "listarPlantillasDocumento" => no_implementado(),
        // vistaDocumento(codigo: string, pacienteId: number, firmante?: { nombre: string; dniNie?: string; calidad: 'paciente' | 'representante_legal' | 'guardador_de_hecho'; contactoId?: number }) → VistaDocumento
        "vistaDocumento" => no_implementado(),
        // registrarDocumentoFirmado(codigo: string, pacienteId: number, firmante: { nombre: string; dniNie?: string; calidad: 'paciente' | 'representante_legal' | 'guardador_de_hecho'; contactoId?: number }, opciones?: { sustituir?: boolean; motivo?: string }) → { id: number }
        "registrarDocumentoFirmado" => no_implementado(),
        // revocarDocumento(id: number, motivo: string) → null
        "revocarDocumento" => no_implementado(),
        // estadoConsentimientos(pacienteId: number) → EstadoConsentimientosDto
        "estadoConsentimientos" => no_implementado(),
        // gestionarDocumentosSinFirma(p: PeticionGestionSinFirma) → ResultadoGestionSinFirma
        "gestionarDocumentosSinFirma" => no_implementado(),
        _ => return None,
    })
}
