use jomar_core::format;
use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;

use crate::app::{App, Seccion};
use crate::ui::{piezas, tema};

pub fn dibujar(frame: &mut Frame, area: Rect, app: &mut App) {
    let Some(vivo) = &app.vivo else {
        piezas::cargando(frame, area);
        return;
    };
    let [volumenes, salud] =
        Layout::vertical([Constraint::Min(0), Constraint::Length(3)]).areas(area);

    let zona = piezas::dibujar_panel(frame, volumenes, "Volúmenes");
    let ancho_barra = (zona.width as usize)
        .saturating_sub(2 + 7 + 50)
        .clamp(10, 50);
    let mut lineas: Vec<Line> = Vec::new();
    for v in &vivo.volumenes {
        let mut rasgos = vec![
            if v.sistema_archivos.is_empty() {
                "sin formato".to_string()
            } else {
                v.sistema_archivos.clone()
            },
            if v.extraible { "extraíble" } else { "fijo" }.to_string(),
        ];
        if !v.tipo.is_empty() {
            rasgos.push(v.tipo.to_string());
        }
        lineas.push(Line::from(vec![
            Span::styled(format!("{:<5}", v.montaje), tema::negrita()),
            Span::raw(format!("{}  ", v.etiqueta)),
            Span::styled(rasgos.join(" · "), tema::tenue()),
        ]));
        if v.total == 0 {
            lineas.push(piezas::texto_tenue("  sin medio o sin acceso"));
        } else {
            lineas.push(piezas::medidor(
                "",
                1,
                format::porcentaje(v.usado(), v.total),
                ancho_barra,
                &format!(
                    "{} usados de {} · {} libres",
                    format::bytes(v.usado()),
                    format::bytes(v.total),
                    format::bytes(v.disponible)
                ),
            ));
        }
        lineas.push(Line::raw(""));
    }
    if vivo.volumenes.is_empty() {
        lineas.push(piezas::texto_tenue("No se ha encontrado ningún volumen."));
    }
    piezas::parrafo_desplazable(
        frame,
        zona,
        lineas,
        &mut app.desplazamiento[Seccion::Discos.indice()],
    );

    let zona = piezas::dibujar_panel(frame, salud, "Salud de los discos físicos");
    frame.render_widget(
        Paragraph::new(piezas::texto_tenue("Aún no disponible en esta versión.")),
        zona,
    );
}
