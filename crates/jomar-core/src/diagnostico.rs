//! Registro de diagnóstico de la propia herramienta.
//!
//! Está desactivado salvo que se pida expresamente (variable de entorno o
//! argumento oculto): las herramientas no dejan rastro en el equipo. Sirve
//! para investigar problemas que no se ven desde dentro, como qué ocurre al
//! relanzar el programa elevado, donde intervienen varios procesos.
//!
//! Cada línea lleva la hora (UTC) y el PID, y se añade al fichero abriéndolo
//! y cerrándolo cada vez: así varios procesos pueden escribir en el mismo
//! fichero y no se pierde nada si uno termina de golpe.

use std::fs::OpenOptions;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::{SystemTime, UNIX_EPOCH};

/// Variable de entorno que activa el registro; su valor es el fichero.
pub const VARIABLE: &str = "JOMAR_DIAG_LOG";
/// Argumento oculto equivalente. Hace falta porque al elevar un proceso no
/// siempre se heredan las variables de entorno.
pub const ARGUMENTO: &str = "--log";

static FICHERO: OnceLock<PathBuf> = OnceLock::new();

/// Activa el registro en el fichero indicado. Solo la primera llamada tiene
/// efecto. La ruta se hace absoluta: una instancia elevada arranca en otro
/// directorio de trabajo.
pub fn activar(ruta: &Path) {
    let absoluta = std::path::absolute(ruta).unwrap_or_else(|_| ruta.to_path_buf());
    let _ = FICHERO.set(absoluta);
}

/// Fichero de registro, si está activado.
pub fn fichero() -> Option<&'static Path> {
    FICHERO.get().map(PathBuf::as_path)
}

/// Añade una línea al registro. No hace nada si está desactivado y nunca
/// falla: un problema al escribir el registro no debe afectar al programa.
pub fn anotar(texto: impl AsRef<str>) {
    let Some(ruta) = fichero() else {
        return;
    };
    let linea = componer(SystemTime::now(), std::process::id(), texto.as_ref());
    if let Ok(mut fichero) = OpenOptions::new().create(true).append(true).open(ruta) {
        let _ = fichero.write_all(linea.as_bytes());
    }
}

/// Línea completa: hora UTC, PID y texto en una sola línea.
fn componer(momento: SystemTime, pid: u32, texto: &str) -> String {
    let desde_epoca = momento.duration_since(UNIX_EPOCH).unwrap_or_default();
    let segundos = desde_epoca.as_secs() % 86_400;
    format!(
        "{:02}:{:02}:{:02}.{:03}Z [pid {pid}] {}\r\n",
        segundos / 3600,
        segundos / 60 % 60,
        segundos % 60,
        desde_epoca.subsec_millis(),
        texto.replace(['\r', '\n'], " ")
    )
}

/// Argumentos con los que relanzar la herramienta: los originales y, si el
/// registro está activo, el argumento que lo activa también en la nueva
/// instancia.
pub fn argumentos_para_relanzar(originales: Vec<String>) -> Vec<String> {
    con_registro(originales, fichero())
}

fn con_registro(mut argumentos: Vec<String>, fichero: Option<&Path>) -> Vec<String> {
    let ya_lo_lleva = argumentos
        .iter()
        .any(|a| a == ARGUMENTO || a.starts_with(&format!("{ARGUMENTO}=")));
    if let Some(ruta) = fichero
        && !ya_lo_lleva
    {
        argumentos.push(ARGUMENTO.to_owned());
        argumentos.push(ruta.to_string_lossy().into_owned());
    }
    argumentos
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    fn lista(argumentos: &[&str]) -> Vec<String> {
        argumentos.iter().map(|a| (*a).to_owned()).collect()
    }

    #[test]
    fn la_linea_lleva_hora_pid_y_texto_en_un_solo_renglon() {
        let momento = UNIX_EPOCH + Duration::from_millis(86_400_000 * 3 + 3_723_045);
        assert_eq!(
            componer(momento, 4242, "inicio\r\ncon salto"),
            "01:02:03.045Z [pid 4242] inicio  con salto\r\n"
        );
    }

    #[test]
    fn sin_registro_los_argumentos_no_cambian() {
        let originales = lista(&["--report", "--out", "E:\\informes"]);
        assert_eq!(con_registro(originales.clone(), None), originales);
    }

    #[test]
    fn con_registro_se_pasa_la_ruta_a_la_instancia_relanzada() {
        let ruta = Path::new("E:\\mis registros\\diag.log");
        assert_eq!(
            con_registro(lista(&["--report"]), Some(ruta)),
            lista(&["--report", "--log", "E:\\mis registros\\diag.log"])
        );
        assert_eq!(
            con_registro(Vec::new(), Some(ruta)),
            lista(&["--log", "E:\\mis registros\\diag.log"])
        );
    }

    #[test]
    fn el_argumento_del_registro_no_se_duplica() {
        let ruta = Path::new("E:\\otro.log");
        for originales in [
            lista(&["--log", "E:\\diag.log"]),
            lista(&["--log=E:\\diag.log"]),
        ] {
            assert_eq!(con_registro(originales.clone(), Some(ruta)), originales);
        }
    }

    #[test]
    fn desactivado_no_escribe_ni_falla() {
        // En los tests nadie llama a `activar`, así que no hay fichero.
        assert_eq!(fichero(), None);
        anotar("no debe escribirse en ningún sitio");
    }
}
