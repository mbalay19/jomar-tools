use jomar_core::types::{ProgramaInicio, ServicioDetenido, TareaProgramada};
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::text::{Line, Span};

use crate::app::{App, Seccion};
use crate::sondas::{Datos, id};
use crate::ui::{piezas, simbolos, tema};

pub fn dibujar(frame: &mut Frame, area: Rect, app: &mut App) {
    let ancho = area.width;
    let util = (ancho as usize).saturating_sub(2);
    let mut lineas = Vec::new();

    lineas.push(piezas::apartado("Servicios automáticos detenidos", ancho));
    if let Some(Datos::Servicios(lista)) =
        piezas::datos_o_motivo(&app.sonda(id::SERVICIOS), &mut lineas).as_deref()
    {
        servicios(lista, &mut lineas);
    }
    lineas.push(Line::raw(""));

    lineas.push(piezas::apartado("Programas de inicio", ancho));
    if let Some(Datos::Inicio(lista)) =
        piezas::datos_o_motivo(&app.sonda(id::INICIO), &mut lineas).as_deref()
    {
        inicio(lista, util, &mut lineas);
    }
    lineas.push(Line::raw(""));

    lineas.push(piezas::apartado(
        "Tareas programadas que no son de Windows",
        ancho,
    ));
    if let Some(Datos::Tareas(lista)) =
        piezas::datos_o_motivo(&app.sonda(id::TAREAS), &mut lineas).as_deref()
    {
        tareas(lista, util, &mut lineas);
    }

    piezas::parrafo_desplazable(
        frame,
        area,
        lineas,
        &mut app.desplazamiento[Seccion::Servicios.indice()],
    );
}

/// Por qué un servicio automático está detenido sin que sea un problema.
fn motivo_normal(s: &ServicioDetenido) -> &'static str {
    if s.por_desencadenador {
        "arranca bajo demanda"
    } else if s.retardado {
        "inicio retardado"
    } else {
        "terminó sin error"
    }
}

/// Nombre interno entre paréntesis, salvo que la descripción ya lo lleve
/// (algunos servicios se llaman «Algo (algo)»).
fn nombre_interno(s: &ServicioDetenido) -> String {
    if s.descripcion.contains(&format!("({})", s.nombre)) || s.descripcion == s.nombre {
        String::new()
    } else {
        format!(" ({})", s.nombre)
    }
}

fn servicios(lista: &[ServicioDetenido], lineas: &mut Vec<Line<'static>>) {
    let s = simbolos::actual();
    if lista.is_empty() {
        lineas.push(Line::from(Span::styled(
            format!(
                "{} Todos los servicios automáticos están en marcha.",
                s.bien
            ),
            tema::correcto(),
        )));
        return;
    }
    let fallidos = lista.iter().filter(|x| x.ha_fallado()).count();
    let resumen = if fallidos == 0 {
        Span::styled(
            format!(
                "{} Ninguno ha fallado: los {} detenidos lo están por diseño.",
                s.bien,
                lista.len()
            ),
            tema::correcto(),
        )
    } else {
        Span::styled(
            format!(
                "{} {fallidos} servicio(s) terminaron con error; {} detenidos por diseño.",
                s.alerta_aviso,
                lista.len() - fallidos
            ),
            tema::aviso(),
        )
    };
    lineas.push(Line::from(resumen));
    for servicio in lista {
        if servicio.ha_fallado() {
            lineas.push(Line::from(vec![
                Span::styled(format!("{} ", s.mal), tema::critico()),
                Span::styled(servicio.descripcion.clone(), tema::negrita()),
                Span::styled(nombre_interno(servicio), tema::tenue()),
                Span::styled(
                    format!(
                        "  {} · terminó con el código {}",
                        servicio.estado, servicio.codigo_salida
                    ),
                    tema::critico(),
                ),
            ]));
        } else {
            lineas.push(Line::from(vec![
                Span::raw(format!("  {}", servicio.descripcion)),
                Span::styled(
                    format!(
                        "{}  {} · {}",
                        nombre_interno(servicio),
                        servicio.estado,
                        motivo_normal(servicio)
                    ),
                    tema::tenue(),
                ),
            ]));
        }
    }
}

fn inicio(lista: &[ProgramaInicio], ancho: usize, lineas: &mut Vec<Line<'static>>) {
    if lista.is_empty() {
        lineas.push(piezas::texto_tenue(
            "Ningún programa arranca con la sesión.",
        ));
        return;
    }
    for p in lista {
        let nombre = if p.nombre.is_empty() {
            "(sin nombre)"
        } else {
            &p.nombre
        };
        let mut tramos = vec![
            Span::styled(
                nombre.to_owned(),
                if p.desactivado {
                    tema::tenue()
                } else {
                    tema::negrita()
                },
            ),
            Span::styled(format!("  {}", p.origen), tema::tenue()),
        ];
        if p.desactivado {
            tramos.push(Span::styled("  desactivado", tema::aviso()));
        }
        lineas.push(Line::from(tramos));
        if !p.comando.is_empty() {
            lineas.push(piezas::texto_tenue(format!(
                "  {}",
                piezas::recortar(&p.comando, ancho)
            )));
        }
    }
}

fn tareas(lista: &[TareaProgramada], ancho: usize, lineas: &mut Vec<Line<'static>>) {
    if lista.is_empty() {
        lineas.push(piezas::texto_tenue(
            "No hay tareas programadas ajenas a Windows.",
        ));
        return;
    }
    for t in lista {
        let estilo = match t.estado.as_str() {
            "desactivada" => tema::tenue(),
            "en ejecución" => tema::correcto(),
            _ => ratatui::style::Style::new(),
        };
        let mut tramos = vec![
            Span::styled(t.ruta.clone(), tema::tenue()),
            Span::styled(t.nombre.clone(), tema::negrita()),
            Span::raw("  "),
            Span::styled(t.estado.clone(), estilo),
        ];
        if !t.autor.is_empty() {
            tramos.push(Span::styled(format!("  autor: {}", t.autor), tema::tenue()));
        }
        lineas.push(Line::from(tramos));
        if !t.accion.is_empty() {
            lineas.push(piezas::texto_tenue(format!(
                "  {}",
                piezas::recortar(&t.accion, ancho)
            )));
        }
    }
}
