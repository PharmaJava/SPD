<script lang="ts">
  /**
   * «Qué cajas pedir»: lo que falta para cubrir los próximos N días con las pautas activas y las cajas en custodia.
   * Es una LISTA para el farmacéutico: no pide nada a nadie. El cálculo lo hace el programa con la misma cobertura
   * que se ve en la ficha de cada paciente; lo que no se puede calcular («si precisa»…) va a «revisar a mano».
   */
  import { spd } from '../api.ts';
  import type { PedidoSemanal } from '../../servicios/api.ts';
  import { ir } from '../router.ts';
  import { fecha, fechaLarga, numero } from '../lib/formato.ts';
  import { escaparHtml } from './preparacion/util.ts';
  import Cargando from '../componentes/Cargando.svelte';
  import Icono from '../componentes/Icono.svelte';
  import { mensajeError } from '../componentes/util.ts';
  import '../estilos/u2.css';
  import Nota from './preparacion/Nota.svelte';

  let pedido = $state<PedidoSemanal | null>(null); let error = $state(''); let cargando = $state(true);
  let dias = $state<number | string>(''); let errorDias = $state('');
  let abiertos = $state<Record<string, boolean>>({});
  let mensajeSalida = $state(''); let errorSalida = $state('');

  async function cargar(n?: number) {
    cargando = true; error = '';
    const r = await spd.necesidadesPedido(n);
    cargando = false;
    if (!r.ok) { error = mensajeError(r); return; }
    pedido = r.datos; dias = r.datos.dias; abiertos = {};
  }
  $effect(() => { void cargar(); });

  function recalcular() {
    errorDias = '';
    const n = Number(String(dias).replace(',', '.'));
    if (!Number.isInteger(n) || n < 1 || n > 90) { errorDias = 'Escribe un número entero de días entre 1 y 90.'; return; }
    void cargar(n);
  }
  const clave = (l: { cn: string | null; nombre: string }) => l.cn ?? 'pa:' + l.nombre;
  const totalCajas = $derived(pedido ? pedido.medicamentos.reduce((s, l) => s + (l.cajasAprox ?? 0), 0) : 0);

  function htmlImprimible(p: PedidoSemanal): string {
    const e = escaparHtml;
    const filas = p.medicamentos.map(l => {
      const det = l.pacientes.map(x => `<tr class="det"><td></td><td>${e(x.paciente)} · ${e(x.tratamiento)}${x.aparte ? ' (aparte)' : ''}</td><td>${numero(x.unidadesFaltan)}</td><td></td><td>${x.cajasAprox ?? '—'}</td></tr>`).join('');
      return `<tr><td>${e(l.cn ?? '—')}</td><td><strong>${e(l.nombre)}</strong></td><td>${numero(l.unidadesFaltan)}</td><td>${l.unidadesEnvase ?? '—'}</td><td>${l.cajasAprox ?? '—'}</td></tr>${det}`;
    }).join('');
    const revisar = p.revisarAMano.length
      ? `<h2>Revisar a mano</h2><ul>${p.revisarAMano.map(r => `<li>${e(r.paciente)} · ${e(r.tratamiento)}: ${e(r.motivo)}</li>`).join('')}</ul>` : '';
    const avisos = p.avisos.length ? `<ul>${p.avisos.map(a => `<li>${e(a)}</li>`).join('')}</ul>` : '';
    return `<!DOCTYPE html><html lang="es"><head><meta charset="utf-8"><title>Qué cajas pedir</title><style>@page{size:A4;margin:15mm}body{font-family:Arial,sans-serif;font-size:10.5pt;color:#000}table{border-collapse:collapse;width:100%}th,td{border-bottom:1px solid #999;padding:3px 5px;text-align:left;vertical-align:top}tr.det td{font-size:9pt;color:#333;border-bottom:1px dotted #ccc}h1{font-size:15pt}h2{font-size:12pt}</style></head><body>`
      + `<h1>Qué cajas pedir</h1><p>Del ${fecha(p.hoy)} al ${fecha(p.hasta)} (${p.dias} días). Calculado con las pautas activas y las cajas en custodia. Lista de trabajo: revísala antes de pedir.</p>${avisos}`
      + `<table><thead><tr><th>CN</th><th>Medicamento / paciente</th><th>Unidades que faltan</th><th>Ud. por caja</th><th>Cajas aprox.</th></tr></thead><tbody>${filas || '<tr><td colspan="5">No falta nada.</td></tr>'}</tbody></table>${revisar}</body></html>`;
  }
  async function imprimir() {
    if (!pedido) return;
    mensajeSalida = ''; errorSalida = '';
    const r = await spd.imprimirHtml(htmlImprimible(pedido), { silenciosa: false });
    if (!r.ok) errorSalida = `No se ha podido imprimir: ${mensajeError(r)}`;
  }
  async function exportarCsv() {
    if (!pedido) return;
    mensajeSalida = ''; errorSalida = '';
    const r = await spd.guardarCsv(pedido.csv, `pedido-${pedido.hoy}.csv`);
    if (!r.ok) { errorSalida = `No se ha podido guardar el CSV: ${mensajeError(r)}`; return; }
    if (r.datos) mensajeSalida = `CSV guardado en ${r.datos.ruta}. Sólo lleva CN, nombre, unidades y cajas: ningún dato de pacientes.`;
  }
</script>

<div class="cabecera-pagina">
  <div><h1>Qué cajas pedir</h1><p class="subtitulo">Lo que falta para cubrir los próximos días con las pautas activas y las cajas en custodia. El programa no pide nada: es tu lista.</p></div>
  <span class="espacio"></span>
  <div class="fila">
    <button class="btn" type="button" onclick={imprimir} disabled={!pedido} data-prueba="pedido-imprimir"><Icono n="imprimir" tam={18} />Imprimir</button>
    <button class="btn" type="button" onclick={exportarCsv} disabled={!pedido} data-prueba="pedido-csv">Exportar CSV</button>
  </div>
</div>

<section class="tarjeta" aria-labelledby="t-dias">
  <h2 id="t-dias" class="solo-lectores">Días que cubre la lista</h2>
  <div class="fila" style="align-items:flex-end">
    <div class="campo" style="max-width:12rem"><label for="pedido-dias">Días que tiene que cubrir</label>
      <input id="pedido-dias" type="number" min="1" max="90" step="1" bind:value={dias} onkeydown={(e) => { if (e.key === 'Enter') recalcular(); }} data-prueba="pedido-dias" /></div>
    <button class="btn" type="button" onclick={recalcular} disabled={cargando} data-prueba="pedido-recalcular">Recalcular</button>
    {#if pedido}<span class="suave">Del {fechaLarga(pedido.hoy)} al {fechaLarga(pedido.hasta)}.</span>{/if}
  </div>
  {#if errorDias}<Nota gravedad="bloqueo">{errorDias}</Nota>{/if}
  <p class="suave pequeno sin-margen margen-s">El número de días por defecto se cambia en Ajustes → Validez del SPD. Lo decide el farmacéutico: revisa la lista antes de pedir.</p>
</section>

{#if errorSalida}<Nota gravedad="bloqueo">{errorSalida}</Nota>{/if}
{#if mensajeSalida}<Nota gravedad="ok" id="pedido-salida">{mensajeSalida}</Nota>{/if}

{#if error}<Nota gravedad="bloqueo">No se ha podido calcular la lista: {error}</Nota>
{:else if cargando && !pedido}<Cargando />
{:else if pedido}
  {#each pedido.avisos as a (a)}<Nota gravedad="atencion">{a}</Nota>{/each}

  <section class="tarjeta" aria-labelledby="t-pedir" data-prueba="pedido-lista">
    <h2 id="t-pedir">Medicamentos que faltan {#if pedido.medicamentos.length}<span class="etiqueta atencion">{pedido.medicamentos.length}</span>{/if}</h2>
    {#if !pedido.medicamentos.length}
      <p class="suave sin-margen" data-prueba="pedido-vacio">Con las pautas y las cajas registradas no falta nada para estos {pedido.dias} días{pedido.revisarAMano.length ? ' (mira abajo lo que hay que revisar a mano)' : ''}.</p>
    {:else}
      <div class="scroll-x">
        <table class="tabla">
          <caption class="solo-lectores">Medicamentos que faltan, con las unidades y las cajas aproximadas. Cada fila se puede desplegar para ver los pacientes.</caption>
          <thead><tr><th>CN</th><th>Medicamento</th><th class="derecha">Unidades que faltan</th><th class="derecha">Ud. por caja</th><th class="derecha">Cajas aprox.</th><th></th></tr></thead>
          <tbody>
            {#each pedido.medicamentos as l (clave(l))}
              {@const k = clave(l)}
              <tr data-prueba="pedido-fila">
                <td class="mono">{l.cn ?? '—'}</td>
                <td class="negrita">{l.nombre}</td>
                <td class="derecha">{numero(l.unidadesFaltan)}</td>
                <td class="derecha">{l.unidadesEnvase ?? '—'}</td>
                <td class="derecha">{l.cajasAprox ?? '—'}</td>
                <td class="derecha"><button class="btn mini" type="button" aria-expanded={!!abiertos[k]} onclick={() => (abiertos[k] = !abiertos[k])} data-prueba="pedido-desplegar">
                  {abiertos[k] ? 'Ocultar' : 'Ver'} {l.pacientes.length === 1 ? 'el paciente' : `los ${l.pacientes.length} pacientes`}</button></td>
              </tr>
              {#if abiertos[k]}
                <tr class="detalle-pedido"><td></td><td colspan="5">
                  <table class="tabla pequeno" data-prueba="pedido-pacientes">
                    <thead><tr><th>Paciente</th><th>Tratamiento</th><th class="derecha">Necesita</th><th class="derecha">Cubre</th><th class="derecha">Caducan sin usar</th><th class="derecha">Faltan</th><th class="derecha">Cobertura</th><th></th></tr></thead>
                    <tbody>
                      {#each l.pacientes as x (x.tratamientoId)}
                        <tr>
                          <td>{x.paciente}</td>
                          <td>{x.tratamiento}{#if x.aparte} <span class="etiqueta">aparte</span>{/if}</td>
                          <td class="derecha">{numero(x.unidadesNecesarias)}</td>
                          <td class="derecha">{numero(x.unidadesCubiertas)}</td>
                          <td class="derecha">{x.unidadesCaducanSinUsar ? numero(x.unidadesCaducanSinUsar) : '—'}</td>
                          <td class="derecha negrita">{numero(x.unidadesFaltan)}</td>
                          <td class="derecha">{x.coberturaDias == null ? '—' : `${x.coberturaDias} días`}</td>
                          <td class="derecha"><button class="btn enlace" type="button" onclick={() => ir(`cajas/${x.pacienteId}`)}>Ver cajas</button></td>
                        </tr>
                      {/each}
                    </tbody>
                  </table>
                </td></tr>
              {/if}
            {/each}
          </tbody>
        </table>
      </div>
      <p class="suave pequeno sin-margen margen-s">Cajas aproximadas: unas {totalCajas}, contadas por paciente (cada uno tiene sus cajas en custodia). Las cajas que caducan antes de usarse no cuentan.</p>
    {/if}
  </section>

  {#if pedido.revisarAMano.length}
    <section class="tarjeta" aria-labelledby="t-mano" data-prueba="pedido-revisar">
      <h2 id="t-mano">Revisar a mano <span class="etiqueta info">{pedido.revisarAMano.length}</span></h2>
      <p class="suave pequeno sin-margen">Estos tratamientos no se calculan solos. Decide tú si hace falta caja.</p>
      <ul class="lista-plana margen-s">
        {#each pedido.revisarAMano as r (r.tratamientoId)}
          <li><span class="espacio"><strong>{r.paciente}</strong> · {r.tratamiento}<br /><span class="suave pequeno">{r.motivo}</span></span>
            <button class="btn mini" type="button" onclick={() => ir(`pacientes/${r.pacienteId}`)}>Abrir paciente</button></li>
        {/each}
      </ul>
    </section>
  {/if}
{/if}
