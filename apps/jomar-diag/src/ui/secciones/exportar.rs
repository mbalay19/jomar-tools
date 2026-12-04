use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::text::{Line, Span};

use crate::app::{App, Exportacion, Seccion};
use crate::ui::{piezas, simbolos, tema};

/// Ancho de la barra de progreso de las sondas.
const ANCHO_BARRA: usize = 40;

pub fn dibujar(frame: &mut Frame, area: Rect, app: &mut App) {
    let ancho = area.width;
    let util = (ancho as usize).saturating_sub(2);
    let mut lineas = vec![piezas::apartado("Informe del equipo", ancho)];
    lineas.push(Line::raw(
        "Guarda todo lo que recoge la herramienta en dos ficheros con el mismo nombre:",
    ));
    lineas.push(Line::raw(
        "un .txt para leerlo y un .json para consolidar el inventario.",
    ));
    lineas.push(Line::raw(""));
    match app.destinos.as_slice() {
        [] => lineas.push(Line::from(Span::styled(
            "No hay ninguna carpeta donde guardar el informe.",
            tema::critico(),
        ))),
        [principal, resto @ ..] => {
            lineas.push(piezas::dato(
                "Carpeta",
                piezas::recortar(&principal.display().to_string(), util.saturating_sub(17)),
            ));
            if let Some(alternativa) = resto.first() {
                lineas.push(piezas::dato(
                    "Si no se puede",
                    piezas::recortar(&alternativa.display().to_string(), util.saturating_sub(17)),
                ));
            }
        }
    }
    lineas.push(Line::raw(""));
    lineas.push(Line::from(vec![
        Span::styled("Enter", tema::titulo()),
        Span::raw(" o "),
        Span::styled("e", tema::titulo()),
        Span::raw("  generar el informe      "),
        Span::styled("o", tema::titulo()),
        Span::raw("  abrir su carpeta en el Explorador"),
    ]));
    lineas.push(Line::raw(""));

    lineas.push(piezas::apartado("Estado", ancho));
    estado(app, util, &mut lineas);

    piezas::parrafo_desplazable(
        frame,
        area,
        lineas,
        &mut app.desplazamiento[Seccion::Exportar.indice()],
    );
}

fn linea_progreso(app: &App, lineas: &mut Vec<Line<'static>>) {
    let progreso = app.progreso_sondas();
    let barra = simbolos::actual().barra;
    let llenas = (progreso.terminadas * ANCHO_BARRA)
        .checked_div(progreso.total)
        .unwrap_or(ANCHO_BARRA)
        .min(ANCHO_BARRA);
    lineas.push(Line::from(vec![
        Span::styled(barra.repeat(llenas), tema::acento()),
        Span::styled(barra.repeat(ANCHO_BARRA - llenas), tema::tenue()),
        Span::raw(format!(
            "  {} de {} sondas",
            progreso.terminadas, progreso.total
        )),
    ]));
    if !progreso.en_curso.is_empty() {
        lineas.push(Line::from(vec![
            Span::styled("En curso: ", tema::tenue()),
            Span::raw(progreso.en_curso.join(", ")),
        ]));
    }
}

fn estado(app: &App, ancho: usize, lineas: &mut Vec<Line<'static>>) {
    let s = simbolos::actual();
    match &app.exportacion {
        Exportacion::Inactiva => {
            lineas.push(piezas::texto_tenue(
                "Todavía no se ha generado ningún informe en esta sesión.",
            ));
            linea_progreso(app, lineas);
        }
        Exportacion::Recogiendo => {
            lineas.push(Line::from(Span::styled(
                format!("Recogiendo los datos que faltan{}", s.elipsis),
                tema::acento(),
            )));
            linea_progreso(app, lineas);
        }
        Exportacion::Escribiendo => {
            lineas.push(Line::from(Span::styled(
                format!("Escribiendo el informe{}", s.elipsis),
                tema::acento(),
            )));
            linea_progreso(app, lineas);
        }
        Exportacion::Hecha(hecho) => {
            lineas.push(Line::from(Span::styled(
                format!("{} Informe guardado", s.bien),
                tema::correcto(),
            )));
            for fichero in &hecho.escrito.ficheros {
                lineas.push(Line::raw(format!(
                    "  {}",
                    piezas::recortar(&fichero.display().to_string(), ancho.saturating_sub(2))
                )));
            }
            if let Some(motivo) = &hecho.escrito.motivo_alternativa {
                lineas.push(Line::raw(""));
                lineas.push(Line::from(Span::styled(
                    format!(
                        "{} No se pudo guardar en la carpeta prevista; se ha usado la alternativa.",
                        s.alerta_aviso
                    ),
                    tema::aviso(),
                )));
                for linea in piezas::partir(motivo, ancho.saturating_sub(2), 3) {
                    lineas.push(piezas::texto_tenue(format!("  {linea}")));
                }
            }
            if hecho.sondas_con_error > 0 {
                lineas.push(Line::from(Span::styled(
                    format!(
                        "{} {} sonda(s) terminaron con error: se detallan al final del informe.",
                        s.alerta_aviso, hecho.sondas_con_error
                    ),
                    tema::aviso(),
                )));
            }
            if !app.admin {
                lineas.push(piezas::texto_tenue(
                    "Generado sin administrador: el informe indica qué secciones están incompletas.",
                ));
            }
            lineas.push(Line::raw(""));
            lineas.push(Line::from(vec![
                Span::raw("Pulsa "),
                Span::styled("o", tema::titulo()),
                Span::raw(" para abrir la carpeta, o "),
                Span::styled("e", tema::titulo()),
                Span::raw(" para generar otro informe."),
            ]));
        }
        Exportacion::Fallida(motivo) => {
            lineas.push(Line::from(Span::styled(
                format!("{} No se ha podido guardar el informe", s.mal),
                tema::critico(),
            )));
            for linea in piezas::partir(motivo, ancho.saturating_sub(2), 4) {
                lineas.push(Line::raw(format!("  {linea}")));
            }
        }
    }
}
