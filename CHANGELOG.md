# Registro de cambios

Los cambios relevantes de cada versión de las herramientas de Jomar. Las
versiones siguen el esquema `MAYOR.MENOR.PARCHE` y cada una se publica con
un tag `vX.Y.Z`.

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
