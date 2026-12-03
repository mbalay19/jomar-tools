//! Interpretación de valores que Windows devuelve codificados. Es lógica
//! pura, compartida por todos los sistemas y cubierta por tests.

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
