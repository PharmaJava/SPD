<script lang="ts">
  /**
   * Registrar la entrega del SPD: quién lo recoge (el propio paciente, un contacto autorizado u otra persona), su DNI/NIE,
   * la relación con el paciente y, si quiere, su firma. Si no es el paciente ni un autorizado, el programa avisa y hay que
   * confirmarlo (queda anotado).
   */
  import { spd, datos as datosDe } from '../../api.ts';
  import type { Ajustes, ComprobacionEntrega, ContactoDto, EntregaEntrada, PreparacionDto } from '../../../servicios/api.ts';
  import '../../estilos/u2.css';
  import Modal from './Modal.svelte';
  import Nota from './Nota.svelte';
  import QuienRecoge from './QuienRecoge.svelte';
  import type { DatosRecoge } from './tipos.ts';
  import { corto, mensaje } from './util.ts';

  let { abierto = $bindable(false), preparacion, pacienteNombre, ajustes = null, onEntregada }: {
    abierto?: boolean; preparacion: PreparacionDto; pacienteNombre: string; ajustes?: Ajustes | null; onEntregada: (p: PreparacionDto) => void;
  } = $props();

  const vacio = (): DatosRecoge => ({ quien: 'paciente', nombre: pacienteNombre, relacion: 'paciente', documento: '', extranjero: false, firma: null });
  let contactos = $state<ContactoDto[]>([]);
  let recoge = $state<DatosRecoge>(vacio());
  let observaciones = $state(''); let error = $state(''); let codigo = $state(''); let guardando = $state(false);
  /** Aviso de «no es el paciente ni un autorizado» pendiente de confirmar. */
  let pideConfirmar = $state('');

  // Antes de pedir ningún dato se vuelve a mirar si el blíster se puede entregar (la pantalla puede llevar horas abierta).
  let comprobacion = $state<ComprobacionEntrega | null>(null);
  $effect(() => {
    if (!abierto) return;
    comprobacion = null;
    spd.comprobarEntrega(preparacion.id).then(r => { if (r.ok) comprobacion = r.datos; else error = r.error; });
  });
  $effect(() => {
    if (!abierto) return;
    recoge = vacio(); observaciones = ''; error = ''; codigo = ''; pideConfirmar = '';
    datosDe(spd.listarContactos(preparacion.pacienteId))
      .then(c => { contactos = c.filter(x => x.autorizadoRecoger || x.tipo === 'representante_legal'); })
      .catch(e => { error = mensaje(e); });
  });
  // Cambiar lo escrito invalida una confirmación anterior.
  $effect(() => { void recoge.nombre; void recoge.documento; void recoge.quien; void recoge.relacion; pideConfirmar = ''; });

  function entrada(confirmar: boolean): EntregaEntrada {
    const q = recoge.quien;
    return {
      entregadoA: recoge.nombre.trim(),
      contactoId: typeof q === 'number' ? q : undefined,
      relacion: recoge.relacion || undefined,
      documento: recoge.documento.trim() || undefined,
      documentoExtranjero: recoge.extranjero || undefined,
      firmaPng: recoge.firma ?? undefined,
      confirmarNoAutorizado: confirmar || undefined,
      observaciones: observaciones.trim() || undefined,
    };
  }
  async function registrar(confirmar = false) {
    guardando = true; error = ''; codigo = '';
    const r = await spd.registrarEntrega(preparacion.id, entrada(confirmar));
    guardando = false;
    if (!r.ok) {
      if (r.codigo === 'RECOGE_NO_AUTORIZADO') { pideConfirmar = r.error; return; }
      error = r.error; codigo = r.codigo ?? ''; return;
    }
    abierto = false; onEntregada(r.datos);
  }
</script>

<Modal titulo="Registrar la entrega" bind:abierto>
  <p>Blíster <strong>{corto(preparacion.idPublico)}</strong> de {pacienteNombre}.</p>
  {#if !comprobacion}{#if error}<Nota gravedad="bloqueo">{error}</Nota>{:else}<div class="cargando-linea">Comprobando que el blíster se puede entregar…</div>{/if}
  {:else if !comprobacion.entregable}
    <Nota gravedad="bloqueo" id="entrega-impedida"><strong>Este blíster no se puede entregar.</strong>
      <ul class="margen-s">{#each comprobacion.impedimentos as i (i.codigo + i.texto)}<li>{i.texto}</li>{/each}</ul>{comprobacion.queHacer}</Nota>
  {:else}
  <QuienRecoge bind:datos={recoge} {pacienteNombre} {contactos} {ajustes} errorCodigo={codigo} errorTexto={error} />
  <div class="campo"><label for="obs-entrega">Observaciones (prospectos entregados, explicaciones dadas…)</label><textarea id="obs-entrega" bind:value={observaciones}></textarea></div>
  {#if pideConfirmar}
    <Nota gravedad="atencion" id="aviso-no-autorizado"><strong>Quien recoge no es el paciente ni figura como autorizado.</strong> {pideConfirmar}
      Si lo has comprobado, confírmalo: la entrega quedará anotada como «no autorizada».</Nota>
  {:else if error}<Nota gravedad="bloqueo">{error}</Nota>{/if}
  {/if}
  {#snippet pie()}
    <button class="btn" type="button" onclick={() => (abierto = false)}>Cancelar</button>
    {#if pideConfirmar}
      <button class="btn principal" type="button" onclick={() => registrar(true)} disabled={guardando} data-prueba="confirmar-no-autorizado">Entregar igualmente</button>
    {:else}
      <button class="btn principal" type="button" onclick={() => registrar(false)} disabled={guardando || !comprobacion?.entregable || !recoge.nombre.trim()} data-prueba="confirmar-entrega">Registrar la entrega</button>
    {/if}
  {/snippet}
</Modal>
