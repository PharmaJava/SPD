<script lang="ts">
  import { spd } from '../api.ts';
  import type { PanelHoy, PedidoSemanal, PreparacionDto, TareaHoy } from '../../servicios/api.ts';
  import { ir } from '../router.ts';
  import { fecha, fechaLarga } from '../lib/formato.ts';
  import Cargando from '../componentes/Cargando.svelte';
  import Icono from '../componentes/Icono.svelte';
  import Aviso from '../componentes/Aviso.svelte';
  import { mensajeError } from '../componentes/util.ts';
  import { aplicarEstado } from '../lib/reglas-avisos.ts';
  import { estadoAvisos, mostrarQuitados, sacarAviso, sacarVistos, verAviso } from '../lib/avisos.ts';
  import { corto, dejarPaso } from './preparacion/util.ts';

  let panel = $state<PanelHoy | null>(null); let error = $state<string | null>(null);
  // Blísteres a medias (borrador, preparado o validado sin entregar): lo que ya devuelve listarPreparaciones.
  let enCurso = $state<PreparacionDto[] | null>(null); let errorCurso = $state<string | null>(null);
  async function cargar() {
    const [r, p] = await Promise.all([spd.panelHoy(), spd.listarPreparaciones({ estado: 'todas' })]);
    if (r.ok) panel = r.datos; else error = mensajeError(r);
    if (p.ok) enCurso = p.datos.filter(x => x.estado === 'borrador' || x.estado === 'preparado' || x.estado === 'validado');
    else errorCurso = mensajeError(p);
  }
  $effect(() => { cargar(); });
  // «Qué cajas pedir»: un resumen y el enlace a la lista. Si falla, se dice (no se da por hecho que no falta nada).
  let pedido = $state<PedidoSemanal | null>(null); let errorPedido = $state<string | null>(null);
  $effect(() => { spd.necesidadesPedido().then(r => { if (r.ok) pedido = r.datos; else errorPedido = mensajeError(r); }); });
  const cajasPedido = $derived(pedido ? pedido.medicamentos.reduce((s, l) => s + (l.cajasAprox ?? 0), 0) : 0);
  const sinTamano = $derived(pedido ? pedido.medicamentos.some(l => l.cajasAprox == null) : false);

  const GRUPOS = [
    { g: 'bloqueo', titulo: 'Hay que resolver ya', icono: 'bloqueo', rot: 'Bloquea' },
    { g: 'atencion', titulo: 'Conviene revisar', icono: 'alerta', rot: 'Atención' },
    { g: 'info', titulo: 'Para tener en cuenta', icono: 'info', rot: 'Aviso' },
  ] as const;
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
  const hayVistos = $derived(estado.visibles.some(t => t.visto));
  const cuantos = (g: string) => estado.visibles.filter(t => t.gravedad === g).length;

  // Cifras: cada una con icono y un estado en texto (nunca sólo el color).
  type Tono = 'neutro' | 'ok' | 'atencion' | 'bloqueo';
  const cifras = $derived(panel ? [
    { v: panel.cifras.pacientesActivos, t: 'Pacientes activos', ruta: 'pacientes', icono: 'pacientes', tono: 'neutro' as Tono, estado: '' },
    { v: panel.cifras.preparacionesPendientes, t: 'Preparaciones pendientes', ruta: 'preparar', icono: 'preparar',
      tono: (panel.cifras.preparacionesPendientes > 0 ? 'atencion' : 'ok') as Tono, estado: panel.cifras.preparacionesPendientes > 0 ? 'Por hacer' : 'Al día' },
    { v: panel.cifras.cajasQueCaducan, t: 'Cajas que caducan pronto', ruta: 'cajas', icono: 'calendario',
      tono: (panel.cifras.cajasQueCaducan > 0 ? 'atencion' : 'ok') as Tono, estado: panel.cifras.cajasQueCaducan > 0 ? 'Revisar' : 'Ninguna' },
    { v: panel.cifras.pacientesSinCobertura, t: 'Pacientes sin cobertura', ruta: 'pacientes', icono: 'cajas',
      // Con 0 no se afirma «todos cubiertos»: la cobertura de cada paciente se mira en su ficha (no se pinta de verde lo que no se ha comprobado aquí).
      tono: (panel.cifras.pacientesSinCobertura > 0 ? 'bloqueo' : 'neutro') as Tono, estado: panel.cifras.pacientesSinCobertura > 0 ? 'Faltan cajas' : '' },
    { v: panel.cifras.fichasIncompletas, t: 'Fichas de medicamento por completar', ruta: 'medicamentos', icono: 'medicamentos',
      tono: (panel.cifras.fichasIncompletas > 0 ? 'atencion' : 'ok') as Tono, estado: panel.cifras.fichasIncompletas > 0 ? 'Completar' : 'Completas' },
  ] : []);
  const ICONO_TONO: Record<Tono, string> = { neutro: '', ok: 'ok', atencion: 'alerta', bloqueo: 'bloqueo' };

  // Tablero de blísteres en curso: del llenado a la entrega.
  const COLUMNAS = [
    { estado: 'borrador', titulo: 'Por terminar de llenar', icono: 'preparar', accion: 'Seguir llenando', vacio: 'Ningún blíster a medio llenar.' },
    { estado: 'preparado', titulo: 'Por validar', icono: 'lupa_ok', accion: 'Validar', vacio: 'Nada esperando validación.' },
    { estado: 'validado', titulo: 'Listos para entregar', icono: 'entrega', accion: 'Entregar', vacio: 'Nada pendiente de entregar.' },
  ] as const;
  function abrirPreparacion(p: PreparacionDto) { dejarPaso('spd.abrirPreparacion', String(p.id)); ir(`preparar/${p.pacienteId}`); }

  // Primeros pasos: sólo con lo que se sabe de verdad (carpeta y copia, pacientes); el resto se enseña como camino.
  const primeros = $derived(panel ? [
    { hecho: !!panel.copias.carpeta && !!panel.copias.ultima, texto: 'Elige la carpeta de copias de seguridad y haz la primera copia', ruta: 'ajustes/copias', boton: 'Ir a copias' },
    { hecho: false, texto: 'Da de alta los medicamentos que vas a emblistar y confirma su aspecto', ruta: 'medicamentos', boton: 'Ir a medicamentos' },
    { hecho: panel.cifras.pacientesActivos > 0, texto: 'Añade el primer paciente, con su tratamiento y su pauta', ruta: 'pacientes', boton: 'Ir a pacientes' },
    { hecho: false, texto: 'Registra sus cajas (lote y caducidad) y prepara su primer blíster', ruta: 'cajas', boton: 'Ir a cajas' },
  ] : []);
</script>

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
  {#if estado.visibles.length}
    <!-- Resumen de una línea: lo primero que se lee al llegar. -->
    <div class="resumen-hoy" role="status" data-prueba="resumen-hoy">
      {#if cuantos('bloqueo')}<span class="etiqueta bloqueo"><Icono n="bloqueo" tam={14} /> {cuantos('bloqueo')} {cuantos('bloqueo') === 1 ? 'bloqueo' : 'bloqueos'}</span>{/if}
      {#if cuantos('atencion')}<span class="etiqueta atencion"><Icono n="alerta" tam={14} /> {cuantos('atencion')} para revisar</span>{/if}
      {#if cuantos('info')}<span class="etiqueta info"><Icono n="info" tam={14} /> {cuantos('info')} {cuantos('info') === 1 ? 'aviso' : 'avisos'}</span>{/if}
      <span class="suave pequeno">{cuantos('bloqueo') ? 'Empieza por lo marcado en rojo: impide preparar o validar.' : 'Ningún aviso en rojo.'}</span>
    </div>
  {/if}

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

  <div class="cifras">
    {#each cifras as c (c.t)}
      <button class="tarjeta cifra tono-{c.tono}" class:alerta={c.tono === 'atencion' || c.tono === 'bloqueo'} onclick={() => ir(c.ruta)}>
        <span class="cifra-icono" aria-hidden="true"><Icono n={c.icono} tam={20} /></span>
        <span class="valor">{c.v}</span><span class="rotulo">{c.t}</span>
        {#if c.estado}<span class="cifra-estado">{#if ICONO_TONO[c.tono]}<Icono n={ICONO_TONO[c.tono]} tam={14} />{/if}{c.estado}</span>{/if}
      </button>
    {/each}
  </div>

  {#if panel.cifras.pacientesActivos > 0}
    <section class="tarjeta seccion" aria-labelledby="t-pedido" data-prueba="resumen-pedido">
      <div class="fila"><h2 id="t-pedido" class="sin-margen"><Icono n="cajas" />Qué cajas pedir</h2><span class="espacio"></span>
        <a class="btn" href="#/pedido" data-prueba="ir-pedido">Ver la lista<Icono n="flecha" tam={16} /></a></div>
      {#if errorPedido}<p class="sin-margen">No se ha podido calcular: {errorPedido}</p>
      {:else if !pedido}<p class="suave sin-margen">Calculando…</p>
      {:else}
        <p class="sin-margen">
          {#if pedido.medicamentos.length}Para los próximos {pedido.dias} días (hasta el {fecha(pedido.hasta)}) faltan <strong>{pedido.medicamentos.length} {pedido.medicamentos.length === 1 ? 'medicamento' : 'medicamentos'}</strong>{cajasPedido ? `, unas ${cajasPedido} cajas` : ''}{sinTamano ? ' (de alguno no se sabe el tamaño de la caja)' : ''}.
          {:else}Con las pautas y las cajas registradas no falta nada para los próximos {pedido.dias} días.{/if}
          {#if pedido.revisarAMano.length} <span class="etiqueta info">{pedido.revisarAMano.length} para revisar a mano</span>{/if}
        </p>
      {/if}
    </section>
  {/if}

  {#if panel.cifras.pacientesActivos > 0 || enCurso?.length}
    <section class="seccion" aria-labelledby="t-curso">
      <h2 id="t-curso">Blísteres en curso</h2>
      {#if errorCurso}<Aviso tipo="atencion" titulo="No se han podido cargar los blísteres en curso">{errorCurso}</Aviso>
      {:else if !enCurso}<Cargando />
      {:else}
        <div class="tablero" data-prueba="tablero-hoy">
          {#each COLUMNAS as col, ci (col.estado)}
            {@const ps = enCurso.filter(p => p.estado === col.estado)}
            <section class="columna-tablero" aria-labelledby="t-col-{col.estado}">
              <h3 id="t-col-{col.estado}"><span class="paso-n" aria-hidden="true">{ci + 1}</span><Icono n={col.icono} tam={18} />{col.titulo} <span class="contador">{ps.length}</span></h3>
              {#if !ps.length}<p class="suave pequeno sin-margen">{col.vacio}</p>
              {:else}
                <ul class="lista-plana">
                  {#each ps.slice(0, 6) as p (p.id)}
                    <li><span class="espacio"><strong>{p.pacienteNombre}</strong><br><span class="suave pequeno">{fecha(p.fechaInicio)} – {fecha(p.fechaFin)} · {corto(p.idPublico)}</span>
                      {#if p.corrigeA}<br><span class="etiqueta info pequeno" data-prueba="hoy-corrige-a">Corrige a {corto(p.corrigeAIdPublico ?? '')}</span>{/if}</span>
                      <button class="btn mini" type="button" onclick={() => abrirPreparacion(p)} aria-label="{col.accion}: blíster de {p.pacienteNombre}">{col.accion}</button></li>
                  {/each}
                </ul>
                {#if ps.length > 6}<p class="suave pequeno sin-margen">Y {ps.length - 6} más (en la ficha de cada paciente, pestaña Blísteres).</p>{/if}
                {#if col.estado === 'preparado'}<button class="btn enlace pequeno" type="button" onclick={() => ir('blisteres/revision')} data-prueba="hoy-cola">Ver la cola de validación</button>{/if}
              {/if}
            </section>
          {/each}
        </div>
      {/if}
    </section>
  {/if}

  {#if !estado.visibles.length}
    <div class="tarjeta todo-al-dia">
      <div class="gran"><Icono n="check" tam={36} /></div>
      <h2>Todo al día</h2>
      <p class="suave">{estado.ocultos ? 'No queda nada por ver (hay avisos que has quitado).' : 'No hay nada pendiente. Buen momento para revisar los pacientes o preparar con adelanto.'}</p>
      <button class="btn principal" onclick={() => ir('pacientes')}>Ver pacientes</button>
    </div>
  {:else}
    {#each GRUPOS as gr (gr.g)}
      {@const ts = estado.visibles.filter(t => t.gravedad === gr.g)}
      {#if ts.length}
        <section class="seccion" aria-label={gr.titulo}>
          <h2>{gr.titulo} <span class="etiqueta {gr.g}">{ts.length}</span></h2>
          {#each ts as t, i (gr.g + i + t.texto)}
            {@const d = destino(t)}
            <div class="tarea {t.gravedad}" class:visto={t.visto} data-prueba="aviso-hoy">
              <div class="txt"><span class="rot"><Icono n={gr.icono} tam={16} />{gr.rot}{#if t.visto} · visto{/if}</span><div>{t.texto}</div></div>
              <div class="acciones-aviso">
                <button class="btn" onclick={() => (d.prep ? abrirPreparacion(d.prep) : ir(d.ruta))} aria-label="{d.texto}: {t.texto}">{d.texto}<Icono n="flecha" tam={16} /></button>
                {#if t.tipo === 'alerta_calidad'}<button class="btn" onclick={() => ir('blisteres/lote')} data-prueba="hoy-buscar-lote" aria-label="Buscar por lote: {t.texto}">Buscar por lote<Icono n="flecha" tam={16} /></button>{/if}
                {#if !t.protegido}
                  {#if !t.visto}<button class="btn mini" type="button" onclick={() => verAviso(t)} data-prueba="aviso-visto" aria-label="Marcar como visto: {t.texto}">Marcar como visto</button>{/if}
                  <button class="btn mini" type="button" onclick={() => sacarAviso(t)} data-prueba="aviso-quitar" aria-label="Quitar este aviso: {t.texto}">Quitar</button>
                {/if}
              </div>
            </div>
          {/each}
        </section>
      {/if}
    {/each}
  {/if}
  {#if hayVistos || estado.ocultos}
    <div class="fila margen-s suave" data-prueba="avisos-quitados">
      {#if hayVistos}<button class="btn mini" type="button" onclick={() => sacarVistos(estado.visibles)} data-prueba="quitar-vistos">Quitar todos los vistos</button>{/if}
      {#if estado.ocultos}<span>{estado.ocultos} {estado.ocultos === 1 ? 'aviso quitado' : 'avisos quitados'}.</span> <button class="btn mini" type="button" onclick={mostrarQuitados} data-prueba="mostrar-quitados">Mostrar de nuevo</button>{/if}
    </div>
  {/if}
{/if}
