# Litepod CLI y TUI

Desde la raíz, usa `just lp --help` para consultar los comandos y `just lp tui` para abrir la consola una vez. Con el binario instalado, el comando es `litepod tui`.

`just tui` utiliza `cargo watch` y reinicia la consola al modificar los crates. Pulsa `q` para cerrar la consola y `Ctrl+C` para detener el watcher. Ejecuta `just cli-test` para probar el workspace.

## Conexión

```sh
just lp auth login --hostname panel.example.com
just lp auth status
just lp orgs --json
just lp apps --org ID --json
just lp tui
```

El login guarda una credencial por instancia en el llavero del sistema. Usa `auth switch --hostname panel.example.com` para activar una instancia guardada. `auth logout` elimina la credencial local. Para revocarla en el servidor, abre los tokens de tu cuenta.

- **OAuth** abre el panel y solicita un código de la terminal. Autoriza únicamente códigos que hayas pedido. El acceso vence a los 90 días de la emisión sin renovación. Para permitir acciones de despliegue, marca la casilla en el panel antes de pegar el código. El primer pegado completo autoriza la conexión. Tras un error tendrás que volver a ingresar el código y pulsar Enter. Las sesiones anteriores conservan sus permisos. Para instancias sin navegador local usa `--no-browser`.
- **Personal Access Token** se puede introducir en el campo oculto con `--with-token`. Su vencimiento depende del token. Si `POST /oauth/cli/device` devuelve 405, comprueba que el servidor y el panel incluyan la autorización de la CLI y que el proxy envíe esa ruta a la API. Mientras tanto, elige la opción 2.
- **Agentes** pueden recibir `LITEPOD_URL` y `LITEPOD_TOKEN` desde el gestor de secretos. Tienen prioridad sobre el llavero. Usa `--json` y comprueba el código de salida. Evita pasar credenciales como argumentos o registrarlas en logs.

La TUI y la CLI comparten la sesión guardada. Tras validar la cuenta en la TUI, la credencial se guarda en el llavero de este equipo. Las credenciales proporcionadas por variables de entorno se usan solo para ese proceso. El cliente exige HTTPS salvo en direcciones locales de loopback.

## Idioma y tema

En la pantalla de conexión o mientras navegas, pulsa `L` (Mayús + L) para alternar español e inglés y `T` para cambiar entre automático, oscuro y claro. También aparecen en `Ctrl+K`. Los cambios se aplican de inmediato y se conservan al cerrar.

```sh
just lp config
just lp config --language es --theme dark
just lp config --language en --theme light
just lp config --language auto --theme auto
```

El idioma automático usa la primera variable disponible entre `LC_ALL`, `LC_MESSAGES` y `LANG`. Elige español para `es` e inglés para el resto. El tema automático hereda la paleta de tu terminal. `NO_COLOR` desactiva los colores. Las traducciones se compilan desde `crates/client/locales/{es,en}.toml`. Los identificadores, los estados de la API y el contenido de los logs conservan su valor original.

`~/.config/litepod/config.toml` guarda `active_host`, `language` y `theme`. Si defines `XDG_CONFIG_HOME` se usa ese directorio como base. Los tokens se guardan exclusivamente en el llavero.

## Navegación

Al iniciar, el icono de Litepod se forma y se desvanece en 1,45 segundos. Una tecla adelanta la entrada a la consola. Si tu entorno define `NO_COLOR`, puedes ver la animación a color con `env -u NO_COLOR just lp tui`.

Pulsa un número o haz clic en la barra superior para cambiar de sección. También puedes usar `Tab` y `Shift+Tab`. Al abrir la TUI, se comprueba que sigues teniendo acceso a la última organización elegida para esa instancia. Si está disponible, entras directamente en Inicio. Usa `8` para cambiar de organización con las flechas y `Enter` o con un clic.

La configuración local guarda el ID de la organización por instancia. Durante la sesión, cada organización conserva sus datos, filtros y selecciones de las secciones principales en memoria. Al volver, la TUI muestra la última vista y la actualiza en segundo plano. Pulsa `r` para actualizar de inmediato.

- `1` Inicio muestra CPU, memoria y apps activas de la selección filtrada. La barra de CPU representa un núcleo y el porcentaje puede superar el 100 %. El mapa de RAM muestra hasta cinco apps por separado y agrupa el resto en «Otras». El rombo sigue a la app seleccionada. El contador de RAM indica cuántas apps visibles tienen una medición. La suma incluye servicios de Compose y réplicas en ejecución, y excluye el sistema operativo y los contenedores ajenos a esas apps. El mapa se oculta cuando faltan mediciones o espacio.
- `2` Proyectos permite abrir las apps de un proyecto con `Enter`. `3` Apps muestra todas las aplicaciones de la organización.
- `4` Actividad ordena las apps por su último despliegue. Abre el historial con `Enter`.
- `5` Infra muestra los contenedores activos y totales por app. Usa `←→` o haz clic para ordenar por CPU, RAM o disco. El disco suma las capas de escritura de los contenedores, incluidos los detenidos. Las imágenes y los volúmenes se contabilizan aparte en el servidor. Pulsa `r` para volver a medir el disco. Las instancias sin soporte para `?disk=true` muestran `—`. `Enter` abre el selector de terminal.
- `6` Equipo muestra los miembros y sus roles. Con OAuth, la CLI solo puede mostrar tu cuenta y los proyectos con apps visibles.
- `7` Sistema permite cambiar el idioma, el tema y la conexión. `8` Orgs vuelve al selector de organizaciones.

### Atajos

- Con `↑↓` y `Enter` o un clic, abre la organización y luego una aplicación. El panel lateral aparece en terminales anchas.
- Pulsa `/` para filtrar, `Enter` para fijar el filtro y `Esc` para borrarlo o volver. La selección conserva los colores de estado y las coincidencias se resaltan.
- Abre la paleta de acciones con `Ctrl+K` o `?`. Escribe para buscar una acción o sección y usa `↑↓` para elegir. Pulsa `Enter` para ejecutar o `Esc` para cerrar. También funciona `Cmd+K` si el emulador de terminal envía esa combinación a la aplicación.
- Pulsa `d` para ver los despliegues. La marca `>_` junto al autor indica que se usó la CLI. Abre una ejecución con `Enter` para consultar sus pasos y las últimas líneas de la compilación.
- Pulsa `l` para ver los logs del contenedor con colores por nivel de gravedad. `f` pausa o reanuda el seguimiento. Usa `←→` para las líneas largas. Se consultan las últimas líneas cada cinco segundos, por lo que pueden quedar huecos si hay mucha actividad.
- Las métricas de CPU y memoria se consultan por organización cada cinco segundos. `—` indica que falta la medición. Pulsa `r` para actualizar la pantalla y `a` desde Organizaciones para cambiar de conexión.
- Haz clic en la URL del panel, en un dominio o en un enlace HTTP o HTTPS de los logs. Pulsa `o` para abrir el dominio principal.

## Terminal del contenedor

Tu rol debe tener `app.exec`. Al conectar por OAuth, marca el permiso de terminal en el panel **antes de pegar el código**. Si tu sesión anterior carece de ese permiso, vuelve a iniciar sesión. Los tokens personales no dan acceso a la shell.

En la lista o el detalle de una aplicación, pulsa `e`. Elige el contenedor con `↑↓` y un intérprete instalado en su imagen con `←→` (`sh`, `bash`, `zsh`, `fish`, `nu` o `pwsh`). Pulsa `Enter` o haz clic en **Conectar**. Usa la rueda para revisar la salida. `Ctrl+C` interrumpe el proceso remoto, `exit` sale del intérprete y `Ctrl+]` desconecta la terminal.

## Operaciones de escritura

Usa `Ctrl+K` o las teclas `D` (desplegar), `I` (iniciar) y `S` (detener). En el historial usa `B` para restaurar un despliegue exitoso. Comprueba la instancia, la organización, el proyecto y el entorno. Escribe el nombre exacto de la aplicación y mantén pulsado `Enter` hasta llenar la barra. Si tu terminal no repite teclas, pulsa `Enter` 12 veces seguidas. Con el ratón, mantén el botón de aprobación pulsado y suéltalo sobre el botón cuando se llene la barra. `Esc` cancela la operación. La API exige el permiso `app.deploy` y los permisos del usuario en ese destino. Las operaciones en cola se comprueban en el historial.

## Skill para Codex, Claude Code y OpenCode

La skill [litepod-cli](skills/litepod-cli/SKILL.md) incluye los flujos de autenticación, consulta en JSON y operación desde la TUI. Desde la raíz del repositorio, enlázala una vez en los asistentes que utilices.

```sh
for skills in "${CODEX_HOME:-$HOME/.codex}/skills" "${CLAUDE_CONFIG_DIR:-$HOME/.claude}/skills" "${XDG_CONFIG_HOME:-$HOME/.config}/opencode/skills"; do
  mkdir -p "$skills"
  ln -s "$PWD/apps/cli/skills/litepod-cli" "$skills/"
done
```

En una nueva sesión, invoca `$litepod-cli` en Codex o `/litepod-cli` en Claude Code. En OpenCode pide `Usa la skill litepod-cli para listar mis aplicaciones por proyecto y entorno`.

## Plan de las siguientes versiones

1. **Paridad de lectura para agentes.** Exponer métricas, historial y logs desde el crate `cli` reutilizando las consultas de `client`. Probar la salida JSON, permisos insuficientes y compatibilidad con instancias antiguas.
2. **Contexto del proyecto.** Vincular una carpeta a una instancia, organización, proyecto, entorno y aplicación por ID. Guardar solo identificadores. Rechazar destinos ambiguos y mostrar el destino antes de cualquier cambio.
3. **Operaciones para agentes.** Extender los comandos no interactivos a las operaciones de despliegue y comprobar el resultado del trabajo en cola.
4. **Distribución y actualización.** Publicar binarios por plataforma con manifiesto firmado. Implementar `litepod self-update --check`, `litepod self-update` y el alias `litepod update`. Validar firma, plataforma y versión antes del reemplazo. Probar descarga interrumpida y firma inválida conservando el ejecutable anterior. Las instalaciones gestionadas por un gestor de paquetes deberán indicar el comando de ese gestor.
