/**
 * Consentimientos opcionales (ajuste «exigir consentimientos»), lado de la interfaz: lo pendiente sale como información
 * y no en rojo cuando no se exige, y el botón de «gestionado sin firma» sólo se ofrece a quien puede.
 *
 * Las reglas (bloqueo al validar, panel Hoy, registro y revocación de gestionados, permisos, auditoría y restricciones
 * de la base) están en Rust: src-tauri/servicios/src/clinica/pruebas y src-tauri/servicios/src/preparacion/pruebas.
 */
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';

test('interfaz: sin exigencia lo pendiente sale como información y no en rojo; con gestionados se ofrece el botón sólo a quien puede', () => {
  const quitar = (t: string) => t.replace(/<!--[\s\S]*?-->/g, '');
  const resumen = quitar(readFileSync('src/interfaz/pantallas/paciente/Resumen.svelte', 'utf8'));
  assert.match(resumen, /tipo=\{consent\.exigido \? 'atencion' : 'info'\}/);
  assert.match(resumen, /consent\?\.exigido === false/);
  const ficha = quitar(readFileSync('src/interfaz/pantallas/FichaPaciente.svelte', 'utf8'));
  assert.match(ficha, /!consent\.exigido[\s\S]*?Pendientes \(no exigidos\)/);
  const docs = quitar(readFileSync('src/interfaz/pantallas/FichaDocumentos.svelte', 'utf8'));
  assert.match(docs, /estado && !estado\.exigido[\s\S]*?docs-no-exigidos/);
  assert.match(docs, /Gestionado por el centro, sin firma individual/);
  assert.match(docs, /\{#if puedeGestionar && constantes\(\)\.gestionablesSinFirma\.includes\(f\.p\.codigo\)/);
  const pac = quitar(readFileSync('src/interfaz/pantallas/Pacientes.svelte', 'utf8'));
  assert.match(pac, /\{#if centroElegido && puedeGestionar\}[\s\S]*?<AceptarTodoCentro/);
  const todo = quitar(readFileSync('src/interfaz/pantallas/paciente/AceptarTodoCentro.svelte', 'utf8'));
  assert.match(todo, /simular: true/);
  assert.match(todo, /motivoValido/);
  assert.match(todo, /disabled=\{!puedeConfirmar\}/);
  const aj = quitar(readFileSync('src/interfaz/pantallas/Ajustes.svelte', 'utf8'));
  assert.match(aj, /la farmacia asume la responsabilidad de gestionarlos fuera del programa/);
  assert.match(aj, /exigirConsentimientos: valor, motivo/);
});
