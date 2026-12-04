//! Inventario de hardware: equipo, BIOS, placa, procesador, memoria,
//! gráficos, pantallas, batería, impresoras y dispositivos con problemas.
//! Todo sale de WMI.

use super::wmi::{self, Fila};
use crate::error::ErrorSonda;
use crate::sistema::decodificar;
use crate::types::{
    Bateria, Bios, DispositivoConError, Equipo, Grafica, Hardware, Impresora, MemoriaFisica,
    ModuloRam, Monitor, PlacaBase, Procesador, Video,
};

/// Texto de una propiedad SMBIOS, descartando los rellenos de fábrica.
fn smbios(fila: &Fila, propiedad: &str) -> String {
    wmi::texto(fila, propiedad)
        .map(|t| decodificar::limpiar_smbios(&t))
        .unwrap_or_default()
}

fn natural(fila: &Fila, propiedad: &str) -> Option<u64> {
    wmi::entero(fila, propiedad).and_then(|n| u64::try_from(n).ok())
}

fn natural32(fila: &Fila, propiedad: &str) -> Option<u32> {
    wmi::entero(fila, propiedad).and_then(|n| u32::try_from(n).ok())
}

/// Primera fila de una consulta a `ROOT\CIMV2`; `None` si falla o no hay.
/// Se usa para los datos secundarios: que falte la placa base no debe
/// impedir mostrar el número de serie del equipo.
fn primera(wql: &str) -> Option<Fila> {
    wmi::consultar(wmi::CIMV2, wql).ok()?.into_iter().next()
}

/// Fabricante, modelo, número de serie, BIOS, placa y procesadores.
pub fn hardware() -> Result<Hardware, ErrorSonda> {
    let sistema = wmi::consultar(
        wmi::CIMV2,
        "SELECT Manufacturer, Model, SystemFamily, SystemSKUNumber FROM Win32_ComputerSystem",
    )?
    .into_iter()
    .next()
    .ok_or_else(|| ErrorSonda::NoDisponible("Windows no informa del equipo".into()))?;
    let producto = primera("SELECT IdentifyingNumber, UUID FROM Win32_ComputerSystemProduct")
        .unwrap_or_default();
    let chasis = primera("SELECT ChassisTypes FROM Win32_SystemEnclosure")
        .and_then(|f| wmi::enteros(&f, "ChassisTypes").first().copied());
    let bios = primera(
        "SELECT Manufacturer, SMBIOSBIOSVersion, ReleaseDate, SerialNumber FROM Win32_BIOS",
    )
    .unwrap_or_default();
    let placa = primera("SELECT Manufacturer, Product, Version, SerialNumber FROM Win32_BaseBoard")
        .unwrap_or_default();
    let procesadores = wmi::consultar(
        wmi::CIMV2,
        "SELECT Name, NumberOfCores, NumberOfLogicalProcessors, MaxClockSpeed, \
         SocketDesignation FROM Win32_Processor",
    )
    .unwrap_or_default();

    // El número de serie del equipo está en dos sitios; en algunos
    // fabricantes solo uno de ellos viene relleno.
    let mut serie = smbios(&producto, "IdentifyingNumber");
    if serie.is_empty() {
        serie = smbios(&bios, "SerialNumber");
    }
    Ok(Hardware {
        equipo: Equipo {
            fabricante: smbios(&sistema, "Manufacturer"),
            modelo: smbios(&sistema, "Model"),
            familia: smbios(&sistema, "SystemFamily"),
            sku: smbios(&sistema, "SystemSKUNumber"),
            serie,
            uuid: smbios(&producto, "UUID"),
            chasis: decodificar::tipo_chasis(chasis).into(),
        },
        bios: Bios {
            fabricante: smbios(&bios, "Manufacturer"),
            version: smbios(&bios, "SMBIOSBIOSVersion"),
            fecha: wmi::texto(&bios, "ReleaseDate")
                .and_then(|t| decodificar::fecha_cim(&t))
                // Solo interesa el día.
                .map(|f| f.chars().take(10).collect()),
        },
        placa: PlacaBase {
            fabricante: smbios(&placa, "Manufacturer"),
            modelo: smbios(&placa, "Product"),
            version: smbios(&placa, "Version"),
            serie: smbios(&placa, "SerialNumber"),
        },
        procesadores: procesadores
            .iter()
            .map(|f| Procesador {
                nombre: wmi::texto(f, "Name").unwrap_or_default(),
                nucleos: natural32(f, "NumberOfCores").unwrap_or(0),
                hilos: natural32(f, "NumberOfLogicalProcessors").unwrap_or(0),
                mhz: natural32(f, "MaxClockSpeed").unwrap_or(0),
                zocalo: smbios(f, "SocketDesignation"),
            })
            .collect(),
    })
}

/// Módulos de memoria instalados y ranuras de la placa.
pub fn memoria_fisica() -> Result<MemoriaFisica, ErrorSonda> {
    let filas = wmi::consultar(
        wmi::CIMV2,
        "SELECT DeviceLocator, Capacity, Speed, ConfiguredClockSpeed, Manufacturer, \
         PartNumber, SerialNumber, SMBIOSMemoryType, FormFactor FROM Win32_PhysicalMemory",
    )?;
    let matrices = wmi::consultar(
        wmi::CIMV2,
        "SELECT MemoryDevices, MaxCapacity, MaxCapacityEx FROM Win32_PhysicalMemoryArray",
    )
    .unwrap_or_default();
    let ranuras: u32 = matrices
        .iter()
        .filter_map(|f| natural32(f, "MemoryDevices"))
        .sum();
    // Las dos propiedades están en kilobytes; la «Ex» es la que no se
    // desborda con más de 4 TB, pero no todos los equipos la rellenan.
    let maximo: u64 = matrices
        .iter()
        .filter_map(|f| {
            natural(f, "MaxCapacityEx")
                .filter(|n| *n > 0)
                .or_else(|| natural(f, "MaxCapacity"))
        })
        .sum::<u64>()
        .saturating_mul(1024);
    Ok(MemoriaFisica {
        ranuras: (ranuras > 0).then_some(ranuras),
        maximo: (maximo > 0).then_some(maximo),
        modulos: filas
            .iter()
            .map(|f| ModuloRam {
                ranura: wmi::texto(f, "DeviceLocator").unwrap_or_default(),
                capacidad: natural(f, "Capacity").unwrap_or(0),
                // La velocidad a la que trabaja de verdad, si se conoce.
                velocidad_mhz: natural32(f, "ConfiguredClockSpeed")
                    .filter(|n| *n > 0)
                    .or_else(|| natural32(f, "Speed").filter(|n| *n > 0)),
                tipo: decodificar::tipo_memoria(wmi::entero(f, "SMBIOSMemoryType")).into(),
                formato: decodificar::formato_memoria(wmi::entero(f, "FormFactor")).into(),
                fabricante: smbios(f, "Manufacturer"),
                referencia: smbios(f, "PartNumber"),
                serie: smbios(f, "SerialNumber"),
            })
            .collect(),
    })
}

/// Texto de una propiedad de `WmiMonitorID`, que es una matriz de códigos
/// de carácter terminada en ceros.
fn texto_de_codigos(fila: &Fila, propiedad: &str) -> String {
    wmi::enteros(fila, propiedad)
        .into_iter()
        .take_while(|c| *c != 0)
        .filter_map(|c| u32::try_from(c).ok().and_then(char::from_u32))
        .collect::<String>()
        .trim()
        .to_owned()
}

/// Tarjetas gráficas y pantallas conectadas.
pub fn video() -> Result<Video, ErrorSonda> {
    let filas = wmi::consultar(
        wmi::CIMV2,
        "SELECT Name, AdapterRAM, DriverVersion, DriverDate, CurrentHorizontalResolution, \
         CurrentVerticalResolution, CurrentRefreshRate FROM Win32_VideoController",
    )?;
    let graficas = filas
        .iter()
        .map(|f| {
            let resolucion = match (
                natural32(f, "CurrentHorizontalResolution"),
                natural32(f, "CurrentVerticalResolution"),
            ) {
                (Some(ancho), Some(alto)) if ancho > 0 && alto > 0 => {
                    match natural32(f, "CurrentRefreshRate").filter(|hz| *hz > 0) {
                        Some(hz) => format!("{ancho} x {alto} a {hz} Hz"),
                        None => format!("{ancho} x {alto}"),
                    }
                }
                _ => String::new(),
            };
            Grafica {
                nombre: wmi::texto(f, "Name").unwrap_or_else(|| "adaptador gráfico".into()),
                memoria: natural(f, "AdapterRAM").filter(|n| *n > 0),
                controlador: wmi::texto(f, "DriverVersion").unwrap_or_default(),
                controlador_fecha: wmi::texto(f, "DriverDate")
                    .and_then(|t| decodificar::fecha_cim(&t))
                    .map(|fecha| fecha.chars().take(10).collect()),
                resolucion,
            }
        })
        .collect();
    // Los monitores están en otro espacio de nombres; si no responde
    // (máquinas virtuales, sesiones remotas) se sigue sin ellos.
    let monitores = wmi::consultar(
        wmi::WMI,
        "SELECT ManufacturerName, UserFriendlyName, SerialNumberID, YearOfManufacture \
         FROM WmiMonitorID",
    )
    .unwrap_or_default()
    .iter()
    .map(|f| Monitor {
        fabricante: decodificar::fabricante_monitor(&texto_de_codigos(f, "ManufacturerName")),
        nombre: texto_de_codigos(f, "UserFriendlyName"),
        serie: decodificar::limpiar_smbios(&texto_de_codigos(f, "SerialNumberID")),
        anio: natural32(f, "YearOfManufacture").filter(|a| *a > 1990),
    })
    .collect();
    Ok(Video {
        graficas,
        monitores,
    })
}

/// Primer valor de una propiedad en una clase de `ROOT\WMI` (datos de la
/// batería que da el controlador ACPI).
fn dato_acpi(clase: &str, propiedad: &str) -> Result<Option<u64>, ErrorSonda> {
    let filas = wmi::consultar(wmi::WMI, &format!("SELECT {propiedad} FROM {clase}"))?;
    Ok(filas.first().and_then(|f| natural(f, propiedad)))
}

/// Baterías del equipo. Una lista vacía significa que no tiene (sobremesa).
pub fn baterias() -> Result<Vec<Bateria>, ErrorSonda> {
    let filas = wmi::consultar(
        wmi::CIMV2,
        "SELECT Name, EstimatedChargeRemaining, BatteryStatus FROM Win32_Battery",
    )?;
    if filas.is_empty() {
        return Ok(Vec::new());
    }
    // Capacidades y ciclos: no todos los equipos los exponen y, según el
    // fabricante, Windows solo se los da a un administrador.
    let mut sin_permiso = false;
    let mut leer = |clase: &str, propiedad: &str| match dato_acpi(clase, propiedad) {
        Ok(valor) => valor.filter(|n| *n > 0),
        Err(ErrorSonda::RequiereAdmin) => {
            sin_permiso = true;
            None
        }
        Err(_) => None,
    };
    let diseno = leer("BatteryStaticData", "DesignedCapacity");
    let plena = leer("BatteryFullChargedCapacity", "FullChargedCapacity");
    let ciclos = leer("BatteryCycleCount", "CycleCount").and_then(|n| u32::try_from(n).ok());
    let varias = filas.len() > 1;
    Ok(filas
        .iter()
        .map(|f| Bateria {
            nombre: wmi::texto(f, "Name").unwrap_or_else(|| "batería".into()),
            carga_pct: natural32(f, "EstimatedChargeRemaining").filter(|n| *n <= 100),
            estado: decodificar::estado_bateria(wmi::entero(f, "BatteryStatus")).into(),
            // Con varias baterías no se sabe a cuál corresponde cada dato.
            diseno_mwh: diseno.filter(|_| !varias),
            plena_mwh: plena.filter(|_| !varias),
            ciclos: ciclos.filter(|_| !varias),
            detalle_requiere_admin: sin_permiso,
        })
        .collect())
}

/// Impresoras instaladas para el usuario.
pub fn impresoras() -> Result<Vec<Impresora>, ErrorSonda> {
    let filas = wmi::consultar(
        wmi::CIMV2,
        "SELECT Name, Default, PortName, DriverName, WorkOffline, Network, Shared, \
         PrinterStatus FROM Win32_Printer",
    )?;
    // Dirección de cada puerto TCP/IP estándar, por el nombre del puerto.
    let puertos_tcp: std::collections::HashMap<String, String> = wmi::consultar(
        wmi::CIMV2,
        "SELECT Name, HostAddress FROM Win32_TCPIPPrinterPort",
    )
    .unwrap_or_default()
    .iter()
    .filter_map(|f| Some((wmi::texto(f, "Name")?, wmi::texto(f, "HostAddress")?)))
    .collect();
    let mut impresoras: Vec<Impresora> = filas
        .iter()
        .map(|f| {
            let puerto = wmi::texto(f, "PortName").unwrap_or_default();
            let conexion = decodificar::conexion_impresora(
                &puerto,
                puertos_tcp.get(&puerto).map(String::as_str),
                wmi::booleano(f, "Network").unwrap_or(false),
            );
            Impresora {
                nombre: wmi::texto(f, "Name").unwrap_or_else(|| "impresora".into()),
                predeterminada: wmi::booleano(f, "Default").unwrap_or(false),
                puerto,
                controlador: wmi::texto(f, "DriverName").unwrap_or_default(),
                en_red: conexion.en_red,
                compartida: wmi::booleano(f, "Shared").unwrap_or(false),
                // 7 = «sin conexión» en PrinterStatus.
                sin_conexion: wmi::booleano(f, "WorkOffline").unwrap_or(false)
                    || wmi::entero(f, "PrinterStatus") == Some(7),
                conexion: conexion.tipo.to_owned(),
                direccion: conexion.direccion,
            }
        })
        .collect();
    impresoras.sort_by(|a, b| {
        b.predeterminada
            .cmp(&a.predeterminada)
            .then_with(|| a.nombre.to_lowercase().cmp(&b.nombre.to_lowercase()))
    });
    Ok(impresoras)
}

/// Dispositivos que el Administrador de dispositivos marca con un problema.
pub fn dispositivos_con_error() -> Result<Vec<DispositivoConError>, ErrorSonda> {
    let filas = wmi::consultar(
        wmi::CIMV2,
        "SELECT Name, PNPClass, DeviceID, ConfigManagerErrorCode FROM Win32_PnPEntity \
         WHERE ConfigManagerErrorCode <> 0",
    )?;
    let mut dispositivos: Vec<DispositivoConError> = filas
        .iter()
        .map(|f| {
            let codigo = natural32(f, "ConfigManagerErrorCode").unwrap_or(0);
            DispositivoConError {
                nombre: wmi::texto(f, "Name").unwrap_or_else(|| "dispositivo desconocido".into()),
                clase: wmi::texto(f, "PNPClass").unwrap_or_default(),
                id: wmi::texto(f, "DeviceID").unwrap_or_default(),
                codigo,
                problema: decodificar::problema_dispositivo(codigo).into(),
            }
        })
        .collect();
    dispositivos.sort_by_key(|d| d.nombre.to_lowercase());
    Ok(dispositivos)
}
