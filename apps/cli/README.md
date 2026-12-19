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

- Con `↑↓` y `Enter` o un clic, abre la organización y luego una aplicación. El panel lateral aparece en terminales anchas.
- Pulsa `/` para filtrar, `Enter` para fijar el filtro y `Esc` para borrarlo o volver. La selección conserva los colores de estado y las coincidencias se resaltan.
- Abre la paleta flotante de acciones con `Ctrl+K` o `?`. También funciona `Cmd+K` si el emulador de terminal envía esa combinación a la aplicación.
- Pulsa `d` para ver los despliegues. La marca `>_` junto al autor indica que se usó la CLI. Abre una ejecución con `Enter` para consultar sus pasos y las últimas líneas de la compilación.
- Pulsa `l` para ver los logs del contenedor con colores por nivel de gravedad. `f` pausa o reanuda el seguimiento. Usa `←→` para las líneas largas. Se consultan las últimas líneas cada cinco segundos, por lo que pueden quedar huecos si hay mucha actividad.
- Las métricas de CPU y memoria se consultan por organización cada cinco segundos. `—` indica que falta la medición. Pulsa `r` para actualizar la pantalla y `a` desde Organizaciones para cambiar de conexión.
- Haz clic en la URL del panel, en un dominio o en un enlace HTTP o HTTPS de los logs. Pulsa `o` para abrir el dominio principal.

## Terminal del contenedor

Tu rol debe tener `app.exec`. Al conectar por OAuth, marca el permiso de terminal en el panel **antes de pegar el código**. Si tu sesión anterior carece de ese permiso, vuelve a iniciar sesión. Los tokens personales no dan acceso a la shell.

En la lista o el detalle de una aplicación, pulsa `e`. Elige el contenedor con `↑↓` y un intérprete instalado en su imagen con `←→` (`sh`, `bash`, `zsh`, `fish`, `nu` o `pwsh`). Pulsa `Enter` para conectar. Usa la rueda para revisar la salida. `Ctrl+C` interrumpe el proceso remoto, `exit` sale del intérprete y `Ctrl+]` desconecta la terminal.

## Operaciones de escritura

Usa `Ctrl+K` o las teclas `D` (desplegar), `I` (iniciar) y `S` (detener). En el historial usa `B` para restaurar un despliegue exitoso. Comprueba la instancia, la organización, el proyecto y el entorno. Escribe el nombre exacto de la aplicación y pulsa Enter para confirmar, o Esc para cancelar. La API exige el permiso `app.deploy` y los permisos del usuario en ese destino. Las operaciones en cola se comprueban en el historial.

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
