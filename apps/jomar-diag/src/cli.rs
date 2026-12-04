//! Línea de órdenes. Los textos de ayuda van en castellano, así que se
//! sustituyen las opciones `--help` y `--version` que clap genera en inglés.

use std::path::PathBuf;

use clap::{ArgAction, Parser};

const PLANTILLA_AYUDA: &str = "\
{name} {version}
{about}

Uso: {usage}

Opciones:
{options}

Sin opciones se abre la interfaz interactiva.

Con --report el informe se guarda en la carpeta «informes» junto al
ejecutable (o en el directorio actual si ahí no se puede escribir) y el
código de salida es 0 si todo fue bien, 1 si el informe se escribió pero
alguna sonda falló y 2 si no se pudo escribir.";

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
    /// Genera el informe sin abrir la interfaz y termina
    #[arg(long)]
    pub report: bool,

    /// Carpeta donde guardar el informe (con --report)
    #[arg(long, value_name = "DIR", requires = "report")]
    pub out: Option<PathBuf>,

    /// Escribe solo el fichero .json (con --report)
    #[arg(long = "solo-json", requires = "report", conflicts_with = "solo_txt")]
    pub solo_json: bool,

    /// Escribe solo el fichero .txt (con --report)
    #[arg(long = "solo-txt", requires = "report")]
    pub solo_txt: bool,

    /// Fichero donde anotar el registro de diagnóstico de la propia
    /// herramienta (equivale a la variable JOMAR_DIAG_LOG).
    #[arg(long, hide = true, value_name = "FICHERO")]
    pub log: Option<PathBuf>,

    /// Muestra esta ayuda
    #[arg(short = 'h', long = "help", action = ArgAction::Help)]
    ayuda: Option<bool>,

    /// Muestra la versión
    #[arg(short = 'V', long = "version", action = ArgAction::Version)]
    version: Option<bool>,
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use clap::CommandFactory;

    use super::*;

    #[test]
    fn definicion_coherente() {
        Args::command().debug_assert();
    }

    #[test]
    fn sin_opciones_se_abre_la_interfaz() {
        let args = Args::try_parse_from(["jomar-diag"]).expect("sin opciones");
        assert!(!args.report && !args.solo_json && !args.solo_txt);
        assert_eq!(args.out, None);
        assert_eq!(args.log, None);
    }

    #[test]
    fn informe_con_carpeta_y_formato() {
        let args = Args::try_parse_from(["jomar-diag", "--report"]).expect("informe");
        assert!(args.report && !args.solo_json && !args.solo_txt);

        let args = Args::try_parse_from(["jomar-diag", "--report", "--out", "E:\\mis informes"])
            .expect("con carpeta");
        assert_eq!(args.out.as_deref(), Some(Path::new("E:\\mis informes")));

        let args =
            Args::try_parse_from(["jomar-diag", "--report", "--solo-json"]).expect("solo JSON");
        assert!(args.solo_json && !args.solo_txt);
        let args =
            Args::try_parse_from(["jomar-diag", "--report", "--solo-txt"]).expect("solo texto");
        assert!(args.solo_txt && !args.solo_json);
    }

    #[test]
    fn combinaciones_sin_sentido_se_rechazan() {
        // Los dos «solo» a la vez no dejarían nada que escribir.
        assert!(
            Args::try_parse_from(["jomar-diag", "--report", "--solo-json", "--solo-txt"]).is_err()
        );
        // Las opciones del informe no valen sin --report.
        for suelta in [
            vec!["jomar-diag", "--out", "x"],
            vec!["jomar-diag", "--solo-json"],
            vec!["jomar-diag", "--solo-txt"],
        ] {
            assert!(Args::try_parse_from(&suelta).is_err(), "{suelta:?}");
        }
        // El volcado de pantallas ya no existe: lo cubre --report.
        assert!(Args::try_parse_from(["jomar-diag", "--volcado"]).is_err());
    }

    #[test]
    fn registro_de_diagnostico_oculto() {
        let args = Args::try_parse_from(["jomar-diag", "--log", "E:\\mis registros\\d.log"])
            .expect("con registro");
        assert_eq!(
            args.log.as_deref(),
            Some(Path::new("E:\\mis registros\\d.log"))
        );
    }

    #[test]
    fn la_ayuda_esta_en_castellano() {
        let ayuda = Args::command().render_help().to_string();
        for esperado in [
            "Uso:",
            "Muestra esta ayuda",
            "--report",
            "--out <DIR>",
            "--solo-json",
            "--solo-txt",
            "código de salida es 0",
        ] {
            assert!(ayuda.contains(esperado), "falta «{esperado}» en:\n{ayuda}");
        }
        assert!(!ayuda.contains("Print help"));
        assert!(!ayuda.contains("volcado"));
        assert!(!ayuda.contains("--log"));
    }
}
