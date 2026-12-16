//! Grupo «Preparación y documentos» del contrato: `ApiClinica` de `evaluarPreparacion` en adelante: preparaciones,
//! vistas imprimibles, documentos y consentimientos.
//!
//! Cada método tiene UNA entrada en `despachar`; mientras no esté portado responde `NO_IMPLEMENTADO`. Para portar
//! uno, sustituye su `no_implementado()` (ver el ejemplo en `metodos/mod.rs`). Este fichero es sólo de este grupo.

use serde_json::Value;
use spd_servicios::contrato::{
    CrearPreparacionParams, EntregaEntrada, EvaluarPreparacionParams, FiltroPreparaciones, OpcionesValidacion,
};
use spd_servicios::contrato::TamanoMm;
use spd_servicios::preparacion::{ciclo, vistas};

use super::{arg, arg_opcional, con_contexto, no_implementado, responder};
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
    Some(match metodo {
        // evaluarPreparacion(p: EvaluarPreparacionParams) → EvaluacionPreparacion
        "evaluarPreparacion" => responder(|| {
            let p: Option<EvaluarPreparacionParams> = arg_opcional(args, 0)?;
            con_contexto(estado, |ctx| ciclo::evaluar_preparacion(ctx, p.as_ref()))
        }),
        // crearPreparacion(p: EvaluarPreparacionParams & { temperatura?: number; humedad?: number; observaciones?: string }) → PreparacionDto
        "crearPreparacion" => responder(|| {
            let p: Option<CrearPreparacionParams> = arg_opcional(args, 0)?;
            con_contexto(estado, |ctx| ciclo::crear_preparacion(ctx, p.as_ref()))
        }),
        // marcarPreparada(id: number) → PreparacionDto
        "marcarPreparada" => responder(|| {
            let id: f64 = arg(args, 0)?;
            con_contexto(estado, |ctx| ciclo::marcar_preparada(ctx, id))
        }),
        // validarPreparacion(id: number, opciones?: { confirmarAlergias?: boolean; validadorId?: number }) → PreparacionDto
        "validarPreparacion" => responder(|| {
            let id: f64 = arg(args, 0)?;
            let o: Option<OpcionesValidacion> = arg_opcional(args, 1)?;
            con_contexto(estado, |ctx| ciclo::validar_preparacion(ctx, id, o.as_ref()))
        }),
        // registrarEntrega(id: number, e: { entregadoA: string; contactoId?: number; observaciones?: string }) → PreparacionDto
        "registrarEntrega" => responder(|| {
            let id: f64 = arg(args, 0)?;
            let e: Option<EntregaEntrada> = arg_opcional(args, 1)?;
            con_contexto(estado, |ctx| ciclo::registrar_entrega(ctx, id, e.as_ref()))
        }),
        // anularPreparacion(id: number, motivo: string) → PreparacionDto
        "anularPreparacion" => responder(|| {
            let id: f64 = arg(args, 0)?;
            let motivo: Option<String> = arg_opcional(args, 1)?;
            con_contexto(estado, |ctx| ciclo::anular_preparacion(ctx, id, motivo.as_deref().unwrap_or("")))
        }),
        // listarPreparaciones(filtro?: { pacienteId?: number; estado?: EstadoPreparacion | 'todas' }) → PreparacionDto[]
        "listarPreparaciones" => responder(|| {
            let f: Option<FiltroPreparaciones> = arg_opcional(args, 0)?;
            con_contexto(estado, |ctx| ciclo::listar_preparaciones(ctx, f.as_ref()))
        }),
        // obtenerPreparacion(id: number) → { preparacion: PreparacionDto; evaluacion: EvaluacionPreparacion }
        "obtenerPreparacion" => responder(|| {
            let id: f64 = arg(args, 0)?;
            con_contexto(estado, |ctx| ciclo::obtener_preparacion(ctx, id))
        }),
        // vistaEtiqueta(preparacionId: number, tamano?: { anchoMm: number; altoMm: number }) → VistaImprimible
        "vistaEtiqueta" => responder(|| {
            let id: f64 = arg(args, 0)?;
            let tamano: Option<TamanoMm> = arg_opcional(args, 1)?;
            con_contexto(estado, |ctx| vistas::vista_etiqueta(ctx, id, tamano.as_ref()))
        }),
        // vistaHojaPaciente(preparacionId: number) → VistaImprimible
        "vistaHojaPaciente" => responder(|| {
            let id: f64 = arg(args, 0)?;
            con_contexto(estado, |ctx| vistas::vista_hoja_paciente(ctx, id))
        }),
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
