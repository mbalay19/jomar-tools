//! Interpretación de valores que Windows devuelve codificados. Es lógica
//! pura, compartida por todos los sistemas y cubierta por tests.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::net::{Ipv4Addr, Ipv6Addr};

use crate::types::PuertoEscucha;

/// Estado de un antivirus según el `productState` de
/// `root\SecurityCenter2:AntiVirusProduct`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EstadoProducto {
    pub activado: bool,
    pub actualizado: bool,
}

/// Decodifica `productState`.
///
/// Microsoft no documenta el formato, pero es estable desde Windows Vista:
/// visto en hexadecimal son tres bytes `PPEEFF`, donde `PP` identifica el
/// tipo de proveedor, `EE` es el estado del motor (`0x10` y `0x11`
/// encendido; `0x00` y `0x01` apagado o caducado) y `FF` el de las firmas
/// (`0x00` al día, `0x10` desactualizadas). Ejemplos habituales:
/// `397568` = `0x061100` (Defender activo y al día), `393472` = `0x060100`
/// (Defender desactivado porque manda otro antivirus).
pub fn product_state(estado: u32) -> EstadoProducto {
    let motor = (estado >> 8) & 0xFF;
    let firmas = estado & 0xFF;
    EstadoProducto {
        activado: motor & 0x10 != 0,
        actualizado: firmas & 0x10 == 0,
    }
}

/// Convierte una fecha CIM de WMI (`AAAAMMDDHHMMSS.mmmmmm±UUU`) en
/// `AAAA-MM-DD HH:MM`. La hora ya viene en horario local del equipo.
/// Devuelve `None` si el texto no tiene ese formato o es la fecha vacía
/// que usa WMI para «nunca».
pub fn fecha_cim(texto: &str) -> Option<String> {
    let digitos = texto.get(..14)?;
    if !digitos.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let (anio, mes, dia) = (&digitos[..4], &digitos[4..6], &digitos[6..8]);
    let (hora, minuto) = (&digitos[8..10], &digitos[10..12]);
    let en_rango = |valor: &str, minimo: u32, maximo: u32| {
        valor
            .parse::<u32>()
            .is_ok_and(|n| (minimo..=maximo).contains(&n))
    };
    // 1601 es el origen de las fechas de Windows: indica «sin fecha».
    if !en_rango(anio, 1602, 9999)
        || !en_rango(mes, 1, 12)
        || !en_rango(dia, 1, 31)
        || !en_rango(hora, 0, 23)
        || !en_rango(minuto, 0, 59)
    {
        return None;
    }
    Some(format!("{anio}-{mes}-{dia} {hora}:{minuto}"))
}

/// Normaliza la fecha de `Win32_QuickFixEngineering.InstalledOn`, que llega
/// como `M/D/AAAA` (formato estadounidense, sea cual sea el idioma), a
/// `AAAA-MM-DD` para poder ordenarla. Si no tiene ese formato se devuelve
/// tal cual.
pub fn fecha_actualizacion(texto: &str) -> String {
    let texto = texto.trim();
    let partes: Vec<&str> = texto.split('/').collect();
    if let [mes, dia, anio] = partes[..]
        && let (Ok(mes), Ok(dia), Ok(anio)) =
            (mes.parse::<u32>(), dia.parse::<u32>(), anio.parse::<u32>())
        && (1..=12).contains(&mes)
        && (1..=31).contains(&dia)
        && (1980..=9999).contains(&anio)
    {
        return format!("{anio:04}-{mes:02}-{dia:02}");
    }
    texto.to_owned()
}

/// Descripción del nivel de UAC a partir de `ConsentPromptBehaviorAdmin`.
pub fn nivel_uac(consentimiento: Option<u32>) -> &'static str {
    match consentimiento {
        Some(0) => "eleva sin preguntar",
        Some(1) => "pide credenciales en el escritorio seguro",
        Some(2) => "notificar siempre",
        Some(3) => "pide credenciales",
        Some(4) => "pide confirmación",
        Some(5) => "notificar solo cambios de aplicaciones (por defecto)",
        Some(_) => "nivel desconocido",
        None => "sin configurar",
    }
}

/// Acción por defecto de un perfil de firewall (`DefaultInboundAction` y
/// `DefaultOutboundAction` de `MSFT_NetFirewallProfile`).
pub fn accion_firewall(valor: Option<i64>) -> &'static str {
    match valor {
        Some(2) => "permitir",
        Some(4) => "bloquear",
        // 0 = sin configurar: se aplica el valor de fábrica de Windows.
        Some(0) => "por defecto",
        _ => "desconocida",
    }
}

/// Nombre en castellano de un perfil de firewall.
pub fn perfil_firewall(nombre: &str) -> String {
    match nombre.to_ascii_lowercase().as_str() {
        "domain" => "Dominio".into(),
        "private" => "Privado".into(),
        "public" => "Público".into(),
        _ => nombre.to_owned(),
    }
}

/// Estado de conversión de BitLocker (`ConversionStatus`).
pub fn conversion_bitlocker(valor: Option<i64>) -> &'static str {
    match valor {
        Some(0) => "sin cifrar",
        Some(1) => "cifrado",
        Some(2) => "cifrando",
        Some(3) => "descifrando",
        Some(4) => "cifrado en pausa",
        Some(5) => "descifrado en pausa",
        _ => "desconocido",
    }
}

/// Tipo de volumen de BitLocker (`VolumeType`).
pub fn tipo_volumen_bitlocker(valor: Option<i64>) -> &'static str {
    match valor {
        Some(0) => "sistema",
        Some(1) => "datos",
        Some(2) => "extraíble",
        _ => "desconocido",
    }
}

/// Tipo de soporte de un disco físico (`MSFT_PhysicalDisk.MediaType`).
pub fn tipo_medio(valor: Option<i64>) -> &'static str {
    match valor {
        Some(3) => "HDD",
        Some(4) => "SSD",
        Some(5) => "memoria persistente",
        _ => "tipo desconocido",
    }
}

/// Bus por el que se conecta un disco (`MSFT_PhysicalDisk.BusType`).
pub fn tipo_bus(valor: Option<i64>) -> &'static str {
    match valor {
        Some(1) => "SCSI",
        Some(2) => "ATAPI",
        Some(3) => "ATA",
        Some(4) => "IEEE 1394",
        Some(5) => "SSA",
        Some(6) => "Fibre Channel",
        Some(7) => "USB",
        Some(8) => "RAID",
        Some(9) => "iSCSI",
        Some(10) => "SAS",
        Some(11) => "SATA",
        Some(12) => "SD",
        Some(13) => "MMC",
        Some(14 | 15) => "virtual",
        Some(16) => "espacios de almacenamiento",
        Some(17) => "NVMe",
        Some(18) => "SCM",
        Some(19) => "UFS",
        _ => "bus desconocido",
    }
}

/// Estado operativo de un disco (`MSFT_PhysicalDisk.OperationalStatus`).
pub fn estado_operativo_disco(valor: i64) -> &'static str {
    match valor {
        2 => "correcto",
        3 => "degradado",
        4 => "sobrecargado",
        5 => "fallo previsto",
        6 => "error",
        7 => "error irrecuperable",
        8 => "arrancando",
        9 => "deteniéndose",
        10 => "detenido",
        11 => "en servicio",
        12 => "sin contacto",
        13 => "comunicación perdida",
        0xD010 => "en línea",
        0xD011 => "no preparado",
        0xD012 => "sin soporte",
        0xD013 => "sin conexión",
        0xD014 => "soporte defectuoso",
        _ => "estado desconocido",
    }
}

/// Textos con los que los fabricantes dejan sin rellenar un campo del
/// SMBIOS (número de serie, SKU…).
const RELLENOS_SMBIOS: [&str; 12] = [
    "to be filled by o.e.m.",
    "to be filled by oem",
    "default string",
    "system serial number",
    "system product name",
    "system manufacturer",
    "not specified",
    "not applicable",
    "not available",
    "none",
    "unknown",
    "o.e.m.",
];

/// Devuelve el texto de un campo del SMBIOS, o vacío si es uno de los
/// rellenos de fábrica, solo ceros o solo símbolos.
pub fn limpiar_smbios(texto: &str) -> String {
    let limpio = texto.trim();
    let minusculas = limpio.to_lowercase();
    let sin_dato = RELLENOS_SMBIOS.contains(&minusculas.as_str())
        || limpio
            .chars()
            .all(|c| matches!(c, '0' | '-' | '.' | ' ' | 'x' | 'X' | 'f' | 'F'));
    if sin_dato {
        String::new()
    } else {
        limpio.to_owned()
    }
}

/// Tipo de equipo según `Win32_SystemEnclosure.ChassisTypes`.
pub fn tipo_chasis(valor: Option<i64>) -> &'static str {
    match valor {
        Some(3..=7 | 15 | 16 | 24) => "sobremesa",
        Some(8..=10 | 14) => "portátil",
        Some(11) => "dispositivo de mano",
        Some(12) => "base de acoplamiento",
        Some(13) => "todo en uno",
        Some(17 | 23 | 25 | 28 | 29) => "servidor",
        Some(30) => "tableta",
        Some(31 | 32) => "portátil convertible",
        Some(34..=36) => "mini PC",
        _ => "tipo desconocido",
    }
}

/// Tecnología de un módulo de memoria (`SMBIOSMemoryType`).
pub fn tipo_memoria(valor: Option<i64>) -> &'static str {
    match valor {
        Some(20) => "DDR",
        Some(21) => "DDR2",
        Some(24) => "DDR3",
        Some(26) => "DDR4",
        Some(27) => "LPDDR",
        Some(28) => "LPDDR2",
        Some(29) => "LPDDR3",
        Some(30) => "LPDDR4",
        Some(34) => "DDR5",
        Some(35) => "LPDDR5",
        _ => "tipo desconocido",
    }
}

/// Formato físico de un módulo de memoria (`FormFactor`).
pub fn formato_memoria(valor: Option<i64>) -> &'static str {
    match valor {
        Some(8) => "DIMM",
        Some(12) => "SODIMM",
        // Soldada a la placa: es lo habitual en los ultraportátiles.
        Some(11 | 13) => "soldada",
        _ => "",
    }
}

/// Fabricante de un monitor a partir de su código de tres letras (el
/// identificador PnP que va en el EDID). Los que no se conocen se dejan
/// con su código.
pub fn fabricante_monitor(codigo: &str) -> String {
    let nombre = match codigo.to_ascii_uppercase().as_str() {
        "ACI" | "AUS" => "ASUS",
        "ACR" => "Acer",
        "AOC" => "AOC",
        "APP" => "Apple",
        "AUO" => "AU Optronics",
        "BNQ" => "BenQ",
        "BOE" => "BOE",
        "CMN" => "Innolux",
        "DEL" => "Dell",
        "GSM" => "LG",
        "HPN" | "HWP" => "HP",
        "IVM" => "Iiyama",
        "LEN" => "Lenovo",
        "LGD" => "LG Display",
        "MSI" => "MSI",
        "NEC" => "NEC",
        "PHL" => "Philips",
        "SAM" => "Samsung",
        "SDC" => "Samsung Display",
        "SHP" => "Sharp",
        "SNY" => "Sony",
        "VSC" => "ViewSonic",
        _ => return codigo.to_owned(),
    };
    nombre.to_owned()
}

/// Estado de una batería (`Win32_Battery.BatteryStatus`).
pub fn estado_bateria(valor: Option<i64>) -> &'static str {
    match valor {
        Some(1) => "descargándose",
        Some(2) => "conectada a la corriente",
        Some(3) => "carga completa",
        Some(4) => "carga baja",
        Some(5) => "carga crítica",
        Some(6..=9) => "cargando",
        Some(11) => "parcialmente cargada",
        _ => "estado desconocido",
    }
}

/// Descripción de un código de problema del Administrador de dispositivos
/// (`ConfigManagerErrorCode`).
pub fn problema_dispositivo(codigo: u32) -> &'static str {
    match codigo {
        1 => "mal configurado",
        3 => "controlador dañado o memoria insuficiente",
        10 => "no puede iniciarse",
        12 => "sin recursos libres suficientes",
        14 => "necesita reiniciar el equipo",
        16 => "Windows no identifica todos sus recursos",
        18 => "hay que reinstalar el controlador",
        19 => "configuración del registro dañada",
        21 => "Windows lo está quitando",
        22 => "desactivado",
        24 => "no presente o mal instalado",
        28 => "sin controlador instalado",
        29 => "desactivado en el firmware",
        31 => "no funciona correctamente",
        32 => "controlador desactivado",
        33 => "Windows no sabe qué recursos necesita",
        34 => "requiere configuración manual",
        35 => "el firmware no le asigna recursos",
        37 => "el controlador no se pudo inicializar",
        38 => "queda cargada una copia anterior del controlador",
        39 => "controlador dañado o ausente",
        40..=42 => "problema de instalación o duplicado",
        43 => "detenido porque ha notificado problemas",
        44 => "detenido por una aplicación o servicio",
        45 => "no conectado",
        47 => "preparado para extraerlo",
        48 => "controlador bloqueado por incompatible",
        49 => "el registro del sistema está lleno",
        50 | 51 => "esperando a otro dispositivo",
        52 => "controlador sin firma digital válida",
        _ => "problema desconocido",
    }
}

/// Canal por el que se obtuvo la licencia de Windows, a partir de la
/// descripción de `SoftwareLicensingProduct` («Windows(R) Operating
/// System, OEM_DM channel»).
pub fn canal_licencia(descripcion: &str) -> &'static str {
    let descripcion = descripcion.to_uppercase();
    if descripcion.contains("OEM") {
        "OEM (de fábrica)"
    } else if descripcion.contains("RETAIL") {
        "comercial (retail)"
    } else if descripcion.contains("VOLUME_KMS") {
        "por volumen (KMS)"
    } else if descripcion.contains("VOLUME_MAK") {
        "por volumen (MAK)"
    } else if descripcion.contains("VOLUME") {
        "por volumen"
    } else {
        ""
    }
}

/// Canal de actualizaciones de Microsoft 365 a partir de la URL de su
/// origen de instalación, que termina en el identificador del canal.
pub fn canal_office(url: &str) -> &'static str {
    let identificador = url
        .trim()
        .trim_end_matches('/')
        .rsplit('/')
        .next()
        .unwrap_or_default()
        .to_ascii_lowercase();
    match identificador.as_str() {
        "492350f6-3a01-4f97-b9c0-c7c6ddf67d60" => "Canal actual",
        "64256afe-f5d9-4f86-8936-8840a6a4f5be" => "Canal actual (versión preliminar)",
        "55336b82-a18d-4dd6-b5f6-9e5095c314a6" => "Canal empresarial mensual",
        "7ffbc6bf-bc32-4f92-8982-f9dd17fd3114" => "Canal empresarial semestral",
        "b8f9b850-328d-4355-9145-c59439a0c4cf" => {
            "Canal empresarial semestral (versión preliminar)"
        }
        "5440fd1f-7ecb-4221-8110-145efaa6372f" => "Canal beta",
        "f2e724c1-748f-4b47-8fb8-8e0d210e9208" => "LTSC 2019",
        "5030841d-c919-4594-8d2d-84ae4f96e58e" => "LTSC 2021",
        "7983bac0-e531-40cf-be00-fd24fe66619c" => "LTSC 2024",
        _ => "canal desconocido",
    }
}

/// Nombres legibles de los productos de Office instalados, a partir de
/// `ProductReleaseIds` («O365BusinessRetail,VisioProRetail»). Los que no
/// se conocen se dejan con su identificador.
pub fn productos_office(identificadores: &str) -> Vec<String> {
    identificadores
        .split(',')
        .map(str::trim)
        .filter(|id| !id.is_empty())
        .map(|id| {
            match id {
                "O365BusinessRetail" => "Aplicaciones de Microsoft 365 para negocios",
                "O365ProPlusRetail" => "Aplicaciones de Microsoft 365 para empresas",
                "O365HomePremRetail" => "Microsoft 365 (Familia o Personal)",
                "ProPlus2019Volume" | "ProPlus2019Retail" => "Office Profesional Plus 2019",
                "ProPlus2021Volume" | "ProPlus2021Retail" => "Office Profesional Plus 2021",
                "ProPlus2024Volume" | "ProPlus2024Retail" => "Office Profesional Plus 2024",
                "HomeBusiness2019Retail" => "Office Hogar y Empresas 2019",
                "HomeBusiness2021Retail" => "Office Hogar y Empresas 2021",
                "HomeBusiness2024Retail" => "Office Hogar y Empresas 2024",
                "HomeStudent2019Retail" => "Office Hogar y Estudiantes 2019",
                "HomeStudent2021Retail" => "Office Hogar y Estudiantes 2021",
                "VisioProRetail" | "VisioPro2021Retail" => "Visio Profesional",
                "VisioStdRetail" => "Visio Estándar",
                "ProjectProRetail" | "ProjectPro2021Retail" => "Project Profesional",
                "ProjectStdRetail" => "Project Estándar",
                "AccessRuntimeRetail" => "Access Runtime",
                "OneNoteFreeRetail" | "OneNoteRetail" => "OneNote",
                otro => otro,
            }
            .to_owned()
        })
        .collect()
}

/// Decide si una entrada de la lista de programas del registro es un
/// programa de cara al usuario, con el mismo criterio que «Aplicaciones
/// instaladas»: fuera los componentes del sistema, las actualizaciones y
/// los parches de otro programa.
pub fn programa_visible(
    componente_del_sistema: Option<u32>,
    clave_padre: Option<&str>,
    tipo_de_version: Option<&str>,
) -> bool {
    let es_parche = tipo_de_version.is_some_and(|tipo| {
        let tipo = tipo.to_ascii_lowercase();
        tipo.contains("update") || tipo.contains("hotfix") || tipo.contains("patch")
    });
    componente_del_sistema != Some(1) && clave_padre.is_none() && !es_parche
}

/// Fecha de instalación de un programa (`AAAAMMDD` en el registro) como
/// `AAAA-MM-DD`; `None` si no tiene ese formato.
pub fn fecha_instalacion(texto: &str) -> Option<String> {
    let texto = texto.trim();
    if texto.len() != 8 || !texto.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let (anio, mes, dia) = (&texto[..4], &texto[4..6], &texto[6..]);
    let en_rango = |valor: &str, minimo: u32, maximo: u32| {
        valor
            .parse::<u32>()
            .is_ok_and(|n| (minimo..=maximo).contains(&n))
    };
    (en_rango(anio, 1990, 9999) && en_rango(mes, 1, 12) && en_rango(dia, 1, 31))
        .then(|| format!("{anio}-{mes}-{dia}"))
}

/// Estado de un servicio (`Win32_Service.State`, siempre en inglés).
pub fn estado_servicio(estado: &str) -> &'static str {
    match estado.to_ascii_lowercase().as_str() {
        "stopped" => "detenido",
        "running" => "en marcha",
        "start pending" => "arrancando",
        "stop pending" => "deteniéndose",
        "paused" => "en pausa",
        "pause pending" => "pausándose",
        "continue pending" => "reanudándose",
        _ => "estado desconocido",
    }
}

/// Interpreta un valor de `StartupApproved`: Windows marca con un primer
/// byte impar (03, 07…) los programas de inicio que el usuario ha
/// desactivado y con uno par (02, 06) los activados.
pub fn inicio_desactivado(valor: &[u8]) -> bool {
    valor.first().is_some_and(|byte| byte % 2 == 1)
}

/// `true` si un programa de inicio figura entre los desactivados. En las
/// claves `Run` el valor se llama como el programa; en las carpetas de
/// Inicio, como el acceso directo (`Nombre.lnk`).
pub fn coincide_inicio(nombre: &str, comando: &str, desactivados: &HashSet<String>) -> bool {
    let nombre = nombre.to_lowercase();
    let fichero = comando
        .trim_matches('"')
        .rsplit(['\\', '/'])
        .next()
        .unwrap_or_default()
        .to_lowercase();
    desactivados.contains(&nombre)
        || desactivados.contains(&format!("{nombre}.lnk"))
        || (!fichero.is_empty() && desactivados.contains(&fichero))
}

/// `true` si la entrada de inicio pertenece a una cuenta de sistema
/// (SYSTEM, servicio local, servicio de red o el perfil por defecto): no
/// arranca con la sesión de ningún usuario.
pub fn inicio_de_cuenta_de_sistema(ubicacion: &str) -> bool {
    let ubicacion = ubicacion.to_ascii_uppercase();
    [
        "HKU\\.DEFAULT\\",
        "HKU\\S-1-5-18\\",
        "HKU\\S-1-5-19\\",
        "HKU\\S-1-5-20\\",
    ]
    .iter()
    .any(|prefijo| ubicacion.starts_with(prefijo))
}

/// De dónde sale un programa de inicio (`Win32_StartupCommand.Location`).
pub fn origen_inicio(ubicacion: &str) -> &'static str {
    let mayusculas = ubicacion.to_ascii_uppercase();
    if mayusculas.starts_with("HKLM\\") {
        "registro del equipo"
    } else if mayusculas.starts_with("HKU\\") || mayusculas.starts_with("HKCU\\") {
        "registro del usuario"
    } else if mayusculas == "COMMON STARTUP" {
        "carpeta Inicio de todos los usuarios"
    } else if mayusculas == "STARTUP" {
        "carpeta Inicio del usuario"
    } else {
        "origen desconocido"
    }
}

/// `true` si la tarea programada es de las que trae Windows.
pub fn tarea_de_windows(ruta: &str) -> bool {
    ruta.to_ascii_lowercase().starts_with("\\microsoft\\")
}

/// Estado de una tarea programada (`MSFT_ScheduledTask.State`).
pub fn estado_tarea(valor: Option<i64>) -> &'static str {
    match valor {
        Some(1) => "desactivada",
        Some(2) => "en cola",
        Some(3) => "lista",
        Some(4) => "en ejecución",
        _ => "estado desconocido",
    }
}

/// Autor de una tarea. Windows guarda a veces una referencia a un recurso
/// (`$(@%SystemRoot%\…dll,-600)`) en lugar del nombre: eso no dice nada.
pub fn autor_tarea(autor: &str) -> String {
    let autor = autor.trim();
    if autor.starts_with("$(") {
        String::new()
    } else {
        autor.to_owned()
    }
}

/// Segundos entre el origen de las fechas de Windows (1601) y el de Unix
/// (1970).
const SEGUNDOS_1601_A_1970: i64 = 11_644_473_600;

/// Convierte un `FILETIME` (décimas de microsegundo desde 1601, en UTC) en
/// segundos desde 1970.
pub fn filetime_a_unix(filetime: u64) -> i64 {
    i64::try_from(filetime / 10_000_000).unwrap_or(i64::MAX) - SEGUNDOS_1601_A_1970
}

/// Deja el mensaje de un evento en una sola línea, sin espacios repetidos
/// ni saltos, y lo recorta a `maximo` caracteres.
pub fn limpiar_mensaje(mensaje: &str, maximo: usize) -> String {
    let mut limpio = String::new();
    for palabra in mensaje.split_whitespace() {
        if !limpio.is_empty() {
            limpio.push(' ');
        }
        limpio.push_str(palabra);
    }
    if limpio.chars().count() > maximo {
        limpio = limpio.chars().take(maximo).collect();
    }
    limpio
}

/// Explicación, en cristiano, de los eventos de apagado inesperado.
pub fn descripcion_apagado(id: u32) -> &'static str {
    match id {
        41 => "el equipo se reinició sin apagarse bien (corte de corriente o cuelgue)",
        6008 => "el apagado anterior fue inesperado",
        1001 => "pantallazo azul",
        _ => "evento de apagado",
    }
}

/// Estado de un adaptador Wi-Fi (`WLAN_INTERFACE_STATE`).
pub fn estado_wifi(valor: i32) -> &'static str {
    match valor {
        0 => "no preparado",
        1 => "conectado",
        2 => "red ad hoc",
        3 => "desconectando",
        4 => "desconectado",
        5 => "asociando",
        6 => "buscando redes",
        7 => "autenticando",
        _ => "estado desconocido",
    }
}

/// Generación de Wi-Fi a partir del tipo de capa física (`DOT11_PHY_TYPE`).
pub fn estandar_wifi(valor: i32) -> &'static str {
    match valor {
        4 => "802.11a",
        5 => "802.11b",
        6 => "802.11g",
        7 => "Wi-Fi 4 (802.11n)",
        8 => "Wi-Fi 5 (802.11ac)",
        9 => "802.11ad",
        10 => "Wi-Fi 6 (802.11ax)",
        11 => "Wi-Fi 7 (802.11be)",
        _ => "estándar desconocido",
    }
}

/// Tipo de autenticación de una red Wi-Fi (`DOT11_AUTH_ALGORITHM`).
pub fn seguridad_wifi(valor: i32) -> &'static str {
    match valor {
        1 => "abierta",
        2 => "WEP",
        3 => "WPA-Enterprise",
        4 => "WPA-Personal",
        6 => "WPA2-Enterprise",
        7 => "WPA2-Personal",
        8 | 11 => "WPA3-Enterprise",
        9 => "WPA3-Personal",
        10 => "abierta cifrada (OWE)",
        _ => "seguridad desconocida",
    }
}

/// Dirección MAC en la notación habitual (`AA:BB:CC:DD:EE:FF`).
pub fn mac(bytes: &[u8]) -> String {
    bytes
        .iter()
        .map(|b| format!("{b:02X}"))
        .collect::<Vec<_>>()
        .join(":")
}

/// Palabras de 32 bits que ocupa cada fila de `MIB_TCPTABLE_OWNER_PID`:
/// estado, dirección local, puerto local, dirección remota, puerto remoto
/// y PID.
const PALABRAS_FILA_IPV4: usize = 6;
/// Ídem para `MIB_TCP6TABLE_OWNER_PID`: dirección local (4), ámbito,
/// puerto local, dirección remota (4), ámbito, puerto remoto, estado y PID.
const PALABRAS_FILA_IPV6: usize = 14;

/// El puerto viene en orden de red en los 16 bits bajos del campo.
fn puerto_de_red(campo: u32) -> u16 {
    u16::from_be(campo as u16)
}

/// Filas de una tabla de `GetExtendedTcpTable`: la primera palabra es el
/// número de filas y el resto, las filas seguidas.
fn filas_de_tabla(tabla: &[u32], palabras: usize) -> impl Iterator<Item = &[u32]> {
    let cuantas = tabla.first().copied().unwrap_or(0) as usize;
    tabla
        .get(1..)
        .unwrap_or(&[])
        .chunks_exact(palabras)
        .take(cuantas)
}

/// Sockets IPv4 en escucha (dirección, puerto, PID) de una tabla
/// `MIB_TCPTABLE_OWNER_PID` leída como palabras de 32 bits.
pub fn escuchas_ipv4(tabla: &[u32]) -> Vec<(String, u16, u32)> {
    filas_de_tabla(tabla, PALABRAS_FILA_IPV4)
        .map(|fila| {
            // La dirección está en orden de red: sus bytes, tal como están
            // en memoria, son los cuatro octetos.
            let direccion = Ipv4Addr::from(fila[1].to_ne_bytes());
            (direccion.to_string(), puerto_de_red(fila[2]), fila[5])
        })
        .collect()
}

/// Sockets IPv6 en escucha de una tabla `MIB_TCP6TABLE_OWNER_PID`.
pub fn escuchas_ipv6(tabla: &[u32]) -> Vec<(String, u16, u32)> {
    filas_de_tabla(tabla, PALABRAS_FILA_IPV6)
        .map(|fila| {
            let mut octetos = [0u8; 16];
            for (trozo, palabra) in octetos.as_chunks_mut::<4>().0.iter_mut().zip(&fila[..4]) {
                *trozo = palabra.to_ne_bytes();
            }
            (
                Ipv6Addr::from(octetos).to_string(),
                puerto_de_red(fila[5]),
                fila[13],
            )
        })
        .collect()
}

/// Agrupa las conexiones en escucha por puerto y proceso: un mismo servicio
/// suele escuchar en varias direcciones (IPv4 e IPv6) y así ocupa una fila.
/// `nombres` relaciona cada PID con el nombre de su proceso.
pub fn agrupar_escuchas(
    escuchas: impl IntoIterator<Item = (String, u16, u32)>,
    nombres: &HashMap<u32, String>,
) -> Vec<PuertoEscucha> {
    let mut grupos: BTreeMap<(u16, u32), Vec<String>> = BTreeMap::new();
    for (direccion, puerto, pid) in escuchas {
        let direcciones = grupos.entry((puerto, pid)).or_default();
        if !direcciones.contains(&direccion) {
            direcciones.push(direccion);
        }
    }
    grupos
        .into_iter()
        .map(|((puerto, pid), mut direcciones)| {
            direcciones.sort();
            PuertoEscucha {
                puerto,
                direcciones,
                pid,
                proceso: nombres.get(&pid).cloned().unwrap_or_default(),
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn product_state_de_defender_activo_y_al_dia() {
        let e = product_state(397_568); // 0x061100
        assert!(e.activado);
        assert!(e.actualizado);
    }

    #[test]
    fn product_state_de_defender_desactivado() {
        let e = product_state(393_472); // 0x060100
        assert!(!e.activado);
        assert!(e.actualizado);
    }

    #[test]
    fn product_state_con_firmas_desactualizadas() {
        let e = product_state(397_584); // 0x061110
        assert!(e.activado);
        assert!(!e.actualizado);
        let e = product_state(393_488); // 0x060110
        assert!(!e.activado);
        assert!(!e.actualizado);
    }

    #[test]
    fn product_state_de_antivirus_de_terceros() {
        // 0x041000: proveedor de terceros activo y al día.
        let e = product_state(266_240);
        assert!(e.activado);
        assert!(e.actualizado);
        // 0x040000: instalado pero apagado.
        let e = product_state(262_144);
        assert!(!e.activado);
        assert!(e.actualizado);
        // 0x051000 (331776): otro tipo de proveedor, activo.
        assert!(product_state(331_776).activado);
    }

    #[test]
    fn fecha_cim_valida() {
        assert_eq!(
            fecha_cim("20261203101530.500000+060").as_deref(),
            Some("2026-12-03 10:15")
        );
        assert_eq!(
            fecha_cim("20240229235959.000000-300").as_deref(),
            Some("2024-02-29 23:59")
        );
    }

    #[test]
    fn fecha_cim_invalida_o_vacia() {
        assert_eq!(fecha_cim(""), None);
        assert_eq!(fecha_cim("2026"), None);
        assert_eq!(fecha_cim("no es una fecha!!"), None);
        assert_eq!(fecha_cim("20261303101530.000000+000"), None);
        // Origen de fechas de Windows: significa «nunca».
        assert_eq!(fecha_cim("16010101000000.000000+000"), None);
        // No debe fallar con caracteres de varios bytes.
        assert_eq!(fecha_cim("ñññññññññññññññ"), None);
    }

    #[test]
    fn fecha_de_actualizacion() {
        assert_eq!(fecha_actualizacion("11/26/2026"), "2026-11-26");
        assert_eq!(fecha_actualizacion(" 3/5/2025 "), "2025-03-05");
        // Formatos inesperados se dejan como están.
        assert_eq!(fecha_actualizacion("26/11/2026"), "26/11/2026");
        assert_eq!(fecha_actualizacion("20261126"), "20261126");
        assert_eq!(fecha_actualizacion(""), "");
    }

    #[test]
    fn los_rellenos_del_smbios_se_descartan() {
        for relleno in [
            "To Be Filled By O.E.M.",
            "Default string",
            " System Serial Number ",
            "None",
            "0",
            "00000000",
            "FFFFFFFF-FFFF-FFFF-FFFF-FFFFFFFFFFFF",
            "",
            "   ",
        ] {
            assert_eq!(limpiar_smbios(relleno), "", "{relleno:?}");
        }
        assert_eq!(limpiar_smbios(" PF2ABC12 "), "PF2ABC12");
        assert_eq!(limpiar_smbios("5CD1234XYZ"), "5CD1234XYZ");
        // Un número de serie puede empezar por ceros o por «F».
        assert_eq!(limpiar_smbios("00F7"), "00F7");
        assert_eq!(limpiar_smbios("F0123"), "F0123");
    }

    #[test]
    fn textos_de_hardware() {
        assert_eq!(tipo_chasis(Some(10)), "portátil");
        assert_eq!(tipo_chasis(Some(3)), "sobremesa");
        assert_eq!(tipo_chasis(Some(13)), "todo en uno");
        assert_eq!(tipo_chasis(Some(35)), "mini PC");
        assert_eq!(tipo_chasis(None), "tipo desconocido");
        assert_eq!(tipo_memoria(Some(26)), "DDR4");
        assert_eq!(tipo_memoria(Some(34)), "DDR5");
        assert_eq!(tipo_memoria(Some(0)), "tipo desconocido");
        assert_eq!(formato_memoria(Some(12)), "SODIMM");
        assert_eq!(formato_memoria(Some(0)), "");
        assert_eq!(fabricante_monitor("SAM"), "Samsung");
        assert_eq!(fabricante_monitor("gsm"), "LG");
        assert_eq!(fabricante_monitor("XYZ"), "XYZ");
        assert_eq!(estado_bateria(Some(2)), "conectada a la corriente");
        assert_eq!(estado_bateria(Some(1)), "descargándose");
        assert_eq!(estado_bateria(None), "estado desconocido");
        assert_eq!(problema_dispositivo(28), "sin controlador instalado");
        assert_eq!(problema_dispositivo(22), "desactivado");
        assert_eq!(problema_dispositivo(999), "problema desconocido");
    }

    #[test]
    fn canal_de_la_licencia_de_windows() {
        assert_eq!(
            canal_licencia("Windows(R) Operating System, OEM_DM channel"),
            "OEM (de fábrica)"
        );
        assert_eq!(
            canal_licencia("Windows(R) Operating System, RETAIL channel"),
            "comercial (retail)"
        );
        assert_eq!(
            canal_licencia("Windows(R) Operating System, VOLUME_KMSCLIENT channel"),
            "por volumen (KMS)"
        );
        assert_eq!(
            canal_licencia("Windows(R) Operating System, VOLUME_MAK channel"),
            "por volumen (MAK)"
        );
        assert_eq!(canal_licencia(""), "");
    }

    #[test]
    fn canal_y_productos_de_office() {
        assert_eq!(
            canal_office("http://officecdn.microsoft.com/pr/492350f6-3a01-4f97-b9c0-c7c6ddf67d60"),
            "Canal actual"
        );
        // Con barra final y en mayúsculas.
        assert_eq!(
            canal_office("http://officecdn.microsoft.com/pr/55336B82-A18D-4DD6-B5F6-9E5095C314A6/"),
            "Canal empresarial mensual"
        );
        assert_eq!(
            canal_office("http://officecdn.microsoft.com/pr/7ffbc6bf-bc32-4f92-8982-f9dd17fd3114"),
            "Canal empresarial semestral"
        );
        assert_eq!(canal_office(""), "canal desconocido");
        assert_eq!(canal_office("\\\\servidor\\office"), "canal desconocido");

        assert_eq!(
            productos_office("O365BusinessRetail, VisioProRetail"),
            [
                "Aplicaciones de Microsoft 365 para negocios",
                "Visio Profesional"
            ]
        );
        assert_eq!(productos_office("AlgoNuevoRetail"), ["AlgoNuevoRetail"]);
        assert!(productos_office("").is_empty());
        assert!(productos_office(" , ").is_empty());
    }

    #[test]
    fn filtro_y_fecha_de_los_programas_instalados() {
        assert!(programa_visible(None, None, None));
        assert!(programa_visible(Some(0), None, Some("Product")));
        // Componente del sistema, parche de otro programa y actualización.
        assert!(!programa_visible(Some(1), None, None));
        assert!(!programa_visible(None, Some("Office16.PROPLUS"), None));
        assert!(!programa_visible(None, None, Some("Security Update")));
        assert!(!programa_visible(None, None, Some("Hotfix")));

        assert_eq!(fecha_instalacion("20261126").as_deref(), Some("2026-11-26"));
        assert_eq!(
            fecha_instalacion(" 20250305 ").as_deref(),
            Some("2025-03-05")
        );
        assert_eq!(fecha_instalacion("2026-11-26"), None);
        assert_eq!(fecha_instalacion("20261340"), None);
        assert_eq!(fecha_instalacion(""), None);
        assert_eq!(fecha_instalacion("ññññ"), None);
    }

    #[test]
    fn programas_de_inicio_desactivados_y_su_origen() {
        // Valores reales de StartupApproved: 02/06 activado, 03/07 desactivado.
        assert!(!inicio_desactivado(&[
            0x02, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0
        ]));
        assert!(!inicio_desactivado(&[0x06, 0, 0, 0]));
        assert!(inicio_desactivado(&[0x03, 0, 0, 0, 0x5A, 0x11, 0x22, 0x33]));
        assert!(inicio_desactivado(&[0x07]));
        assert!(!inicio_desactivado(&[]));

        let desactivados: HashSet<String> = ["teams", "enviar a onenote.lnk", "spotify.lnk"]
            .into_iter()
            .map(str::to_owned)
            .collect();
        assert!(coincide_inicio("Teams", "C:\\x\\Teams.exe", &desactivados));
        // Carpeta Inicio: por el nombre del acceso directo o por el comando.
        assert!(coincide_inicio("Enviar a OneNote", "", &desactivados));
        assert!(coincide_inicio(
            "Otro nombre",
            "C:\\Users\\u\\Inicio\\Spotify.lnk",
            &desactivados
        ));
        assert!(!coincide_inicio(
            "OneDrive",
            "C:\\x\\OneDrive.exe /background",
            &desactivados
        ));
        assert!(!coincide_inicio("", "", &desactivados));

        assert!(inicio_de_cuenta_de_sistema(
            "HKU\\S-1-5-19\\SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Run"
        ));
        assert!(inicio_de_cuenta_de_sistema(
            "HKU\\.DEFAULT\\Software\\x\\Run"
        ));
        assert!(!inicio_de_cuenta_de_sistema(
            "HKU\\S-1-5-21-1-2-3-1001\\SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Run"
        ));
        assert_eq!(
            origen_inicio("HKLM\\SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Run"),
            "registro del equipo"
        );
        assert_eq!(
            origen_inicio("HKU\\S-1-5-21-1-2-3-1001\\SOFTWARE\\x\\Run"),
            "registro del usuario"
        );
        assert_eq!(origen_inicio("Startup"), "carpeta Inicio del usuario");
        assert_eq!(
            origen_inicio("Common Startup"),
            "carpeta Inicio de todos los usuarios"
        );
    }

    #[test]
    fn textos_de_servicios_y_tareas() {
        assert_eq!(estado_servicio("Stopped"), "detenido");
        assert_eq!(estado_servicio("Start Pending"), "arrancando");
        assert_eq!(estado_servicio("?"), "estado desconocido");
        assert!(tarea_de_windows("\\Microsoft\\Windows\\Defrag\\"));
        assert!(tarea_de_windows("\\MICROSOFT\\Office\\"));
        assert!(!tarea_de_windows("\\"));
        assert!(!tarea_de_windows("\\MicrosoftEdge\\"));
        assert!(!tarea_de_windows("\\Lenovo\\Vantage\\"));
        assert_eq!(estado_tarea(Some(3)), "lista");
        assert_eq!(estado_tarea(Some(1)), "desactivada");
        assert_eq!(estado_tarea(None), "estado desconocido");
        assert_eq!(autor_tarea(" Lenovo "), "Lenovo");
        assert_eq!(autor_tarea("$(@%SystemRoot%\\system32\\x.dll,-600)"), "");
    }

    #[test]
    fn fechas_y_mensajes_de_eventos() {
        // 1 de enero de 1970 y una fecha conocida (2026-12-03 12:00:00 UTC).
        assert_eq!(filetime_a_unix(116_444_736_000_000_000), 0);
        assert_eq!(
            filetime_a_unix(116_444_736_000_000_000 + 1_796_299_200 * 10_000_000),
            1_796_299_200
        );
        assert_eq!(
            limpiar_mensaje("  El servicio\r\n\tCola de impresión   terminó.\n", 100),
            "El servicio Cola de impresión terminó."
        );
        // El recorte cuenta caracteres, no bytes.
        assert_eq!(limpiar_mensaje("ñandú ñandú", 5), "ñandú");
        assert_eq!(limpiar_mensaje("", 10), "");
        assert!(descripcion_apagado(41).contains("corte de corriente"));
        assert_eq!(descripcion_apagado(1001), "pantallazo azul");
    }

    #[test]
    fn textos_de_wifi_y_mac() {
        assert_eq!(estado_wifi(1), "conectado");
        assert_eq!(estado_wifi(4), "desconectado");
        assert_eq!(estado_wifi(99), "estado desconocido");
        assert_eq!(estandar_wifi(10), "Wi-Fi 6 (802.11ax)");
        assert_eq!(estandar_wifi(8), "Wi-Fi 5 (802.11ac)");
        assert_eq!(estandar_wifi(0), "estándar desconocido");
        assert_eq!(seguridad_wifi(7), "WPA2-Personal");
        assert_eq!(seguridad_wifi(9), "WPA3-Personal");
        assert_eq!(seguridad_wifi(1), "abierta");
        assert_eq!(
            mac(&[0x00, 0x1a, 0x2B, 0xff, 0x09, 0x10]),
            "00:1A:2B:FF:09:10"
        );
        assert_eq!(mac(&[]), "");
    }

    /// Palabra de 32 bits con estos cuatro bytes en memoria.
    fn palabra(bytes: [u8; 4]) -> u32 {
        u32::from_ne_bytes(bytes)
    }

    #[test]
    fn tabla_de_escuchas_ipv4() {
        let tabla = [
            2, // filas
            // estado, dirección, puerto (orden de red), remota, remoto, PID
            2,
            palabra([0, 0, 0, 0]),
            palabra([0x00, 0x87, 0, 0]),
            0,
            0,
            892,
            2,
            palabra([192, 168, 1, 33]),
            palabra([0x01, 0xBD, 0, 0]),
            0,
            0,
            4,
            // Basura tras la última fila declarada: no se lee.
            9,
            9,
            9,
            9,
            9,
            9,
        ];
        assert_eq!(
            escuchas_ipv4(&tabla),
            [
                ("0.0.0.0".to_owned(), 135, 892),
                ("192.168.1.33".to_owned(), 445, 4)
            ]
        );
        // Tablas vacías o truncadas no hacen fallar la lectura.
        assert!(escuchas_ipv4(&[]).is_empty());
        assert!(escuchas_ipv4(&[0]).is_empty());
        assert!(escuchas_ipv4(&[3, 1, 2]).is_empty());
    }

    #[test]
    fn tabla_de_escuchas_ipv6() {
        let mut tabla = vec![2];
        // «::» en el puerto 445, PID 4.
        tabla.extend([0, 0, 0, 0, 0, palabra([0x01, 0xBD, 0, 0])]);
        tabla.extend([0, 0, 0, 0, 0, 0, 2, 4]);
        // «::1» en el puerto 4321, PID 21812.
        tabla.extend([
            0,
            0,
            0,
            palabra([0, 0, 0, 1]),
            0,
            palabra([0x10, 0xE1, 0, 0]),
        ]);
        tabla.extend([0, 0, 0, 0, 0, 0, 2, 21812]);
        assert_eq!(
            escuchas_ipv6(&tabla),
            [("::".to_owned(), 445, 4), ("::1".to_owned(), 4321, 21812)]
        );
        assert!(escuchas_ipv6(&[1, 0, 0]).is_empty());
    }

    #[test]
    fn los_puertos_en_escucha_se_agrupan_por_puerto_y_proceso() {
        let nombres = HashMap::from([(4, "System".to_owned()), (900, "svchost.exe".to_owned())]);
        let escuchas = vec![
            ("::".to_owned(), 445, 4),
            ("0.0.0.0".to_owned(), 445, 4),
            ("0.0.0.0".to_owned(), 135, 900),
            ("0.0.0.0".to_owned(), 445, 4),
            ("127.0.0.1".to_owned(), 5939, 1234),
        ];
        let puertos = agrupar_escuchas(escuchas, &nombres);
        let resumen: Vec<(u16, &str, Vec<&str>)> = puertos
            .iter()
            .map(|p| {
                (
                    p.puerto,
                    p.proceso.as_str(),
                    p.direcciones.iter().map(String::as_str).collect(),
                )
            })
            .collect();
        assert_eq!(
            resumen,
            [
                (135, "svchost.exe", vec!["0.0.0.0"]),
                (445, "System", vec!["0.0.0.0", "::"]),
                // Proceso que ya no existe: se queda sin nombre.
                (5939, "", vec!["127.0.0.1"]),
            ]
        );
    }

    #[test]
    fn textos_de_discos_fisicos() {
        assert_eq!(tipo_medio(Some(4)), "SSD");
        assert_eq!(tipo_medio(Some(3)), "HDD");
        assert_eq!(tipo_medio(Some(0)), "tipo desconocido");
        assert_eq!(tipo_bus(Some(17)), "NVMe");
        assert_eq!(tipo_bus(Some(11)), "SATA");
        assert_eq!(tipo_bus(Some(7)), "USB");
        assert_eq!(tipo_bus(None), "bus desconocido");
        assert_eq!(estado_operativo_disco(2), "correcto");
        assert_eq!(estado_operativo_disco(5), "fallo previsto");
        assert_eq!(estado_operativo_disco(0xD010), "en línea");
        assert_eq!(estado_operativo_disco(999), "estado desconocido");
    }

    #[test]
    fn textos_de_firewall_bitlocker_y_uac() {
        assert_eq!(accion_firewall(Some(4)), "bloquear");
        assert_eq!(accion_firewall(Some(2)), "permitir");
        assert_eq!(accion_firewall(None), "desconocida");
        assert_eq!(perfil_firewall("Public"), "Público");
        assert_eq!(perfil_firewall("Otro"), "Otro");
        assert_eq!(conversion_bitlocker(Some(1)), "cifrado");
        assert_eq!(conversion_bitlocker(Some(0)), "sin cifrar");
        assert_eq!(tipo_volumen_bitlocker(Some(0)), "sistema");
        assert_eq!(nivel_uac(Some(2)), "notificar siempre");
        assert_eq!(nivel_uac(None), "sin configurar");
    }
}
