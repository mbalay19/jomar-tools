# jomar-tools

Herramientas internas de Jomar para el diagnóstico y el mantenimiento de los
equipos Windows.

La primera es **jomar-diag**: un único ejecutable que se lleva en un pen, se
lanza en cualquier puesto y enseña en una pantalla navegable el estado del
equipo. No instala nada, no escribe en el registro y no deja nada en el
equipo, salvo el informe que se guarda en el propio pen.

- [Qué muestra](#qué-muestra)
- [Uso desde el pen](#uso-desde-el-pen)
- [Escáner de red](#escáner-de-red)
- [Informes](#informes)
- [Configuración](#configuración-jomar-diagtoml)
- [Compilar](#compilar)
- [Publicar una versión](#publicar-una-versión)
- [Estructura del repositorio](#estructura-del-repositorio)

## Qué muestra

La cabecera indica siempre el nombre del equipo, el usuario, si la
herramienta se ejecuta como administrador (`ADMIN` o `SIN ADMIN`) y a qué
está unido el equipo (Entra ID, dominio o grupo de trabajo).

| Nº | Sección            | Contenido |
|----|--------------------|-----------|
| 1  | Resumen            | Sistema, tiempo encendido, uso de CPU, memoria y discos, los cinco procesos que más consumen y las **alertas**. |
| 2  | CPU                | Modelo, núcleos, frecuencia, historial de uso y carga de cada hilo. |
| 3  | Memoria            | RAM y paginación con historial, y los procesos que más memoria usan. |
| 4  | Discos             | Volúmenes con su ocupación y salud de los discos físicos. |
| 5  | Procesos           | Tabla ordenable y filtrable, con el detalle de cada proceso y la opción de finalizarlo. |
| 6  | Red                | Interfaces y tráfico, IP, puerta de enlace y DNS, Wi-Fi, prueba de conexión a los servicios de la empresa, unidades de red, proxy y puertos en escucha. |
| 7  | Escáner de red     | Inventario de los dispositivos de la red local: dirección, fabricante, nombre, tipo, puertos abiertos, consumibles de las impresoras y carpetas compartidas. Solo se lanza a petición. |
| 8  | Dominio / Entra ID | Unión a Active Directory y a Entra ID, tenant, identificador del dispositivo e inscripción en Intune. |
| 9  | Usuarios           | Usuario actual, sesiones abiertas, cuentas locales, administradores del equipo y perfiles en disco. |
| 10 | Seguridad          | Defender, antivirus registrado, firewall, BitLocker, UAC, arranque seguro, TPM, reinicio pendiente y últimas actualizaciones. |
| 11 | Hardware           | Fabricante, modelo y **número de serie**, BIOS, placa, procesador, módulos de memoria, gráficos y pantallas, batería, impresoras y dispositivos con problemas. |
| 12 | Software           | Versión y activación de Windows, Microsoft 365 y programas instalados. |
| 13 | Servicios / Inicio | Servicios automáticos detenidos, programas que arrancan con la sesión y tareas programadas que no son de Windows. |
| 14 | Eventos            | Apagados inesperados y pantallazos azules de los últimos 30 días, y errores del sistema y de las aplicaciones de las últimas 24 horas. |
| 15 | Exportar           | Genera el informe del equipo. |

Las alertas del Resumen avisan de: memoria por encima del 90 %, discos con
menos del 10 % libre, más de 14 días sin reiniciar, CPU alta sostenida,
protección en tiempo real de Defender apagada, firewall apagado, reinicio
pendiente, discos físicos con problemas, BitLocker desactivado en un disco
fijo, dispositivos con error, restos de un antivirus de terceros y red local
con direcciones públicas.

## Uso desde el pen

1. Copia `jomar-diag.exe` al pen (y, si quieres, un `jomar-diag.toml` a su
   lado).
2. En el equipo que quieras revisar, haz doble clic sobre el ejecutable.

### Aviso de SmartScreen

El ejecutable no está firmado digitalmente, así que la primera vez que se
abre en un equipo Windows puede mostrar la pantalla azul «Windows protegió
su PC». Pulsa **Más información** y después **Ejecutar de todas formas**.
Si quieres comprobar antes que el fichero es el publicado, compara su huella
con la de `jomar-diag.exe.sha256`:

```powershell
Get-FileHash .\jomar-diag.exe -Algorithm SHA256
```

### Teclas

| Tecla                 | Acción |
|-----------------------|--------|
| `↑` `↓` (o `j` `k`)   | Moverse por el menú o desplazar el contenido. |
| `Enter` o `→`         | Entrar en el contenido de la sección. |
| `Esc` o `←`           | Volver al menú. |
| `1` – `9`             | Saltar a una de las nueve primeras secciones. |
| `PgUp` `PgDn` `Inicio` `Fin` | Desplazarse más deprisa. |
| `r`                   | Volver a recoger los datos de la sección. |
| `e`                   | Generar el informe. |
| `o`                   | Abrir la carpeta del último informe. |
| `a`                   | Relanzar como administrador. |
| `w`                   | Reabrir en Windows Terminal. |
| `?`                   | Ayuda. |
| `q`                   | Salir. |

En **Procesos**: `/` filtra por nombre o PID, `c` `m` `n` `p` ordenan por
CPU, memoria, nombre o PID, y `k` finaliza el proceso seleccionado (pide
confirmación). En **Software**: `/` busca por programa o editor. En
**Escáner de red**: `s` escanea, `d` escanea a fondo, `v` incluye o no las
redes virtuales, `Enter` abre el detalle de un dispositivo, `/` filtra e
`i` `m` `f` `n` `t` `p` `l` ordenan por IP, MAC, fabricante, nombre, tipo,
puertos o latencia.

### Consola clásica y Windows Terminal

La herramienta funciona en las dos. En la consola clásica (la ventana negra
de siempre) usa un juego de símbolos más sencillo, porque su fuente no los
tiene todos. Si el equipo tiene Windows Terminal instalado, el pie de la
pantalla ofrece la tecla `w` para reabrirla ahí, donde se ve mejor.

### Como administrador

Sin administrador la herramienta funciona igual, pero Windows no deja leer
algunos datos, que aparecen como «requiere administrador». Pulsa `a` y
acepta el aviso de Windows: se abre una ventana nueva, ya elevada, y la
anterior se cierra.

Lo que se gana como administrador:

| Sección   | Dato |
|-----------|------|
| Discos    | Desgaste y horas de uso de los discos que no son NVMe (los NVMe los dan sin administrador). |
| Seguridad | Estado de BitLocker de cada volumen. |
| Seguridad | Estado del chip TPM. |

Como administrador no se ven las unidades de red que el usuario tiene
conectadas (Windows las asocia a su sesión sin elevar), y no se ofrece la
tecla `w`.

## Escáner de red

La sección 7 hace un inventario de lo que hay conectado a la red local del
equipo. **Nunca se lanza sola**: hay que pulsar `s` y contestar que sí a una
pregunta que dice cuántas direcciones se van a comprobar y de qué red.

> **Úsalo solo en redes de Jomar o en las que tengas autorización.**
> Escanear una red ajena puede ser ilegal y, como poco, es de mala
> educación.

### Qué hace

1. Envía un ping a cada dirección de la subred y lee la tabla ARP de
   Windows, que da la MAC también de lo que no contesta al ping.
2. Averigua el nombre de cada dispositivo por DNS inverso y por NetBIOS, y
   su fabricante por la MAC. Las MAC aleatorias de móviles y portátiles se
   marcan como tales en lugar de atribuirles un fabricante.
3. Prueba una lista corta de puertos TCP y, con eso, clasifica cada
   dispositivo: router, servidor, PC Windows, impresora, NAS, cámara,
   móvil o desconocido.
4. A las impresoras les pregunta por SNMP (o por IPP, si no contestan) el
   modelo, el número de serie y el nivel de los consumibles.
5. En los equipos que comparten carpetas, lista las que ve el usuario
   actual y comprueba si aceptan el protocolo SMB 1.

Una red de 254 direcciones tarda menos de diez segundos. El progreso se ve
en pantalla y `Esc` lo cancela conservando lo encontrado. No hace falta
administrador.

El escaneo **a fondo** (`d`) pregunta además por ARP a cada dirección que
no ha dado señales de vida. Encuentra algún equipo más, pero tarda unos
segundos extra por cada tanda de direcciones vacías.

### Alertas

- Servicios de administración accesibles desde la red: escritorio remoto
  (3389), carpetas compartidas (445), SQL Server (1433) y WinRM (5985).
- Equipos con SMB 1 activado.
- Consumibles de impresora por debajo del 15 %.
- Dispositivos que no están en la lista de conocidos (si se ha definido).
- Posibles conflictos de direcciones: una IP que responde con dos MAC.

### Lo que no hace

Es de solo lectura, sin excepciones: no escribe en ningún dispositivo, no
prueba contraseñas ni usa más credenciales que las de la sesión de Windows
del usuario, no prueba más comunidad SNMP que la configurada y no busca
vulnerabilidades.

Las redes de adaptadores virtuales y de VPN (Hyper-V, WSL, WireGuard,
OpenVPN…) quedan fuera salvo que se pida con `v`. Por encima de 1024
direcciones pide una segunda confirmación, y por encima de 65 536 no
escanea.

## Informes

La tecla `e` (o la sección 15) genera un informe con todo lo que recoge la
herramienta. Mientras termina de reunir los datos muestra el progreso, y al
acabar indica dónde lo ha guardado; con `o` se abre esa carpeta. Si en la
sesión se ha escaneado la red, el inventario va incluido.

- **Dónde quedan**: en la carpeta `informes` junto al ejecutable, es decir,
  en el pen. Si ahí no se puede escribir (pen protegido contra escritura),
  se guardan en el directorio actual y la herramienta lo avisa.
- **Nombre**: `EQUIPO_AAAAMMDD_HHMMSS`, con dos ficheros:
  - `.txt`: para leerlo, en el Bloc de notas o donde sea. Lleva la
    identificación del equipo, las alertas y todas las secciones, e indica
    cuáles están incompletas si se generó sin administrador.
  - `.json`: los mismos datos estructurados, para consolidar un inventario.
    Su formato está descrito en [docs/informe-json.md](docs/informe-json.md).

> **Los informes contienen datos personales y del equipo**: nombres de
> usuario y sus identificadores (SID), número de serie, identificadores del
> tenant y del dispositivo en Entra ID, programas instalados, direcciones
> de red y procesos en ejecución. Guárdalos con cuidado, no los dejes en un
> pen que circule y no los compartas fuera del departamento de IT.

### Sin interfaz

Para lanzarlo desde un script:

```
jomar-diag --report [--out <DIR>] [--solo-json | --solo-txt] [--escanear-red]
```

| Opción        | Efecto |
|---------------|--------|
| `--report`    | Recoge todos los datos, escribe el informe, imprime dónde y termina. |
| `--out <DIR>` | Guarda el informe en esa carpeta. Si no se puede escribir en ella, no se usa ninguna otra. |
| `--solo-json` | Escribe solo el `.json`. |
| `--solo-txt`  | Escribe solo el `.txt`. |
| `--escanear-red` | Escanea además la red local y la incluye en el informe. Sin esta opción el informe no toca la red. Si la red supera el límite de direcciones, no la escanea y lo avisa. |

| Código de salida | Significado |
|------------------|-------------|
| 0 | Informe escrito y todas las sondas respondieron. |
| 1 | Informe escrito, pero alguna sonda falló (se detalla al final del `.txt`). |
| 2 | No se pudo escribir el informe, o las opciones no son válidas. |

Que un dato requiera administrador o no exista en el equipo no cuenta como
fallo. `jomar-diag --help` muestra estas opciones y `jomar-diag --version`,
la versión.

## Configuración: `jomar-diag.toml`

Es opcional. Si existe un fichero `jomar-diag.toml` junto al ejecutable, la
herramienta lo lee al arrancar; si falta, usa los valores por defecto, y si
tiene errores lo avisa en el pie de la pantalla y también usa los valores
por defecto.

Hoy configura la prueba de conectividad de la sección Red:

```toml
[conectividad]
# Destinos que se prueban, como «host» o «host:puerto».
hosts = [
    "login.microsoftonline.com",
    "outlook.office365.com",
    "jomarempuriabrava.com",
    "servidor.ejemplo.local:8080",
]
# Puerto para los destinos que no indican uno.
puerto = 443
# Tiempo máximo de espera por destino, en milisegundos (entre 200 y 30000).
tiempo_espera_ms = 3000
```

| Opción             | Por defecto | Descripción |
|--------------------|-------------|-------------|
| `hosts`            | `login.microsoftonline.com`, `graph.microsoft.com`, `businesscentral.dynamics.com`, `outlook.office365.com`, `jomarempuriabrava.com` y `github.com` | Destinos de la prueba de conexión TCP. |
| `puerto`           | `443`       | Puerto de los destinos que no llevan uno propio. |
| `tiempo_espera_ms` | `3000`      | Espera máxima por destino. |

Las opciones que no se indiquen conservan su valor por defecto.

### Escáner de red

```toml
[escaner]
# Subredes que escanear además de las de los adaptadores.
subredes_extra = ["192.168.10.0/24"]
# Direcciones o subredes que no se tocan nunca.
excluir = ["192.168.1.250", "192.168.1.128/28"]
# Escanear también las redes de adaptadores virtuales y de VPN.
incluir_virtuales = false
# Puertos TCP que se prueban en cada dispositivo.
puertos = [22, 80, 135, 139, 443, 445, 515, 554, 631, 1433, 3389, 5985,
           7045, 7046, 7047, 7048, 8080, 9100]
# Esperas, en milisegundos.
tiempo_ping_ms = 700
tiempo_puerto_ms = 300
# Comunidad SNMP de solo lectura de las impresoras. Es la única que se prueba.
comunidad_snmp = "public"
# Listar también los recursos administrativos (C$, ADMIN$…).
recursos_administrativos = false
# Direcciones a partir de las cuales se pide una segunda confirmación.
limite_direcciones = 1024
# Operaciones de red simultáneas (entre 4 y 128).
paralelismo = 64

# Dispositivos conocidos. Con esta lista, el escáner pone nombre a cada uno
# y avisa de los que no figuran en ella.
[[escaner.conocidos]]
mac = "00:80:77:11:22:33"
nombre = "Etiquetadora"
ubicacion = "Almacén"

[[escaner.conocidos]]
mac = "A8-41-F4-09-81-3E"
nombre = "Portátil de sistemas"
```

| Opción                     | Por defecto | Descripción |
|----------------------------|-------------|-------------|
| `subredes_extra`           | ninguna     | Subredes añadidas, como `a.b.c.d/n`. |
| `excluir`                  | ninguna     | Direcciones o subredes que no se escanean. |
| `incluir_virtuales`        | `false`     | Incluir las redes virtuales y de VPN. |
| `puertos`                  | los 18 del ejemplo | Puertos TCP que se prueban. |
| `tiempo_ping_ms`           | `700`       | Espera de cada ping. |
| `tiempo_puerto_ms`         | `300`       | Espera de cada intento de conexión. |
| `comunidad_snmp`           | `public`    | Comunidad SNMP de solo lectura. |
| `recursos_administrativos` | `false`     | Listar también los recursos acabados en `$`. |
| `limite_direcciones`       | `1024`      | A partir de aquí se pide otra confirmación (y `--escanear-red` no escanea). |
| `paralelismo`              | `64`        | Operaciones de red simultáneas. |
| `conocidos`                | ninguno     | Lista de dispositivos: `mac`, `nombre` y, opcional, `ubicacion`. |

## Compilar

Requisitos:

- Windows 10 u 11 de 64 bits.
- [Rust](https://rustup.rs) estable y reciente (se desarrolla con la
  versión 1.100), con el objetivo `x86_64-pc-windows-msvc`.
- Las herramientas de compilación de Visual Studio (carga de trabajo
  «Desarrollo para el escritorio con C++»), que aportan el enlazador y el
  compilador de recursos.

```powershell
cargo build --release -p jomar-diag
```

El ejecutable queda en `target\release\jomar-diag.exe`. Se enlaza con el
CRT estático (lo fija `.cargo/config.toml`), de modo que no necesita el
Visual C++ Redistributable en el equipo donde se use.

Antes de cada commit tienen que pasar las tres comprobaciones, que son las
mismas que ejecuta la integración continua en Windows y en Linux:

```powershell
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

El proyecto también compila en Linux, donde las consultas a Windows
responden «no disponible»; sirve para ejecutar los tests de la lógica en
cualquier máquina.

## Publicar una versión

1. Sube la versión en el `Cargo.toml` de la raíz (`[workspace.package]`,
   campo `version`) y ejecuta `cargo build` para que se actualice
   `Cargo.lock`.
2. Añade al principio de `CHANGELOG.md` una sección `## [X.Y.Z] - AAAA-MM-DD`
   con los cambios. Ese texto será la descripción de la versión en GitHub.
3. Haz commit de esos cambios en `main`.
4. Crea el tag y súbelo:

   ```powershell
   git tag vX.Y.Z
   git push origin main
   git push origin vX.Y.Z
   ```

Al recibir el tag, la integración continua repite las comprobaciones,
compila en release y publica una versión en GitHub con `jomar-diag.exe` y
su huella `jomar-diag.exe.sha256`. Si el tag no coincide con la versión de
`Cargo.toml`, o el `CHANGELOG.md` no tiene la sección de esa versión, la
publicación se detiene.

## Estructura del repositorio

```
.cargo/config.toml          Enlace estático del CRT en Windows.
.github/workflows/build.yml Integración continua y publicación de versiones.
apps/jomar-diag/            La herramienta de diagnóstico.
  assets/                   Icono y sus dibujos de origen.
  src/                      Interfaz, sondas, informe y línea de órdenes.
crates/jomar-core/          Librería compartida por todas las herramientas:
                            consultas a Windows, sondas, alertas, formato,
                            informes y configuración.
  datos/oui.tsv             Tabla de fabricantes de tarjetas de red (IEEE).
docs/informe-json.md        Esquema del informe JSON.
CHANGELOG.md                Cambios de cada versión.
```

### Tabla de fabricantes de tarjetas de red

El escáner deduce el fabricante de cada dispositivo de los tres primeros
bytes de su MAC, con el registro público del IEEE. La tabla está en
`crates/jomar-core/datos/oui.tsv` (un prefijo y un nombre por línea) y se
incrusta comprimida en el ejecutable al compilar; ocupa unos 0,4 MB.

Para actualizarla, una o dos veces al año:

```powershell
pwsh crates/jomar-core/datos/actualizar-oui.ps1
cargo test -p jomar-core oui
```

El script descarga el registro del IEEE y reescribe `oui.tsv`; después hay
que hacer commit del fichero.

### Registro de diagnóstico de la propia herramienta

Si la herramienta se comporta de forma rara en un equipo, puede anotar lo
que hace en un fichero. Está desactivado por defecto y se activa con la
variable de entorno `JOMAR_DIAG_LOG`:

```powershell
$env:JOMAR_DIAG_LOG = "E:\jomar-diag.log"; .\jomar-diag.exe
```

## Icono de jomar-diag

El icono del ejecutable es `apps/jomar-diag/assets/jomar.ico`, que contiene
siete resoluciones. Cada una se rasteriza directamente desde un SVG de la
misma carpeta, sin escalar entre imágenes:

| Resolución               | SVG de origen  |
|--------------------------|----------------|
| 16 px                    | `jomar-16.svg` |
| 24 px                    | `jomar-24.svg` |
| 32 px                    | `jomar-32.svg` |
| 48, 64, 128 y 256 px     | `jomar.svg`    |

`jomar.svg` es el dibujo maestro. Los tres SVG pequeños son el mismo dibujo
con los bordes ajustados a píxeles enteros y la letra algo mayor, para que
se lea bien en la barra de tareas. Si se cambia cualquiera de ellos hay que
volver a generar `jomar.ico` con las siete resoluciones; `build.rs` se
limita a incrustar el `.ico` en el ejecutable.
