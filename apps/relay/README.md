# Relay UDP experimental

Hasta 64 servicios por túnel IPv4 sin TUN ni cambios de rutas. Usa el mismo binario en ambos extremos. El panel genera Compose, no instala agentes.

## Supervisor de la API (opcional)

En instalaciones con el directorio del stack montado y `stack_env_file` configurado, la API nueva lee al arrancar `udp-relays.conf` junto al `.env`. Guarda solo el valor de las reglas, en una línea sin comillas ni prefijo. Sin archivo no se activa. Para desactivar, retira el archivo y reinicia. El updater conserva el montaje: no hace falta reinstalar. Esto no publica puertos del host ni instala el agente. En redes bridge aún falta exponer el transporte de forma independiente del contenedor de la API.

Alternativa: tras los pasos 1 y 2, configura esta variable en la API y reiníciala. Tiene prioridad sobre el archivo, incluso vacía (desactiva):

    LITEPOD_UDP_RELAYS="server-id@192.0.2.10:51820=29000:app-id:game:9000,29001:app-id:chat:9001"

Sustituye los IDs y la IPv4 del panel. Separa servidores con punto y coma. Cada regla es puerto local del panel:aplicación:servicio:puerto interno. No repitas puertos UDP. Solo el túnel escucha en todas las interfaces; los servicios quedan en loopback de la API. Se requiere SSH con Private Relay, despliegue activo y publicación Podman exclusivamente en 127.0.0.1. Los cambios de destino se revisan cada 30 segundos y reinician el grupo, perdiendo las sesiones. El estado refleja el heartbeat, no la salud del servicio. Para desactivar, retira la variable y reinicia la API.

## Preparación y alternativa manual (paso 3 solo sin supervisor)

1. Compila en cada plataforma desde la raíz con `just relay build --release --locked`. Instala apps/relay/target/release/litepod-relay en el PATH del usuario sin privilegios de ambos hosts, también para sesiones SSH no interactivas.
2. En el servidor privado, añade al servicio la publicación UDP «127.0.0.1:19000:9000/udp» y despliega. Verifica con podman port que solo escucha en loopback. Usa un puerto libre permitido por ip_unprivileged_port_start y >=1024.
3. Define un alias SSH (ejemplo: privado) con clave del host verificada previamente. Desde apps/relay en el host del panel ejecuta:

    python3 bootstrap.py privado 192.0.2.10 29000 19000 --wg 51820

Sustituye la dirección de ejemplo por la IPv4 del panel alcanzable desde el agente. Permite UDP 51820 hacia el panel. El servicio escucha en 127.0.0.1:29000 por defecto. No uses --bind con una IP pública sin limitar el acceso en el firewall y evaluar amplificación UDP. El proceso debe compartir el espacio de red donde escucha el puerto correspondiente.

El canal SSH intercambia claves públicas efímeras y permanece abierto. Al perder un proceso se reinicia el par, con espera creciente y aleatoria. Se pierden las sesiones. Detén el supervisor con Ctrl+C. Los contadores en stderr se reinician por proceso; active indica heartbeat, no salud del destino. Límite de 256 sesiones y 1092 bytes de carga UDP. No conserva la IP del cliente en el destino.

## Validación

Desde la raíz: just relay test --release --locked y just -f apps/Justfile ui-test relay-ports. Tras compilar, desde apps/relay: python3 smoke.py y uv run --with asyncssh python ssh_smoke.py (Python 3.11+). La segunda prueba mata al agente y exige una respuesta tras reiniciar.

En Linux rootless: python3 podman_smoke.py IMAGEN_NODE_LOCAL. Esta prueba solo verifica la publicación UDP. Antes de producción faltan la prueba integrada en Linux entre hosts con NAT, pérdida y carga sostenida, y validar de extremo a extremo el arranque desde la API.
