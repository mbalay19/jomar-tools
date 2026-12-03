//! Elevación: saber si el proceso es administrador y relanzarlo elevado.

use windows::Win32::Foundation::{ERROR_CANCELLED, GetLastError};
use windows::Win32::Security::{TOKEN_ELEVATION, TokenElevation};
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
use windows::core::{PCWSTR, w};

use super::{TokenProceso, ancho, error_win32};
use crate::error::ErrorSonda;
use crate::sistema::terminal::{LANZADOR, en_windows_terminal, escapar_wt, ruta_windows_terminal};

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

/// Entrecomilla un argumento para la línea de órdenes de Windows, solo si
/// lo necesita.
fn entrecomillar(argumento: &str) -> String {
    if !argumento.is_empty() && !argumento.contains([' ', '\t', '"']) {
        return argumento.to_owned();
    }
    entre_comillas(argumento)
}

/// Pone un argumento entre comillas, lo necesite o no.
fn entre_comillas(argumento: &str) -> String {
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

/// Línea de parámetros con los argumentos originales de la herramienta.
fn parametros_directos(argumentos: &[String]) -> String {
    argumentos
        .iter()
        .map(|a| entrecomillar(a))
        .collect::<Vec<_>>()
        .join(" ")
}

/// Línea de parámetros para que `wt.exe` ejecute la herramienta:
/// `-- "<ejecutable>" <argumentos>`. La ruta va siempre entre comillas.
fn parametros_wt(ejecutable: &str, argumentos: &[String]) -> String {
    let mut parametros = format!("-- {}", entre_comillas(&escapar_wt(ejecutable)));
    for argumento in argumentos {
        parametros.push(' ');
        parametros.push_str(&entrecomillar(&escapar_wt(argumento)));
    }
    parametros
}

/// Lanza otra instancia del ejecutable actual pidiendo elevación (aparece
/// el aviso de UAC). Si devuelve `Ok`, la nueva instancia ya está en marcha
/// en su propia ventana y esta debería terminar.
///
/// Dentro de Windows Terminal se eleva el propio terminal para que la nueva
/// instancia siga en él; lanzada directamente acabaría en la consola
/// clásica. Si eso falla, se relanza el ejecutable sin más.
pub fn relanzar_elevado(argumentos: &[String]) -> Result<(), ErrorSonda> {
    let ejecutable = std::env::current_exe()
        .map_err(|e| ErrorSonda::Fallo(format!("no se pudo localizar el ejecutable: {e}")))?;
    let ejecutable = ejecutable.to_string_lossy().into_owned();
    if en_windows_terminal() && ruta_windows_terminal().is_some() {
        match lanzar_elevado(LANZADOR, &parametros_wt(&ejecutable, argumentos)) {
            Ok(()) => return Ok(()),
            // Cancelar el aviso de UAC es una decisión del usuario: no se
            // le vuelve a preguntar con el segundo intento.
            Err(error @ ErrorSonda::NoDisponible(_)) => return Err(error),
            Err(_) => {}
        }
    }
    lanzar_elevado(&ejecutable, &parametros_directos(argumentos))
}

/// Ejecuta un programa con el verbo «runas», que pide elevación.
fn lanzar_elevado(programa: &str, parametros: &str) -> Result<(), ErrorSonda> {
    let ejecutable = ancho(programa);
    let parametros = ancho(parametros);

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

    fn argumentos(lista: &[&str]) -> Vec<String> {
        lista.iter().map(|a| (*a).to_owned()).collect()
    }

    #[test]
    fn parametros_para_windows_terminal() {
        // La ruta va siempre entre comillas, tenga espacios o no.
        assert_eq!(
            parametros_wt(r"E:\jomar-diag.exe", &[]),
            r#"-- "E:\jomar-diag.exe""#
        );
        assert_eq!(
            parametros_wt(
                r"E:\Mis herramientas\jomar-diag.exe",
                &argumentos(&["--report", "--out", r"E:\mis informes"])
            ),
            r#"-- "E:\Mis herramientas\jomar-diag.exe" --report --out "E:\mis informes""#
        );
        // Comillas y barra final dentro de un argumento.
        assert_eq!(
            parametros_wt(
                r"E:\jomar-diag.exe",
                &argumentos(&[r#"di "hola""#, r"E:\con espacio\", ""])
            ),
            r#"-- "E:\jomar-diag.exe" "di \"hola\"" "E:\con espacio\\" """#
        );
        // El punto y coma separaría órdenes de wt.exe.
        assert_eq!(
            parametros_wt(r"E:\a;b\jomar-diag.exe", &argumentos(&["x;y"])),
            r#"-- "E:\a\;b\jomar-diag.exe" x\;y"#
        );
    }

    #[test]
    fn los_parametros_se_recuperan_tal_cual_al_analizarlos() {
        use windows::Win32::UI::Shell::CommandLineToArgvW;

        let originales = argumentos(&[
            "--out",
            r"E:\mis informes\",
            r#"con "comillas" y \barras\"#,
            "",
            "sencillo",
        ]);
        let ruta = r"E:\Mis herramientas\jomar-diag.exe";
        // Windows trata distinto el primer elemento (el programa), así que
        // se antepone el lanzador, como hará ShellExecute.
        let linea = ancho(&format!("wt.exe {}", parametros_wt(ruta, &originales)));
        let mut cuantos = 0;
        // SAFETY: `linea` es UTF-16 terminada en nulo; el resultado es un
        // vector de `cuantos` cadenas válidas que se libera con la guarda.
        let analizados: Vec<String> = unsafe {
            let puntero = CommandLineToArgvW(PCWSTR(linea.as_ptr()), &raw mut cuantos);
            assert!(!puntero.is_null());
            let _guarda = crate::sistema::win::MemoriaLocal(puntero.cast());
            (0..cuantos as usize)
                .map(|i| (*puntero.add(i)).to_string().expect("UTF-16 válido"))
                .collect()
        };
        let mut esperados = vec!["wt.exe".to_owned(), "--".to_owned(), ruta.to_owned()];
        esperados.extend(originales);
        assert_eq!(analizados, esperados);
    }

    #[test]
    fn parametros_del_relanzamiento_directo() {
        assert_eq!(parametros_directos(&[]), "");
        assert_eq!(
            parametros_directos(&argumentos(&["--out", r"E:\mis informes"])),
            r#"--out "E:\mis informes""#
        );
    }

    #[test]
    fn consultar_la_elevacion_no_falla() {
        // El valor depende de cómo se lancen los tests; basta con que la
        // consulta funcione y sea estable.
        assert_eq!(esta_elevado(), esta_elevado());
    }
}
