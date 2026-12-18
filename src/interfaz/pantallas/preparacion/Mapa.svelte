<script lang="ts">
  /**
   * Mapa del blíster: filas = días, columnas = momentos de toma, tal como llegan de `mapas`
   * (el dominio ya decidió orden, rotación y huecos). Color + LETRA por medicamento.
   */
  import type { MapaBlister } from '../../../servicios/api.ts';
  import type { EvaluacionPreparacion } from '../../../servicios/api.ts';
  import { unidades } from '../../lib/formato.ts';
  import '../../estilos/u2.css';
  import { colorMed } from './util.ts';

  type Leyenda = EvaluacionPreparacion['leyenda'];
  let { mapa, alveolos, leyenda, hechos, resaltar = null, siguiente = null, iluminadas = null, compacto = false, revisar = null, onCelda }: {
    mapa: MapaBlister; alveolos: EvaluacionPreparacion['alveolos']; leyenda: Leyenda;
    /** Claves «mapa:fila:columna:tratamiento» ya llenadas. */
    hechos?: Set<string>;
    resaltar?: number | null; siguiente?: { fila: number; columna: number } | null;
    /**
     * Llenado por medicamento: celdas («fila:columna») donde va el medicamento en curso, con la cantidad que se pone («2», «½»…).
     * Se encienden con el color de acento y el resto se apaga. El orden de las columnas es el del mapa (si la farmacia llena de
     * derecha a izquierda, el programa ya lo trae en espejo).
     */
    iluminadas?: Map<string, string> | null;
    /** Mapa más estrecho, para ver dos blísteres semanales lado a lado. */
    compacto?: boolean;
    /** Alvéolos («mapa:fila:columna») que hay que volver a comprobar: ahora van con otra caja. */
    revisar?: Set<string> | null;
    onCelda?: (fila: number, columna: number) => void;
  } = $props();

  const DIAS = ['', 'lun', 'mar', 'mié', 'jue', 'vie', 'sáb', 'dom'];
  const MESES = ['ene', 'feb', 'mar', 'abr', 'may', 'jun', 'jul', 'ago', 'sep', 'oct', 'nov', 'dic'];
  const indiceMed = $derived(new Map(leyenda.map((m, i) => [m.tratamientoId, i])));
  const porCelda = $derived.by(() => {
    const m = new Map<string, EvaluacionPreparacion['alveolos'][number]>();
    for (const a of alveolos) if (a.mapa === mapa.indice) m.set(`${a.fila}:${a.columna}`, a);
    return m;
  });
  const usadas = $derived(new Map(mapa.celdas.map(c => [`${c.fila}:${c.columna}`, c.usada])));
  /**
   * Medicamentos que en este blíster salen de MÁS de una caja: cada caja lleva un número (1, 2…) en el orden del reparto,
   * y cada alvéolo enseña con qué caja va. Se numera con todos los alvéolos (todas las tarjetas) para que el número sea el mismo.
   */
  const cajasMed = $derived.by(() => {
    const m = new Map<number, { envaseId: number; lote: string }[]>();
    for (const a of alveolos) for (const x of a.contenido) {
      if (x.envaseId == null) continue;
      const l = m.get(x.tratamientoId) ?? [];
      if (!l.some(c => c.envaseId === x.envaseId)) l.push({ envaseId: x.envaseId, lote: x.lote ?? '' });
      m.set(x.tratamientoId, l);
    }
    for (const [k, l] of m) if (l.length < 2) m.delete(k);
    return m;
  });
  const numCaja = (tid: number, envaseId: number | null | undefined) => {
    const l = cajasMed.get(tid); if (!l || envaseId == null) return 0;
    return l.findIndex(c => c.envaseId === envaseId) + 1;
  };

  function dia(f: { fecha: string | null; diaSemana: number | null }) {
    if (!f.fecha) return { a: f.diaSemana ? DIAS[f.diaSemana] : '—', b: '' };
    const [, m, d] = f.fecha.split('-');
    return { a: f.diaSemana ? DIAS[f.diaSemana] : '', b: `${+d} ${MESES[+m - 1]}` };
  }
  const nombreMed = (id: number) => leyenda.find(l => l.tratamientoId === id)?.nombre ?? 'medicamento';
  function etiquetaCelda(fila: number, col: number, contenido: EvaluacionPreparacion['alveolos'][number]['contenido']) {
    const d = dia(mapa.filas[fila]);
    const toma = mapa.columnas[col]?.nombre ?? '';
    const que = contenido.length ? contenido.map(c => `${unidades(c.unidades)} de ${nombreMed(c.tratamientoId)}${numCaja(c.tratamientoId, c.envaseId) ? ` (caja ${numCaja(c.tratamientoId, c.envaseId)}, lote ${c.lote})` : ''}`).join(', ') : 'vacío';
    return `${d.a} ${d.b}, ${toma}: ${que}`;
  }
</script>

<div class="mapa-envoltorio">
  <div class="mapa" class:compacto style="grid-template-columns: 4.6rem repeat({mapa.columnas.length}, minmax(0, 1fr))" role="grid" aria-label="Mapa del blíster">
    <div></div>
    {#each mapa.columnas as c (c.id)}
      <div class="cab" role="columnheader">{c.nombre}{#if c.hora}<small>{c.hora}</small>{/if}</div>
    {/each}
    {#each mapa.filas as f, fi (fi)}
      {@const d = dia(f)}
      <div class="dia" role="rowheader">{d.a}<small>{d.b}</small></div>
      {#each mapa.columnas as _c, ci (ci)}
        {@const clave = `${fi}:${ci}`}
        {@const usada = usadas.get(clave) !== false}
        {@const al = porCelda.get(clave)}
        {@const contenido = al?.contenido ?? []}
        {@const esSig = siguiente?.fila === fi && siguiente?.columna === ci}
        {@const luz = iluminadas?.get(clave)}
        {@const apagado = iluminadas ? luz === undefined : resaltar !== null && !contenido.some(x => x.tratamientoId === resaltar)}
        {@const completa = contenido.length > 0 && !!hechos && contenido.every(x => hechos.has(`${mapa.indice}:${fi}:${ci}:${x.tratamientoId}`))}
        {@const aRevisar = !!revisar?.has(`${mapa.indice}:${fi}:${ci}`)}
        {#snippet interior()}
          {#if luz !== undefined}<span class="cantidad-grande" data-prueba="cantidad">{luz}</span>
          {:else if !usada}<span class="solo-lectores">sin uso</span>
          {:else if !contenido.length}<span aria-hidden="true">—</span>
          {:else}
            {#each contenido as x, k (`${x.tratamientoId}:${x.envaseId ?? '-'}:${k}`)}
              {@const i = indiceMed.get(x.tratamientoId) ?? 0}
              {@const nc = numCaja(x.tratamientoId, x.envaseId)}
              <span class="chip-med" class:hecho={hechos?.has(`${mapa.indice}:${fi}:${ci}:${x.tratamientoId}`)} style="--c:{colorMed(leyenda[i]?.color, i)}">
                <span class="letra" aria-hidden="true">{leyenda[i]?.letra ?? '?'}</span><span class="ud">{unidades(x.unidades)}</span>
                {#if nc}<span class="caja-n" title="Caja {nc}: lote {x.lote}" data-prueba="caja-n">{nc}</span>{/if}
              </span>
            {/each}
          {/if}
        {/snippet}
        {#if onCelda && usada && contenido.length}
          <button type="button" class="alveolo" class:siguiente={esSig} class:apagado class:completa class:iluminada={luz !== undefined} class:revisar={aRevisar} role="gridcell" aria-label={etiquetaCelda(fi, ci, contenido)}
            data-fila={fi} data-col={ci} onclick={() => onCelda(fi, ci)}>{@render interior()}</button>
        {:else}
          <div class="alveolo" class:sin-uso={!usada} class:sin-toma={usada && !contenido.length} class:apagado class:siguiente={esSig} class:iluminada={luz !== undefined} class:revisar={aRevisar} role="gridcell"
            aria-label={usada ? etiquetaCelda(fi, ci, contenido) : 'sin uso'} data-fila={fi} data-col={ci}>{@render interior()}</div>
        {/if}
      {/each}
    {/each}
  </div>
</div>
{#if cajasMed.size}
  <ul class="cajas-mapa pequeno" data-prueba="cajas-mapa" aria-label="Cajas de los medicamentos que usan más de una">
    {#each [...cajasMed] as [tid, cs] (tid)}
      {@const i = indiceMed.get(tid) ?? 0}
      <li><span class="negrita">{leyenda[i]?.letra ?? '?'} · {nombreMed(tid)}:</span>
        {#each cs as c, n (c.envaseId)}{n ? ' · ' : ' '}<span class="caja-n">{n + 1}</span> lote <strong>{c.lote}</strong>{/each}</li>
    {/each}
  </ul>
{/if}

<style>
  .caja-n { display: inline-block; min-width: 1.1em; padding: 0 .25em; margin-left: .2em; border-radius: .6em; font-size: .72em; font-weight: 700;
    line-height: 1.3; text-align: center; background: var(--texto, #222); color: var(--fondo, #fff); vertical-align: middle; }
  .cajas-mapa { list-style: none; margin: .5rem 0 0; padding: 0; display: flex; flex-direction: column; gap: .2rem; }
  :global(.alveolo.revisar) { outline: 3px dashed var(--atencion, #b45309); outline-offset: -3px; }
</style>
