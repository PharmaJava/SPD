<script lang="ts">
  /**
   * Pestaña «Cajas» de la ficha del paciente: lo que hay en custodia, con su lote y caducidad.
   * Se pueden cerrar varias a la vez con el mismo destino (p. ej. al darle de baja): cada una se cierra y se audita por separado.
   */

  import { spd, datos } from '../api.ts';
  import type { EnvaseDto } from '../../servicios/api.ts';
  import { constantes } from '../lib/dominio.ts';
  import { diasHasta, fecha, hoyIso } from '../lib/formato.ts';
  import '../estilos/u2.css';
  import Modal from './preparacion/Modal.svelte';
  import Nota from './preparacion/Nota.svelte';
  import { ir, mensaje, rutas } from './preparacion/util.ts';

  /** `alcambiar`: algo de aquí ha cambiado lo que enseña la cabecera de la ficha (cobertura, pendientes). */
  let { pacienteId, alcambiar }: { pacienteId: number; alcambiar?: () => void } = $props();

  let envases = $state<EnvaseDto[]>([]);
  let cargando = $state(true);
  let error = $state('');
  let verCerradas = $state(false);

  let marcadas = $state(new Set<number>());
  let cerrando = $state<EnvaseDto[]>([]);
  let abierto = $state(false);
  let estadoCierre = $state<'devuelto' | 'retirado' | 'desechado'>('devuelto');
  let motivo = $state('');
  let errorCierre = $state('');
  let trabajando = $state(false);

  const enUso = $derived(envases.filter(e => e.estado === 'en_uso'));
  const cerradas = $derived(envases.filter(e => e.estado !== 'en_uso'));

  async function cargar() {
    cargando = true; error = '';
    try { envases = await datos(spd.listarEnvases(pacienteId, true)); marcadas = new Set(); } catch (e) { error = mensaje(e); } finally { cargando = false; }
  }
  $effect(() => { pacienteId; void cargar(); });

  function estadoCaducidad(c: string): { clase: string; texto: string } | null {
    const d = diasHasta(hoyIso(), c);
    if (d < 0) return { clase: 'bloqueo', texto: `Caducada hace ${-d} ${-d === 1 ? 'día' : 'días'}` };
    if (d <= constantes().diasAvisoCaducidadPorDefecto) return { clase: 'atencion', texto: d === 0 ? 'Caduca hoy' : `Caduca en ${d} ${d === 1 ? 'día' : 'días'}` };
    return null;
  }
  const ESTADO: Record<string, string> = { en_uso: 'En uso', agotado: 'Agotada', devuelto: 'Devuelta al paciente', retirado: 'Retirada', desechado: 'Desechada' };

  const todas = $derived(enUso.length > 0 && marcadas.size === enUso.length);
  function alternar(id: number) { const m = new Set(marcadas); if (m.has(id)) m.delete(id); else m.add(id); marcadas = m; }
  function alternarTodas() { marcadas = todas ? new Set() : new Set(enUso.map(e => e.id)); }
  function pedirCierre(l: EnvaseDto[]) { cerrando = l; estadoCierre = 'devuelto'; motivo = ''; errorCierre = ''; abierto = true; }
  async function confirmarCierre() {
    if (!cerrando.length) return;
    if (!motivo.trim()) { errorCierre = 'Escribe el motivo: queda en el historial.'; return; }
    trabajando = true; errorCierre = '';
    // Una a una: si alguna no se puede cerrar, las demás sí, y aquí se quedan sólo las que faltan con su porqué.
    const pendientes: EnvaseDto[] = []; const porque: string[] = [];
    for (const c of cerrando) {
      const r = await spd.cerrarEnvase(c.id, estadoCierre, motivo.trim());
      if (!r.ok) { pendientes.push(c); porque.push(cerrando.length === 1 ? r.error : `${c.medicamentoNombre}, lote ${c.lote}: ${r.error}`); }
    }
    trabajando = false;
    const hechas = cerrando.length - pendientes.length;
    if (hechas) { alcambiar?.(); await cargar(); }
    if (pendientes.length) { cerrando = pendientes; errorCierre = (hechas ? `Se han cerrado ${hechas}. Sin cerrar: ` : '') + porque.join(' '); return; }
    abierto = false;
  }
</script>

<div class="fila margen-s" style="margin-bottom:1rem">
  <h2 class="sin-margen">Cajas en custodia</h2><span class="espacio"></span>
  <button class="btn principal" type="button" onclick={() => ir(rutas.cajas(pacienteId))} data-prueba="entrada-cajas">Registrar entrada de cajas</button>
</div>

{#if error}<Nota gravedad="bloqueo">{error}</Nota>{/if}
{#if cargando}<div class="cargando-linea">Cargando cajas…</div>
{:else}
  {#if !enUso.length}
    <div class="tarjeta vacio">Este paciente no tiene cajas en uso. Cuando llegue medicación, regístrala en «Entrada de cajas».</div>
  {:else}
    {#if marcadas.size}
      <div class="fila" style="margin-bottom:.6rem" data-prueba="barra-marcadas"><span>{marcadas.size} {marcadas.size === 1 ? 'caja marcada' : 'cajas marcadas'}</span>
        <button class="btn mini" type="button" onclick={() => pedirCierre(enUso.filter(e => marcadas.has(e.id)))} data-prueba="cerrar-marcadas">Cerrar las marcadas</button></div>
    {/if}
    <div class="tarjeta scroll-x">
      <table class="tabla" data-prueba="cajas-en-uso">
        <thead><tr>{#if enUso.length > 1}<th><input type="checkbox" checked={todas} onchange={alternarTodas} aria-label="Marcar todas las cajas" data-prueba="marcar-todas" /></th>{/if}<th>Medicamento</th><th>Lote</th><th>Caducidad</th><th class="derecha">Quedan</th><th>Recibida</th><th></th></tr></thead>
        <tbody>
          {#each enUso as e (e.id)}
            {@const cad = estadoCaducidad(e.caducidad)}
            <tr>
              {#if enUso.length > 1}<td><input type="checkbox" checked={marcadas.has(e.id)} onchange={() => alternar(e.id)} aria-label="Marcar {e.medicamentoNombre}, lote {e.lote}" /></td>{/if}
              <td class="negrita">{e.medicamentoNombre}</td>
              <td class="mono">{e.lote}</td>
              <td class="mono nowrap">{fecha(e.caducidad)} {#if cad}<span class="etiqueta {cad.clase}">{cad.texto}</span>{/if}</td>
              <td class="derecha mono nowrap">{e.unidadesRestantes} de {e.unidadesInicio}</td>
              <td class="suave nowrap">{fecha(e.recibidoEn)}</td>
              <td class="derecha"><button class="btn mini" type="button" onclick={() => pedirCierre([e])} aria-label="Cerrar la caja de {e.medicamentoNombre}, lote {e.lote}">Cerrar caja</button></td>
            </tr>
          {/each}
        </tbody>
      </table>
    </div>
  {/if}

  {#if cerradas.length}
    <div class="margen-m">
      <button class="btn enlace" type="button" onclick={() => (verCerradas = !verCerradas)} aria-expanded={verCerradas}>
        {verCerradas ? 'Ocultar' : 'Ver'} las {cerradas.length} {cerradas.length === 1 ? 'caja cerrada' : 'cajas cerradas'}</button>
      {#if verCerradas}
        <div class="tarjeta scroll-x margen-s">
          <table class="tabla" data-prueba="cajas-cerradas">
            <thead><tr><th>Medicamento</th><th>Lote</th><th>Caducidad</th><th>Estado</th></tr></thead>
            <tbody>{#each cerradas as e (e.id)}
              <tr><td>{e.medicamentoNombre}</td><td class="mono">{e.lote}</td><td class="mono">{fecha(e.caducidad)}</td><td><span class="etiqueta">{ESTADO[e.estado] ?? e.estado}</span></td></tr>
            {/each}</tbody>
          </table>
        </div>
      {/if}
    </div>
  {/if}
{/if}

<Modal titulo={cerrando.length > 1 ? `Cerrar ${cerrando.length} cajas` : 'Cerrar la caja'} bind:abierto>
  {#if cerrando.length}
    {#if cerrando.length === 1}<p><strong>{cerrando[0]!.medicamentoNombre}</strong>, lote {cerrando[0]!.lote} (quedan {cerrando[0]!.unidadesRestantes} unidades).</p>
    {:else}<ul>{#each cerrando as c (c.id)}<li><strong>{c.medicamentoNombre}</strong>, lote {c.lote} (quedan {c.unidadesRestantes} unidades)</li>{/each}</ul>{/if}
    <div class="campo"><label for="estado-cierre">{cerrando.length > 1 ? '¿Qué pasa con ellas?' : '¿Qué pasa con la caja?'}</label>
      <select id="estado-cierre" bind:value={estadoCierre}>
        <option value="devuelto">Se devuelve al paciente</option><option value="retirado">Se retira (alerta de calidad u otro motivo)</option><option value="desechado">Se desecha</option>
      </select></div>
    {#if estadoCierre === 'devuelto'}
      <Nota gravedad="info">Si el paciente va a firmar el recibí de devolución, imprímelo antes: sólo lista las cajas que siguen en custodia.
        {#snippet accion()}<button class="btn mini" type="button" onclick={() => { abierto = false; ir(rutas.paciente(pacienteId, 'documentos')); }} data-prueba="recibi-antes">Ir a Documentos</button>{/snippet}</Nota>
    {/if}
    <div class="campo"><label for="motivo-cierre">Motivo</label><textarea id="motivo-cierre" bind:value={motivo} class:error={!!errorCierre}></textarea></div>
    {#if errorCierre}<Nota gravedad="bloqueo">{errorCierre}</Nota>{/if}
  {/if}
  {#snippet pie()}
    <button class="btn" type="button" onclick={() => (abierto = false)}>Cancelar</button>
    <button class="btn principal" type="button" onclick={confirmarCierre} disabled={trabajando} data-prueba="confirmar-cierre">{cerrando.length > 1 ? `Cerrar las ${cerrando.length} cajas` : 'Cerrar la caja'}</button>
  {/snippet}
</Modal>
