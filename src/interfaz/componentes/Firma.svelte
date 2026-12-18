<script lang="ts">
  /**
   * Firma en pantalla (opcional). Se dibuja con el ratón, el dedo o un lápiz sobre un «papel» blanco y se entrega como
   * `data:image/png;base64,…`, que se guarda en la base cifrada con la entrega. Nada sale del equipo.
   * Papel y tinta son fijos en los dos temas: lo firmado se imprime sobre blanco.
   */
  let { firma = $bindable(null), etiqueta = 'Firma de quien recoge (opcional)', alto = 150 }: {
    firma?: string | null; etiqueta?: string; alto?: number;
  } = $props();

  const ANCHO = 520;
  let lienzo: HTMLCanvasElement | undefined = $state();
  let dibujando = false; let trazos = $state(0);
  let ultimo: { x: number; y: number } | null = null;

  function colores(): { papel: string; tinta: string } {
    const cs = getComputedStyle(document.documentElement);
    return { papel: cs.getPropertyValue('--papel').trim() || 'white', tinta: cs.getPropertyValue('--tinta').trim() || 'black' };
  }
  function limpiarLienzo() {
    const c = lienzo?.getContext('2d'); if (!c || !lienzo) return;
    c.fillStyle = colores().papel; c.fillRect(0, 0, lienzo.width, lienzo.height);
  }
  $effect(() => { if (lienzo) limpiarLienzo(); });

  function punto(e: PointerEvent): { x: number; y: number } {
    const r = lienzo!.getBoundingClientRect();
    return { x: (e.clientX - r.left) * (lienzo!.width / r.width), y: (e.clientY - r.top) * (lienzo!.height / r.height) };
  }
  function empezar(e: PointerEvent) {
    if (!lienzo) return;
    e.preventDefault(); lienzo.setPointerCapture(e.pointerId);
    dibujando = true; ultimo = punto(e);
    const c = lienzo.getContext('2d')!; c.fillStyle = colores().tinta;
    c.beginPath(); c.arc(ultimo.x, ultimo.y, 1.3, 0, Math.PI * 2); c.fill();
  }
  function mover(e: PointerEvent) {
    if (!dibujando || !lienzo || !ultimo) return;
    const p = punto(e); const c = lienzo.getContext('2d')!;
    c.strokeStyle = colores().tinta; c.lineWidth = 2.4; c.lineCap = 'round'; c.lineJoin = 'round';
    c.beginPath(); c.moveTo(ultimo.x, ultimo.y); c.lineTo(p.x, p.y); c.stroke();
    ultimo = p;
  }
  function terminar() {
    if (!dibujando || !lienzo) return;
    dibujando = false; ultimo = null; trazos++;
    firma = lienzo.toDataURL('image/png');
  }
  function borrar() { limpiarLienzo(); trazos = 0; firma = null; }
</script>

<div class="campo firma-campo" role="group" aria-labelledby="firma-etq">
  <span class="etiqueta-firma" id="firma-etq">{etiqueta}</span>
  <canvas bind:this={lienzo} width={ANCHO} height={alto} class="firma-papel" style="aspect-ratio:{ANCHO}/{alto}"
    aria-describedby="firma-ayuda" data-prueba="firma"
    onpointerdown={empezar} onpointermove={mover} onpointerup={terminar} onpointercancel={terminar} onpointerleave={terminar}></canvas>
  <div class="fila">
    <span class="ayuda" id="firma-ayuda">{firma ? 'Firma recogida. Se guardará cifrada con la entrega.' : 'Firma con el ratón, el dedo o un lápiz dentro del recuadro. Si no firma, se deja en blanco.'}</span>
    <span class="espacio"></span>
    <button class="btn" type="button" onclick={borrar} disabled={!trazos && !firma} data-prueba="borrar-firma">Borrar la firma</button>
  </div>
</div>

<style>
  .etiqueta-firma { font-weight: 600; font-size: .9rem; }
  .firma-papel { width: 100%; max-width: 520px; background: var(--papel); border: 1px dashed var(--borde); border-radius: var(--radio-s); touch-action: none; cursor: crosshair; }
</style>
