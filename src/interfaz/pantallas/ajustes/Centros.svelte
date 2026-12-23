<script lang="ts">
  /** Centros y residencias: corregir sus datos (el teléfono es el que se usa para avisar de una alerta) o dejar de usarlos. */
  import { spd } from '../../api.ts';
  import type { CentroDto, TipoCentro } from '../../../servicios/api.ts';
  import { constantes } from '../../lib/dominio.ts';
  import { avisar, mensajeError } from '../../componentes/util.ts';
  import Aviso from '../../componentes/Aviso.svelte';
  import Campo from '../../componentes/Campo.svelte';
  import Cargando from '../../componentes/Cargando.svelte';
  import Dialogo from '../../componentes/Dialogo.svelte';

  const { tiposCentro, etiquetaTipoCentro } = constantes();
  let centros = $state<CentroDto[] | null>(null); let errorCarga = $state<string | null>(null);
  /** Pacientes activos por centro; `null` si no se ha podido contar (nunca se dice «ninguno» sin saberlo). */
  let porCentro = $state<Map<number, number> | null>(null);
  async function cargar() {
    const [c, p] = await Promise.all([spd.listarCentros(), spd.listarPacientes({ estado: 'activo' })]);
    if (c.ok) { centros = c.datos; errorCarga = null; } else errorCarga = mensajeError(c);
    if (p.ok) { const m = new Map<number, number>(); for (const x of p.datos) if (x.centroId != null) m.set(x.centroId, (m.get(x.centroId) ?? 0) + 1); porCentro = m; } else porCentro = null;
  }
  $effect(() => { void cargar(); });

  let editando = $state<CentroDto | null>(null);
  let f = $state({ nombre: '', tipo: 'otro' as TipoCentro, telefono: '', direccion: '', contacto: '', activo: true });
  let error = $state<string | null>(null); let ocupado = $state(false); let inicial = $state('');
  let dlg: { pedirCerrar: () => void } | undefined = $state();
  function editar(c: CentroDto) {
    f = { nombre: c.nombre, tipo: c.tipo, telefono: c.telefono ?? '', direccion: c.direccion ?? '', contacto: c.contacto ?? '', activo: c.activo };
    inicial = JSON.stringify(f); error = null; editando = c;
  }
  const dentro = $derived(editando ? (porCentro ? (porCentro.get(editando.id) ?? 0) : null) : 0);
  async function guardar() {
    if (!editando || ocupado) return;
    if (!f.nombre.trim()) { error = 'Escribe el nombre del centro.'; return; }
    ocupado = true; error = null;
    // Se mandan TODOS los datos: lo que falte se guardaría vacío.
    const r = await spd.guardarCentro({ id: editando.id, nombre: f.nombre.trim(), tipo: f.tipo, telefono: f.telefono.trim() || null, direccion: f.direccion.trim() || null, contacto: f.contacto.trim() || null, activo: f.activo });
    ocupado = false;
    if (!r.ok) { error = mensajeError(r); return; }
    editando = null; avisar('Centro guardado.'); await cargar();
  }
</script>

{#if errorCarga}<Aviso tipo="bloqueo" titulo="No se han podido cargar los centros">{errorCarga}</Aviso>
{:else if !centros}<Cargando />
{:else if !centros.length}<p class="suave sin-margen">Todavía no hay ninguno. Se crean al dar de alta a un paciente que viene de un centro.</p>
{:else}
  <div class="scroll-x"><table class="tabla" data-prueba="centros">
    <thead><tr><th>Nombre</th><th>Tipo</th><th>Teléfono</th><th class="derecha">Pacientes</th><th></th></tr></thead>
    <tbody>{#each centros as c (c.id)}
      <tr><td class="negrita">{c.nombre}{#if !c.activo} <span class="etiqueta">Desactivado</span>{/if}</td><td>{etiquetaTipoCentro[c.tipo]}</td>
        <td>{#if c.telefono}{c.telefono}{:else}<span class="suave">Sin teléfono</span>{/if}</td><td class="derecha">{porCentro ? (porCentro.get(c.id) ?? 0) : '—'}</td>
        <td class="derecha"><button class="btn mini" type="button" onclick={() => editar(c)} aria-label="Editar {c.nombre}">Editar</button></td></tr>{/each}</tbody>
  </table></div>
{/if}

<Dialogo bind:this={dlg} abierto={!!editando} titulo="Editar el centro" ancho={600} sucio={!!editando && JSON.stringify(f) !== inicial} onclose={() => (editando = null)}>
  <form class="apilado" id="form-centro" novalidate onsubmit={(e) => { e.preventDefault(); void guardar(); }}>
    <Campo id="ce-nombre" etiqueta="Nombre" bind:valor={f.nombre} requerido maxlength={150} />
    <div class="cols-2">
      <Campo id="ce-telefono" etiqueta="Teléfono" bind:valor={f.telefono} inputmode="tel" maxlength={40} />
      <Campo id="ce-tipo" etiqueta="Tipo" tipo="seleccion" bind:valor={f.tipo} opciones={tiposCentro.map(t => ({ valor: t, texto: etiquetaTipoCentro[t] }))} />
    </div>
    <Campo id="ce-contacto" etiqueta="Persona de contacto" bind:valor={f.contacto} maxlength={150} />
    <Campo id="ce-direccion" etiqueta="Dirección" bind:valor={f.direccion} maxlength={200} />
    <label class="marca"><input type="checkbox" bind:checked={f.activo} data-prueba="centro-activo" />La farmacia trabaja con este centro</label>
    {#if editando?.activo && !f.activo}
      {#if dentro === null}<Aviso tipo="atencion" titulo="No se ha podido comprobar si le quedan pacientes">Míralo en Pacientes antes de desactivarlo.</Aviso>
      {:else if dentro}<Aviso tipo="atencion" titulo={dentro === 1 ? 'Le queda 1 paciente activo' : `Le quedan ${dentro} pacientes activos`}>Al desactivarlo, el centro deja de salir en «Residencia», donde se prepara y se entrega a todos juntos. Si alguien sigue en el servicio, cámbialo antes de centro o a «Individual» en su ficha.</Aviso>
      {:else}<Aviso tipo="info">Dejará de ofrecerse al dar de alta pacientes. Su historial se conserva.</Aviso>{/if}
    {/if}
    {#if error}<Aviso tipo="bloqueo" titulo="No se ha guardado">{error}</Aviso>{/if}
  </form>
  {#snippet pie()}
    <button class="btn" type="button" onclick={() => dlg?.pedirCerrar()}>Cancelar</button>
    <button class="btn principal" type="submit" form="form-centro" disabled={ocupado} data-prueba="guardar-centro">Guardar</button>
  {/snippet}
</Dialogo>
