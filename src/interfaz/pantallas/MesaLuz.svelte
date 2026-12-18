<script lang="ts">
  /**
   * Mesa de luz (ventana aparte, sin acceso al programa). Dibuja SÓLO la cuadrícula del blíster a tamaño real y
   * enciende los alvéolos que le llegan por el canal, con su cantidad en grande. El resto, negro (no deslumbra).
   * Ningún dato del paciente: sólo cuadrícula y cantidades.
   *
   * Calibración (una vez por pantalla, se guarda en este equipo): píxeles por mm con una regla sobre la barra de
   * 100 mm, desplazamiento, giro y espejo. Tecla «C» o el botón de la esquina para abrirla.
   */
  import { onMount } from 'svelte';
  import type { DibujoMesa } from '../../servicios/api.ts';
  import {
    CANAL_MESA_LUZ, PX_POR_MM_MAX, PX_POR_MM_MIN, calibracionPorDefecto, guardarCalibracion, leerCalibracion, transformacion,
    type CalibracionPantalla, type MensajeMesa, type Rotacion,
  } from '../lib/mesa-luz.ts';

  let { canal: nombreCanal = CANAL_MESA_LUZ }: { canal?: string } = $props();

  const guardada = leerCalibracion();
  let cal = $state<CalibracionPantalla>(guardada ?? calibracionPorDefecto());
  let calibrando = $state(!guardada);
  let patron = $state(!guardada);
  let dibujo = $state<DibujoMesa | null>(null);
  let rotulo = $state('');
  let error = $state('');
  let nota = $state('');

  onMount(() => {
    const c = new BroadcastChannel(nombreCanal);
    c.onmessage = (e: MessageEvent<MensajeMesa>) => {
      const m = e.data;
      if (m?.tipo === 'dibujo') { dibujo = m.dibujo; rotulo = m.rotulo; error = ''; }
      else if (m?.tipo === 'error') { error = m.texto; if (dibujo) dibujo = { ...dibujo, encendidos: 0, alveolos: dibujo.alveolos.map((a) => ({ ...a, encendido: false, cantidad: undefined })) }; }
      else if (m?.tipo === 'apagar' && dibujo) dibujo = { ...dibujo, encendidos: 0, alveolos: dibujo.alveolos.map((a) => ({ ...a, encendido: false, cantidad: undefined })) };
    };
    c.postMessage({ tipo: 'hola' } satisfies MensajeMesa);
    const tecla = (e: KeyboardEvent) => { if (e.key === 'c' || e.key === 'C') calibrando = !calibrando; };
    window.addEventListener('keydown', tecla);
    document.title = 'Mesa de luz';
    return () => { c.close(); window.removeEventListener('keydown', tecla); };
  });

  const t = $derived(dibujo ? transformacion(cal, dibujo.anchoMm, dibujo.altoMm) : null);
  const k = $derived(cal.pxPorMm);
  const tamCifra = $derived(dibujo ? Math.max(8, Math.min(dibujo.alveolos[0]?.altoMm ?? 10, dibujo.alveolos[0]?.anchoMm ?? 10) * k * 0.6) : 16);

  function guardar() { nota = guardarCalibracion($state.snapshot(cal)) ? 'Calibración guardada para esta pantalla.' : 'No se ha podido guardar la calibración.'; }
  function pantallaCompleta() { void document.documentElement.requestFullscreen?.().catch(() => { nota = 'Esta pantalla no deja ponerse a pantalla completa.'; }); }
  const paso = (d: number) => { cal.pxPorMm = Math.min(PX_POR_MM_MAX, Math.max(PX_POR_MM_MIN, Math.round((cal.pxPorMm + d) * 1000) / 1000)); };
</script>

<div class="mesa" data-prueba="mesa-luz">
  {#if dibujo && t}
    <div class="cuadricula" data-prueba="cuadricula" style:width="{t.anchoPx}px" style:height="{t.altoPx}px" style:transform={t.css}>
      {#each dibujo.alveolos as a (a.fila * 100 + a.columna)}
        <div class="alveolo" class:encendido={a.encendido} class:patron={patron && !a.encendido}
          data-fila={a.fila} data-columna={a.columna}
          style:left="{(cal.espejo ? a.xEspejoMm : a.xMm) * k}px" style:top="{a.yMm * k}px" style:width="{a.anchoMm * k}px" style:height="{a.altoMm * k}px">
          {#if a.encendido}<span class="cifra" style:font-size="{tamCifra}px" style:transform="rotate({-cal.rotacion}deg)">{a.cantidad}</span>{/if}
        </div>
      {/each}
    </div>
  {:else}
    <p class="espera">Esperando la cuadrícula: abre la mesa de luz desde el programa (Ajustes → Disposición del blíster).</p>
  {/if}

  {#if error}<p class="error" role="alert">No se ilumina nada: {error} Sigue con la pantalla de llenado.</p>{/if}
  {#if rotulo && !calibrando}<p class="rotulo">{rotulo}{dibujo ? ` · ${dibujo.encendidos} alvéolo${dibujo.encendidos === 1 ? '' : 's'}` : ''}</p>{/if}

  {#if calibrando}
    <div class="regla" data-prueba="regla-100" style:width="{100 * k}px" style:top="{Math.max(10, (dibujo && t ? 0 : 60))}px">
      {#each Array.from({ length: 11 }, (_, i) => i) as i (i)}<span class="marca" style:left="{i * 10 * k}px"></span>{/each}
    </div>
    <div class="panel" data-prueba="panel-calibracion">
      <h2>Calibrar esta pantalla</h2>
      <p>1. Pon una regla sobre la barra blanca de arriba y ajusta hasta que mida <strong>100 mm</strong>.</p>
      <div class="fila">
        <button type="button" onclick={() => paso(-0.05)}>−−</button><button type="button" onclick={() => paso(-0.005)}>−</button>
        <label>px por mm <input type="number" step="0.001" min={PX_POR_MM_MIN} max={PX_POR_MM_MAX} bind:value={cal.pxPorMm} data-prueba="px-por-mm" /></label>
        <button type="button" onclick={() => paso(0.005)}>+</button><button type="button" onclick={() => paso(0.05)}>++</button>
      </div>
      <p>2. Coloca la cazoleta encima y mueve la cuadrícula hasta que los alvéolos coincidan.</p>
      <div class="fila">
        <label>Derecha (px) <input type="number" step="1" bind:value={cal.dxPx} /></label>
        <label>Abajo (px) <input type="number" step="1" bind:value={cal.dyPx} /></label>
      </div>
      <div class="fila">
        <label>Giro <select bind:value={cal.rotacion}>{#each [0, 90, 180, 270] as r (r)}<option value={r as Rotacion}>{r}°</option>{/each}</select></label>
        <label><input type="checkbox" bind:checked={cal.espejo} /> En espejo (se llena por detrás)</label>
        <label><input type="checkbox" bind:checked={patron} /> Ver todos los alvéolos</label>
      </div>
      <div class="fila">
        <button type="button" onclick={guardar} data-prueba="guardar-calibracion-pantalla">Guardar</button>
        <button type="button" onclick={pantallaCompleta}>Pantalla completa</button>
        <button type="button" onclick={() => (calibrando = false)}>Cerrar</button>
      </div>
      {#if nota}<p>{nota}</p>{/if}
      <p class="suave">Sólo se ven la cuadrícula y las cantidades. Tecla «C» para volver aquí.</p>
    </div>
  {:else}
    <button class="abrir" type="button" onclick={() => (calibrando = true)} aria-label="Calibrar">⚙</button>
  {/if}
</div>

<style>
  :global(html), :global(body) { margin: 0; background: #000; overflow: hidden; }
  .mesa { position: fixed; inset: 0; background: #000; color: #eee; font-family: Arial, Helvetica, sans-serif; }
  .cuadricula { position: absolute; left: 0; top: 0; transform-origin: 0 0; }
  .alveolo { position: absolute; box-sizing: border-box; border: 1px solid #222; display: flex; align-items: center; justify-content: center; }
  .alveolo.patron { border: 2px solid #777; }
  .alveolo.encendido { background: #ffe600; border: 2px solid #fff; color: #000; }
  .cifra { font-weight: 900; line-height: 1; }
  .espera, .error, .rotulo { position: absolute; left: 1rem; margin: 0; font-size: 1rem; }
  .espera { top: 1rem; color: #aaa; }
  .error { bottom: 3rem; color: #fff; background: #b00020; padding: .5rem .8rem; border-radius: 4px; }
  .rotulo { bottom: 1rem; color: #666; }
  .regla { position: absolute; left: 10px; height: 14px; background: #fff; }
  .regla .marca { position: absolute; top: 14px; width: 1px; height: 10px; background: #fff; }
  .panel { position: absolute; right: 1rem; bottom: 1rem; width: 24rem; background: #1b1b1b; border: 1px solid #444; padding: .8rem 1rem; border-radius: 6px; font-size: .9rem; }
  .panel h2 { margin: 0 0 .4rem; font-size: 1.1rem; }
  .panel .fila { display: flex; gap: .4rem; flex-wrap: wrap; align-items: center; margin: .3rem 0; }
  .panel input[type='number'] { width: 5.5rem; }
  .panel .suave { color: #888; }
  .abrir { position: absolute; right: .5rem; bottom: .5rem; background: #111; color: #555; border: 1px solid #333; border-radius: 4px; }
</style>
