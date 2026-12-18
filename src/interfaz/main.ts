import { mount } from 'svelte';
import './estilos/base.css';

const destino = document.getElementById('app')!;
// La mesa de luz es una ventana aparte SIN acceso al programa: no carga la aplicación ni el acceso al backend.
if (location.hash.startsWith('#/mesa-luz')) {
  void import('./pantallas/MesaLuz.svelte').then(({ default: MesaLuz }) => mount(MesaLuz, { target: destino }));
} else {
  void import('./api.ts').then(() => import('./App.svelte')).then(({ default: App }) => mount(App, { target: destino }));
}
