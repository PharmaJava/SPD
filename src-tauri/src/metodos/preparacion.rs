//! Grupo «Preparación y documentos» del contrato: `ApiClinica` de `evaluarPreparacion` en adelante: preparaciones,
//! vistas imprimibles, documentos y consentimientos.
//!
//! Aquí sólo se leen los argumentos y se llama a `spd_servicios::preparacion`.

use serde_json::Value;
use spd_servicios::contrato::{
    AlertaCalidadEntrada, CrearPreparacionParams, EntregaEntrada, EvaluarPreparacionParams,
    FiltroBlisteres, FiltroPreparaciones, GuardarLlenadoParams, OpcionesCorreccion,
    OpcionesMarcarPreparada, OpcionesValidacion, PeticionBuscarLote, PeticionCola, PeticionLlenado,
    PeticionUltimosDatos,
};
use spd_servicios::contrato::{
    FirmanteEntrada, OpcionesRegistroDocumento, PeticionEntregaLote, PeticionGestionSinFirma,
    PeticionLote, TamanoMm,
};
use spd_servicios::preparacion::{
    alertas, ciclo, correccion, documentos, entrega, flujo, llenado, residencia, tarjeta, vistas,
};

use super::{arg, arg_opcional, con_contexto, responder};
use crate::estado::EstadoApp;

/// Métodos del grupo, en el orden de `src/servicios/metodos.ts`.
pub const METODOS: &[&str] = &[
    "evaluarPreparacion",
    "crearPreparacion",
    "marcarPreparada",
    "validarPreparacion",
    "registrarEntrega",
    "anularPreparacion",
    "rehacerRepartoBorrador",
    "corregirPreparacion",
    "guardarLlenado",
    "obtenerLlenado",
    "retomarLlenado",
    "descartarLlenado",
    "listarLlenados",
    "listarPreparaciones",
    "obtenerPreparacion",
    "vistaEtiqueta",
    "vistaEtiquetaTarjeta",
    "vistaHojaPaciente",
    "listarPlantillasDocumento",
    "vistaDocumento",
    "registrarDocumentoFirmado",
    "revocarDocumento",
    "estadoConsentimientos",
    "gestionarDocumentosSinFirma",
    "obtenerEntrega",
    "comprobarEntrega",
    "vistaJustificanteEntrega",
    "loteResidencia",
    "entregarLoteResidencia",
    "vistaHojaLote",
    "vistaJustificanteLote",
    "buscarPorLote",
    "listarAlertasCalidad",
    "previsualizarAlertaCalidad",
    "afectadosAlertaCalidad",
    "vistaAfectadosAlerta",
    "consultarBlisteres",
    "colaRevision",
    "ultimosDatosCaja",
    "opcionesSustitucion",
    "listarAlbaranes",
    "vistaAlbaranEntrega",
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
        // marcarPreparada(id: number, opciones?: OpcionesMarcarPreparada) → PreparacionDto
        "marcarPreparada" => responder(|| {
            let id: f64 = arg(args, 0)?;
            let o: Option<OpcionesMarcarPreparada> = arg_opcional(args, 1)?;
            con_contexto(estado, |ctx| {
                ciclo::marcar_preparada_con(ctx, id, o.as_ref())
            })
        }),
        // validarPreparacion(id: number, opciones?: { confirmarAlergias?: boolean; validadorId?: number }) → PreparacionDto
        "validarPreparacion" => responder(|| {
            let id: f64 = arg(args, 0)?;
            let o: Option<OpcionesValidacion> = arg_opcional(args, 1)?;
            con_contexto(estado, |ctx| {
                ciclo::validar_preparacion(ctx, id, o.as_ref())
            })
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
            con_contexto(estado, |ctx| {
                ciclo::anular_preparacion(ctx, id, motivo.as_deref().unwrap_or(""))
            })
        }),
        // rehacerRepartoBorrador(id: number, motivo: string) → { preparacion: PreparacionDto; evaluacion: EvaluacionPreparacion }
        "rehacerRepartoBorrador" => responder(|| {
            let id: f64 = arg(args, 0)?;
            let motivo: Option<String> = arg_opcional(args, 1)?;
            con_contexto(estado, |ctx| {
                ciclo::rehacer_reparto_borrador(ctx, id, motivo.as_deref())
            })
        }),
        // corregirPreparacion(id: number, p: { motivo: string; confirmarRetirada?: boolean }) → PreparacionDto (el blíster NUEVO)
        "corregirPreparacion" => responder(|| {
            let id: f64 = arg(args, 0)?;
            let o: Option<OpcionesCorreccion> = arg_opcional(args, 1)?;
            con_contexto(estado, |ctx| {
                correccion::corregir_preparacion(ctx, id, o.as_ref())
            })
        }),
        // guardarLlenado(p: GuardarLlenadoParams) → LlenadoEnCurso | null
        "guardarLlenado" => responder(|| {
            let p: Option<GuardarLlenadoParams> = arg_opcional(args, 0)?;
            con_contexto(estado, |ctx| llenado::guardar_llenado(ctx, p.as_ref()))
        }),
        // obtenerLlenado(p: PeticionLlenado) → LlenadoRecuperado | null
        "obtenerLlenado" => responder(|| {
            let p: Option<PeticionLlenado> = arg_opcional(args, 0)?;
            con_contexto(estado, |ctx| llenado::obtener_llenado(ctx, p.as_ref()))
        }),
        // retomarLlenado(id: number) → LlenadoEnCurso
        "retomarLlenado" => responder(|| {
            let id: f64 = arg(args, 0)?;
            con_contexto(estado, |ctx| llenado::retomar_llenado(ctx, id))
        }),
        // descartarLlenado(id: number, motivo: string) → null
        "descartarLlenado" => responder(|| {
            let id: f64 = arg(args, 0)?;
            let motivo: Option<String> = arg_opcional(args, 1)?;
            con_contexto(estado, |ctx| {
                llenado::descartar_llenado(ctx, id, motivo.as_deref().unwrap_or(""))
            })
        }),
        // listarLlenados(pacienteId?: number) → LlenadoEnCurso[]
        "listarLlenados" => responder(|| {
            let id: Option<f64> = arg_opcional(args, 0)?;
            con_contexto(estado, |ctx| llenado::listar_llenados(ctx, id))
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
            con_contexto(estado, |ctx| {
                vistas::vista_etiqueta(ctx, id, tamano.as_ref())
            })
        }),
        // vistaEtiquetaTarjeta(preparacionId: number, plantilla: string, indice?: number) → VistaTarjeta
        "vistaEtiquetaTarjeta" => responder(|| {
            let id: f64 = arg(args, 0)?;
            let plantilla: String = arg(args, 1)?;
            let indice: Option<f64> = arg_opcional(args, 2)?;
            con_contexto(estado, |ctx| {
                tarjeta::vista_etiqueta_tarjeta(ctx, id, &plantilla, indice.unwrap_or(0.0))
            })
        }),
        // vistaHojaPaciente(preparacionId: number) → VistaImprimible
        "vistaHojaPaciente" => responder(|| {
            let id: f64 = arg(args, 0)?;
            con_contexto(estado, |ctx| vistas::vista_hoja_paciente(ctx, id))
        }),
        // listarPlantillasDocumento() → PlantillaDocumentoDto[]
        "listarPlantillasDocumento" => {
            responder(|| con_contexto(estado, documentos::listar_plantillas))
        }
        // vistaDocumento(codigo: string, pacienteId: number, firmante?: { nombre: string; dniNie?: string; calidad: 'paciente' | 'representante_legal' | 'guardador_de_hecho'; contactoId?: number }) → VistaDocumento
        "vistaDocumento" => responder(|| {
            let codigo: String = arg(args, 0)?;
            let paciente_id: f64 = arg(args, 1)?;
            let firmante: Option<FirmanteEntrada> = arg_opcional(args, 2)?;
            con_contexto(estado, |ctx| {
                documentos::vista_documento(ctx, &codigo, paciente_id, firmante.as_ref())
            })
        }),
        // registrarDocumentoFirmado(codigo: string, pacienteId: number, firmante: { nombre: string; dniNie?: string; calidad: 'paciente' | 'representante_legal' | 'guardador_de_hecho'; contactoId?: number }, opciones?: { sustituir?: boolean; motivo?: string }) → { id: number }
        "registrarDocumentoFirmado" => responder(|| {
            let codigo: String = arg(args, 0)?;
            let paciente_id: f64 = arg(args, 1)?;
            let firmante: Option<FirmanteEntrada> = arg_opcional(args, 2)?;
            let opciones: Option<OpcionesRegistroDocumento> = arg_opcional(args, 3)?;
            con_contexto(estado, |ctx| {
                documentos::registrar_firmado(
                    ctx,
                    &codigo,
                    paciente_id,
                    firmante.as_ref(),
                    opciones.as_ref(),
                )
            })
        }),
        // revocarDocumento(id: number, motivo: string) → null
        "revocarDocumento" => responder(|| {
            let id: f64 = arg(args, 0)?;
            let motivo: Option<String> = arg_opcional(args, 1)?;
            con_contexto(estado, |ctx| {
                documentos::revocar(ctx, id, motivo.as_deref().unwrap_or(""))
            })
        }),
        // estadoConsentimientos(pacienteId: number) → EstadoConsentimientosDto
        "estadoConsentimientos" => responder(|| {
            let paciente_id: f64 = arg(args, 0)?;
            con_contexto(estado, |ctx| {
                documentos::estado_consentimientos_dto(ctx, paciente_id)
            })
        }),
        // gestionarDocumentosSinFirma(p: PeticionGestionSinFirma) → ResultadoGestionSinFirma
        "gestionarDocumentosSinFirma" => responder(|| {
            let p: Option<PeticionGestionSinFirma> = arg_opcional(args, 0)?;
            con_contexto(estado, |ctx| {
                documentos::gestionar_sin_firma(ctx, p.as_ref())
            })
        }),
        // obtenerEntrega(preparacionId: number) → EntregaDto | null
        "obtenerEntrega" => responder(|| {
            let id: f64 = arg(args, 0)?;
            con_contexto(estado, |ctx| entrega::obtener_entrega(ctx, id))
        }),
        // comprobarEntrega(preparacionId: number) → ComprobacionEntrega
        "comprobarEntrega" => responder(|| {
            let id: f64 = arg(args, 0)?;
            con_contexto(estado, |ctx| entrega::comprobar_entrega(ctx, id))
        }),
        // vistaJustificanteEntrega(preparacionId: number) → VistaImprimible
        "vistaJustificanteEntrega" => responder(|| {
            let id: f64 = arg(args, 0)?;
            con_contexto(estado, |ctx| entrega::vista_justificante_entrega(ctx, id))
        }),
        // loteResidencia(p: PeticionLote) → LoteResidenciaDto
        "loteResidencia" => responder(|| {
            let p: Option<PeticionLote> = arg_opcional(args, 0)?;
            con_contexto(estado, |ctx| residencia::lote_residencia(ctx, p.as_ref()))
        }),
        // entregarLoteResidencia(p: PeticionEntregaLote) → ResultadoEntregaLote
        "entregarLoteResidencia" => responder(|| {
            let p: Option<PeticionEntregaLote> = arg_opcional(args, 0)?;
            con_contexto(estado, |ctx| residencia::entregar_lote(ctx, p.as_ref()))
        }),
        // vistaHojaLote(p: PeticionLote) → VistaImprimible
        "vistaHojaLote" => responder(|| {
            let p: Option<PeticionLote> = arg_opcional(args, 0)?;
            con_contexto(estado, |ctx| residencia::vista_hoja_lote(ctx, p.as_ref()))
        }),
        // vistaJustificanteLote(albaranId: number) → VistaImprimible
        "vistaJustificanteLote" => responder(|| {
            let id: f64 = arg(args, 0)?;
            con_contexto(estado, |ctx| residencia::vista_justificante_lote(ctx, id))
        }),
        // buscarPorLote(p: { lote: string; cn?: string }) → ResultadoBuscarLote
        "buscarPorLote" => responder(|| {
            let p: Option<PeticionBuscarLote> = arg_opcional(args, 0)?;
            con_contexto(estado, |ctx| flujo::buscar_por_lote(ctx, p.as_ref()))
        }),
        // listarAlertasCalidad() → AlertaCalidadDto[]
        "listarAlertasCalidad" => responder(|| con_contexto(estado, flujo::listar_alertas_calidad)),
        // previsualizarAlertaCalidad(a: AlertaCalidadEntrada) → AfectadosAlerta
        "previsualizarAlertaCalidad" => responder(|| {
            let a: AlertaCalidadEntrada = arg(args, 0)?;
            con_contexto(estado, |ctx| alertas::previsualizar_alerta(ctx, &a))
        }),
        // afectadosAlertaCalidad(id: number) → AfectadosAlerta
        "afectadosAlertaCalidad" => responder(|| {
            let id: f64 = arg(args, 0)?;
            con_contexto(estado, |ctx| alertas::afectados_alerta(ctx, id))
        }),
        // vistaAfectadosAlerta(id: number) → VistaImprimible
        "vistaAfectadosAlerta" => responder(|| {
            let id: f64 = arg(args, 0)?;
            con_contexto(estado, |ctx| alertas::vista_afectados_alerta(ctx, id))
        }),
        // consultarBlisteres(f?: FiltroBlisteres) → PaginaBlisteres
        "consultarBlisteres" => responder(|| {
            let f: Option<FiltroBlisteres> = arg_opcional(args, 0)?;
            con_contexto(estado, |ctx| flujo::consultar_blisteres(ctx, f.as_ref()))
        }),
        // colaRevision(p?: { texto?: string; centroId?: number }) → TarjetaCola[]
        "colaRevision" => responder(|| {
            let p: Option<PeticionCola> = arg_opcional(args, 0)?;
            con_contexto(estado, |ctx| flujo::cola_revision(ctx, p.as_ref()))
        }),
        // ultimosDatosCaja(p: { pacienteId: number; cn: string; envasesReparto: number[] }) → UltimosDatosCaja | null
        "ultimosDatosCaja" => responder(|| {
            let p: Option<PeticionUltimosDatos> = arg_opcional(args, 0)?;
            con_contexto(estado, |ctx| flujo::ultimos_datos_caja(ctx, p.as_ref()))
        }),
        // opcionesSustitucion(tratamientoId: number) → OpcionesSustitucionDto
        "opcionesSustitucion" => responder(|| {
            let id: f64 = arg(args, 0)?;
            con_contexto(estado, |ctx| flujo::opciones_sustitucion(ctx, id))
        }),
        // listarAlbaranes(centroId?: number) → AlbaranResumen[]
        "listarAlbaranes" => responder(|| {
            let c: Option<f64> = arg_opcional(args, 0)?;
            con_contexto(estado, |ctx| flujo::listar_albaranes(ctx, c))
        }),
        // vistaAlbaranEntrega(albaranId: number) → VistaImprimible
        "vistaAlbaranEntrega" => responder(|| {
            let id: f64 = arg(args, 0)?;
            con_contexto(estado, |ctx| flujo::vista_albaran_entrega(ctx, id))
        }),
        _ => return None,
    })
}
