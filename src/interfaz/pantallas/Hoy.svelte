<script lang="ts">
  /**
   * Hoy: qué hay que hacer y por quién empezar. Orden de la pantalla: lo que impide trabajar → a quién le toca blíster →
   * los que están a medias → el resto de avisos, juntos por tipo.
   */
  import { spd } from '../api.ts';
  import type { BlisterAfectadoDto, LlenadoEnCurso, PanelHoy, PedidoSemanal, PreparacionDto, TareaHoy } from '../../servicios/api.ts';
  import { ir } from '../router.ts';
  import { fecha, fechaLarga } from '../lib/formato.ts';
  import Cargando from '../componentes/Cargando.svelte';
  import Icono from '../componentes/Icono.svelte';
  import Aviso from '../componentes/Aviso.svelte';
  import BlisteresAfectados from '../componentes/BlisteresAfectados.svelte';
  import { mensajeError } from '../componentes/util.ts';
  import { aplicarEstado } from '../lib/reglas-avisos.ts';
  import { estadoAvisos, mostrarQuitados, sacarAviso, sacarVistos, verAviso } from '../lib/avisos.ts';
  import { dejarPaso } from './preparacion/util.ts';
  import Agenda from './hoy/Agenda.svelte';
  import EnCurso from './hoy/EnCurso.svelte';
  import { agruparAvisos, esGrupo, type AvisoHoy } from './hoy/grupos.ts';

  let panel = $state<PanelHoy | null>(null); let error = $state<string | null>(null);
  // Blísteres a medias (borrador, preparado o validado sin entregar): lo que ya devuelve listarPreparaciones.
  let enCurso = $state<PreparacionDto[] | null>(null); let errorCurso = $state<string | null>(null);
  let llenados = $state<LlenadoEnCurso[]>([]);
  async function cargar() {
    const [r, p, l] = await Promise.all([spd.panelHoy(), spd.listarPreparaciones({ estado: 'todas' }), spd.listarLlenados()]);
    if (l.ok) llenados = l.datos; else errorCurso = mensajeError(l);
    if (r.ok) panel = r.datos; else error = mensajeError(r);
    if (p.ok) enCurso = p.datos.filter(x => x.estado === 'borrador' || x.estado === 'preparado' || x.estado === 'validado');
    else errorCurso = mensajeError(p);
  }
  $effect(() => { cargar(); });
  // Blísteres ya hechos que no coinciden con el tratamiento de hoy: lo primero de la pantalla. `null`: no se ha podido comprobar.
  let afectados = $state<BlisterAfectadoDto[] | null>([]);
  $effect(() => { spd.blisteresAfectados().then(r => { afectados = r.ok ? r.datos : null; }); });
  // «Qué cajas pedir»: un resumen y el enlace a la lista. Si falla, se dice (no se da por hecho que no falta nada).
  let pedido = $state<PedidoSemanal | null>(null); let errorPedido = $state<string | null>(null);
  $effect(() => { spd.necesidadesPedido().then(r => { if (r.ok) pedido = r.datos; else errorPedido = mensajeError(r); }); });
  const cajasPedido = $derived(pedido ? pedido.medicamentos.reduce((s, l) => s + (l.cajasAprox ?? 0), 0) : 0);
  const sinTamano = $derived(pedido ? pedido.medicamentos.some(l => l.cajasAprox == null) : false);

  // Destino de cada tarea: la acción del servicio manda; si no, el tipo.
  function destino(t: TareaHoy): { texto: string; ruta: string; prep?: PreparacionDto } {
    // Blíster a medias: se abre ESE blíster (por su identificador en el texto) en el paso que toca.
    if (t.tipo?.startsWith('preparacion_') && t.pacienteId) {
      const prep = enCurso?.find(p => p.pacienteId === t.pacienteId && t.texto.includes(p.idPublico.slice(0, 8)));
      const texto = t.tipo === 'preparacion_borrador' ? 'Seguir llenando' : t.tipo === 'preparacion_preparada' ? 'Validar' : t.tipo === 'preparacion_validada' ? 'Entregar' : 'Abrir blíster';
      return prep ? { texto, ruta: `preparar/${t.pacienteId}`, prep } : { texto: 'Ver blísteres', ruta: `pacientes/${t.pacienteId}/blisteres` };
    }
    const a = (t.accion ?? t.tipo ?? '').toLowerCase();
    if (/carpeta/.test(a)) return { texto: 'Elegir carpeta', ruta: 'ajustes/copias' };
    if (/copia/.test(a)) return { texto: 'Hacer copia', ruta: 'ajustes/copias' };
    if (/prepar/.test(a) && t.pacienteId) return { texto: 'Preparar', ruta: `preparar/${t.pacienteId}` };
    if (/prepar/.test(a)) return { texto: 'Ir a preparar', ruta: 'preparar' };
    if (/caja|envase|caduc|cobertura|unidades|alerta|calidad/.test(a)) return t.pacienteId ? { texto: 'Ver cajas', ruta: `cajas/${t.pacienteId}` } : { texto: 'Ver cajas', ruta: 'cajas' };
    if (/ficha|medicamento|aspecto|descripci/.test(a)) return { texto: 'Completar ficha', ruta: 'medicamentos' };
    if (/consent|document|paciente|revis/.test(a) && t.pacienteId) return { texto: 'Abrir paciente', ruta: `pacientes/${t.pacienteId}` };
    return t.pacienteId ? { texto: 'Abrir paciente', ruta: `pacientes/${t.pacienteId}` } : { texto: 'Ver', ruta: 'pacientes' };
  }
  // Avisos que se pueden marcar como vistos o quitar. Los de seguridad (bloqueos, caducidad, alerta de calidad…) NUNCA: siempre salen.
  const estado = $derived(panel ? aplicarEstado(panel.tareas, $estadoAvisos) : { visibles: [], ocultos: 0 });
  // Un blíster a medias ya está en «A medias», con su botón: no se repite como aviso (salvo que esa lista no haya cargado).
  const avisos = $derived(estado.visibles.filter(t => !(enCurso && t.tipo.startsWith('preparacion_'))));
  const hayVistos = $derived(avisos.some(t => t.visto));
  // Lo que impide trabajar a todos (copias, cajas caducadas, alertas) va arriba; lo de un paciente concreto sin firmar, abajo con los demás.
  const urgente = (t: AvisoHoy) => t.gravedad === 'bloqueo' && t.tipo !== 'sin_consentimiento';
  const arriba = $derived(agruparAvisos(avisos.filter(urgente)));
  const abajo = $derived(agruparAvisos(avisos.filter(t => !urgente(t))));
  const ICONO = { bloqueo: 'bloqueo', atencion: 'alerta', info: 'info' } as const;
  const ROTULO = { bloqueo: 'Bloquea', atencion: 'Atención', info: 'Aviso' } as const;
  let abiertos = $state<string[]>([]);
  const alternar = (k: string) => { abiertos = abiertos.includes(k) ? abiertos.filter(x => x !== k) : [...abiertos, k]; };

  function abrirPreparacion(p: PreparacionDto) { dejarPaso('spd.abrirPreparacion', String(p.id)); ir(`preparar/${p.pacienteId}`); }

  // Primeros pasos: sólo con lo que se sabe de verdad (carpeta y copia, pacientes); el resto se enseña como camino.
  const primeros = $derived(panel ? [
    { hecho: !!panel.copias.carpeta && !!panel.copias.ultima, texto: 'Elige la carpeta de copias de seguridad y haz la primera copia', ruta: 'ajustes/copias', boton: 'Ir a copias' },
    { hecho: false, texto: 'Da de alta los medicamentos que vas a emblistar y confirma su aspecto', ruta: 'medicamentos', boton: 'Ir a medicamentos' },
    { hecho: panel.cifras.pacientesActivos > 0, texto: 'Añade el primer paciente, con su tratamiento y su pauta', ruta: 'pacientes', boton: 'Ir a pacientes' },
    { hecho: false, texto: 'Registra sus cajas (lote y caducidad) y prepara su primer blíster', ruta: 'cajas', boton: 'Ir a cajas' },
  ] : []);
</script>

{#snippet avisoSuelto(t: AvisoHoy)}
  {@const d = destino(t)}
  <div class="tarea {t.gravedad}" class:visto={t.visto} data-prueba="aviso-hoy">
    <span class="tarea-icono"><Icono n={ICONO[t.gravedad]} tam={18} /><span class="solo-lectores">{ROTULO[t.gravedad]}:</span></span>
    <div class="txt">{t.texto}{#if t.visto} <span class="suave pequeno">(visto)</span>{/if}</div>
    <div class="acciones-aviso">
      {#if !t.protegido}
        {#if !t.visto}<button class="btn enlace pequeno" type="button" onclick={() => verAviso(t)} data-prueba="aviso-visto" aria-label="Marcar como visto: {t.texto}">Marcar como visto</button>{/if}
        <button class="btn enlace pequeno" type="button" onclick={() => sacarAviso(t)} data-prueba="aviso-quitar" aria-label="Quitar este aviso: {t.texto}">Quitar</button>
      {/if}
      {#if t.tipo === 'alerta_calidad'}<button class="btn mini" onclick={() => ir('blisteres/lote')} data-prueba="hoy-buscar-lote" aria-label="Buscar por lote: {t.texto}">Buscar por lote</button>{/if}
      <button class="btn mini" onclick={() => (d.prep ? abrirPreparacion(d.prep) : ir(d.ruta))} aria-label="{d.texto}: {t.texto}">{d.texto}</button>
    </div>
  </div>
{/snippet}
{#snippet listaAvisos(l: ReturnType<typeof agruparAvisos>)}
  {#each l as x, i (esGrupo(x) ? 'g' + x.gravedad + x.tipo : i + x.gravedad + x.texto)}
    {#if esGrupo(x)}
      {@const k = x.gravedad + x.tipo}
      <div class="tarea grupo {x.gravedad}" data-prueba="grupo-avisos">
        <span class="tarea-icono"><Icono n={ICONO[x.gravedad]} tam={18} /><span class="solo-lectores">{ROTULO[x.gravedad]}:</span></span>
        <div class="txt"><strong>{x.titulo}</strong> <span class="suave">{x.explicacion}</span></div>
        <button class="btn mini" type="button" onclick={() => alternar(k)} aria-expanded={abiertos.includes(k)}>{abiertos.includes(k) ? 'Ocultar' : 'Ver cuáles'}</button>
      </div>
      {#if abiertos.includes(k)}<div class="tareas-grupo">{#each x.avisos as t (t.texto)}{@render avisoSuelto(t)}{/each}</div>{/if}
    {:else}{@render avisoSuelto(x)}{/if}
  {/each}
{/snippet}

<div class="cabecera-pagina">
  <div><h1>Hoy</h1><p class="suave sin-margen">{panel ? fechaLarga(panel.fecha) : ''}</p></div>
  <span class="espacio"></span>
  <div class="fila">
    <a class="btn" href="#/cajas"><Icono n="cajas" tam={18} />Entrada de cajas</a>
    <a class="btn principal" href="#/preparar"><Icono n="preparar" tam={18} />Preparar un blíster</a>
  </div>
</div>

{#if error}<Aviso tipo="bloqueo" titulo="No se ha podido cargar">{error}</Aviso>
  <button class="btn" type="button" onclick={() => { error = null; cargar(); }}>Reintentar</button>
{:else if !panel}<Cargando />
{:else}
  {#if afectados === null}<Aviso tipo="atencion" titulo="Sin comprobar">No se ha podido comprobar si los blísteres ya hechos coinciden con los tratamientos de hoy. Vuelve a abrir esta pantalla.</Aviso>
  {:else if afectados.length}
    <section class="seccion apilado" aria-label="Blísteres que ya no coinciden con el tratamiento" data-prueba="hoy-afectados">
      <BlisteresAfectados lista={afectados} conPaciente>{#snippet acciones(b)}<button class="btn" type="button" onclick={() => ir(`pacientes/${b.pacienteId}/blisteres`)}>Resolver</button>{/snippet}</BlisteresAfectados>
    </section>
  {/if}
  {#if arriba.length}<section class="seccion" aria-label="Hay que resolver ya" data-prueba="resumen-hoy">{@render listaAvisos(arriba)}</section>{/if}

  {#if panel.cifras.pacientesActivos === 0}
    <section class="tarjeta seccion primeros-pasos" aria-labelledby="t-primeros" data-prueba="primeros-pasos">
      <h2 id="t-primeros"><Icono n="info" />Primeros pasos</h2>
      <p class="suave sin-margen">Todavía no hay pacientes. Este es el camino para preparar el primer blíster:</p>
      <ol class="pasos-lista">
        {#each primeros as p, i (p.texto)}
          <li class:hecho={p.hecho}>
            <span class="num" aria-hidden="true">{#if p.hecho}<Icono n="check" tam={16} />{:else}{i + 1}{/if}</span>
            <span class="txt">{p.texto}{#if p.hecho}<span class="solo-lectores"> (hecho)</span>{/if}</span>
            {#if !p.hecho}<a class="btn mini" href="#/{p.ruta}">{p.boton}</a>{:else}<span class="etiqueta ok"><Icono n="check" tam={13} /> Hecho</span>{/if}
          </li>
        {/each}
      </ol>
    </section>
  {/if}

  {#if panel.cifras.pacientesActivos > 0 || enCurso?.length}
    <div class="hoy-cols">
      <Agenda filas={panel.agenda} />
      <aside class="hoy-lado">
        <section class="tarjeta" aria-labelledby="t-curso">
          <h2 id="t-curso">A medias</h2>
          {#if errorCurso}<Aviso tipo="atencion" titulo="No se han podido cargar los blísteres a medias">{errorCurso}</Aviso>
          {:else if !enCurso}<Cargando />
          {:else}<EnCurso preparaciones={enCurso} {llenados} abrir={abrirPreparacion} seguir={(l) => { dejarPaso('spd.abrirLlenado', String(l.id)); ir('preparar'); }} />{/if}
        </section>
        <section class="tarjeta" aria-labelledby="t-pedido" data-prueba="resumen-pedido">
          <h2 id="t-pedido">Qué cajas pedir</h2>
          {#if errorPedido}<p class="sin-margen">No se ha podido calcular: {errorPedido}</p>
          {:else if !pedido}<p class="suave sin-margen">Calculando…</p>
          {:else}
            <p class="sin-margen">
              {#if pedido.medicamentos.length}{pedido.medicamentos.length === 1 ? 'Falta' : 'Faltan'} <strong>{pedido.medicamentos.length} {pedido.medicamentos.length === 1 ? 'medicamento' : 'medicamentos'}</strong>{cajasPedido ? (cajasPedido === 1 ? ', 1 caja' : `, unas ${cajasPedido} cajas`) : ''}{sinTamano ? ' (de alguno no se sabe el tamaño de la caja)' : ''}, para los próximos {pedido.dias} días (hasta el {fecha(pedido.hasta)}).
              {:else}No falta nada para los próximos {pedido.dias} días con las pautas y las cajas registradas.{/if}
              {#if pedido.revisarAMano.length} <span class="etiqueta info">{pedido.revisarAMano.length} para revisar a mano</span>{/if}
            </p>
          {/if}
          <a class="btn enlace" href="#/pedido" data-prueba="ir-pedido">Ver la lista<Icono n="flecha" tam={16} /></a>
        </section>
      </aside>
    </div>
  {/if}

  {#if abajo.length}
    <section class="seccion" aria-labelledby="t-revisar">
      <h2 id="t-revisar">Conviene revisar</h2>
      {@render listaAvisos(abajo)}
    </section>
  {/if}
  {#if hayVistos || estado.ocultos}
    <div class="fila margen-s suave" data-prueba="avisos-quitados">
      {#if hayVistos}<button class="btn mini" type="button" onclick={() => sacarVistos(estado.visibles)} data-prueba="quitar-vistos">Quitar todos los vistos</button>{/if}
      {#if estado.ocultos}<span>{estado.ocultos} {estado.ocultos === 1 ? 'aviso quitado' : 'avisos quitados'}.</span> <button class="btn mini" type="button" onclick={mostrarQuitados} data-prueba="mostrar-quitados">Mostrar de nuevo</button>{/if}
    </div>
  {/if}
  <nav class="cifras-linea cifras" aria-label="La farmacia en cifras">
    <a href="#/pacientes"><strong>{panel.cifras.pacientesActivos}</strong> {panel.cifras.pacientesActivos === 1 ? 'paciente activo' : 'pacientes activos'}</a>
    <a href="#/cajas"><strong>{panel.cifras.cajasQueCaducan}</strong> {panel.cifras.cajasQueCaducan === 1 ? 'caja caducada o a punto' : 'cajas caducadas o a punto'}</a>
    <a href="#/medicamentos"><strong>{panel.cifras.fichasIncompletas}</strong> {panel.cifras.fichasIncompletas === 1 ? 'ficha de medicamento por completar' : 'fichas de medicamento por completar'}</a>
  </nav>
{/if}
