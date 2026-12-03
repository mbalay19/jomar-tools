//! Librería compartida de las herramientas internas de Jomar.
//!
//! Aquí vive todo lo que no depende de una herramienta concreta: formato de
//! cifras, cálculo de alertas, sondas y su pool de ejecución, lanzamiento de
//! procesos externos, codificaciones y carga de configuración.

pub mod alerts;
pub mod config;
pub mod encoding;
pub mod error;
pub mod exec;
pub mod format;
pub mod pool;
pub mod probe;
pub mod types;
