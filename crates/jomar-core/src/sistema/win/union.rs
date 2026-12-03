//! Unión del equipo a Active Directory y a Microsoft Entra ID.

use windows::Win32::Foundation::ERROR_NO_SUCH_DOMAIN;
use windows::Win32::NetworkManagement::NetManagement::{
    DSREG_DEVICE_JOIN, DSREG_JOIN_INFO, DSREG_WORKPLACE_JOIN, NERR_Success, NETSETUP_JOIN_STATUS,
    NetFreeAadJoinInformation, NetGetAadJoinInformation, NetGetJoinInformation, NetSetupDomainName,
    NetSetupUnjoined, NetSetupWorkgroupName,
};
use windows::Win32::Networking::ActiveDirectory::{
    DOMAIN_CONTROLLER_INFOW, DS_RETURN_DNS_NAME, DsGetDcNameW,
};
use windows::core::{PCWSTR, PWSTR};

use super::{BufferNet, error_win32, error_windows, texto};
use crate::error::ErrorSonda;
use crate::types::{ControladorDominio, EstadoAd, TipoEntra, Union, UnionEntra};

/// Estado de unión completo. Solo falla si no se puede consultar ni
/// siquiera la parte de Active Directory; los problemas con Entra ID o con
/// el controlador de dominio se devuelven dentro del resultado.
pub fn union() -> Result<Union, ErrorSonda> {
    let (ad, ad_nombre) = union_ad()?;
    let (entra, entra_error) = match union_entra() {
        Ok(entra) => (entra, None),
        Err(error) => (None, Some(error.to_string())),
    };
    let (controlador, controlador_error) = if ad == EstadoAd::Dominio {
        match controlador_de_dominio() {
            Ok(controlador) => (Some(controlador), None),
            Err(error) => (None, Some(error.to_string())),
        }
    } else {
        (None, None)
    };
    Ok(Union {
        ad,
        ad_nombre,
        entra,
        entra_error,
        controlador,
        controlador_error,
    })
}

fn union_ad() -> Result<(EstadoAd, String), ErrorSonda> {
    let mut nombre = PWSTR::null();
    let mut estado = NETSETUP_JOIN_STATUS::default();
    // SAFETY: servidor nulo = equipo local; las dos salidas son variables
    // locales. El búfer del nombre lo reserva Windows y se libera con la
    // guarda.
    let codigo = unsafe { NetGetJoinInformation(PCWSTR::null(), &raw mut nombre, &raw mut estado) };
    if codigo != NERR_Success {
        return Err(error_win32(
            codigo,
            "no se pudo consultar la unión al dominio",
        ));
    }
    let _guarda = BufferNet(nombre.0.cast());
    // SAFETY: tras NERR_Success, `nombre` es nulo o una cadena válida.
    let nombre = unsafe { texto(nombre) };
    let estado = if estado == NetSetupDomainName {
        EstadoAd::Dominio
    } else if estado == NetSetupWorkgroupName {
        EstadoAd::GrupoDeTrabajo
    } else if estado == NetSetupUnjoined {
        EstadoAd::SinUnir
    } else {
        EstadoAd::Desconocido
    };
    Ok((estado, nombre))
}

/// Libera la estructura de `NetGetAadJoinInformation`.
struct InfoEntra(*mut DSREG_JOIN_INFO);

impl Drop for InfoEntra {
    fn drop(&mut self) {
        // SAFETY: el puntero lo devolvió NetGetAadJoinInformation y esta es
        // la única liberación. Hay que usar su función propia, no
        // NetApiBufferFree: la estructura contiene un certificado.
        unsafe { NetFreeAadJoinInformation(Some(self.0)) };
    }
}

fn union_entra() -> Result<Option<UnionEntra>, ErrorSonda> {
    // SAFETY: tenant nulo = información de unión del propio equipo.
    let puntero = unsafe { NetGetAadJoinInformation(PCWSTR::null()) }
        .map_err(|e| error_windows(&e, "no se pudo consultar Entra ID"))?;
    // Un equipo sin unir devuelve éxito y un puntero nulo.
    if puntero.is_null() {
        return Ok(None);
    }
    let guarda = InfoEntra(puntero);
    // SAFETY: el puntero no es nulo y la estructura vive hasta que se
    // suelta la guarda, al final de la función.
    let info = unsafe { &*guarda.0 };
    let tipo = if info.joinType == DSREG_DEVICE_JOIN {
        TipoEntra::Unido
    } else if info.joinType == DSREG_WORKPLACE_JOIN {
        TipoEntra::Registrado
    } else {
        TipoEntra::Desconocido
    };
    // SAFETY: cada campo es nulo o una cadena UTF-16 válida mientras viva
    // la estructura; `pUserInfo` puede ser nulo y se comprueba.
    let entra = unsafe {
        UnionEntra {
            tipo,
            dispositivo_id: texto(info.pszDeviceId),
            tenant_id: texto(info.pszTenantId),
            tenant_nombre: texto(info.pszTenantDisplayName),
            idp_dominio: texto(info.pszIdpDomain),
            usuario_union: texto(info.pszJoinUserEmail),
            usuario_actual: if info.pUserInfo.is_null() {
                String::new()
            } else {
                texto((*info.pUserInfo).pszUserEmail)
            },
            mdm_url: texto(info.pszMdmEnrollmentUrl),
            mdm_cumplimiento_url: texto(info.pszMdmComplianceUrl),
        }
    };
    Ok(Some(entra))
}

fn controlador_de_dominio() -> Result<ControladorDominio, ErrorSonda> {
    let mut puntero: *mut DOMAIN_CONTROLLER_INFOW = std::ptr::null_mut();
    // SAFETY: todos los parámetros de entrada nulos = dominio del equipo
    // local; la salida es una variable local.
    let codigo = unsafe {
        DsGetDcNameW(
            PCWSTR::null(),
            PCWSTR::null(),
            None,
            PCWSTR::null(),
            DS_RETURN_DNS_NAME,
            &raw mut puntero,
        )
    };
    if codigo == ERROR_NO_SUCH_DOMAIN.0 {
        // Lo normal en un portátil fuera de la oficina y sin VPN.
        return Err(ErrorSonda::NoDisponible(
            "no se localiza ningún controlador de dominio (¿fuera de la red de la oficina?)".into(),
        ));
    }
    if codigo != 0 || puntero.is_null() {
        return Err(error_win32(
            codigo,
            "no se pudo localizar el controlador de dominio",
        ));
    }
    let _guarda = BufferNet(puntero.cast());
    // SAFETY: con código 0 el puntero apunta a una estructura válida hasta
    // que se libera la guarda; sus cadenas son nulas o válidas.
    let controlador = unsafe {
        let info = &*puntero;
        // Nombre y dirección llegan con el prefijo `\\`.
        let limpio = |p: PWSTR| texto(p).trim_start_matches('\\').to_owned();
        ControladorDominio {
            nombre: limpio(info.DomainControllerName),
            direccion: limpio(info.DomainControllerAddress),
            dominio: texto(info.DomainName),
            bosque: texto(info.DnsForestName),
            sitio: texto(info.DcSiteName),
        }
    };
    Ok(controlador)
}
