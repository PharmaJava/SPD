<script lang="ts">
  /**
   * Etiquetas de la tarjeta semanal: cabecera, tabla de contenido (del tamaño de la zona de la etiqueta) y tabla de
   * contenido en un folio A4. La etiqueta de la zona se imprime de dos formas:
   *  - «sobre la tarjeta»: en un A4 con la etiqueta colocada en la zona de la tarjeta más la calibración de la impresora;
   *  - «etiqueta adhesiva»: una página del tamaño de la zona.
   * Lo que se ve es EXACTAMENTE lo que se imprime (lo compone el programa) y siempre con «Escala 100 %».
   */
  import { spd } from '../../api.ts';
  import type { Ajustes, VistaImprimible, VistaTarjeta, HtmlComponer, Calibracion } from '../../../servicios/api.ts';
  import { constantes, pedidor, vigente, type Pedido } from '../../lib/dominio.ts';
  import VistaPrevia from './VistaPrevia.svelte';
  import Nota from './Nota.svelte';

  let { preparacionId, plantilla, nombreArchivo, ajustes, motivoNoImprimir = '', selector }: {
    preparacionId: number; plantilla: string; nombreArchivo: string; ajustes: Ajustes | null; motivoNoImprimir?: string;
    selector: import('svelte').Snippet;
  } = $props();

  const deTarjeta = $derived(constantes().plantillasEtiqueta.find((p) => p.id === plantilla)?.deTarjeta ?? false);
  let indice = $state(0);
  let sobreTarjeta = $state(true);

  let porClave = $state<Record<string, VistaTarjeta>>({});
  let error = $state(''); let pidiendo = $state(false); let fallida = $state('');
  const clave = $derived(`${plantilla}#${indice}`);
  $effect(() => {
    const k = clave; const p = plantilla; const i = indice;
    if (porClave[k] || pidiendo || fallida === k) return;
    pidiendo = true; error = '';
    spd.vistaEtiquetaTarjeta(preparacionId, p, i).then((r) => {
      pidiendo = false;
      if (r.ok) porClave = { ...porClave, [k]: r.datos }; else { error = r.error; fallida = k; }
    });
  });
  const base = $derived(porClave[clave]);
  const tarjetas = $derived(base?.tarjetas ?? 0);

  const impresora = $derived(ajustes?.impresoraEtiquetas ?? '');
  const cal = $derived<Calibracion>(ajustes?.calibracionTarjeta?.[impresora] ?? { dxMm: 0, dyMm: 0 });
  const calibrada = $derived(!!ajustes?.calibracionTarjeta && impresora in (ajustes?.calibracionTarjeta ?? {}));

  // «Sobre la tarjeta»: lo coloca el programa en el A4.
  let pedido = $state<Pedido<HtmlComponer> | null>(null);
  const pedir = pedidor((html: string, t: unknown, c: Calibracion) => spd.componerEnTarjeta(html, t as NonNullable<Ajustes['tipoBlister']>, c), (p) => (pedido = p));
  const entradas = $derived(base && deTarjeta && sobreTarjeta && ajustes?.tipoBlister ? [base.html, $state.snapshot(ajustes.tipoBlister), $state.snapshot(cal)] as [string, unknown, Calibracion] : null);
  $effect(() => { if (entradas) pedir(entradas); });
  const compR = $derived(vigente(pedido, entradas));
  const comp = $derived(compR?.ok ? compR.datos : null);

  const vista = $derived.by<{ v: VistaImprimible; ancho: number; alto: number; avisos: string[] } | null>(() => {
    if (!base) return null;
    if (deTarjeta && sobreTarjeta) {
      if (!comp) return null;
      return {
        v: { html: comp.html, imprimible: base.imprimible && comp.problemas.length === 0, problemas: [...base.problemas, ...comp.problemas], faltan: base.faltan },
        ancho: comp.anchoMm, alto: comp.altoMm, avisos: [...base.avisos, ...comp.avisos, ...(calibrada ? [] : [`La impresora ${impresora || 'predeterminada'} no está calibrada para la tarjeta: imprime antes la hoja de calibración (Ajustes → Impresoras).`])],
      };
    }
    return { v: base, ancho: base.anchoMm, alto: base.altoMm, avisos: base.avisos };
  });
</script>

{#snippet controles()}
  <div class="apilado" data-prueba="impresion-tarjeta">
    {@render selector()}
    {#if tarjetas > 1}
      <div class="fila" role="group" aria-label="Tarjeta">
        {#each Array.from({ length: tarjetas }, (_, i) => i) as i (i)}
          <button class="btn" class:principal={i === indice} type="button" onclick={() => (indice = i)} aria-pressed={i === indice}>Tarjeta {i + 1} de {tarjetas}</button>
        {/each}
      </div>
    {/if}
    {#if deTarjeta}
      <div class="fila" role="radiogroup" aria-label="Cómo se imprime">
        <label class="marca"><input type="radio" name="donde-tarjeta" checked={sobreTarjeta} onchange={() => (sobreTarjeta = true)} data-prueba="sobre-tarjeta" />Directamente sobre la tarjeta (A4)</label>
        <label class="marca"><input type="radio" name="donde-tarjeta" checked={!sobreTarjeta} onchange={() => (sobreTarjeta = false)} data-prueba="adhesiva" />Etiqueta adhesiva del tamaño de la zona</label>
      </div>
    {/if}
    {#if base}<p class="suave sin-margen" data-prueba="resumen-tarjeta">Etiqueta de {base.anchoMm.toString().replace('.', ',')}×{base.altoMm.toString().replace('.', ',')} mm{vista ? ` · papel ${vista.ancho.toString().replace('.', ',')}×${vista.alto.toString().replace('.', ',')} mm` : ''}. Imprime con «Escala 100 %».</p>{/if}
  </div>
{/snippet}

{#if error}<Nota gravedad="bloqueo">{error}</Nota>{/if}
{#if compR && !compR.ok}<Nota gravedad="bloqueo">No se ha podido colocar la etiqueta en la tarjeta: {compR.error}</Nota>{/if}
{#if vista}
  {#key `${preparacionId}-${clave}-${sobreTarjeta}`}
    <VistaPrevia titulo="Etiqueta de la tarjeta" vista={vista.v} {nombreArchivo} impresora={ajustes?.impresoraEtiquetas}
      anchoMm={vista.ancho} altoMm={vista.alto} motivoNoImprimir={motivoNoImprimir || 'Esta etiqueta no se puede imprimir tal como está.'}
      {controles} avisos={vista.avisos} />
  {/key}
{:else}
  <div class="tarjeta apilado">{@render controles()}{#if !error}<div class="cargando-linea">Preparando la vista previa…</div>{/if}</div>
{/if}
