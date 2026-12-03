//! Icono de la ventana de la consola clásica (conhost).
//!
//! Cuando la herramienta se lanza desde una consola ya abierta (o con
//! `conhost.exe`), la ventana conserva el icono genérico de la consola.
//! Aquí se le pone el icono incrustado en el ejecutable mientras dura la
//! ejecución y se le devuelve el suyo al salir.

use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::System::Console::GetConsoleWindow;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::{
    DestroyIcon, GetSystemMetrics, HICON, ICON_BIG, ICON_SMALL, IMAGE_ICON, LR_DEFAULTCOLOR,
    LoadImageW, SM_CXICON, SM_CXSMICON, SM_CYICON, SM_CYSMICON, SMTO_ABORTIFHUNG,
    SYSTEM_METRICS_INDEX, SendMessageTimeoutW, WM_SETICON,
};
use windows::core::PCWSTR;

use crate::diagnostico;

/// Identificador del icono en los recursos del ejecutable: `winresource`
/// lo incrusta con el número 1.
const ID_ICONO: usize = 1;

/// Espera máxima a que la ventana de la consola atienda el mensaje. La
/// ventana pertenece a otro proceso (conhost): si no responde, se sigue
/// sin icono en lugar de bloquear el arranque.
const ESPERA_MS: u32 = 500;

/// Icono puesto en la ventana de la consola. Al soltarlo se restaura el
/// que tenía la ventana y se liberan los iconos cargados.
pub struct IconoConsola {
    ventana: HWND,
    /// Iconos pequeño y grande cargados por este proceso.
    propios: [HICON; 2],
    /// Los que tenía la ventana (0 si usaba el de su clase).
    anteriores: [isize; 2],
}

/// Carga el icono del ejecutable con el tamaño que indican dos métricas
/// del sistema (ancho y alto).
fn cargar(ancho: SYSTEM_METRICS_INDEX, alto: SYSTEM_METRICS_INDEX) -> Option<HICON> {
    // SAFETY: `GetModuleHandleW(None)` devuelve el módulo del propio
    // ejecutable. El nombre del recurso es un identificador numérico
    // (MAKEINTRESOURCE), no un puntero que se vaya a leer.
    unsafe {
        let modulo = GetModuleHandleW(None).ok()?;
        let icono = LoadImageW(
            Some(modulo.into()),
            PCWSTR(ID_ICONO as *const u16),
            IMAGE_ICON,
            GetSystemMetrics(ancho),
            GetSystemMetrics(alto),
            LR_DEFAULTCOLOR,
        )
        .ok()?;
        Some(HICON(icono.0))
    }
}

/// Envía `WM_SETICON` y devuelve el icono que había antes.
fn asignar(ventana: HWND, cual: u32, icono: isize) -> Option<isize> {
    let mut anterior = 0usize;
    // SAFETY: `ventana` es un handle de ventana (si ya no existe, la
    // llamada falla sin más) y `anterior` es una variable local.
    let atendido = unsafe {
        SendMessageTimeoutW(
            ventana,
            WM_SETICON,
            WPARAM(cual as usize),
            LPARAM(icono),
            SMTO_ABORTIFHUNG,
            ESPERA_MS,
            Some(&raw mut anterior),
        )
    };
    (atendido.0 != 0).then_some(anterior as isize)
}

/// Pone el icono de la herramienta en la ventana de la consola. Devuelve
/// `None` (y lo anota en el registro de diagnóstico) si no hay ventana, el
/// ejecutable no lleva icono o la ventana no responde.
///
/// Solo tiene sentido en la consola clásica: en Windows Terminal la
/// ventana de consola es una ventana oculta y el icono es el de la pestaña.
pub fn poner_icono_consola() -> Option<IconoConsola> {
    // SAFETY: llamada sin argumentos; devuelve nulo si no hay consola.
    let ventana = unsafe { GetConsoleWindow() };
    if ventana.0.is_null() {
        diagnostico::anotar("icono de consola: no hay ventana de consola");
        return None;
    }
    let (Some(pequeno), Some(grande)) = (
        cargar(SM_CXSMICON, SM_CYSMICON),
        cargar(SM_CXICON, SM_CYICON),
    ) else {
        diagnostico::anotar("icono de consola: el ejecutable no tiene icono incrustado");
        return None;
    };
    let propios = [pequeno, grande];
    let mut anteriores = [0isize; 2];
    for (i, cual) in [ICON_SMALL, ICON_BIG].into_iter().enumerate() {
        match asignar(ventana, cual, propios[i].0 as isize) {
            Some(anterior) => anteriores[i] = anterior,
            None => {
                diagnostico::anotar("icono de consola: la ventana no responde");
                // Deshace lo que se hubiera cambiado y libera los iconos.
                drop(IconoConsola {
                    ventana,
                    propios,
                    anteriores,
                });
                return None;
            }
        }
    }
    diagnostico::anotar("icono de consola: puesto");
    Some(IconoConsola {
        ventana,
        propios,
        anteriores,
    })
}

impl Drop for IconoConsola {
    fn drop(&mut self) {
        // Primero se devuelve a la ventana su icono: si se destruyera el
        // nuestro mientras lo usa, se quedaría sin ninguno.
        for (i, cual) in [ICON_SMALL, ICON_BIG].into_iter().enumerate() {
            let _ = asignar(self.ventana, cual, self.anteriores[i]);
        }
        for icono in self.propios {
            // SAFETY: los iconos los cargó `LoadImageW` sin `LR_SHARED`, son
            // de este proceso y solo se destruyen aquí.
            unsafe {
                let _ = DestroyIcon(icono);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sin_icono_incrustado_no_se_toca_la_ventana() {
        // El ejecutable de los tests no lleva recursos: haya o no consola,
        // la función debe rendirse sin fallar.
        assert!(poner_icono_consola().is_none());
    }
}
