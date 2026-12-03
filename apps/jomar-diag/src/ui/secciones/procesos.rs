use jomar_core::format;
use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::Style;
use ratatui::text::{Line, Span};
use ratatui::widgets::{Cell, Paragraph, Row, Table};

use crate::app::{App, Foco, OrdenProcesos, filtrar_y_ordenar};
use crate::ui::{piezas, simbolos, tema};

pub fn dibujar(frame: &mut Frame, area: Rect, app: &mut App) {
    let Some(vivo) = &app.vivo else {
        piezas::cargando(frame, area);
        return;
    };
    let vista = &mut app.procesos;
    let visibles = filtrar_y_ordenar(
        &vivo.procesos,
        &vista.filtro,
        vista.orden,
        vista.descendente,
    );
    let [filtro, tabla, detalle] = Layout::vertical([
        Constraint::Length(1),
        Constraint::Min(3),
        Constraint::Length(5),
    ])
    .areas(area);

    // Línea de filtro y recuento.
    let texto_filtro = if vista.editando_filtro {
        vec![
            Span::styled("Filtro: ", tema::titulo()),
            Span::raw(vista.filtro.clone()),
            Span::styled(simbolos::actual().cursor, tema::acento()),
        ]
    } else if vista.filtro.is_empty() {
        vec![Span::styled("Pulsa / para filtrar", tema::tenue())]
    } else {
        vec![
            Span::styled("Filtro: ", tema::tenue()),
            Span::raw(vista.filtro.clone()),
        ]
    };
    let recuento = format!("{} de {} procesos", visibles.len(), vivo.procesos.len());
    let [zona_filtro, zona_recuento] = Layout::horizontal([
        Constraint::Min(0),
        Constraint::Length(recuento.chars().count() as u16),
    ])
    .areas(filtro);
    frame.render_widget(Paragraph::new(Line::from(texto_filtro)), zona_filtro);
    frame.render_widget(
        Paragraph::new(Span::styled(recuento, tema::tenue())),
        zona_recuento,
    );

    // Tabla. La flecha de la cabecera indica la columna y el sentido.
    let cabecera = |texto: &str, orden: OrdenProcesos| {
        if vista.orden == orden {
            let s = simbolos::actual();
            let flecha = if vista.descendente {
                s.orden_descendente
            } else {
                s.orden_ascendente
            };
            Cell::from(Span::styled(format!("{texto} {flecha}"), tema::titulo()))
        } else {
            Cell::from(Span::styled(texto.to_string(), tema::tenue()))
        }
    };
    let fila_cabecera = Row::new([
        cabecera("PID", OrdenProcesos::Pid),
        cabecera("Nombre", OrdenProcesos::Nombre),
        cabecera("CPU %", OrdenProcesos::Cpu),
        cabecera("Memoria", OrdenProcesos::Memoria),
        Cell::from(Span::styled("Usuario", tema::tenue())),
    ]);
    let filas = visibles.iter().map(|p| {
        Row::new([
            Cell::from(p.pid.to_string()),
            Cell::from(p.nombre.clone()),
            Cell::from(Span::styled(
                format!("{:>5}", format::decimal(f64::from(p.cpu), 1)),
                Style::new().fg(tema::color_por_uso(f64::from(p.cpu))),
            )),
            Cell::from(format!("{:>9}", format::bytes(p.memoria))),
            Cell::from(Span::styled(
                p.usuario
                    .clone()
                    .unwrap_or_else(|| simbolos::actual().raya.into()),
                tema::tenue(),
            )),
        ])
    });
    let widget = Table::new(
        filas,
        [
            Constraint::Length(7),
            Constraint::Min(16),
            Constraint::Length(7),
            Constraint::Length(10),
            Constraint::Length(18),
        ],
    )
    .header(fila_cabecera)
    .column_spacing(2)
    .row_highlight_style(if app.foco == Foco::Contenido {
        tema::seleccion()
    } else {
        tema::seleccion_inactiva()
    });
    vista.pagina = tabla.height.saturating_sub(1).max(1) as usize;
    let indice = vista.indice.min(visibles.len().saturating_sub(1));
    vista.tabla.select((!visibles.is_empty()).then_some(indice));
    frame.render_stateful_widget(widget, tabla, &mut vista.tabla);

    // Detalle del proceso seleccionado.
    let zona = piezas::dibujar_panel(frame, detalle, "Detalle");
    let lineas = match visibles.get(indice) {
        Some(p) => vec![
            piezas::dato(
                "Ruta",
                p.ruta.clone().unwrap_or_else(|| {
                    "no accesible (proceso del sistema o de otro usuario)".into()
                }),
            ),
            piezas::dato(
                "Usuario",
                p.usuario.clone().unwrap_or_else(|| "no accesible".into()),
            ),
            piezas::dato(
                "En ejecución",
                p.segundos_activo
                    .map_or_else(|| "no accesible".into(), format::duracion),
            ),
            piezas::dato("PID", p.pid.to_string()),
        ],
        None => vec![piezas::texto_tenue(
            "Ningún proceso coincide con el filtro.",
        )],
    };
    frame.render_widget(Paragraph::new(lineas), zona);
}
