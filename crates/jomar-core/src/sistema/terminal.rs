//! Terminal en el que se ejecuta la herramienta.
//!
//! La consola clásica de Windows (conhost) dibuja con una fuente que solo
//! trae un juego de caracteres reducido; Windows Terminal no tiene esa
//! limitación. Aquí se detecta cuál de los dos es y se ofrece la forma de
//! reabrir la herramienta en Windows Terminal.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use crate::diagnostico;
use crate::error::ErrorSonda;

/// Nombre del lanzador de Windows Terminal.
pub(crate) const LANZADOR: &str = "wt.exe";

/// Prepara un argumento para `wt.exe`, que usa el punto y coma para separar
/// sus propias órdenes: uno literal hay que pasárselo como `\;`.
pub(crate) fn escapar_wt(argumento: &str) -> String {
    argumento.replace(';', r"\;")
}

/// `true` si el proceso se ejecuta dentro de Windows Terminal, que lo
/// anuncia a sus procesos hijos con la variable `WT_SESSION`.
pub fn en_windows_terminal() -> bool {
    std::env::var_os("WT_SESSION").is_some_and(|valor| !valor.is_empty())
}

/// Busca un fichero en una lista de carpetas y devuelve la primera ruta en
/// la que existe.
fn buscar_en(carpetas: impl IntoIterator<Item = PathBuf>, nombre: &str) -> Option<PathBuf> {
    carpetas
        .into_iter()
        .filter(|carpeta| !carpeta.as_os_str().is_empty())
        .map(|carpeta| carpeta.join(nombre))
        .find(|ruta| existe(ruta))
}

/// `wt.exe` es un «alias de ejecución de aplicación»: un punto de reanálisis
/// que `Path::exists` no sabe seguir. Se pregunta por la entrada en sí.
fn existe(ruta: &Path) -> bool {
    std::fs::symlink_metadata(ruta).is_ok()
}

/// Ruta de `wt.exe` si Windows Terminal está instalado para este usuario.
pub fn ruta_windows_terminal() -> Option<PathBuf> {
    if !cfg!(windows) {
        return None;
    }
    let del_path = std::env::var_os("PATH")
        .map(|path| std::env::split_paths(&path).collect::<Vec<_>>())
        .unwrap_or_default();
    // Los alias viven aquí; se añade por si un PATH recortado no lo trae.
    let alias = std::env::var_os("LOCALAPPDATA")
        .map(|local| PathBuf::from(local).join("Microsoft").join("WindowsApps"));
    buscar_en(del_path.into_iter().chain(alias), LANZADOR)
}

/// Abre otra instancia del ejecutable actual en una ventana de Windows
/// Terminal, con los mismos argumentos. Si devuelve `Ok`, la nueva instancia
/// está arrancando y esta debería terminar.
pub fn abrir_en_windows_terminal(argumentos: &[String]) -> Result<(), ErrorSonda> {
    let Some(lanzador) = ruta_windows_terminal() else {
        return Err(ErrorSonda::NoDisponible(
            "Windows Terminal no está instalado".into(),
        ));
    };
    let ejecutable = std::env::current_exe()
        .map_err(|e| ErrorSonda::Fallo(format!("no se pudo localizar el ejecutable: {e}")))?;
    // `--` separa las opciones de wt.exe de la orden que debe ejecutar. Sin
    // entradas ni salidas heredadas: el lanzador no las necesita y así no
    // toca la consola de esta instancia mientras se cierra.
    let resultado = Command::new(&lanzador)
        .arg("--")
        .arg(escapar_wt(&ejecutable.to_string_lossy()))
        .args(argumentos.iter().map(|a| escapar_wt(a)))
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();
    diagnostico::anotar(format!(
        "abrir en Windows Terminal (sin elevar): {lanzador:?} -- {ejecutable:?} {argumentos:?} -> {}",
        match &resultado {
            Ok(hijo) => format!("lanzado, PID {}", hijo.id()),
            Err(error) => format!("error: {error}"),
        }
    ));
    resultado
        .map(drop)
        .map_err(|e| ErrorSonda::Fallo(format!("no se pudo abrir Windows Terminal: {e}")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn busca_en_orden_y_salta_las_carpetas_sin_el_fichero() {
        let base = std::env::temp_dir().join(format!("jomar-core-wt-{}", std::process::id()));
        let (vacia, con_fichero) = (base.join("vacia"), base.join("con"));
        std::fs::create_dir_all(&vacia).expect("crear carpeta");
        std::fs::create_dir_all(&con_fichero).expect("crear carpeta");
        std::fs::write(con_fichero.join("wt.exe"), b"").expect("crear fichero");

        let carpetas = vec![PathBuf::new(), vacia.clone(), con_fichero.clone()];
        assert_eq!(
            buscar_en(carpetas, "wt.exe"),
            Some(con_fichero.join("wt.exe"))
        );
        assert_eq!(buscar_en(vec![vacia], "wt.exe"), None);
        assert_eq!(buscar_en(Vec::new(), "wt.exe"), None);

        std::fs::remove_dir_all(&base).expect("limpiar");
    }

    #[test]
    fn el_punto_y_coma_se_escapa_para_wt() {
        assert_eq!(escapar_wt(r"E:\jomar-diag.exe"), r"E:\jomar-diag.exe");
        assert_eq!(escapar_wt(r"E:\a;b\c"), r"E:\a\;b\c");
    }

    #[cfg(not(windows))]
    #[test]
    fn fuera_de_windows_no_hay_windows_terminal() {
        assert_eq!(ruta_windows_terminal(), None);
        assert!(
            abrir_en_windows_terminal(&[])
                .expect_err("no disponible")
                .es_esperado()
        );
    }
}
