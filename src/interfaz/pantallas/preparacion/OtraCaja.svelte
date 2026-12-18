<script lang="ts">
  /**
   * «Añadir otra caja» sin salir de la preparación: para ESTE paciente y ESTE tratamiento.
   *
   * - En Llenar (`modo = 'llenar'`) primero se pregunta cuántas unidades tenía DE VERDAD la caja que se ha acabado al
   *   empezar este blíster (si el recuento del programa no coincide se corrige, sólo a la baja, con motivo y auditoría).
   * - Después se registra la caja nueva con las MISMAS comprobaciones que en «Entrada de cajas» (las hace el programa:
   *   CN, lote y caducidad obligatorios, duplicados, DataMatrix o texto con paréntesis, tratamiento que corresponde…).
   * Al guardar, quien abre el diálogo vuelve a repartir (FEFO): el reparto pasa a usar las dos cajas, con sus dos lotes.
   */
  import { untrack } from 'svelte';
  import { spd } from '../../api.ts';
  import type { Ajustes, EnvaseDto, EntradaEnvaseParams, ResultadoEntradaEnvase } from '../../../servicios/api.ts';
  import { constantes } from '../../lib/dominio.ts';
  import { fecha } from '../../lib/formato.ts';
  import { mensajeError } from '../../componentes/util.ts';
  import Modal from './Modal.svelte';
  import Nota from './Nota.svelte';
  import { pita } from './util.ts';

  type Caja = { envaseId: number; lote: string; caducidad: string };
  let { abierto = $bindable(false), modo, pacienteId, tratamiento, cajasDelReparto = [], finPeriodo = null, ajustes, onGuardada }: {
    abierto?: boolean; modo: 'revisar' | 'llenar'; pacienteId: number;
    tratamiento: { id: number; nombre: string } | null;
    /** Cajas de este medicamento en el reparto actual (la que se acaba es una de ellas). */
    cajasDelReparto?: Caja[];
    finPeriodo?: string | null; ajustes: Ajustes | null;
    /** La caja nueva ya está guardada: quien abre el diálogo rehace el reparto. */
    onGuardada: (c: { envaseId: number; lote: string; anterior: string | null }) => Promise<void> | void;
  } = $props();

  const { separadorGs: GS } = constantes();

  // ── paso 1 (sólo al llenar): recuento real de la caja que se acaba ──
  let paso = $state<'recuento' | 'caja'>('caja');
  let envases = $state<EnvaseDto[]>([]);
  let cargando = $state(false);
  let cajaAcabada = $state<number | ''>('');
  let coincide = $state<'si' | 'no' | ''>('');
  let realesTxt = $state(''); let motivo = $state('');
  let errorRecuento = $state(''); let guardandoRecuento = $state(false);
  const acabada = $derived(envases.find(e => e.id === cajaAcabada) ?? null);

  // ── paso 2: la caja nueva ──
  let escaneo = $state('');
  let cn = $state(''); let lote = $state(''); let caducidad = $state(''); let serie = $state(''); let lectura = $state('');
  let unidadesTxt = $state('');
  let resultado = $state<ResultadoEntradaEnvase | null>(null);
  let errorEscaneo = $state(''); let errorGuardar = $state(''); let guardando = $state(false);
  let duplicado = $state(false);

  // Cada vez que se abre empieza de cero.
  let abiertoAntes = false;
  $effect(() => {
    if (abierto && !abiertoAntes) untrack(() => { void empezar(); });
    abiertoAntes = abierto;
  });
  async function empezar() {
    escaneo = ''; cn = ''; lote = ''; caducidad = ''; serie = ''; lectura = ''; unidadesTxt = '';
    resultado = null; errorEscaneo = ''; errorGuardar = ''; duplicado = false;
    coincide = ''; realesTxt = ''; motivo = ''; errorRecuento = '';
    paso = modo === 'llenar' ? 'recuento' : 'caja';
    cajaAcabada = cajasDelReparto.length === 1 ? cajasDelReparto[0].envaseId : '';
    if (modo !== 'llenar') return;
    cargando = true;
    const r = await spd.listarEnvases(pacienteId, false);
    cargando = false;
    if (!r.ok) { errorRecuento = mensajeError(r); return; }
    const ids = new Set(cajasDelReparto.map(c => c.envaseId));
    envases = r.datos.filter(e => ids.has(e.id));
  }

  const num = (s: string) => Number(s.trim().replace(',', '.'));
  async function seguirTrasRecuento() {
    errorRecuento = '';
    if (!acabada) { errorRecuento = 'Elige qué caja se ha acabado.'; return; }
    if (!coincide) { errorRecuento = 'Di si el recuento del programa coincide con lo que tenía la caja.'; return; }
    if (coincide === 'no') {
      const n = num(realesTxt);
      if (!realesTxt.trim() || !Number.isFinite(n)) { errorRecuento = 'Escribe cuántas unidades tenía de verdad la caja.'; return; }
      if (motivo.trim().length < 5) { errorRecuento = 'Escribe el motivo (al menos 5 caracteres).'; return; }
      guardandoRecuento = true;
      const r = await spd.ajustarUnidadesEnvase(acabada.id, n, motivo.trim());
      guardandoRecuento = false;
      if (!r.ok) { errorRecuento = mensajeError(r); pita(); return; }
    }
    paso = 'caja';
  }

  // ── lectura del lector (o del texto con paréntesis) ──
  let escaneos = 0;
  async function leer() {
    const bruto = escaneo; const t = bruto.trim(); errorEscaneo = '';
    if (!t) return;
    const mio = ++escaneos;
    const sep = ajustes?.lector.separadorGs ?? '';
    const r = await spd.parsearGS1(bruto, { separadores: sep ? [sep] : [] });
    if (mio !== escaneos) return;
    if (!r.ok) { pita(); errorEscaneo = `No se ha podido leer el código: ${r.error} Escribe los datos a mano.`; return; }
    const l = r.datos;
    if (l.gtin === undefined) {
      // No es un DataMatrix: puede ser el código nacional tecleado.
      const rc = await spd.normalizarCN(t);
      if (mio !== escaneos) return;
      if (rc.ok && rc.datos) { cn = rc.datos; lote = ''; caducidad = ''; serie = ''; lectura = ''; escaneo = ''; return; }
      pita();
      errorEscaneo = t.startsWith('(') ? `No se puede usar ese texto: ${l.errores.join(' ')}` : 'No he podido leer ese código. Escanea el DataMatrix de la caja o escribe el código nacional, el lote y la caducidad.';
      return;
    }
    cn = l.cn ?? ''; caducidad = l.caducidad ?? ''; serie = l.serie ?? '';
    if (l.ambiguo) {
      // El lector no envió el separador: el lote no se adivina, lo escribe la persona mirando la caja.
      lote = ''; serie = ''; lectura = ''; pita();
      errorEscaneo = 'El lector no ha enviado el separador entre el lote y el número de serie: escribe el lote mirando la caja.';
    } else {
      lote = l.lote ?? '';
      lectura = sep && !t.startsWith('(') ? bruto.split(sep).join(GS) : bruto;
    }
    if (!l.cn) errorEscaneo = 'Ese código no es de un envase español: escribe el código nacional a mano.';
    escaneo = '';
  }

  // Máscara de caducidad: MM/AAAA (o MM/AA) y AAAA-MM-DD (como en «Entrada de cajas»).
  function mascara(v: string): string {
    const limpio = v.replace(/[^0-9/\-]/g, '');
    const d = limpio.replace(/\D/g, '');
    if (d.length >= 2 && Number(d.slice(0, 2)) > 12) return [d.slice(0, 4), d.slice(4, 6), d.slice(6, 8)].filter(Boolean).join('-');
    if (d.length <= 2) return limpio.endsWith('/') && d.length === 2 ? d + '/' : d;
    return d.slice(0, 2) + '/' + d.slice(2, 6);
  }
  function alCaducidad(e: Event) { const el = e.currentTarget as HTMLInputElement; caducidad = mascara(el.value); el.value = caducidad; lectura = ''; }

  const unidades = $derived(num(unidadesTxt));
  const unidadesOk = $derived(Number.isFinite(unidades) && unidades > 0 && Number.isInteger(unidades));
  function parametros(): EntradaEnvaseParams | null {
    if (!tratamiento || !cn.trim()) return null;
    return {
      pacienteId, tratamientoId: tratamiento.id, cn: cn.trim(),
      lote: (lectura ? lote.trim() : lote.trim().replace(/\s+/g, ' ').toUpperCase()) || undefined,
      caducidad: caducidad.trim() || undefined, numeroSerie: serie.trim() || undefined,
      lecturaDatamatrix: lectura || undefined, unidades: unidadesOk ? unidades : 0,
      // El programa avisa si la caja caduca antes del final de este blíster.
      ...(finPeriodo ? { finPrevistoPeriodo: finPeriodo } : {}),
    } as EntradaEnvaseParams;
  }

  // Comprobación en vivo (sin guardar), la misma que «Entrada de cajas».
  let secuencia = 0;
  $effect(() => {
    void [cn, lote, caducidad, serie, lectura, unidadesTxt, paso];
    if (paso !== 'caja') return;
    const p = parametros();
    if (!p) { resultado = null; return; }
    const mi = ++secuencia;
    const t = setTimeout(async () => {
      const r = await spd.comprobarEntradaEnvase(p);
      if (mi !== secuencia) return;
      resultado = r.ok ? r.datos : null;
      errorGuardar = r.ok ? '' : mensajeError(r);
    }, 250);
    return () => clearTimeout(t);
  });
  const faltan = $derived(!cn.trim() || !lote.trim() || !caducidad.trim() || !unidadesOk);
  const puedeGuardar = $derived(!faltan && !guardando && !(resultado?.bloqueos.length));

  async function guardar(esOtraCaja = false) {
    const p = parametros(); if (!p || faltan) return;
    guardando = true; errorGuardar = '';
    const r = await spd.registrarEnvase(esOtraCaja ? { ...p, confirmarDuplicado: true } : p);
    if (!r.ok) { guardando = false; errorGuardar = mensajeError(r); pita(); return; }
    if (!r.datos.ok || !r.datos.envaseId) {
      guardando = false;
      const dup = r.datos.bloqueos.find(b => b.codigo === 'POSIBLE_DUPLICADO');
      if (dup && r.datos.bloqueos.length === 1) { duplicado = true; return; }
      resultado = r.datos; pita(); return;
    }
    const anterior = acabada?.lote ?? cajasDelReparto[0]?.lote ?? null;
    try {
      await onGuardada({ envaseId: r.datos.envaseId, lote: r.datos.normalizado?.lote ?? p.lote ?? '', anterior });
      abierto = false;
    } catch (e) { errorGuardar = `La caja se ha guardado, pero no se ha podido rehacer el reparto: ${mensajeError(e)}`; }
    finally { guardando = false; }
  }
</script>

<Modal titulo={tratamiento ? `Añadir otra caja de ${tratamiento.nombre}` : 'Añadir otra caja'} bind:abierto ancho>
  {#if paso === 'recuento'}
    <p>Antes de añadir la caja nueva: ¿cuántas unidades tenía <strong>de verdad</strong> la caja que se ha acabado al empezar este blíster?
      (Las que has puesto de ella en este blíster más las que queden dentro.)</p>
    {#if cargando}<div class="cargando-linea">Cargando las cajas…</div>{/if}
    {#if cajasDelReparto.length > 1}
      <div class="campo"><label for="caja-acabada">¿Qué caja se ha acabado?</label>
        <select id="caja-acabada" bind:value={cajaAcabada} data-prueba="caja-acabada">
          <option value="">Elige la caja</option>
          {#each cajasDelReparto as c (c.envaseId)}<option value={c.envaseId}>Caja nº {c.envaseId} · lote {c.lote} · cad. {fecha(c.caducidad)}</option>{/each}
        </select></div>
    {/if}
    {#if acabada}
      <dl class="ficha-detalle" data-prueba="caja-acabada-datos">
        <dt>Caja</dt><dd>nº {acabada.id} · lote <strong>{acabada.lote}</strong> · cad. {fecha(acabada.caducidad)}</dd>
        <dt>El programa cuenta</dt><dd><strong data-prueba="recuento-programa">{acabada.unidadesRestantes}</strong> unidades (se registró con {acabada.unidadesInicio})</dd>
      </dl>
      <div class="apilado" role="radiogroup" aria-label="¿Coincide el recuento?">
        <label class="fila" style="gap:.5rem"><input type="radio" name="coincide" value="si" bind:group={coincide} data-prueba="recuento-coincide" /> Sí, tenía {acabada.unidadesRestantes}: no hay que corregir nada.</label>
        <label class="fila" style="gap:.5rem"><input type="radio" name="coincide" value="no" bind:group={coincide} data-prueba="recuento-no-coincide" /> No, tenía menos.</label>
      </div>
      {#if coincide === 'no'}
        <div class="dos-campos margen-s">
          <div class="campo"><label for="reales">Unidades que tenía de verdad</label>
            <input id="reales" bind:value={realesTxt} inputmode="decimal" autocomplete="off" class="mono" data-prueba="unidades-reales" />
            <span class="ayuda">Sólo se puede corregir a la baja. Con 0 la caja queda agotada.</span></div>
          <div class="campo"><label for="motivo-recuento">Motivo</label>
            <textarea id="motivo-recuento" bind:value={motivo} data-prueba="motivo-recuento" placeholder="Por qué no coincide: recuento al llenar, unidades rotas…"></textarea></div>
        </div>
        <Nota gravedad="info">Queda anotado quién lo corrige, cuándo, cuántas había antes y cuántas después, y el motivo.</Nota>
      {/if}
    {:else if !cargando && cajasDelReparto.length === 1}
      <Nota gravedad="atencion">No encuentro esa caja entre las cajas en uso del paciente.</Nota>
    {/if}
    {#if errorRecuento}<Nota gravedad="bloqueo">{errorRecuento}</Nota>{/if}
  {:else}
    <p class="sin-margen">Escanea la caja nueva o escribe el texto que va debajo del código, con los paréntesis. Sin lector, escribe el código nacional, el lote y la caducidad.</p>
    <div class="escaneo margen-s">
      <input bind:value={escaneo} onkeydown={(e) => { if (e.key === 'Enter') { e.preventDefault(); void leer(); } }} placeholder="Pasa el lector por la caja nueva…"
        autocomplete="off" spellcheck="false" aria-label="Escanear la caja nueva" data-prueba="otra-caja-escaneo" />
      <button class="btn" type="button" onclick={leer} disabled={!escaneo.trim()}>Leer</button>
    </div>
    {#if errorEscaneo}<Nota gravedad="atencion">{errorEscaneo}</Nota>{/if}
    <div class="dos-campos margen-s">
      <div class="campo"><label for="oc-cn">Código nacional (CN)</label><input id="oc-cn" bind:value={cn} oninput={() => (lectura = '')} inputmode="numeric" autocomplete="off" class="mono" data-prueba="otra-caja-cn" /></div>
      <div class="campo"><label for="oc-unidades">Unidades de la caja</label><input id="oc-unidades" bind:value={unidadesTxt} inputmode="numeric" autocomplete="off" class="mono" data-prueba="otra-caja-unidades" /></div>
      <div class="campo"><label for="oc-lote">Lote <span class="suave">(obligatorio)</span></label><input id="oc-lote" bind:value={lote} oninput={() => (lectura = '')} autocomplete="off" spellcheck="false" data-prueba="otra-caja-lote" /></div>
      <div class="campo"><label for="oc-cad">Caducidad <span class="suave">(obligatoria)</span></label><input id="oc-cad" value={caducidad} oninput={alCaducidad} inputmode="numeric" placeholder="MM/AAAA" autocomplete="off" class="mono" data-prueba="otra-caja-caducidad" /></div>
    </div>
    <details><summary>Número de serie (sólo si la caja lo trae)</summary>
      <div class="campo margen-s"><input aria-label="Número de serie" bind:value={serie} oninput={() => (lectura = '')} autocomplete="off" spellcheck="false" /></div>
    </details>
    {#if resultado?.normalizado}
      <div class="resumen-envase margen-s"><span class="nombre">{resultado.medicamentoNombre ?? ''}</span>
        <span>Lote <strong>{resultado.normalizado.lote}</strong> · caduca el <strong>{fecha(resultado.normalizado.caducidad)}</strong></span></div>
    {/if}
    <div aria-live="polite" data-prueba="otra-caja-avisos">
      {#each resultado?.bloqueos ?? [] as a (a.codigo + a.texto)}<Nota gravedad="bloqueo">{a.texto}</Nota>{/each}
      {#each resultado?.atencion ?? [] as a (a.codigo + a.texto)}<Nota gravedad="atencion">{a.texto}</Nota>{/each}
      {#if duplicado}
        <Nota gravedad="atencion"><strong>Esta caja parece ya registrada</strong> (mismo lote, caducidad y unidades). Si es la misma caja, no la guardes otra vez: se contarían dos veces sus unidades.
          {#snippet accion()}<button class="btn" type="button" onclick={() => guardar(true)} disabled={guardando} data-prueba="otra-caja-duplicado-si">Sí, es otra caja física</button>{/snippet}</Nota>
      {/if}
      {#if errorGuardar}<Nota gravedad="bloqueo">{errorGuardar}</Nota>{/if}
    </div>
  {/if}
  {#snippet pie()}
    <button class="btn" type="button" onclick={() => (abierto = false)}>Cancelar</button>
    {#if paso === 'recuento'}
      <button class="btn principal" type="button" onclick={seguirTrasRecuento} disabled={guardandoRecuento || !acabada || !coincide} data-prueba="seguir-recuento">
        {guardandoRecuento ? 'Guardando…' : coincide === 'no' ? 'Corregir y añadir la caja nueva' : 'Añadir la caja nueva'} →</button>
    {:else}
      <button class="btn principal" type="button" onclick={() => guardar()} disabled={!puedeGuardar} data-prueba="otra-caja-guardar">
        {guardando ? 'Guardando…' : 'Guardar la caja y repartir'}</button>
    {/if}
  {/snippet}
</Modal>
