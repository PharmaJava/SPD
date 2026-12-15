#!/usr/bin/env bash
# Guarda en GitHub, en ramas wip/<worktree>, TODO el trabajo de cada worktree de .claude/worktrees
# (sus commits y lo que aún no tiene commit), sin tocar el índice ni los commits del agente:
# usa un índice temporal y un commit aparte. Pensado para lanzarse en bucle durante la migración
# con subagentes, para que un corte (límite de la API, contenedor nuevo) no pierda nada.
set -u
raiz=$(git rev-parse --show-toplevel)
for wt in "$raiz"/.claude/worktrees/*/; do
  [ -d "$wt" ] || continue
  nombre=$(basename "$wt")
  indice=$(mktemp)
  (
    cd "$wt" || exit 1
    padre=$(git rev-parse HEAD) || exit 1
    GIT_INDEX_FILE=$indice git read-tree HEAD
    GIT_INDEX_FILE=$indice git add -A
    arbol=$(GIT_INDEX_FILE=$indice git write-tree)
    if [ "$arbol" = "$(git rev-parse "HEAD^{tree}")" ]; then
      commit=$padre
    else
      commit=$(git commit-tree "$arbol" -p "$padre" -m "WIP automático $(date -u +%FT%TZ)")
    fi
    for intento in 1 2 3; do
      git push -q --force origin "$commit:refs/heads/wip/$nombre" 2>/dev/null && break
      sleep $((intento * 3))
    done
    echo "$(date -u +%T) $nombre → wip/$nombre ${commit:0:8}"
  )
  rm -f "$indice"
done
