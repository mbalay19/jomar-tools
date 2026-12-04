# Registro de cambios

Los cambios relevantes de cada versión de las herramientas de Jomar. Las
versiones siguen el esquema `MAYOR.MENOR.PARCHE` y cada una se publica con
un tag `vX.Y.Z`.

## [0.2.0] - 2026-12-04

### Novedades

- **Escáner de red** (sección 7): inventario de los dispositivos de la red
  local, que solo se lanza a petición y con confirmación.
  - Descubrimiento por ping, tabla ARP y, en el modo a fondo, ARP dirigido.
  - Nombre por DNS inverso y NetBIOS, fabricante por la MAC (con la tabla
    del IEEE incrustada) y aviso de las MAC aleatorias.
  - Prueba de puertos TCP y clasificación: router, servidor, PC Windows,
    impresora, NAS, cámara, móvil o desconocido.
  - Impresoras: modelo, número de serie y nivel de los consumibles por SNMP
    o IPP.
  - Carpetas compartidas visibles con la sesión actual y detección de
    SMB 1.
  - Alertas: servicios de administración expuestos (RDP, SMB, SQL Server,
    WinRM), SMB 1 activado, consumibles por debajo del 15 %, dispositivos
    que no están en la lista de conocidos y conflictos de direcciones.
  - Tabla ordenable y filtrable, con el detalle de cada dispositivo.
  - Es de solo lectura: no escribe en ningún dispositivo, no prueba
    contraseñas y no busca vulnerabilidades.
- El informe incluye el inventario si se ha escaneado en la sesión, y
  `--report --escanear-red` lo hace sin interfaz. El JSON gana la clave
  `escaneo_red`; el esquema sigue en la versión 1.
- Sección `[escaner]` en `jomar-diag.toml`: subredes extra, exclusiones,
  puertos, esperas, comunidad SNMP y lista de dispositivos conocidos.
- Alerta cuando la red local usa direcciones públicas en lugar de un rango
  privado.

### Cambios

- El menú tiene una sección más: de «Dominio / Entra ID» en adelante, los
  números se desplazan una posición. Los atajos `7`, `8` y `9` llevan ahora
  a Escáner de red, Dominio / Entra ID y Usuarios.

### Correcciones

- Las impresoras con puerto TCP/IP, WSD o IPP se reconocen como
  impresoras de red y se muestra su dirección.
- La temperatura, el desgaste y las horas de los discos NVMe se leen del
  propio disco, sin necesidad de administrador. Si un disco no informa de
  estos contadores, se dice en lugar de no mostrar nada.
- La memoria soldada a la placa se indica como no ampliable, sin ranuras
  libres ni máximo, y sus chips se agrupan en una línea.
- En los usuarios locales, el último inicio de las cuentas vinculadas a
  una cuenta de Microsoft se toma del último uso de su perfil, y los datos
  que Windows no conoce se muestran con una raya en lugar de «nunca» o
  «hace 0 días».
- Las tareas programadas que Windows crea por usuario ya no aparecen entre
  las ajenas a Windows.

## [0.1.0] - 2026-12-04

Primera versión de **jomar-diag**, el diagnóstico portable de equipos
Windows.

### Interfaz

- Interfaz de terminal con cabecera (equipo, usuario, insignia ADMIN o
  SIN ADMIN, unión a Entra ID o a un dominio y hora), menú de secciones y
  barra de atajos.
- Se adapta a la consola clásica y a Windows Terminal; la tecla `w` reabre
  la herramienta en Windows Terminal si está instalado.
- La tecla `a` la relanza como administrador en una ventana aparte.
- Funciona sin administrador: lo que Windows no deja leer se marca como
  «requiere administrador» en lugar de fallar.

### Secciones

- **Resumen**: sistema, tiempo encendido, uso de CPU, memoria y discos,
  procesos principales y panel de alertas.
- **CPU** y **Memoria**: uso en vivo con historial, por hilo y por proceso.
- **Discos**: volúmenes y salud de los discos físicos (temperatura,
  desgaste y horas de uso como administrador).
- **Procesos**: tabla ordenable y filtrable, detalle y finalización con
  confirmación.
- **Red**: interfaces, configuración IP, Wi-Fi, prueba de conectividad a
  los servicios de la empresa, unidades de red, proxy y puertos en escucha.
- **Dominio / Entra ID**: unión a Active Directory y a Entra ID, tenant,
  dispositivo e inscripción en MDM.
- **Usuarios**: usuario actual, sesiones, cuentas locales, administradores
  y perfiles en disco.
- **Seguridad**: Defender, antivirus registrado, firewall, BitLocker, UAC,
  arranque seguro, TPM, reinicio pendiente y actualizaciones.
- **Hardware**: fabricante, modelo y número de serie, BIOS, placa,
  procesador, memoria, gráficos, pantallas, batería, impresoras y
  dispositivos con problemas.
- **Software**: versión y activación de Windows, Microsoft 365 y programas
  instalados con búsqueda.
- **Servicios / Inicio**: servicios automáticos detenidos, programas de
  inicio y tareas programadas ajenas a Windows.
- **Eventos**: apagados inesperados y pantallazos azules de 30 días, y
  errores del sistema y de aplicaciones de 24 horas.
- **Exportar**: informe del equipo en `.txt` y `.json`.

### Informes

- Informe en dos ficheros con el mismo nombre (`EQUIPO_AAAAMMDD_HHMMSS`):
  un `.txt` legible en el Bloc de notas y un `.json` para consolidar el
  inventario, con el esquema descrito en `docs/informe-json.md`.
- Se guardan en la carpeta `informes` junto al ejecutable, o en el
  directorio actual si ahí no se puede escribir.
- Modo sin interfaz: `jomar-diag --report [--out <DIR>] [--solo-json |
  --solo-txt]`, con códigos de salida 0, 1 y 2.

### Configuración

- Fichero opcional `jomar-diag.toml` junto al ejecutable para elegir los
  destinos de la prueba de conectividad.
