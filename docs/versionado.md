# versionado de blindtext

## formato

- la versión tiene la forma `x.yy.zz`.
- `yy` y `zz` siempre tienen dos dígitos, por ejemplo `1.00.05`.
- el archivo `VERSION` guarda la versión exacta.

## cuándo sube cada parte

- `zz` sube en cada cambio o punto del plan completado.
- `yy` sube al terminar una fase completa, y `zz` vuelve a `00`.
- `x` sube al cumplir un hito o con un cambio incompatible, y `yy` y `zz` vuelven a `00`.

## acarreo

- si `zz` pasa de `99`, sube `yy` y `zz` vuelve a `00`.
- si `yy` pasa de `99`, sube `x`.

## commits y etiquetas

- cada versión es un commit.
- cada versión tiene una etiqueta anotada `vx.yy.zz`, por ejemplo `v1.00.05`.

## cargo

- cargo exige semver sin ceros a la izquierda.
- por eso `Cargo.toml` guarda el equivalente: `1.00.05` se escribe `1.0.5`.
- `scripts/version.sh` actualiza solo la línea `version` dentro de `[workspace.package]`, y solo si existe `Cargo.toml`.

## uso

- `scripts/version.sh punto` sube `zz`.
- `scripts/version.sh fase` sube `yy`.
- `scripts/version.sh hito` sube `x`.
- `scripts/version.sh ver` imprime la versión actual.
- el script no hace commit ni etiqueta. eso lo hace quien lo llama.

## con dos agentes

- codex y claude no suben la versión a mano.
- cada integración a `main` es una versión: la pone `scripts/integrate.sh`, bajo un cerrojo.
