//! Colores y estilos. Solo se usan los 16 colores ANSI básicos: se ven
//! bien tanto en Windows Terminal como en la consola clásica (conhost) y
//! respetan el esquema de colores que tenga configurado el usuario.

use ratatui::style::{Color, Modifier, Style};

/// Color de acento de la herramienta.
pub const ACENTO: Color = Color::Cyan;

pub fn tenue() -> Style {
    Style::new().fg(Color::DarkGray)
}

pub fn acento() -> Style {
    Style::new().fg(ACENTO)
}

pub fn titulo() -> Style {
    Style::new().fg(ACENTO).add_modifier(Modifier::BOLD)
}

pub fn negrita() -> Style {
    Style::new().add_modifier(Modifier::BOLD)
}

/// Bloque con el nombre de la herramienta en la cabecera.
pub fn marca() -> Style {
    Style::new()
        .fg(Color::Black)
        .bg(ACENTO)
        .add_modifier(Modifier::BOLD)
}

/// Fila o elemento seleccionado en el panel que tiene el foco.
pub fn seleccion() -> Style {
    Style::new()
        .fg(Color::Black)
        .bg(ACENTO)
        .add_modifier(Modifier::BOLD)
}

/// Elemento seleccionado en un panel sin foco.
pub fn seleccion_inactiva() -> Style {
    Style::new().fg(ACENTO).add_modifier(Modifier::BOLD)
}

pub fn correcto() -> Style {
    Style::new().fg(Color::Green)
}

pub fn aviso() -> Style {
    Style::new().fg(Color::Yellow)
}

pub fn critico() -> Style {
    Style::new().fg(Color::Red).add_modifier(Modifier::BOLD)
}

/// Verde, amarillo o rojo según lo cargado que esté un recurso.
pub fn color_por_uso(porcentaje: f64) -> Color {
    if porcentaje >= 90.0 {
        Color::Red
    } else if porcentaje >= 75.0 {
        Color::Yellow
    } else {
        Color::Green
    }
}
