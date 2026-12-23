<script lang="ts">
  /**
   * Preparar un blíster: asistente de tres pasos «Revisar → Llenar → Validar».
   * El programa decide (bloqueos, avisos, mapa, caducidad); esta pantalla lo enseña y guía las manos.
   */
  import { onMount } from 'svelte';
  import { spd, datos } from '../api.ts';
  import type { Ajustes, EvaluacionPreparacion, EvaluarPreparacionParams, LlenadoEnCurso, LlenadoRecuperado, PlanAgenda, PreparacionDto, SustitucionEntrada, UsuarioPublico, VerificacionCaja } from '../../servicios/api.ts';
  import { diasHasta, fechaCorta, hoyIso, sumarDias } from '../lib/formato.ts';
  import '../estilos/u2.css';
  import { hojaTrabajoHtml } from './preparacion/hoja.ts';
  import Modal from './preparacion/Modal.svelte';
  import Nota from './preparacion/Nota.svelte';
  import LlenadoAMedias from './preparacion/LlenadoAMedias.svelte';
  import LlenadosPendientes from './preparacion/LlenadosPendientes.svelte';
  import PasoLlenar from './preparacion/PasoLlenar.svelte';
  import PasoRevisar from './preparacion/PasoRevisar.svelte';
  import PasoValidar from './preparacion/PasoValidar.svelte';
  import type { EntradaPreparar } from './preparacion/tipos.ts';
  import VistaPrevia from './preparacion/VistaPrevia.svelte';
  import { borrarLocal, cargarSesion, corto, guardarLocal, leerLocal, mensaje, nombrePdfSugerido, rutas, tomarPaso } from './preparacion/util.ts';
  import { avisar, guardarModoLlenado, leerModoLlenado, mensajeError } from '../componentes/util.ts';
  import { guardaLlenado, type DatosLlenado, type FalloLlenado } from '../lib/llenado-guardado.ts';
  import Icono from '../componentes/Icono.svelte';
  import { abrirEnPreparar, dejarLote, leerLote, rutaResidencia, siguiente } from './residencia/lote.ts';
  import { abrirElemento, dejarLista, leerLista, posicion, type ListaTrabajo } from './preparacion/lista-trabajo.ts';
  import type { FilaLote } from '../../servicios/api.ts';

  let { pacienteId }: { pacienteId?: number } = $props();
  type Paso = 'revisar' | 'llenar' | 'validar';
  const CLAVE_CURSO = 'spd.preparar.curso';

  const hoy = hoyIso();
  function proximoLunes(): string {
    const dow = new Date(hoy + 'T00:00:00Z').getUTCDay() || 7;
    return sumarDias(hoy, 8 - dow);
  }
  const nuevaEntrada = (): EntradaPreparar => ({ paciente: null, modoInicio: 'lunes', desde: proximoLunes(), dias: 7, validez: 14, justificacion: '' });

  let sesion = $state<UsuarioPublico | null>(null);
  let ajustes = $state<Ajustes | null>(null);
  let entrada = $state<EntradaPreparar>(nuevaEntrada());
  let evaluacion = $state<EvaluacionPreparacion | null>(null);
  let evaluando = $state(false); let errorEval = $state('');
  let preparacion = $state<PreparacionDto | null>(null);
  let paso = $state<Paso>('revisar');
  let marcando = $state(false); let errorMarcar = $state(''); let codigoMarcar = $state('');
  let listo = $state(false); let errorCarga = $state('');
  /** Blíster que sustituye al anulado que se ha intentado abrir (si lo corrigió otro). */
  let sustituto = $state<{ id: number; idPublico: string } | null>(null);
  /** Se acaba de corregir el blíster abierto: se abre el nuevo (un borrador: empieza en Llenar). */
  async function abrirCorreccion(n: PreparacionDto) {
    try { await abrirExistente(n.id); avisar(`Blíster ${corto(n.idPublico)} creado: corrige al anterior, que queda anulado. Llénalo y valídalo.`, 'ok'); }
    catch (e) { avisar(mensaje(e), 'bloqueo'); }
  }
  let hojaAbierta = $state(false);
  // Modo Residencia (centro y periodo con los que se viene trabajando): pasar al siguiente sin volver a buscar.
  let lote = $state(leerLote());
  let buscandoSiguiente = $state(false);
  async function irAlSiguiente() {
    if (!lote) return;
    buscandoSiguiente = true;
    try {
      const f = await siguiente(lote, entrada.paciente?.id);
      if (f) abrirEnPreparar(f, lote);
      else {
        const r = await spd.loteResidencia({ centroId: lote.centroId, desde: lote.desde, dias: lote.dias });
        const n = r.ok ? r.datos.resumen.bloqueado : 0;
        if (n) avisar(n === 1 ? 'Sólo queda 1 residente, y está bloqueado: en la lista pone qué le falta.' : `Sólo quedan ${n} residentes, y están bloqueados: en la lista pone qué les falta.`, 'atencion');
        else avisar('No queda nadie por preparar en esta residencia.', 'ok');
        location.hash = rutaResidencia;
      }
    } catch (e) { avisar(mensaje(e), 'bloqueo'); } finally { buscandoSiguiente = false; }
  }
  function salirDeResidencia() { dejarLote(); lote = null; }
  // «Paciente n/N»: lista de trabajo de la que se viene (cola de revisión) o el lote de la residencia, con anterior/siguiente.
  let lista = $state<ListaTrabajo | null>(leerLista());
  let filasLote = $state<FilaLote[]>([]);
  const posLote = $derived(entrada.paciente ? filasLote.findIndex(f => f.pacienteId === entrada.paciente!.id) : -1);
  const posLista = $derived(lista ? posicion(lista, preparacion?.id, entrada.paciente?.id) : -1);
  function moverLote(d: -1 | 1) { const f = filasLote[posLote + d]; if (f && lote) abrirEnPreparar(f, lote); }
  async function moverLista(d: -1 | 1) {
    if (!lista) return;
    const e = lista.elementos[posLista + d]; if (!e) return;
    if (e.pacienteId === entrada.paciente?.id && e.preparacionId) { try { await abrirExistente(e.preparacionId); } catch (x) { avisar(mensaje(x), 'bloqueo'); } return; }
    abrirElemento(e);
  }
  function salirDeLista() { dejarLista(); lista = null; }

  // Una corrección tiene el mismo paciente y periodo que el blíster al que corrige: su progreso de llenado va aparte
  // (con su id), para que nunca herede los alvéolos marcados del original.
  const claveLlenado = $derived(`spd.llenado.${entrada.paciente?.id ?? 0}.${entrada.desde}.${entrada.dias}${preparacion?.corrigeA ? `.p${preparacion.id}` : ''}`);
  const bloqueada = $derived(!!preparacion);
  const pacienteIdPrep = $derived(entrada.paciente?.id);

  onMount(async () => {
    sesion = await cargarSesion();
    try { ajustes = await datos(spd.obtenerAjustes()); } catch { /* sin ajustes: valores estándar */ }
    const abrir = tomarPaso('spd.abrirPreparacion'); const aMedias = Number(tomarPaso('spd.abrirLlenado'));
    try {
      if (abrir && Number(abrir)) await abrirExistente(Number(abrir));
      else if (aMedias) {
        const l = (await datos(spd.obtenerLlenado({ llenadoId: aMedias })))?.llenado;
        if (l) await seguirLlenado(l); else avisar('Ese blíster ya no está a medio llenar.', 'atencion');
      }
      else {
        const curso = leerLocal<{ preparacionId?: number; entrada?: EntradaPreparar; paso?: Paso } | null>(CLAVE_CURSO, null);
        if (curso?.preparacionId && (!pacienteId || curso.entrada?.paciente?.id === pacienteId)) await abrirExistente(curso.preparacionId, curso.paso);
        else if (curso?.entrada && !pacienteId) { entrada = { ...nuevaEntrada(), ...curso.entrada, desde: curso.entrada.desde >= hoy ? curso.entrada.desde : proximoLunes() };
          fechaDada = curso.entrada.desde >= hoy ? curso.entrada.paciente?.id ?? null : null; }
      }
    } catch (e) { errorCarga = mensaje(e); borrarLocal(CLAVE_CURSO); }
    // Modo Residencia: sólo si este paciente es de ese centro (si no, esta pantalla trabaja como siempre).
    if (lote) {
      const l = pacienteId ? await spd.loteResidencia({ centroId: lote.centroId, desde: lote.desde, dias: lote.dias }) : null;
      if (!l?.ok || !l.datos.grupos.some(g => g.filas.some(f => f.pacienteId === pacienteId))) lote = null;
      else filasLote = l.datos.grupos.flatMap(g => g.filas);
    }
    // Un paciente del lote sin blíster aún empieza con las fechas del lote.
    if (lista && posicion(lista, preparacion?.id, pacienteId) < 0) { lista = null; }
    if (lote && pacienteId && !preparacion) {
      entrada = { ...entrada, desde: lote.desde, dias: lote.dias, modoInicio: lote.desde === proximoLunes() ? 'lunes' : lote.desde === hoy ? 'hoy' : 'otra' };
    }
    listo = true;
  });

  async function abrirExistente(id: number, pasoPreferido?: Paso) {
    const r = await datos(spd.obtenerPreparacion(id));
    const p = r.preparacion;
    if (p.estado === 'anulado') {
      sustituto = p.corregidoPor ? { id: p.corregidoPor, idPublico: p.corregidoPorIdPublico ?? '' } : null;
      errorCarga = p.corregidoPor ? `El blíster ${corto(p.idPublico)} está anulado: lo sustituye el blíster ${corto(p.corregidoPorIdPublico ?? '')} (corrección).`
        : `El blíster ${p.idPublico} está anulado: no se puede continuar con él.`;
      borrarLocal(CLAVE_CURSO); return;
    }
    sustituto = null; errorCarga = '';
    preparacion = p; evaluacion = r.evaluacion;
    entrada = { paciente: { id: p.pacienteId, nombre: p.pacienteNombre }, modoInicio: 'otra', desde: p.fechaInicio,
      dias: ([7, 14, 28].includes(diasHasta(p.fechaInicio, p.fechaFin) + 1) ? diasHasta(p.fechaInicio, p.fechaFin) + 1 : 7) as 7 | 14 | 28, validez: p.validezDias, justificacion: p.justificacionValidez ?? '' };
    paso = p.estado === 'borrador' ? (pasoPreferido === 'revisar' ? 'revisar' : 'llenar') : 'validar';
  }

  // Primer día propuesto: el siguiente al último blíster del paciente, para que no haya un hueco ni un solape. Lo calcula el
  // programa (agenda) y se puede cambiar. No pisa una fecha que ya venga dada: un borrador retomado o el lote de una residencia.
  let sugerencia = $state<{ id: number; plan: PlanAgenda | null } | null>(null);
  let fechaDada = $state<number | null>(null);
  const esperandoFecha = $derived(!!entrada.paciente && !preparacion && sugerencia?.id !== entrada.paciente.id);
  $effect(() => {
    const id = entrada.paciente?.id;
    if (!listo || !id || preparacion || sugerencia?.id === id) return;
    let vigente = true;
    spd.sugerirInicio(id).then(r => {
      if (!vigente) return;
      const plan = r.ok ? r.datos : null;   // si no se sabe, se queda el día de siempre y se elige a mano
      sugerencia = { id, plan };
      if (lote || fechaDada === id || !plan?.desdeSugerido) return;
      entrada.desde = plan.desdeSugerido;
      entrada.modoInicio = (plan.dias ?? 0) > 0 ? 'seguido' : 'hoy';
    });
    return () => { vigente = false; };
  });

  // Las alergias, junto al nombre y en los cuatro pasos: quien llena y quien valida las tiene delante.
  let alergias = $state<string[]>([]);
  $effect(() => {
    const id = entrada.paciente?.id; alergias = [];
    if (!id) return;
    let vigente = true;
    spd.listarSalud(id).then(r => { if (vigente && r.ok) alergias = r.datos.filter(x => x.tipo === 'alergia' && x.vigente).map(x => x.descripcion); });
    return () => { vigente = false; };
  });
  // Cada paso empieza por arriba: al validar se aterrizaba en el final de la página, con los avisos fuera de la vista.
  $effect(() => { void [paso, preparacion?.id]; document.querySelector('.contenido')?.scrollTo(0, 0); });

  // Recuerda dónde se quedó (se retoma tras una interrupción)
  $effect(() => {
    if (!listo) return;
    // Validado, ya no está en curso: «Preparar un blíster» empieza uno nuevo (para entregarlo se abre desde Hoy o Blísteres).
    if (preparacion && !['borrador', 'preparado'].includes(preparacion.estado)) { borrarLocal(CLAVE_CURSO); return; }
    guardarLocal(CLAVE_CURSO, { preparacionId: preparacion?.id, entrada: $state.snapshot(entrada), paso });
  });

  // Evaluación automática al cambiar paciente / fechas / validez (mientras aún no hay borrador guardado)
  let seq = 0;
  function paramsEval(): EvaluarPreparacionParams | null {
    if (!entrada.paciente || !/^\d{4}-\d{2}-\d{2}$/.test(entrada.desde)) return null;
    return { pacienteId: entrada.paciente.id, desde: entrada.desde, dias: entrada.dias, fechaPreparacion: hoy, diasValidez: entrada.validez, justificacion: entrada.justificacion.trim() || undefined,
      omisiones: entrada.omisiones?.length ? $state.snapshot(entrada.omisiones) : undefined,
      sustituciones: entrada.sustituciones?.length ? $state.snapshot(entrada.sustituciones) : undefined };
  }
  // Omitir y sustituir: sólo mientras el blíster no está guardado (viajan en la evaluación y se guardan al marcarlo).
  function omitir(tratamientoId: number, motivo: string) { entrada.omisiones = [...(entrada.omisiones ?? []).filter(o => o.tratamientoId !== tratamientoId), { tratamientoId, motivo }]; }
  function quitarOmision(tratamientoId: number) { entrada.omisiones = (entrada.omisiones ?? []).filter(o => o.tratamientoId !== tratamientoId); }
  function sustituir(x: SustitucionEntrada) { entrada.sustituciones = [...(entrada.sustituciones ?? []).filter(o => o.tratamientoId !== x.tratamientoId), x]; }
  function quitarSustitucion(tratamientoId: number) { entrada.sustituciones = (entrada.sustituciones ?? []).filter(o => o.tratamientoId !== tratamientoId); }
  // Cómo se comprobó cada caja al llenar (escaneada o con datos reutilizados): viaja al marcar el blíster como preparado.
  const claveVerif = $derived(claveLlenado + '.verificaciones');
  function verificar(v: VerificacionCaja) {
    const l = leerLocal<VerificacionCaja[]>(claveVerif, []);
    if (l.some(x => x.envaseId === v.envaseId && x.origen === v.origen)) return;
    guardarLocal(claveVerif, [...l, v]);
    if (ultimoAvance) guardarAvance(ultimoAvance.huella, ultimoAvance.a);
  }

  // ── llenado a medias: lo marcado se guarda en la base cifrada según se marca (lib/llenado-guardado.ts) ──
  /** Con qué se calculó la evaluación que hay en pantalla (lo marcado se guarda con ESO, no con lo que se esté cambiando). */
  let evaluadoCon: EvaluarPreparacionParams | null = null;
  type Avance = { hechos: string[]; lineasHechas: string[]; pila: DatosLlenado['avance']['pila'] };
  let ultimoAvance: { huella: string; a: Avance } | null = null;
  let errorGuardado = $state<FalloLlenado | null>(null);
  guardaLlenado.alCambiar = (e) => { errorGuardado = e; };
  let vueltaPuerta = $state(0);
  function guardarAvance(huella: string, a: Avance) {
    ultimoAvance = { huella, a };
    if (marcando) return;   // se está cerrando: lo marcado ya se ha guardado (`vaciar`), y si no se puede cerrar se vuelve a guardar
    const de = preparacion ? { preparacionId: preparacion.id } : evaluadoCon ? { evaluacion: evaluadoCon } : null;
    if (!de || (preparacion && preparacion.estado !== 'borrador')) return;
    if (!a.hechos.length && !a.lineasHechas.length && guardaLlenado.conoce(claveLlenado) === undefined) return;   // aún no hay nada puesto
    guardaLlenado.anotar(claveLlenado, { ...de, huella, avance: { ...a, verificaciones: leerLocal<VerificacionCaja[]>(claveVerif, []), modo: leerModoLlenado() } });
  }
  const hayMarcas = () => leerLocal<unknown>(claveLlenado, null) !== null;
  function borrarMarcas() {
    for (const k of ['', '.lineas', '.pila', '.base']) borrarLocal(claveLlenado + k);
    borrarLocal(claveVerif); guardaLlenado.olvidar(claveLlenado); ultimoAvance = null;
  }
  /** La persona ya lo ha comparado con el blíster: se pone lo marcado donde lo lee «Llenar». */
  function recuperar(r: LlenadoRecuperado) {
    const a = r.avance!, ev = r.evaluacion!, p = r.parametros;
    if (p) {
      entrada = { ...entrada, validez: p.diasValidez ?? entrada.validez, justificacion: p.justificacion ?? '', omisiones: p.omisiones, sustituciones: p.sustituciones };
      seq++; evaluadoCon = p; errorEval = ''; evaluando = false;
    }
    evaluacion = ev;
    guardarLocal(claveLlenado, a.hechos); guardarLocal(claveLlenado + '.lineas', a.lineasHechas); guardarLocal(claveLlenado + '.pila', a.pila);
    guardarLocal(claveLlenado + '.base', { huella: ev.huellaReparto, pasos: ev.pasosLlenado ?? [] }); guardarLocal(claveVerif, a.verificaciones);
    if (a.modo && a.modo !== leerModoLlenado()) guardarModoLlenado(a.modo);
    guardaLlenado.adoptar(claveLlenado, r.llenado.id, { ...(p ? { evaluacion: p } : { preparacionId: r.llenado.preparacionId! }), huella: ev.huellaReparto!, avance: a });
  }
  /** Seguir con un blíster a medio llenar de la lista (o de «Hoy»): va directo a «Llenar», que enseña lo recuperado. */
  async function seguirLlenado(l: LlenadoEnCurso) {
    if (l.preparacionId) { await abrirExistente(l.preparacionId, 'llenar'); return; }
    fechaDada = l.pacienteId;
    entrada = { ...nuevaEntrada(), paciente: { id: l.pacienteId, nombre: l.pacienteNombre }, modoInicio: 'otra', desde: l.desde, dias: l.dias as 7 | 14 | 28 };
    paso = 'llenar';
  }
  /** Lo marcado ya no es del reparto de ahora: se vuelve a calcular y, al volver a «Llenar», se comprueba alvéolo por alvéolo. */
  async function volverACalcular() {
    paso = 'revisar';
    if (!preparacion) { vuelta++; return; }
    try { await abrirExistente(preparacion.id, 'revisar'); } catch (e) { avisar(mensaje(e), 'bloqueo'); }
  }
  let vuelta = $state(0);
  $effect(() => {
    const p = paramsEval(); const congelada = bloqueada; const ok = listo; void vuelta;
    if (!ok || congelada) return;
    if (!p) { evaluacion = null; errorEval = ''; return; }
    if (esperandoFecha) { evaluando = true; return; }   // aún no se sabe desde qué día: no se evalúa un periodo que va a cambiar
    const mi = ++seq; evaluando = true;
    const t = setTimeout(async () => {
      const r = await spd.evaluarPreparacion(p);
      if (mi !== seq) return;
      evaluando = false;
      if (r.ok) { evaluadoCon = p; evaluacion = r.datos; errorEval = ''; } else { evaluacion = null; errorEval = r.error; }
    }, 300);
    return () => clearTimeout(t);
  });

  async function marcarPreparado(c: { temperatura: number; humedad: number; observaciones?: string }, quedarse = false): Promise<boolean> {
    marcando = true; errorMarcar = ''; codigoMarcar = '';
    try {
      // Lo que consta puesto tiene que estar guardado antes: con eso comprueba el programa que es del reparto que se va a guardar.
      if (!preparacion || preparacion.estado === 'borrador') {
        const mal = await guardaLlenado.vaciar();
        if (mal) throw Object.assign(new Error(mal.texto), { codigo: mal.codigo });
      }
      let id = preparacion?.id;
      if (!id) {
        const p = paramsEval()!;
        const creada = await datos(spd.crearPreparacion({ ...p, temperatura: c.temperatura, humedad: c.humedad, observaciones: c.observaciones }));
        preparacion = creada; id = creada.id;
      }
      if (preparacion!.estado === 'borrador') {
        // Una caja comprobada que ya no se usa (se omitió su medicamento) no se manda: no es de este blíster.
        const usadas = new Set(evaluacion?.lineasReparto.map(l => l.envaseId));
        const verificaciones = leerLocal<VerificacionCaja[]>(claveVerif, []).filter(v => usadas.has(v.envaseId));
        preparacion = await datos(spd.marcarPreparada(id, verificaciones.length ? { verificaciones } : undefined));
      }
      const r = await datos(spd.obtenerPreparacion(id));
      preparacion = r.preparacion;
      if (!quedarse) { evaluacion = r.evaluacion; paso = 'validar'; }
      return true;
    } catch (e) { errorMarcar = mensajeError(e); codigoMarcar = (e as { codigo?: string }).codigo ?? ''; marcando = false; if (ultimoAvance) guardarAvance(ultimoAvance.huella, ultimoAvance.a); return false; } finally { marcando = false; }
  }
  /**
   * Prerrevisión → «Descargar etiqueta en PDF»: guarda el blíster como preparado (sin pasar a Validar) y descarga la etiqueta
   * con la plantilla y el modo de impresión elegidos en Ajustes. Hasta validar es la etiqueta PROVISIONAL: lleva la marca
   * «SIN VALIDAR» que pone el programa. Devuelve el texto de error ('' si fue bien).
   */
  async function pdfEtiqueta(c: { temperatura: number; humedad: number; observaciones?: string }): Promise<string> {
    if (!(await marcarPreparado(c, true)) || !preparacion) return errorMarcar || 'No se ha podido guardar el blíster.';
    try {
      const config = await datos(spd.normalizarConfigImpresion(ajustes?.impresionEtiquetas ?? null));
      const tam = await datos(spd.tamanoDeEtiqueta(config));
      const vista = await datos(spd.vistaEtiqueta(preparacion.id, tam));
      const comp = await datos(spd.componerImpresion(vista.html, config, config.modo, 1));
      const r = await datos(spd.exportarPdf(comp.html, nombrePdfSugerido('etiqueta-provisional', preparacion.pacienteNombre), { anchoMm: comp.anchoMm || undefined, altoMm: comp.altoMm || undefined }));
      if (r) avisar(`Etiqueta provisional guardada en ${r.ruta}.`, 'ok');
      return '';
    } catch (e) { return `No se ha podido descargar la etiqueta: ${mensajeError(e)}`; }
  }
  /** Cancelar la preparación: si ya está guardada se anula con el motivo; si no, se descarta lo marcado en pantalla. */
  async function cancelarPreparacion(motivo: string) {
    try {
      await guardaLlenado.vaciar();
      const aMedias = guardaLlenado.conoce(claveLlenado);
      if (preparacion) await datos(spd.anularPreparacion(preparacion.id, motivo));
      else if (aMedias !== undefined) await datos(spd.descartarLlenado(aMedias, motivo));
      borrarMarcas();
      avisar(preparacion ? 'Preparación anulada. Queda en el historial con el motivo.' : aMedias !== undefined ? 'Preparación cancelada. Vacía el blíster: lo que se había puesto queda en el historial con el motivo.' : 'Preparación cancelada: no se ha guardado nada.', 'ok');
      nueva();
    } catch (e) { avisar(mensajeError(e), 'bloqueo'); }
  }
  /**
   * Otra caja durante la preparación: la caja nueva ya está guardada (y, si hacía falta, corregidas las unidades de la
   * que se acabó). Se vuelve a repartir con las cajas de ahora: sin blíster guardado, evaluando otra vez; con un borrador,
   * rehaciendo su reparto guardado (auditado). Un blíster ya preparado tiene el reparto congelado: no se toca.
   */
  async function cajaAnadida(motivo: string): Promise<EvaluacionPreparacion> {
    if (preparacion && preparacion.estado !== 'borrador') {
      throw new Error('Este blíster ya está guardado como preparado: su reparto (cajas y lotes) está congelado. Para usar otra caja, cancélalo (se anula con el motivo) y prepáralo de nuevo.');
    }
    if (preparacion) {
      const r = await datos(spd.rehacerRepartoBorrador(preparacion.id, motivo));
      preparacion = r.preparacion; evaluacion = r.evaluacion;
      return r.evaluacion;
    }
    const p = paramsEval();
    if (!p) throw new Error('Falta el paciente o el primer día de toma.');
    seq++;   // una evaluación automática que esté en marcha ya no cuenta
    const r = await datos(spd.evaluarPreparacion(p));
    evaluadoCon = p; evaluacion = r; errorEval = ''; evaluando = false;
    return r;
  }
  function cambioPreparacion(p: PreparacionDto) { preparacion = p; }
  function vaciar() {
    borrarLocal(CLAVE_CURSO); preparacion = null; evaluacion = null; sugerencia = null; fechaDada = null;
    entrada = { ...nuevaEntrada(), paciente: null }; paso = 'revisar'; errorMarcar = ''; errorCarga = '';
  }
  // La dirección lleva el paciente anterior: si se queda, esta misma pantalla lo vuelve a cargar.
  function nueva() { vaciar(); if (pacienteId) location.hash = rutas.preparar(); }
  /** El blíster abierto se ha anulado porque ya no era lo que tocaba: mismo paciente y periodo, desde «Revisar» y sin nada marcado. */
  function repetir() {
    borrarMarcas();
    const { paciente, desde, dias, validez, justificacion } = entrada;
    vaciar();
    fechaDada = paciente?.id ?? null;   // se repite SU periodo: no se cambia por el que propone la agenda
    entrada = { ...nuevaEntrada(), paciente, desde: desde >= hoy ? desde : hoy, dias, validez, justificacion, modoInicio: 'otra' };
    avisar('Blíster anulado. Revisa y llena el nuevo con los datos de hoy.', 'ok');
  }

  const puedeIr = (p: Paso) => p === 'revisar' ? !preparacion || preparacion.estado === 'borrador' || preparacion.estado === 'preparado'
    : p === 'llenar' ? !!evaluacion && (!preparacion || preparacion.estado === 'borrador' || preparacion.estado === 'preparado')
    : !!preparacion && preparacion.estado !== 'borrador';
  // Cuatro pasos a la vista; «Etiqueta y entrega» vive en la misma pantalla que «Validar» y se enciende al validar.
  type PasoVisual = Paso | 'etiqueta';
  const PASOS: { id: PasoVisual; nombre: string; ayuda: string }[] = [
    { id: 'revisar', nombre: 'Revisar', ayuda: 'Paciente, días y lo que impide preparar' },
    { id: 'llenar', nombre: 'Llenar', ayuda: 'Poner cada medicamento donde marca el mapa' },
    { id: 'validar', nombre: 'Validar', ayuda: 'El farmacéutico compara con el mapa' },
    { id: 'etiqueta', nombre: 'Etiqueta y entrega', ayuda: 'Imprimir y registrar quién lo recoge' },
  ];
  const validada = $derived(preparacion?.estado === 'validado' || preparacion?.estado === 'entregado');
  const pasoVisual = $derived<PasoVisual>(paso === 'validar' && validada ? 'etiqueta' : paso);
  const orden = (p: PasoVisual) => PASOS.findIndex(x => x.id === p);
  const hecho = (i: number) => preparacion?.estado === 'entregado' || orden(pasoVisual) > i;
  const puedeIrVisual = (p: PasoVisual) => p === 'etiqueta' ? validada : puedeIr(p);

  const hojaVista = $derived(evaluacion ? { html: hojaTrabajoHtml(evaluacion, { desde: entrada.desde, dias: entrada.dias }), imprimible: true, problemas: [], faltan: [] } : null);
</script>

<header class="cab-preparar">
  <div class="quien" data-prueba="cabecera-preparar">
    <h1>{entrada.paciente ? entrada.paciente.nombre : 'Preparar un blíster'}</h1>
    <p class="subtitulo">{#if entrada.paciente}{paso === 'revisar' && !preparacion ? 'Preparar un blíster' : `Blíster del ${fechaCorta(entrada.desde)} al ${fechaCorta(sumarDias(entrada.desde, entrada.dias - 1))}`}{lote ? ` · ${lote.centro}` : ''}{preparacion ? ` · ${corto(preparacion.idPublico)}` : ''}{preparacion?.corrigeA ? ` · corrige a ${corto(preparacion.corrigeAIdPublico ?? '')}` : ''}{:else}Revisa, llena y valida, paso a paso.{/if}{#if preparacion || entrada.paciente}{' · '}<button class="btn enlace en-linea" type="button" onclick={nueva}>Cambiar de paciente</button>{/if}</p>
    {#if alergias.length}<p class="alergias-paciente" data-prueba="alergias-preparar"><Icono n="alerta" tam={15} /><strong>Alergias:</strong> {alergias.join(' · ')}</p>{/if}
  </div>
  <nav class="pasos" aria-label="Pasos para preparar">
    {#each PASOS as p, i (p.id)}
      <button type="button" class="paso" class:activo={pasoVisual === p.id && !hecho(i)} class:hecho={hecho(i)} aria-current={pasoVisual === p.id ? 'step' : undefined}
        disabled={!puedeIrVisual(p.id)} onclick={() => (paso = p.id === 'etiqueta' ? 'validar' : p.id)} style="cursor:{puedeIrVisual(p.id) ? 'pointer' : 'default'};font:inherit;text-align:left" data-prueba="paso-{p.id}"
        title={p.ayuda}>
        <span class="num" aria-hidden="true">{hecho(i) ? '✓' : i + 1}</span><span class="txt">{p.nombre}</span>
        <span class="solo-lectores">{hecho(i) ? '(hecho)' : pasoVisual === p.id ? '(paso actual)' : ''}</span>
      </button>
    {/each}
  </nav>
</header>

{#if lote}
  <div class="barra-residencia" id="modo-residencia">
    <Icono n="residencia" tam={18} /><span><strong>Residencia: {lote.centro}</strong> · {lote.dias} días desde el {fechaCorta(lote.desde)}</span>
    {#if posLote >= 0}
      <span class="fila" style="gap:.3rem" data-prueba="lista-trabajo">
        <button class="btn mini" type="button" onclick={() => moverLote(-1)} disabled={posLote <= 0} aria-label="Residente anterior de la lista">←</button>
        <span class="negrita" data-prueba="posicion-lista">Paciente {posLote + 1}/{filasLote.length}</span>
        <button class="btn mini" type="button" onclick={() => moverLote(1)} disabled={posLote >= filasLote.length - 1} aria-label="Residente siguiente de la lista">→</button>
      </span>
    {/if}
    <span class="espacio"></span>
    <a class="btn mini" href={rutaResidencia} data-prueba="volver-residencia">Volver a la lista</a>
    <button class="btn mini" class:principal={validada} type="button" onclick={irAlSiguiente} disabled={buscandoSiguiente} data-prueba="siguiente-paciente">Siguiente por preparar <Icono n="flecha" tam={16} /></button>
    <button class="btn enlace mini" type="button" onclick={salirDeResidencia} title="Dejar el modo Residencia" aria-label="Dejar el modo Residencia"><Icono n="x" tam={16} /></button>
  </div>
{:else if lista && posLista >= 0}
  <div class="barra-residencia">
    <span class="fila" style="gap:.3rem" data-prueba="lista-trabajo">
      <span class="suave pequeno">{lista.titulo}</span>
      <button class="btn mini" type="button" onclick={() => moverLista(-1)} disabled={posLista <= 0}>← Anterior</button>
      <span class="negrita" data-prueba="posicion-lista">Siguiente paciente ({posLista + 1}/{lista.elementos.length})</span>
      <button class="btn mini" type="button" onclick={() => moverLista(1)} disabled={posLista >= lista.elementos.length - 1} data-prueba="lista-siguiente">Siguiente →</button>
      <button class="btn enlace" type="button" onclick={salirDeLista} title="Dejar la lista" aria-label="Dejar la lista"><Icono n="x" tam={16} /></button>
    </span>
  </div>
{/if}
{#if errorCarga}<Nota gravedad="atencion" id="error-carga">{errorCarga}
  {#snippet accion()}{#if sustituto}{@const s = sustituto}<button class="btn" type="button" onclick={() => abrirExistente(s.id).catch(e => avisar(mensaje(e), 'bloqueo'))} data-prueba="abrir-sustituto">Abrir {corto(s.idPublico)}</button>{/if}{/snippet}</Nota>{/if}

{#if !listo}
  <div class="cargando-linea">Cargando…</div>
{:else if paso === 'revisar'}
  {#if !preparacion}<LlenadosPendientes pacienteId={entrada.paciente?.id} onSeguir={(l) => { seguirLlenado(l).catch(e => avisar(mensaje(e), 'bloqueo')); }} />{/if}
  <PasoRevisar bind:entrada pacienteIdInicial={pacienteId} plan={sugerencia?.id === entrada.paciente?.id ? sugerencia?.plan ?? null : null} {ajustes} {evaluacion} {evaluando} {errorEval} {bloqueada}
    yaPreparado={!!preparacion && preparacion.estado !== 'borrador'} onCajaAnadida={cajaAnadida}
    onSiguiente={() => (paso = 'llenar')} onHoja={() => (hojaAbierta = true)} />
{:else if paso === 'llenar'}
  {#snippet llenar()}{#if evaluacion}
    {#if errorGuardado && preparacion?.estado !== 'preparado'}<Nota gravedad="bloqueo" id="error-guardar-llenado">No se está guardando por dónde vas: {errorGuardado.texto}
      {#snippet accion()}
        {#if errorGuardado?.codigo === 'REPARTO_CAMBIADO'}<button class="btn" type="button" onclick={volverACalcular}>Volver a revisar</button>
        {:else if ['LLENADO_EN_CURSO', 'LLENADO_CERRADO', 'ESTADO'].includes(errorGuardado?.codigo ?? '')}<button class="btn" type="button" onclick={() => { borrarMarcas(); vueltaPuerta++; }}>Volver a abrir</button>
        {:else}<button class="btn" type="button" onclick={() => { void guardaLlenado.vaciar(); }}>Reintentar</button>{/if}
      {/snippet}</Nota>{/if}
    <PasoLlenar {evaluacion} claveGuardado={claveLlenado} {ajustes} {marcando} {errorMarcar} {codigoMarcar} {pacienteIdPrep} yaPreparado={preparacion?.estado === 'preparado'}
      rol={sesion?.rol} cambiosBloqueados={!!preparacion}
      onMarcar={(c) => { void marcarPreparado(c); }} onHoja={() => (hojaAbierta = true)} onAtras={() => (paso = 'revisar')}
      onVerificar={verificar} onOmitir={omitir} onQuitarOmision={quitarOmision} onSustituir={sustituir} onQuitarSustitucion={quitarSustitucion}
      onCancelar={cancelarPreparacion} onPdfEtiqueta={pdfEtiqueta} onCajaAnadida={cajaAnadida} onAvance={guardarAvance} />
  {:else}<div class="cargando-linea">Calculando el reparto…</div>{#if errorEval}<Nota gravedad="bloqueo">{errorEval}</Nota>{/if}{/if}{/snippet}
  {#key `${claveLlenado}·${vueltaPuerta}`}
    <LlenadoAMedias clave={claveLlenado} terminado={!!preparacion && preparacion.estado !== 'borrador'}
      pedir={preparacion ? { preparacionId: preparacion.id } : { pacienteId: entrada.paciente?.id, desde: entrada.desde, dias: entrada.dias }}
      {hayMarcas} onRecuperado={recuperar} onVacio={borrarMarcas} onRevisar={() => (paso = 'revisar')}>{@render llenar()}</LlenadoAMedias>
  {/key}
{:else if paso === 'validar' && evaluacion && preparacion}
  <PasoValidar {evaluacion} {preparacion} {sesion} {ajustes} onCambio={cambioPreparacion} onAtras={() => (paso = 'llenar')} onNueva={nueva} onCorregida={abrirCorreccion} onRepetir={repetir} />
{/if}

<Modal titulo="Hoja de trabajo" bind:abierto={hojaAbierta} ancho>
  {#if hojaVista}<VistaPrevia titulo="Hoja de trabajo para la mesa" vista={hojaVista} nombreArchivo={nombrePdfSugerido("hoja-de-trabajo", preparacion?.pacienteNombre)} impresora={ajustes?.impresoraDocumentos} />{/if}
</Modal>
