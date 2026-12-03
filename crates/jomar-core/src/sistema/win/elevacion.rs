//! Elevación: saber si el proceso es administrador y relanzarlo elevado.

use windows::Win32::Foundation::{
    CloseHandle, ERROR_CANCELLED, HANDLE, WAIT_OBJECT_0, WAIT_TIMEOUT,
};
use windows::Win32::Security::{TokenElevation, TokenElevationType};
use windows::Win32::System::Threading::{GetExitCodeProcess, GetProcessId, WaitForSingleObject};
use windows::Win32::UI::Shell::{
    SEE_MASK_NOASYNC, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW, ShellExecuteExW,
};
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
use windows::core::{PCWSTR, w};

use super::{TokenProceso, ancho, error_windows};
use crate::diagnostico;
use crate::error::ErrorSonda;
use crate::types::Elevacion;

/// Elevación del proceso actual, leída de su propio token.
///
/// Se mira `TokenElevation` y no la pertenencia al grupo de administradores:
/// con UAC, un administrador sin elevar tiene el grupo en su token pero
/// desactivado. `TokenElevationType` se lee además para contrastar y como
/// reserva si la primera consulta fallara.
pub fn elevacion() -> Result<Elevacion, ErrorSonda> {
    let token = TokenProceso::abrir()
        .map_err(|e| error_windows(&e, "no se pudo abrir el token del proceso"))?;
    let elevado = token.entero(TokenElevation);
    let tipo = token.entero(TokenElevationType);
    match (elevado, tipo) {
        (Ok(elevado), tipo) => {
            if let Err(error) = &tipo {
                diagnostico::anotar(format!("TokenElevationType no disponible: {error}"));
            }
            Ok(Elevacion::de_token(Some(elevado), tipo.ok()))
        }
        (Err(error), Ok(tipo)) => {
            diagnostico::anotar(format!(
                "TokenElevation no disponible ({error}); se decide por TokenElevationType"
            ));
            Ok(Elevacion::de_token(None, Some(tipo)))
        }
        (Err(error), Err(_)) => Err(error_windows(
            &error,
            "no se pudo consultar la elevación del proceso",
        )),
    }
}

/// `true` si el proceso se ejecuta con un token elevado. Si la consulta
/// falla se responde `false`, pero el fallo queda anotado en el registro de
/// diagnóstico: no debe confundirse con «no elevado».
pub fn esta_elevado() -> bool {
    match elevacion() {
        Ok(elevacion) => elevacion.elevado,
        Err(error) => {
            diagnostico::anotar(format!("elevación desconocida: {error}"));
            false
        }
    }
}

/// Entrecomilla un argumento para la línea de órdenes de Windows, solo si
/// lo necesita.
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

/// Línea de parámetros con los argumentos originales de la herramienta.
fn parametros(argumentos: &[String]) -> String {
    argumentos
        .iter()
        .map(|a| entrecomillar(a))
        .collect::<Vec<_>>()
        .join(" ")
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
fn veredicto(arranque: Arranque) -> Result<(), ErrorSonda> {
    match arranque {
        Arranque::Vivo | Arranque::Desconocido => Ok(()),
        Arranque::Terminado(codigo) => Err(ErrorSonda::Fallo(format!(
            "la instancia elevada se ha cerrado nada más arrancar (código {codigo})"
        ))),
    }
}

/// Lanza otra instancia del ejecutable actual pidiendo elevación (aparece
/// el aviso de UAC). Si devuelve `Ok`, la nueva instancia está en marcha en
/// su propia ventana y esta debería terminar.
///
/// Se eleva siempre el propio ejecutable, también dentro de Windows
/// Terminal. Elevar `wt.exe` no sirve: es un lanzador que entrega la orden
/// al Windows Terminal que ya esté abierto, y este, que no está elevado,
/// crea el proceso sin elevar y sin que llegue a salir el aviso de UAC.
pub fn relanzar_elevado(argumentos: &[String]) -> Result<(), ErrorSonda> {
    let ejecutable = std::env::current_exe()
        .map_err(|e| ErrorSonda::Fallo(format!("no se pudo localizar el ejecutable: {e}")))?;
    lanzar_elevado(&ejecutable.to_string_lossy(), &parametros(argumentos)).and_then(veredicto)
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
        "PID {pid} tras un máximo de {ESPERA_ARRANQUE_MS} ms: {arranque:?}"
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
    use crate::types::TipoElevacion;

    fn argumentos(lista: &[&str]) -> Vec<String> {
        lista.iter().map(|a| (*a).to_owned()).collect()
    }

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
    fn parametros_del_relanzamiento() {
        assert_eq!(parametros(&[]), "");
        assert_eq!(
            parametros(&argumentos(&["--out", r"E:\mis informes"])),
            r#"--out "E:\mis informes""#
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
        // Windows trata distinto el primer elemento (el programa), así que
        // se antepone uno, como hará ShellExecute con el ejecutable.
        let linea = ancho(&format!("jomar-diag.exe {}", parametros(&originales)));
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
        let mut esperados = vec!["jomar-diag.exe".to_owned()];
        esperados.extend(originales);
        assert_eq!(analizados, esperados);
    }

    #[test]
    fn solo_se_da_por_bueno_un_lanzamiento_que_sigue_en_marcha() {
        assert!(veredicto(Arranque::Vivo).is_ok());
        assert!(veredicto(Arranque::Desconocido).is_ok());
        for codigo in [0, 1, 0xC000_0409] {
            let error = veredicto(Arranque::Terminado(codigo)).expect_err("ha muerto");
            assert!(!error.es_esperado(), "{error:?}");
        }
    }

    #[test]
    fn la_elevacion_se_lee_del_token_sin_errores() {
        // La regresión que esto vigila: la consulta fallaba siempre y el
        // fallo se confundía con «no elevado». Aquí tiene que responder, y
        // con las dos clases de información coherentes entre sí.
        let token = TokenProceso::abrir().expect("token del proceso");
        let elevado = token.entero(TokenElevation).expect("TokenElevation");
        let tipo = token
            .entero(TokenElevationType)
            .expect("TokenElevationType");
        assert!(elevado <= 1, "TokenIsElevated = {elevado}");
        let leida = elevacion().expect("elevación");
        assert_eq!(leida, Elevacion::de_token(Some(elevado), Some(tipo)));
        assert_ne!(leida.tipo, TipoElevacion::Desconocido);
        // Un token limitado nunca está elevado y uno completo siempre.
        match leida.tipo {
            TipoElevacion::Limitado => assert!(!leida.elevado),
            TipoElevacion::Completo => assert!(leida.elevado),
            _ => {}
        }
        assert_eq!(esta_elevado(), leida.elevado);
    }
}
