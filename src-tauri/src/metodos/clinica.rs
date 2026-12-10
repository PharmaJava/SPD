//! Grupo «Clínica base» del contrato: `ApiClinica` hasta `importarAlertaCalidad`: panel, pacientes, centros, contactos,
//! salud, medicamentos, tratamientos, pautas y envases.
//!
//! Cada método tiene UNA entrada en `despachar`; mientras no esté portado responde `NO_IMPLEMENTADO`. Para portar
//! uno, sustituye su `no_implementado()` (ver el ejemplo en `metodos/mod.rs`). Este fichero es sólo de este grupo.

use serde_json::Value;

use super::no_implementado;
use crate::estado::EstadoApp;

/// Métodos del grupo, en el orden de `src/servicios/metodos.ts`.
pub const METODOS: &[&str] = &[
    "panelHoy",
    "listarPacientes",
    "obtenerPaciente",
    "guardarPaciente",
    "darDeBajaPaciente",
    "listarCentros",
    "guardarCentro",
    "obtenerOCrearCentro",
    "resumenOrigen",
    "listarContactos",
    "guardarContacto",
    "listarSalud",
    "guardarSalud",
    "buscarMedicamentos",
    "obtenerMedicamento",
    "guardarMedicamento",
    "analizarFichaTecnica",
    "fichasIncompletas",
    "listarTratamientos",
    "guardarTratamiento",
    "guardarPauta",
    "finalizarTratamiento",
    "listarEnvases",
    "comprobarEntradaEnvase",
    "registrarEnvase",
    "cerrarEnvase",
    "importarAlertaCalidad",
];

/// Estado propio del grupo. Lo que el grupo necesite guardar entre llamadas (hoy, nada).
#[derive(Default)]
pub struct EstadoGrupo {}

/// Atiende `metodo` si es de este grupo (`None` si no lo es).
pub fn despachar(estado: &EstadoApp, metodo: &str, args: &[Value]) -> Option<Value> {
    let _ = (estado, args);
    Some(match metodo {
        // panelHoy() → PanelHoy
        "panelHoy" => no_implementado(),
        // listarPacientes(filtro?: { texto?: string; estado?: EstadoPaciente | 'todos'; centroId?: number; origen?: OrigenPaciente; centroTipo?: TipoCentro }) → PacienteResumen[]
        "listarPacientes" => no_implementado(),
        // obtenerPaciente(id: number) → PacienteDto
        "obtenerPaciente" => no_implementado(),
        // guardarPaciente(p: NuevoPaciente) → PacienteDto
        "guardarPaciente" => no_implementado(),
        // darDeBajaPaciente(id: number, motivo: string, estado: Exclude<EstadoPaciente, 'activo'>) → PacienteDto
        "darDeBajaPaciente" => no_implementado(),
        // listarCentros() → CentroDto[]
        "listarCentros" => no_implementado(),
        // guardarCentro(c: Omit<CentroDto, 'id' | 'tipo' | 'activo'> & { id?: number; tipo?: TipoCentro; activo?: boolean }) → CentroDto
        "guardarCentro" => no_implementado(),
        // obtenerOCrearCentro(c: { nombre: string; tipo: TipoCentro }) → { centro: CentroDto; creado: boolean }
        "obtenerOCrearCentro" => no_implementado(),
        // resumenOrigen() → ResumenOrigen
        "resumenOrigen" => no_implementado(),
        // listarContactos(pacienteId: number) → ContactoDto[]
        "listarContactos" => no_implementado(),
        // guardarContacto(c: Omit<ContactoDto, 'id'> & { id?: number }) → ContactoDto
        "guardarContacto" => no_implementado(),
        // listarSalud(pacienteId: number) → SaludDatoDto[]
        "listarSalud" => no_implementado(),
        // guardarSalud(s: Omit<SaludDatoDto, 'id'> & { id?: number }) → SaludDatoDto
        "guardarSalud" => no_implementado(),
        // buscarMedicamentos(texto: string) → MedicamentoDto[]
        "buscarMedicamentos" => no_implementado(),
        // obtenerMedicamento(cn: string) → MedicamentoDto | null
        "obtenerMedicamento" => no_implementado(),
        // guardarMedicamento(m: Partial<MedicamentoDto> & { cn: string; nombre: string }, confirmarDescripcion?: boolean) → MedicamentoDto
        "guardarMedicamento" => no_implementado(),
        // analizarFichaTecnica(textoSeccion3: string, nombre?: string, formaFarmaceutica?: string) → { descripcion: PropuestaDescripcion; aptitud: Clasificacion | null }
        "analizarFichaTecnica" => no_implementado(),
        // fichasIncompletas() → MedicamentoDto[]
        "fichasIncompletas" => no_implementado(),
        // listarTratamientos(pacienteId: number, incluirFinalizados?: boolean) → TratamientoDto[]
        "listarTratamientos" => no_implementado(),
        // guardarTratamiento(t: { id?: number; pacienteId: number; principioActivo: string; dosisTexto?: string; cnPreferente?: string; indicacion?: string; emblistable: boolean; motivoNoEmblistable?: string; notaFarmaceutico?: string }) → TratamientoDto
        "guardarTratamiento" => no_implementado(),
        // guardarPauta(tratamientoId: number, pauta: PautaDto) → TratamientoDto
        "guardarPauta" => no_implementado(),
        // finalizarTratamiento(id: number, motivo: string) → TratamientoDto
        "finalizarTratamiento" => no_implementado(),
        // listarEnvases(pacienteId: number, incluirCerrados?: boolean) → EnvaseDto[]
        "listarEnvases" => no_implementado(),
        // comprobarEntradaEnvase(e: EntradaEnvaseParams) → ResultadoEntradaEnvase
        "comprobarEntradaEnvase" => no_implementado(),
        // registrarEnvase(e: EntradaEnvaseParams) → ResultadoEntradaEnvase
        "registrarEnvase" => no_implementado(),
        // cerrarEnvase(id: number, estado: 'devuelto' | 'retirado' | 'desechado', motivo: string) → EnvaseDto
        "cerrarEnvase" => no_implementado(),
        // importarAlertaCalidad(a: { referencia: string; cn?: string; lote?: string; fecha?: string; descripcion?: string; url?: string }) → TrazabilidadAlerta
        "importarAlertaCalidad" => no_implementado(),
        _ => return None,
    })
}
