<script lang="ts">
  /** Blísteres a medias: del llenado a la entrega. Sólo ocupa sitio lo que tiene trabajo. */
  import type { LlenadoEnCurso, PreparacionDto } from '../../../servicios/api.ts';
  import { fechaCorta } from '../../lib/formato.ts';
  import Icono from '../../componentes/Icono.svelte';
  import { ir } from '../../router.ts';
  import { corto } from '../preparacion/util.ts';

  let { preparaciones, llenados = [], abrir, seguir }: {
    preparaciones: PreparacionDto[]; abrir: (p: PreparacionDto) => void;
    /** Llenados guardados a medias: los que aún no son un borrador no salen en `preparaciones`. */
    llenados?: LlenadoEnCurso[]; seguir: (l: LlenadoEnCurso) => void;
  } = $props();
  type Linea = { clave: string; nombre: string; desde: string; hasta: string; codigo?: string; corrige?: string; puestos?: string; hacer: () => void };
  const dePreparacion = (p: PreparacionDto): Linea => ({ clave: 'p' + p.id, nombre: p.pacienteNombre, desde: p.fechaInicio, hasta: p.fechaFin, codigo: corto(p.idPublico), corrige: p.corrigeA ? corto(p.corrigeAIdPublico ?? '') : undefined, hacer: () => abrir(p) });
  function lineas(estado: string): Linea[] {
    const ps = preparaciones.filter(p => p.estado === estado);
    if (estado !== 'borrador') return ps.map(dePreparacion);
    const conAvance = new Map(llenados.filter(l => l.preparacionId != null).map(l => [l.preparacionId, l]));
    return [
      ...llenados.filter(l => l.preparacionId == null).map(l => ({ clave: 'l' + l.id, nombre: l.pacienteNombre, desde: l.desde, hasta: l.hasta, puestos: `${l.hechos} de ${l.total} puestos`, hacer: () => seguir(l) })),
      ...ps.map(p => { const l = conAvance.get(p.id); return { ...dePreparacion(p), puestos: l ? `${l.hechos} de ${l.total} puestos` : undefined }; }),
    ];
  }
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
    {@const ps = lineas(col.estado)}
    <section aria-labelledby="t-col-{col.estado}">
      <h3 id="t-col-{col.estado}" class:suave={!ps.length}><Icono n={col.icono} tam={18} /><span class="espacio">{col.titulo}</span><span class="contador" class:lleno={ps.length > 0}>{ps.length}</span></h3>
      {#if ps.length}
        <ul class="lista-plana">
          {#each abiertas.includes(col.estado) ? ps : ps.slice(0, TOPE) as p (p.clave)}
            <li><span class="espacio"><strong>{p.nombre}</strong><br><span class="suave pequeno" title={p.codigo}>{fechaCorta(p.desde)} – {fechaCorta(p.hasta)}{p.puestos ? ` · ${p.puestos}` : ''}</span>
              {#if p.corrige}<br><span class="etiqueta info pequeno" data-prueba="hoy-corrige-a">Corrige a {p.corrige}</span>{/if}</span>
              <button class="btn mini" type="button" onclick={p.hacer} aria-label="{col.accion}: blíster de {p.nombre}">{col.accion}</button></li>
          {/each}
        </ul>
        {#if ps.length > TOPE && !abiertas.includes(col.estado)}<button class="btn enlace pequeno" type="button" onclick={() => (abiertas = [...abiertas, col.estado])}>Ver los {ps.length - TOPE} que faltan</button>{/if}
        {#if col.estado === 'preparado' && ps.length > 1}<button class="btn enlace pequeno" type="button" onclick={() => ir('blisteres/revision')} data-prueba="hoy-cola">Validarlos seguidos</button>{/if}
      {/if}
    </section>
  {/each}
</div>
