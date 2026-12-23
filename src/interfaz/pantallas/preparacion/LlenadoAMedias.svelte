<script lang="ts">
  /**
   * Antes de llenar: ¿hay ya un llenado a medias de este blíster? (se bloqueó la pantalla, se cerró el programa o cambió la
   * persona). Si lo hay, se enseña lo que consta puesto para compararlo con el blíster físico, y sólo se sigue cuando la persona
   * lo confirma. Si la pauta, las cajas o la disposición han cambiado, no se recupera: se dice qué ha cambiado.
   * Todo lo decide el programa (`obtenerLlenado`); aquí se enseña.
   */
  import { onDestroy, onMount, type Snippet } from 'svelte';
  import { spd } from '../../api.ts';
  import type { LlenadoRecuperado } from '../../../servicios/api.ts';
  import { guardaLlenado } from '../../lib/llenado-guardado.ts';
  import { mensajeError } from '../../componentes/util.ts';
  import Leyenda from './Leyenda.svelte';
  import Mapa from './Mapa.svelte';
  import Modal from './Modal.svelte';
  import Nota from './Nota.svelte';
  import { cuandoSeGuardo } from './util.ts';

  let { clave, terminado = false, pedir, hayMarcas, onRecuperado, onVacio, onRevisar, children }: {
    clave: string; /** El blíster ya está preparado: no hay nada que retomar. */ terminado?: boolean; pedir: { preparacionId?: number; pacienteId?: number; desde?: string; dias?: number };
    /** ¿La pantalla conserva lo marcado? (se ha salido del paso y se vuelve, sin cerrar la sesión). */
    hayMarcas: () => boolean;
    onRecuperado: (r: LlenadoRecuperado) => void;
    /** No hay nada guardado de este blíster: se empieza (o se ha descartado lo que había). */
    onVacio: () => void; onRevisar: () => void; children: Snippet;
  } = $props();

  let fase = $state<'mirando' | 'libre' | 'comprobar' | 'cambiado'>('mirando');
  let r = $state.raw<LlenadoRecuperado | null>(null);
  let error = $state(''); let trabajando = $state(false);
  async function mirar() {
    if (terminado) { fase = 'libre'; return; }
    fase = 'mirando'; error = '';
    await guardaLlenado.vaciar();   // lo que hubiera pendiente de guardar, antes de preguntar
    const x = await spd.obtenerLlenado(pedir);
    if (!x.ok) { error = mensajeError(x); return; }
    if (!x.datos) { if (guardaLlenado.conoce(clave) !== undefined) onVacio(); fase = 'libre'; return; }
    if (guardaLlenado.conoce(clave) === x.datos.llenado.id && hayMarcas()) { fase = 'libre'; return; }
    r = x.datos; fase = x.datos.recuperable ? 'comprobar' : 'cambiado';
  }
  onMount(() => { void mirar(); });
  onDestroy(() => { void guardaLlenado.vaciar(); });

  const hechos = $derived(new Set(r?.avance?.hechos ?? []));
  /** Alvéolos en los que consta puesta sólo la parte de una de sus cajas. */
  const aMitad = $derived(new Set((r?.avance?.lineasHechas ?? []).map(l => l.slice(0, l.lastIndexOf(':'))).filter(k => !hechos.has(k))));
  const progreso = $derived.by(() => {
    const p: Record<number, { hechos: number; total: number }> = {};
    for (const paso of r?.evaluacion?.pasosLlenado ?? []) {
      const claves = new Set(paso.celdas.map(c => `${c.mapa}:${c.fila}:${c.columna}:${paso.tratamientoId}`));
      p[paso.tratamientoId] = { hechos: [...claves].filter(k => hechos.has(k)).length, total: claves.size };
    }
    return p;
  });

  async function seguir() {
    if (!r) return;
    trabajando = true; error = '';
    const x = await spd.retomarLlenado(r.llenado.id);
    trabajando = false;
    if (!x.ok) { if (x.codigo === 'PERMISO') error = mensajeError(x); else { await mirar(); } return; }
    onRecuperado(r); fase = 'libre';
  }

  // ── empezar de cero ──
  const MIN_MOTIVO = 5;
  let descartando = $state(false); let vaciado = $state(false); let motivo = $state(''); let errorDescartar = $state('');
  function pedirDescartar() { vaciado = false; motivo = ''; errorDescartar = ''; descartando = true; }
  async function descartar() {
    if (!r) return;
    trabajando = true; errorDescartar = '';
    const x = await spd.descartarLlenado(r.llenado.id, motivo.trim());
    trabajando = false;
    if (!x.ok) { errorDescartar = mensajeError(x); return; }
    descartando = false; onVacio(); fase = 'libre';
  }
</script>

{#if fase === 'libre'}
  {@render children()}
{:else if fase === 'mirando'}
  {#if error}
    <Nota gravedad="bloqueo" id="llenado-sin-comprobar">No se ha podido comprobar si este blíster ya se estaba llenando: {error}
      {#snippet accion()}<button class="btn" type="button" onclick={mirar}>Reintentar</button>{/snippet}</Nota>
  {:else}<div class="tarjeta cargando-linea">Comprobando si este blíster ya se estaba llenando…</div>{/if}
{:else if r}
  {@const l = r.llenado}
  <section class="tarjeta apilado" aria-labelledby="t-a-medias" data-prueba="llenado-a-medias">
    <h2 id="t-a-medias" class="sin-margen">Este blíster se quedó a medias</h2>
    {#if fase === 'comprobar'}
      <div data-prueba="llenado-recuperado"><Nota gravedad="atencion">
        Se ha recuperado el llenado a medias: <strong>{l.hechos} de {l.total} puestos</strong>, por {l.guardadoPor} {cuandoSeGuardo(l.guardadoEn)}. <strong>Compruébalo contra el blíster antes de seguir.</strong><br />
        Lo que consta puesto lleva la marca ✓ en el mapa. Si algún alvéolo no coincide, sigue y tócalo en el mapa («Alvéolo a alvéolo») para marcarlo o desmarcarlo. Si no lo tienes claro, vacía el blíster y empieza de cero.
        {#if aMitad.size}<br /><strong>{aMitad.size === 1 ? 'En 1 alvéolo' : `En ${aMitad.size} alvéolos`} consta puesta sólo la parte de una de sus dos cajas</strong> (con el borde de aviso).{/if}
      </Nota></div>
      {#if r.evaluacion}
        {@const ev = r.evaluacion}
        <Leyenda leyenda={ev.leyenda} {progreso} />
        {#each ev.mapas as m (m.indice)}
          {#if ev.mapas.length > 1}<h3 class="sin-margen">Blíster {m.indice + 1}</h3>{/if}
          <Mapa mapa={m} alveolos={ev.alveolos} leyenda={ev.leyenda} {hechos} revisar={new Set([...aMitad].map(k => k.slice(0, k.lastIndexOf(':'))))} />
        {/each}
      {/if}
      {#if error}<Nota gravedad="bloqueo">{error}</Nota>{/if}
      <div class="barra-acciones">
        <button class="btn" type="button" onclick={onRevisar}>← Volver a revisar</button>
        <span class="espacio"></span>
        <button class="btn" type="button" onclick={pedirDescartar} data-prueba="empezar-de-cero">Empezar de cero…</button>
        <button class="btn principal grande" type="button" onclick={seguir} disabled={trabajando} data-prueba="retomar-llenado">{trabajando ? 'Un momento…' : 'Comprobado: seguir llenando'}</button>
      </div>
    {:else}
      <div data-prueba="llenado-no-recuperable"><Nota gravedad="bloqueo">
        Constan <strong>{l.hechos} de {l.total} puestos</strong>, por {l.guardadoPor} {cuandoSeGuardo(l.guardadoEn)}, pero <strong>no se puede seguir donde se dejó</strong>:
        <ul class="sin-margen">{#each r.motivos as m, i (i)}<li>{m}</li>{/each}</ul>
        Lo que ya hay dentro del blíster puede no ser lo que toca ahora: vacíalo y empieza de cero.
      </Nota></div>
      <div class="barra-acciones">
        <button class="btn" type="button" onclick={onRevisar}>← Volver a revisar</button>
        <span class="espacio"></span>
        <button class="btn principal" type="button" onclick={pedirDescartar} data-prueba="empezar-de-cero">Empezar de cero…</button>
      </div>
    {/if}
  </section>

  <Modal titulo="Empezar de cero" bind:abierto={descartando}>
    <div class="apilado" data-prueba="dialogo-descartar">
      <p class="sin-margen">Se descarta lo que consta puesto ({l.hechos} de {l.total}) en el blíster de <strong>{l.pacienteNombre}</strong>. Queda en su historial, con el motivo y tu nombre.</p>
      <label class="fila" style="gap:.8rem;cursor:pointer">
        <input type="checkbox" bind:checked={vaciado} style="width:1.6rem;min-height:1.6rem" data-prueba="blister-vaciado" />
        <span class="negrita">He vaciado el blíster físico: no queda nada dentro.</span>
      </label>
      <div class="campo"><label for="motivo-descartar">Motivo</label><textarea id="motivo-descartar" bind:value={motivo} data-prueba="motivo-descartar"></textarea></div>
      {#if errorDescartar}<Nota gravedad="bloqueo">{errorDescartar}</Nota>{/if}
    </div>
    {#snippet pie()}
      <button class="btn" type="button" onclick={() => (descartando = false)}>Volver</button>
      <button class="btn peligro" type="button" onclick={descartar} disabled={trabajando || !vaciado || motivo.trim().length < MIN_MOTIVO} data-prueba="confirmar-descartar">Empezar de cero</button>
    {/snippet}
  </Modal>
{/if}
