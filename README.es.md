<div align="center">

<a href="https://litepod.sh">
  <img src="assets/litepod.svg" alt="Litepod" width="88" height="88">
</a>

# Litepod

**Aloja tus apps. Mantén el control.**

Litepod es un PaaS open source y autoalojable construido sobre Podman — una alternativa ligera a Vercel, Coolify y Dokploy.
Despliega aplicaciones, bases de datos y servicios en servidores que son tuyos, con un panel claro en lugar de una caja negra.

[Sitio web](https://litepod.sh) · [Documentación](https://docs.litepod.sh) · [Demo en vivo](https://demo.litepod.sh) · [Plantillas](https://templates.litepod.sh) · [Litepod Cloud](https://app.litepod.sh/register?utm_source=github&utm_medium=readme&utm_campaign=cloud) · [Roadmap](ROADMAP.es.md)

[English](README.md) · **Español**

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="assets/screenshots/home-dark.webp">
  <img src="assets/screenshots/home-light.webp" alt="Inicio de Litepod: proyectos, contenedores y actividad reciente de un vistazo">
</picture>

</div>

## Por qué Litepod

La mayoría de los PaaS autoalojados son una capa fina sobre Docker o una plataforma pesada que necesita su propio servidor solo para funcionar. Litepod está en el medio:

- **Podman, no Docker.** Sin daemon y rootless por defecto. Ningún socket privilegiado expuesto a internet.
- **Huella mínima.** Una instalación nueva usa cerca de **63 MB de RAM** en tres contenedores (medido con `podman stats`).
- **Rust + SvelteKit.** Una API en axum sobre SQLite y un panel rápido en Svelte 5. El control plane no necesita Postgres ni Redis.
- **Tu máquina, tus datos.** Todo corre en infraestructura que controlas. Sin lock-in: exporta, migra o autoaloja cuando quieras.

## Funcionalidades

- **Despliegues desde Git** — haz push y despliega desde GitHub, con los logs del build en vivo. Construye con Railpack (sin configuración), un `Dockerfile` o Compose.
- **Compose nativo** — despliega stacks de varios contenedores desde un `compose.yml` como una sola aplicación.
- **Plantillas en un clic** — empieza desde un stack conocido, define las variables y publica. Explóralas en [templates.litepod.sh](https://templates.litepod.sh).
- **Bases de datos** — crea bases de datos junto a tus apps, con volúmenes persistentes.
- **HTTPS automático** — dominios propios con certificados TLS emitidos y renovados por Caddy.
- **Flota de servidores** — conecta servidores Debian, Ubuntu, Fedora o Arch por SSH solo con llave. Usa un edge público, un relay privado o mantén los servicios privados.
- **Servidores de compilación** — construye las apps Git en un servidor más grande dedicado solo a compilar y ejecútalas en uno pequeño. La imagen llega al servidor de la app con una copia directa o a través de un registro (se sube como `repositorio:commit` y se despliega por digest). Si un build falla, la versión actual sigue funcionando. Los límites del build y de la app en ejecución pueden ser distintos.
- **Observabilidad** — analíticas de peticiones, errores y latencia a través del proxy, más CPU y memoria por aplicación. Las analíticas y métricas se guardan en una base [DuckDB](https://duckdb.org) embebida _(beta)_.
- **Terminal web** — abre una shell dentro de cualquier contenedor desde el navegador.
- **Volúmenes** — inspecciona y edita almacenamiento persistente y montajes en vivo.
- **Backups** — copias programadas a cualquier bucket compatible con S3.
- **Equipos** — organizaciones, miembros y roles.

## MCP

Conecta tu propio agente (Claude, Cursor, …) a `/api/v1/organizations/{organization_id}/mcp`. Expone dos herramientas:

- **`get`** lee. Las organizaciones a las que pertenece el usuario; todos los proyectos y aplicaciones de la organización con su estado (`running`, `stopped`, `failed`, …) en una sola llamada, o los de un proyecto; los environments de cada proyecto con el de producción marcado; todos los dominios de la organización, o los de una aplicación; además variables de entorno con sus valores, despliegues y sus logs, contenedores en vivo y sus logs, origen, archivo compose, servidores y proveedores Git; las plantillas internas de bases de datos y el catálogo de plantillas de [templates.litepod.sh](https://templates.litepod.sh) — buscable por nombre, etiqueta o categoría — y de una plantilla sus puertos y las variables que el usuario debe completar. Cuando el catálogo tiene más de una plantilla para lo que pidió el usuario, el agente recibe los candidatos y pregunta cuál quieren.
  - **Environments** — las lecturas usan por defecto el environment de producción. Pasa `environment` (p. ej. `qa`) para leer otro, o `environment: "all"` para listar todos. También sirve para elegir entre aplicaciones con el mismo nombre en distintos environments.
  - **`restart`** — reinicia un contenedor, o toda la aplicación; si no hay nada corriendo, redespliega.
  - **`rollback`** — redespliega una ejecución exitosa anterior (de `get deployments`), o la previa al despliegue actual si no se indica.
  - **`repositories`** — lista y busca los repositorios que ven los proveedores Git de la organización (privados incluidos), o las ramas de uno con `git_url`.
  - **`url`** — lee una página HTTPS pública como texto (un README, un `compose.yml`); una dirección de repositorio o archivo de github.com devuelve el README o el archivo en crudo. Las respuestas tienen tamaño limitado, se marcan como datos no confiables y se rechazan las direcciones internas.
  - **`web_search`** — busca en la web con el proveedor que la organización configuró en los ajustes del asistente: una instancia de SearXNG propia o una clave de Brave Search API. Apagada hasta que un owner agregue una; la clave se cifra y no se vuelve a mostrar (solo se puede desactivar o eliminar). Los resultados se marcan como datos no confiables. Por MCP solo aparece cuando un owner la configuró y la activó: por defecto se usa la búsqueda web de tu propio agente.
  - **`wait`** — hace una pausa fija de 1 a 60 segundos sin consultar los logs. Por ejemplo, llama a `get` con `{"resource":"wait","timeout_seconds":30}`.
  - **`wait_deployment`** — llama a `get` con `{"resource":"wait_deployment","application":"api"}`. Responde en cuanto no quedan despliegues en cola ni en curso, con el estado, el error y los dominios. Si devuelve `finished: false`, repite la llamada. Puedes fijar el límite con `timeout_seconds` (1 a 60).
  - **`deployments`** — muestra las últimas 10 ejecuciones con su duración en milisegundos y el valor de `recommended_wait_seconds` que usa `wait_deployment` por defecto. Se calcula con la mediana de los despliegues exitosos de esa aplicación, redondeada hacia arriba y limitada a entre 30 y 55 segundos. Sin historial útil se usan 45 segundos.
- **`exec`** cambia. Todas las acciones se ejecutan al instante y devuelven su resultado: iniciar y detener, definir o borrar variables de entorno, redesplegar, reiniciar, volver a un despliegue anterior, editar el compose o el origen, agregar, editar o borrar dominios, actualizar los ajustes de una aplicación, crear, renombrar o borrar proyectos y aplicaciones (vacías o Compose).
  - **Iconos** — `create_project`, `create_application`, `update_project` y `update_application` aceptan el nombre de un icono de Lucide (`icon`), una imagen HTTPS pública que Litepod descarga y conserva (`icon_url`, con direcciones internas rechazadas), la imagen en la llamada (`icon_base64`) o una `upload_url` de un solo uso (`icon_upload`). Se recomienda PNG, WebP o SVG cuadrado de 512x512, hasta 2 MiB. Sin ninguno, un proyecto o aplicación nuevos reciben un icono al azar de la lista.
  - **`deploy_static_site`** — una sola llamada para un sitio estático completo: proyecto (existente o nuevo), aplicación, subida, despliegue y un dominio HTTPS opcional. El agente recibe una `upload_url` de un solo uso y sube el sitio (hasta 10 MB) con `curl -T site.zip <upload_url>`.
  - **`deploy_zip`** — una sola llamada para construir y ejecutar un proyecto que tienes como archivos y no como repositorio. El agente pregunta en qué carpeta del ZIP está el proyecto y el puerto, recibe una `upload_url` de un solo uso y sube el ZIP (hasta 100 MB) con `curl -T project.zip <upload_url>`. Se construye con Railpack, igual que un repositorio.
  - **`deploy_repository`** — una sola llamada para construir y ejecutar un repositorio de Git, público o accesible mediante uno de tus proveedores de Git: proyecto (existente o nuevo), aplicación, construcción, despliegue y un dominio HTTPS opcional. Con un proveedor de GitHub, GitLab, Gitea o Forgejo se vuelve a desplegar en cada push salvo que se indique lo contrario, y opcionalmente solo cuando cambian ciertas carpetas.
  - **`set_previews`** — activa o desactiva los despliegues de vista previa de una aplicación de Git y define su límite, autenticación básica y variables; `get previews` lista los que están abiertos.
  - **`create_from_template`** — una sola llamada para una base de datos (`postgres`, `mariadb`, `mongodb`, `dragonflydb`, `keydb`, `sqlserver`) o una plantilla del catálogo como `uptime-kuma`: proyecto (existente o nuevo), los valores de variables que escribió el usuario, un dominio opcional y el despliegue.

  - **`deploy_compose`** — una sola llamada para una aplicación Compose a partir de un archivo que escribe el agente: proyecto (existente o nuevo), el compose, un `.env` opcional y el despliegue.

  Tras iniciar un despliegue, el agente usa `get wait_deployment` para seguir el progreso sin consultar los logs repetidamente.

## Capturas

<table>
  <tr>
    <td width="50%">
      <picture>
        <source media="(prefers-color-scheme: dark)" srcset="assets/screenshots/overview-dark.webp">
        <img src="assets/screenshots/overview-light.webp" alt="Resumen">
      </picture>
      <p align="center"><b>Resumen</b> — estado, URL de despliegue y compose en una vista</p>
    </td>
    <td width="50%">
      <picture>
        <source media="(prefers-color-scheme: dark)" srcset="assets/screenshots/deployments-dark.webp">
        <img src="assets/screenshots/deployments-light.webp" alt="Despliegues">
      </picture>
      <p align="center"><b>Despliegues</b> — cada build con su log en vivo</p>
    </td>
  </tr>
  <tr>
    <td width="50%">
      <picture>
        <source media="(prefers-color-scheme: dark)" srcset="assets/screenshots/analytics-dark.webp">
        <img src="assets/screenshots/analytics-light.webp" alt="Analíticas">
      </picture>
      <p align="center"><b>Analíticas</b> — peticiones, errores y latencia a través del proxy</p>
    </td>
    <td width="50%">
      <picture>
        <source media="(prefers-color-scheme: dark)" srcset="assets/screenshots/metrics-dark.webp">
        <img src="assets/screenshots/metrics-light.webp" alt="Métricas">
      </picture>
      <p align="center"><b>Métricas</b> — CPU y memoria por aplicación</p>
    </td>
  </tr>
  <tr>
    <td width="50%">
      <picture>
        <source media="(prefers-color-scheme: dark)" srcset="assets/screenshots/terminal-dark.webp">
        <img src="assets/screenshots/terminal-light.webp" alt="Terminal">
      </picture>
      <p align="center"><b>Terminal</b> — una shell dentro de cualquier contenedor</p>
    </td>
    <td width="50%">
      <picture>
        <source media="(prefers-color-scheme: dark)" srcset="assets/screenshots/volumes-dark.webp">
        <img src="assets/screenshots/volumes-light.webp" alt="Volúmenes">
      </picture>
      <p align="center"><b>Volúmenes</b> — almacenamiento persistente y montajes en vivo</p>
    </td>
  </tr>
  <tr>
    <td width="50%">
      <picture>
        <source media="(prefers-color-scheme: dark)" srcset="assets/screenshots/fleet-dark.webp">
        <img src="assets/screenshots/fleet-light.webp" alt="Flota">
      </picture>
      <p align="center"><b>Flota</b> — todos tus servidores en un globo</p>
    </td>
    <td width="50%">
      <picture>
        <source media="(prefers-color-scheme: dark)" srcset="assets/screenshots/templates-dark.webp">
        <img src="assets/screenshots/templates-light.webp" alt="Plantillas">
      </picture>
      <p align="center"><b>Plantillas</b> — empieza desde un stack conocido</p>
    </td>
  </tr>
</table>

## Empezar

Hay dos formas de usar Litepod. Elige según cuánto quieras operar tú mismo.

### Opción 1 — Autoalojado

Instala Litepod en cualquier servidor Linux (Debian, Ubuntu, Fedora o Arch). El instalador configura Podman, genera todos los secretos y arranca el stack. Funciona como root o rootless:

```sh
curl -fsSL https://litepod.sh/install.sh | bash
```

Después abre el panel, crea tu cuenta y configura tu dominio en **Settings → Server Domain**.

Consulta la [documentación de instalación](https://docs.litepod.sh) para canales de actualización, backups, servidores remotos y dimensionamiento de recursos.

### Opción 2 — Litepod Cloud

**Tu servidor. Nuestro control plane.**

¿No quieres instalar, actualizar y respaldar el control plane por tu cuenta? Usa [Litepod Cloud](https://app.litepod.sh/register?utm_source=github&utm_medium=readme&utm_campaign=cloud). Regístrate, conecta con un comando un servidor que ya pagas y despliega tu primera app en minutos.

- Control plane gestionado, actualizaciones y backups
- Tu servidor, tus datos, tu factura
- Vuelve a autoalojar cuando quieras

## Pruébalo primero

Abre la [demo en vivo](https://demo.litepod.sh) y entra con cualquier usuario y contraseña. Es una demo estática, así que nunca toca un servidor real.

## Desarrollo

El código está en [`apps/`](apps):

| Ruta | Stack |
|------|-------|
| [`apps/api`](apps/api) | Rust, axum, sqlx + SQLite, DuckDB (analíticas y métricas, beta), podman-api |
| [`apps/ui`](apps/ui) | SvelteKit, Svelte 5, Tailwind CSS 4, shadcn-svelte |

El entorno local, el dimensionamiento de la máquina Podman y los despliegues de staging están documentados en [`apps/README.md`](apps/README.md) y [`apps/INSTALLING.md`](apps/INSTALLING.md) (en inglés).

## Telemetría

Litepod autoalojado envía un ping anónimo a nuestro servicio de estado (`status.litepod.sh`) una vez al día, para saber cuántas instalaciones existen y qué versiones usan. El ping solo contiene datos anónimos y agregados de la instalación. No incluye dominios, correos, nombres de apps, datos de proyectos ni direcciones IP, y no guardamos IPs.

Está activado por defecto, y el instalador lo avisa al terminar. Para desactivarlo:

- En la UI: **Sistema > Telemetría**.
- O define `LITEPOD_TELEMETRY=off` en el entorno, que tiene prioridad sobre el ajuste.

Litepod Cloud envía el mismo ping, marcado como Cloud, solo para comprobar que sigue activa. Las compilaciones de desarrollo nunca lo envían.

## Seguridad

¿Encontraste una vulnerabilidad? Sigue [SECURITY.md](SECURITY.md) y no abras un issue público.

## Funciones Enterprise

El código en directorios `ee/` necesita una [suscripción Litepod Enterprise](LICENSE_EE.md) para usarse en producción. Es solo para instancias self-hosted y no existe en Litepod Cloud. La lista completa está en [`apps/api/src/ee`](apps/api/src/ee/README.md) y [`apps/ui/src/lib/ee`](apps/ui/src/lib/ee/README.md).

- **Inicio de sesión único (SSO)** — OIDC y SAML por organización, mapeo de grupos a roles, dominios verificados y aprovisionamiento SCIM.
- **Personalización de marca** — define tu propio nombre, logo y favicon para el panel, la página de login y la pestaña del navegador, desde Sistema → Marca.

## Estrellas

<a href="https://www.star-history.com/?repos=litepodsh%2Flitepod&type=date&legend=top-left">
 <picture>
   <source media="(prefers-color-scheme: dark)" srcset="https://api.star-history.com/chart?repos=litepodsh/litepod&type=date&theme=dark&legend=top-left" />
   <source media="(prefers-color-scheme: light)" srcset="https://api.star-history.com/chart?repos=litepodsh/litepod&type=date&legend=top-left" />
   <img alt="Star History Chart" src="https://api.star-history.com/chart?repos=litepodsh/litepod&type=date&legend=top-left" />
 </picture>
</a>

## Licencia

Litepod usa la [Apache License 2.0](LICENSE), excepto el código en directorios llamados `ee/`, que está cubierto por la [Litepod Enterprise License](LICENSE_EE.md).

<div align="center">
  <sub><a href="https://litepod.sh">litepod.sh</a></sub>
</div>
