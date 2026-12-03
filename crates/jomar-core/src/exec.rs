//! Ejecución de procesos externos de forma segura para una herramienta con
//! interfaz de terminal.
//!
//! Las APIs nativas van primero; esto es el último recurso. Cuando hace
//! falta, el proceso se lanza siempre igual:
//!
//! - sin ventana (`CREATE_NO_WINDOW`), para que no parpadee una consola
//!   encima de la interfaz;
//! - con la entrada estándar nula, para que nada se quede esperando teclas;
//! - leyendo stdout y stderr en hilos aparte: si se leyeran uno detrás de
//!   otro, un proceso que llene el búfer del segundo se bloquearía para
//!   siempre;
//! - con un tiempo máximo, pasado el cual se mata el proceso;
//! - decodificando la salida como UTF-8 o, si no lo es, con la página OEM.

use std::ffi::OsStr;
use std::io::{self, Read};
use std::process::{Command, ExitStatus, Stdio};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use thiserror::Error;

use crate::encoding;

/// Intervalo con que se comprueba si el proceso ha terminado.
const SONDEO: Duration = Duration::from_millis(15);

/// Evita que Windows cree una ventana de consola para el proceso hijo.
#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[derive(Debug, Error)]
pub enum ErrorExec {
    #[error("no se pudo lanzar «{programa}»: {origen}")]
    Lanzamiento {
        programa: String,
        #[source]
        origen: io::Error,
    },
    #[error("«{programa}» no terminó en {} ms y se ha detenido", .limite.as_millis())]
    TiempoAgotado { programa: String, limite: Duration },
    #[error("error al esperar a «{programa}»: {origen}")]
    Espera {
        programa: String,
        #[source]
        origen: io::Error,
    },
}

/// Resultado de un proceso que ha terminado por sí mismo.
#[derive(Debug, Clone)]
pub struct Salida {
    pub estado: ExitStatus,
    pub stdout: String,
    pub stderr: String,
}

impl Salida {
    pub fn correcta(&self) -> bool {
        self.estado.success()
    }
}

/// Lanza `programa` con `argumentos` y espera como mucho `limite`.
pub fn ejecutar<I, S>(programa: &str, argumentos: I, limite: Duration) -> Result<Salida, ErrorExec>
where
    I: IntoIterator<Item = S>,
    S: AsRef<OsStr>,
{
    let mut orden = Command::new(programa);
    orden
        .args(argumentos)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        orden.creation_flags(CREATE_NO_WINDOW);
    }

    let mut hijo = orden.spawn().map_err(|origen| ErrorExec::Lanzamiento {
        programa: programa.to_owned(),
        origen,
    })?;
    let lector_salida = hijo.stdout.take().map(leer_en_hilo);
    let lector_errores = hijo.stderr.take().map(leer_en_hilo);

    let inicio = Instant::now();
    let estado = loop {
        match hijo.try_wait() {
            Ok(Some(estado)) => break estado,
            Ok(None) if inicio.elapsed() >= limite => {
                // Se ignoran los errores de `kill` y `wait`: si fallan es
                // porque el proceso acaba de terminar por su cuenta. No se
                // espera a los hilos lectores: un nieto del proceso podría
                // mantener abiertas las tuberías; terminarán cuando se
                // cierren.
                let _ = hijo.kill();
                let _ = hijo.wait();
                return Err(ErrorExec::TiempoAgotado {
                    programa: programa.to_owned(),
                    limite,
                });
            }
            Ok(None) => thread::sleep(SONDEO),
            Err(origen) => {
                let _ = hijo.kill();
                return Err(ErrorExec::Espera {
                    programa: programa.to_owned(),
                    origen,
                });
            }
        }
    };

    Ok(Salida {
        estado,
        stdout: recoger(lector_salida),
        stderr: recoger(lector_errores),
    })
}

fn leer_en_hilo<R: Read + Send + 'static>(mut origen: R) -> JoinHandle<Vec<u8>> {
    thread::spawn(move || {
        let mut bytes = Vec::new();
        // Un error de lectura a medias deja lo leído hasta entonces, que
        // sigue siendo útil para diagnosticar.
        let _ = origen.read_to_end(&mut bytes);
        bytes
    })
}

fn recoger(lector: Option<JoinHandle<Vec<u8>>>) -> String {
    lector
        .and_then(|hilo| hilo.join().ok())
        .map(|bytes| encoding::decodificar(&bytes))
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    const HOLGADO: Duration = Duration::from_secs(20);

    /// Ejecuta una línea en el intérprete del sistema.
    fn shell(linea: &str, limite: Duration) -> Result<Salida, ErrorExec> {
        if cfg!(windows) {
            ejecutar("cmd", ["/D", "/C", linea], limite)
        } else {
            ejecutar("sh", ["-c", linea], limite)
        }
    }

    #[test]
    fn captura_la_salida_estandar() {
        let salida = shell("echo hola", HOLGADO).expect("debe ejecutarse");
        assert!(salida.correcta());
        assert_eq!(salida.stdout.trim(), "hola");
        assert!(salida.stderr.is_empty());
    }

    #[test]
    fn captura_errores_y_codigo_de_salida() {
        let salida = shell("echo fallo 1>&2 && exit 3", HOLGADO).expect("debe ejecutarse");
        assert!(!salida.correcta());
        assert_eq!(salida.estado.code(), Some(3));
        assert_eq!(salida.stderr.trim(), "fallo");
    }

    /// `cmd` escribe en la página OEM de la consola (850 en castellano):
    /// la eñe y los acentos deben llegar intactos.
    #[test]
    fn decodifica_enes_y_acentos() {
        let salida = shell("echo España, año, camión, pingüino", HOLGADO).expect("debe ejecutarse");
        assert_eq!(salida.stdout.trim(), "España, año, camión, pingüino");
    }

    #[test]
    fn mata_el_proceso_al_agotar_el_tiempo() {
        let linea = if cfg!(windows) {
            "ping -n 30 127.0.0.1"
        } else {
            "sleep 30"
        };
        let inicio = Instant::now();
        let resultado = shell(linea, Duration::from_millis(300));
        assert!(matches!(resultado, Err(ErrorExec::TiempoAgotado { .. })));
        assert!(inicio.elapsed() < Duration::from_secs(10));
    }

    #[test]
    fn salida_grande_por_los_dos_canales_no_bloquea() {
        // Más de lo que cabe en el búfer de una tubería, por stdout y por
        // stderr a la vez.
        let linea = if cfg!(windows) {
            "for /L %i in (1,1,3000) do @(echo linea de salida numero %i& echo linea de error numero %i 1>&2)"
        } else {
            "i=0; while [ $i -lt 3000 ]; do echo linea de salida numero $i; echo linea de error numero $i 1>&2; i=$((i+1)); done"
        };
        let salida = shell(linea, Duration::from_secs(60)).expect("debe ejecutarse");
        assert_eq!(salida.stdout.lines().count(), 3000);
        assert_eq!(salida.stderr.lines().count(), 3000);
    }

    #[test]
    fn programa_inexistente() {
        let resultado = ejecutar(
            "jomar-programa-que-no-existe",
            std::iter::empty::<&str>(),
            HOLGADO,
        );
        assert!(matches!(resultado, Err(ErrorExec::Lanzamiento { .. })));
    }
}
