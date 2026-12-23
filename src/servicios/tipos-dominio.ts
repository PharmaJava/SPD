/**
 * Tipos del dominio que viajan por el contrato (`api.ts`). Las reglas viven en Rust (`src-tauri/dominio`, crate
 * spd-dominio); estos tipos son la FORMA de lo que el programa devuelve, copiada sin cambios de los antiguos
 * `src/dominio/*.ts` (retirados con Electron; cada bloque dice de qué fichero salió). Sólo tipos: este fichero no genera código.
 *
 * La interfaz no los importa de aquí: los toma de `api.ts`, que los reexporta.
 */

// ── tipos.ts: TomaDia
/** Unidades de un día y momento. */
export interface TomaDia { fecha: string; momentoId: number; unidades: number }

// ── preparacion.ts: TomaPreparacion
export interface TomaPreparacion extends TomaDia { tratamientoId: number }

// ── preparacion.ts: CodigoBloqueo
/**
 * Códigos de bloqueo ESTABLES (se pueden guardar, traducir y probar).
 * Añadir códigos está permitido; renombrar uno es un cambio de contrato.
 */
export type CodigoBloqueo =
  | 'ENTRADA_INVALIDA' | 'PERIODO_INVALIDO' | 'FECHA_PREPARACION_INVALIDA' | 'PREPARACION_POSTERIOR_AL_INICIO'
  | 'MOMENTOS_INVALIDOS' | 'DISPOSICION_INVALIDA' | 'TRATAMIENTO_REPETIDO' | 'PAUTA_INVALIDA'
  | 'MOMENTO_INEXISTENTE' | 'TOMA_SIN_CELDA' | 'ENVASE_DE_OTRO_TRATAMIENTO' | 'REPARTO_ERROR'
  | 'APARTE_CAJA_CADUCADA' | 'APARTE_ALERTA_CALIDAD' | 'PAUTA_CON_HUECOS'
  | 'UNIDADES_INSUFICIENTES' | 'UNIDADES_NO_CUADRAN' | 'CAJA_CADUCA_EN_PERIODO' | 'NADA_QUE_PREPARAR'
  | 'SIN_LOTES_USADOS' | 'VALIDEZ_EXTENDIDA_NO_ACTIVADA' | 'JUSTIFICACION_FALTA' | 'CADUCIDAD_INVALIDA'
  | 'PERIODO_NO_CABE' | 'ROL_NO_PUEDE_VALIDAR' | 'CONSENTIMIENTO_NO_VIGENTE' | 'ERROR_INTERNO'
  | 'DESCRIPCION_FISICA_SIN_CONFIRMAR' | 'ALERGIA_SIN_CONFIRMAR' | 'PERIODO_SOLAPADO' | 'FECHA_PREPARACION_FUTURA'
  | 'OMISION_INVALIDA' | 'OMISION_SIN_ACEPTAR' | 'SUSTITUCION_INVALIDA' | 'PREPARACION_DESACTUALIZADA';

// ── preparacion.ts: Bloqueo
export interface Bloqueo { codigo: CodigoBloqueo; texto: string }

// ── preparacion.ts: LineaReparto
/** Una línea del reparto: de qué caja (y lote) sale cada toma. */
export interface LineaReparto {
  tratamientoId: number;
  nombre: string;
  fecha: string;
  momentoId: number;
  envaseId: number;
  unidades: number;
  lote: string;
  caducidad: string;
  /** CN de la caja. Lo añade `evaluarPreparacion` (no está en el dominio). */
  cn?: string;
}

// ── caducidad-spd.ts: ResultadoCaducidad
export interface ResultadoCaducidad {
  ok: boolean;
  /** Último día de administración permitido (= caducidad del SPD): preparación + validez − 1 días. */
  caducidadSpd?: string;
  limitadaPor?: 'validez' | 'lote';
  /** Validez superior a la estándar: hay que marcarla en la preparación. */
  fueraDeEstandar: boolean;
  avisos: string[];
  errores: string[];
}

// ── tipos.ts: MomentoToma
/** Momentos de toma definidos por el farmacéutico. */
export interface MomentoToma { id: number; nombre: string; orden: number; hora?: string }

// ── disposicion-blister.ts: FilaBlister
export interface FilaBlister { fecha: string | null; diaSemana: number | null }   // 1 = lunes … 7 = domingo

// ── disposicion-blister.ts: CeldaBlister
export interface CeldaBlister { fila: number; columna: number; fecha: string | null; momentoId: number; usada: boolean }

// ── disposicion-blister.ts: MapaBlister
export interface MapaBlister {
  indice: number;               // 0, 1, 2… dentro del periodo
  desde: string;
  hasta: string;
  filas: FilaBlister[];
  columnas: MomentoToma[];
  celdas: CeldaBlister[];       // fila a fila
}

// ── preparacion.ts: CodigoAviso
export type CodigoAviso =
  | 'APARTE_NO_EMBLISTABLE' | 'A_DEMANDA' | 'PAUTA_SIN_COBERTURA' | 'SIN_TOMAS_EN_PERIODO' | 'CAJA_EXCLUIDA_POR_CADUCIDAD' | 'CAJA_SIN_UNIDADES'
  | 'TOMA_DOS_LOTES' | 'REPARTO_AVISO' | 'PAUTA_AVISO' | 'VALIDEZ_FUERA_DE_ESTANDAR' | 'CADUCIDAD_AVISO'
  | 'POSIBLE_ALERGIA' | 'ALERGIA_GRUPO_NO_COMPROBABLE' | 'BORRADOR_SOLAPADO' | 'CONSENTIMIENTO_NO_EXIGIDO'
  | 'MEDICAMENTO_OMITIDO' | 'MEDICAMENTO_SUSTITUIDO' | 'APARTE_SIN_POSOLOGIA' | 'PAUTA_TERMINADA';

// ── preparacion.ts: Aviso (aquí AvisoPreparacion: el «Aviso» del contrato es el de la entrada de envases)
export interface AvisoPreparacion { codigo: CodigoAviso; texto: string }

// ── preparacion.ts: ResultadoPreparacion
export interface ResultadoPreparacion {
  /** true sólo si `bloqueos` está vacío. */
  validable: boolean;
  bloqueos: Bloqueo[];
  avisos: AvisoPreparacion[];
  /** Resultado de calcularCaducidadSpd; ausente si no se pudo ni calcular (sin lotes, fechas inválidas). */
  caducidadSpd?: ResultadoCaducidad;
  /** Último día de administración (desde + dias − 1); ausente si el periodo no es válido. */
  finPeriodo?: string;
  lineasReparto: LineaReparto[];
  /** Unidades que pide la pauta en el periodo (sólo emblistables). */
  unidadesEsperadas: number;
  /** Unidades repartidas a cajas. Tiene que ser igual a las esperadas. */
  unidadesAsignadas: number;
  /** Cuánto falta por tratamiento (sólo los que faltan). */
  faltantes: { tratamientoId: number; nombre: string; faltan: number }[];
  /** Tomas calculadas de los tratamientos emblistables (vacío si la pauta no es válida). */
  tomas: TomaPreparacion[];
  /**
   * Medicación «aparte»: no entra en el blíster pero sale en la etiqueta. `ademanda`: pauta «si precisa»
   * (PRN) de un tratamiento marcado emblistable: se lista siempre, nunca se omite. `texto`: lo que se imprime.
   */
  aparte: { tratamientoId: number; nombre: string; ademanda?: boolean; texto?: string }[];
  mapas: MapaBlister[];
  /** Medicamentos que NO van en este blíster (con su motivo). En la etiqueta: «medicamento saltado (*)». */
  omitidos?: Omitido[];
  /** Medicamentos sustituidos por otro equivalente en este blíster. */
  sustituciones?: SustitucionAplicada[];
}

// ── cambios_blister.rs
export interface Omitido { tratamientoId: number; nombre: string; motivo: string }
export interface SustitucionAplicada {
  tratamientoId: number; nombre: string; cnOriginal: string; nombreOriginal: string;
  cnSustituto: string; nombreSustituto: string; motivo: string; aparienciaCambia: boolean;
}
export interface Equivalencia { equivalente: boolean; motivos: string[]; aparienciaCambia: boolean }

// ── llenado.rs: llenado por medicamento
export interface CeldaLlenado {
  mapa: number; fila: number; columna: number; fecha: string; momentoId: number; unidades: number;
  /** Cantidad como se lee en la mesa: «2», «½», «1½». */
  cantidad: string;
  envaseId: number; lote: string;
}
/** Prerrevisión: unidades totales de un alvéolo (todos los medicamentos). */
export interface TotalAlveolo { mapa: number; fila: number; columna: number; unidades: number; cantidad: string }
export interface LoteDelPaso { envaseId: number; cn: string; lote: string; caducidad: string; celdas: number }
export interface PasoLlenado {
  tratamientoId: number; nombre: string; celdas: CeldaLlenado[];
  /** «1 × 7 · 0,5 × 14». */
  resumen: string;
  lotes: LoteDelPaso[]; unidadesTotal: number;
}

// ── otra_caja.rs: otra caja a mitad del llenado
export interface CajaDelAlveolo { envaseId: number; lote: string; unidades: number; cantidad: string }
/** Alvéolo que estaba marcado como puesto y vuelve a pendiente porque ahora va con otra caja (otro lote). */
export interface AlveoloReabierto {
  clave: string; tratamientoId: number; nombre: string; mapa: number; fila: number; columna: number;
  fecha: string; momentoId: number; antes: CajaDelAlveolo[]; ahora: CajaDelAlveolo[];
}
export interface ConciliacionLlenado { hechos: string[]; lineasHechas: string[]; reabiertos: AlveoloReabierto[] }

// ── entrada-envase.ts: Aviso
/** Aviso de la entrada de un envase (código y texto para la persona). */
export interface Aviso { codigo: string; texto: string }

// ── descripcion-fisica.ts: Ranura
export type Ranura = 'ninguna' | 'una_cara' | 'ambas_caras' | 'sin_dato';

// ── descripcion-fisica.ts: TipoForma
export type TipoForma = 'comprimido' | 'capsula' | 'gragea' | 'otro';

// ── descripcion-fisica.ts: PropuestaDescripcion
export interface PropuestaDescripcion {
  colores: string[];
  forma: string | null;
  ranura: Ranura;
  /** Siempre 'desconocido': sólo lo decide el farmacéutico. */
  ranuraDivisible: 'desconocido';
  marcas: string[];
  tipo: TipoForma | null;
  recubierto: boolean | null;
  avisos: string[];
  textoOriginal: string;
}

// ── aptitud-spd.ts: EstadoAptitud
/** Propuesta del motor: el farmacéutico puede corregirla y su decisión manda. */
export type EstadoAptitud = 'apto' | 'precaucion' | 'no_apto';

// ── aptitud-spd.ts: Clasificacion
export interface Clasificacion {
  estado: EstadoAptitud;
  /** Clasifica el motivo (forma, dosis_variable, citotoxico, margen_estrecho…). */
  categoria: string;
  motivo: string;
  fuente: string;
  /** Siempre 'motor': es una propuesta que el farmacéutico puede corregir. */
  decidePor: 'motor';
}

// ── alertas-calidad.ts: AlertaCalidad
export interface AlertaCalidad {
  referencia: string;
  cn?: string;
  lote?: string;
  fecha?: string;
  descripcion?: string;
}

// ── alertas-calidad.ts: Actuacion
export type Actuacion = 'retirar_envase' | 'rehacer_blister_no_entregado' | 'avisar_paciente_entregado';

// ── alertas-calidad.ts: PreparacionAfectada
export interface PreparacionAfectada {
  preparacionId: number;
  pacienteId: number;
  estado: string;
  entregado: boolean;
  entregadoEn: string | null;
  envaseIds: number[];
  /** null si la preparación está anulada y nunca se entregó: no hay nada que hacer. */
  actuacion: Actuacion | null;
}

// ── tipos.ts: Envase
/** Una caja custodiada. */
export interface Envase {
  id: number;
  tratamientoId: number;
  cn: string;                          // 6 dígitos
  lote: string;
  caducidad: string;                   // AAAA-MM-DD
  numeroSerie?: string;
  unidadesRestantes: number;
  estado: 'en_uso' | 'agotado' | 'devuelto' | 'retirado' | 'desechado';
  /** Paciente al que pertenece la caja (la trazabilidad inversa lo necesita para las cajas «aparte»). */
  pacienteId?: number;
  /** true = caja de un tratamiento no emblistable («aparte»: insulina, jarabes…): no pasa por preparacion_linea. */
  aparte?: boolean;
}

// ── alertas-calidad.ts: TrazabilidadAlerta
export interface TrazabilidadAlerta {
  alerta: AlertaCalidad;
  /** Todos los envases custodiados que casan (cualquier estado). */
  envases: Envase[];
  /** Los que siguen `en_uso`: hay que apartarlos (actuación 'retirar_envase'). */
  envasesARetirar: number[];
  preparaciones: PreparacionAfectada[];
  /** Pacientes con un blíster ya entregado que usó un envase afectado. */
  pacientesAAvisar: number[];
  /**
   * Cajas «aparte» (no emblistables: insulina, jarabes…) afectadas. No pasan por
   * preparacion_linea; su paciente consta en la propia caja y se AVISA siempre
   * (puede habérsele entregado ya aparte).
   */
  envasesAparte: { envaseId: number; pacienteId: number; estado: string }[];
  /** true si la alerta es por CN y no hay ninguna caja con ese CN en el sistema (informativo, no es un visto bueno). */
  sinCajasEnSistema: boolean;
  avisos: string[];
}

// ── actualizaciones.ts: VersionPublicada
export interface VersionPublicada {
  version: string; etiqueta: string; fecha: string | null; urlPagina: string;
  esActual: boolean; esAnterior: boolean;
  instalador: { nombre: string; url: string; tamano: number; sha256: string | null } | null;
}

// ── etiquetas-hoja.ts: PosicionLibre
export interface PosicionLibre { fila: number; columna: number }

// ── etiquetas-hoja.ts: RejillaHoja
export interface RejillaHoja {
  columnas: number;
  filas: number;
  anchoMm: number;
  altoMm: number;
  margenSupMm: number;
  margenIzqMm: number;
  separacionHMm: number;
  separacionVMm: number;
}

// ── etiquetas-hoja.ts: ModoImpresion
export type ModoImpresion = 'rollo' | 'hoja' | 'ajustable';

// ── etiquetas-hoja.ts: ConfigImpresion
export interface ConfigImpresion {
  modo: ModoImpresion;
  rollo: { anchoMm: number; altoMm: number };
  hoja: RejillaHoja & { primeraLibre: PosicionLibre };
  ajustable: { escalaPct: number; dxMm: number; dyMm: number };
}

// ── etiquetas-hoja.ts: HtmlComponer
export interface HtmlComponer {
  /** HTML listo para imprimir o guardar en PDF. Vacío si hay problemas bloqueantes. */
  html: string;
  /** Tamaño de página (mm) con el que hay que imprimir o exportar: el mismo para vista previa, impresión y PDF. */
  anchoMm: number;
  altoMm: number;
  paginas: number;
  etiquetas: number;
  problemas: string[];
  avisos: string[];
  /** Sólo modo hoja: primera posición libre tras imprimir. */
  siguiente?: PosicionLibre;
}

// ── etiquetas-hoja.ts: PlantillaHoja
export interface PlantillaHoja { id: string; nombre: string; rejilla: RejillaHoja }

// ── origen-paciente.ts: TipoCentro (antes `(typeof TIPOS_CENTRO)[number]`; mismo orden que TIPOS_CENTRO)
export type TipoCentro =
  | 'residencia_mayores' | 'salud_mental' | 'infantil_menores' | 'discapacidad'
  | 'hospital' | 'sociosanitario' | 'penitenciario' | 'otro';

// ── origen-paciente.ts: OrigenPaciente
export type OrigenPaciente = 'individual' | 'centro';

// ── origen-paciente.ts: ResumenOrigen
export interface ResumenOrigen {
  total: number;
  individuales: number;
  /** Un elemento por cada tipo de centro (aunque sea 0), en el orden de TipoCentro. */
  porTipo: { tipo: TipoCentro; etiqueta: string; pacientes: number; centros: number }[];
  porCentro: { centroId: number; nombre: string; tipo: TipoCentro; pacientes: number }[];
}

// ── gs1.ts: LecturaGS1
export interface LecturaGS1 {
  gtin?: string;
  cn?: string;              // 6 dígitos, sin dígito de control
  caducidad?: string;       // AAAA-MM-DD
  fabricacion?: string;     // AAAA-MM-DD, AI (11)
  lote?: string;
  serie?: string;
  nhrn?: string;            // AI (712) tal cual
  ambiguo: boolean;
  candidatas: Record<string, string>[];   // si ambiguo, todas las lecturas válidas
  avisos: string[];
  errores: string[];
}
