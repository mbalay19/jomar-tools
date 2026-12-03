//! Lecturas del registro (solo lectura; las herramientas nunca escriben).
//!
//! El ejecutable es de 64 bits, así que `HKLM\SOFTWARE` es la vista nativa
//! y no la redirigida de `WOW6432Node`.

use winreg::RegKey;
use winreg::enums::{HKEY_LOCAL_MACHINE, KEY_READ};

fn abrir(ruta: &str) -> Option<RegKey> {
    RegKey::predef(HKEY_LOCAL_MACHINE)
        .open_subkey_with_flags(ruta, KEY_READ)
        .ok()
}

/// Valor DWORD de una clave de HKLM; `None` si no existe o no es legible.
pub fn dword(ruta: &str, valor: &str) -> Option<u32> {
    abrir(ruta)?.get_value(valor).ok()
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
    }

    #[test]
    fn lo_inexistente_no_falla() {
        assert!(!existe_clave(r"SOFTWARE\Jomar\NoExiste"));
        assert!(!tiene_valor(VERSION_ACTUAL, "ValorQueNoExiste"));
        assert_eq!(dword(VERSION_ACTUAL, "ValorQueNoExiste"), None);
        // Un valor de texto no se puede leer como DWORD.
        assert_eq!(dword(VERSION_ACTUAL, "CurrentBuild"), None);
    }
}
