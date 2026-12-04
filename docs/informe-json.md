# Esquema del informe JSON de jomar-diag

`jomar-diag` guarda cada informe en dos ficheros con el mismo nombre base,
`EQUIPO_AAAAMMDD_HHMMSS`: un `.txt` para leer y un `.json` con los mismos
datos estructurados. Este documento describe el `.json`, pensado para
consolidar un inventario de los equipos.

- Codificación: UTF-8 sin BOM, con sangría de dos espacios.
- Versión del esquema descrita aquí: **1**.

## Compatibilidad

`schema_version` solo sube cuando un cambio rompe a quien lee el fichero:
quitar o renombrar un campo, cambiar su tipo o su significado. Añadir
campos o sondas nuevas **no** sube la versión, así que un lector debe
ignorar lo que no conozca.

## Raíz

| Campo            | Tipo            | Descripción |
|------------------|-----------------|-------------|
| `schema_version` | entero          | Versión de este esquema. Empieza en 1. |
| `tool`           | texto           | Siempre `"jomar-diag"`. |
| `tool_version`   | texto           | Versión de la herramienta que generó el informe. |
| `generated_at`   | texto           | Fecha de generación en ISO 8601 con zona horaria, p. ej. `2026-12-04T09:17:09+01:00`. |
| `equipo`         | objeto          | Identidad del equipo y de la ejecución. |
| `alertas`        | lista           | Alertas vigentes, con las críticas primero. |
| `en_vivo`        | objeto o `null` | Instantánea de CPU, memoria, volúmenes, red y procesos. `null` si no se pudo leer. |
| `sondas`         | objeto          | Una entrada por sonda; la clave es el identificador de la sonda. |
| `escaneo_red`    | objeto o `null` | Inventario de la red local. `null` si no se ha escaneado: el escaneo solo se hace a petición. Añadida en la versión 0.2.0 de la herramienta; los informes anteriores no traen la clave. |

## `equipo`

| Campo          | Tipo            | Descripción |
|----------------|-----------------|-------------|
| `id`           | texto           | Identificador estable del equipo (véase abajo). |
| `nombre`       | texto           | Nombre del equipo en Windows. |
| `numero_serie` | texto o `null`  | Número de serie del fabricante. |
| `fabricante`   | texto o `null`  | |
| `modelo`       | texto o `null`  | |
| `usuario`      | texto           | Usuario que ejecutó la herramienta. |
| `elevado`      | booleano        | `true` si se ejecutó como administrador. |
| `union`        | texto o `null`  | Resumen de la unión: `Entra √ Tenant`, `AD: dominio`, `Grupo de trabajo`… |

### Identificador del equipo

`id` es el número de serie y el nombre del equipo, en mayúsculas y unidos
por un guion bajo: `PF3ABC12_PUESTO-07`. Es la clave para juntar informes
del mismo equipo a lo largo del tiempo: sobrevive a una reinstalación de
Windows mientras se conserve el nombre, y distingue dos equipos que se
llamen igual.

Si el equipo no tiene número de serie (máquinas virtuales, equipos montados
por piezas) o no se pudo leer, el identificador es `SIN-SERIE_NOMBRE`. En
ese caso solo el nombre identifica al equipo.

## `alertas`

Cada elemento:

| Campo      | Tipo  | Descripción |
|------------|-------|-------------|
| `gravedad` | texto | `"critica"` o `"aviso"`. |
| `texto`    | texto | Descripción en castellano. |

## `sondas`

Cada sonda recoge un bloque de datos. Su entrada tiene siempre la misma
forma:

| Campo    | Tipo                    | Descripción |
|----------|-------------------------|-------------|
| `titulo` | texto                   | Nombre legible de la sonda. |
| `estado` | texto                   | Uno de los cuatro estados de abajo. |
| `motivo` | texto (opcional)        | Por qué no hay datos. Solo aparece cuando `estado` no es `ok`. |
| `datos`  | objeto, lista o `null`  | Los datos de la sonda; `null` cuando `estado` no es `ok`. |

### Estados

| `estado`         | Significado | Qué hacer |
|------------------|-------------|-----------|
| `ok`             | La sonda devolvió datos. Una lista vacía también es un dato: «no hay unidades de red». | |
| `requiere_admin` | Windows denegó el acceso. | Repetir el informe como administrador. |
| `no_aplica`      | El dato no existe en este equipo o edición de Windows. | Nada. |
| `error`          | La sonda falló o no terminó a tiempo. `motivo` lo explica. | Revisar. |

Al consolidar, `datos: null` con `requiere_admin` significa «no se sabe», no
«no tiene»: no debe pisar un dato bueno de un informe anterior.

### Sondas y forma de sus datos

Los nombres de los campos de `datos` son los de las estructuras de
`crates/jomar-core/src/types.rs`, que es la referencia exacta. Las fechas
van como texto `AAAA-MM-DD` o `AAAA-MM-DD HH:MM` en hora local, salvo donde
se indica; los tamaños, en bytes.

| Clave                | `datos`  | Contenido |
|----------------------|----------|-----------|
| `union`              | objeto   | Unión a AD (`ad`, `ad_nombre`), a Entra ID (`entra`: tenant, dispositivo, MDM) y controlador de dominio. |
| `usuario_actual`     | objeto   | Cuenta, SID y si el proceso está elevado. |
| `sesiones`           | lista    | Sesiones abiertas: usuario, dominio, estado y estación. |
| `usuarios_locales`   | lista    | Cuentas locales: estado, si es administrador, último inicio (segundos desde 1970; `null` si Windows no lo anota), `ultimo_uso_perfil` y contraseña. |
| `administradores`    | lista    | Miembros del grupo de administradores: cuenta, SID y tipo. |
| `perfiles`           | lista    | Perfiles en disco: carpeta, cuenta y último uso. |
| `defender`           | objeto   | Estado de Microsoft Defender, versiones y antigüedad de las firmas. |
| `antivirus`          | lista    | Antivirus registrados en el Centro de seguridad. |
| `firewall`           | lista    | Perfiles del firewall: nombre, `activado` y acciones por defecto. |
| `bitlocker`          | lista    | Volúmenes cifrables: unidad, tipo, `protegido` y estado de conversión. Requiere administrador. |
| `seguridad_sistema`  | objeto   | UAC, arranque seguro y reinicio pendiente con sus motivos. |
| `tpm`                | objeto   | Chip TPM: presente, versión, fabricante y estado. Requiere administrador. |
| `actualizaciones`    | lista    | Actualizaciones instaladas: identificador (KB), descripción y fecha. |
| `discos_fisicos`     | lista    | Discos: nombre, tipo, bus, tamaño, serie, firmware y `salud` (`Sano`, `Aviso`, `Malo`, `Desconocida`). |
| `fiabilidad_discos`  | lista    | Una entrada por disco (enlaza por `id`) con temperatura, desgaste, horas, errores y apagados bruscos; cada dato es `null` si el disco no lo informa. `falta_por_admin` indica que como administrador podría haber más. |
| `conectividad`       | lista    | Prueba TCP a cada destino: `host`, `puerto`, `latencia_ms` o `error`. |
| `config_red`         | lista    | Por adaptador con IP: direcciones (`ips`) con sus `mascaras`, puertas de enlace, DNS y DHCP. |
| `wifi`               | lista    | Adaptadores Wi-Fi y su conexión (SSID, señal, estándar, seguridad). Vacía si no hay Wi-Fi. |
| `unidades_red`       | lista    | Unidades de red: letra, ruta, `conectada` y `recordada`. |
| `proxy`              | objeto   | Proxy del sistema (WinHTTP) y del usuario. |
| `puertos`            | lista    | Puertos TCP en escucha: puerto, direcciones, PID y proceso. |
| `hardware`           | objeto   | `equipo` (fabricante, modelo, serie, UUID, chasis), `bios`, `placa` y `procesadores`. |
| `memoria_fisica`     | objeto   | Ranuras, máximo admitido y `modulos` (capacidad, tipo, velocidad, referencia). |
| `video`              | objeto   | `graficas` y `monitores`. |
| `baterias`           | lista    | Carga, estado, capacidad de fábrica y actual (mWh) y ciclos. Vacía en un sobremesa. |
| `impresoras`         | lista    | Nombre, puerto, controlador, si es la predeterminada, `en_red`, tipo de `conexion` (`TCP/IP`, `WSD`, `IPP`, `USB`…) y `direccion` en la red si se conoce. |
| `dispositivos`       | lista    | Dispositivos con problemas: nombre, clase, código y descripción. |
| `windows`            | objeto   | Nombre, edición, versión comercial, compilación y fecha de instalación. |
| `activacion`         | objeto   | `estado` (`Activado`, `SinLicencia`, `PeriodoDeGracia`, `Notificacion`, `Desconocido`), canal y final de la clave. |
| `office`             | objeto o `null` | Microsoft 365: productos, versión, canal y plataforma. `null` con estado `ok` significa que no está instalado. |
| `programas`          | lista    | Programas instalados: nombre, versión, editor, fecha y `origen` (`Equipo64`, `Equipo32`, `Usuario`). |
| `servicios`          | lista    | Servicios automáticos detenidos, con su código de salida y si arrancan bajo demanda. |
| `inicio`             | lista    | Programas de inicio: nombre, comando, origen y `desactivado`. |
| `tareas`             | lista    | Tareas programadas ajenas a Windows: nombre, ruta, estado, autor y acción. |
| `apagados`           | lista    | Apagados inesperados y pantallazos azules de los últimos 30 días. |
| `eventos_sistema`    | lista    | Errores del registro del sistema de las últimas 24 h, agrupados. |
| `eventos_aplicacion` | lista    | Errores del registro de aplicaciones de las últimas 24 h, agrupados. |

En las tres sondas de eventos cada elemento lleva `registro`, `proveedor`,
`id`, `nivel` (`Critico`, `Error`, `Aviso`, `Informacion`), `fecha` (segundos
desde 1970, UTC), `mensaje` y `veces`.

## `en_vivo`

Instantánea tomada en el momento del informe.

| Campo                | Tipo   | Descripción |
|----------------------|--------|-------------|
| `so_nombre`          | texto  | Nombre del sistema operativo. |
| `so_version`         | texto  | Versión y compilación. |
| `segundos_encendido` | entero | Tiempo desde el último arranque. |
| `cpu`                | objeto | `modelo`, `nucleos_fisicos`, `frecuencia_mhz`, `uso` (0–100) y `por_nucleo` (uso de cada hilo). |
| `memoria`            | objeto | `total`, `usada`, `swap_total` y `swap_usada`, en bytes. |
| `volumenes`          | lista  | `montaje`, `etiqueta`, `sistema_archivos`, `total`, `disponible`, `extraible` y `tipo`. |
| `interfaces`         | lista  | `nombre`, `mac`, `ips`, tráfico por segundo y totales, en bytes. |
| `procesos`           | lista  | Todos los procesos: `pid`, `nombre`, `cpu` (0–100), `memoria`, `ruta`, `usuario` y `segundos_activo`. |

Los porcentajes llevan una décima de precisión.

## `escaneo_red`

Resultado del escáner de red, cuando se ha lanzado desde la interfaz o con
`--escanear-red`.

| Campo          | Tipo     | Descripción |
|----------------|----------|-------------|
| `subredes`     | lista    | Subredes escaneadas, como `192.168.1.0/24`. |
| `direcciones`  | entero   | Direcciones comprobadas. |
| `duracion_ms`  | entero   | Lo que tardó el escaneo. |
| `cancelado`    | booleano | Se interrumpió: el inventario puede estar incompleto. |
| `profundo`     | booleano | Se usó el modo a fondo. |
| `dispositivos` | lista    | Dispositivos encontrados, por orden de dirección. |
| `alertas`      | lista    | Alertas de la red, con la misma forma que las de la raíz. |

Cada elemento de `dispositivos`:

| Campo              | Tipo             | Descripción |
|--------------------|------------------|-------------|
| `ip`               | texto            | Dirección IPv4. |
| `mac`              | texto o `null`   | MAC principal (`AA:BB:CC:DD:EE:FF`). `null` fuera de la red local. |
| `macs_vistas`      | lista            | Todas las MAC con las que ha respondido esa IP. Más de una apunta a un conflicto. |
| `mac_aleatoria`    | booleano         | La MAC no es la de fábrica (móviles y portátiles en Wi-Fi). |
| `fabricante`       | texto o `null`   | Según el registro del IEEE. `null` con MAC aleatoria o sin registrar. |
| `nombre_dns`       | texto o `null`   | Nombre por DNS inverso. |
| `nombre_netbios`   | texto o `null`   | Nombre NetBIOS del equipo. |
| `grupo`            | texto o `null`   | Grupo de trabajo o dominio NetBIOS. |
| `latencia_ms`      | entero o `null`  | Latencia del ping; `null` si no contesta al ping. |
| `puertos`          | lista            | Puertos TCP abiertos, de entre los probados. |
| `tipo`             | texto            | `Router`, `Servidor`, `PcWindows`, `Impresora`, `Nas`, `Camara`, `Movil` o `Desconocido`. |
| `es_este_equipo`   | booleano         | Es el equipo que ha hecho el escaneo. |
| `es_puerta_enlace` | booleano         | Es la puerta de enlace de la red. |
| `conocido`         | objeto o `null`  | Entrada de la lista de conocidos (`mac`, `nombre`, `ubicacion`), si figura en ella. |
| `impresora`        | objeto o `null`  | `origen` (`SNMP` o `IPP`), `descripcion`, `nombre`, `modelo`, `serie` y `consumibles` (`descripcion` y `nivel_pct`, de 0 a 100 o `null`). |
| `compartidos`      | objeto o `null`  | `acceso` (si dejó listarlos) y `recursos` (`nombre` y `comentario`). `null` si no comparte carpetas. |
| `smb1`             | booleano o `null`| Acepta SMB 1. `null` si no se pudo comprobar o no tiene el 445 abierto. |

## Ejemplo

```json
{
  "schema_version": 1,
  "tool": "jomar-diag",
  "tool_version": "0.2.0",
  "generated_at": "2026-12-04T09:17:09+01:00",
  "equipo": {
    "id": "PF3ABC12_PUESTO-07",
    "nombre": "PUESTO-07",
    "numero_serie": "PF3ABC12",
    "fabricante": "LENOVO",
    "modelo": "ThinkPad E15 Gen 4",
    "usuario": "maria",
    "elevado": false,
    "union": "Entra √ Jomar"
  },
  "alertas": [
    { "gravedad": "aviso", "texto": "Hay un reinicio pendiente" }
  ],
  "en_vivo": { "so_nombre": "Windows 11 Pro", "…": "…" },
  "sondas": {
    "bitlocker": {
      "titulo": "BitLocker",
      "estado": "requiere_admin",
      "motivo": "requiere administrador",
      "datos": null
    },
    "wifi": {
      "titulo": "Wi-Fi",
      "estado": "ok",
      "datos": []
    }
  },
  "escaneo_red": null
}
```
