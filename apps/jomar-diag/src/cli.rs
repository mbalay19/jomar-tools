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
    /// Vuelca cada sección como texto y termina (para revisar la interfaz).
    /// Sin valor escribe en la salida estándar; con valor, en ese fichero.
    #[arg(long, hide = true, value_name = "FICHERO", num_args = 0..=1, default_missing_value = "-")]
    pub volcado: Option<String>,

    /// Fichero donde anotar el registro de diagnóstico de la propia
    /// herramienta (equivale a la variable JOMAR_DIAG_LOG).
    #[arg(long, hide = true, value_name = "FICHERO")]
    pub log: Option<std::path::PathBuf>,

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
    fn volcado_con_y_sin_fichero() {
        let sin = Args::try_parse_from(["jomar-diag"]).expect("sin opciones");
        assert_eq!(sin.volcado, None);
        let salida = Args::try_parse_from(["jomar-diag", "--volcado"]).expect("sin valor");
        assert_eq!(salida.volcado.as_deref(), Some("-"));
        let fichero =
            Args::try_parse_from(["jomar-diag", "--volcado", "x.txt"]).expect("con valor");
        assert_eq!(fichero.volcado.as_deref(), Some("x.txt"));
    }

    #[test]
    fn registro_de_diagnostico_oculto() {
        let args = Args::try_parse_from(["jomar-diag", "--log", "E:\\mis registros\\d.log"])
            .expect("con registro");
        assert_eq!(
            args.log.as_deref(),
            Some(std::path::Path::new("E:\\mis registros\\d.log"))
        );
        assert_eq!(Args::try_parse_from(["jomar-diag"]).expect("sin").log, None);
    }

    #[test]
    fn la_ayuda_esta_en_castellano() {
        let ayuda = Args::command().render_help().to_string();
        assert!(ayuda.contains("Uso:"));
        assert!(ayuda.contains("Muestra esta ayuda"));
        assert!(!ayuda.contains("Print help"));
        assert!(!ayuda.contains("volcado"));
        assert!(!ayuda.contains("--log"));
    }
}
