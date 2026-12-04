//! Línea de órdenes. Los textos de ayuda van en castellano, así que se
//! sustituyen las opciones `--help` y `--version` que clap genera en inglés.

use std::path::PathBuf;

use clap::error::{ContextKind, ContextValue, ErrorKind};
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
alguna sonda falló y 2 si no se pudo escribir.

El informe no escanea la red salvo que se pida con --escanear-red. Ese
escaneo es de solo lectura y solo debe hacerse en redes propias o en las
que se tenga autorización.";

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

    /// Escanea además la red local y la incluye en el informe; solo en
    /// redes propias o autorizadas (con --report)
    #[arg(long = "escanear-red", requires = "report")]
    pub escanear_red: bool,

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

/// Código de salida cuando la línea de órdenes no es válida. Coincide con
/// el de «no se pudo escribir el informe»: en los dos casos no hay informe.
pub const SALIDA_USO_INCORRECTO: u8 = 2;

/// Resumen de uso que acompaña a los errores.
const USO: &str = "Uso: jomar-diag [--report [--out <DIR>] [--solo-json | --solo-txt] [--escanear-red]]\n\
                   Para ver todas las opciones: jomar-diag --help";

/// Resultado de leer la línea de órdenes.
pub enum Orden {
    Ejecutar(Args),
    /// Se pidió la ayuda o la versión: ya está impresa.
    Informado,
    /// Argumentos no válidos, con el mensaje para el usuario.
    UsoIncorrecto(String),
}

/// Lee la línea de órdenes del proceso.
pub fn leer() -> Orden {
    interpretar(Args::try_parse())
}

fn interpretar(resultado: Result<Args, clap::Error>) -> Orden {
    match resultado {
        Ok(args) => Orden::Ejecutar(args),
        Err(error)
            if matches!(
                error.kind(),
                ErrorKind::DisplayHelp | ErrorKind::DisplayVersion
            ) =>
        {
            // La ayuda y la versión ya están en castellano: se imprimen tal cual.
            let _ = error.print();
            Orden::Informado
        }
        Err(error) => Orden::UsoIncorrecto(format!("Error: {}\n\n{USO}", explicar(&error))),
    }
}

/// Texto de un dato de contexto del error (una opción, un valor…).
fn contexto(error: &clap::Error, clase: ContextKind) -> Option<String> {
    let texto = match error.get(clase)? {
        ContextValue::String(texto) => texto.clone(),
        ContextValue::Strings(textos) => textos.join(", "),
        otro => otro.to_string(),
    };
    (!texto.is_empty()).then_some(texto)
}

/// Explica en castellano un error de uso. clap solo sabe redactarlos en
/// inglés, así que aquí se reformulan a partir de su tipo y de las
/// opciones implicadas.
fn explicar(error: &clap::Error) -> String {
    let opcion = contexto(error, ContextKind::InvalidArg).unwrap_or_default();
    match error.kind() {
        ErrorKind::UnknownArgument => format!("la opción «{opcion}» no existe."),
        ErrorKind::ArgumentConflict => match contexto(error, ContextKind::PriorArg) {
            Some(otra) => format!("«{opcion}» no se puede usar junto con «{otra}»."),
            None => format!("«{opcion}» no se puede combinar con las demás opciones indicadas."),
        },
        ErrorKind::MissingRequiredArgument => {
            format!("falta «{opcion}», que es necesaria con las opciones indicadas.")
        }
        ErrorKind::InvalidValue | ErrorKind::ValueValidation | ErrorKind::NoEquals => {
            match contexto(error, ContextKind::InvalidValue) {
                Some(valor) => format!("«{valor}» no es un valor válido para «{opcion}»."),
                None => format!("«{opcion}» necesita un valor."),
            }
        }
        ErrorKind::TooManyValues | ErrorKind::WrongNumberOfValues | ErrorKind::TooFewValues => {
            format!("«{opcion}» no lleva ese número de valores.")
        }
        ErrorKind::InvalidUtf8 => "los argumentos contienen caracteres no válidos.".to_owned(),
        _ => "los argumentos no son válidos.".to_owned(),
    }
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
        // El escaneo de red solo se hace si se pide.
        assert!(!args.escanear_red);
        let args = Args::try_parse_from(["jomar-diag", "--report", "--escanear-red"])
            .expect("con escaneo");
        assert!(args.report && args.escanear_red);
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
            vec!["jomar-diag", "--escanear-red"],
        ] {
            assert!(Args::try_parse_from(&suelta).is_err(), "{suelta:?}");
        }
        // El volcado de pantallas ya no existe: lo cubre --report.
        assert!(Args::try_parse_from(["jomar-diag", "--volcado"]).is_err());
    }

    fn error_de(argumentos: &[&str]) -> String {
        match interpretar(Args::try_parse_from(argumentos)) {
            Orden::UsoIncorrecto(mensaje) => mensaje,
            _ => panic!("{argumentos:?} debería ser un uso incorrecto"),
        }
    }

    #[test]
    fn los_errores_de_uso_salen_en_castellano() {
        let casos: [(&[&str], &str); 6] = [
            (
                &["jomar-diag", "--volcado"],
                "Error: la opción «--volcado» no existe.",
            ),
            (
                &["jomar-diag", "--report", "--solo-json", "--solo-txt"],
                "no se puede usar junto con",
            ),
            (
                &["jomar-diag", "--solo-txt"],
                "Error: falta «--report», que es necesaria con las opciones indicadas.",
            ),
            (
                &["jomar-diag", "--out", "informes"],
                "Error: falta «--report»",
            ),
            (
                &["jomar-diag", "--report", "--out"],
                "Error: «--out <DIR>» necesita un valor.",
            ),
            (
                &["jomar-diag", "sobra"],
                "Error: la opción «sobra» no existe.",
            ),
        ];
        for (argumentos, esperado) in casos {
            let mensaje = error_de(argumentos);
            assert!(
                mensaje.contains(esperado),
                "{argumentos:?}: falta «{esperado}» en:\n{mensaje}"
            );
            // Siempre con el resumen de uso, y nada del texto inglés de clap.
            assert!(mensaje.contains("Uso: jomar-diag [--report"), "{mensaje}");
            assert!(mensaje.contains("jomar-diag --help"), "{mensaje}");
            for ingles in [
                "error:",
                "Usage",
                "unexpected",
                "required",
                "cannot be used",
                "For more",
            ] {
                assert!(
                    !mensaje.contains(ingles),
                    "{argumentos:?}: «{ingles}» en:\n{mensaje}"
                );
            }
        }
        // En el conflicto se nombran las dos opciones.
        let conflicto = error_de(&["jomar-diag", "--report", "--solo-json", "--solo-txt"]);
        assert!(conflicto.contains("--solo-json") && conflicto.contains("--solo-txt"));
        assert_eq!(SALIDA_USO_INCORRECTO, 2);
    }

    #[test]
    fn la_ayuda_y_la_version_no_son_errores() {
        for opcion in ["--help", "-h", "--version", "-V"] {
            let error = Args::try_parse_from(["jomar-diag", opcion])
                .expect_err("clap las devuelve como «error»");
            assert!(
                matches!(
                    error.kind(),
                    ErrorKind::DisplayHelp | ErrorKind::DisplayVersion
                ),
                "{opcion}"
            );
        }
        assert!(matches!(
            interpretar(Args::try_parse_from(["jomar-diag", "--report"])),
            Orden::Ejecutar(_)
        ));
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
            "--escanear-red",
            "solo debe hacerse en redes propias",
            "código de salida es 0",
        ] {
            assert!(ayuda.contains(esperado), "falta «{esperado}» en:\n{ayuda}");
        }
        assert!(!ayuda.contains("Print help"));
        assert!(!ayuda.contains("volcado"));
        assert!(!ayuda.contains("--log"));
    }
}
