use jomar_core::sistema::decodificar;
use jomar_core::types::{Evento, NivelEvento};
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::text::{Line, Span};

use crate::app::{App, Seccion};
use crate::sondas::{Datos, id};
use crate::ui::{piezas, simbolos, tema};

/// Líneas que ocupa como mucho el mensaje de cada evento.
const LINEAS_MENSAJE: usize = 2;
/// Prefijo común de los orígenes de Windows: se quita para que quepa más.
const PREFIJO_WINDOWS: &str = "Microsoft-Windows-";

pub fn dibujar(frame: &mut Frame, area: Rect, app: &mut App) {
    let ancho = area.width;
    let util = (ancho as usize).saturating_sub(4);
    let mut lineas = Vec::new();

    lineas.push(piezas::apartado(
        "Apagados inesperados y pantallazos azules (30 días)",
        ancho,
    ));
    if let Some(Datos::Eventos(lista)) =
        piezas::datos_o_motivo(&app.sonda(id::APAGADOS), &mut lineas).as_deref()
    {
        apagados(lista, util, &mut lineas);
    }
    lineas.push(Line::raw(""));

    for (titulo, sonda) in [
        ("Errores del sistema (24 h)", id::EVENTOS_SISTEMA),
        ("Errores de aplicaciones (24 h)", id::EVENTOS_APLICACION),
    ] {
        lineas.push(piezas::apartado(titulo, ancho));
        if let Some(Datos::Eventos(lista)) =
            piezas::datos_o_motivo(&app.sonda(sonda), &mut lineas).as_deref()
        {
            errores(lista, util, &mut lineas);
        }
        lineas.push(Line::raw(""));
    }

    piezas::parrafo_desplazable(
        frame,
        area,
        lineas,
        &mut app.desplazamiento[Seccion::Eventos.indice()],
    );
}

fn origen(e: &Evento) -> String {
    let proveedor = e
        .proveedor
        .strip_prefix(PREFIJO_WINDOWS)
        .unwrap_or(&e.proveedor);
    format!("{proveedor} {}", e.id)
}

fn lineas_mensaje(mensaje: &str, ancho: usize, lineas: &mut Vec<Line<'static>>) {
    if mensaje.is_empty() {
        lineas.push(piezas::texto_tenue(
            "    (Windows no tiene la descripción de este evento)",
        ));
        return;
    }
    for linea in piezas::partir(mensaje, ancho, LINEAS_MENSAJE) {
        lineas.push(piezas::texto_tenue(format!("    {linea}")));
    }
}

fn apagados(lista: &[Evento], ancho: usize, lineas: &mut Vec<Line<'static>>) {
    let s = simbolos::actual();
    if lista.is_empty() {
        lineas.push(Line::from(Span::styled(
            format!("{} Ninguno en los últimos 30 días.", s.bien),
            tema::correcto(),
        )));
        return;
    }
    for e in lista {
        lineas.push(Line::from(vec![
            Span::styled(format!("{} ", s.mal), tema::critico()),
            Span::raw(format!("{}  ", piezas::fecha_local(e.fecha))),
            Span::styled(decodificar::descripcion_apagado(e.id), tema::negrita()),
            Span::styled(format!("  ({})", origen(e)), tema::tenue()),
        ]));
        // El mensaje solo aporta en los pantallazos (trae el código de error).
        if e.id == 1001 {
            lineas_mensaje(&e.mensaje, ancho, lineas);
        }
    }
}

fn errores(lista: &[Evento], ancho: usize, lineas: &mut Vec<Line<'static>>) {
    let s = simbolos::actual();
    if lista.is_empty() {
        lineas.push(Line::from(Span::styled(
            format!("{} Sin errores en las últimas 24 horas.", s.bien),
            tema::correcto(),
        )));
        return;
    }
    for e in lista {
        let (marca, estilo) = match e.nivel {
            NivelEvento::Critico => (s.mal, tema::critico()),
            _ => (s.alerta_aviso, tema::aviso()),
        };
        let veces = if e.veces == 1 {
            "1 vez".to_owned()
        } else {
            format!("{} veces", e.veces)
        };
        lineas.push(Line::from(vec![
            Span::styled(format!("{marca} {:<8}", e.nivel.texto()), estilo),
            Span::styled(origen(e), tema::negrita()),
            Span::styled(
                format!("  {veces} · último: {}", piezas::fecha_local(e.fecha)),
                tema::tenue(),
            ),
        ]));
        lineas_mensaje(&e.mensaje, ancho, lineas);
    }
}
