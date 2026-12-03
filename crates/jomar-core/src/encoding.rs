//! Decodificación de texto de origen incierto (salida de procesos externos,
//! ficheros editados a mano).
//!
//! Regla: primero UTF-8 válido; si no lo es, la página de códigos OEM del
//! equipo. Las utilidades de consola de Windows escriben en la página OEM,
//! que depende del idioma del sistema: 850 en castellano, 437 en inglés.
//! Por eso en Windows se pregunta al sistema en lugar de suponer la 850. La
//! tabla CP850 propia queda para los demás sistemas, para los tests y como
//! último recurso si la conversión de Windows falla.

const BOM_UTF8: [u8; 3] = [0xEF, 0xBB, 0xBF];
const BOM_UTF16_LE: [u8; 2] = [0xFF, 0xFE];

/// Mitad alta (0x80–0xFF) de la página de códigos 850. La mitad baja
/// coincide con ASCII.
#[rustfmt::skip]
const CP850_ALTA: [char; 128] = [
    'Ç', 'ü', 'é', 'â', 'ä', 'à', 'å', 'ç', 'ê', 'ë', 'è', 'ï', 'î', 'ì', 'Ä', 'Å',
    'É', 'æ', 'Æ', 'ô', 'ö', 'ò', 'û', 'ù', 'ÿ', 'Ö', 'Ü', 'ø', '£', 'Ø', '×', 'ƒ',
    'á', 'í', 'ó', 'ú', 'ñ', 'Ñ', 'ª', 'º', '¿', '®', '¬', '½', '¼', '¡', '«', '»',
    '░', '▒', '▓', '│', '┤', 'Á', 'Â', 'À', '©', '╣', '║', '╗', '╝', '¢', '¥', '┐',
    '└', '┴', '┬', '├', '─', '┼', 'ã', 'Ã', '╚', '╔', '╩', '╦', '╠', '═', '╬', '¤',
    'ð', 'Ð', 'Ê', 'Ë', 'È', 'ı', 'Í', 'Î', 'Ï', '┘', '┌', '█', '▄', '¦', 'Ì', '▀',
    'Ó', 'ß', 'Ô', 'Ò', 'õ', 'Õ', 'µ', 'þ', 'Þ', 'Ú', 'Û', 'Ù', 'ý', 'Ý', '¯', '´',
    '\u{00AD}', '±', '‗', '¾', '¶', '§', '÷', '¸', '°', '¨', '·', '¹', '³', '²', '■', '\u{00A0}',
];

/// Decodifica bytes de la página de códigos 850.
pub fn cp850_a_texto(bytes: &[u8]) -> String {
    bytes
        .iter()
        .map(|&b| {
            if b < 0x80 {
                char::from(b)
            } else {
                CP850_ALTA[usize::from(b - 0x80)]
            }
        })
        .collect()
}

/// Página de códigos UTF-8 en Windows.
#[cfg(windows)]
const CP_UTF8: u32 = 65001;

/// Página de códigos OEM del equipo.
///
/// No sirve `CP_OEMCP`: una herramienta cuyo manifiesto declara UTF-8 como
/// página activa recibe 65001 también como página OEM, pero los procesos
/// externos siguen escribiendo en la del idioma del sistema. Esa se
/// pregunta a la configuración regional, que no depende del manifiesto.
#[cfg(windows)]
pub fn pagina_oem() -> u32 {
    use windows::Win32::Globalization::{
        CP_OEMCP, GetLocaleInfoEx, LOCALE_IDEFAULTCODEPAGE, LOCALE_NAME_SYSTEM_DEFAULT,
        LOCALE_RETURN_NUMBER,
    };

    // Con LOCALE_RETURN_NUMBER el resultado es un entero de 32 bits escrito
    // en el búfer, que ocupa dos unidades UTF-16.
    let mut numero = [0u16; 2];
    // SAFETY: el nombre de configuración regional es una constante válida
    // y el búfer de salida es un slice local del tamaño que exige la API.
    let escritas = unsafe {
        GetLocaleInfoEx(
            LOCALE_NAME_SYSTEM_DEFAULT,
            LOCALE_IDEFAULTCODEPAGE | LOCALE_RETURN_NUMBER,
            Some(&mut numero),
        )
    };
    let pagina = u32::from(numero[0]) | (u32::from(numero[1]) << 16);
    if escritas > 0 && pagina != 0 && pagina != CP_UTF8 {
        pagina
    } else {
        CP_OEMCP
    }
}

/// Decodifica bytes de la página OEM del equipo.
#[cfg(windows)]
pub fn oem_a_texto(bytes: &[u8]) -> String {
    use windows::Win32::Globalization::{MULTI_BYTE_TO_WIDE_CHAR_FLAGS, MultiByteToWideChar};

    if bytes.is_empty() {
        return String::new();
    }
    let pagina = pagina_oem();
    let sin_opciones = MULTI_BYTE_TO_WIDE_CHAR_FLAGS(0);
    // SAFETY: `MultiByteToWideChar` solo lee de `bytes` y escribe en el
    // búfer que se le pasa, ambos son slices válidos cuya longitud conoce
    // la envoltura del crate `windows`. La primera llamada, sin búfer de
    // salida, devuelve el número de unidades UTF-16 necesarias.
    let necesarias = unsafe { MultiByteToWideChar(pagina, sin_opciones, bytes, None) };
    let Ok(necesarias) = usize::try_from(necesarias) else {
        return cp850_a_texto(bytes);
    };
    if necesarias == 0 {
        return cp850_a_texto(bytes);
    }
    let mut utf16 = vec![0u16; necesarias];
    // SAFETY: igual que arriba; el búfer de salida tiene exactamente el
    // tamaño que la propia API ha pedido.
    let escritas = unsafe { MultiByteToWideChar(pagina, sin_opciones, bytes, Some(&mut utf16)) };
    match usize::try_from(escritas) {
        Ok(n) if n > 0 && n <= utf16.len() => String::from_utf16_lossy(&utf16[..n]),
        _ => cp850_a_texto(bytes),
    }
}

/// Fuera de Windows no hay página OEM: se asume la 850, que es la de los
/// equipos en castellano de los que suelen venir estos textos.
#[cfg(not(windows))]
pub fn oem_a_texto(bytes: &[u8]) -> String {
    cp850_a_texto(bytes)
}

/// Decodifica texto de origen incierto: UTF-16 LE o UTF-8 si llevan BOM,
/// UTF-8 si es válido y, si no, la página OEM del equipo.
pub fn decodificar(bytes: &[u8]) -> String {
    decodificar_con(bytes, oem_a_texto)
}

/// Igual que [`decodificar`] pero con la conversión de reserva indicada.
/// Permite probar la regla con CP850 en cualquier sistema.
pub fn decodificar_con(bytes: &[u8], reserva: impl FnOnce(&[u8]) -> String) -> String {
    if let Some(resto) = bytes.strip_prefix(&BOM_UTF16_LE) {
        // Algunas utilidades (y el Bloc de notas con «Unicode») escriben
        // UTF-16 LE con BOM.
        let unidades: Vec<u16> = resto
            .as_chunks::<2>()
            .0
            .iter()
            .map(|par| u16::from_le_bytes(*par))
            .collect();
        return String::from_utf16_lossy(&unidades);
    }
    let bytes = bytes.strip_prefix(&BOM_UTF8).unwrap_or(bytes);
    match std::str::from_utf8(bytes) {
        Ok(texto) => texto.to_owned(),
        Err(_) => reserva(bytes),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(windows)]
    #[test]
    fn la_pagina_oem_es_la_del_idioma_del_sistema() {
        let pagina = pagina_oem();
        // Nunca UTF-8 ni el comodín: tiene que ser una página concreta
        // (850 en castellano, 437 en inglés…).
        assert!(pagina > 1 && pagina != CP_UTF8, "página {pagina}");
    }

    fn con_cp850(bytes: &[u8]) -> String {
        decodificar_con(bytes, cp850_a_texto)
    }

    #[test]
    fn cp850_enes_y_acentos() {
        // «Año, niño, ¿qué?, camión, pingüino, Ñ» tal como lo escribe una
        // consola en castellano.
        assert_eq!(cp850_a_texto(&[b'A', 0xA4, b'o']), "Año");
        assert_eq!(cp850_a_texto(&[0xA5]), "Ñ");
        assert_eq!(cp850_a_texto(&[0xA0, 0x82, 0xA1, 0xA2, 0xA3]), "áéíóú");
        assert_eq!(cp850_a_texto(&[0xB5, 0x90, 0xD6, 0xE0, 0xE9]), "ÁÉÍÓÚ");
        assert_eq!(cp850_a_texto(&[0x81, 0x9A]), "üÜ");
        assert_eq!(cp850_a_texto(&[0xA8, b'q', b'u', 0x82, b'?']), "¿qué?");
        assert_eq!(
            cp850_a_texto(&[0xAD, b'h', b'o', b'l', b'a', b'!']),
            "¡hola!"
        );
        assert_eq!(cp850_a_texto(&[0x87, 0x80]), "çÇ");
    }

    #[test]
    fn cp850_ascii_se_conserva() {
        let ascii: Vec<u8> = (0x20..0x7F).collect();
        assert_eq!(
            cp850_a_texto(&ascii),
            String::from_utf8(ascii.clone()).expect("ASCII")
        );
        assert_eq!(cp850_a_texto(b"linea 1\r\nlinea 2"), "linea 1\r\nlinea 2");
    }

    #[test]
    fn cp850_la_tabla_no_repite_caracteres() {
        let mut vistos = std::collections::HashSet::new();
        for c in CP850_ALTA {
            assert!(!c.is_ascii(), "{c:?} es ASCII");
            assert!(vistos.insert(c), "{c:?} está repetido");
        }
    }

    #[test]
    fn utf8_valido_tiene_prioridad() {
        let texto = "Configuración de señal: ñandú, pingüino, 100 €";
        assert_eq!(con_cp850(texto.as_bytes()), texto);
    }

    #[test]
    fn utf8_con_bom() {
        let mut bytes = BOM_UTF8.to_vec();
        bytes.extend_from_slice("Año".as_bytes());
        assert_eq!(con_cp850(&bytes), "Año");
    }

    #[test]
    fn utf16_con_bom() {
        let mut bytes = BOM_UTF16_LE.to_vec();
        for unidad in "Señal".encode_utf16() {
            bytes.extend_from_slice(&unidad.to_le_bytes());
        }
        assert_eq!(con_cp850(&bytes), "Señal");
    }

    #[test]
    fn si_no_es_utf8_se_usa_la_pagina_oem() {
        // «Dirección física» en CP850: 0xA2 = ó, 0xA1 = í. No es UTF-8 válido.
        let bytes = b"Direcci\xA2n f\xA1sica".to_vec();
        assert!(String::from_utf8(bytes.clone()).is_err());
        assert_eq!(con_cp850(&bytes), "Dirección física");
    }

    #[test]
    fn entrada_vacia() {
        assert_eq!(decodificar(&[]), "");
        assert_eq!(oem_a_texto(&[]), "");
    }

    /// En un Windows con página OEM 850 u 437 (castellano o inglés) la
    /// conversión del sistema debe dar las mismas eñes y vocales acentuadas
    /// minúsculas: esas posiciones coinciden en ambas páginas.
    #[cfg(windows)]
    #[test]
    fn la_conversion_del_sistema_coincide_en_lo_comun_a_850_y_437() {
        // SAFETY: `GetOEMCP` no tiene parámetros ni efectos secundarios.
        let pagina = unsafe { windows::Win32::Globalization::GetOEMCP() };
        if pagina == 850 || pagina == 437 {
            assert_eq!(oem_a_texto(&[b'a', 0xA4, b'o', b' ', 0xA5]), "año Ñ");
            assert_eq!(oem_a_texto(&[0xA0, 0x82, 0xA1, 0xA2, 0xA3]), "áéíóú");
        }
    }
}
