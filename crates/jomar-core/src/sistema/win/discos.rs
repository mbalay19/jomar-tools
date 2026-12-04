//! Discos físicos y su salud, según el proveedor de almacenamiento de
//! Windows (el mismo que usa `Get-PhysicalDisk`) y, para los contadores de
//! fiabilidad, preguntando directamente al disco.

use core::ffi::c_void;

use windows::Win32::Foundation::{CloseHandle, HANDLE};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, FILE_FLAGS_AND_ATTRIBUTES, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
};
use windows::Win32::System::IO::DeviceIoControl;
use windows::core::PCWSTR;

use super::{ancho, wmi};
use crate::error::ErrorSonda;
use crate::sistema::decodificar;
use crate::types::{DiscoFisico, FiabilidadDisco, SaludDisco};

/// `IOCTL_STORAGE_QUERY_PROPERTY`.
const CONSULTAR_PROPIEDAD: u32 = 0x002D_1400;
/// `StorageDeviceProtocolSpecificProperty`.
const PROPIEDAD_DE_PROTOCOLO: u32 = 50;
/// `StorageDeviceTemperatureProperty`.
const PROPIEDAD_TEMPERATURA: u32 = 52;
/// `ProtocolTypeNvme`.
const PROTOCOLO_NVME: u32 = 3;
/// `NVMeDataTypeLogPage`.
const PAGINA_DE_LOG: u32 = 2;
/// Página de log «SMART / Health Information» de NVMe.
const LOG_DE_SALUD: u32 = 2;
/// Tamaño de esa página.
const LARGO_LOG: usize = 512;
/// Cabecera de la consulta (`STORAGE_PROPERTY_QUERY` sin sus parámetros).
const LARGO_CONSULTA: usize = 8;
/// `STORAGE_PROTOCOL_SPECIFIC_DATA`: diez enteros de 32 bits.
const LARGO_DATOS_PROTOCOLO: usize = 40;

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

/// Disco físico abierto solo para consultarlo.
struct Disco(HANDLE);

impl Disco {
    /// Abre `\\.\PhysicalDriveN` sin pedir ningún permiso de lectura ni de
    /// escritura: basta para las consultas de propiedades y no requiere
    /// administrador.
    fn abrir(numero: u32) -> Option<Self> {
        let ruta = ancho(&format!(r"\\.\PhysicalDrive{numero}"));
        // SAFETY: `ruta` es una cadena UTF-16 terminada en nulo. No se pide
        // acceso al contenido del disco.
        unsafe {
            CreateFileW(
                PCWSTR(ruta.as_ptr()),
                0,
                FILE_SHARE_READ | FILE_SHARE_WRITE,
                None,
                OPEN_EXISTING,
                FILE_FLAGS_AND_ATTRIBUTES(0),
                None,
            )
        }
        .ok()
        .map(Self)
    }

    /// Envía una consulta de propiedad y devuelve los bytes de respuesta.
    /// El búfer es de `u32` para que su contenido quede alineado.
    fn consultar(&self, bufer: &mut [u32], largo_consulta: usize) -> Option<usize> {
        let bytes = u32::try_from(bufer.len() * 4).ok()?;
        let mut devueltos = 0u32;
        let puntero: *mut c_void = bufer.as_mut_ptr().cast();
        // SAFETY: el mismo búfer hace de entrada y de salida, como admite
        // este IOCTL; tiene `bytes` bytes y la consulta ocupa los primeros
        // `largo_consulta`.
        unsafe {
            DeviceIoControl(
                self.0,
                CONSULTAR_PROPIEDAD,
                Some(puntero.cast_const()),
                u32::try_from(largo_consulta).ok()?,
                Some(puntero),
                bytes,
                Some(&raw mut devueltos),
                None,
            )
        }
        .ok()?;
        Some(devueltos as usize)
    }

    /// Página de salud de un disco NVMe; `None` si no es NVMe o no responde.
    fn salud_nvme(&self) -> Option<decodificar::SaludNvme> {
        let total = LARGO_CONSULTA + LARGO_DATOS_PROTOCOLO + LARGO_LOG;
        let mut bufer = vec![0u32; total.div_ceil(4)];
        // Consulta estándar de la propiedad específica del protocolo…
        bufer[0] = PROPIEDAD_DE_PROTOCOLO;
        bufer[1] = 0;
        // …pidiendo, por NVMe, la página de log de salud, que irá justo
        // detrás de esta estructura.
        bufer[2] = PROTOCOLO_NVME;
        bufer[3] = PAGINA_DE_LOG;
        bufer[4] = LOG_DE_SALUD;
        bufer[5] = 0;
        bufer[6] = LARGO_DATOS_PROTOCOLO as u32;
        bufer[7] = LARGO_LOG as u32;
        let devueltos = self.consultar(&mut bufer, total)?;
        if devueltos < total {
            return None;
        }
        let bytes: Vec<u8> = bufer
            .iter()
            .flat_map(|palabra| palabra.to_ne_bytes())
            .collect();
        // En la respuesta, la cabecera del descriptor ocupa lo mismo que la
        // de la consulta.
        decodificar::salud_nvme(bytes.get(LARGO_CONSULTA + LARGO_DATOS_PROTOCOLO..)?)
    }

    /// Temperatura que publica cualquier disco moderno, sea cual sea su bus.
    fn temperatura(&self) -> Option<u32> {
        let mut bufer = vec![0u32; 128];
        bufer[0] = PROPIEDAD_TEMPERATURA;
        bufer[1] = 0;
        let devueltos = self.consultar(&mut bufer, LARGO_CONSULTA + 4)?;
        let bytes: Vec<u8> = bufer
            .iter()
            .flat_map(|palabra| palabra.to_ne_bytes())
            .collect();
        decodificar::temperatura_de_disco(bytes.get(..devueltos)?)
    }
}

impl Drop for Disco {
    fn drop(&mut self) {
        // SAFETY: el handle lo abrió `CreateFileW` y solo se cierra aquí.
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}

fn natural(fila: &wmi::Fila, propiedad: &str) -> Option<u64> {
    wmi::entero(fila, propiedad).and_then(|n| u64::try_from(n).ok())
}

/// Contadores de un disco según WMI, buscándolos por su asociación con el
/// disco: así los entrega `Get-StorageReliabilityCounter`.
fn contadores_asociados(id_objeto: &str) -> Option<wmi::Fila> {
    let ruta = id_objeto.replace('\\', r"\\").replace('"', "\\\"");
    wmi::consultar(
        wmi::ALMACENAMIENTO,
        &format!(
            "ASSOCIATORS OF {{MSFT_PhysicalDisk.ObjectId=\"{ruta}\"}} \
             WHERE ResultClass = MSFT_StorageReliabilityCounter"
        ),
    )
    .ok()?
    .into_iter()
    .next()
}

/// Contadores de fiabilidad (temperatura, desgaste, horas de uso) de cada
/// disco físico: siempre una entrada por disco, aunque venga vacía.
///
/// Primero se pregunta al propio disco, que no exige administrador: la
/// página de salud de NVMe o, en su defecto, la temperatura. Lo que falte
/// se completa con los contadores de WMI, que Windows solo da a un
/// administrador (y que en muchos NVMe llegan vacíos).
pub fn fiabilidad_discos() -> Result<Vec<FiabilidadDisco>, ErrorSonda> {
    let discos = wmi::consultar(
        wmi::ALMACENAMIENTO,
        "SELECT DeviceId, ObjectId FROM MSFT_PhysicalDisk",
    )?;
    let de_wmi = wmi::consultar(
        wmi::ALMACENAMIENTO,
        "SELECT DeviceId, Temperature, Wear, PowerOnHours, ReadErrorsTotal, \
         WriteErrorsTotal FROM MSFT_StorageReliabilityCounter",
    );
    let sin_permiso = matches!(de_wmi, Err(ErrorSonda::RequiereAdmin));
    let de_wmi = de_wmi.unwrap_or_default();

    let mut fiabilidad: Vec<FiabilidadDisco> = discos
        .iter()
        .map(|disco| {
            let id = wmi::texto(disco, "DeviceId").unwrap_or_default();
            let mut f = FiabilidadDisco {
                id: id.clone(),
                temperatura_c: None,
                desgaste_pct: None,
                horas_encendido: None,
                errores_lectura: None,
                errores_escritura: None,
                errores_medio: None,
                apagados_bruscos: None,
                falta_por_admin: false,
            };
            if let Some(abierto) = id.parse().ok().and_then(Disco::abrir) {
                if let Some(nvme) = abierto.salud_nvme() {
                    f.temperatura_c = nvme.temperatura_c;
                    f.desgaste_pct = Some(nvme.desgaste_pct);
                    f.horas_encendido = Some(nvme.horas_encendido);
                    f.errores_medio = Some(nvme.errores_medio);
                    f.apagados_bruscos = Some(nvme.apagados_bruscos);
                } else {
                    f.temperatura_c = abierto.temperatura();
                }
            }
            let fila = de_wmi
                .iter()
                .find(|fila| wmi::texto(fila, "DeviceId").as_deref() == Some(id.as_str()))
                .cloned()
                .or_else(|| {
                    // Solo se intenta si falta algo: es una consulta lenta.
                    (f.desgaste_pct.is_none() && !sin_permiso)
                        .then(|| wmi::texto(disco, "ObjectId"))
                        .flatten()
                        .and_then(|objeto| contadores_asociados(&objeto))
                });
            if let Some(fila) = fila {
                let pequeno =
                    |propiedad| natural(&fila, propiedad).and_then(|n| u32::try_from(n).ok());
                // Algunos discos informan 0 por no saber la temperatura.
                f.temperatura_c = f
                    .temperatura_c
                    .or_else(|| pequeno("Temperature").filter(|n| *n > 0));
                f.desgaste_pct = f.desgaste_pct.or_else(|| pequeno("Wear"));
                f.horas_encendido = f.horas_encendido.or_else(|| natural(&fila, "PowerOnHours"));
                f.errores_lectura = natural(&fila, "ReadErrorsTotal");
                f.errores_escritura = natural(&fila, "WriteErrorsTotal");
            }
            // Sin elevación no se sabe si WMI habría aportado lo que falta.
            f.falta_por_admin =
                sin_permiso && (f.desgaste_pct.is_none() || f.horas_encendido.is_none());
            f
        })
        .collect();
    fiabilidad.sort_by(|a, b| a.id.cmp(&b.id));
    Ok(fiabilidad)
}
