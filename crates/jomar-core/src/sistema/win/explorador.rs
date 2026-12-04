//! Abrir una carpeta en el Explorador de archivos.

use std::os::windows::ffi::OsStrExt;
use std::path::Path;

use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
use windows::core::{PCWSTR, w};

use crate::error::ErrorSonda;

/// `ShellExecuteW` devuelve un valor mayor que 32 cuando tiene éxito.
const UMBRAL_EXITO: isize = 32;

/// Abre la carpeta en una ventana del Explorador, sin esperar a que se
/// cierre.
pub fn abrir_carpeta(carpeta: &Path) -> Result<(), ErrorSonda> {
    let ruta: Vec<u16> = carpeta
        .as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    // SAFETY: las cadenas son UTF-16 terminadas en nulo y viven durante la
    // llamada; no se pasa ventana propietaria.
    let resultado = unsafe {
        ShellExecuteW(
            None,
            w!("open"),
            PCWSTR(ruta.as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            SW_SHOWNORMAL,
        )
    };
    if resultado.0 as isize > UMBRAL_EXITO {
        Ok(())
    } else {
        Err(ErrorSonda::Fallo(format!(
            "no se pudo abrir {} (código {})",
            carpeta.display(),
            resultado.0 as isize
        )))
    }
}
