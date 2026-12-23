# 4. Flujos de trabajo

## 4.1 Alta de un paciente

1. **Evaluación de idoneidad** (port del evaluador de conveniodefarmacia:
   nº de medicamentos, tomas, olvidos, autonomía, deterioro cognitivo…). Se
   guarda el resultado y quién la hizo.
2. Datos personales, tarjeta sanitaria y contactos (cuidador, representante,
   médico de cabecera = prescriptor por defecto).
3. Datos de salud relevantes (alergias, disfagia, función renal).
4. **Consentimientos**: se imprimen, se firman y se registra la firma
   (doc 09). Sin el consentimiento del servicio registrado **no se puede
   validar ninguna preparación** de ese paciente, salvo que el titular haya
   desactivado esa exigencia (doc 09 §9.4). Si lo recoge un centro, puede
   quedar «gestionado sin firma individual» (doc 09 §9.5).
5. Revisión del tratamiento: se dan de alta las líneas y sus pautas. Para cada
   medicamento se consulta CIMA y el motor de aptitud (doc 05).
6. Comprobación de uso con un blíster de prueba (se registra el resultado).

## 4.2 Entrada de un envase (el flujo más repetido)

```
Escanear DataMatrix ─► leer GS1 (CN, lote, caducidad, serie)
      │
      ├─ ¿CN conocido en el catálogo local?  no ─► consultar CIMA y guardar
      ├─ ¿Caducado o caduca antes de N días? ─► AVISO, no se admite sin confirmar
      ├─ ¿Lote con alerta de calidad?        ─► BLOQUEO
      ├─ ¿Nº de serie ya registrado?         ─► BLOQUEO (caja duplicada)
      ├─ ¿A qué línea de tratamiento va?      ─► se propone por principio activo y dosis
      ├─ ¿CN distinto del último de esa línea? ─► confirmar descripción física
      └─ Unidades del envase (de CIMA, editable) ─► guardar
```

Si no hay lector o no se lee: entrada manual con los mismos controles. **Lote y caducidad son obligatorios**; el DataMatrix (y con él el nº de serie) es opcional.

## 4.3 Preparar un periodo

1. **Panel «Hoy»**, «A quién le toca»: los pacientes por el último día que
   cubre su blíster, con lo que les falta de cajas; debajo, lo que caduca.
2. Elegir paciente(s) y periodo (normalmente 7 días, desde el día siguiente
   al último blíster: ni hueco ni solape). En residencias,
   preparación por lotes de pacientes.
3. El programa calcula, con la pauta vigente de cada día:
   - el **mapa del blíster** (día × toma → medicamentos y unidades);
   - de qué envase sale cada unidad (FEFO);
   - si falta medicación → no deja continuar hasta que se añada un envase o
     se marque la toma como pendiente con motivo;
   - la caducidad del SPD (14 días; hasta 30 con el ajuste activo y justificación);
   - los avisos: fracciones, pautas semanales, medicamentos con precaución,
     cambio de aspecto.
4. **Orden de preparación** en pantalla y opcionalmente impresa (hoja de
   trabajo con el mapa, para trabajar en la mesa).
5. **Llenado guiado por medicamento**: se escanea la caja → el programa
   resalta en el mapa los alvéolos donde va y cuántas unidades → se confirma.
   Escanear una caja que no corresponde **pita y bloquea**. Lo que se va
   poniendo se guarda en la base cifrada: si se interrumpe, se retoma, salvo
   que la pauta o las cajas hayan cambiado (entonces se explica y se decide
   con el blíster delante).
6. Registro de temperatura y humedad de la sala.
7. Estado `preparado`.

## 4.4 Validar (segunda persona)

Un farmacéutico (o el titular) revisa el blíster contra el mapa (con la descripción física y
la foto de cada comprimido en pantalla) y valida con su usuario. Un técnico no puede validar. Hasta
entonces **no se puede imprimir la etiqueta definitiva** (sí un borrador con
marca de agua «SIN VALIDAR»).

## 4.5 Etiquetar y entregar

- Etiqueta en el blíster (y/o hoja A4 de plan de administración).
- Registro de la entrega: a quién (paciente o contacto autorizado), quién
  entrega, prospectos entregados, firma opcional en tableta.

## 4.6 Cambio de tratamiento a mitad de periodo

1. Se crea una versión nueva de la pauta con su origen.
2. El programa detecta los blísteres **ya preparados, validados o
   entregados** con días por delante que no coinciden con el tratamiento de
   hoy y lo dice: «El blíster SPD-XXXXXXXX (entregado), del 04/01/2027 al
   10/01/2027, contiene la pauta anterior de Enalapril del jue 07/01/2027 al
   dom 10/01/2027». Vale para una pauta cambiada, un medicamento finalizado,
   uno **añadido** que el blíster no lleva, unas instrucciones distintas y lo
   que va aparte.
3. **No es un aviso que se guarde: se calcula cada vez**, comparando las
   tomas del blíster (de hoy en adelante) con la pauta vigente cada día
   (`dominio/src/blisteres_afectados.rs`,
   `clinica::afectados::blisteres_afectados`). Por eso sigue a la vista en el
   Resumen de la ficha y en Blísteres aunque se pulse «Entendido», y se va
   solo al corregirlo, al anularlo, al volver a la pauta que llevaba o al
   pasar su último día. Lo omitido a propósito en un blíster no se señala.
4. Opciones: **Corregir** el blíster si no ha empezado; si ya ha empezado,
   anularlo y preparar otro desde hoy, o dar instrucciones al paciente. El
   programa **no registra** que se le hayan dado: mientras el blíster no
   coincida, lo sigue diciendo. Nada se cambia en silencio.

### Una pauta con fecha de fin

«Hasta el día» es el último día que se toma. Después deja de entrar en los
blísteres nuevos (y de salir en la etiqueta y en la hoja si va aparte). El
tratamiento **no se finaliza solo**: la ficha dice «La pauta terminó el…» y
ofrece finalizarlo o ponerle otra pauta.

## 4.7 Alerta de calidad de la AEMPS

1. Se importa la alerta (manual o, en fase posterior, desde la fuente de
   alertas que ya lee conveniodefarmacia.com).
2. Consulta inversa: envases afectados en custodia, blísteres preparados,
   blísteres entregados con ese lote.
3. Lista de actuación: retirar envases (`estado = 'retirado'`), rehacer
   blísteres, avisar a pacientes. Cada acción queda registrada.

## 4.8 Baja del paciente

- Motivo (fin del servicio, ingreso, fallecimiento, cambio de farmacia).
- Envases en custodia: devolver al paciente (con recibí) o a SIGRE.
- Los datos **no se borran**: se bloquean durante **2 años** desde la baja
  (doc 08) y después se eliminan con registro.

## 4.9 Revisión periódica

Cada paciente tiene una fecha de próxima revisión del tratamiento (por
defecto, semestral) que sale en el panel. Las incidencias (PRM, comunicaciones
con el médico) se registran en `incidencia` y se pueden imprimir como hoja de
comunicación con el prescriptor (texto genérico, sin diagnósticos inventados).
