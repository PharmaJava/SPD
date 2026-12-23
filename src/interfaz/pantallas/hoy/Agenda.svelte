<script lang="ts">
  /** «A quién le toca»: el trabajo de la semana, por orden de urgencia. La cuenta la hace el programa (dominio, agenda.rs). */
  import type { FilaAgenda } from '../../../servicios/api.ts';
  import { fechaCorta } from '../../lib/formato.ts';
  import Icono from '../../componentes/Icono.svelte';
  import { ir } from '../../router.ts';
  import { rutaResidencia } from '../residencia/lote.ts';
  import { dejarPaso } from '../preparacion/util.ts';
  import { agruparAgenda } from './grupos.ts';

  let { filas }: { filas: FilaAgenda[] } = $props();
  type Vista = 'toca' | 'primero' | 'mas_adelante';
  const de: Record<Vista, (f: FilaAgenda) => boolean> = {
    toca: f => f.situacion === 'acabado' || f.situacion === 'pronto', primero: f => f.situacion === 'primero', mas_adelante: f => f.situacion === 'mas_adelante',
  };
  const cuenta = $derived({ toca: filas.filter(de.toca).length, primero: filas.filter(de.primero).length, mas_adelante: filas.filter(de.mas_adelante).length });
  let elegida = $state<Vista | null>(null);
  const vista = $derived<Vista>(elegida ?? (cuenta.toca ? 'toca' : cuenta.primero ? 'primero' : 'toca'));
  const VISTAS: { id: Vista; texto: string }[] = [{ id: 'toca', texto: 'Esta semana' }, { id: 'primero', texto: 'Primer blíster' }, { id: 'mas_adelante', texto: 'Más adelante' }];
  const TOPE = 7;
  let todas = $state(false);
  const lineas = $derived(agruparAgenda(filas.filter(de[vista])));
  const visibles = $derived(todas ? lineas : lineas.slice(0, TOPE));
  let abiertos = $state<number[]>([]);
  const alternar = (c: number) => { abiertos = abiertos.includes(c) ? abiertos.filter(x => x !== c) : [...abiertos, c]; };
  function elegir(v: Vista) { elegida = v; todas = false; }
  function residencia(centroId: number, desde: string | null) { dejarPaso('spd.residencia.centro', JSON.stringify({ centroId, desde })); location.hash = rutaResidencia; }

  /** Cuándo se queda sin blíster, dicho como se diría en el mostrador. */
  function cuando(f: FilaAgenda): { clase: string; grande: string; chico: string } {
    if (f.situacion === 'acabado') return { clase: 'bloqueo', grande: 'Sin blíster', chico: `se acabó el ${fechaCorta(f.ultimoFin)}` };
    if (f.situacion === 'primero') return { clase: 'info', grande: 'Empieza', chico: 'su primer blíster' };
    const clase = f.situacion === 'pronto' ? 'atencion' : '';
    // Hecho o a medias, pero en la farmacia: no se dice que «le quedan» días de algo que aún no tiene.
    if (f.sinEntregar) return { clase, grande: 'Sin entregar', chico: `el de hasta el ${fechaCorta(f.ultimoFin)}` };
    return { clase, grande: f.dias === 1 ? 'Se acaba hoy' : f.dias === 2 ? 'Se acaba mañana' : `Quedan ${f.dias} días`, chico: f.dias === 1 ? 'es su último día' : `hasta el ${fechaCorta(f.ultimoFin)}` };
  }
  const sitio = (f: FilaAgenda) => [f.planta && `planta ${f.planta}`, f.habitacion && `hab. ${f.habitacion}`].filter(Boolean).join(', ');
  /** Desde qué día hay que preparar un centro entero: el del primero que se queda sin blíster. */
  const primerDia = (fs: FilaAgenda[]) => fs.map(f => f.desdeSugerido).filter((d): d is string => !!d).sort()[0] ?? null;
  const faltan = (fs: FilaAgenda[]) => fs.filter(f => f.coberturaDias != null && f.coberturaDias < 7).length;
</script>

{#snippet linea(f: FilaAgenda, dentro: boolean)}
  {@const c = cuando(f)}
  <li class="agenda-fila" class:dentro data-prueba="agenda-fila">
    <span class="agenda-cuando {c.clase}"><strong>{c.grande}</strong><span>{c.chico}</span></span>
    <span class="agenda-quien"><a class="enlace-fila" href="#/pacientes/{f.pacienteId}">{f.paciente}</a>
      {#if (!dentro && f.centro) || sitio(f)}<span class="suave pequeno">{[dentro ? null : f.centro, sitio(f)].filter(Boolean).join(' · ')}</span>{/if}</span>
    <span class="etiquetas agenda-falta">
      {#if f.coberturaDias != null && f.coberturaDias < 7}<a class="etiqueta con-icono {f.coberturaDias === 0 ? 'bloqueo' : 'atencion'}" href="#/cajas/{f.pacienteId}"><Icono n="cajas" tam={13} />{f.coberturaDias === 0 ? 'Faltan cajas' : `Cajas para ${f.coberturaDias} ${f.coberturaDias === 1 ? 'día' : 'días'}`}</a>{/if}
      {#if f.faltaConsentimiento}<a class="etiqueta con-icono atencion" href="#/pacientes/{f.pacienteId}/documentos"><Icono n="alerta" tam={13} />Sin consentimiento</a>{/if}
    </span>
    {#if f.coberturaDias === 0}<button class="btn mini" type="button" onclick={() => ir(`cajas/${f.pacienteId}`)} aria-label="Registrar cajas de {f.paciente}">Registrar cajas</button>
    {:else}<button class="btn mini" type="button" onclick={() => ir(`preparar/${f.pacienteId}`)} aria-label="Preparar el blíster de {f.paciente}">Preparar</button>{/if}
  </li>
{/snippet}

<section class="tarjeta agenda" aria-labelledby="t-agenda" data-prueba="agenda">
  <div class="agenda-cab">
    <h2 id="t-agenda"><Icono n="calendario" />A quién le toca</h2>
    <div class="conmutador" role="group" aria-label="Qué pacientes ver">
      {#each VISTAS as v (v.id)}<button type="button" class:activo={vista === v.id} aria-pressed={vista === v.id} onclick={() => elegir(v.id)} data-prueba="agenda-{v.id}">{v.texto} <span class="contador">{cuenta[v.id]}</span></button>{/each}
    </div>
  </div>
  {#if !lineas.length}
    <p class="suave agenda-vacia"><Icono n="ok" tam={18} />{vista === 'toca' ? 'Nadie se queda sin blíster esta semana.' : vista === 'primero' ? 'Todos los pacientes con tratamiento han tenido ya algún blíster.' : 'Nadie tiene blíster para más de una semana.'}</p>
  {:else}
    <ul class="agenda-lista">
      {#each visibles as l (('fila' in l) ? 'p' + l.fila.pacienteId : 'c' + l.centroId)}
        {#if 'fila' in l}{@render linea(l.fila, false)}
        {:else}
          {@const c = cuando(l.filas[0]!)}
          <li class="agenda-fila grupo" data-prueba="agenda-centro">
            <span class="agenda-cuando {c.clase}"><strong>{c.grande}</strong><span>el primero, {c.chico}</span></span>
            <span class="agenda-quien"><button class="enlace-fila" type="button" onclick={() => alternar(l.centroId)} aria-expanded={abiertos.includes(l.centroId)}><Icono n="residencia" tam={16} /> {l.centro}</button>
              <span class="suave pequeno">{l.filas.length} pacientes · {abiertos.includes(l.centroId) ? 'ocultar' : 'ver'} la lista</span></span>
            <span class="etiquetas agenda-falta">{#if faltan(l.filas)}<span class="etiqueta con-icono atencion"><Icono n="cajas" tam={13} />{faltan(l.filas)} con pocas cajas</span>{/if}</span>
            <button class="btn mini" type="button" onclick={() => residencia(l.centroId, primerDia(l.filas))}>Preparar el centro</button>
          </li>
          {#if abiertos.includes(l.centroId)}{#each l.filas as f (f.pacienteId)}{@render linea(f, true)}{/each}{/if}
        {/if}
      {/each}
    </ul>
    {#if lineas.length > TOPE}<button class="btn enlace" type="button" onclick={() => (todas = !todas)} aria-expanded={todas}>{todas ? 'Ver menos' : `Ver los ${lineas.length - TOPE} que faltan`}</button>{/if}
  {/if}
</section>
