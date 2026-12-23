<script lang="ts">
  import { untrack } from 'svelte';
  import { spd } from '../api.ts';
  import type { BlisterAfectadoDto, PacienteDto, TratamientoDto, SaludDatoDto, ContactoDto, CentroDto, EstadoConsentimientosDto, MomentoTomaDto, RolUsuario } from '../../servicios/api.ts';
  import { ir } from '../router.ts';
  import { constantes } from '../lib/dominio.ts';
  import Cargando from '../componentes/Cargando.svelte';
  import Aviso from '../componentes/Aviso.svelte';
  import Pestanas from '../componentes/Pestanas.svelte';
  import Icono from '../componentes/Icono.svelte';
  import Cobertura from '../componentes/Cobertura.svelte';
  import Ayuda from '../componentes/Ayuda.svelte';
  import NoEncontrado from './NoEncontrado.svelte';
  import ReactivarPaciente from './paciente/ReactivarPaciente.svelte';
  import { fecha } from '../lib/formato.ts';
  import Resumen from './paciente/Resumen.svelte';
  import Datos from './paciente/Datos.svelte';
  import Tratamientos from './paciente/Tratamientos.svelte';
  import FichaCajas from './FichaCajas.svelte';
  import FichaBlisteres from './FichaBlisteres.svelte';
  import FichaDocumentos from './FichaDocumentos.svelte';
  import FichaHistorial from './FichaHistorial.svelte';
  import { coberturaVista, edad, ESTADOS_PACIENTE, mensajeError, ROLES_PUEDE_VALIDAR } from '../componentes/util.ts';
  import { pautaTerminada, SALUD_TIPOS, sinCaja, sinPauta } from './paciente/constantes.ts';

  let { id, pestana, rol }: { id: number; pestana?: string; rol?: RolUsuario } = $props();

  let paciente = $state<PacienteDto | null>(null); let error = $state<string | null>(null); let sinConexion = $state(false);
  let salud = $state<SaludDatoDto[]>([]); let contactos = $state<ContactoDto[]>([]); let centros = $state<CentroDto[]>([]);
  let tratamientos = $state<TratamientoDto[] | null>(null); let consent = $state<EstadoConsentimientosDto | null>(null); let momentos = $state<MomentoTomaDto[]>([]);
  // Blísteres hechos que ya no coinciden con el tratamiento de hoy. `null`: no se ha podido comprobar (no es «ninguno»).
  let afectados = $state<BlisterAfectadoDto[] | null>([]);

  // Se puede pedir dos veces seguidas (firmar un documento y luego otro): sólo cuenta la última respuesta.
  let turno = 0;
  async function cargar() {
    const mio = ++turno;
    const [p, s, c, t, co, ce, m, af] = await Promise.all([spd.obtenerPaciente(id), spd.listarSalud(id), spd.listarContactos(id), spd.listarTratamientos(id), spd.estadoConsentimientos(id), spd.listarCentros(), spd.listarMomentos(), spd.blisteresAfectados(id)]);
    if (mio !== turno) return;
    if (!p.ok) { error = mensajeError(p); sinConexion = p.codigo === 'SIN_CONEXION'; return; }
    paciente = p.datos; error = null;
    if (s.ok) salud = s.datos; if (c.ok) contactos = c.datos; if (t.ok) tratamientos = t.datos; if (co.ok) consent = co.datos; if (ce.ok) centros = ce.datos; if (m.ok) momentos = m.datos; afectados = af.ok ? af.datos : null;
  }
  $effect(() => { void id; cargar(); });

  const PEST = ['resumen', 'datos', 'tratamiento', 'cajas', 'blisteres', 'documentos', 'historial'];
  let activa = $state(untrack(() => (PEST.includes(pestana ?? '') ? pestana! : 'resumen')));
  $effect(() => { const p = pestana && PEST.includes(pestana) ? pestana : 'resumen'; if (p !== untrack(() => activa)) activa = p; });
  $effect(() => { const destino = `#/pacientes/${id}` + (activa === 'resumen' ? '' : '/' + activa); if (location.hash !== destino) history.replaceState(null, '', destino); });
  const irA = (p: string) => (activa = p);
  // Quien no está activo se ve en cualquier pestaña: desde cuándo, por qué y cómo vuelve.
  let reactivando = $state(false);
  const tituloSituacion = $derived.by(() => {
    if (!paciente || paciente.estado === 'activo') return '';
    const d = paciente.estadoDesde ? fecha(paciente.estadoDesde) : null;
    if (paciente.estado === 'fallecido') return 'Consta como fallecido' + (d ? ` (anotado el ${d})` : '');
    return ESTADOS_PACIENTE[paciente.estado] + (d ? ` desde el ${d}` : '');
  });

  const alergias = $derived(salud.filter(s => s.vigente && s.tipo === 'alergia'));
  const otros = $derived(salud.filter(s => s.vigente && ['disfagia', 'insuficiencia_renal', 'insuficiencia_hepatica', 'embarazo_lactancia', 'intolerancia'].includes(s.tipo)));
  const cobertura = $derived.by(() => {
    const ts = (tratamientos ?? []).filter(t => !t.finalizadoEn && t.emblistable && t.coberturaDias != null);
    return ts.length ? Math.min(...ts.map(t => t.coberturaDias!)) : null;
  });
  const cob = $derived(coberturaVista(cobertura));
  const anios = $derived(edad(paciente?.fechaNacimiento));
  const centroDe = $derived(paciente?.centroId != null ? (centros.find(c => c.id === paciente!.centroId) ?? { nombre: 'Centro', tipo: 'otro' as const }) : null);
  // «¿Se puede preparar?» de un vistazo: lo mismo que enumera el Resumen («Qué hay que hacer»), contado.
  const pendientes = $derived.by(() => {
    const act = (tratamientos ?? []).filter(t => !t.finalizadoEn);
    let n = 0;
    if (consent && !consent.completo && consent.exigido) n++;
    if (!act.length) n++;
    n += afectados?.length ?? 1;
    n += act.filter(sinPauta).length + act.filter(pautaTerminada).length + act.filter(sinCaja).length;
    n += act.filter(t => t.emblistable && t.medicamento && t.medicamento.descripcionEstado !== 'confirmada').length;
    return n;
  });
  const contador = $derived((tratamientos ?? []).filter(t => !t.finalizadoEn).length);
</script>

{#if error && !sinConexion}
  <NoEncontrado mensaje={error} />
{:else if error}
  <Aviso tipo="bloqueo" titulo="No se ha podido abrir el paciente">{error}</Aviso><button class="btn" onclick={() => ir('pacientes')}>Volver a pacientes</button>
{:else if !paciente}<Cargando />
{:else}
  <div class="ficha-cab">
    <div class="fila" style="margin-bottom:.4rem"><button class="btn enlace" onclick={() => ir('pacientes')}><Icono n="atras" tam={16} />Pacientes</button></div>
    <div class="tarjeta">
      <div class="dato" style="flex:1; min-width:220px">
        <h1>{paciente.nombre} {paciente.apellido1} {paciente.apellido2 ?? ''}</h1>
        <span class="suave">{anios != null ? anios + ' años' : 'Edad no indicada'}{paciente.planta ? ' · Planta ' + paciente.planta : ''}{paciente.habitacion ? ' · Hab. ' + paciente.habitacion : ''}
          {#if centroDe}<span class="etiqueta info" title={centroDe.nombre}>{constantes().etiquetaTipoCentro[centroDe.tipo]} · {centroDe.nombre}</span>{:else}<span class="etiqueta">Individual</span>{/if}
          {#if paciente.estado !== 'activo'} <span class="etiqueta atencion">{ESTADOS_PACIENTE[paciente.estado]}</span>{/if}</span>
      </div>
      <div class="dato"><span class="rotulo">Alergias</span>
        {#if alergias.length}<div class="etiquetas">{#each alergias as a (a.id)}<span class="etiqueta alergia"><Icono n="alerta" tam={13} /> {a.descripcion}{a.atcPrefijo ? ` (grupo ATC ${a.atcPrefijo})` : ''}</span>{/each}</div>
        {:else}<span class="suave">Ninguna registrada</span>{/if}
        {#if otros.length}<div class="etiquetas" style="margin-top:.2rem">{#each otros as o (o.id)}<span class="etiqueta atencion">{SALUD_TIPOS[o.tipo]}: {o.descripcion}</span>{/each}</div>{/if}
      </div>
      <div class="dato"><span class="rotulo">Consentimiento <Ayuda titulo="Consentimiento">Los documentos del servicio que el paciente (o quien le representa) tiene que tener firmados. Si la farmacia los exige y falta alguno, no se puede validar ningún blíster. Se gestionan en la pestaña Documentos.</Ayuda></span>
        {#if !consent}<span class="suave">…</span>{:else if consent.completo}<span class="etiqueta ok"><Icono n="ok" tam={13} /> Completo</span>{:else if !consent.exigido}<span class="etiqueta info" title="La farmacia no exige los consentimientos para validar">Pendientes (no exigidos)</span>{:else}<span class="etiqueta atencion"><Icono n="alerta" tam={13} /> Faltan documentos</span>{/if}</div>
      <div class="dato"><span class="rotulo">Para preparar</span>
        {#if !tratamientos || !consent}<span class="suave">…</span>
        {:else if paciente.estado !== 'activo'}<span class="etiqueta atencion"><Icono n="alerta" tam={13} /> {ESTADOS_PACIENTE[paciente.estado]}</span>
        {:else if pendientes}<button class="etiqueta atencion etiqueta-boton" type="button" onclick={() => irA('resumen')} data-prueba="pendientes-ficha"><Icono n="alerta" tam={13} /> {pendientes} {pendientes === 1 ? 'cosa pendiente' : 'cosas pendientes'}</button>
        {:else}<span class="etiqueta ok"><Icono n="ok" tam={13} /> Sin pendientes</span>{/if}</div>
      <div class="dato"><span class="rotulo">Cobertura <Ayuda titulo="Cobertura">Días que cubren las cajas registradas con la pauta actual. Se cuenta el medicamento que antes se acaba: si uno no tiene cajas, sale «Sin cobertura».</Ayuda></span><Cobertura dias={cobertura} /></div>
    </div>
  </div>

  {#if paciente.estado !== 'activo'}
    <div data-prueba="aviso-situacion"><Aviso tipo="atencion" titulo={tituloSituacion}>{#if paciente.motivoEstado}<strong>Motivo:</strong> {paciente.motivoEstado.replace(/\.+$/, '')}.{' '}{/if}Ahora no se le preparan blísteres.
      <button class="btn enlace" type="button" onclick={() => (reactivando = true)}>{paciente.estado === 'fallecido' ? 'Se marcó por error' : 'Volver a activar'}</button></Aviso></div>
  {/if}
  <ReactivarPaciente {paciente} bind:abierto={reactivando} alcambiar={cargar} />

  <div style="margin-top:1rem">
    <Pestanas bind:activa pestanas={[
      { id: 'resumen', etiqueta: 'Resumen' }, { id: 'datos', etiqueta: 'Datos' }, { id: 'tratamiento', etiqueta: 'Tratamiento', contador },
      { id: 'cajas', etiqueta: 'Cajas' }, { id: 'blisteres', etiqueta: 'Blísteres' }, { id: 'documentos', etiqueta: 'Documentos' }, { id: 'historial', etiqueta: 'Historial' }]} />
    <div role="tabpanel" id="panel-{activa}" aria-labelledby="pest-{activa}">
      {#if activa === 'resumen'}<Resumen {paciente} tratamientos={tratamientos ?? []} {consent} {contactos} {momentos} {centros} {afectados} {irA} puedeRevisar={!!rol && ROLES_PUEDE_VALIDAR.includes(rol)} alcambiar={cargar} />
      {:else if activa === 'datos'}<Datos {paciente} {centros} {salud} {contactos} alcambiar={cargar} />
      {:else if activa === 'tratamiento'}<Tratamientos pacienteId={id} {tratamientos} {momentos} alcambiar={cargar} {irA} />
      {:else if activa === 'cajas'}<FichaCajas pacienteId={id} alcambiar={cargar} />
      {:else if activa === 'blisteres'}<FichaBlisteres pacienteId={id} alcambiar={cargar} />
      {:else if activa === 'documentos'}<FichaDocumentos pacienteId={id} alcambiar={cargar} />
      {:else if activa === 'historial'}<FichaHistorial pacienteId={id} />{/if}
    </div>
  </div>
{/if}
