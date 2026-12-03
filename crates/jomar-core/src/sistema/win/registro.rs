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

/// Clave abierta para leer de ella varios valores sin reabrirla cada vez.
pub struct Clave(RegKey);

/// Abre una clave; `None` si no existe o no es legible.
pub fn abrir_clave(raiz: Raiz, ruta: &str) -> Option<Clave> {
    abrir_en(raiz, ruta).map(Clave)
}

impl Clave {
    /// Valor de texto sin espacios sobrantes; `None` si no existe, no es
    /// de texto o está vacío.
    pub fn texto(&self, valor: &str) -> Option<String> {
        let texto: String = self.0.get_value(valor).ok()?;
        let texto = texto.trim();
        (!texto.is_empty()).then(|| texto.to_owned())
    }

    pub fn dword(&self, valor: &str) -> Option<u32> {
        self.0.get_value(valor).ok()
    }

    /// Bytes de un valor, sea cual sea su tipo.
    pub fn bruto(&self, valor: &str) -> Option<Vec<u8>> {
        Some(self.0.get_raw_value(valor).ok()?.bytes.into_owned())
    }

    /// Nombres de los valores de la clave.
    pub fn valores(&self) -> Vec<String> {
        self.0
            .enum_values()
            .filter_map(Result::ok)
            .map(|(nombre, _)| nombre)
            .collect()
    }

    /// Nombres de las subclaves.
    pub fn subclaves(&self) -> Vec<String> {
        self.0.enum_keys().filter_map(Result::ok).collect()
    }

    pub fn subclave(&self, nombre: &str) -> Option<Clave> {
        self.0
            .open_subkey_with_flags(nombre, KEY_READ)
            .ok()
            .map(Clave)
    }
}

/// Valor DWORD de una clave de HKLM; `None` si no existe o no es legible.
pub fn dword(ruta: &str, valor: &str) -> Option<u32> {
    abrir(ruta)?.get_value(valor).ok()
}

/// Valor de texto de una clave, sin espacios sobrantes; `None` si no
/// existe, no es de texto o está vacío.
pub fn texto_en(raiz: Raiz, ruta: &str, valor: &str) -> Option<String> {
    abrir_clave(raiz, ruta)?.texto(valor)
}

/// Nombres de las subclaves; vacío si la clave no existe o no es legible.
pub fn subclaves(raiz: Raiz, ruta: &str) -> Vec<String> {
    abrir_clave(raiz, ruta)
        .map(|clave| clave.subclaves())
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
    fn una_clave_abierta_da_sus_valores_y_subclaves() {
        let clave = abrir_clave(Raiz::Maquina, r"SOFTWARE\Microsoft\Windows NT").expect("clave");
        assert!(clave.subclaves().iter().any(|c| c == "CurrentVersion"));
        let version = clave.subclave("CurrentVersion").expect("subclave");
        assert!(version.texto("CurrentBuild").is_some());
        assert!(version.dword("CurrentMajorVersionNumber").is_some());
        assert!(version.texto("ValorQueNoExiste").is_none());
        assert!(version.valores().iter().any(|v| v == "CurrentBuild"));
        assert!(version.bruto("CurrentBuild").is_some_and(|b| !b.is_empty()));
        assert!(version.bruto("ValorQueNoExiste").is_none());
        assert!(clave.subclave("NoExiste").is_none());
        assert!(abrir_clave(Raiz::Usuario, r"Software\Jomar\NoExiste").is_none());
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
