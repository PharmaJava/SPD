<script lang="ts">
  /**
   * Calibración de la impresión en la tarjeta semanal, por impresora: cuánto hay que mover lo impreso (mm) para que
   * caiga en la zona de la etiqueta. Se imprime la hoja de calibración (reglas, cuadrícula y la silueta de la tarjeta),
   * se pone la tarjeta encima a contraluz y se anota cuánto se ha desviado.
   */
  import { spd } from '../api.ts';
  import type { Ajustes, Calibracion, HtmlComponer } from '../../servicios/api.ts';
  import { constantes, pedidor, vigente, type Pedido } from '../lib/dominio.ts';
  import Campo from './Campo.svelte';
  import Aviso from './Aviso.svelte';
  import VistaPrevia from '../pantallas/preparacion/VistaPrevia.svelte';

  let { ajustes, impresora, guardarAj }: {
    ajustes: Ajustes; impresora: string; guardarAj: (p: Partial<Ajustes>, msg?: string) => Promise<boolean>;
  } = $props();

  const max = constantes().calibracionMaxMm;
  const nombre = $derived(impresora || 'la impresora predeterminada');
  let cal = $state<Calibracion>({ dxMm: 0, dyMm: 0 });
  let de = '';
  $effect(() => {
    if (de === impresora) return;
    de = impresora;
    const g = ajustes.calibracionTarjeta?.[impresora];
    cal = g ? { dxMm: g.dxMm, dyMm: g.dyMm } : { dxMm: 0, dyMm: 0 };
  });
  const valida = $derived([cal.dxMm, cal.dyMm].every((x) => typeof x === 'number' && Number.isFinite(x) && Math.abs(x) <= max));

  let ver = $state(false);
  let pedido = $state<Pedido<HtmlComponer> | null>(null);
  const pedir = pedidor((t: unknown, c: Calibracion) => spd.hojaCalibracion(t as NonNullable<Ajustes['tipoBlister']>, c), (p) => (pedido = p));
  const entradas = $derived(ver && ajustes.tipoBlister && valida ? [$state.snapshot(ajustes.tipoBlister), $state.snapshot(cal)] as [unknown, Calibracion] : null);
  $effect(() => { if (entradas) pedir(entradas); });
  const r = $derived(vigente(pedido, entradas));
  const hoja = $derived(r?.ok ? r.datos : null);

  async function guardar() {
    if (!valida) return;
    const todas = { ...$state.snapshot(ajustes.calibracionTarjeta ?? {}), [impresora]: $state.snapshot(cal) };
    await guardarAj({ calibracionTarjeta: todas }, `Calibración guardada para ${nombre}.`);
  }
</script>

<div class="apilado" data-prueba="calibracion-tarjeta">
  {#if !ajustes.tipoBlister}
    <Aviso tipo="info">Para imprimir en la tarjeta, describe primero el tipo de tarjeta en Ajustes → Disposición del blíster.</Aviso>
  {:else}
    <p class="suave sin-margen">Calibración para <strong>{nombre}</strong> (la impresora de etiquetas elegida arriba). Imprime la hoja de calibración con «Escala 100 %», pon la tarjeta encima a contraluz alineando la esquina con la silueta y anota cuánto hay que mover lo impreso: positivo a la derecha y hacia abajo.</p>
    <div class="cols-2">
      <Campo etiqueta="Mover a la derecha (mm)" tipo="numero" bind:valor={cal.dxMm} step="0.5" min={-max} max={max} id="cal-dx" />
      <Campo etiqueta="Mover hacia abajo (mm)" tipo="numero" bind:valor={cal.dyMm} step="0.5" min={-max} max={max} id="cal-dy" />
    </div>
    {#if !valida}<div class="error-texto" role="alert">La calibración tiene que estar entre −{max} y {max} mm.</div>{/if}
    <div class="fila">
      <button class="btn" type="button" onclick={() => (ver = !ver)} data-prueba="ver-hoja-calibracion">{ver ? 'Ocultar la hoja de calibración' : 'Hoja de calibración'}</button>
      <span class="espacio"></span>
      <button class="btn principal" type="button" onclick={guardar} disabled={!valida} data-prueba="guardar-calibracion">Guardar la calibración</button>
    </div>
    {#if r && !r.ok}<Aviso tipo="bloqueo">No se ha podido preparar la hoja de calibración: {r.error}</Aviso>{/if}
    {#if hoja}
      {#if hoja.problemas.length}<Aviso tipo="atencion">{hoja.problemas.join(' ')}</Aviso>
      {:else}
        <VistaPrevia titulo="Hoja de calibración" vista={{ html: hoja.html, imprimible: true, problemas: [], faltan: [] }} nombreArchivo="hoja-de-calibracion-tarjeta.pdf"
          impresora={impresora || null} anchoMm={hoja.anchoMm} altoMm={hoja.altoMm} avisos={hoja.avisos} />
      {/if}
    {/if}
  {/if}
</div>
