//! Software: versión y activación de Windows, Microsoft 365 y programas
//! instalados.

use std::collections::HashSet;

use super::registro::{self, Clave, Raiz};
use super::wmi;
use crate::error::ErrorSonda;
use crate::sistema::decodificar;
use crate::types::{Activacion, EstadoLicencia, Office, OrigenPrograma, Programa, Windows};

const CLAVE_VERSION: &str = r"SOFTWARE\Microsoft\Windows NT\CurrentVersion";
/// Configuración de Office instalado con «Hacer clic y ejecutar», que es
/// como se instala Microsoft 365.
const CLAVE_OFFICE: &str = r"SOFTWARE\Microsoft\Office\ClickToRun\Configuration";
/// Identificador de aplicación de Windows en el servicio de licencias.
const APLICACION_WINDOWS: &str = "55c92734-d682-4d71-983e-d6ec3f16059f";

/// Las tres listas de programas instalados que mantiene Windows.
const CLAVES_PROGRAMAS: [(Raiz, &str, OrigenPrograma); 3] = [
    (
        Raiz::Maquina,
        r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall",
        OrigenPrograma::Equipo64,
    ),
    (
        Raiz::Maquina,
        r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall",
        OrigenPrograma::Equipo32,
    ),
    (
        Raiz::Usuario,
        r"Software\Microsoft\Windows\CurrentVersion\Uninstall",
        OrigenPrograma::Usuario,
    ),
];

/// Edición, versión y compilación de Windows.
pub fn windows() -> Result<Windows, ErrorSonda> {
    let filas = wmi::consultar(
        wmi::CIMV2,
        "SELECT Caption, BuildNumber, OSArchitecture, InstallDate FROM Win32_OperatingSystem",
    )?;
    let Some(f) = filas.first() else {
        return Err(ErrorSonda::NoDisponible(
            "Windows no informa de su versión".into(),
        ));
    };
    let version = registro::abrir_clave(Raiz::Maquina, CLAVE_VERSION);
    let del_registro = |valor: &str| {
        version
            .as_ref()
            .and_then(|clave| clave.texto(valor))
            .unwrap_or_default()
    };
    let compilacion = wmi::texto(f, "BuildNumber").unwrap_or_default();
    // «UBR» es el número de revisión que sube con cada actualización
    // mensual: es lo que distingue un equipo al día de uno atrasado.
    let revision = version.as_ref().and_then(|clave| clave.dword("UBR"));
    Ok(Windows {
        nombre: wmi::texto(f, "Caption").unwrap_or_else(|| "Windows".into()),
        edicion: del_registro("EditionID"),
        version: del_registro("DisplayVersion"),
        compilacion: match revision {
            Some(revision) => format!("{compilacion}.{revision}"),
            None => compilacion,
        },
        arquitectura: wmi::texto(f, "OSArchitecture").unwrap_or_default(),
        instalado_el: wmi::texto(f, "InstallDate")
            .and_then(|t| decodificar::fecha_cim(&t))
            .map(|fecha| fecha.chars().take(10).collect()),
    })
}

/// Estado de la licencia de Windows según el servicio de licencias.
pub fn activacion() -> Result<Activacion, ErrorSonda> {
    let filas = wmi::consultar(
        wmi::CIMV2,
        &format!(
            "SELECT Name, Description, LicenseStatus, PartialProductKey \
             FROM SoftwareLicensingProduct \
             WHERE ApplicationID = '{APLICACION_WINDOWS}' AND PartialProductKey IS NOT NULL"
        ),
    )?;
    // Puede haber varias licencias instaladas (la de fábrica y otra
    // posterior): manda la que esté activada.
    let fila = filas
        .iter()
        .find(|f| wmi::entero(f, "LicenseStatus") == Some(1))
        .or_else(|| filas.first());
    let Some(f) = fila else {
        return Ok(Activacion {
            estado: EstadoLicencia::SinLicencia,
            producto: String::new(),
            canal: String::new(),
            clave_parcial: String::new(),
        });
    };
    Ok(Activacion {
        estado: EstadoLicencia::de_codigo(wmi::entero(f, "LicenseStatus")),
        producto: wmi::texto(f, "Name").unwrap_or_default(),
        canal: decodificar::canal_licencia(&wmi::texto(f, "Description").unwrap_or_default())
            .into(),
        clave_parcial: wmi::texto(f, "PartialProductKey").unwrap_or_default(),
    })
}

/// Microsoft 365 u Office instalado con «Hacer clic y ejecutar». `None`
/// si no está instalado (un Office antiguo con instalador MSI aparece en
/// la lista de programas).
pub fn office() -> Result<Option<Office>, ErrorSonda> {
    let Some(clave) = registro::abrir_clave(Raiz::Maquina, CLAVE_OFFICE) else {
        return Ok(None);
    };
    let texto = |valor: &str| clave.texto(valor).unwrap_or_default();
    let version = clave
        .texto("VersionToReport")
        .or_else(|| clave.texto("ClientVersionToReport"));
    let Some(version) = version else {
        // La clave puede quedar vacía tras desinstalar.
        return Ok(None);
    };
    // El canal vigente es el de `UpdateChannel`; `CDNBaseUrl` es aquel con
    // el que se instaló.
    let canal = clave
        .texto("UpdateChannel")
        .or_else(|| clave.texto("CDNBaseUrl"))
        .unwrap_or_default();
    Ok(Some(Office {
        productos: decodificar::productos_office(&texto("ProductReleaseIds")),
        version,
        canal: decodificar::canal_office(&canal).into(),
        arquitectura: texto("Platform"),
        idioma: texto("ClientCulture"),
        actualizaciones: clave
            .texto("UpdatesEnabled")
            .map(|v| v.eq_ignore_ascii_case("true")),
    }))
}

/// Lee una entrada de la lista de programas; `None` si es un componente
/// interno que Windows no enseña en «Aplicaciones instaladas».
fn programa(clave: &Clave, origen: OrigenPrograma) -> Option<Programa> {
    let nombre = clave.texto("DisplayName")?;
    if !decodificar::programa_visible(
        clave.dword("SystemComponent"),
        clave.texto("ParentKeyName").as_deref(),
        clave.texto("ReleaseType").as_deref(),
    ) {
        return None;
    }
    Some(Programa {
        nombre,
        version: clave.texto("DisplayVersion").unwrap_or_default(),
        editor: clave.texto("Publisher").unwrap_or_default(),
        instalado_el: clave
            .texto("InstallDate")
            .and_then(|f| decodificar::fecha_instalacion(&f))
            .unwrap_or_default(),
        origen,
    })
}

/// Programas instalados, por orden alfabético.
pub fn programas() -> Result<Vec<Programa>, ErrorSonda> {
    let mut vistos = HashSet::new();
    let mut programas = Vec::new();
    let mut alguna_lista = false;
    for (raiz, ruta, origen) in CLAVES_PROGRAMAS {
        let Some(lista) = registro::abrir_clave(raiz, ruta) else {
            continue;
        };
        alguna_lista = true;
        for nombre in lista.subclaves() {
            let Some(entrada) = lista.subclave(&nombre).and_then(|c| programa(&c, origen)) else {
                continue;
            };
            // Algunos instaladores se registran en dos listas a la vez.
            if vistos.insert((entrada.nombre.to_lowercase(), entrada.version.clone())) {
                programas.push(entrada);
            }
        }
    }
    if !alguna_lista {
        return Err(ErrorSonda::Fallo(
            "no se pudo leer la lista de programas del registro".into(),
        ));
    }
    programas.sort_by_key(|p| p.nombre.to_lowercase());
    Ok(programas)
}
