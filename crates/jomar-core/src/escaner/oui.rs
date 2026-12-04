//! Fabricante de una tarjeta de red a partir de su dirección MAC.
//!
//! Los tres primeros bytes de una MAC «de fábrica» son un prefijo que el
//! IEEE asigna a cada fabricante. La tabla pública de esos prefijos va
//! incrustada, comprimida, y se descomprime la primera vez que se consulta.
//! La genera `build.rs` a partir de `datos/oui.tsv`.

use std::sync::OnceLock;

/// Tabla empaquetada por `build.rs`.
static COMPRIMIDA: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/oui.bin"));

/// Nombre con el que el IEEE marca los prefijos que reparte en bloques más
/// pequeños entre varios fabricantes: no identifica a ninguno.
const REGISTRO_COMPARTIDO: &str = "IEEE Registration Authority";

/// Tabla descomprimida, con la posición de cada una de sus partes.
struct Tabla {
    datos: Vec<u8>,
    prefijos: usize,
    /// Dónde empiezan los índices de nombre, las posiciones y los nombres.
    indices: usize,
    posiciones: usize,
    nombres: usize,
}

impl Tabla {
    fn u32_en(&self, posicion: usize) -> Option<usize> {
        let bytes: [u8; 4] = self.datos.get(posicion..posicion + 4)?.try_into().ok()?;
        Some(u32::from_le_bytes(bytes) as usize)
    }

    fn abrir(datos: Vec<u8>) -> Option<Self> {
        const CABECERA: usize = 8;
        let mut tabla = Self {
            datos,
            prefijos: 0,
            indices: 0,
            posiciones: 0,
            nombres: 0,
        };
        tabla.prefijos = tabla.u32_en(0)?;
        let nombres = tabla.u32_en(4)?;
        tabla.indices = CABECERA + tabla.prefijos * 3;
        tabla.posiciones = tabla.indices + tabla.prefijos * 4;
        tabla.nombres = tabla.posiciones + (nombres + 1) * 4;
        (tabla.nombres <= tabla.datos.len()).then_some(tabla)
    }

    fn prefijo(&self, n: usize) -> Option<&[u8]> {
        self.datos.get(8 + n * 3..8 + n * 3 + 3)
    }

    fn buscar(&self, prefijo: [u8; 3]) -> Option<&str> {
        // Búsqueda binaria sobre los prefijos ordenados.
        let (mut desde, mut hasta) = (0usize, self.prefijos);
        while desde < hasta {
            let medio = desde + (hasta - desde) / 2;
            match self.prefijo(medio)?.cmp(&prefijo[..]) {
                std::cmp::Ordering::Less => desde = medio + 1,
                std::cmp::Ordering::Greater => hasta = medio,
                std::cmp::Ordering::Equal => {
                    let nombre = self.u32_en(self.indices + medio * 4)?;
                    let inicio = self.u32_en(self.posiciones + nombre * 4)?;
                    let fin = self.u32_en(self.posiciones + (nombre + 1) * 4)?;
                    let bytes = self.datos.get(self.nombres + inicio..self.nombres + fin)?;
                    return std::str::from_utf8(bytes).ok();
                }
            }
        }
        None
    }
}

fn tabla() -> Option<&'static Tabla> {
    static TABLA: OnceLock<Option<Tabla>> = OnceLock::new();
    TABLA
        .get_or_init(|| {
            miniz_oxide::inflate::decompress_to_vec(COMPRIMIDA)
                .ok()
                .and_then(Tabla::abrir)
        })
        .as_ref()
}

/// Número de prefijos de la tabla incrustada.
pub fn prefijos() -> usize {
    tabla().map_or(0, |t| t.prefijos)
}

/// Tamaño de la tabla dentro del ejecutable, en bytes.
pub fn tamano_comprimida() -> usize {
    COMPRIMIDA.len()
}

/// `true` si la MAC no es la de fábrica: tiene activado el bit
/// «administrada localmente». Es lo que hacen los móviles y los portátiles
/// modernos, que se inventan una MAC distinta para cada red Wi-Fi; buscar
/// su fabricante no tiene sentido (y daría uno falso si coincidiera).
pub fn mac_aleatoria(mac: [u8; 6]) -> bool {
    mac[0] & 0b10 != 0
}

/// `true` si la dirección no es la de una tarjeta concreta: difusión,
/// multidifusión o todo ceros.
pub fn mac_de_grupo(mac: [u8; 6]) -> bool {
    mac[0] & 0b1 != 0 || mac == [0; 6]
}

/// Fabricante de la tarjeta, según el registro del IEEE. `None` si la MAC
/// es aleatoria, si el prefijo no está registrado o si pertenece a un
/// bloque compartido entre varios fabricantes.
pub fn fabricante(mac: [u8; 6]) -> Option<&'static str> {
    if mac_aleatoria(mac) || mac_de_grupo(mac) {
        return None;
    }
    tabla()?
        .buscar([mac[0], mac[1], mac[2]])
        .filter(|nombre| *nombre != REGISTRO_COMPARTIDO)
}

/// Interpreta una MAC escrita como `AA:BB:CC:DD:EE:FF`, `aa-bb-cc-dd-ee-ff`
/// o `aabbccddeeff`.
pub fn analizar_mac(texto: &str) -> Option<[u8; 6]> {
    let digitos: Vec<u8> = texto
        .trim()
        .chars()
        .filter(|c| !matches!(c, ':' | '-' | '.' | ' '))
        .map(|c| c.to_digit(16).map(|d| d as u8))
        .collect::<Option<_>>()?;
    if digitos.len() != 12 {
        return None;
    }
    let mut mac = [0u8; 6];
    for (byte, par) in mac.iter_mut().zip(digitos.as_chunks::<2>().0) {
        *byte = par[0] << 4 | par[1];
    }
    Some(mac)
}

/// MAC en la notación habitual: `AA:BB:CC:DD:EE:FF`.
pub fn formatear_mac(mac: [u8; 6]) -> String {
    crate::sistema::decodificar::mac(&mac)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn la_tabla_incrustada_es_el_registro_completo() {
        // El registro del IEEE tiene decenas de miles de prefijos; si la
        // tabla saliera casi vacía, algo ha fallado al empaquetarla.
        assert!(prefijos() > 30_000, "{} prefijos", prefijos());
        // Y no puede dispararse de tamaño dentro del ejecutable.
        assert!(
            tamano_comprimida() < 700_000,
            "{} bytes",
            tamano_comprimida()
        );
    }

    #[test]
    fn busca_el_fabricante_por_el_prefijo() {
        // Prefijos estables desde hace décadas.
        let casos = [
            ([0x00, 0x00, 0x0C], "Cisco"),
            ([0x00, 0x50, 0x56], "VMware"),
            ([0x00, 0x1B, 0x63], "Apple"),
            ([0x3C, 0x5A, 0xB4], "Google"),
            ([0x00, 0x80, 0x77], "Brother"),
            ([0x00, 0x11, 0x32], "Synology"),
        ];
        for (prefijo, esperado) in casos {
            let mac = [prefijo[0], prefijo[1], prefijo[2], 0x12, 0x34, 0x56];
            let nombre =
                fabricante(mac).unwrap_or_else(|| panic!("sin fabricante para {prefijo:02X?}"));
            assert!(
                nombre.to_lowercase().contains(&esperado.to_lowercase()),
                "{prefijo:02X?}: {nombre}"
            );
        }
        // El primero y el último de la tabla: los extremos de la búsqueda.
        assert!(fabricante([0x00, 0x00, 0x00, 1, 2, 3]).is_some());
        // El último de la tabla (se busca en la tabla misma: su nombre
        // puede ser el de un bloque compartido, que `fabricante` descarta).
        let t = tabla().expect("tabla");
        let ultimo = t.prefijo(t.prefijos - 1).expect("último");
        assert!(t.buscar([ultimo[0], ultimo[1], ultimo[2]]).is_some());
        // Un prefijo que no existe, entre dos que sí.
        assert_eq!(t.buscar([0xFF, 0xFF, 0xFE]), None);
    }

    #[test]
    fn una_mac_aleatoria_no_tiene_fabricante() {
        // Segundo bit del primer byte activado: 02, 06, 0A, 0E, x2, x6, xA, xE.
        for primero in [0x02u8, 0x06, 0x0A, 0x0E, 0x32, 0xDA, 0xFE] {
            let mac = [primero, 0x11, 0x22, 0x33, 0x44, 0x55];
            assert!(mac_aleatoria(mac), "{primero:02X}");
            assert_eq!(fabricante(mac), None, "{primero:02X}");
        }
        for primero in [0x00u8, 0x04, 0x08, 0x3C, 0xF4, 0xFC] {
            assert!(!mac_aleatoria([primero, 0, 0, 0, 0, 1]), "{primero:02X}");
        }
        // Aunque el resto del prefijo coincida con uno registrado (00:00:0C
        // es de Cisco), con el bit activado no se busca.
        assert_eq!(fabricante([0x02, 0x00, 0x0C, 1, 2, 3]), None);
    }

    #[test]
    fn direcciones_de_grupo_y_prefijos_sin_registrar() {
        assert!(mac_de_grupo([0xFF; 6]));
        assert!(mac_de_grupo([0x01, 0x00, 0x5E, 0, 0, 1]));
        assert!(mac_de_grupo([0; 6]));
        assert!(!mac_de_grupo([0x00, 0x1B, 0x63, 0, 0, 1]));
        assert_eq!(fabricante([0xFF; 6]), None);
        assert_eq!(fabricante([0; 6]), None);
        // Los bloques que el IEEE reparte entre varios no identifican a nadie.
        if let Some(t) = tabla() {
            let compartido = (0..t.prefijos).find_map(|n| {
                let p = t.prefijo(n)?;
                (t.buscar([p[0], p[1], p[2]])? == REGISTRO_COMPARTIDO).then(|| [p[0], p[1], p[2]])
            });
            if let Some(p) = compartido.filter(|p| p[0] & 0b11 == 0) {
                assert_eq!(fabricante([p[0], p[1], p[2], 0, 0, 1]), None);
            }
        }
    }

    #[test]
    fn tamano_de_la_tabla() {
        // Deja el dato a la vista con `cargo test -- --nocapture tamano`.
        println!(
            "tabla OUI: {} prefijos, {} bytes comprimida",
            prefijos(),
            tamano_comprimida()
        );
    }

    #[test]
    fn lectura_y_escritura_de_una_mac() {
        let mac = [0xA8, 0x41, 0xF4, 0x09, 0x81, 0x3E];
        for texto in [
            "A8:41:F4:09:81:3E",
            "a8-41-f4-09-81-3e",
            "a841f409813e",
            " a841.f409.813e ",
        ] {
            assert_eq!(analizar_mac(texto), Some(mac), "{texto}");
        }
        for malo in [
            "",
            "A8:41:F4:09:81",
            "A8:41:F4:09:81:3E:00",
            "zz:41:f4:09:81:3e",
            "ñ",
        ] {
            assert_eq!(analizar_mac(malo), None, "{malo}");
        }
        assert_eq!(formatear_mac(mac), "A8:41:F4:09:81:3E");
    }
}
