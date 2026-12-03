//! Contrato común de las sondas.

use crate::error::ErrorSonda;

/// Datos del entorno que una sonda puede necesitar para decidir qué hacer.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Contexto {
    /// La herramienta se ejecuta con un token elevado.
    pub admin: bool,
}

/// Una sonda recoge un bloque de datos del equipo.
///
/// `D` es el tipo de datos que maneja cada herramienta (normalmente un
/// `enum` con una variante por sonda). Las implementaciones reales viven en
/// módulos `#[cfg(windows)]`; al depender solo de este trait, la interfaz y
/// los informes se pueden probar con sondas simuladas en cualquier sistema.
///
/// `ejecutar` se llama desde un hilo del pool y puede tardar. No debe entrar
/// en pánico: cualquier problema se devuelve como [`ErrorSonda`].
pub trait Probe<D>: Send + Sync {
    /// Identificador estable; es la clave en el almacén de resultados.
    fn id(&self) -> &'static str;

    /// Si es `true` y no hay elevación, el pool ni siquiera la ejecuta y
    /// deja como resultado [`ErrorSonda::RequiereAdmin`].
    fn requiere_admin(&self) -> bool {
        false
    }

    fn ejecutar(&self, contexto: &Contexto) -> Result<D, ErrorSonda>;
}
