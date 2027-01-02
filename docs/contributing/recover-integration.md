# Recuperar una integración si main avanzó

Si un build ya tiene tag y otro agente integró después, `--reanudar` puede rechazarlo porque `main` ya no es ancestro de ese build. La verificación anterior corresponde al árbol viejo. Conservar el tag; no moverlo ni reutilizar esa evidencia para un árbol distinto.

1. Inspeccionar `git log --graph --decorate --oneline --all` y `git show --stat <tag-anterior>` en la rama del agente. Identificar los commits de trabajo que aún faltan en main y el commit de versión que los sigue.
2. Crear una rama nueva desde main actual con `git switch -c codex/recuperar-integracion main`. Usar otro nombre si ya existe; conservar la rama anterior.
3. Trasladar sólo los commits de trabajo revisados con `git cherry-pick <commit-de-codigo> ...`. Excluir el commit que genera VERSION/Cargo.toml/Cargo.lock y el tag. Resolver conflictos manteniendo los cambios del otro agente y comprobar `git diff main`.
4. Seguir la coordinación de AGENTS.md para la carpeta/rama. Ejecutar `scripts/integrate.sh "descripción de los cambios"` desde la rama reconstruida: vuelve a verificar y obtiene la versión siguiente desde main actual.
5. Conservar el tag anterior como rastro del intento. No borrarlo, reemplazarlo ni forzar main. Si no se pueden separar con claridad los cambios del commit de versión, reconstruir sólo el diff de código deseado y revisarlo antes de integrar.

Si main sigue siendo ancestro del build y el rechazo se debe a cambios locales en su worktree, resolver esos cambios y usar `--reanudar <versión>` como antes. El script distingue ese caso de la divergencia: no sugiere repetir la misma reanudación cuando main ya avanzó.
