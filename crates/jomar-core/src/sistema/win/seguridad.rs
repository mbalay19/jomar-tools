//! Estado de seguridad: Defender, antivirus, firewall, BitLocker, UAC,
//! arranque seguro, TPM, reinicio pendiente y actualizaciones.

use super::{registro, wmi};
use crate::error::ErrorSonda;
use crate::sistema::decodificar;
use crate::types::{
    Actualizacion, Antivirus, Defender, PerfilFirewall, SeguridadSistema, Tpm, VolumenBitlocker,
};

const CLAVE_UAC: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\Policies\System";
const CLAVE_ARRANQUE_SEGURO: &str = r"SYSTEM\CurrentControlSet\Control\SecureBoot\State";
const CLAVE_REINICIO_CBS: &str =
    r"SOFTWARE\Microsoft\Windows\CurrentVersion\Component Based Servicing\RebootPending";
const CLAVE_REINICIO_WU: &str =
    r"SOFTWARE\Microsoft\Windows\CurrentVersion\WindowsUpdate\Auto Update\RebootRequired";
const CLAVE_SESSION_MANAGER: &str = r"SYSTEM\CurrentControlSet\Control\Session Manager";

/// Estado de Microsoft Defender según su propio proveedor WMI.
pub fn defender() -> Result<Defender, ErrorSonda> {
    let filas = wmi::consultar(wmi::DEFENDER, "SELECT * FROM MSFT_MpComputerStatus")?;
    let Some(f) = filas.first() else {
        return Err(ErrorSonda::NoDisponible(
            "Defender no informa de su estado".into(),
        ));
    };
    let fecha = |propiedad| wmi::texto(f, propiedad).and_then(|t| decodificar::fecha_cim(&t));
    Ok(Defender {
        antivirus_activado: wmi::booleano(f, "AntivirusEnabled"),
        tiempo_real: wmi::booleano(f, "RealTimeProtectionEnabled"),
        antispyware_activado: wmi::booleano(f, "AntispywareEnabled"),
        proteccion_manipulacion: wmi::booleano(f, "IsTamperProtected"),
        modo: wmi::texto(f, "AMRunningMode").unwrap_or_default(),
        version_producto: wmi::texto(f, "AMProductVersion").unwrap_or_default(),
        version_motor: wmi::texto(f, "AMEngineVersion").unwrap_or_default(),
        version_firmas: wmi::texto(f, "AntivirusSignatureVersion").unwrap_or_default(),
        firmas_dias: wmi::entero(f, "AntivirusSignatureAge").and_then(|n| u32::try_from(n).ok()),
        firmas_actualizadas_el: fecha("AntivirusSignatureLastUpdated"),
        ultimo_analisis_rapido: fecha("QuickScanEndTime"),
        ultimo_analisis_completo: fecha("FullScanEndTime"),
    })
}

/// Antivirus registrados en el Centro de seguridad (solo existe en las
/// ediciones de escritorio de Windows, no en Server).
pub fn antivirus() -> Result<Vec<Antivirus>, ErrorSonda> {
    let filas = wmi::consultar(
        wmi::CENTRO_SEGURIDAD,
        "SELECT displayName, productState FROM AntiVirusProduct",
    )?;
    Ok(filas
        .iter()
        .map(|f| {
            let estado_producto = wmi::entero(f, "productState")
                .and_then(|n| u32::try_from(n).ok())
                .unwrap_or(0);
            let estado = decodificar::product_state(estado_producto);
            Antivirus {
                nombre: wmi::texto(f, "displayName").unwrap_or_else(|| "desconocido".into()),
                estado_producto,
                activado: estado.activado,
                actualizado: estado.actualizado,
            }
        })
        .collect())
}

/// Perfiles del firewall de Windows.
pub fn firewall() -> Result<Vec<PerfilFirewall>, ErrorSonda> {
    let filas = wmi::consultar(
        wmi::RED,
        "SELECT Name, Enabled, DefaultInboundAction, DefaultOutboundAction \
         FROM MSFT_NetFirewallProfile",
    )?;
    Ok(filas
        .iter()
        .map(|f| PerfilFirewall {
            nombre: decodificar::perfil_firewall(&wmi::texto(f, "Name").unwrap_or_default()),
            // 1 = activado, 0 = desactivado, 2 = sin configurar.
            activado: match wmi::entero(f, "Enabled") {
                Some(1) => Some(true),
                Some(0) => Some(false),
                _ => None,
            },
            entrada: decodificar::accion_firewall(wmi::entero(f, "DefaultInboundAction")).into(),
            salida: decodificar::accion_firewall(wmi::entero(f, "DefaultOutboundAction")).into(),
        })
        .collect())
}

/// Volúmenes cifrables y su protección. Requiere administrador.
pub fn bitlocker() -> Result<Vec<VolumenBitlocker>, ErrorSonda> {
    let filas = wmi::consultar_cifrado(
        wmi::BITLOCKER,
        "SELECT DriveLetter, ProtectionStatus, ConversionStatus, VolumeType \
         FROM Win32_EncryptableVolume",
    )?;
    let mut volumenes: Vec<VolumenBitlocker> = filas
        .iter()
        .map(|f| VolumenBitlocker {
            unidad: wmi::texto(f, "DriveLetter").unwrap_or_else(|| "(sin letra)".into()),
            tipo: decodificar::tipo_volumen_bitlocker(wmi::entero(f, "VolumeType")).into(),
            // 0 = sin protección, 1 = protegido, 2 = desconocido (bloqueado).
            protegido: match wmi::entero(f, "ProtectionStatus") {
                Some(1) => Some(true),
                Some(0) => Some(false),
                _ => None,
            },
            conversion: decodificar::conversion_bitlocker(wmi::entero(f, "ConversionStatus"))
                .into(),
        })
        .collect();
    volumenes.sort_by(|a, b| a.unidad.cmp(&b.unidad));
    Ok(volumenes)
}

/// UAC, arranque seguro y reinicio pendiente, leídos del registro.
pub fn seguridad_sistema() -> Result<SeguridadSistema, ErrorSonda> {
    let mut motivos = Vec::new();
    if registro::existe_clave(CLAVE_REINICIO_CBS) {
        motivos.push("componentes de Windows pendientes de instalar".to_owned());
    }
    if registro::existe_clave(CLAVE_REINICIO_WU) {
        motivos.push("Windows Update necesita reiniciar".to_owned());
    }
    let reinicio_pendiente = !motivos.is_empty();
    // Muchos instaladores (navegadores, controladores) dejan aquí ficheros
    // por sustituir en el próximo arranque. Se informa, pero no se cuenta
    // como reinicio pendiente porque está presente casi siempre.
    if registro::tiene_valor(CLAVE_SESSION_MANAGER, "PendingFileRenameOperations") {
        motivos.push("hay ficheros que se sustituirán en el próximo arranque".to_owned());
    }
    Ok(SeguridadSistema {
        uac_activado: registro::dword(CLAVE_UAC, "EnableLUA").map(|v| v != 0),
        uac_nivel: decodificar::nivel_uac(registro::dword(CLAVE_UAC, "ConsentPromptBehaviorAdmin"))
            .to_owned(),
        // La clave no existe si el equipo arranca en modo BIOS heredado.
        arranque_seguro: registro::dword(CLAVE_ARRANQUE_SEGURO, "UEFISecureBootEnabled")
            .map(|v| v != 0),
        reinicio_pendiente,
        reinicio_motivos: motivos,
    })
}

/// Estado del chip TPM. Requiere administrador.
pub fn tpm() -> Result<Tpm, ErrorSonda> {
    let filas = wmi::consultar(wmi::TPM, "SELECT * FROM Win32_Tpm")?;
    let Some(f) = filas.first() else {
        return Ok(Tpm {
            presente: false,
            activado: None,
            habilitado: None,
            con_propietario: None,
            version: String::new(),
            fabricante: String::new(),
        });
    };
    Ok(Tpm {
        presente: true,
        activado: wmi::booleano(f, "IsActivated_InitialValue"),
        habilitado: wmi::booleano(f, "IsEnabled_InitialValue"),
        con_propietario: wmi::booleano(f, "IsOwned_InitialValue"),
        // «2.0, 0, 1.59»: interesa la primera cifra.
        version: wmi::texto(f, "SpecVersion")
            .and_then(|v| v.split(',').next().map(|p| p.trim().to_owned()))
            .unwrap_or_default(),
        fabricante: wmi::texto(f, "ManufacturerIdTxt").unwrap_or_default(),
    })
}

/// Actualizaciones instaladas (las que registra Win32_QuickFixEngineering),
/// de la más reciente a la más antigua.
pub fn actualizaciones() -> Result<Vec<Actualizacion>, ErrorSonda> {
    let filas = wmi::consultar(
        wmi::CIMV2,
        "SELECT HotFixID, Description, InstalledOn FROM Win32_QuickFixEngineering",
    )?;
    let mut actualizaciones: Vec<Actualizacion> = filas
        .iter()
        .map(|f| Actualizacion {
            id: wmi::texto(f, "HotFixID").unwrap_or_default(),
            descripcion: wmi::texto(f, "Description").unwrap_or_default(),
            instalada_el: decodificar::fecha_actualizacion(
                &wmi::texto(f, "InstalledOn").unwrap_or_default(),
            ),
        })
        .collect();
    actualizaciones.sort_by(|a, b| b.instalada_el.cmp(&a.instalada_el).then(b.id.cmp(&a.id)));
    Ok(actualizaciones)
}
