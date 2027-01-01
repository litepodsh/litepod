# Puertos TCP adicionales en el panel

Alternativa experimental a la edición manual: desde el directorio de `podman-compose-prod.yml`, como propietario rootless, ejecuta `python3 /ruta/apps/scripts/relay-ports.py 5222:ID:chat:5222` o usa `8448:https`. Requiere PyYAML y podman-compose. Por defecto solo previsualiza. `--apply` valida el Compose, guarda una copia y solicita recrear el servicio; puede interrumpir conexiones. Si falla la recreación, restaura la copia indicada y vuelve a levantar el servicio. No hay reversión automática.

Para Compose en un único servidor SSH con Private Relay. Tras configurar el panel, vuelve a desplegar la aplicación. Si el servicio no usa red de host y no tiene el puerto publicado, Podman asigna un puerto en loopback automáticamente. Revisa las publicaciones existentes: Litepod no las hace privadas. No hace falta abrir el firewall remoto.

El asistente consulta el estado cada cinco segundos mientras está abierto. «En escucha» no comprueba el destino. Si SSH rechaza un canal al recibir tráfico, revisa `AllowTcpForwarding` y `PermitOpen`. El mínimo mostrado corresponde al servidor remoto, no al panel.

En modo rootless, el usuario SSH debe ser el propietario de los contenedores. En cada host Linux comprueba `sysctl net.ipv4.ip_unprivileged_port_start`: el puerto publicado en ese host debe alcanzar ese mínimo. El puerto interno puede ser inferior (por ejemplo, `127.0.0.1:18443:443`). No hace falta bajar el límite. El túnel requiere que SSH permita el reenvío TCP a la dirección de loopback remota.

En el Compose del **panel**, integra este ejemplo en el servicio `app`, reemplaza `ID` por el ID de la aplicación y `chat` por el nombre del servicio remoto y recrea el contenedor de la API:

```yaml
services:
  app:
    environment:
      LITEPOD_TCP_RELAYS: "5222:ID:chat:5222"
    ports:
      - "127.0.0.1:5222:5222/tcp"
```

Prueba el protocolo desde el panel antes de cambiar la IP local por la interfaz pública deseada. Restringe el firewall y configura autenticación y TLS en el servicio: SSH cifra solo el tramo panel–servidor. El puerto TCP no pasa por Caddy ni obtiene certificados automáticamente. Para HTTPS en otro puerto externo, publica ese puerto hacia el 443 de Caddy (por ejemplo `8448:443/tcp`) y configura el dominio HTTPS habitual; esa publicación comparte todos los dominios del listener.

Formato: `puerto_panel:ID:servicio:puerto_contenedor`, separado por comas. No uses puertos repetidos, privilegiados, 6001, 43000–43999 ni otros puertos ocupados. Una lista inválida desactiva todos los reenvíos adicionales. En instalaciones nativas el túnel hereda LITEPOD_LISTEN_ADDRESS; no cambies la interfaz de la API para hacer público el puerto.

El supervisor consulta Podman al iniciar y después de cada ciclo espera 30 segundos. Puede haber retraso al detener o cambiar una aplicación. Para revocar el acceso inmediatamente, bloquea el puerto, elimina la regla y la publicación del panel y recrea la API. No admite UDP ni grupos de servidores.
