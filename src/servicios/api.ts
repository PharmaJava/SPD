/**
 * CONTRATO ENTRE LA INTERFAZ Y EL PROGRAMA.
 *
 * Lo que la interfaz puede pedir. En Tauri cada método viaja por el único comando
 * `invocar` (src-tauri/src/comandos.rs); en desarrollo/pruebas viaja por HTTP al
 * servidor de desarrollo en Rust (src-tauri/dev-servidor), que llama al mismo despacho.
 * Los datos son JSON puro: nada de Date, Map ni undefined dentro de arrays; las fechas son cadenas ISO (AAAA-MM-DD o AAAA-MM-DDTHH:MM:SSZ).
 *
 * Reglas del contrato:
 *  - TODO método devuelve `Resultado<T>`; nunca lanza hacia la interfaz.
 *  - La interfaz NO calcula reglas clínicas ni de caducidad: las decide el dominio
 *    (src-tauri/dominio, crate spd-dominio) y llegan ya resueltas (bloqueos, avisos, mapas…).
 *  - Ningún método devuelve datos de un paciente sin sesión iniciada; los que leen la
 *    ficha de un paciente dejan rastro en la auditoría.
 */
import type {
  ResultadoPreparacion, Aviso, PropuestaDescripcion, Clasificacion, TrazabilidadAlerta, VersionPublicada,
  ConfigImpresion, ModoImpresion, HtmlComponer, PlantillaHoja, RejillaHoja, PosicionLibre,
  TipoCentro, OrigenPaciente, ResumenOrigen, LecturaGS1, TomaDia, Bloqueo, MapaBlister, CeldaBlister,
  Omitido, SustitucionAplicada, Equivalencia, PasoLlenado, CeldaLlenado, LoteDelPaso, TotalAlveolo,
  CajaDelAlveolo, AlveoloReabierto, ConciliacionLlenado,
} from './tipos-dominio.ts';

export type { TipoCentro, OrigenPaciente, ResumenOrigen };
// Tipos del dominio que viajan por el contrato (tipos-dominio.ts): la interfaz los toma de aquí.
export type {
  ResultadoPreparacion, Aviso, PropuestaDescripcion, Clasificacion, TrazabilidadAlerta, VersionPublicada,
  ConfigImpresion, ModoImpresion, HtmlComponer, PlantillaHoja, RejillaHoja, PosicionLibre, LecturaGS1, TomaDia, Bloqueo,
  MapaBlister, CeldaBlister, Omitido, SustitucionAplicada, Equivalencia, PasoLlenado, CeldaLlenado, LoteDelPaso, TotalAlveolo,
  CajaDelAlveolo, AlveoloReabierto, ConciliacionLlenado,
};

export type Resultado<T> = { ok: true; datos: T } | { ok: false; error: string; codigo?: string };

export type RolUsuario = 'titular' | 'farmaceutico' | 'tecnico' | 'administrativo';
export type EstadoPaciente = 'activo' | 'pausado' | 'baja' | 'fallecido';
export type EstadoPreparacion = 'borrador' | 'preparado' | 'validado' | 'entregado' | 'anulado';

// ───────────────────────────── Sistema ─────────────────────────────

export interface UsuarioPublico { id: number; nombre: string; iniciales: string; rol: RolUsuario }
/** Fila de la gestión de usuarios: también los desactivados (no se borra a nadie: su nombre sigue en el historial). */
export interface UsuarioGestion extends UsuarioPublico {
  numColegiado: string | null;
  activo: boolean;
  /** Cuándo se desactivó. */
  bajaEn: string | null;
  /** El programa se abre solo con este usuario, sin pedir nada. */
  entraSolo: boolean;
}
export type UsuarioGestionado = UsuarioGestion & { avisos?: string[] };

export interface EstadoSistema {
  /** ¿Existe ya una base de datos creada (primer uso hecho)? */
  inicializado: boolean;
  /** ¿Se ha introducido la contraseña de la farmacia en esta ejecución? */
  desbloqueado: boolean;
  sesion: UsuarioPublico | null;
  version: string;
  /** Aviso de seguridad al desbloquear (p. ej. posible restauración de una copia antigua). Se borra al bloquear. */
  avisoSeguridad?: string | null;
  /** Carpeta donde viven los datos cifrados (informativo). */
  rutaDatos: string;
  /** Segundos de espera antes de poder volver a probar la contraseña (0 = ya se puede; sin contraseña de arranque siempre 0). */
  esperaIntento: number;
  /** Cómo se protege la clave de los datos: con contraseña, o sin ella (ligada al usuario de Windows). null si aún no hay datos. */
  modoAcceso: 'contrasena' | 'sistema' | null;
  /** ¿Puede este equipo usar el modo sin contraseña (almacén de claves de Windows)? Si no, `motivoSistemaNoDisponible` lo explica. */
  accesoSistemaDisponible: boolean;
  motivoSistemaNoDisponible?: string;
}

export interface DatosFarmacia {
  nombre: string; titular: string; nif?: string | null; direccion?: string | null; codigoPostal?: string | null;
  municipio?: string | null; provincia?: string | null; comunidadAutonoma?: string | null; telefono?: string | null;
  email?: string | null; numeroAutorizacion?: string | null; spdDeclaracionFecha?: string | null; spdDeclaracionRef?: string | null;
  rgpdResponsable?: string | null; rgpdContacto?: string | null; rgpdDpd?: string | null;
}

export interface MomentoTomaDto { id: number; nombre: string; hora?: string | null; orden: number; activo: boolean }

export interface Ajustes {
  /** Validez estándar del SPD en días (por defecto 14). */
  diasValidezSpd: number;
  /** ¿Se permite preparar hasta 30 días (desviación asumida, con justificación)? */
  validezExtendidaPermitida: boolean;
  /**
   * ¿Se exigen los consentimientos para validar un SPD? Por defecto SÍ. Sólo el titular lo cambia, con motivo (queda auditado).
   * Si se desactiva, la farmacia asume la responsabilidad de gestionarlos fuera del programa.
   */
  exigirConsentimientos: boolean;
  conservacionAniosTrasBaja: number;
  /** Minutos de inactividad antes de bloquear la pantalla. */
  bloqueoMinutos: number;
  /** Días que tiene que cubrir la lista «qué cajas pedir» (por defecto 14). Lo decide el farmacéutico. */
  diasPedido: number;
  /** Disposición del blíster por defecto. */
  inicioDia: 'convencional' | 'cronologico';
  rotar180: boolean;
  sentidoTomas: 'izquierda_derecha' | 'derecha_izquierda';
  posicionInicial: 'izquierda' | 'derecha';
  /** Lector de códigos: 'teclado' | 'serie', separador sustituto del GS (o ''), puerto y velocidad. */
  lector: { modo: 'teclado' | 'serie'; separadorGs: string; puerto?: string; baudios?: number };
  /** Impresora de etiquetas y de documentos (nombre de Windows) y plantilla activa. */
  impresoraEtiquetas?: string | null;
  impresoraDocumentos?: string | null;
  /** Modo de impresión de la etiqueta y sus parámetros (rollo, hoja de etiquetas, ajustable). Asociado a la impresora de etiquetas de la farmacia. */
  impresionEtiquetas?: ConfigImpresion;
  carpetaCopias?: string | null;
  /** ¿Se pide el PIN al elegir usuario / cambiar de usuario? Si no, basta elegir y confirmar con un clic. Sólo el titular, con motivo. */
  pedirPin: boolean;
  /** ¿Se pide elegir usuario al arrancar? Si no, entra solo `usuarioPredeterminadoId` (exige `pedirPin = false`). Sólo el titular, con motivo. */
  pedirUsuarioAlArrancar: boolean;
  usuarioPredeterminadoId: number | null;
  /** Al entregar: si recoge el propio paciente, ¿se puede registrar sin su DNI/NIE? Por defecto, no. Sólo el titular, con motivo. */
  documentoOpcionalSiRecogePaciente: boolean;
  /** Al entregar: ¿se admite un documento extranjero (u otro) sin validar la letra? Por defecto, no. Sólo el titular, con motivo. */
  admiteDocumentoExtranjero: boolean;
  /** Tarjeta semanal en uso (medidas, rótulos, días impresos, zona de la etiqueta y lote del material). null = sin configurar. */
  tipoBlister: TipoBlister | null;
  /** Calibración de la impresión en la tarjeta por impresora: { [nombre de la impresora]: { dxMm, dyMm } }. */
  calibracionTarjeta: Record<string, Calibracion>;
  /** Plantilla de etiqueta elegida: 'estandar', 'tarjeta_cabecera', 'tarjeta_contenido' o 'contenido_a4'. */
  plantillaEtiqueta: string;
}

/** Zona de la tarjeta donde va la etiqueta (mm desde la esquina superior izquierda de la tarjeta). */
export interface ZonaEtiqueta { xMm: number; yMm: number; anchoMm: number; altoMm: number }

/** Tipo de tarjeta de blíster (semanal: 7 filas). */
export interface TipoBlister {
  nombre: string;
  filas: number;
  columnas: number;
  /** Rótulo de cada columna, de izquierda a derecha visto DE FRENTE. */
  rotulosTomas: string[];
  /** ¿La tarjeta trae Lun … Dom impresos en las filas? Entonces la disposición es «días fijos de la semana». */
  diasImpresos: boolean;
  anchoTarjetaMm: number;
  altoTarjetaMm: number;
  zonaEtiqueta: ZonaEtiqueta;
  /** Lote del material de la tarjeta en uso (se anota en cada preparación). */
  loteMaterial: string;
  /** Medidas de la cazoleta, para la mesa de luz (opcional). */
  cazoleta?: Cazoleta;
}

/** Medidas de la cazoleta (mm desde la esquina superior izquierda de la tarjeta vista de frente). */
export interface Cazoleta { xMm: number; yMm: number; anchoAlveoloMm: number; altoAlveoloMm: number; separacionXMm: number; separacionYMm: number }

/** Celda que la mesa de luz enciende: fila (día) y columna (toma) del mapa y la cantidad como se lee («1», «½»). */
export interface CeldaIluminada { fila: number; columna: number; cantidad: string }

/** Alvéolo de la mesa de luz (mm desde el primer alvéolo). `xEspejoMm`: su posición si se llena por detrás. */
export interface AlveoloMesa { fila: number; columna: number; xMm: number; xEspejoMm: number; yMm: number; anchoMm: number; altoMm: number; encendido: boolean; cantidad?: string }

/** Lo que dibuja la mesa de luz: sólo la cuadrícula y las cantidades (ningún dato del paciente). */
export interface DibujoMesa { anchoMm: number; altoMm: number; filas: number; columnas: number; alveolos: AlveoloMesa[]; encendidos: number }

/** Cuánto mover lo impreso (mm, + derecha / + abajo) para que caiga donde debe. */
export interface Calibracion { dxMm: number; dyMm: number }

/** Plantilla de etiqueta que se puede elegir. */
export interface PlantillaElegible { id: string; nombre: string; descripcion: string; deTarjeta: boolean }

/** Etiqueta de una tarjeta de la preparación (la `indice` de `tarjetas`), del tamaño de la plantilla. */
export interface VistaTarjeta extends VistaImprimible {
  avisos: string[];
  tarjetas: number;
  indice: number;
  anchoMm: number;
  altoMm: number;
}

export interface PrimerUso {
  farmacia: DatosFarmacia;
  titular: { nombre: string; iniciales: string; pin: string };
  /** Contraseña de arranque. Obligatoria salvo con `sinContrasena`. */
  contrasena?: string;
  /** Primer uso SIN contraseña de arranque (clave ligada al usuario de Windows). Exige `reconoceRiesgoSinContrasena` y que no haya `contrasena`. */
  sinContrasena?: boolean;
  reconoceRiesgoSinContrasena?: boolean;
  momentos: { nombre: string; hora?: string }[];
}
export interface ResultadoPrimerUso {
  /** Clave de recuperación en texto (grupos de 4). Se muestra UNA vez. */
  claveRecuperacion: string;
  /** URI otpauth:// para guardarla en una app de autenticación. */
  uriAutenticador: string;
}

export interface EntradaAuditoriaDto {
  id: number; momento: string; usuario: string | null; accion: string; entidad: string; entidadId: string | null;
  motivo: string | null; resumen: string;
}
export interface EstadoCopias { ultima: string | null; atrasada: boolean; carpeta: string | null; total: number }
export interface CopiaDto {
  nombre: string; fecha: string; tamano: number;
  origen: 'automatica' | 'manual' | 'antes_actualizar' | 'antes_restaurar' | 'antes_cambio_acceso' | 'desconocido';
  motivo: string | null; versionApp: string | null; esquema: number | null;
  /** false si la copia es de un esquema posterior al de este programa, está vacía… */
  restaurable: boolean; avisoRestauracion: string | null;
}
export interface ResultadoRestauracion { copiaPrevia: string; entradasAuditoriaPerdidas: number; aviso: string }
export interface PreferenciasActualizaciones { comprobarAlArrancar: boolean; versionIgnorada: string | null; ultimaComprobacion: string | null; versionActual: string }
export interface ResultadoBusquedaActualizacion {
  estado: 'al_dia' | 'sin_instalador' | 'ignorada' | 'pospuesta' | 'cancelada' | 'instalando';
  versionNueva: string | null; mensaje: string;
}

export interface ApiSistema {
  estado(): Promise<Resultado<EstadoSistema>>;
  primerUso(datos: PrimerUso): Promise<Resultado<ResultadoPrimerUso>>;
  desbloquear(contrasena: string): Promise<Resultado<EstadoSistema>>;
  /** Si el fichero principal está dañado y hay copia válida (error FICHERO_DANADO_COPIA_DISPONIBLE): restaura la copia. */
  desbloquearConCopia(contrasena: string): Promise<Resultado<EstadoSistema & { aviso: string }>>;
  /** Abre unos datos «sin contraseña de arranque» con el almacén de claves de Windows. Si no puede (otro usuario/equipo): CLAVE_SISTEMA_ILEGIBLE → clave de recuperación. */
  desbloquearConSistema(): Promise<Resultado<EstadoSistema>>;
  /**
   * Restablece el acceso con la clave de recuperación (texto). Con contraseña de arranque hay que dar `nuevaContrasena`; sin ella
   * (modo sistema) es opcional: si no se da, los datos se vuelven a ligar al usuario de Windows de ahora.
   */
  recuperar(claveRecuperacion: string, nuevaContrasena?: string): Promise<Resultado<EstadoSistema>>;
  /**
   * Contraseña → SIN contraseña de arranque. Sólo el titular; pide la contraseña actual, un motivo (≥ 5 letras) y `confirmo: true`
   * (ha leído el aviso). Hace antes una copia de seguridad. No rota la clave de recuperación.
   */
  quitarContrasenaArranque(contrasenaActual: string, motivo: string, confirmo: boolean): Promise<Resultado<EstadoSistema>>;
  /** Sin contraseña → contraseña. Sólo el titular; motivo ≥ 5 letras. ROTA la clave de datos: devuelve la clave de recuperación NUEVA. */
  ponerContrasenaArranque(nueva: string, motivo: string): Promise<Resultado<ResultadoPrimerUso>>;
  bloquear(): Promise<Resultado<EstadoSistema>>;
  /**
   * Cambia la contraseña y ROTA la clave de datos (recifra la base). Devuelve la clave de recuperación NUEVA: la anterior
   * deja de valer para el fichero actual. La interfaz la muestra y exige confirmarla. Las copias antiguas se siguen abriendo
   * con la contraseña (o la clave de recuperación) de cuando se hicieron.
   */
  cambiarContrasena(actual: string, nueva: string): Promise<Resultado<ResultadoPrimerUso>>;

  listarUsuarios(): Promise<Resultado<UsuarioPublico[]>>;
  /** `pin` es obligatorio salvo que el titular haya desactivado `pedirPin`. */
  iniciarSesion(usuarioId: number, pin?: string): Promise<Resultado<UsuarioPublico>>;
  cerrarSesion(): Promise<Resultado<null>>;
  /** `avisos`: no bloquean (p. ej. otro usuario con las mismas iniciales, que saldrían iguales en los registros impresos). */
  crearUsuario(u: { nombre: string; iniciales: string; rol: RolUsuario; numColegiado?: string; pin: string }): Promise<Resultado<UsuarioPublico & { avisos?: string[] }>>;
  /** Todos los usuarios, también los desactivados. Sólo el titular, como los cuatro siguientes: todos con motivo y auditados. */
  listarUsuariosGestion(): Promise<Resultado<UsuarioGestion[]>>;
  /** Deja de poder entrar y validar. Ni a uno mismo ni al último titular. Si el programa se abría con su cuenta, deja de hacerlo. */
  desactivarUsuario(id: number, motivo: string): Promise<Resultado<UsuarioGestionado>>;
  reactivarUsuario(id: number, motivo: string): Promise<Resultado<UsuarioGestionado>>;
  cambiarRolUsuario(id: number, rol: RolUsuario, motivo: string): Promise<Resultado<UsuarioGestionado>>;
  /** Pone un PIN nuevo a OTRA persona (el propio, con `cambiarMiPin`). */
  restablecerPin(id: number, pin: string, motivo: string): Promise<Resultado<UsuarioGestionado>>;
  /** Cada cual cambia su PIN escribiendo el actual, con el mismo límite de intentos que al entrar. */
  cambiarMiPin(actual: string, nuevo: string): Promise<Resultado<void>>;

  obtenerFarmacia(): Promise<Resultado<DatosFarmacia>>;
  guardarFarmacia(d: DatosFarmacia): Promise<Resultado<DatosFarmacia>>;
  /** Logo de la farmacia (data URL) o null. */
  obtenerLogoFarmacia(): Promise<Resultado<string | null>>;
  /** Sube (data URL PNG/JPEG, tamaño limitado) o quita (null) el logo. Sólo el titular; auditado. */
  guardarLogoFarmacia(dataUrl: string | null): Promise<Resultado<string | null>>;
  obtenerAjustes(): Promise<Resultado<Ajustes>>;
  /** `motivo` es obligatorio (mín. 5 caracteres) al activar la validez extendida: queda en la auditoría. */
  guardarAjustes(a: Partial<Ajustes> & { motivo?: string }): Promise<Resultado<Ajustes>>;
  listarMomentos(): Promise<Resultado<MomentoTomaDto[]>>;
  guardarMomentos(m: { id?: number; nombre: string; hora?: string; orden: number; activo?: boolean }[]): Promise<Resultado<MomentoTomaDto[]>>;

  listarAuditoria(filtro: { entidad?: string; entidadId?: string; limite?: number }): Promise<Resultado<EntradaAuditoriaDto[]>>;
  verificarAuditoria(): Promise<Resultado<{ ok: boolean; entradas: number; primerError?: string }>>;

  estadoCopias(): Promise<Resultado<EstadoCopias>>;
  /** Copia cifrada en la carpeta de copias (o la indicada). */
  crearCopia(carpeta?: string): Promise<Resultado<{ ruta: string }>>;
  /** Copias de la carpeta de copias propias, con fecha, versión del programa y motivo. */
  listarCopias(): Promise<Resultado<CopiaDto[]>>;
  /** Sólo el titular. Pide la contraseña de la farmacia; `contrasenaCopia` sólo si la copia es de antes de cambiarla. Hace antes una copia del estado actual. */
  restaurarCopia(nombre: string, contrasena: string, contrasenaCopia?: string): Promise<Resultado<ResultadoRestauracion>>;
}

// ───────────────────────────── Clínica ─────────────────────────────

export interface PacienteDto {
  id: number; idPublico: string; nombre: string; apellido1: string; apellido2?: string | null;
  fechaNacimiento?: string | null; sexo?: 'M' | 'H' | 'X' | null; dniNie?: string | null;
  cipAutonomico?: string | null; cipSns?: string | null; nass?: string | null; tsiCcaa?: string | null; aseguradora?: string | null;
  direccion?: string | null; codigoPostal?: string | null; municipio?: string | null; telefono?: string | null; telefono2?: string | null; email?: string | null;
  /** `planta`: sólo con centro, para agrupar a los residentes en el modo Residencia. */
  centroId?: number | null; planta?: string | null; habitacion?: string | null; necesitaBraille: boolean; letraGrande: boolean;
  estado: EstadoPaciente; motivoEstado?: string | null; altaEn: string; bajaEn?: string | null;
  proximaRevision?: string | null; notas?: string | null;
  /** Sólo en obtenerPaciente y si no está activo: desde qué día está pausado, de baja… (AAAA-MM-DD). */
  estadoDesde?: string | null;
  /** Sólo al guardar (guardarPaciente): avisos que no bloquean, p. ej. posible paciente duplicado (mismo nombre, apellidos y fecha de nacimiento). */
  avisos?: string[];
}
export type NuevoPaciente = Omit<PacienteDto, 'id' | 'idPublico' | 'altaEn' | 'bajaEn' | 'estado' | 'motivoEstado' | 'estadoDesde'> & { id?: number };

/** Fila de la lista de pacientes: lo que hace falta para decidir sin abrir la ficha. */
export interface PacienteResumen {
  id: number; nombreCompleto: string; estado: EstadoPaciente; centro?: string | null; planta?: string | null; habitacion?: string | null;
  /** Individual (sin centro) o procedente de un centro; `centroTipo` y `centroId` sólo si es de centro. */
  origen: OrigenPaciente; centroId?: number | null; centroTipo?: TipoCentro | null;
  alergias: string[]; consentimientoSpd: boolean;
  /** El consentimiento del servicio consta, pero sólo como «gestionado sin firma individual». */
  consentimientoGestionado?: boolean;
  /** Días que cubren las cajas en uso (el mínimo de sus tratamientos emblistables); null si no tiene tratamientos. */
  coberturaDias: number | null;
  proximaPreparacion?: string | null;
  proximaRevision?: string | null;
}

export interface ContactoDto { id: number; pacienteId: number; tipo: string; nombre: string; dniNie?: string | null; parentesco?: string | null; telefono?: string | null; email?: string | null; numColegiado?: string | null; centroSalud?: string | null; autorizadoRecoger: boolean; notas?: string | null }
export interface SaludDatoDto {
  id: number; pacienteId: number; tipo: string; descripcion: string; valor?: string | null; fecha?: string | null; fuente?: string | null; vigente: boolean;
  /** Alergia registrada además contra un grupo ATC (prefijo que elige el farmacéutico, p. ej. «J01C»). */
  atcPrefijo?: string | null;
  /** Nombre del grupo y su fuente: lo escribe el farmacéutico o lo da CIMA. */
  atcGrupoNombre?: string | null; atcGrupoFuente?: 'farmaceutico' | 'cima' | null;
}
export interface CentroDto { id: number; nombre: string; direccion?: string | null; telefono?: string | null; contacto?: string | null; tipo: TipoCentro; activo: boolean }

export interface MedicamentoDto {
  cn: string; nombre: string; nregistro?: string | null; principiosActivos?: string | null; laboratorio?: string | null;
  /** Para rellenar un tratamiento nuevo (editable). `dosisTexto` sólo si es un dato propio del catálogo, nunca sacada del nombre. */
  propuestaTratamiento?: { principioActivo: string; dosisTexto?: string };
  formaFarmaceutica?: string | null; unidadesEnvase?: number | null; receta?: boolean | null; estupefaciente: boolean; psicotropo: boolean;
  descripcionFisica?: string | null; color?: string | null; forma?: string | null; marcasGrabado?: string | null; ranurado?: boolean | null;
  descripcionEstado: 'sin_datos' | 'propuesta' | 'confirmada';
  spdAptitud?: 'apto' | 'precaucion' | 'no_apto' | null; spdMotivo?: string | null;
  urlFichaTecnica?: string | null; urlProspecto?: string | null; creadoManual: boolean;
  /** Códigos ATC más específicos («J01CA04» o «J01CA04,J01CR02»). Para las alergias sólo cuenta si `atcEstado` es 'confirmada'. */
  atc?: string | null;
  /** Niveles con nombre tal como los dio CIMA. */
  atcNiveles?: NivelAtc[] | null;
  atcOrigen?: 'cima' | 'manual' | null;
  atcEstado: 'sin_datos' | 'propuesta' | 'confirmada';
  atcConfirmadoEn?: string | null;
}
export interface NivelAtc { codigo: string; nombre?: string | null; nivel?: number | null }
/** Nombre de un grupo ATC según CIMA (sale de la ficha de un medicamento ya consultado). */
export interface NombreGrupoAtc { codigo: string; nombre: string; fuente: 'cima'; cn: string; medicamento: string }

/** Lo que hay que pedir para cubrir los próximos días (lista para el farmacéutico: el programa no pide nada). */
export interface PedidoSemanal {
  hoy: string; dias: number; hasta: string;
  medicamentos: LineaPedido[];
  /** Tratamientos que no se calculan: «si precisa», cálculo dudoso… */
  revisarAMano: RevisarPedido[];
  avisos: string[];
  /** CSV para el programa de gestión: sólo CN, nombre, unidades y cajas (ningún dato del paciente). */
  csv: string;
}
export interface LineaPedido {
  /** null = el tratamiento no tiene medicamento preferente: hay que elegir la presentación. */
  cn: string | null; nombre: string; unidadesEnvase: number | null;
  unidadesFaltan: number;
  /** Suma de las cajas de cada paciente (redondeo hacia arriba); null si no se conoce el tamaño de la caja. */
  cajasAprox: number | null;
  pacientes: LineaPedidoPaciente[];
}
export interface LineaPedidoPaciente {
  pacienteId: number; paciente: string; tratamientoId: number; tratamiento: string; aparte: boolean;
  unidadesNecesarias: number; unidadesCubiertas: number; unidadesFaltan: number;
  /** Unidades de cajas en custodia que caducan antes de poder usarse (no cuentan). */
  unidadesCaducanSinUsar: number;
  coberturaDias: number | null; cajasEnUso: number; cajasAprox: number | null;
}
export interface RevisarPedido { pacienteId: number; paciente: string; tratamientoId: number; tratamiento: string; motivo: string }
export interface RespuestaCima {
  /** false si no hubo conexión o CIMA no respondió: se dice, no se inventa. */
  disponible: boolean;
  medicamento?: MedicamentoDto;
  descripcion?: PropuestaDescripcion;
  aptitud?: Clasificacion | null;
  aviso?: string;
}

export interface DosisPautaDto { momentoId: number; unidades: number }
export interface PautaDto {
  id?: number; version?: number; vigenteDesde: string; vigenteHasta?: string | null;
  patron: 'diario' | 'dias_semana' | 'cada_n_dias' | 'ciclo' | 'si_precisa';
  diasSemana?: number[]; cadaNDias?: number; cicloOn?: number; cicloOff?: number; fechaAncla?: string;
  instrucciones?: string | null;
  origen: 'receta' | 'informe_medico' | 'comunicacion_medico' | 'paciente' | 'revision_farmaceutica' | 'correccion';
  origenDetalle?: string | null;
  dosis: DosisPautaDto[];
}
export interface TratamientoDto {
  id: number; pacienteId: number; principioActivo: string; dosisTexto?: string | null; cnPreferente?: string | null;
  indicacion?: string | null; emblistable: boolean; motivoNoEmblistable?: string | null; notaFarmaceutico?: string | null;
  creadoEn: string; finalizadoEn?: string | null; motivoFin?: string | null;
  pautas: PautaDto[];
  /** Resumen legible de la pauta vigente hoy: «1 desayuno + 1 cena, a diario, hasta el 08/01/2027», «La pauta terminó el…». */
  pautaVigenteTexto: string;
  /** Último día con pauta, si lo tiene. Terminada: sigue abierto, pero no entra en más blísteres. */
  finPauta?: { hasta: string; terminada: boolean; /** «hasta el 08/01/2027» o «terminó el…». */ texto: string; /** Las cajas llegan hasta ese día. */ cubierta: boolean };
  /** «Instrucciones para la toma» de la pauta de hoy. */
  instruccionesVigentes?: string;
  coberturaDias: number | null;
  medicamento?: MedicamentoDto | null;
  /** Avisos de seguridad de la pauta (semanal de alto riesgo, fracciones, blísteres ya preparados afectados…). */
  avisos?: string[];
  /** Al guardarlo, al guardar su pauta o al finalizarlo: blísteres ya hechos que han quedado mal por él. */
  blisteresAfectados?: BlisterAfectadoDto[];
}
/** Blíster preparado, validado o entregado que ya no coincide con el tratamiento de hoy. Se calcula: no se marca como «visto». */
export interface BlisterAfectadoDto {
  preparacionId: number; idPublico: string; pacienteId: number; paciente: string; estado: EstadoPreparacion; fechaInicio: string; fechaFin: string;
  /** `texto` sigue a «Este blíster…»; `aviso` es la frase entera, con el blíster y lo que se puede hacer. */
  desajustes: { tratamientoId: number; texto: string; aviso: string }[];
  /** «Corrígelo o da instrucciones al paciente.» (depende de si está validado y de si ya ha empezado). */
  queHacer: string;
  /** Sirve «Corregir» (validado o entregado y sin empezar). */
  sePuedeCorregir: boolean;
}

export interface EnvaseDto {
  id: number; pacienteId: number; tratamientoId?: number | null; cn: string; medicamentoNombre: string;
  lote: string; caducidad: string; numeroSerie?: string | null; origenLectura: 'datamatrix' | 'manual';
  unidadesInicio: number; unidadesRestantes: number; estado: 'en_uso' | 'agotado' | 'devuelto' | 'retirado' | 'desechado';
  recibidoEn: string;
  /** Lo decide el servicio (días de aviso del dominio): la interfaz no recalcula caducidades. */
  caducaPronto: boolean; caducada: boolean;
}
export interface EntradaEnvaseParams {
  pacienteId: number; tratamientoId?: number | null;
  cn: string; lote?: string; caducidad?: string; numeroSerie?: string;
  /** Lectura cruda del DataMatrix (opcional: el lote y la caducidad son obligatorios, el código no). */
  lecturaDatamatrix?: string;
  unidades: number;
  /**
   * Sólo `registrarEnvase`: si ya hay una caja idéntica (mismo CN, lote, caducidad y unidades) del paciente, se RECHAZA con el
   * aviso POSIBLE_DUPLICADO salvo que la persona confirme que es OTRA caja física (p. ej. dos cajas del mismo lote).
   */
  confirmarDuplicado?: boolean;
}
export interface ResultadoEntradaEnvase {
  ok: boolean; bloqueos: Aviso[]; atencion: Aviso[]; info: Aviso[];
  /** Lo que se guardaría (o se guardó). */
  normalizado?: { cn: string; lote: string; caducidad: string; numeroSerie?: string; origenLectura: 'datamatrix' | 'manual'; unidades: number };
  medicamentoNombre?: string;
  /** Si ya se guardó (registrarEnvase) el id del envase. */
  envaseId?: number;
}

export interface EvaluarPreparacionParams {
  pacienteId: number; desde: string; dias: number; fechaPreparacion: string;
  diasValidez?: number; justificacion?: string;
  /** Un farmacéutico/titular da por revisadas las posibles alergias detectadas (no quita el aviso). Sin esto, bloquea al validar. */
  confirmarAlergias?: boolean;
  /** Medicamentos que NO van en este blíster, cada uno con su motivo (mínimo 5 caracteres). */
  omisiones?: OmisionEntrada[];
  /** Sustituciones por un medicamento equivalente (sólo farmacéutico o titular). */
  sustituciones?: SustitucionEntrada[];
}
export interface OmisionEntrada { tratamientoId: number; motivo: string }
export interface SustitucionEntrada {
  tratamientoId: number; cnSustituto: string; motivo: string;
  /** Si cambia la apariencia: el farmacéutico ha confirmado la descripción física del sustituto. */
  confirmarDescripcion?: boolean;
}
/** Comprobación de una caja usada al llenar: escaneada, o con los datos reutilizados del blíster anterior (confirmado). */
export interface VerificacionCaja { envaseId: number; origen: 'lector' | 'datos_reutilizados'; confirmado?: boolean }
export interface OpcionesMarcarPreparada {
  omisiones?: OmisionEntrada[]; sustituciones?: SustitucionEntrada[]; verificaciones?: VerificacionCaja[];
  temperatura?: number; humedad?: number; observaciones?: string;
}
/** Por dónde va el llenado de un blíster. Las claves son las de la pantalla («mapa:fila:columna:tratamiento», y «…:envase» las líneas). */
export interface AvanceLlenado {
  hechos: string[]; lineasHechas: string[]; pila: { tratamientoId: number; lineas: string[]; claves: string[] }[];
  verificaciones: VerificacionCaja[]; modo?: 'alveolo' | 'medicamento';
}
export interface GuardarLlenadoParams {
  /** El que devolvió el guardado anterior (o el recuperado). Sin él sólo se puede empezar uno nuevo. */
  llenadoId?: number;
  /** El borrador, si el blíster ya está guardado; si no, `evaluacion`: con qué se evaluó. */
  preparacionId?: number; evaluacion?: EvaluarPreparacionParams;
  /** `huellaReparto` de la evaluación con la que se ha marcado: si ya no es la de ahora, no se guarda (REPARTO_CAMBIADO). */
  huella: string; avance: AvanceLlenado;
}
/** Un blíster a medio llenar. `hechos` y `total` son puestos: un medicamento en un alvéolo. */
export interface LlenadoEnCurso {
  id: number; pacienteId: number; pacienteNombre: string; desde: string; hasta: string; dias: number;
  /** Su borrador, si ya está guardado (entonces también sale en `listarPreparaciones`). */
  preparacionId: number | null;
  hechos: number; total: number; empezadoPor: string; empezadoEn: string; guardadoPor: string; guardadoEn: string;
}
export interface LlenadoRecuperado {
  llenado: LlenadoEnCurso; recuperable: boolean;
  /** Por qué no se puede retomar (vacío si se puede). */
  motivos: string[];
  /** Lo marcado, SÓLO si se puede retomar. */
  avance?: AvanceLlenado;
  /** Con qué se evaluaba (si el blíster no estaba guardado como borrador). */
  parametros?: EvaluarPreparacionParams;
  evaluacion?: EvaluacionPreparacion;
}
/** Evaluación completa: todo lo que la interfaz necesita pintar (mapa, bloqueos, avisos, líneas). */
export interface EvaluacionPreparacion extends ResultadoPreparacion {
  paciente: { id: number; nombreCompleto: string };
  /** Nombre y color de cada tratamiento para pintar el mapa. */
  leyenda: {
    tratamientoId: number; cn?: string | null; nombre: string; abreviatura: string; color: string; letra: string; descripcion?: string;
    /** Motivo si el medicamento se ha saltado en este blíster (la etiqueta lo marca «medicamento saltado (*)»). */
    omitido?: string | null;
    /** Nombre del medicamento al que sustituye en este blíster. */
    sustituyeA?: string | null;
    /** «Instrucciones para la toma» en los días de este blíster: salen en la hoja del paciente. */
    instrucciones?: string[];
    /** Nota del farmacéutico: interna (al preparar y en la hoja de trabajo), no sale en los papeles del paciente. */
    nota?: string;
  }[];
  /** Celdas ya resueltas: qué hay en cada alvéolo (pintar sin recalcular nada). */
  alveolos: { mapa: number; fila: number; columna: number; fecha: string | null; momentoId: number; contenido: { tratamientoId: number; unidades: number; envaseId?: number; lote?: string }[] }[];
  /** Llenado por medicamento: las celdas de cada medicamento con su lote (ausente si el reparto no se puede ubicar). */
  pasosLlenado?: PasoLlenado[];
  /** Identifica este reparto (qué va en cada alvéolo y de qué caja): se manda al guardar el llenado. */
  huellaReparto?: string;
  /** Prerrevisión: unidades totales de cada alvéolo que lleva algo (suma de todos los medicamentos). */
  totalesAlveolo?: TotalAlveolo[];
}

export interface PreparacionDto {
  id: number; idPublico: string; pacienteId: number; pacienteNombre: string; fechaInicio: string; fechaFin: string; caducidadSpd: string;
  validezDias: number; fueraDeEstandar: boolean; justificacionValidez?: string | null;
  estado: EstadoPreparacion; preparadoPor?: string | null; preparadoEn?: string | null; validadoPor?: string | null; validadoEn?: string | null;
  temperatura?: number | null; humedad?: number | null; observaciones?: string | null;
  anuladoEn?: string | null; motivoAnulacion?: string | null;
  /** Corrección: el blíster al que corrige éste y el que lo corrige (el vigente; si se anularon todas, el último). */
  corrigeA?: number | null; corrigeAIdPublico?: string | null; corregidoPor?: number | null; corregidoPorIdPublico?: string | null;
}
/** Opciones de `corregirPreparacion`. */
export interface OpcionesCorreccion { motivo: string; /** Obligatoria si el blíster ya se entregó. */ confirmarRetirada?: boolean }
/** Por qué no se puede entregar un blíster validado (código estable y texto para la pantalla). */
export interface ImpedimentoEntrega { codigo: 'PACIENTE_NO_ACTIVO' | 'SPD_CADUCADO' | 'PAUTA_CAMBIADA' | 'ALERTA_CALIDAD'; texto: string }
/** `comprobarEntrega`: sin impedimentos se puede entregar; con ellos, la salida que hay (no existe «entregar de todas formas»). */
export interface ComprobacionEntrega {
  entregable: boolean; impedimentos: ImpedimentoEntrega[];
  /** `corregir`: «Corregir este blíster». `anular_y_preparar`: el periodo ya ha empezado. `anular`: el paciente no está activo. */
  salida?: 'corregir' | 'anular_y_preparar' | 'anular';
  /** La salida dicha para la pantalla. */
  queHacer?: string;
}
export interface VistaImprimible { html: string; imprimible: boolean; problemas: string[]; faltan: string[] }

export interface PlantillaDocumentoDto { codigo: string; version: number; titulo: string; obligatorioParaValidar: boolean }
export interface VistaDocumento {
  texto: string; faltan: string[]; imprimibleDefinitivo: boolean; hash: string; avisos: string[];
  /** Lo que falta, con su entidad (paciente, firmante, farmacia, autorizado, documento) y campo: la interfaz manda a completar la ficha correcta. */
  faltanDetalle?: { ruta: string; entidad: 'paciente' | 'firmante' | 'farmacia' | 'autorizado' | 'documento' | 'otro'; campo: string; etiqueta: string }[];
}
export type OrigenDocumentoDto = 'firma' | 'gestionado_sin_firma';
export interface DocumentoFirmadoDto {
  id: number; codigo: string; version: number; firmadoEn: string; firmante: string; revocado: boolean;
  /** 'gestionado_sin_firma' = lo da por gestionado la farmacia (p. ej. el centro): NO hay firma individual. */
  origen: OrigenDocumentoDto; motivoGestion?: string | null; registradoPor?: string | null;
}
export interface EstadoConsentimientosDto {
  completo: boolean; faltan: string[]; desactualizados: string[]; revocados: string[];
  /** Vigentes sólo como «gestionados sin firma individual». */
  gestionados: string[];
  /** ¿La farmacia los exige para validar? Si es false, lo pendiente es sólo información. */
  exigido: boolean;
  firmados: DocumentoFirmadoDto[];
}
/** Petición de «gestionado sin firma individual»: un paciente, varios o todos los activos de un centro. `simular` sólo cuenta, no escribe. */
export interface PeticionGestionSinFirma { pacienteIds?: number[]; centroId?: number; codigos: string[]; motivo: string; simular?: boolean }
export interface ResultadoGestionSinFirma {
  simulado: boolean;
  documentos: { codigo: string; titulo: string; version: number }[];
  totalPacientes: number;
  /** Documentos que se registran (o se registrarían). */
  totalRegistrados: number;
  /** Ya tenían ese documento vigente: se saltan. */
  totalSaltados: number;
  pacientes: { id: number; nombre: string; registrados: string[]; saltados: string[] }[];
}

export interface TareaHoy { tipo: string; gravedad: 'bloqueo' | 'atencion' | 'info'; texto: string; pacienteId?: number; accion?: string }
/** 'acabado' = ya no tiene blíster · 'pronto' = se le acaba en una semana o menos · 'primero' = nunca ha tenido · 'mas_adelante' = cubierto de sobra. */
export type SituacionAgenda = 'acabado' | 'pronto' | 'primero' | 'mas_adelante';
export interface PlanAgenda {
  situacion: SituacionAgenda;
  /** Último día cubierto por un blíster no anulado. */
  ultimoFin: string | null;
  /** Primer día sin blíster (nunca antes de hoy): el que se propone para empezar. null si es el primero. */
  desdeSugerido: string | null;
  /** Días hasta quedarse sin blíster: 1 = se acaba hoy; 0 o menos = ya no tiene. */
  dias: number | null;
}
/** A quién le toca blíster, desde cuándo y qué le falta. */
export interface FilaAgenda extends PlanAgenda {
  pacienteId: number; paciente: string; centroId: number | null; centro: string | null; planta: string | null; habitacion: string | null;
  /** El último blíster (el que marca `ultimoFin`) aún no lo tiene el paciente. */
  sinEntregar: boolean;
  coberturaDias: number | null; faltaConsentimiento: boolean;
}
export interface PanelHoy {
  fecha: string;
  tareas: TareaHoy[];
  cifras: { pacientesActivos: number; preparacionesPendientes: number; cajasQueCaducan: number; pacientesSinCobertura: number; fichasIncompletas: number };
  copias: EstadoCopias;
  /** Pacientes en servicio con algo que emblistar, por orden de urgencia. */
  agenda: FilaAgenda[];
}

export interface ApiClinica {
  panelHoy(): Promise<Resultado<PanelHoy>>;
  /** Desde qué día se propone el próximo blíster de un paciente (el siguiente al último que tiene). */
  sugerirInicio(pacienteId: number): Promise<Resultado<PlanAgenda>>;

  listarPacientes(filtro?: { texto?: string; estado?: EstadoPaciente | 'todos'; centroId?: number; origen?: OrigenPaciente; centroTipo?: TipoCentro }): Promise<Resultado<PacienteResumen[]>>;
  obtenerPaciente(id: number): Promise<Resultado<PacienteDto>>;
  guardarPaciente(p: NuevoPaciente): Promise<Resultado<PacienteDto>>;
  darDeBajaPaciente(id: number, motivo: string, estado: Exclude<EstadoPaciente, 'activo'>): Promise<Resultado<PacienteDto>>;
  /** Vuelve al servicio quien está pausado o de baja (con motivo). De «fallecido» sólo con `fueUnError = true` (se marcó por error). */
  reactivarPaciente(id: number, motivo: string, fueUnError?: boolean): Promise<Resultado<PacienteDto>>;
  /**
   * Revisión del tratamiento hecha hoy: guarda la fecha de la próxima (AAAA-MM-DD). La nota queda en la auditoría del paciente.
   * Sólo farmacéutico o titular.
   */
  registrarRevision(r: { pacienteId: number; proxima: string; nota?: string }): Promise<Resultado<PacienteDto>>;
  listarCentros(): Promise<Resultado<CentroDto[]>>;
  guardarCentro(c: Omit<CentroDto, 'id' | 'tipo' | 'activo'> & { id?: number; tipo?: TipoCentro; activo?: boolean }): Promise<Resultado<CentroDto>>;
  /** Devuelve el centro con ese nombre (sin distinguir mayúsculas, tildes ni espacios) o lo crea con el tipo dado. */
  obtenerOCrearCentro(c: { nombre: string; tipo: TipoCentro }): Promise<Resultado<{ centro: CentroDto; creado: boolean }>>;
  /** Pacientes activos por origen (individuales, por tipo de centro y por centro). */
  resumenOrigen(): Promise<Resultado<ResumenOrigen>>;
  listarContactos(pacienteId: number): Promise<Resultado<ContactoDto[]>>;
  guardarContacto(c: Omit<ContactoDto, 'id'> & { id?: number }): Promise<Resultado<ContactoDto>>;
  listarSalud(pacienteId: number): Promise<Resultado<SaludDatoDto[]>>;
  guardarSalud(s: Omit<SaludDatoDto, 'id'> & { id?: number }): Promise<Resultado<SaludDatoDto>>;

  buscarMedicamentos(texto: string): Promise<Resultado<MedicamentoDto[]>>;
  obtenerMedicamento(cn: string): Promise<Resultado<MedicamentoDto | null>>;
  /** Alta o edición manual. La descripción física confirmada la firma el usuario con rol farmacéutico/titular. */
  guardarMedicamento(m: Partial<MedicamentoDto> & { cn: string; nombre: string }, confirmarDescripcion?: boolean): Promise<Resultado<MedicamentoDto>>;
  /** Propone descripción y aptitud a partir de texto de ficha técnica pegado. */
  analizarFichaTecnica(textoSeccion3: string, nombre?: string, formaFarmaceutica?: string): Promise<Resultado<{ descripcion: PropuestaDescripcion; aptitud: Clasificacion | null }>>;
  fichasIncompletas(): Promise<Resultado<MedicamentoDto[]>>;

  listarTratamientos(pacienteId: number, incluirFinalizados?: boolean): Promise<Resultado<TratamientoDto[]>>;
  guardarTratamiento(t: { id?: number; pacienteId: number; principioActivo: string; dosisTexto?: string; cnPreferente?: string; indicacion?: string; emblistable: boolean; motivoNoEmblistable?: string; notaFarmaceutico?: string }): Promise<Resultado<TratamientoDto>>;
  /** Añade una versión nueva de la pauta (la anterior queda en el historial). */
  guardarPauta(tratamientoId: number, pauta: PautaDto): Promise<Resultado<TratamientoDto>>;
  finalizarTratamiento(id: number, motivo: string): Promise<Resultado<TratamientoDto>>;
  /** Blísteres hechos que ya no coinciden con el tratamiento de hoy, hasta que se corrijan. Sin paciente: los de todos los activos. */
  blisteresAfectados(pacienteId?: number): Promise<Resultado<BlisterAfectadoDto[]>>;

  listarEnvases(pacienteId: number, incluirCerrados?: boolean): Promise<Resultado<EnvaseDto[]>>;
  /** Comprueba una entrada SIN guardar (para enseñar bloqueos y avisos mientras se teclea). */
  comprobarEntradaEnvase(e: EntradaEnvaseParams): Promise<Resultado<ResultadoEntradaEnvase>>;
  registrarEnvase(e: EntradaEnvaseParams): Promise<Resultado<ResultadoEntradaEnvase>>;
  cerrarEnvase(id: number, estado: 'devuelto' | 'retirado' | 'desechado', motivo: string): Promise<Resultado<EnvaseDto>>;
  /**
   * La caja tenía DE VERDAD menos unidades de las que cuenta el programa (se ha acabado a mitad de un blíster). Sólo baja;
   * con 0 queda «agotada». Con motivo y auditoría. No se toca una caja de un blíster ya preparado y sin validar.
   */
  ajustarUnidadesEnvase(id: number, unidades: number, motivo: string): Promise<Resultado<EnvaseDto>>;
  importarAlertaCalidad(a: { referencia: string; cn?: string; lote?: string; fecha?: string; descripcion?: string; url?: string }): Promise<Resultado<TrazabilidadAlerta>>;
  /** Guarda el ATC de un medicamento con su fuente. Queda «propuesta» hasta que lo confirma un farmacéutico o el titular. */
  guardarAtcMedicamento(cn: string, atc: { codigos: string | null; origen: 'cima' | 'manual'; niveles?: NivelAtc[] | null }, confirmar?: boolean): Promise<Resultado<MedicamentoDto>>;
  /** Nombre de un grupo ATC según CIMA (de los medicamentos ya consultados). null si ninguno lo trae: lo escribe el farmacéutico. */
  nombreGrupoAtc(prefijo: string): Promise<Resultado<NombreGrupoAtc | null>>;
  /** Qué cajas pedir para cubrir los próximos `dias` (por defecto, el ajuste «días del pedido»). */
  necesidadesPedido(dias?: number): Promise<Resultado<PedidoSemanal>>;

  evaluarPreparacion(p: EvaluarPreparacionParams): Promise<Resultado<EvaluacionPreparacion>>;
  /** Guarda un borrador (reserva lo evaluado). No descuenta unidades hasta validar. */
  crearPreparacion(p: EvaluarPreparacionParams & { temperatura?: number; humedad?: number; observaciones?: string }): Promise<Resultado<PreparacionDto>>;
  /**
   * Las omisiones y sustituciones se guardan con el blíster (auditadas). Las verificaciones dicen cómo se comprobó cada caja;
   * reutilizar los datos de una caja exige confirmarlo y que siga en custodia, con unidades y sin caducar.
   */
  marcarPreparada(id: number, opciones?: OpcionesMarcarPreparada): Promise<Resultado<PreparacionDto>>;
  /** Sólo farmacéutico/titular. Vuelve a evaluar, descuenta unidades y deja el estado «validado». */
  /**
   * Sin PIN (`pedirPin = false`) hay que decir QUIÉN valida (`validadorId`: farmacéutico o titular activo); la validación y la
   * auditoría quedan a su nombre. Con PIN, valida la persona con la sesión abierta y `validadorId` se ignora.
   */
  validarPreparacion(id: number, opciones?: { confirmarAlergias?: boolean; validadorId?: number; aceptarOmisiones?: boolean }): Promise<Resultado<PreparacionDto>>;
  /**
   * Registra quién recoge. DNI/NIE obligatorio (se comprueba la letra) salvo que recoja el propio paciente y la farmacia lo
   * permita; documento extranjero sólo si la farmacia lo admite. Si quien recoge no es el paciente ni un contacto autorizado,
   * falla con RECOGE_NO_AUTORIZADO hasta que se confirme (`confirmarNoAutorizado`), y queda anotado.
   */
  registrarEntrega(id: number, e: EntregaEntrada): Promise<Resultado<PreparacionDto>>;
  anularPreparacion(id: number, motivo: string): Promise<Resultado<PreparacionDto>>;
  /**
   * Otra caja a mitad del llenado: el BORRADOR guardado vuelve a repartir con las cajas de ahora (auditado, con motivo).
   * Un blíster preparado, validado o entregado tiene el reparto congelado: se rechaza (código ESTADO).
   */
  rehacerRepartoBorrador(id: number, motivo: string): Promise<Resultado<{ preparacion: PreparacionDto; evaluacion: EvaluacionPreparacion }>>;
  /**
   * Corrige un blíster VALIDADO (entregado o no): sólo farmacéutico o titular, con motivo. El original se anula (no se borra
   * ni se modifica nada más) y queda enlazado con un borrador NUEVO del mismo paciente y periodo, que pasa todas las
   * comprobaciones y su propia validación. Sin entregar, las unidades del original vuelven a las cajas; entregado, NO vuelven
   * y hay que confirmar que el blíster físico se ha recogido o retirado (`confirmarRetirada`). Devuelve el blíster NUEVO.
   * Errores: PERMISO, ESTADO (borrador, preparado o anulado), CORRECCION_VIGENTE, VALIDACION (motivo), RETIRADA_SIN_CONFIRMAR.
   */
  corregirPreparacion(id: number, p: OpcionesCorreccion): Promise<Resultado<PreparacionDto>>;
  /**
   * Llenado a medias. Se guarda en la base cifrada mientras se marca (agrupando: una llamada cada pocas décimas) para que bloquear,
   * cerrar o cambiar de usuario no deje un blíster físico medio lleno con la pantalla a cero. Devuelve `null` si no hay nada que
   * guardar. Errores: REPARTO_CAMBIADO (lo marcado ya no es del reparto de ahora), LLENADO_EN_CURSO (hay otro sin retomar),
   * LLENADO_CERRADO, ESTADO, PERMISO. Marcar preparado o anular el blíster lo cierra solo.
   */
  guardarLlenado(p: GuardarLlenadoParams): Promise<Resultado<LlenadoEnCurso | null>>;
  /** El llenado a medias de un blíster (por su id, su borrador o paciente y periodo): lo necesario para seguir o por qué no se puede. */
  obtenerLlenado(p: { llenadoId?: number; preparacionId?: number; pacienteId?: number; desde?: string; dias?: number }): Promise<Resultado<LlenadoRecuperado | null>>;
  /** Se ha comparado con el blíster físico y se sigue: queda en el historial del paciente. */
  retomarLlenado(id: number): Promise<Resultado<LlenadoEnCurso>>;
  /** Se empieza de cero (el blíster físico se ha vaciado). Con motivo; queda en el historial del paciente. */
  descartarLlenado(id: number, motivo: string): Promise<Resultado<null>>;
  /** Blísteres a medio llenar (con algo puesto), de todos o de un paciente. */
  listarLlenados(pacienteId?: number): Promise<Resultado<LlenadoEnCurso[]>>;
  listarPreparaciones(filtro?: { pacienteId?: number; estado?: EstadoPreparacion | 'todas' }): Promise<Resultado<PreparacionDto[]>>;
  obtenerPreparacion(id: number): Promise<Resultado<{ preparacion: PreparacionDto; evaluacion: EvaluacionPreparacion }>>;
  /** `tamano` (mm): para un rollo o una celda de hoja de etiquetas distintos del estándar 100×150; la etiqueta se compone para ese espacio (y no es imprimible si no cabe). */
  vistaEtiqueta(preparacionId: number, tamano?: { anchoMm: number; altoMm: number }): Promise<Resultado<VistaImprimible>>;
  /** Etiqueta de la tarjeta semanal (`indice` empieza en 0) con una plantilla de tarjeta. */
  vistaEtiquetaTarjeta(preparacionId: number, plantilla: string, indice?: number): Promise<Resultado<VistaTarjeta>>;
  /** Hoja A4 de plan de administración. */
  vistaHojaPaciente(preparacionId: number): Promise<Resultado<VistaImprimible>>;

  listarPlantillasDocumento(): Promise<Resultado<PlantillaDocumentoDto[]>>;
  vistaDocumento(codigo: string, pacienteId: number, firmante?: { nombre: string; dniNie?: string; calidad: 'paciente' | 'representante_legal' | 'guardador_de_hecho'; contactoId?: number }): Promise<Resultado<VistaDocumento>>;
  /**
   * Registra la firma. Si ya hay una firma VIGENTE del mismo documento (misma versión) para el paciente, se rechaza con
   * DOCUMENTO_YA_FIRMADO: para versionar (otra firma que sustituye a la anterior) hay que indicar `sustituir` con su `motivo`;
   * la anterior queda revocada en el historial, no se borra.
   */
  registrarDocumentoFirmado(codigo: string, pacienteId: number, firmante: { nombre: string; dniNie?: string; calidad: 'paciente' | 'representante_legal' | 'guardador_de_hecho'; contactoId?: number }, opciones?: { sustituir?: boolean; motivo?: string }): Promise<Resultado<{ id: number }>>;
  revocarDocumento(id: number, motivo: string): Promise<Resultado<null>>;
  estadoConsentimientos(pacienteId: number): Promise<Resultado<EstadoConsentimientosDto>>;
  /**
   * «Registrar como gestionado sin firma individual» (p. ej. el consentimiento lo recogió la residencia). Sólo titular o
   * farmacéutico; motivo obligatorio; por paciente o masivo por centro (pacientes ACTIVOS). Deja en cada paciente un documento
   * con origen `gestionado_sin_firma` (NO una firma), auditado y revocable. Quien ya tiene el documento vigente se salta.
   */
  gestionarDocumentosSinFirma(p: PeticionGestionSinFirma): Promise<Resultado<ResultadoGestionSinFirma>>;

  /** Entrega registrada de una preparación (`null` si no se ha entregado). El documento sale enmascarado. */
  obtenerEntrega(preparacionId: number): Promise<Resultado<EntregaDto | null>>;
  /**
   * ¿Se puede entregar AHORA este blíster validado? Es lo mismo que se comprueba al entregar (pauta de hoy, caducidad, paciente
   * activo, alertas de calidad), para enseñarlo antes de pedir quién recoge. Falla con ESTADO si no está validado.
   */
  comprobarEntrega(preparacionId: number): Promise<Resultado<ComprobacionEntrega>>;
  /** Justificante imprimible de una entrega (texto genérico, sin la marca del programa). */
  vistaJustificanteEntrega(preparacionId: number): Promise<Resultado<VistaImprimible>>;
  /** Modo Residencia: pacientes activos del centro agrupados por planta y habitación, con el estado de su blíster del periodo. */
  loteResidencia(p: PeticionLote): Promise<Resultado<LoteResidenciaDto>>;
  /**
   * Entrega en un acto los blísteres LISTOS del lote (una entrega auditada por blíster, bajo un albarán). Los que no siguen
   * listos no entran y se devuelven en `noEntregados` con el motivo.
   */
  entregarLoteResidencia(p: PeticionEntregaLote): Promise<Resultado<ResultadoEntregaLote>>;
  /** Hoja de comprobación por planta y habitación (una hoja por planta, o sólo `p.planta`). */
  vistaHojaLote(p: PeticionLote): Promise<Resultado<VistaImprimible>>;
  /** Justificante de una entrega por lotes. */
  vistaJustificanteLote(albaranId: number): Promise<Resultado<VistaImprimible>>;
  /** Blísteres en los que se usó un lote y cajas de ese lote en custodia. Queda auditado (quién buscó y qué lote). */
  buscarPorLote(p: { lote: string; cn?: string }): Promise<Resultado<ResultadoBuscarLote>>;
  listarAlertasCalidad(): Promise<Resultado<AlertaCalidadDto[]>>;
  /** A quién afectaría una alerta ANTES de guardarla (con `importarAlertaCalidad`). No guarda ni consulta nada en internet. */
  previsualizarAlertaCalidad(a: { referencia: string; cn?: string; lote?: string; fecha?: string; descripcion?: string; url?: string }): Promise<Resultado<AfectadosAlerta>>;
  /** A quién afecta hoy una alerta ya registrada. Queda auditado, como la búsqueda por lote. */
  afectadosAlertaCalidad(id: number): Promise<Resultado<AfectadosAlerta>>;
  /** La misma lista para imprimir, con teléfonos y hueco para anotar el aviso. */
  vistaAfectadosAlerta(id: number): Promise<Resultado<VistaImprimible>>;
  /** Tabla de blísteres con filtros, orden y páginas. Sin `incluirHistorico` no salen los entregados ni los anulados. */
  consultarBlisteres(f?: FiltroBlisteres): Promise<Resultado<PaginaBlisteres>>;
  /** Blísteres preparados que esperan la validación, agrupados por paciente. */
  colaRevision(p?: { texto?: string; centroId?: number }): Promise<Resultado<TarjetaCola[]>>;
  /** Última caja de ese CN usada para el paciente (para «Cargar últimos datos»): no registra nada. */
  ultimosDatosCaja(p: { pacienteId: number; cn: string; envasesReparto: number[] }): Promise<Resultado<UltimosDatosCaja | null>>;
  /** Medicamentos en custodia del tratamiento que podrían sustituirlo, con su comparación. */
  opcionesSustitucion(tratamientoId: number): Promise<Resultado<OpcionesSustitucionDto>>;
  /** Entregas por lotes (albaranes), la más reciente primero. */
  listarAlbaranes(centroId?: number): Promise<Resultado<AlbaranResumen[]>>;
  /** Albarán imprimible de una entrega por lotes: con huecos para la firma y el sello del centro. */
  vistaAlbaranEntrega(albaranId: number): Promise<Resultado<VistaImprimible>>;
}

// ───────────── Lotes, consulta de blísteres, cola de revisión y albaranes ─────────────

export interface BlisterConLote {
  preparacionId: number; idPublico: string; pacienteId: number; pacienteNombre: string; centroNombre?: string | null;
  fechaInicio: string; fechaFin: string; estado: EstadoPreparacion; preparadoEn?: string | null; entregadoEn?: string | null;
  cn: string; medicamento: string; lote: string; caducidad: string; unidades: number;
}
export interface CajaConLote {
  envaseId: number; pacienteId: number; pacienteNombre: string; cn: string; medicamento: string;
  lote: string; caducidad: string; estado: string; unidadesRestantes: number;
}
export interface AlertaCalidadDto { id: number; referencia: string; cn?: string | null; lote?: string | null; fecha?: string | null; descripcion?: string | null;
  /** Nota oficial: sólo llega si es de la web de la AEMPS. */
  url?: string }
/** Paciente al que afecta una alerta. `contacto` («nombre: teléfono») sólo si ni él ni su centro tienen teléfono. */
export interface PacienteAfectado { id: number; nombre: string; centro: string | null; habitacion: string | null; telefono: string | null; centroTelefono: string | null; contacto: string | null }
export interface CajaAfectada { envaseId: number; paciente: PacienteAfectado; medicamento: string; cn: string; lote: string; caducidad: string; unidadesRestantes: number; aparte: boolean }
export interface BlisterAfectado {
  preparacionId: number; idPublico: string; paciente: PacienteAfectado; fechaInicio: string; fechaFin: string; estado: EstadoPreparacion;
  entregadoEn: string | null; /** Entregado y sin terminar: lo está tomando. */ enCurso: boolean; contenido: string;
}
export interface AfectadosAlerta {
  /** La alerta ya registrada; `null` si todavía no lo está. */
  id: number | null; referencia: string; cn: string | null; lote: string | null; fecha: string | null; descripcion: string | null; url: string | null;
  /** Sin lote, la alerta es de TODOS los lotes de ese CN. */
  alcance: 'lote_del_medicamento' | 'lote_de_cualquier_medicamento' | 'todos_los_lotes';
  medicamento: string | null;
  cajas: CajaAfectada[]; /** Devueltas: las tiene el paciente. */ cajasEnCasa: CajaAfectada[];
  blisteresSinEntregar: BlisterAfectado[]; blisteresEntregados: BlisterAfectado[]; avisos: string[];
}
export interface ResultadoBuscarLote {
  busqueda: { lote: string; cn?: string; claveLote: string; claveCn?: string };
  blisteres: BlisterConLote[]; cajas: CajaConLote[]; alertas: AlertaCalidadDto[];
}
export type ColumnaOrden = 'paciente' | 'centro' | 'id' | 'estado' | 'fechaInicio' | 'fechaFin' | 'fechaPreparacion';
export interface FiltroBlisteres {
  estado?: EstadoPreparacion; /** 0 = sin centro. */ centroId?: number; desde?: string; hasta?: string; texto?: string;
  incluirHistorico?: boolean; orden?: ColumnaOrden; descendente?: boolean; pagina?: number; porPagina?: number;
}
export interface FilaBlister {
  id: number; idPublico: string; pacienteId: number; pacienteNombre: string; centroId?: number | null; centroNombre?: string | null;
  estado: EstadoPreparacion; fechaInicio: string; fechaFin: string; preparadoEn?: string | null;
  corrigeA?: number | null; corregidoPor?: number | null; corrigeAIdPublico?: string | null; corregidoPorIdPublico?: string | null;
}
export interface PaginaBlisteres { filas: FilaBlister[]; total: number; pagina: number; paginas: number; porPagina: number }
export interface BlisterEnCola {
  preparacionId: number; idPublico: string; fechaInicio: string; fechaFin: string; preparadoPor?: string | null; preparadoEn?: string | null;
  tarjetas: number; medicamentos: number; omitidos: number; sustituciones: number; datosReutilizados: number;
}
export interface TarjetaCola {
  pacienteId: number; pacienteNombre: string; centroId?: number | null; centroNombre?: string | null; habitacion?: string | null;
  blisteres: BlisterEnCola[];
}
export interface UltimosDatosCaja {
  envaseId: number; cn: string; lote: string; caducidad: string; numeroSerie?: string | null; unidadesRestantes: number;
  usadaEn: string;
  /** Por qué NO se puede reutilizar (null si se puede, siempre con confirmación). */
  problema?: string | null;
}
export interface OpcionSustitucion { cn: string; nombre: string; equivalencia: Equivalencia; descripcion?: string | null; cajas: number }
export interface OpcionesSustitucionDto { cnReferencia?: string | null; nombreReferencia?: string | null; opciones: OpcionSustitucion[] }
export interface AlbaranResumen { id: number; idPublico: string; centroId: number; centroNombre: string; fecha: string; recibidoPor?: string | null; blisteres: number }

// ───────────── Entrega: quién recoge y modo Residencia ─────────────

export type RelacionRecoge = 'paciente' | 'familiar' | 'cuidador' | 'residencia' | 'otra';
export type TipoDocumento = 'dni' | 'nie' | 'extranjero';
export interface EntregaEntrada {
  entregadoA: string;
  contactoId?: number;
  observaciones?: string;
  /** Relación con el paciente (si viene `contactoId`, por defecto la de su tipo de contacto). */
  relacion?: RelacionRecoge;
  /** DNI/NIE (o documento extranjero si `documentoExtranjero`). */
  documento?: string;
  documentoExtranjero?: boolean;
  /** Firma en pantalla: `data:image/png;base64,…`. Se guarda en la base cifrada. */
  firmaPng?: string;
  confirmarNoAutorizado?: boolean;
}
export interface EntregaDto {
  id: number; preparacionId: number; entregadoA: string; relacion: RelacionRecoge | null;
  /** Sólo los 3 últimos caracteres. */
  documentoEnmascarado: string | null; tipoDocumento: TipoDocumento | null;
  noAutorizado: boolean; conFirma: boolean; entregadoPor: string; entregadoEn: string; albaranId: number | null;
}
export type EstadoBlisterLote = 'sin_empezar' | 'bloqueado' | 'por_llenar' | 'por_validar' | 'listo' | 'entregado';
export interface FilaLote {
  pacienteId: number; nombre: string; planta: string | null; habitacion: string | null; estado: EstadoBlisterLote;
  preparacionId: number | null; idPublico: string | null;
  /** Por qué está bloqueado (texto para la persona). */
  motivos: string[];
  /** Lo que tendrá que revisar quien valide (no bloquea la preparación). */
  pendientesValidar: string[];
}
export interface GrupoLote { planta: string | null; filas: FilaLote[] }
export interface ResumenLote {
  total: number; sinEmpezar: number; bloqueado: number; porLlenar: number; porValidar: number; listo: number; entregado: number;
}
export interface PeticionLote {
  centroId: number; desde: string; dias: number;
  /** Paciente con el que se acaba de trabajar: `siguientePacienteId` es el siguiente después de él. */
  actualPacienteId?: number;
  /** Sólo `vistaHojaLote`. */
  planta?: string;
}
export interface LoteResidenciaDto {
  centro: CentroDto; desde: string; hasta: string; dias: number; grupos: GrupoLote[]; resumen: ResumenLote;
  siguientePacienteId: number | null;
}
export interface RecogeLote {
  nombre: string; documento?: string; documentoExtranjero?: boolean; relacion?: RelacionRecoge; firmaPng?: string;
  confirmarNoAutorizado?: boolean;
}
export interface PeticionEntregaLote {
  centroId: number; desde: string; dias: number; preparacionIds: number[]; recoge: RecogeLote; observaciones?: string;
}
export interface FueraDeEntrega { pacienteId: number; nombre: string; estado: EstadoBlisterLote; motivo: string }
export interface ResultadoEntregaLote {
  albaranId: number; idPublico: string;
  entregados: { preparacionId: number; pacienteId: number; nombre: string; entregaId: number }[];
  noEntregados: FueraDeEntrega[];
}

// ───────────── Externo (escritorio, impresión, CIMA y actualizaciones) ─────────────

export interface ImpresoraDto { nombre: string; predeterminada: boolean }

export interface ApiExterna {
  /** Consulta CIMA (AEMPS). Sólo viaja el CN. Si no hay red devuelve disponible:false. */
  consultarCima(cn: string): Promise<Resultado<RespuestaCima>>;
  listarImpresoras(): Promise<Resultado<ImpresoraDto[]>>;
  /** Imprime el HTML tal cual (etiqueta o documento). `silenciosa` = sin diálogo. */
  imprimirHtml(html: string, opciones: { impresora?: string; anchoMm?: number; altoMm?: number; silenciosa?: boolean }): Promise<Resultado<null>>;
  /** Guarda el HTML como PDF en la ruta elegida por el usuario (diálogo). */
  exportarPdf(html: string, nombreSugerido: string, opciones?: { anchoMm?: number; altoMm?: number }): Promise<Resultado<{ ruta: string } | null>>;
  elegirCarpeta(titulo: string): Promise<Resultado<string | null>>;
  /** Copia un texto corto al portapapeles del sistema (la interfaz no tiene permiso de portapapeles propio). */
  copiarAlPortapapeles(texto: string): Promise<Resultado<null>>;
  /** Guarda un CSV (la lista de pedido) donde elija la persona. null = cancelado. */
  guardarCsv(texto: string, nombreSugerido: string): Promise<Resultado<{ ruta: string } | null>>;
  /** Abre (o trae al frente) la ventana de la mesa de luz: sin acceso al programa, sólo dibuja la cuadrícula. */
  abrirMesaLuz(): Promise<Resultado<null>>;
  /** Genera un QR/DataMatrix como SVG (sin red). */
  codigoSvg(texto: string, simbologia: 'qrcode' | 'datamatrix'): Promise<Resultado<string>>;
  estadoActualizaciones(): Promise<Resultado<PreferenciasActualizaciones>>;
  guardarPreferenciasActualizaciones(p: { comprobarAlArrancar?: boolean; versionIgnorada?: string | null }): Promise<Resultado<PreferenciasActualizaciones>>;
  /** Busca una versión nueva; si la hay, pregunta (diálogo del sistema) y sólo instala si la persona acepta. */
  buscarActualizaciones(): Promise<Resultado<ResultadoBusquedaActualizacion>>;
  /** Versiones publicadas con enlace al instalador y su SHA-256 (para volver a una anterior). */
  listarVersiones(): Promise<Resultado<VersionPublicada[]>>;
}

// ───────────────────── Dominio (reglas puras que la interfaz necesita en pantalla) ─────────────────────

/** Constantes de regla que la interfaz enseña (topes, listas de opciones). Se piden una vez al arrancar. */
export interface ConstantesDominio {
  maxUnidadesPorToma: number;
  maxUnidadesEnvase: number;
  diasAvisoCaducidadPorDefecto: number;
  copiasMax: number;
  tamEtiquetaPorDefecto: { anchoMm: number; altoMm: number };
  gestionablesSinFirma: string[];
  tiposCentro: TipoCentro[];
  /** Nombre de cada tipo de centro tal como se enseña. */
  etiquetaTipoCentro: Record<TipoCentro, string>;
  /** Separador de grupos GS1 (carácter 29). */
  separadorGs: string;
  modosImpresion: ModoImpresion[];
  nombreModo: Record<ModoImpresion, string>;
  /** Hojas de etiquetas habituales (valores de partida editables). */
  plantillasHoja: PlantillaHoja[];
  escalaMinPct: number;
  escalaMaxPct: number;
  plantillasEtiqueta: PlantillaElegible[];
  tipoBlisterDePartida: TipoBlister;
  calibracionMaxMm: number;
  logoMaxBytes: number;
}

/**
 * Las reglas del dominio que la interfaz aplica mientras se teclea o se compone algo en pantalla. Viven UNA sola vez
 * (en el programa); aquí sólo se piden. No tocan la base ni exigen sesión. Si la regla falla (`ok: false`), la
 * interfaz lo enseña y bloquea: nunca usa un valor por defecto.
 */
export interface ApiDominio {
  constantesDominio(): Promise<Resultado<ConstantesDominio>>;
  /** Lee un DataMatrix GS1. La fecha de hoy la pone el programa. */
  parsearGS1(entrada: string, opciones?: { separadores?: string[] }): Promise<Resultado<LecturaGS1>>;
  /** Código nacional de 6 dígitos (sin dígito de control) o null si no lo parece. */
  normalizarCN(entrada: string): Promise<Resultado<string | null>>;
  tomasDelPeriodo(pauta: PautaDto, desde: string, hasta: string): Promise<Resultado<TomaDia[]>>;
  avisosPauta(pauta: PautaDto, principioActivo?: string): Promise<Resultado<string[]>>;
  /** Qué pasa al terminar la pauta que se está escribiendo y qué le va a faltar a la hoja del paciente. */
  explicarPauta(pauta: PautaDto, emblistable: boolean, hoy: string): Promise<Resultado<{ fin?: { texto: string; atencion: boolean }; avisos: string[] }>>;
  normalizarConfigImpresion(raw: unknown): Promise<Resultado<ConfigImpresion>>;
  tamanoDeEtiqueta(config: ConfigImpresion, modo?: ModoImpresion): Promise<Resultado<{ anchoMm: number; altoMm: number }>>;
  componerImpresion(htmlEtiqueta: string, config: ConfigImpresion, modo?: ModoImpresion, copias?: number): Promise<Resultado<HtmlComponer>>;
  hojaDePrueba(config: ConfigImpresion, modo?: ModoImpresion): Promise<Resultado<HtmlComponer>>;
  bloqueosParaMostrar(bloqueos: Bloqueo[], unidades?: { unidadesEsperadas: number; unidadesAsignadas: number; faltantes: { faltan: number }[] }): Promise<Resultado<Bloqueo[]>>;
  ordenLlenado(mapa: MapaBlister, posicionInicial: 'izquierda' | 'derecha'): Promise<Resultado<CeldaBlister[]>>;
  /** Llenado por medicamento: ¿la caja leída (CN, lote y caducidad) es una de las que el reparto usa para este medicamento? Devuelve su envase. */
  comprobarCajaLlenado(paso: PasoLlenado, caja: { cn?: string | null; lote?: string | null; caducidad?: string | null }): Promise<Resultado<number>>;
  /**
   * Otra caja a mitad del llenado: de lo marcado (`hechos` alvéolo a alvéolo, `lineasHechas` por medicamento) se conserva
   * sólo lo que sigue con la misma caja y las mismas unidades en el reparto nuevo; lo demás vuelve a pendiente (`reabiertos`).
   */
  conciliarLlenado(antes: PasoLlenado[], despues: PasoLlenado[], hechos: string[], lineasHechas: string[]): Promise<Resultado<ConciliacionLlenado>>;
  sugerirCentros(centros: CentroDto[], escrito: string): Promise<Resultado<CentroDto[]>>;
  buscarCentroIgual(centros: CentroDto[], nombre: string, excluirId?: number): Promise<Resultado<CentroDto | null>>;
  resumenDescripcion(p: PropuestaDescripcion): Promise<Resultado<string>>;
  /** Motivos por los que no vale (lista vacía = vale). Reciben lo que haya en pantalla, aunque no sea un número. */
  validarRejilla(r: unknown): Promise<Resultado<string[]>>;
  validarPosicionLibre(p: unknown, rejilla: { filas: number; columnas: number }): Promise<Resultado<string[]>>;
  validarRollo(r: unknown): Promise<Resultado<string[]>>;
  validarAjustable(a: unknown): Promise<Resultado<string[]>>;
  /** Etiquetas libres en la primera hoja desde `primera` (incluida). */
  libresDesde(rejilla: RejillaHoja, primera: PosicionLibre): Promise<Resultado<number>>;
  /** Motivos por los que el tipo de tarjeta no vale (vacío = vale). */
  validarTipoBlister(t: unknown): Promise<Resultado<string[]>>;
  /** Coloca la etiqueta de la tarjeta en un A4, en la zona de la tarjeta más la calibración. */
  componerEnTarjeta(htmlEtiqueta: string, tipo: TipoBlister, calibracion?: Calibracion): Promise<Resultado<HtmlComponer>>;
  /** Hoja A4 con reglas, cuadrícula y la silueta de la tarjeta para calibrar la impresora. */
  hojaCalibracion(tipo: TipoBlister, calibracion?: Calibracion): Promise<Resultado<HtmlComponer>>;
  /** Cuadrícula de la mesa de luz a tamaño real con estas celdas encendidas (error = no se enciende nada). */
  dibujoMesaLuz(tipo: TipoBlister, celdas: CeldaIluminada[]): Promise<Resultado<DibujoMesa>>;
  /** Fecha que se propone para la próxima revisión del tratamiento contando desde `hoy` (AAAA-MM-DD). */
  proponerRevision(hoy: string): Promise<Resultado<string>>;
}

export type ApiSpd = ApiSistema & ApiClinica & ApiExterna & ApiDominio;
/** Nombre de cada método del contrato (para registrar IPC/HTTP sin repetirlos a mano). */
export type NombreMetodo = keyof ApiSpd;

declare global {
  interface Window { spd: ApiSpd }
}
