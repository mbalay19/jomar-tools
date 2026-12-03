//! Consultas al sistema operativo.
//!
//! La implementación real está en `win` y solo se compila en Windows. En
//! los demás sistemas, `otros` ofrece las mismas funciones devolviendo «no
//! disponible», para que las herramientas compilen y sus tests se puedan
//! ejecutar en cualquier máquina.

pub mod decodificar;
mod terminal;

#[cfg(not(windows))]
mod otros;
#[cfg(windows)]
mod win;

#[cfg(not(windows))]
pub use otros::*;
pub use terminal::{abrir_en_windows_terminal, en_windows_terminal, ruta_windows_terminal};
#[cfg(windows)]
pub use win::*;
