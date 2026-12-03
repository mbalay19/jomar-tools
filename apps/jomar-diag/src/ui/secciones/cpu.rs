use jomar_core::format;
use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::text::Line;
use ratatui::widgets::Paragraph;

use crate::app::{App, Seccion};
use crate::ui::piezas;

/// A partir de este ancho las barras por núcleo van en dos columnas.
const ANCHO_DOS_COLUMNAS: u16 = 90;

pub fn dibujar(frame: &mut Frame, area: Rect, app: &mut App) {
    let Some(vivo) = &app.vivo else {
        piezas::cargando(frame, area);
        return;
    };
    let cpu = &vivo.cpu;
    let [datos, grafica, nucleos] = Layout::vertical([
        Constraint::Length(5),
        Constraint::Length(6),
        Constraint::Min(0),
    ])
    .areas(area);

    let zona = piezas::dibujar_panel(frame, datos, "Procesador");
    let nucleos_texto = match cpu.nucleos_fisicos {
        Some(fisicos) => format!("{fisicos} núcleos, {} hilos", cpu.por_nucleo.len()),
        None => format!("{} hilos", cpu.por_nucleo.len()),
    };
    frame.render_widget(
        Paragraph::new(vec![
            piezas::dato("Modelo", cpu.modelo.clone()),
            piezas::dato("Núcleos", nucleos_texto),
            piezas::dato("Frecuencia", format::frecuencia_mhz(cpu.frecuencia_mhz)),
            piezas::dato("Uso global", format!("{:.0} %", cpu.uso)),
        ]),
        zona,
    );

    let zona = piezas::dibujar_panel(frame, grafica, "Historial de uso (2 min)");
    piezas::historial(frame, zona, app.hist_cpu.iter());

    let zona = piezas::dibujar_panel(frame, nucleos, "Uso por hilo");
    let columnas = if zona.width >= ANCHO_DOS_COLUMNAS {
        2
    } else {
        1
    };
    let ancho_columna = zona.width as usize / columnas;
    let ancho_barra = ancho_columna.saturating_sub(4 + 1 + 7 + 2).clamp(8, 50);
    let barras: Vec<Line> = cpu
        .por_nucleo
        .iter()
        .enumerate()
        .map(|(i, uso)| piezas::medidor(&format!("{i:>3}"), 4, f64::from(*uso), ancho_barra, ""))
        .collect();
    // En dos columnas se reparte por filas: 0 y 1 en la primera, 2 y 3 en
    // la segunda… Cada medidor ocupa un ancho fijo, así que basta con
    // concatenar los tramos.
    let lineas: Vec<Line> = barras
        .chunks(columnas)
        .map(|fila| {
            Line::from(
                fila.iter()
                    .flat_map(|linea| linea.spans.iter().cloned())
                    .collect::<Vec<_>>(),
            )
        })
        .collect();
    piezas::parrafo_desplazable(
        frame,
        zona,
        lineas,
        &mut app.desplazamiento[Seccion::Cpu.indice()],
    );
}
