//! Línea de órdenes. Los textos de ayuda van en castellano, así que se
//! sustituyen las opciones `--help` y `--version` que clap genera en inglés.

use clap::{ArgAction, Parser};

const PLANTILLA_AYUDA: &str = "\
{name} {version}
{about}

Uso: {usage}

Opciones:
{options}

Sin opciones se abre la interfaz interactiva.";

#[derive(Debug, Parser)]
#[command(
    name = "jomar-diag",
    version,
    about = "Diagnóstico portable de equipos Windows de Jomar",
    help_template = PLANTILLA_AYUDA,
    disable_help_flag = true,
    disable_version_flag = true
)]
pub struct Args {
    /// Vuelca cada sección como texto y termina (para revisar la interfaz)
    #[arg(long, hide = true)]
    pub volcado: bool,

    /// Muestra esta ayuda
    #[arg(short = 'h', long = "help", action = ArgAction::Help)]
    ayuda: Option<bool>,

    /// Muestra la versión
    #[arg(short = 'V', long = "version", action = ArgAction::Version)]
    version: Option<bool>,
}

#[cfg(test)]
mod tests {
    use clap::CommandFactory;

    use super::*;

    #[test]
    fn definicion_coherente() {
        Args::command().debug_assert();
    }

    #[test]
    fn la_ayuda_esta_en_castellano() {
        let ayuda = Args::command().render_help().to_string();
        assert!(ayuda.contains("Uso:"));
        assert!(ayuda.contains("Muestra esta ayuda"));
        assert!(!ayuda.contains("Print help"));
        assert!(!ayuda.contains("volcado"));
    }
}
