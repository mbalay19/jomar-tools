//! Errores tipados de las sondas.

use thiserror::Error;

/// Motivo por el que una sonda no ha devuelto datos.
///
/// La interfaz distingue los casos: «requiere administrador» y «no
/// disponible» son situaciones normales que se muestran con un texto
/// neutro; solo [`ErrorSonda::Fallo`], [`ErrorSonda::TiempoAgotado`] y
/// [`ErrorSonda::Panico`] son errores de verdad.
#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum ErrorSonda {
    /// La sonda necesita un token elevado y la herramienta no lo tiene.
    #[error("requiere administrador")]
    RequiereAdmin,
    /// El dato no existe en este equipo (sin Wi-Fi, sin dominio, edición
    /// de Windows sin esa característica…). El texto lo explica.
    #[error("{0}")]
    NoDisponible(String),
    #[error("tiempo de espera agotado")]
    TiempoAgotado,
    #[error("{0}")]
    Fallo(String),
    /// La sonda ha entrado en pánico. Solo se puede capturar en
    /// compilaciones con desenrollado de pila (debug y tests).
    #[error("fallo interno de la sonda: {0}")]
    Panico(String),
}

impl ErrorSonda {
    /// `true` si es una situación esperada y no un fallo.
    pub fn es_esperado(&self) -> bool {
        matches!(self, Self::RequiereAdmin | Self::NoDisponible(_))
    }
}
