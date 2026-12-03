//! Sondas de jomar-diag: cada una recoge un bloque de datos en un hilo del
//! pool y lo deja en el almacén como una variante de [`Datos`].

pub mod conectividad;

use std::sync::Arc;

use jomar_core::probe::Probe;
use jomar_core::types::Conexion;

use crate::app::Seccion;
use crate::config::Config;

/// Identificadores de las sondas (clave en el almacén de resultados).
pub mod id {
    pub const CONECTIVIDAD: &str = "conectividad";
}

/// Datos que puede devolver una sonda.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Datos {
    Conectividad(Vec<Conexion>),
}

pub type Sonda = Arc<dyn Probe<Datos>>;

/// Todas las sondas de la herramienta, ya configuradas.
pub fn todas(config: &Config) -> Vec<Sonda> {
    vec![Arc::new(conectividad::Conectividad::new(
        &config.conectividad,
    ))]
}

/// Sondas que alimentan cada sección; son las que relanza la tecla `r`.
pub fn de_seccion(seccion: Seccion) -> &'static [&'static str] {
    match seccion {
        Seccion::Red => &[id::CONECTIVIDAD],
        _ => &[],
    }
}
