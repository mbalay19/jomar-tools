//! Elevación: saber si el proceso es administrador y relanzarlo elevado.

use windows::Win32::Foundation::{
    CloseHandle, ERROR_CANCELLED, HANDLE, WAIT_OBJECT_0, WAIT_TIMEOUT,
};
use windows::Win32::Security::{TOKEN_ELEVATION, TokenElevation};
use windows::Win32::System::Threading::{GetExitCodeProcess, GetProcessId, WaitForSingleObject};
use windows::Win32::UI::Shell::{
    SEE_MASK_NOASYNC, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW, ShellExecuteExW,
};
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
use windows::core::{PCWSTR, w};

use super::{TokenProceso, ancho, error_windows};
use crate::diagnostico;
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

/// Tiempo que se observa a la instancia recién lanzada antes de darla por
/// arrancada. Si en ese plazo ya ha terminado, es que no llegó a funcionar.
const ESPERA_ARRANQUE_MS: u32 = 1500;

/// Qué ha sido del proceso lanzado al acabar la espera.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Arranque {
    /// Sigue en marcha.
    Vivo,
    /// Ya ha terminado, con este código de salida.
    Terminado(u32),
    /// Windows no ha dado un proceso al que seguir la pista.
    Desconocido,
}

/// Decide si el lanzamiento puede darse por bueno. Solo entonces debe
/// cerrarse la instancia original: si la nueva muere al arrancar, el
/// usuario se quedaría sin ninguna.
fn veredicto(por_terminal: bool, arranque: Arranque) -> Result<(), ErrorSonda> {
    match (por_terminal, arranque) {
        (_, Arranque::Vivo | Arranque::Desconocido) => Ok(()),
        // `wt.exe` es solo un lanzador: entrega la orden a Windows Terminal
        // y termina. Que salga con 0 es lo normal.
        (true, Arranque::Terminado(0)) => Ok(()),
        (true, Arranque::Terminado(codigo)) => Err(ErrorSonda::Fallo(format!(
            "Windows Terminal no ha arrancado (código {codigo})"
        ))),
        (false, Arranque::Terminado(codigo)) => Err(ErrorSonda::Fallo(format!(
            "la instancia elevada se ha cerrado nada más arrancar (código {codigo})"
        ))),
    }
}

/// Lanza otra instancia del ejecutable actual pidiendo elevación (aparece
/// el aviso de UAC). Si devuelve `Ok`, la nueva instancia está en marcha en
/// su propia ventana y esta debería terminar.
///
/// Dentro de Windows Terminal se eleva el propio terminal para que la nueva
/// instancia siga en él; lanzada directamente acabaría en la consola
/// clásica. Si eso falla, se relanza el ejecutable sin más.
pub fn relanzar_elevado(argumentos: &[String]) -> Result<(), ErrorSonda> {
    let ejecutable = std::env::current_exe()
        .map_err(|e| ErrorSonda::Fallo(format!("no se pudo localizar el ejecutable: {e}")))?;
    let ejecutable = ejecutable.to_string_lossy().into_owned();
    let en_terminal = en_windows_terminal();
    let lanzador = ruta_windows_terminal();
    diagnostico::anotar(format!(
        "relanzar elevado: en Windows Terminal={en_terminal}, wt.exe={lanzador:?}"
    ));
    if en_terminal && lanzador.is_some() {
        let intento = lanzar_elevado(LANZADOR, &parametros_wt(&ejecutable, argumentos))
            .and_then(|arranque| veredicto(true, arranque));
        match intento {
            Ok(()) => return Ok(()),
            // Cancelar el aviso de UAC es una decisión del usuario: no se
            // le vuelve a preguntar con el segundo intento.
            Err(error @ ErrorSonda::NoDisponible(_)) => return Err(error),
            Err(error) => diagnostico::anotar(format!(
                "relanzar elevado: falla por Windows Terminal ({error}); se lanza el ejecutable"
            )),
        }
    }
    lanzar_elevado(&ejecutable, &parametros_directos(argumentos))
        .and_then(|arranque| veredicto(false, arranque))
}

/// Ejecuta un programa con el verbo «runas», que pide elevación, y observa
/// durante un momento si el proceso creado sigue en marcha.
fn lanzar_elevado(programa: &str, parametros: &str) -> Result<Arranque, ErrorSonda> {
    let fichero = ancho(programa);
    let argumentos = ancho(parametros);
    let mut info = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
        // NOCLOSEPROCESS: devuelve el handle del proceso creado.
        // NOASYNC: termina el lanzamiento antes de volver, porque este
        // proceso va a cerrarse enseguida.
        fMask: SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NOASYNC,
        lpVerb: w!("runas"),
        lpFile: PCWSTR(fichero.as_ptr()),
        lpParameters: PCWSTR(argumentos.as_ptr()),
        nShow: SW_SHOWNORMAL.0,
        ..Default::default()
    };
    // SAFETY: la estructura lleva su tamaño y todas sus cadenas son UTF-16
    // terminadas en nulo que viven hasta después de la llamada.
    let resultado = unsafe { ShellExecuteExW(&raw mut info) };
    let descripcion =
        format!("ShellExecuteExW(verbo=runas, fichero={programa:?}, parametros={parametros:?})");
    if let Err(error) = resultado {
        diagnostico::anotar(format!(
            "{descripcion} -> FALSE; error {:#010X}: {}; hInstApp={}",
            error.code().0,
            error.message().trim(),
            info.hInstApp.0 as isize
        ));
        if error.code() == ERROR_CANCELLED.to_hresult() {
            return Err(ErrorSonda::NoDisponible(
                "se ha cancelado la elevación".into(),
            ));
        }
        return Err(error_windows(
            &error,
            "no se pudo relanzar como administrador",
        ));
    }
    if info.hProcess.is_invalid() {
        diagnostico::anotar(format!(
            "{descripcion} -> TRUE; hInstApp={}; sin handle de proceso",
            info.hInstApp.0 as isize
        ));
        return Ok(Arranque::Desconocido);
    }
    let proceso = ProcesoLanzado(info.hProcess);
    // SAFETY: el handle es válido hasta que se suelta la guarda.
    let pid = unsafe { GetProcessId(proceso.0) };
    diagnostico::anotar(format!(
        "{descripcion} -> TRUE; hInstApp={}; PID lanzado={pid}",
        info.hInstApp.0 as isize
    ));
    // SAFETY: espera acotada sobre un handle válido.
    let espera = unsafe { WaitForSingleObject(proceso.0, ESPERA_ARRANQUE_MS) };
    let arranque = if espera == WAIT_TIMEOUT {
        Arranque::Vivo
    } else if espera == WAIT_OBJECT_0 {
        let mut codigo = 0u32;
        // SAFETY: handle válido y variable local donde escribir el código.
        match unsafe { GetExitCodeProcess(proceso.0, &raw mut codigo) } {
            Ok(()) => Arranque::Terminado(codigo),
            Err(_) => Arranque::Desconocido,
        }
    } else {
        Arranque::Desconocido
    };
    diagnostico::anotar(format!(
        "PID {pid} tras {ESPERA_ARRANQUE_MS} ms: {arranque:?}"
    ));
    Ok(arranque)
}

/// Handle del proceso devuelto por `ShellExecuteExW`.
struct ProcesoLanzado(HANDLE);

impl Drop for ProcesoLanzado {
    fn drop(&mut self) {
        // SAFETY: el handle lo entregó ShellExecuteExW y solo se cierra aquí.
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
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
    fn solo_se_da_por_bueno_un_lanzamiento_que_sigue_en_marcha() {
        // Lanzado directamente: el proceso elevado tiene que seguir vivo.
        assert!(veredicto(false, Arranque::Vivo).is_ok());
        assert!(veredicto(false, Arranque::Desconocido).is_ok());
        for codigo in [0, 1, 0xC000_0409] {
            let error = veredicto(false, Arranque::Terminado(codigo)).expect_err("ha muerto");
            assert!(!error.es_esperado(), "{error:?}");
        }
        // Por Windows Terminal: el lanzador termina bien enseguida.
        assert!(veredicto(true, Arranque::Vivo).is_ok());
        assert!(veredicto(true, Arranque::Terminado(0)).is_ok());
        assert!(veredicto(true, Arranque::Terminado(1)).is_err());
    }

    #[test]
    fn consultar_la_elevacion_no_falla() {
        // El valor depende de cómo se lancen los tests; basta con que la
        // consulta funcione y sea estable.
        assert_eq!(esta_elevado(), esta_elevado());
    }
}
