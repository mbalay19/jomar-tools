use jomar_core::format;
use jomar_core::pool::Estado;
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::text::{Line, Span};

use crate::app::{App, Seccion};
use crate::live::Instantanea;
use crate::sondas::{Datos, id};
use crate::ui::{piezas, simbolos, tema};

/// MAC que devuelve sysinfo para las interfaces sin dirección física
/// (loopback, túneles).
const MAC_VACIA: &str = "00:00:00:00:00:00";

/// A partir de esta latencia la conexión se marca como lenta.
const LATENCIA_ALTA_MS: u64 = 200;

pub fn dibujar(frame: &mut Frame, area: Rect, app: &mut App) {
    let Some(vivo) = &app.vivo else {
        piezas::cargando(frame, area);
        return;
    };
    // Toda la sección es una única lista desplazable: en un portátil con
    // varias interfaces no cabría en paneles de alto fijo.
    let mut lineas = vec![piezas::apartado("Interfaces", area.width)];
    lineas_interfaces(vivo, &mut lineas);
    lineas.push(piezas::apartado("Conectividad (TCP)", area.width));
    lineas_conectividad(&app.sonda(id::CONECTIVIDAD), &mut lineas);
    piezas::parrafo_desplazable(
        frame,
        area,
        lineas,
        &mut app.desplazamiento[Seccion::Red.indice()],
    );
}

fn lineas_interfaces(vivo: &Instantanea, lineas: &mut Vec<Line<'static>>) {
    let s = simbolos::actual();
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
            Span::styled(format!("{} ", s.abajo), tema::correcto()),
            Span::raw(format!("{:<14}", format::velocidad(i.bajada_por_s))),
            Span::styled(format!("{} ", s.arriba), tema::aviso()),
            Span::raw(format!("{:<14}", format::velocidad(i.subida_por_s))),
            Span::styled(
                format!(
                    "total {} {} {} {}",
                    s.abajo,
                    format::bytes(i.total_recibido),
                    s.arriba,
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
        lineas.push(Line::raw(""));
    }
}

fn lineas_conectividad(estado: &Estado<Datos>, lineas: &mut Vec<Line<'static>>) {
    let s = simbolos::actual();
    if let Some(linea) = piezas::sin_datos(estado) {
        lineas.push(linea);
        return;
    }
    let Estado::Lista { datos, .. } = estado else {
        return;
    };
    let Datos::Conectividad(conexiones) = datos.as_ref() else {
        return;
    };
    let ancho = conexiones
        .iter()
        .map(|c| c.host.chars().count() + 6)
        .max()
        .unwrap_or(0);
    for c in conexiones {
        let destino = format!("{}:{}", c.host, c.puerto);
        let (marca, detalle) = match (c.latencia_ms, &c.error) {
            (Some(ms), _) => {
                let estilo = if ms >= LATENCIA_ALTA_MS {
                    tema::aviso()
                } else {
                    tema::correcto()
                };
                (
                    Span::styled(format!("{} ", s.bien), tema::correcto()),
                    Span::styled(format!("{ms} ms"), estilo),
                )
            }
            (None, motivo) => (
                Span::styled(format!("{} ", s.mal), tema::critico()),
                Span::styled(
                    motivo.clone().unwrap_or_else(|| "sin respuesta".into()),
                    tema::critico(),
                ),
            ),
        };
        lineas.push(Line::from(vec![
            marca,
            Span::raw(format!("{destino:<ancho$}  ")),
            detalle,
        ]));
    }
}
