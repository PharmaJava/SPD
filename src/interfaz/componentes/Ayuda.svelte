<script lang="ts">
  /**
   * Ayuda contextual breve: un «?» que despliega una explicación corta. Se abre con clic, Intro o Espacio; se cierra
   * con Esc, con otro clic o al salir con el foco. No sustituye a ningún aviso: sólo explica una palabra o un dato.
   */
  import type { Snippet } from 'svelte';
  import Icono from './Icono.svelte';
  let { titulo, children }: { titulo: string; children: Snippet } = $props();
  const uid = `ayuda-${Math.random().toString(36).slice(2, 8)}`;
  let abierta = $state(false);
  function salir(e: FocusEvent) { if (!(e.currentTarget as HTMLElement).contains(e.relatedTarget as Node | null)) abierta = false; }
</script>
<span class="ayuda-ctx" onfocusout={salir}>
  <button type="button" class="ayuda-boton" aria-expanded={abierta} aria-controls={uid} aria-label="Qué es: {titulo}" title="Qué es: {titulo}"
    onclick={() => (abierta = !abierta)} onkeydown={(e) => { if (e.key === 'Escape' && abierta) { e.stopPropagation(); abierta = false; } }}><Icono n="ayuda" tam={17} /></button>
  {#if abierta}<span class="ayuda-globo" id={uid} role="note"><strong>{titulo}.</strong> {@render children()}</span>{/if}
</span>
