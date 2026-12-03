//! Lecturas del registro (solo lectura; las herramientas nunca escriben).
//!
//! El ejecutable es de 64 bits, así que `HKLM\SOFTWARE` es la vista nativa
//! y no la redirigida de `WOW6432Node`.

use winreg::RegKey;
use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ};

/// Rama del registro en la que se busca.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Raiz {
    /// `HKEY_LOCAL_MACHINE`.
    Maquina,
    /// `HKEY_CURRENT_USER`. Al elevar con la misma cuenta sigue siendo la
    /// del usuario; si se eleva con otra, es la de esa otra cuenta.
    Usuario,
}

fn abrir_en(raiz: Raiz, ruta: &str) -> Option<RegKey> {
    let predefinida = match raiz {
        Raiz::Maquina => HKEY_LOCAL_MACHINE,
        Raiz::Usuario => HKEY_CURRENT_USER,
    };
    RegKey::predef(predefinida)
        .open_subkey_with_flags(ruta, KEY_READ)
        .ok()
}

fn abrir(ruta: &str) -> Option<RegKey> {
    abrir_en(Raiz::Maquina, ruta)
}

/// Valor DWORD de una clave de HKLM; `None` si no existe o no es legible.
pub fn dword(ruta: &str, valor: &str) -> Option<u32> {
    abrir(ruta)?.get_value(valor).ok()
}

/// Valor de texto de una clave, sin espacios sobrantes; `None` si no
/// existe, no es de texto o está vacío.
pub fn texto_en(raiz: Raiz, ruta: &str, valor: &str) -> Option<String> {
    let texto: String = abrir_en(raiz, ruta)?.get_value(valor).ok()?;
    let texto = texto.trim();
    (!texto.is_empty()).then(|| texto.to_owned())
}

/// Nombres de las subclaves; vacío si la clave no existe o no es legible.
pub fn subclaves(raiz: Raiz, ruta: &str) -> Vec<String> {
    abrir_en(raiz, ruta)
        .map(|clave| clave.enum_keys().filter_map(Result::ok).collect())
        .unwrap_or_default()
}

/// `true` si existe la clave de HKLM.
pub fn existe_clave(ruta: &str) -> bool {
    abrir(ruta).is_some()
}

/// `true` si la clave de HKLM tiene un valor con ese nombre y no está vacío.
pub fn tiene_valor(ruta: &str, valor: &str) -> bool {
    abrir(ruta)
        .and_then(|clave| clave.get_raw_value(valor).ok())
        .is_some_and(|bruto| bruto.bytes.iter().any(|b| *b != 0))
}

#[cfg(test)]
mod tests {
    use super::*;

    const VERSION_ACTUAL: &str = r"SOFTWARE\Microsoft\Windows NT\CurrentVersion";

    #[test]
    fn lee_claves_y_valores_que_existen_en_todo_windows() {
        assert!(existe_clave(VERSION_ACTUAL));
        assert!(tiene_valor(VERSION_ACTUAL, "CurrentBuild"));
        assert!(dword(VERSION_ACTUAL, "CurrentMajorVersionNumber").is_some());
        let compilacion =
            texto_en(Raiz::Maquina, VERSION_ACTUAL, "CurrentBuild").expect("compilación");
        assert!(compilacion.chars().all(|c| c.is_ascii_digit()));
    }

    #[test]
    fn enumera_subclaves_de_las_dos_ramas() {
        assert!(
            subclaves(Raiz::Maquina, "SOFTWARE")
                .iter()
                .any(|c| c.eq_ignore_ascii_case("Microsoft"))
        );
        assert!(!subclaves(Raiz::Usuario, "Software").is_empty());
    }

    #[test]
    fn lo_inexistente_no_falla() {
        assert!(!existe_clave(r"SOFTWARE\Jomar\NoExiste"));
        assert!(!tiene_valor(VERSION_ACTUAL, "ValorQueNoExiste"));
        assert_eq!(dword(VERSION_ACTUAL, "ValorQueNoExiste"), None);
        // Un valor de texto no se puede leer como DWORD.
        assert_eq!(dword(VERSION_ACTUAL, "CurrentBuild"), None);
        assert_eq!(
            texto_en(Raiz::Maquina, VERSION_ACTUAL, "ValorQueNoExiste"),
            None
        );
        assert!(subclaves(Raiz::Usuario, r"Software\Jomar\NoExiste").is_empty());
    }
}
