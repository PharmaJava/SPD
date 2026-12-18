<script lang="ts">
  /**
   * Prerrevisión (llenado por medicamento): antes de pasar a Validar, el mapa completo con el TOTAL de unidades que debe
   * llevar cada alvéolo (todos los medicamentos juntos), en la misma orientación en la que se llena. Sirve para contar
   * las pastillas de cada alvéolo antes de cerrar. No sustituye a la validación del farmacéutico, alvéolo por alvéolo.
   * Los totales los calcula el programa (`totalesAlveolo`); aquí sólo se pintan.
   */
  import type { EvaluacionPreparacion } from '../../../servicios/api.ts';
  import Modal from './Modal.svelte';
  import Nota from './Nota.svelte';

  let { abierto = $bindable(false), evaluacion, ocupado = false, error = '', onContinuar, onPdf }: {
    abierto: boolean; evaluacion: EvaluacionPreparacion; ocupado?: boolean; error?: string;
    onContinuar: () => void; onPdf: () => void;
  } = $props();

  const DIAS = ['', 'lun', 'mar', 'mié', 'jue', 'vie', 'sáb', 'dom'];
  const ddmm = (iso: string | null | undefined) => { const m = /^\d{4}-(\d{2})-(\d{2})/.exec(iso ?? ''); return m ? `${m[2]}/${m[1]}` : '—'; };
  const totales = $derived(new Map((evaluacion.totalesAlveolo ?? []).map(t => [`${t.mapa}:${t.fila}:${t.columna}`, t.cantidad])));
  const omitidos = $derived(evaluacion.omitidos ?? []);
  const sinTotales = $derived(!evaluacion.totalesAlveolo);
</script>

<Modal titulo="Prerrevisión: cuenta las pastillas de cada alvéolo" bind:abierto ancho>
  <div class="apilado" data-prueba="prerrevision">
    {#if omitidos.length}
      <Nota gravedad="atencion" id="prerrevision-omitidos"><strong>Este blíster va sin:</strong> {omitidos.map(o => `${o.nombre} (${o.motivo})`).join('; ')}. En la etiqueta saldrá como «medicamento saltado (*)».</Nota>
    {/if}
    {#if sinTotales}
      <Nota gravedad="bloqueo">No se han podido calcular los totales de cada alvéolo. Revisa el blíster con el mapa de Validar.</Nota>
    {:else}
      <p class="suave sin-margen">Cada alvéolo dice cuántas unidades tiene que tener en total, sumando todos los medicamentos. Vacío: no lleva nada.</p>
      <div class="prerrevision-mapas">
        {#each evaluacion.mapas as m (m.indice)}
          <section>
            <h3 class="sin-margen">{evaluacion.mapas.length > 1 ? `Blíster ${m.indice + 1} · ` : ''}Del {ddmm(m.desde)} al {ddmm(m.hasta)}</h3>
            <div class="mapa prerrevision" style="grid-template-columns: 4rem repeat({m.columnas.length}, minmax(0, 1fr))" role="grid" aria-label="Totales del blíster {m.indice + 1}">
              <div></div>
              {#each m.columnas as c, ci (c.id)}<div class="cab col-{ci % 2}" role="columnheader">{c.nombre}</div>{/each}
              {#each m.filas as f, fi (fi)}
                <div class="dia" role="rowheader">{f.diaSemana ? DIAS[f.diaSemana] : ''}<small>{ddmm(f.fecha)}</small></div>
                {#each m.columnas as c, ci (c.id)}
                  {@const t = totales.get(`${m.indice}:${fi}:${ci}`)}
                  <div class="alveolo total col-{ci % 2}" class:vacio-total={!t} role="gridcell" aria-label="{f.diaSemana ? DIAS[f.diaSemana] : ''} {ddmm(f.fecha)}, {c.nombre}: {t ? t + ' en total' : 'nada'}" data-prueba="total-{m.indice}-{fi}-{ci}">{t ?? ''}</div>
                {/each}
              {/each}
            </div>
          </section>
        {/each}
      </div>
    {/if}
    {#if error}<Nota gravedad="bloqueo">{error}</Nota>{/if}
  </div>
  {#snippet pie()}
    <button class="btn" type="button" onclick={onPdf} disabled={ocupado} data-prueba="prerrevision-pdf">Descargar etiqueta en PDF</button>
    <button class="btn principal grande" type="button" onclick={onContinuar} disabled={ocupado} data-prueba="prerrevision-continuar">{ocupado ? 'Guardando…' : 'Continuar'} →</button>
  {/snippet}
</Modal>
