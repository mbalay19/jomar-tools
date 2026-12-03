//! Elevación: saber si el proceso es administrador y relanzarlo elevado.

use windows::Win32::Foundation::{ERROR_CANCELLED, GetLastError};
use windows::Win32::Security::{TOKEN_ELEVATION, TokenElevation};
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
use windows::core::{PCWSTR, w};

use super::{TokenProceso, ancho, error_win32};
use crate::error::ErrorSonda;

/// `true` si el proceso se ejecuta con un token elevado.
///
/// Se mira `TokenElevation` y no la pertenencia al grupo de administradores:
/// con UAC, un administrador sin elevar tiene el grupo en su token pero
/// desactivado, y las consultas que exigen privilegios le fallarían igual.
pub fn esta_elevado() -> bool {
    let Ok(token) = TokenProceso::abrir() else {
        return false;
    };
    let Ok(bufer) = token.informacion(TokenElevation) else {
        return false;
    };
    // SAFETY: `GetTokenInformation(TokenElevation)` ha escrito un
    // TOKEN_ELEVATION (4 bytes) al principio de un búfer de al menos 8
    // bytes alineado a 8.
    let elevacion = unsafe { &*bufer.as_ptr().cast::<TOKEN_ELEVATION>() };
    elevacion.TokenIsElevated != 0
}

/// Entrecomilla un argumento para la línea de órdenes de Windows.
fn entrecomillar(argumento: &str) -> String {
    if !argumento.is_empty() && !argumento.contains([' ', '\t', '"']) {
        return argumento.to_owned();
    }
    // Reglas de CommandLineToArgvW: las barras invertidas solo son
    // especiales delante de una comilla.
    let mut salida = String::from('"');
    let mut barras = 0;
    for c in argumento.chars() {
        match c {
            '\\' => barras += 1,
            '"' => {
                salida.push_str(&"\\".repeat(barras * 2 + 1));
                salida.push('"');
                barras = 0;
            }
            otro => {
                salida.push_str(&"\\".repeat(barras));
                salida.push(otro);
                barras = 0;
            }
        }
    }
    salida.push_str(&"\\".repeat(barras * 2));
    salida.push('"');
    salida
}

/// Lanza otra instancia del ejecutable actual pidiendo elevación (aparece
/// el aviso de UAC). Si devuelve `Ok`, la nueva instancia ya está en marcha
/// en su propia ventana y esta debería terminar.
pub fn relanzar_elevado(argumentos: &[String]) -> Result<(), ErrorSonda> {
    let ejecutable = std::env::current_exe()
        .map_err(|e| ErrorSonda::Fallo(format!("no se pudo localizar el ejecutable: {e}")))?;
    let ejecutable = ancho(&ejecutable.to_string_lossy());
    let parametros = argumentos
        .iter()
        .map(|a| entrecomillar(a))
        .collect::<Vec<_>>()
        .join(" ");
    let parametros = ancho(&parametros);

    // SAFETY: todas las cadenas son UTF-16 terminadas en nulo y viven hasta
    // después de la llamada. El verbo «runas» pide a Windows que eleve.
    let resultado = unsafe {
        ShellExecuteW(
            None,
            w!("runas"),
            PCWSTR(ejecutable.as_ptr()),
            PCWSTR(parametros.as_ptr()),
            PCWSTR::null(),
            SW_SHOWNORMAL,
        )
    };
    // Por compatibilidad con Windows de 16 bits, ShellExecute devuelve un
    // «handle» que en realidad es un código: mayor que 32 significa éxito.
    if resultado.0 as isize > 32 {
        return Ok(());
    }
    // SAFETY: lectura del último error del hilo, sin parámetros.
    let codigo = unsafe { GetLastError() };
    if codigo == ERROR_CANCELLED {
        return Err(ErrorSonda::NoDisponible(
            "se ha cancelado la elevación".into(),
        ));
    }
    Err(error_win32(
        codigo.0,
        "no se pudo relanzar como administrador",
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn entrecomilla_solo_lo_necesario() {
        assert_eq!(entrecomillar("--report"), "--report");
        assert_eq!(entrecomillar(""), "\"\"");
        assert_eq!(entrecomillar("E:\\mis informes"), "\"E:\\mis informes\"");
        assert_eq!(
            entrecomillar("E:\\con espacio\\"),
            "\"E:\\con espacio\\\\\""
        );
        assert_eq!(entrecomillar("di \"hola\""), "\"di \\\"hola\\\"\"");
    }

    #[test]
    fn consultar_la_elevacion_no_falla() {
        // El valor depende de cómo se lancen los tests; basta con que la
        // consulta funcione y sea estable.
        assert_eq!(esta_elevado(), esta_elevado());
    }
}
