use jomar_core::format;
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::text::{Line, Span};

use crate::app::{App, Seccion};
use crate::ui::{piezas, tema};

/// MAC que devuelve sysinfo para las interfaces sin dirección física
/// (loopback, túneles).
const MAC_VACIA: &str = "00:00:00:00:00:00";

pub fn dibujar(frame: &mut Frame, area: Rect, app: &mut App) {
    let Some(vivo) = &app.vivo else {
        piezas::cargando(frame, area);
        return;
    };
    let zona = piezas::dibujar_panel(frame, area, "Interfaces");
    let mut lineas: Vec<Line> = Vec::new();
    for i in &vivo.interfaces {
        let mac = if i.mac == MAC_VACIA {
            "sin MAC".to_string()
        } else {
            i.mac.to_uppercase()
        };
        lineas.push(Line::from(vec![
            Span::styled(i.nombre.clone(), tema::negrita()),
            Span::styled(format!("  {mac}"), tema::tenue()),
        ]));
        let ips = if i.ips.is_empty() {
            "sin dirección".to_string()
        } else {
            i.ips.join(", ")
        };
        lineas.push(piezas::dato("  IP", ips));
        lineas.push(Line::from(vec![
            Span::styled(format!("{:<16} ", "  Tráfico"), tema::tenue()),
            Span::styled("↓ ", tema::correcto()),
            Span::raw(format!("{:<14}", format::velocidad(i.bajada_por_s))),
            Span::styled("↑ ", tema::aviso()),
            Span::raw(format!("{:<14}", format::velocidad(i.subida_por_s))),
            Span::styled(
                format!(
                    "total ↓ {} ↑ {}",
                    format::bytes(i.total_recibido),
                    format::bytes(i.total_enviado)
                ),
                tema::tenue(),
            ),
        ]));
        lineas.push(Line::raw(""));
    }
    if vivo.interfaces.is_empty() {
        lineas.push(piezas::texto_tenue(
            "No se ha encontrado ninguna interfaz de red.",
        ));
    }
    piezas::parrafo_desplazable(
        frame,
        zona,
        lineas,
        &mut app.desplazamiento[Seccion::Red.indice()],
    );
}
