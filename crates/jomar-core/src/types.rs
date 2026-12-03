//! Tipos de datos comunes que producen las sondas. Son serializables para
//! que el informe JSON sirva de base a un inventario.

use serde::{Deserialize, Serialize};

/// Resultado de una prueba de conexión TCP contra un servicio.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Conexion {
    pub host: String,
    pub puerto: u16,
    /// Tiempo del saludo TCP, sin contar la resolución DNS.
    pub latencia_ms: Option<u64>,
    /// Motivo del fallo, si no se pudo conectar.
    pub error: Option<String>,
}

impl Conexion {
    pub fn correcta(&self) -> bool {
        self.latencia_ms.is_some()
    }
}
