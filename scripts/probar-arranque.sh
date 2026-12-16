#!/usr/bin/env bash
# Compila la interfaz y la aplicación Tauri (con la interfaz embebida, como en producción), la arranca en una
# pantalla virtual (Xvfb) con una carpeta de datos temporal y guarda una captura. Comprueba que la cadena
# interfaz → invoke → Rust → interfaz funciona en Linux. Uso: scripts/probar-arranque.sh [captura.png] [segundos]
set -euo pipefail
raiz=$(cd "$(dirname "$0")/.." && pwd)
captura=${1:-"$raiz/capturas/tmp/arranque.png"}
espera=${2:-15}
mkdir -p "$(dirname "$captura")"
datos=$(mktemp -d)
trap 'rm -rf "$datos"' EXIT
(cd "$raiz" && npm run --silent build:interfaz)
(cd "$raiz/src-tauri" && cargo build --features tauri/custom-protocol)
XDG_DATA_HOME="$datos" xvfb-run -a -s "-screen 0 1280x900x24" bash -c \
  "'$raiz/src-tauri/target/debug/spd' & pid=\$!; sleep $espera; import -window root '$captura'; kill \$pid"
echo "Captura: $captura"
