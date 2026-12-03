//! Carga de ficheros de configuración TOML.
//!
//! Las herramientas son portables: su configuración, si existe, está en un
//! fichero junto al ejecutable. Un fichero ausente o mal escrito nunca debe
//! impedir el arranque, así que [`cargar_o_defecto`] siempre devuelve una
//! configuración utilizable y, aparte, el motivo por el que no se usó la
//! del fichero.

use std::io;
use std::path::{Path, PathBuf};

use serde::de::DeserializeOwned;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum ErrorConfig {
    #[error("no existe {}", .0.display())]
    NoExiste(PathBuf),
    #[error("no se pudo leer {}: {origen}", .ruta.display())]
    Lectura {
        ruta: PathBuf,
        #[source]
        origen: io::Error,
    },
    #[error("{} tiene errores: {origen}", .ruta.display())]
    Formato {
        ruta: PathBuf,
        #[source]
        origen: Box<toml::de::Error>,
    },
}

/// Ruta de un fichero situado junto al ejecutable en curso.
pub fn junto_al_ejecutable(nombre: &str) -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    Some(exe.parent()?.join(nombre))
}

/// Lee y valida un fichero TOML.
pub fn cargar<T: DeserializeOwned>(ruta: &Path) -> Result<T, ErrorConfig> {
    let bytes = std::fs::read(ruta).map_err(|origen| {
        if origen.kind() == io::ErrorKind::NotFound {
            ErrorConfig::NoExiste(ruta.to_path_buf())
        } else {
            ErrorConfig::Lectura {
                ruta: ruta.to_path_buf(),
                origen,
            }
        }
    })?;
    // El Bloc de notas puede guardar con BOM o en UTF-16: se decodifica con
    // tolerancia en lugar de exigir UTF-8 estricto.
    let texto = crate::encoding::decodificar(&bytes);
    toml::from_str(&texto).map_err(|origen| ErrorConfig::Formato {
        ruta: ruta.to_path_buf(),
        origen: Box::new(origen),
    })
}

/// Como [`cargar`], pero ante cualquier problema devuelve la configuración
/// por defecto junto con el error, para que quien llama pueda avisar.
pub fn cargar_o_defecto<T: DeserializeOwned + Default>(ruta: &Path) -> (T, Option<ErrorConfig>) {
    match cargar(ruta) {
        Ok(config) => (config, None),
        Err(error) => (T::default(), Some(error)),
    }
}

#[cfg(test)]
mod tests {
    use serde::Deserialize;

    use super::*;

    #[derive(Debug, Deserialize, PartialEq)]
    #[serde(default)]
    struct Prueba {
        nombre: String,
        puerto: u16,
    }

    impl Default for Prueba {
        fn default() -> Self {
            Self {
                nombre: "por defecto".into(),
                puerto: 443,
            }
        }
    }

    fn temporal(nombre: &str, contenido: &[u8]) -> PathBuf {
        let ruta =
            std::env::temp_dir().join(format!("jomar-core-{}-{nombre}.toml", std::process::id()));
        std::fs::write(&ruta, contenido).expect("escribir fichero temporal");
        ruta
    }

    #[test]
    fn fichero_valido_y_campos_omitidos() {
        let ruta = temporal("valido", "nombre = \"Empuriabrava\"\n".as_bytes());
        let (config, error): (Prueba, _) = cargar_o_defecto(&ruta);
        std::fs::remove_file(&ruta).ok();
        assert!(error.is_none());
        assert_eq!(config.nombre, "Empuriabrava");
        assert_eq!(config.puerto, 443);
    }

    #[test]
    fn fichero_con_bom_y_acentos() {
        let mut bytes = vec![0xEF, 0xBB, 0xBF];
        bytes.extend_from_slice("nombre = \"Señalización\"".as_bytes());
        let ruta = temporal("bom", &bytes);
        let config: Prueba = cargar(&ruta).expect("debe cargar");
        std::fs::remove_file(&ruta).ok();
        assert_eq!(config.nombre, "Señalización");
    }

    #[test]
    fn fichero_ausente_da_valores_por_defecto() {
        let ruta = std::env::temp_dir().join("jomar-core-no-existe-nunca.toml");
        let (config, error): (Prueba, _) = cargar_o_defecto(&ruta);
        assert_eq!(config, Prueba::default());
        assert!(matches!(error, Some(ErrorConfig::NoExiste(_))));
    }

    #[test]
    fn fichero_con_errores_da_valores_por_defecto_y_lo_explica() {
        let ruta = temporal("roto", b"puerto = \"no es un numero\"\n[[[");
        let (config, error): (Prueba, _) = cargar_o_defecto(&ruta);
        std::fs::remove_file(&ruta).ok();
        assert_eq!(config, Prueba::default());
        let error = error.expect("debe informar del error");
        assert!(matches!(error, ErrorConfig::Formato { .. }));
        assert!(error.to_string().contains("tiene errores"));
    }
}
