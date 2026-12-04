//! Empaqueta la tabla de fabricantes de tarjetas de red (`datos/oui.tsv`)
//! en un bloque binario comprimido que la librería incrusta.
//!
//! El formato, una vez descomprimido y con los enteros en «little endian»:
//!
//! ```text
//! u32             número de prefijos (N)
//! u32             número de nombres distintos (M)
//! N × 3 bytes     prefijos, ordenados
//! N × u32         índice del nombre de cada prefijo
//! (M + 1) × u32   posición de cada nombre en el bloque de nombres
//! bytes           nombres en UTF-8, uno tras otro
//! ```
//!
//! Muchos fabricantes tienen decenas de prefijos: guardar cada nombre una
//! sola vez reduce el bloque a menos de la mitad.

use std::collections::HashMap;
use std::path::Path;
use std::{env, fs};

const ORIGEN: &str = "datos/oui.tsv";
/// Nivel máximo de compresión: se paga al compilar, no al ejecutar.
const NIVEL: u8 = 10;

fn main() {
    println!("cargo:rerun-if-changed={ORIGEN}");
    println!("cargo:rerun-if-changed=build.rs");
    let texto =
        fs::read_to_string(ORIGEN).unwrap_or_else(|e| panic!("no se pudo leer {ORIGEN}: {e}"));

    let mut prefijos: Vec<[u8; 3]> = Vec::new();
    let mut indices: Vec<u32> = Vec::new();
    let mut nombres: Vec<&str> = Vec::new();
    let mut vistos: HashMap<&str, u32> = HashMap::new();
    for (numero, linea) in texto.lines().enumerate() {
        // Git puede haber convertido los finales de línea a CRLF.
        let linea = linea.trim_end_matches('\r');
        if linea.is_empty() {
            continue;
        }
        let (prefijo, nombre) = linea
            .split_once('\t')
            .unwrap_or_else(|| panic!("{ORIGEN}:{}: falta el tabulador", numero + 1));
        let valor = u32::from_str_radix(prefijo, 16)
            .ok()
            .filter(|_| prefijo.len() == 6)
            .unwrap_or_else(|| panic!("{ORIGEN}:{}: prefijo no válido «{prefijo}»", numero + 1));
        let [_, a, b, c] = valor.to_be_bytes();
        if prefijos.last().is_some_and(|ultimo| *ultimo >= [a, b, c]) {
            panic!(
                "{ORIGEN}:{}: los prefijos deben ir ordenados y sin repetir",
                numero + 1
            );
        }
        let indice = *vistos.entry(nombre).or_insert_with(|| {
            nombres.push(nombre);
            (nombres.len() - 1) as u32
        });
        prefijos.push([a, b, c]);
        indices.push(indice);
    }
    assert!(!prefijos.is_empty(), "{ORIGEN} no contiene ningún prefijo");

    let mut bloque = Vec::new();
    bloque.extend_from_slice(&(prefijos.len() as u32).to_le_bytes());
    bloque.extend_from_slice(&(nombres.len() as u32).to_le_bytes());
    for prefijo in &prefijos {
        bloque.extend_from_slice(prefijo);
    }
    for indice in &indices {
        bloque.extend_from_slice(&indice.to_le_bytes());
    }
    let mut posicion = 0u32;
    for nombre in &nombres {
        bloque.extend_from_slice(&posicion.to_le_bytes());
        posicion += nombre.len() as u32;
    }
    bloque.extend_from_slice(&posicion.to_le_bytes());
    for nombre in &nombres {
        bloque.extend_from_slice(nombre.as_bytes());
    }

    let comprimido = miniz_oxide::deflate::compress_to_vec(&bloque, NIVEL);
    let salida = env::var("OUT_DIR").expect("cargo define OUT_DIR");
    fs::write(Path::new(&salida).join("oui.bin"), &comprimido).expect("escribir oui.bin");
}
