//! Implementación para Windows con APIs nativas (crate `windows`), WMI y
//! registro. Todo el `unsafe` del proyecto está en este directorio.

mod consola;
pub mod descubrir;
mod discos;
mod elevacion;
mod eventos;
mod explorador;
mod hardware;
mod red;
mod registro;
mod seguridad;
mod servicios;
mod software;
mod union;
mod usuarios;
mod wmi;

use core::ffi::c_void;

use windows::Win32::Foundation::{
    CloseHandle, E_ACCESSDENIED, HANDLE, HLOCAL, LocalFree, WIN32_ERROR,
};
use windows::Win32::NetworkManagement::NetManagement::NetApiBufferFree;
use windows::Win32::Security::{
    GetTokenInformation, LookupAccountSidW, PSID, SID_NAME_USE, TOKEN_INFORMATION_CLASS,
    TOKEN_QUERY,
};
use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
use windows::core::{PCWSTR, PWSTR};

pub use consola::{IconoConsola, poner_icono_consola};
pub use discos::{discos_fisicos, fiabilidad_discos};
pub use elevacion::{elevacion, esta_elevado, relanzar_elevado};
pub use eventos::{apagados_inesperados, eventos_aplicacion, eventos_sistema};
pub use explorador::abrir_carpeta;
pub use hardware::{baterias, dispositivos_con_error, hardware, impresoras, memoria_fisica, video};
pub use red::{config_red, proxy, puertos_escucha, unidades_red, wifi};
pub use seguridad::{
    actualizaciones, antivirus, bitlocker, defender, firewall, seguridad_sistema, tpm,
};
pub use servicios::{programas_inicio, servicios_detenidos, tareas_programadas};
pub use software::{activacion, office, programas, windows};
pub use union::union;
pub use usuarios::{administradores, perfiles, sesiones, usuario_actual, usuarios_locales};

use crate::error::ErrorSonda;

/// `ERROR_ACCESS_DENIED`.
const ACCESO_DENEGADO: u32 = 5;

/// Convierte un texto en UTF-16 terminado en nulo, como esperan las APIs
/// `…W` de Windows.
fn ancho(texto: &str) -> Vec<u16> {
    texto.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Copia una cadena UTF-16 de Windows. Un puntero nulo da una cadena vacía.
///
/// # Safety
/// Si no es nulo, `puntero` debe apuntar a una cadena UTF-16 terminada en
/// nulo y válida durante la llamada.
unsafe fn texto(puntero: PWSTR) -> String {
    if puntero.is_null() {
        return String::new();
    }
    // SAFETY: el llamante garantiza que la cadena es válida y termina en nulo.
    String::from_utf16_lossy(unsafe { puntero.as_wide() })
}

/// Error a partir de un código Win32 (los que devuelven las APIs `Net…`).
fn error_win32(codigo: u32, operacion: &str) -> ErrorSonda {
    if codigo == ACCESO_DENEGADO {
        return ErrorSonda::RequiereAdmin;
    }
    let mensaje = WIN32_ERROR(codigo).to_hresult().message();
    ErrorSonda::Fallo(format!("{operacion}: {} (código {codigo})", mensaje.trim()))
}

/// Error a partir de un `windows::core::Error`.
fn error_windows(error: &windows::core::Error, operacion: &str) -> ErrorSonda {
    if error.code() == E_ACCESSDENIED {
        return ErrorSonda::RequiereAdmin;
    }
    ErrorSonda::Fallo(format!(
        "{operacion}: {} ({:#010X})",
        error.message().trim(),
        error.code().0
    ))
}

/// Memoria reservada por las APIs `Net…`; se libera con `NetApiBufferFree`.
struct BufferNet(*const c_void);

impl Drop for BufferNet {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: el puntero lo devolvió una API `Net…` y solo se libera
            // aquí, una vez.
            unsafe {
                NetApiBufferFree(Some(self.0));
            }
        }
    }
}

/// Memoria reservada con `LocalAlloc` por una API de Windows.
struct MemoriaLocal(*mut c_void);

impl Drop for MemoriaLocal {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: el puntero lo reservó Windows con `LocalAlloc` y solo
            // se libera aquí, una vez.
            unsafe {
                LocalFree(Some(HLOCAL(self.0)));
            }
        }
    }
}

/// Token del proceso actual abierto para consulta.
struct TokenProceso(HANDLE);

impl TokenProceso {
    fn abrir() -> windows::core::Result<Self> {
        let mut token = HANDLE::default();
        // SAFETY: `GetCurrentProcess` devuelve un pseudo-handle siempre
        // válido y `token` es una variable local donde escribir el handle.
        unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &raw mut token)? };
        Ok(Self(token))
    }

    /// Lee una clase de información que es un entero de 32 bits, como
    /// `TokenElevation` o `TokenElevationType`.
    ///
    /// La longitud que se declara tiene que ser exactamente la del dato:
    /// con un búfer mayor, `TokenElevation` falla con ERROR_BAD_LENGTH. Por
    /// eso estas clases no se leen con [`TokenProceso::informacion`].
    fn entero(&self, clase: TOKEN_INFORMATION_CLASS) -> windows::core::Result<u32> {
        let mut valor = 0u32;
        let mut escritos = 0u32;
        // SAFETY: el búfer es una variable local de 4 bytes y se declara
        // esa misma longitud.
        unsafe {
            GetTokenInformation(
                self.0,
                clase,
                Some((&raw mut valor).cast()),
                size_of::<u32>() as u32,
                &raw mut escritos,
            )?;
        }
        Ok(valor)
    }

    /// Lee una clase de información de tamaño variable. El búfer es de
    /// `u64` para garantizar la alineación de las estructuras que Windows
    /// escribe en él (contienen punteros).
    fn informacion(&self, clase: TOKEN_INFORMATION_CLASS) -> windows::core::Result<Vec<u64>> {
        let mut necesario = 0u32;
        // SAFETY: llamada de sondeo sin búfer; solo escribe en `necesario`.
        // Falla a propósito con ERROR_INSUFFICIENT_BUFFER.
        let _ = unsafe { GetTokenInformation(self.0, clase, None, 0, &raw mut necesario) };
        let mut bufer = vec![0u64; (necesario as usize).div_ceil(8).max(1)];
        let capacidad = u32::try_from(bufer.len() * 8).unwrap_or(u32::MAX);
        // SAFETY: el búfer tiene `capacidad` bytes escribibles y está
        // alineado a 8 bytes.
        unsafe {
            GetTokenInformation(
                self.0,
                clase,
                Some(bufer.as_mut_ptr().cast()),
                capacidad,
                &raw mut necesario,
            )?;
        }
        Ok(bufer)
    }
}

impl Drop for TokenProceso {
    fn drop(&mut self) {
        // SAFETY: el handle lo abrió `OpenProcessToken` y solo se cierra aquí.
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}

/// Cuenta a la que corresponde un SID.
struct Cuenta {
    dominio: String,
    nombre: String,
}

impl Cuenta {
    /// `DOMINIO\nombre`, o solo el nombre si no hay dominio.
    fn completa(&self) -> String {
        if self.dominio.is_empty() {
            self.nombre.clone()
        } else {
            format!("{}\\{}", self.dominio, self.nombre)
        }
    }
}

/// Resuelve un SID a su cuenta. Devuelve `None` si Windows no lo conoce
/// (cuenta borrada, o cuenta de dominio/Entra sin conexión con su directorio).
///
/// # Safety
/// `sid` debe apuntar a un SID válido durante la llamada.
unsafe fn cuenta_de_sid(sid: PSID) -> Option<Cuenta> {
    // 256 caracteres es el máximo de un nombre de cuenta o de dominio.
    let mut nombre = [0u16; 257];
    let mut dominio = [0u16; 257];
    let mut largo_nombre = nombre.len() as u32;
    let mut largo_dominio = dominio.len() as u32;
    let mut uso = SID_NAME_USE::default();
    // SAFETY: los búferes son locales y sus tamaños se pasan en caracteres;
    // el llamante garantiza la validez del SID.
    unsafe {
        LookupAccountSidW(
            PCWSTR::null(),
            sid,
            Some(PWSTR(nombre.as_mut_ptr())),
            &raw mut largo_nombre,
            Some(PWSTR(dominio.as_mut_ptr())),
            &raw mut largo_dominio,
            &raw mut uso,
        )
        .ok()?;
    }
    let recortar = |bufer: &[u16], largo: u32| {
        String::from_utf16_lossy(&bufer[..(largo as usize).min(bufer.len())])
    };
    Some(Cuenta {
        dominio: recortar(&dominio, largo_dominio),
        nombre: recortar(&nombre, largo_nombre),
    })
}

/// Representación en texto de un SID (`S-1-5-21-…`).
///
/// # Safety
/// `sid` debe apuntar a un SID válido durante la llamada.
unsafe fn sid_a_texto(sid: PSID) -> String {
    use windows::Win32::Security::Authorization::ConvertSidToStringSidW;

    let mut cadena = PWSTR::null();
    // SAFETY: el llamante garantiza la validez del SID; `cadena` recibe un
    // puntero reservado con LocalAlloc que se libera al soltar la guarda.
    unsafe {
        if ConvertSidToStringSidW(sid, &raw mut cadena).is_err() {
            return String::new();
        }
        let _guarda = MemoriaLocal(cadena.0.cast());
        texto(cadena)
    }
}

/// Pruebas contra el equipo real. No comprueban valores concretos (dependen
/// de la máquina), sino que cada consulta responde o explica por qué no.
#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::EstadoAd;

    /// Acepta un resultado correcto o un «no disponible»/«requiere admin».
    fn responde<T: std::fmt::Debug>(resultado: &Result<T, ErrorSonda>) {
        if let Err(error) = resultado {
            assert!(error.es_esperado(), "fallo inesperado: {error:?}");
        }
    }

    #[test]
    fn conversion_a_utf16_termina_en_nulo() {
        assert_eq!(ancho("ñ"), [0x00F1, 0]);
        assert_eq!(ancho(""), [0]);
    }

    #[test]
    fn union_del_equipo() {
        let union = union().expect("la unión a AD siempre se puede consultar");
        assert_ne!(union.ad, EstadoAd::Desconocido);
        assert!(!union.ad_nombre.is_empty());
        assert!(union.entra_error.is_none(), "{:?}", union.entra_error);
        assert!(!union.resumen().is_empty());
    }

    #[test]
    fn el_acceso_denegado_se_traduce_en_requiere_administrador() {
        use windows::Win32::Foundation::ERROR_ACCESS_DENIED;

        // Código Win32, como lo devuelven las API `Net…`.
        assert_eq!(
            error_win32(ERROR_ACCESS_DENIED.0, "leer"),
            ErrorSonda::RequiereAdmin
        );
        // HRESULT, tanto el genérico como el de un error Win32 envuelto.
        let generico = windows::core::Error::from_hresult(E_ACCESSDENIED);
        assert_eq!(error_windows(&generico, "leer"), ErrorSonda::RequiereAdmin);
        let envuelto = windows::core::Error::from_hresult(ERROR_ACCESS_DENIED.to_hresult());
        assert_eq!(error_windows(&envuelto, "leer"), ErrorSonda::RequiereAdmin);
        // Cualquier otro error no se disfraza de falta de permisos.
        let otro = error_win32(2, "leer");
        assert!(
            matches!(&otro, ErrorSonda::Fallo(m) if m.contains("leer")),
            "{otro:?}"
        );
        let otro = windows::core::Error::from_hresult(windows::Win32::Foundation::E_FAIL);
        assert!(matches!(error_windows(&otro, "leer"), ErrorSonda::Fallo(_)));
    }

    #[test]
    fn usuario_actual_con_sid() {
        let usuario = usuario_actual().expect("usuario actual");
        assert!(usuario.sid.starts_with("S-1-"), "{usuario:?}");
        assert!(!usuario.cuenta.is_empty());
        assert_eq!(usuario.elevado, esta_elevado());
    }

    #[test]
    fn hay_al_menos_una_cuenta_local_y_un_administrador() {
        let usuarios = usuarios_locales().expect("usuarios locales");
        assert!(!usuarios.is_empty());
        assert!(usuarios.iter().all(|u| !u.nombre.is_empty()));

        let administradores = administradores().expect("administradores");
        assert!(!administradores.is_empty());
        assert!(administradores.iter().all(|m| m.sid.starts_with("S-1-")));
    }

    #[test]
    fn sesiones_y_perfiles() {
        // En un servicio de CI puede no haber sesión interactiva.
        assert!(sesiones().is_ok());
        let perfiles = perfiles().expect("perfiles");
        assert!(perfiles.iter().all(|p| !p.ruta.is_empty()));
    }

    #[test]
    fn seguridad_sin_fallos_inesperados() {
        let sistema = seguridad_sistema().expect("el registro siempre se puede leer");
        assert!(sistema.uac_activado.is_some());
        responde(&defender());
        responde(&antivirus());
        responde(&firewall());
        responde(&actualizaciones());
        // Sin elevación deben responder «requiere administrador», no fallar.
        responde(&bitlocker());
        responde(&tpm());
    }

    #[test]
    fn software_sin_fallos_inesperados() {
        let windows = windows().expect("Windows");
        assert!(windows.nombre.contains("Windows"), "{windows:?}");
        assert!(
            windows
                .compilacion
                .starts_with(|c: char| c.is_ascii_digit())
        );
        responde(&activacion());
        office().expect("Office");
        let programas = programas().expect("programas");
        assert!(!programas.is_empty());
        assert!(programas.iter().all(|p| !p.nombre.is_empty()));
        // Orden alfabético sin distinguir mayúsculas.
        assert!(
            programas
                .windows(2)
                .all(|par| par[0].nombre.to_lowercase() <= par[1].nombre.to_lowercase())
        );
    }

    #[test]
    fn servicios_inicio_y_tareas_sin_fallos_inesperados() {
        let servicios = servicios_detenidos().expect("servicios");
        assert!(servicios.iter().all(|s| !s.nombre.is_empty()));
        let inicio = programas_inicio().expect("programas de inicio");
        assert!(
            inicio
                .iter()
                .all(|p| !p.nombre.is_empty() || !p.comando.is_empty())
        );
        let tareas = tareas_programadas().expect("tareas programadas");
        assert!(tareas.iter().all(|t| !t.nombre.is_empty()));
        // Ninguna de las de Windows se cuela en la lista.
        assert!(
            tareas
                .iter()
                .all(|t| !t.ruta.to_lowercase().starts_with("\\microsoft\\"))
        );
    }

    #[test]
    fn eventos_sin_fallos_inesperados() {
        use crate::types::NivelEvento;

        for eventos in [
            eventos_sistema().expect("registro del sistema"),
            eventos_aplicacion().expect("registro de aplicaciones"),
        ] {
            for e in &eventos {
                assert!(!e.proveedor.is_empty(), "{e:?}");
                assert!(e.veces >= 1 && e.fecha > 1_600_000_000, "{e:?}");
                assert!(
                    matches!(e.nivel, NivelEvento::Critico | NivelEvento::Error),
                    "{e:?}"
                );
            }
            // Agrupados: no hay dos con el mismo origen e identificador.
            let mut claves: Vec<_> = eventos.iter().map(|e| (&e.proveedor, e.id)).collect();
            claves.sort();
            claves.dedup();
            assert_eq!(claves.len(), eventos.len());
        }
        let apagados = apagados_inesperados().expect("apagados inesperados");
        assert!(
            apagados
                .iter()
                .all(|e| [41, 6008, 1001].contains(&e.id) && e.veces == 1)
        );
        // Del más reciente al más antiguo.
        assert!(apagados.windows(2).all(|par| par[0].fecha >= par[1].fecha));
    }

    #[test]
    fn hardware_sin_fallos_inesperados() {
        let hardware = hardware().expect("hardware");
        assert!(!hardware.equipo.fabricante.is_empty() || !hardware.equipo.modelo.is_empty());
        assert!(!hardware.procesadores.is_empty());
        assert!(hardware.procesadores.iter().all(|p| p.hilos >= p.nucleos));
        let memoria = memoria_fisica().expect("memoria física");
        assert!(memoria.modulos.iter().all(|m| m.capacidad > 0));
        let video = video().expect("vídeo");
        assert!(video.graficas.iter().all(|g| !g.nombre.is_empty()));
        // Sin batería (sobremesa) la lista sale vacía.
        let baterias = baterias().expect("baterías");
        assert!(
            baterias
                .iter()
                .all(|b| b.carga_pct.is_none_or(|c| c <= 100))
        );
        impresoras().expect("impresoras");
        let dispositivos = dispositivos_con_error().expect("dispositivos");
        assert!(dispositivos.iter().all(|d| d.codigo != 0));
    }

    #[test]
    fn red_sin_fallos_inesperados() {
        let adaptadores = config_red().expect("configuración IP");
        assert!(adaptadores.iter().all(|a| !a.adaptador.is_empty()));
        // Sin Wi-Fi la lista sale vacía; con Wi-Fi, cada adaptador con nombre.
        let wifi = wifi().expect("Wi-Fi");
        assert!(wifi.iter().all(|w| !w.adaptador.is_empty()));
        let unidades = unidades_red().expect("unidades de red");
        assert!(unidades.iter().all(|u| u.letra.len() == 2));
        proxy().expect("proxy");
        let puertos = puertos_escucha().expect("puertos en escucha");
        // Todo Windows escucha al menos en el 135 (RPC).
        assert!(puertos.iter().any(|p| p.puerto == 135), "{puertos:?}");
        assert!(puertos.iter().all(|p| !p.direcciones.is_empty()));
    }

    #[test]
    fn discos_fisicos_y_su_fiabilidad() {
        let discos = discos_fisicos().expect("discos físicos");
        assert!(!discos.is_empty());
        assert!(discos.iter().all(|d| !d.nombre.is_empty() && d.tamano > 0));
        // Sin elevación, «requiere administrador»; nunca un fallo.
        responde(&fiabilidad_discos());
    }
}
