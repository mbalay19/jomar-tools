//! Discos físicos y su salud, según el proveedor de almacenamiento de
//! Windows (el mismo que usa `Get-PhysicalDisk`).

use super::wmi;
use crate::error::ErrorSonda;
use crate::sistema::decodificar;
use crate::types::{DiscoFisico, FiabilidadDisco, SaludDisco};

/// Discos físicos con su tipo, bus y estado de salud.
pub fn discos_fisicos() -> Result<Vec<DiscoFisico>, ErrorSonda> {
    let filas = wmi::consultar(
        wmi::ALMACENAMIENTO,
        "SELECT DeviceId, FriendlyName, MediaType, BusType, Size, SerialNumber, \
         FirmwareVersion, HealthStatus, OperationalStatus FROM MSFT_PhysicalDisk",
    )?;
    let mut discos: Vec<DiscoFisico> = filas
        .iter()
        .map(|f| {
            let estados: Vec<&str> = wmi::enteros(f, "OperationalStatus")
                .into_iter()
                .map(decodificar::estado_operativo_disco)
                .collect();
            DiscoFisico {
                id: wmi::texto(f, "DeviceId").unwrap_or_default(),
                nombre: wmi::texto(f, "FriendlyName").unwrap_or_else(|| "disco sin nombre".into()),
                tipo: decodificar::tipo_medio(wmi::entero(f, "MediaType")).into(),
                bus: decodificar::tipo_bus(wmi::entero(f, "BusType")).into(),
                tamano: wmi::entero(f, "Size")
                    .and_then(|n| u64::try_from(n).ok())
                    .unwrap_or(0),
                serie: wmi::texto(f, "SerialNumber").unwrap_or_default(),
                firmware: wmi::texto(f, "FirmwareVersion").unwrap_or_default(),
                salud: SaludDisco::de_codigo(wmi::entero(f, "HealthStatus")),
                estado: estados.join(", "),
            }
        })
        .collect();
    discos.sort_by(|a, b| a.id.cmp(&b.id));
    Ok(discos)
}

/// Contadores de fiabilidad (temperatura, desgaste, horas de uso) de cada
/// disco. Windows solo se los da a un administrador.
pub fn fiabilidad_discos() -> Result<Vec<FiabilidadDisco>, ErrorSonda> {
    let filas = wmi::consultar(
        wmi::ALMACENAMIENTO,
        "SELECT DeviceId, Temperature, Wear, PowerOnHours, ReadErrorsTotal, \
         WriteErrorsTotal FROM MSFT_StorageReliabilityCounter",
    )?;
    let natural = |f: &wmi::Fila, propiedad: &str| {
        wmi::entero(f, propiedad).and_then(|n| u64::try_from(n).ok())
    };
    Ok(filas
        .iter()
        .map(|f| FiabilidadDisco {
            id: wmi::texto(f, "DeviceId").unwrap_or_default(),
            // Algunos discos (USB, virtuales) informan 0 por no saberlo.
            temperatura_c: natural(f, "Temperature")
                .and_then(|n| u32::try_from(n).ok())
                .filter(|n| *n > 0),
            desgaste_pct: natural(f, "Wear").and_then(|n| u32::try_from(n).ok()),
            horas_encendido: natural(f, "PowerOnHours"),
            errores_lectura: natural(f, "ReadErrorsTotal"),
            errores_escritura: natural(f, "WriteErrorsTotal"),
        })
        .collect())
}
