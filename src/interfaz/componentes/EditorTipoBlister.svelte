<script lang="ts">
  /**
   * Editor del tipo de tarjeta de blíster (Ajustes → Disposición del blíster): nombre, filas y columnas, rótulos de las
   * tomas, días impresos, medidas de la tarjeta y de la zona de la etiqueta y lote del material en uso.
   * Lo valida el programa (`validarTipoBlister`) mientras se escribe; la regla de los días impresos frente a la
   * disposición se comprueba al guardar (y lo explica el error).
   */
  import { spd } from '../api.ts';
  import type { TipoBlister } from '../../servicios/api.ts';
  import { constantes, pedidor, vigente, type Pedido } from '../lib/dominio.ts';
  import Campo from './Campo.svelte';

  let { tipo = $bindable(), motivos = $bindable([]) }: { tipo: TipoBlister; motivos?: string[] } = $props();

  let pedido = $state<Pedido<string[]> | null>(null);
  const pedir = pedidor((t: unknown) => spd.validarTipoBlister(t), (p) => (pedido = p));
  const entradas = $derived([$state.snapshot(tipo)] as [unknown]);
  $effect(() => { pedir(entradas); });
  const r = $derived(vigente(pedido, entradas));
  $effect(() => { motivos = r ? (r.ok ? r.datos : [`No se ha podido comprobar el tipo de blíster: ${r.error}`]) : ['Comprobando…']; });

  /** Cambiar el número de columnas ajusta la lista de rótulos (las nuevas, vacías: las escribe la persona). */
  function columnas(n: number) {
    if (!Number.isInteger(n) || n < 1 || n > 8) { tipo.columnas = n; return; }
    const r = [...tipo.rotulosTomas];
    while (r.length < n) r.push('');
    tipo.rotulosTomas = r.slice(0, n);
    tipo.columnas = n;
  }
  const partida = constantes().tipoBlisterDePartida;
</script>

<div class="apilado" data-prueba="editor-tipo-blister">
  <div class="cols-2">
    <Campo etiqueta="Nombre del tipo de tarjeta" bind:valor={tipo.nombre} maxlength={60} ayuda="Sale en la etiqueta como «Tipo Blíster»." />
    <Campo etiqueta="Lote del material de la tarjeta en uso" bind:valor={tipo.loteMaterial} maxlength={40} ayuda="Se anota en cada preparación al crearla. Cámbialo al abrir una caja de tarjetas nueva." id="lote-material" />
    <Campo etiqueta="Filas (días)" tipo="numero" bind:valor={tipo.filas} min={7} max={7} step="1" ayuda="Tarjeta semanal: 7 filas." />
    <div class="campo">
      <label for="columnas-tarjeta">Columnas (tomas)</label>
      <input id="columnas-tarjeta" type="number" min="1" max="8" step="1" inputmode="numeric" value={tipo.columnas} oninput={(e) => columnas(Number((e.currentTarget as HTMLInputElement).value))} />
      <div class="ayuda">Tantas como momentos de toma activos.</div>
    </div>
  </div>
  <fieldset class="apilado"><legend>Rótulos de las columnas, de izquierda a derecha vistos de frente</legend>
    <div class="fila" style="flex-wrap:wrap">
      {#each tipo.rotulosTomas as _, i (i)}
        <Campo etiqueta={`Columna ${i + 1}`} bind:valor={tipo.rotulosTomas[i]} maxlength={30} pequeno id={`rotulo-${i}`} />
      {/each}
    </div>
  </fieldset>
  <label class="marca"><input type="checkbox" bind:checked={tipo.diasImpresos} data-prueba="dias-impresos" />La tarjeta trae los días de la semana impresos en las filas (Lun … Dom)</label>
  {#if tipo.diasImpresos}<p class="suave pequeno sin-margen">Con los días impresos, la disposición tiene que ser «Días fijos de la semana» y sin girar la tarjeta: la fila «Lun» lleva siempre el lunes.</p>{/if}
  <h3 class="sin-margen">Medidas (mm)</h3>
  <div class="cols-2">
    <Campo etiqueta="Ancho de la tarjeta" tipo="numero" bind:valor={tipo.anchoTarjetaMm} step="0.5" />
    <Campo etiqueta="Alto de la tarjeta" tipo="numero" bind:valor={tipo.altoTarjetaMm} step="0.5" />
    <Campo etiqueta="Zona de la etiqueta: desde el borde izquierdo" tipo="numero" bind:valor={tipo.zonaEtiqueta.xMm} step="0.5" />
    <Campo etiqueta="Zona de la etiqueta: desde el borde de arriba" tipo="numero" bind:valor={tipo.zonaEtiqueta.yMm} step="0.5" />
    <Campo etiqueta="Zona de la etiqueta: ancho" tipo="numero" bind:valor={tipo.zonaEtiqueta.anchoMm} step="0.5" />
    <Campo etiqueta="Zona de la etiqueta: alto" tipo="numero" bind:valor={tipo.zonaEtiqueta.altoMm} step="0.5" />
  </div>
  <h3 class="sin-margen">Cazoleta (para la mesa de luz)</h3>
  {#if tipo.cazoleta}
    <div class="cols-2">
      <Campo etiqueta="Primer alvéolo: desde el borde izquierdo" tipo="numero" bind:valor={tipo.cazoleta.xMm} step="0.5" />
      <Campo etiqueta="Primer alvéolo: desde el borde de arriba" tipo="numero" bind:valor={tipo.cazoleta.yMm} step="0.5" />
      <Campo etiqueta="Ancho de un alvéolo" tipo="numero" bind:valor={tipo.cazoleta.anchoAlveoloMm} step="0.5" />
      <Campo etiqueta="Alto de un alvéolo" tipo="numero" bind:valor={tipo.cazoleta.altoAlveoloMm} step="0.5" />
      <Campo etiqueta="Separación entre columnas" tipo="numero" bind:valor={tipo.cazoleta.separacionXMm} step="0.5" />
      <Campo etiqueta="Separación entre filas" tipo="numero" bind:valor={tipo.cazoleta.separacionYMm} step="0.5" />
    </div>
    <div class="fila"><button class="btn" type="button" onclick={() => (tipo.cazoleta = undefined)}>Quitar las medidas de la cazoleta</button></div>
  {:else if partida.cazoleta}
    <div class="fila"><button class="btn" type="button" onclick={() => (tipo.cazoleta = structuredClone(partida.cazoleta))}>Añadir las medidas de la cazoleta</button></div>
  {/if}
  <p class="suave pequeno sin-margen">Mide la tarjeta con una regla. La zona de la etiqueta es el recuadro blanco donde se pega (o se imprime) la cabecera. Valores de partida: {partida.anchoTarjetaMm}×{partida.altoTarjetaMm} mm, zona {partida.zonaEtiqueta.anchoMm}×{partida.zonaEtiqueta.altoMm} mm.</p>
  {#if motivos.length && motivos[0] !== 'Comprobando…'}
    <div class="error-texto" role="alert" data-prueba="motivos-tipo">{motivos.join(' ')}</div>
  {/if}
</div>

<style>
  fieldset { border: 1px solid var(--borde); border-radius: 6px; padding: .5rem .8rem; }
</style>
