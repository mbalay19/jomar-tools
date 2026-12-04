//! Piezas comunes para guardar informes: nombre de los ficheros, texto
//! legible en el Bloc de notas y escritura con carpeta alternativa.
//!
//! El contenido del informe lo decide cada herramienta; aquí solo está lo
//! que todas comparten.

use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::error::ErrorSonda;

/// Nombre de la carpeta de informes que se crea junto al ejecutable.
pub const CARPETA: &str = "informes";

/// Marca de orden de bytes de UTF-8. Sin ella, el Bloc de notas de las
/// versiones antiguas de Windows interpreta el fichero como ANSI y
/// estropea los acentos.
const BOM_UTF8: [u8; 3] = [0xEF, 0xBB, 0xBF];

/// Caracteres que Windows no admite en un nombre de fichero.
const NO_VALIDOS: [char; 9] = ['<', '>', ':', '"', '/', '\\', '|', '?', '*'];

/// Resultado de una sonda tal como se anota en un informe.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EstadoSonda {
    /// La sonda devolvió datos.
    Ok,
    /// Windows denegó el acceso: hay que repetir el informe elevado.
    RequiereAdmin,
    /// El dato no existe en este equipo (sin Wi-Fi, sin batería…).
    NoAplica,
    /// La sonda falló o no terminó.
    Error,
}

impl EstadoSonda {
    /// Estado que corresponde al error de una sonda.
    pub fn de_error(error: &ErrorSonda) -> Self {
        match error {
            ErrorSonda::RequiereAdmin => Self::RequiereAdmin,
            ErrorSonda::NoDisponible(_) => Self::NoAplica,
            ErrorSonda::TiempoAgotado | ErrorSonda::Fallo(_) | ErrorSonda::Panico(_) => Self::Error,
        }
    }
}

/// Nombre base de un informe: `EQUIPO_AAAAMMDD_HHMMSS`. `marca` es la
/// fecha ya formateada. Del nombre del equipo se quita todo lo que Windows
/// no admite en un nombre de fichero.
pub fn nombre_base(equipo: &str, marca: &str) -> String {
    let limpio: String = equipo
        .trim()
        .chars()
        .map(|c| {
            if NO_VALIDOS.contains(&c) || c.is_control() || c.is_whitespace() {
                '_'
            } else {
                c
            }
        })
        .collect();
    // Windows tampoco admite nombres que acaben en punto.
    let limpio = limpio.trim_matches(|c| c == '.' || c == '_');
    let equipo = if limpio.is_empty() { "EQUIPO" } else { limpio };
    format!("{equipo}_{marca}")
}

/// Bytes de un texto listo para abrir en el Bloc de notas: UTF-8 con BOM y
/// finales de línea CRLF (los que ya lo sean no se duplican).
pub fn texto_para_bloc(texto: &str) -> Vec<u8> {
    let normalizado = texto.replace("\r\n", "\n").replace('\n', "\r\n");
    let mut bytes = Vec::with_capacity(BOM_UTF8.len() + normalizado.len());
    bytes.extend_from_slice(&BOM_UTF8);
    bytes.extend_from_slice(normalizado.as_bytes());
    bytes
}

/// Un fichero del informe: su extensión (sin punto) y su contenido.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fichero {
    pub extension: &'static str,
    pub contenido: Vec<u8>,
}

/// Dónde ha quedado escrito un informe.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Escrito {
    pub carpeta: PathBuf,
    /// Rutas de los ficheros, en el mismo orden en que se pidieron.
    pub ficheros: Vec<PathBuf>,
    /// Si no se pudo usar la primera carpeta, por qué. `None` cuando el
    /// informe está donde se quería.
    pub motivo_alternativa: Option<String>,
}

#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum ErrorInforme {
    #[error("no hay ninguna carpeta donde guardar el informe")]
    SinDestino,
    /// No se pudo escribir en ninguna de las carpetas; el texto las
    /// enumera con el motivo de cada una.
    #[error("no se pudo escribir el informe: {0}")]
    Escritura(String),
}

/// Escribe todos los ficheros en una carpeta; si alguno falla, borra los
/// que ya hubiera escrito para no dejar un informe a medias.
fn escribir_en(carpeta: &Path, base: &str, ficheros: &[Fichero]) -> Result<Vec<PathBuf>, String> {
    fs::create_dir_all(carpeta).map_err(|e| e.to_string())?;
    let mut escritos = Vec::with_capacity(ficheros.len());
    for fichero in ficheros {
        let ruta = carpeta.join(format!("{base}.{}", fichero.extension));
        if let Err(error) = fs::write(&ruta, &fichero.contenido) {
            for anterior in &escritos {
                let _ = fs::remove_file(anterior);
            }
            let _ = fs::remove_file(&ruta);
            return Err(error.to_string());
        }
        escritos.push(ruta);
    }
    Ok(escritos)
}

/// Guarda el informe en la primera carpeta de `candidatas` en la que se
/// pueda escribir. Lo normal es que la primera sea la del pen y la segunda
/// una alternativa por si está protegido contra escritura.
pub fn escribir(
    candidatas: &[PathBuf],
    base: &str,
    ficheros: &[Fichero],
) -> Result<Escrito, ErrorInforme> {
    if candidatas.is_empty() {
        return Err(ErrorInforme::SinDestino);
    }
    let mut fallos: Vec<String> = Vec::new();
    for carpeta in candidatas {
        match escribir_en(carpeta, base, ficheros) {
            Ok(rutas) => {
                return Ok(Escrito {
                    carpeta: carpeta.clone(),
                    ficheros: rutas,
                    motivo_alternativa: (!fallos.is_empty()).then(|| fallos.join("; ")),
                });
            }
            Err(motivo) => fallos.push(format!("{}: {motivo}", carpeta.display())),
        }
    }
    Err(ErrorInforme::Escritura(fallos.join("; ")))
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicU32, Ordering};

    use super::*;

    /// Carpeta temporal propia de cada test; se borra al soltarla.
    struct Temporal(PathBuf);

    impl Temporal {
        fn nueva() -> Self {
            static CONTADOR: AtomicU32 = AtomicU32::new(0);
            let ruta = std::env::temp_dir().join(format!(
                "jomar-core-informe-{}-{}",
                std::process::id(),
                CONTADOR.fetch_add(1, Ordering::Relaxed)
            ));
            fs::create_dir_all(&ruta).expect("carpeta temporal");
            Self(ruta)
        }
    }

    impl Drop for Temporal {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn ficheros() -> Vec<Fichero> {
        vec![
            Fichero {
                extension: "txt",
                contenido: texto_para_bloc("Señal: 90 %\nÑandú\n"),
            },
            Fichero {
                extension: "json",
                contenido: b"{}".to_vec(),
            },
        ]
    }

    #[test]
    fn nombre_base_con_equipo_y_fecha() {
        assert_eq!(
            nombre_base("PUESTO-07", "20261204_101530"),
            "PUESTO-07_20261204_101530"
        );
        // Las letras del castellano son válidas en un nombre de fichero.
        assert_eq!(
            nombre_base("Diseño", "20261204_101530"),
            "Diseño_20261204_101530"
        );
    }

    #[test]
    fn nombre_base_sin_caracteres_no_validos() {
        let marca = "20261204_101530";
        assert_eq!(
            nombre_base("PC: \"ventas\" <1>/2\\3|4?5*", marca),
            format!("PC___ventas___1__2_3_4_5_{marca}")
        );
        assert_eq!(
            nombre_base("  mi equipo\t", marca),
            format!("mi_equipo_{marca}")
        );
        assert_eq!(nombre_base("equipo.", marca), format!("equipo_{marca}"));
        assert_eq!(nombre_base("a\u{0}b\nc", marca), format!("a_b_c_{marca}"));
        // Sin nada aprovechable se usa un nombre genérico.
        for vacio in ["", "   ", "...", "???", "\\/"] {
            assert_eq!(
                nombre_base(vacio, marca),
                format!("EQUIPO_{marca}"),
                "{vacio:?}"
            );
        }
        let nombre = nombre_base("PC: \"ventas\" <1>/2\\3|4?5*", marca);
        assert!(!nombre.contains(NO_VALIDOS));
    }

    #[test]
    fn texto_para_el_bloc_de_notas() {
        let bytes = texto_para_bloc("año\nñu\r\nfin");
        assert_eq!(&bytes[..3], &BOM_UTF8);
        let texto = std::str::from_utf8(&bytes[3..]).expect("UTF-8 válido");
        assert_eq!(texto, "año\r\nñu\r\nfin");
        // Ningún salto de línea suelto ni duplicado.
        assert!(!texto.replace("\r\n", "").contains(['\r', '\n']));
        assert_eq!(texto_para_bloc(""), BOM_UTF8);
    }

    #[test]
    fn estado_de_una_sonda_segun_su_error() {
        assert_eq!(
            EstadoSonda::de_error(&ErrorSonda::RequiereAdmin),
            EstadoSonda::RequiereAdmin
        );
        assert_eq!(
            EstadoSonda::de_error(&ErrorSonda::NoDisponible("sin Wi-Fi".into())),
            EstadoSonda::NoAplica
        );
        for error in [
            ErrorSonda::Fallo("x".into()),
            ErrorSonda::TiempoAgotado,
            ErrorSonda::Panico("x".into()),
        ] {
            assert_eq!(EstadoSonda::de_error(&error), EstadoSonda::Error);
        }
    }

    #[test]
    fn escribe_los_ficheros_juntos_en_la_primera_carpeta() {
        let temporal = Temporal::nueva();
        let destino = temporal.0.join(CARPETA);
        let escrito = escribir(
            &[destino.clone(), temporal.0.join("alternativa")],
            "PC_20261204_101530",
            &ficheros(),
        )
        .expect("escritura");
        assert_eq!(escrito.carpeta, destino);
        assert_eq!(escrito.motivo_alternativa, None);
        assert_eq!(
            escrito.ficheros,
            [
                destino.join("PC_20261204_101530.txt"),
                destino.join("PC_20261204_101530.json")
            ]
        );
        assert_eq!(
            fs::read(&escrito.ficheros[0]).expect("txt"),
            texto_para_bloc("Señal: 90 %\nÑandú\n")
        );
        // La alternativa ni se crea si no hace falta.
        assert!(!temporal.0.join("alternativa").exists());
    }

    #[test]
    fn si_la_primera_carpeta_no_es_escribible_usa_la_alternativa_y_lo_dice() {
        let temporal = Temporal::nueva();
        // Un fichero donde debería ir la carpeta: no se puede crear dentro,
        // igual que en un pen protegido contra escritura.
        let bloqueo = temporal.0.join("pen");
        fs::write(&bloqueo, b"no soy una carpeta").expect("bloqueo");
        let protegida = bloqueo.join(CARPETA);
        let alternativa = temporal.0.join("actual");
        let escrito = escribir(
            &[protegida.clone(), alternativa.clone()],
            "PC_20261204_101530",
            &ficheros(),
        )
        .expect("debe usar la alternativa");
        assert_eq!(escrito.carpeta, alternativa);
        assert!(escrito.ficheros.iter().all(|f| f.is_file()));
        let motivo = escrito.motivo_alternativa.expect("motivo");
        assert!(
            motivo.contains(&protegida.display().to_string()),
            "{motivo}"
        );
    }

    #[test]
    fn sin_ninguna_carpeta_escribible_devuelve_el_motivo_de_cada_una() {
        let temporal = Temporal::nueva();
        let bloqueo = temporal.0.join("pen");
        fs::write(&bloqueo, b"x").expect("bloqueo");
        let error = escribir(
            &[bloqueo.join("a"), bloqueo.join("b")],
            "PC_20261204_101530",
            &ficheros(),
        )
        .expect_err("no hay dónde escribir");
        let ErrorInforme::Escritura(motivos) = &error else {
            panic!("{error:?}");
        };
        assert!(
            motivos.contains("a:") && motivos.contains("b:"),
            "{motivos}"
        );
        assert_eq!(
            escribir(&[], "x", &ficheros()),
            Err(ErrorInforme::SinDestino)
        );
    }

    #[test]
    fn un_fallo_a_medias_no_deja_ficheros_sueltos() {
        let temporal = Temporal::nueva();
        let destino = temporal.0.join(CARPETA);
        fs::create_dir_all(&destino).expect("destino");
        // El segundo fichero no se puede escribir: su nombre ya es una carpeta.
        fs::create_dir_all(destino.join("PC.json")).expect("estorbo");
        let alternativa = temporal.0.join("actual");
        let escrito = escribir(&[destino.clone(), alternativa.clone()], "PC", &ficheros())
            .expect("alternativa");
        assert_eq!(escrito.carpeta, alternativa);
        assert!(
            !destino.join("PC.txt").exists(),
            "quedó un informe a medias"
        );
    }
}
