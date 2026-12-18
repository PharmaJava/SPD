<script lang="ts">
  /**
   * Impresión de la etiqueta con tres modos (rollo, folio con hoja de etiquetas, ajustable).
   * Lo que se ve en la vista previa es EXACTAMENTE la página que se imprime y la que se guarda en PDF:
   * el HTML lo compone el dominio (etiquetas-hoja.ts) y el tamaño de página viaja con él.
   */
  import { spd } from '../../api.ts';
  import type { Ajustes, VistaImprimible, ConfigImpresion, HtmlComponer } from '../../../servicios/api.ts';
  import { constantes, pedidor, vigente, type Pedido } from '../../lib/dominio.ts';
  import ConfigImpresionEditor from '../../componentes/ConfigImpresion.svelte';
  import Campo from '../../componentes/Campo.svelte';
  import VistaPrevia from './VistaPrevia.svelte';
  import Nota from './Nota.svelte';
  import ImpresionTarjeta from './ImpresionTarjeta.svelte';

  let { preparacionId, nombreArchivo, ajustes, motivoNoImprimir = '' }: {
    preparacionId: number; nombreArchivo: string; ajustes: Ajustes | null; motivoNoImprimir?: string;
  } = $props();

  const { copiasMax, tamEtiquetaPorDefecto, plantillasEtiqueta } = constantes();

  // Plantilla: la de siempre o las de la tarjeta semanal (cabecera, contenido, contenido en A4). La de partida es la
  // elegida en Ajustes; las de la tarjeta necesitan el tipo de tarjeta configurado.
  let plantilla = $state('estandar'); let plantillaLeida = false;
  $effect(() => { if (!plantillaLeida && ajustes) { plantilla = ajustes.plantillaEtiqueta || 'estandar'; plantillaLeida = true; } });
  const elegida = $derived(plantillasEtiqueta.find((p) => p.id === plantilla));

  // La configuración guardada la lee el programa (lo que falta o no vale vuelve al valor por defecto). Sin ella no se
  // compone nada: se dice y no se puede imprimir.
  let config = $state<ConfigImpresion | null>(null); let errorConfig = $state('');
  let copias = $state(1);
  let cargada = false;
  const pedirGuardada = pedidor((raw: unknown) => spd.normalizarConfigImpresion(raw), (p) => {
    if (p.r.ok) { config = p.r.datos; errorConfig = ''; } else errorConfig = `No se ha podido leer cómo se imprime la etiqueta: ${p.r.error}`;
  });
  $effect(() => { if (cargada) return; const a = ajustes; if (a) cargada = true; pedirGuardada([a?.impresionEtiquetas ?? null]); });

  // Tamaño de la etiqueta según el modo (rollo o celda de la hoja): lo calcula el programa para ESTA configuración.
  let pedidoTam = $state<Pedido<{ anchoMm: number; altoMm: number }> | null>(null);
  const pedirTam = pedidor((c: ConfigImpresion) => spd.tamanoDeEtiqueta(c), (p) => (pedidoTam = p));
  $effect(() => { if (config) pedirTam([config]); });
  const tamR = $derived(config ? vigente(pedidoTam, [config]) : null);
  const tam = $derived(tamR?.ok ? tamR.datos : null);

  // La etiqueta se pide al servicio con el tamaño que necesita el modo (rollo o celda de la hoja); se guarda por tamaño.
  let porTamano = $state<Record<string, VistaImprimible>>({});
  let pidiendo = $state(false); let errorVista = $state(''); let fallida = $state('');
  const estandar = $derived(!!tam && Math.abs(tam.anchoMm - tamEtiquetaPorDefecto.anchoMm) < 0.01 && Math.abs(tam.altoMm - tamEtiquetaPorDefecto.altoMm) < 0.01);
  const clave = $derived(tam ? `${tam.anchoMm}x${tam.altoMm}` : '');
  const tamValido = $derived(!!tam && Number.isFinite(tam.anchoMm) && Number.isFinite(tam.altoMm) && tam.anchoMm >= 20 && tam.anchoMm <= 300 && tam.altoMm >= 20 && tam.altoMm <= 300);
  $effect(() => {
    const k = clave; const t = tam; const e = estandar;
    if (!t || !tamValido || porTamano[k] || pidiendo || fallida === k) return;
    pidiendo = true; errorVista = '';
    spd.vistaEtiqueta(preparacionId, e ? undefined : t).then((r) => {
      pidiendo = false;
      if (r.ok) porTamano = { ...porTamano, [k]: r.datos }; else { errorVista = r.error; fallida = k; }
    });
  });

  const base = $derived(tamValido ? porTamano[clave] : undefined);
  const copiasOk = $derived(Number.isInteger(copias) && copias >= 1 && copias <= copiasMax);
  // La página que se imprime la compone el programa con ESTA etiqueta, ESTA configuración y ESTAS copias. Mientras no
  // llega la de lo que hay en pantalla no hay vista ni botón de imprimir (una composición anterior no vale).
  let pedidoComp = $state<Pedido<HtmlComponer> | null>(null);
  const pedirComp = pedidor((html: string, c: ConfigImpresion, n: number) => spd.componerImpresion(html, c, c.modo, n), (p) => (pedidoComp = p));
  const entradasComp = $derived(base && config ? [base.html, config, copiasOk ? copias : 1] as [string, ConfigImpresion, number] : null);
  $effect(() => { if (entradasComp) pedirComp(entradasComp); });
  const compR = $derived(vigente(pedidoComp, entradasComp));
  const compuestaActual = $derived(compR?.ok ? compR.datos : null);
  const errorComp = $derived(compR && !compR.ok ? `No se ha podido componer la página de la etiqueta: ${compR.error}` : '');
  const errorTam = $derived(tamR && !tamR.ok ? `No se ha podido calcular el tamaño de la etiqueta: ${tamR.error}` : '');
  const vistaActual = $derived<VistaImprimible | null>(base && compuestaActual ? {
    html: compuestaActual.html,
    imprimible: base.imprimible && compuestaActual.problemas.length === 0 && copiasOk,
    problemas: [...base.problemas, ...compuestaActual.problemas, ...(copiasOk ? [] : [`El número de copias debe ser un entero entre 1 y ${copiasMax}.`])],
    faltan: base.faltan,
  } : null);
  // Mientras llega la composición de lo que hay en pantalla se sigue enseñando la anterior (así no se pierde el campo
  // que se está tecleando), pero NUNCA imprimible: imprimir y guardar PDF quedan bloqueados hasta que llega la nueva.
  let ultima = $state<{ vista: VistaImprimible; comp: HtmlComponer } | null>(null);
  $effect(() => { if (vistaActual && compuestaActual) ultima = { vista: vistaActual, comp: compuestaActual }; });
  const motivoEspera = $derived(errorConfig || errorTam || errorVista || errorComp || 'Actualizando la vista previa con los cambios…');
  const vista = $derived<VistaImprimible | null>(vistaActual ?? (ultima ? { ...ultima.vista, imprimible: false, problemas: [motivoEspera], faltan: [] } : null));
  const compuesta = $derived(compuestaActual ?? ultima?.comp ?? null);

  let prueba = $state(false);
  let pedidoPrueba = $state<Pedido<HtmlComponer> | null>(null);
  const pedirPrueba = pedidor((c: ConfigImpresion) => spd.hojaDePrueba(c), (p) => (pedidoPrueba = p));
  $effect(() => { if (prueba && config) pedirPrueba([config]); });
  const pruebaR = $derived(prueba && config ? vigente(pedidoPrueba, [config]) : null);
  const hojaPrueba = $derived(pruebaR?.ok ? pruebaR.datos : null);
  let nota = $state('');

  async function guardarPredeterminado() {
    if (!config) return;
    const r = await spd.guardarAjustes({ impresionEtiquetas: $state.snapshot(config) });
    nota = r.ok ? 'Guardado como predeterminado de la farmacia para la impresora de etiquetas.' : `No se pudo guardar: ${r.error}`;
  }
  /** Tras imprimir en hoja: la siguiente etiqueta libre pasa a ser la que toca (se recuerda si el rol puede guardar ajustes). */
  async function alImprimir() {
    if (!config || config.modo !== 'hoja' || !compuestaActual?.siguiente) return;
    config.hoja.primeraLibre = { ...compuestaActual.siguiente };
    const aviso = `La siguiente etiqueta libre es la de la fila ${config.hoja.primeraLibre.fila}, columna ${config.hoja.primeraLibre.columna}.`;
    const g = await spd.normalizarConfigImpresion(ajustes?.impresionEtiquetas ?? null);
    if (!g.ok || !config) { nota = aviso + ' (No se pudo recordar: anótalo para la próxima vez.)'; return; }
    const r = await spd.guardarAjustes({ impresionEtiquetas: { ...g.datos, hoja: $state.snapshot(config.hoja) } });
    nota = aviso + (r.ok ? ' Queda recordado.' : ' (No se pudo recordar: anótalo para la próxima vez.)');
  }
</script>

{#snippet selectorPlantilla()}
  <div class="campo pequeno-campo">
    <label for="plantilla-etiqueta">Plantilla</label>
    <select id="plantilla-etiqueta" bind:value={plantilla} data-prueba="plantilla-etiqueta">
      {#each plantillasEtiqueta as p (p.id)}<option value={p.id}>{p.nombre}</option>{/each}
    </select>
    {#if elegida}<div class="ayuda">{elegida.descripcion}</div>{/if}
  </div>
{/snippet}

{#snippet controles()}
  <div class="apilado" data-prueba="impresion-etiqueta">
    {@render selectorPlantilla()}
    {#if config}<ConfigImpresionEditor bind:config rapido />{/if}
    {#if config && config.modo !== 'ajustable'}
      <Campo etiqueta="Copias" tipo="numero" bind:valor={copias} min={1} max={copiasMax} step="1" pequeno id="copias-etiqueta" ayuda={config.modo === 'hoja' ? 'Cada copia ocupa una etiqueta libre; si no caben, se sigue en una hoja nueva.' : 'Una página por copia.'} />
    {/if}
    <div class="fila">
      <button class="btn" type="button" onclick={() => (prueba = !prueba)} data-prueba="hoja-prueba">{prueba ? 'Ocultar la hoja de prueba' : 'Hoja de prueba'}</button>
      <button class="btn" type="button" onclick={guardarPredeterminado} data-prueba="guardar-modo">Guardar como predeterminado</button>
    </div>
    {#if compuestaActual && compuestaActual.paginas > 0}
      <p class="suave sin-margen" data-prueba="resumen-impresion">{compuestaActual.etiquetas} etiqueta{compuestaActual.etiquetas === 1 ? '' : 's'} · {compuestaActual.paginas} página{compuestaActual.paginas === 1 ? '' : 's'} · papel {compuestaActual.anchoMm.toString().replace('.', ',')}×{compuestaActual.altoMm.toString().replace('.', ',')} mm{config?.modo === 'hoja' && compuestaActual.siguiente ? ` · después, primera libre: fila ${compuestaActual.siguiente.fila}, columna ${compuestaActual.siguiente.columna}` : ''}</p>
    {/if}
    {#if nota}<Nota gravedad="info">{nota}</Nota>{/if}
  </div>
{/snippet}

{#if plantilla !== 'estandar'}
  {#key plantilla}
    <ImpresionTarjeta {preparacionId} {plantilla} {nombreArchivo} {ajustes} {motivoNoImprimir} selector={selectorPlantilla} />
  {/key}
{:else}
{#if errorConfig}<Nota gravedad="bloqueo">{errorConfig}</Nota>{/if}
{#if errorTam}<Nota gravedad="bloqueo">{errorTam}</Nota>{/if}
{#if errorVista}<Nota gravedad="bloqueo">{errorVista}</Nota>{/if}
{#if errorComp}<Nota gravedad="bloqueo">{errorComp}</Nota>{/if}
{#if !vista && !errorVista && !errorConfig && !errorTam && !errorComp}<div class="cargando-linea">Preparando la vista previa…</div>{/if}
{#if vista && compuesta}
  {#key preparacionId}
    <VistaPrevia titulo="Etiqueta del blíster" {vista} {nombreArchivo} impresora={ajustes?.impresoraEtiquetas}
      anchoMm={compuesta.anchoMm || undefined} altoMm={compuesta.altoMm || undefined} motivoNoImprimir={motivoNoImprimir || 'Esta etiqueta no se puede imprimir tal como está.'}
      {controles} onImpreso={alImprimir} avisos={compuesta.avisos} />
  {/key}
{:else if !vista}
  <div class="tarjeta apilado">{@render controles()}</div>
{/if}
{#if pruebaR && !pruebaR.ok}<Nota gravedad="bloqueo">No se ha podido preparar la hoja de prueba: {pruebaR.error}</Nota>{/if}
{#if hojaPrueba}
  <div class="apilado" style="margin-top:1rem" data-prueba="vista-hoja-prueba">
    {#if hojaPrueba.problemas.length}<Nota gravedad="atencion">{hojaPrueba.problemas.join(' ')}</Nota>
    {:else}
      <Nota gravedad="info">Hoja de prueba: sin datos de nadie. Imprímela (o guárdala en PDF) con «Escala 100 %» y compárala con la hoja de etiquetas a contraluz antes de gastar etiquetas. Las marcas de la regla del borde están cada 10 mm.</Nota>
      <VistaPrevia titulo="Hoja de prueba" vista={{ html: hojaPrueba.html, imprimible: true, problemas: [], faltan: [] }} nombreArchivo="hoja-de-prueba-etiquetas.pdf"
        impresora={ajustes?.impresoraEtiquetas} anchoMm={hojaPrueba.anchoMm} altoMm={hojaPrueba.altoMm} />
    {/if}
  </div>
{/if}
{/if}
