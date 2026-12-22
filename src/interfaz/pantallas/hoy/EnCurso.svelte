<script lang="ts">
  /** Blísteres a medias: del llenado a la entrega. Sólo ocupa sitio lo que tiene trabajo. */
  import type { PreparacionDto } from '../../../servicios/api.ts';
  import { fechaCorta } from '../../lib/formato.ts';
  import Icono from '../../componentes/Icono.svelte';
  import { ir } from '../../router.ts';
  import { corto } from '../preparacion/util.ts';

  let { preparaciones, abrir }: { preparaciones: PreparacionDto[]; abrir: (p: PreparacionDto) => void } = $props();
  const COLUMNAS = [
    { estado: 'borrador', titulo: 'Por terminar de llenar', icono: 'preparar', accion: 'Seguir' },
    { estado: 'preparado', titulo: 'Por validar', icono: 'lupa_ok', accion: 'Validar' },
    { estado: 'validado', titulo: 'Listos para entregar', icono: 'entrega', accion: 'Entregar' },
  ] as const;
  const TOPE = 4;
  let abiertas = $state<string[]>([]);
</script>

<div class="en-curso" data-prueba="tablero-hoy">
  {#each COLUMNAS as col (col.estado)}
    {@const ps = preparaciones.filter(p => p.estado === col.estado)}
    <section aria-labelledby="t-col-{col.estado}">
      <h3 id="t-col-{col.estado}" class:suave={!ps.length}><Icono n={col.icono} tam={18} /><span class="espacio">{col.titulo}</span><span class="contador" class:lleno={ps.length > 0}>{ps.length}</span></h3>
      {#if ps.length}
        <ul class="lista-plana">
          {#each abiertas.includes(col.estado) ? ps : ps.slice(0, TOPE) as p (p.id)}
            <li><span class="espacio"><strong>{p.pacienteNombre}</strong><br><span class="suave pequeno" title={corto(p.idPublico)}>{fechaCorta(p.fechaInicio)} – {fechaCorta(p.fechaFin)}</span>
              {#if p.corrigeA}<br><span class="etiqueta info pequeno" data-prueba="hoy-corrige-a">Corrige a {corto(p.corrigeAIdPublico ?? '')}</span>{/if}</span>
              <button class="btn mini" type="button" onclick={() => abrir(p)} aria-label="{col.accion}: blíster de {p.pacienteNombre}">{col.accion}</button></li>
          {/each}
        </ul>
        {#if ps.length > TOPE && !abiertas.includes(col.estado)}<button class="btn enlace pequeno" type="button" onclick={() => (abiertas = [...abiertas, col.estado])}>Ver los {ps.length - TOPE} que faltan</button>{/if}
        {#if col.estado === 'preparado' && ps.length > 1}<button class="btn enlace pequeno" type="button" onclick={() => ir('blisteres/revision')} data-prueba="hoy-cola">Validarlos seguidos</button>{/if}
      {/if}
    </section>
  {/each}
</div>
