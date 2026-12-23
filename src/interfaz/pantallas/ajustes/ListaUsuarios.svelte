<script lang="ts">
  /**
   * Usuarios de la farmacia. El titular los desactiva, los vuelve a activar, les cambia la función o les pone un PIN nuevo,
   * siempre con motivo. Quién puede qué lo decide el programa: aquí sólo se enseña su respuesta.
   */
  import { spd } from '../../api.ts';
  import type { Resultado, RolUsuario, UsuarioGestion, UsuarioGestionado } from '../../../servicios/api.ts';
  import { avisar, mensajeError, nombreRol } from '../../componentes/util.ts';
  import { fecha } from '../../lib/formato.ts';
  import Aviso from '../../componentes/Aviso.svelte';
  import Campo from '../../componentes/Campo.svelte';
  import Cargando from '../../componentes/Cargando.svelte';
  import Dialogo from '../../componentes/Dialogo.svelte';

  let { esTitular, alcambiar }: { esTitular: boolean; alcambiar: () => void } = $props();
  type Accion = 'desactivar' | 'reactivar' | 'rol' | 'pin';
  type Fila = Pick<UsuarioGestion, 'id' | 'nombre' | 'iniciales' | 'rol'> & Partial<UsuarioGestion>;
  const ROLES: RolUsuario[] = ['titular', 'farmaceutico', 'tecnico', 'administrativo'];
  const TITULO: Record<Accion, string> = { desactivar: 'Desactivar a', reactivar: 'Volver a activar a', rol: 'Cambiar la función de', pin: 'Poner un PIN nuevo a' };
  const BOTON: Record<Accion, string> = { desactivar: 'Desactivar', reactivar: 'Volver a activar', rol: 'Cambiar la función', pin: 'Poner PIN nuevo' };

  let filas = $state<Fila[] | null>(null); let errorCarga = $state<string | null>(null); let yo = $state<number | null>(null);
  export async function cargar() {
    const [r, e] = await Promise.all([esTitular ? spd.listarUsuariosGestion() : spd.listarUsuarios(), spd.estado()]);
    if (r.ok) { filas = r.datos; errorCarga = null; } else errorCarga = mensajeError(r);
    if (e.ok) yo = e.datos.sesion?.id ?? null;
  }
  $effect(() => { esTitular; void cargar(); });

  let accion = $state<Accion | null>(null); let sobre = $state<Fila | null>(null);
  let motivo = $state(''); let rolNuevo = $state<RolUsuario>('tecnico'); let pin = $state(''); let pin2 = $state('');
  let err = $state<Record<string, string>>({}); let ocupado = $state(false);
  function pedir(a: Accion, u: Fila) { accion = a; sobre = u; motivo = ''; rolNuevo = u.rol; pin = ''; pin2 = ''; err = {}; }
  const validaba = $derived(sobre?.rol === 'titular' || sobre?.rol === 'farmaceutico');
  const validara = $derived(rolNuevo === 'titular' || rolNuevo === 'farmaceutico');

  async function aplicar() {
    if (!accion || !sobre || ocupado) return;
    err = {};
    if (accion === 'pin') { if (!/^\d{4,8}$/.test(pin)) err.pin = 'El PIN son entre 4 y 8 cifras.'; else if (pin !== pin2) err.pin2 = 'Los dos PIN no coinciden.'; }
    if (motivo.trim().length < 5) err.motivo = 'Escribe el motivo (mín. 5 letras): queda en el historial.';
    if (Object.keys(err).length) return;
    const m = motivo.trim(); const { id, nombre } = sobre;
    ocupado = true;
    const r: Resultado<UsuarioGestionado> = await (accion === 'desactivar' ? spd.desactivarUsuario(id, m) : accion === 'reactivar' ? spd.reactivarUsuario(id, m)
      : accion === 'rol' ? spd.cambiarRolUsuario(id, rolNuevo, m) : spd.restablecerPin(id, pin, m));
    ocupado = false;
    if (!r.ok) { err.general = mensajeError(r); return; }
    avisar({ desactivar: `${nombre} ya no puede entrar.`, reactivar: `${nombre} puede volver a entrar.`, rol: `Función cambiada: ${nombre} es ahora ${nombreRol(r.datos.rol).toLowerCase()}.`, pin: `PIN nuevo puesto a ${nombre}.` }[accion]);
    for (const a of r.datos.avisos ?? []) avisar(a, 'atencion');
    accion = null; await cargar(); alcambiar();
    // Quien se cambia su propia función deja de tener la anterior en el acto.
    if (id === yo) window.dispatchEvent(new CustomEvent('spd:estado'));
  }

  // ── Cambiar mi PIN ──
  let mio = $state(false); let p = $state({ actual: '', nuevo: '', nuevo2: '' }); let errMio = $state<Record<string, string>>({});
  export function abrirMiPin() { p = { actual: '', nuevo: '', nuevo2: '' }; errMio = {}; mio = true; }
  async function cambiarMio() {
    if (ocupado) return;
    errMio = {};
    if (!p.actual) errMio.actual = 'Escribe tu PIN actual.';
    if (!/^\d{4,8}$/.test(p.nuevo)) errMio.nuevo = 'El PIN son entre 4 y 8 cifras.'; else if (p.nuevo !== p.nuevo2) errMio.nuevo2 = 'Los dos PIN no coinciden.';
    if (Object.keys(errMio).length) return;
    ocupado = true;
    const r = await spd.cambiarMiPin(p.actual, p.nuevo);
    ocupado = false;
    if (!r.ok) { errMio[r.codigo === 'PIN_INCORRECTO' || r.codigo === 'USUARIO_BLOQUEADO' ? 'actual' : 'nuevo'] = mensajeError(r); return; }
    mio = false; avisar('Tu PIN se ha cambiado.');
  }
</script>

{#if errorCarga}<Aviso tipo="bloqueo" titulo="No se han podido cargar los usuarios">{errorCarga}</Aviso>
{:else if !filas}<Cargando />
{:else}
  <div class="scroll-x"><table class="tabla" data-prueba="usuarios">
    <thead><tr><th>Nombre</th><th>Iniciales</th><th>Función</th>{#if esTitular}<th></th>{/if}</tr></thead>
    <tbody>{#each filas as u (u.id)}
      <tr data-usuario={u.id}>
        <td class="negrita">{u.nombre}{#if u.activo === false} <span class="etiqueta">Desactivado el {fecha(u.bajaEn)}</span>{/if}{#if u.entraSolo} <span class="etiqueta">El programa se abre con esta cuenta</span>{/if}</td>
        <td>{u.iniciales}</td><td>{nombreRol(u.rol)}</td>
        {#if esTitular}<td class="derecha nowrap">
          {#if u.activo === false}<button class="btn mini" type="button" onclick={() => pedir('reactivar', u)}>Volver a activar</button>
          {:else}
            <button class="btn mini" type="button" onclick={() => pedir('rol', u)} aria-label="Cambiar la función de {u.nombre}">Función</button>
            {#if u.id !== yo}
              <button class="btn mini" type="button" onclick={() => pedir('pin', u)} aria-label="Poner un PIN nuevo a {u.nombre}">PIN nuevo</button>
              <button class="btn mini" type="button" onclick={() => pedir('desactivar', u)} aria-label="Desactivar a {u.nombre}">Desactivar</button>
            {/if}
          {/if}</td>{/if}
      </tr>{/each}</tbody>
  </table></div>
{/if}

<Dialogo abierto={!!accion} titulo={accion && sobre ? `${TITULO[accion]} ${sobre.nombre}` : ''} ancho={500} onclose={() => (accion = null)}>
  {#if accion === 'desactivar'}
    <p>No podrá entrar ni validar. No se borra: su nombre sigue en todo lo que hizo, y puedes volver a activarlo.</p>
    {#if sobre?.entraSolo}<Aviso tipo="atencion" titulo="El programa se abre con esta cuenta">Al desactivarla, pedirá elegir usuario al arrancar.</Aviso>{/if}
  {:else if accion === 'reactivar'}<p>Volverá a entrar con su función y el PIN que tenía.</p>
  {:else if accion === 'rol'}
    <Campo id="rol-nuevo" etiqueta="Función" tipo="seleccion" bind:valor={rolNuevo} opciones={ROLES.map(r => ({ valor: r, texto: nombreRol(r) }))} />
    {#if validara && !validaba}<Aviso tipo="atencion" titulo="Podrá validar blísteres">Sólo pueden validar los farmacéuticos. Comprueba que lo es.</Aviso>
    {:else if validaba && !validara}<Aviso tipo="info">Dejará de poder validar blísteres.</Aviso>{/if}
    {#if sobre?.id === yo && rolNuevo !== sobre?.rol}<Aviso tipo="atencion" titulo="Es tu propia cuenta">Dejarás de ser titular en este momento. Sólo otro titular podrá devolvértelo.</Aviso>{/if}
  {:else if accion === 'pin'}
    <p>Díselo en persona. Después puede cambiarlo con «Cambiar mi PIN».</p>
    <div class="cols-2">
      <Campo id="pin-nuevo" etiqueta="PIN nuevo (4 a 8 cifras)" tipo="contrasena" bind:valor={pin} error={err.pin} inputmode="numeric" maxlength={8} requerido />
      <Campo id="pin-nuevo2" etiqueta="Repite el PIN" tipo="contrasena" bind:valor={pin2} error={err.pin2} inputmode="numeric" maxlength={8} requerido />
    </div>
  {/if}
  {#if accion}<Campo id="motivo-usuario" etiqueta="Motivo" bind:valor={motivo} error={err.motivo} requerido onenter={aplicar} />{/if}
  {#if err.general}<Aviso tipo="bloqueo" titulo="No se ha cambiado nada">{err.general}</Aviso>{/if}
  {#snippet pie()}
    <button class="btn" type="button" onclick={() => (accion = null)}>Cancelar</button>
    <button class="btn {accion === 'desactivar' ? 'peligro' : 'principal'}" type="button" onclick={aplicar} disabled={ocupado || (accion === 'rol' && rolNuevo === sobre?.rol)} data-prueba="aplicar-usuario">{accion ? BOTON[accion] : ''}</button>
  {/snippet}
</Dialogo>

<Dialogo abierto={mio} titulo="Cambiar mi PIN" ancho={460} onclose={() => (mio = false)}>
  <Campo id="mi-pin-actual" etiqueta="PIN actual" tipo="contrasena" bind:valor={p.actual} error={errMio.actual} inputmode="numeric" maxlength={8} requerido autofocus />
  <div class="cols-2">
    <Campo id="mi-pin-nuevo" etiqueta="PIN nuevo (4 a 8 cifras)" tipo="contrasena" bind:valor={p.nuevo} error={errMio.nuevo} inputmode="numeric" maxlength={8} requerido />
    <Campo id="mi-pin-nuevo2" etiqueta="Repite el PIN nuevo" tipo="contrasena" bind:valor={p.nuevo2} error={errMio.nuevo2} inputmode="numeric" maxlength={8} requerido onenter={cambiarMio} />
  </div>
  {#snippet pie()}
    <button class="btn" type="button" onclick={() => (mio = false)}>Cancelar</button>
    <button class="btn principal" type="button" onclick={cambiarMio} disabled={ocupado} data-prueba="guardar-mi-pin">Cambiar mi PIN</button>
  {/snippet}
</Dialogo>
