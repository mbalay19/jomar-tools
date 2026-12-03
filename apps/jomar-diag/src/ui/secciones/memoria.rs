use jomar_core::format;
use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;

use crate::app::{App, OrdenProcesos, Seccion, filtrar_y_ordenar};
use crate::ui::{piezas, tema};

/// Procesos que se listan como mayores consumidores de memoria.
const TOP_PROCESOS: usize = 30;

pub fn dibujar(frame: &mut Frame, area: Rect, app: &mut App) {
    let Some(vivo) = &app.vivo else {
        piezas::cargando(frame, area);
        return;
    };
    let m = &vivo.memoria;
    let [ram, paginacion, procesos] = Layout::vertical([
        Constraint::Length(6),
        Constraint::Length(6),
        Constraint::Min(0),
    ])
    .areas(area);
    let ancho_barra = (area.width as usize)
        .saturating_sub(12 + 7 + 44)
        .clamp(8, 50);

    let bloque = |frame: &mut Frame, zona: Rect, titulo, usada, total, historial| {
        let interior = piezas::dibujar_panel(frame, zona, titulo);
        let [medidor, grafica] =
            Layout::vertical([Constraint::Length(2), Constraint::Min(0)]).areas(interior);
        let detalle = if total == 0 {
            "no configurada".to_string()
        } else {
            format!(
                "{} usados de {} · {} libres",
                format::bytes(usada),
                format::bytes(total),
                format::bytes(total.saturating_sub(usada))
            )
        };
        frame.render_widget(
            Paragraph::new(piezas::medidor(
                "En uso",
                10,
                format::porcentaje(usada, total),
                ancho_barra,
                &detalle,
            )),
            medidor,
        );
        piezas::historial(frame, grafica, historial);
    };
    bloque(
        frame,
        ram,
        "Memoria RAM",
        m.usada,
        m.total,
        app.hist_ram.iter(),
    );
    bloque(
        frame,
        paginacion,
        "Paginación",
        m.swap_usada,
        m.swap_total,
        app.hist_swap.iter(),
    );

    let zona = piezas::dibujar_panel(frame, procesos, "Procesos que más memoria usan");
    let ancho_nombre = (zona.width as usize)
        .saturating_sub(10 + 12 + 8)
        .clamp(8, 48);
    let lineas: Vec<Line> = filtrar_y_ordenar(&vivo.procesos, "", OrdenProcesos::Memoria, true)
        .into_iter()
        .take(TOP_PROCESOS)
        .map(|p| {
            let nombre: String = p.nombre.chars().take(ancho_nombre).collect();
            Line::from(vec![
                Span::styled(format!("{:>8}  ", p.pid), tema::tenue()),
                Span::raw(format!("{nombre:<ancho_nombre$}")),
                Span::raw(format!("{:>12}", format::bytes(p.memoria))),
                Span::styled(
                    format!(
                        "{:>6} %",
                        format::decimal(format::porcentaje(p.memoria, m.total), 1)
                    ),
                    tema::tenue(),
                ),
            ])
        })
        .collect();
    piezas::parrafo_desplazable(
        frame,
        zona,
        lineas,
        &mut app.desplazamiento[Seccion::Memoria.indice()],
    );
}
