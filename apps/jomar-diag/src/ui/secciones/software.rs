use jomar_core::types::{Activacion, EstadoLicencia, Office, Programa, Windows};
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::text::{Line, Span};

use crate::app::{App, Seccion};
use crate::sondas::{Datos, id};
use crate::ui::{piezas, simbolos, tema};

/// Anchos de las columnas fijas de la tabla de programas.
const ANCHO_VERSION: usize = 18;
const ANCHO_EDITOR: usize = 26;
const ANCHO_FECHA: usize = 10;
const ANCHO_ORIGEN: usize = 7;
/// Ancho mínimo de la columna del nombre, que se queda con lo que sobre.
const ANCHO_NOMBRE_MINIMO: usize = 20;

/// Invitación a buscar. El informe de texto la quita: en un fichero no
/// hay nada que pulsar.
pub const INVITACION_BUSCAR: &str = "Pulsa / para buscar";

pub fn dibujar(frame: &mut Frame, area: Rect, app: &mut App) {
    let ancho = area.width;
    let mut lineas = Vec::new();
    // Al buscar, la lista de programas ocupa toda la sección: así los
    // resultados quedan a la vista sin tener que desplazarse.
    let buscando = app.software.editando_filtro || !app.software.filtro.trim().is_empty();
    if !buscando {
        lineas.push(piezas::apartado("Windows", ancho));
        if let Some(Datos::Windows(w)) =
            piezas::datos_o_motivo(&app.sonda(id::WINDOWS), &mut lineas).as_deref()
        {
            windows(w, &mut lineas);
        }
        lineas.push(linea_activacion(app));
        lineas.push(Line::raw(""));

        lineas.push(piezas::apartado("Microsoft 365", ancho));
        if let Some(Datos::Office(o)) =
            piezas::datos_o_motivo(&app.sonda(id::OFFICE), &mut lineas).as_deref()
        {
            office(o.as_ref(), &mut lineas);
        }
        lineas.push(Line::raw(""));
    }

    lineas.push(piezas::apartado("Programas instalados", ancho));
    let estado = app.sonda(id::PROGRAMAS);
    if let Some(Datos::Programas(lista)) = piezas::datos_o_motivo(&estado, &mut lineas).as_deref() {
        programas(lista, app, ancho as usize, &mut lineas);
    }

    piezas::parrafo_desplazable(
        frame,
        area,
        lineas,
        &mut app.desplazamiento[Seccion::Software.indice()],
    );
}

fn texto_o_raya(texto: &str) -> Span<'static> {
    if texto.is_empty() {
        Span::styled(simbolos::actual().raya, tema::tenue())
    } else {
        Span::raw(texto.to_owned())
    }
}

fn windows(w: &Windows, lineas: &mut Vec<Line<'static>>) {
    lineas.push(piezas::campo(
        "Sistema",
        vec![Span::styled(w.nombre.clone(), tema::negrita())],
    ));
    let mut version = Vec::new();
    if !w.version.is_empty() {
        version.push(w.version.clone());
    }
    version.push(format!("compilación {}", w.compilacion));
    if !w.arquitectura.is_empty() {
        version.push(w.arquitectura.clone());
    }
    lineas.push(piezas::campo(
        "Versión",
        vec![Span::raw(version.join(" · "))],
    ));
    lineas.push(piezas::campo("Edición", vec![texto_o_raya(&w.edicion)]));
    lineas.push(piezas::campo(
        "Instalado el",
        vec![texto_o_raya(w.instalado_el.as_deref().unwrap_or(""))],
    ));
}

/// La activación va en su propia sonda (es lenta) pero se lee como un
/// campo más de Windows.
fn linea_activacion(app: &App) -> Line<'static> {
    let estado = app.sonda(id::ACTIVACION);
    if let Some(motivo) = piezas::sin_datos(&estado) {
        return piezas::campo("Activación", motivo.spans);
    }
    match app.datos(id::ACTIVACION).as_deref() {
        Some(Datos::Activacion(a)) => piezas::campo("Activación", activacion(a)),
        _ => piezas::campo("Activación", vec![texto_o_raya("")]),
    }
}

fn activacion(a: &Activacion) -> Vec<Span<'static>> {
    let s = simbolos::actual();
    let (marca, estilo) = match a.estado {
        EstadoLicencia::Activado => (s.bien, tema::correcto()),
        EstadoLicencia::PeriodoDeGracia | EstadoLicencia::Desconocido => {
            (s.alerta_aviso, tema::aviso())
        }
        EstadoLicencia::SinLicencia | EstadoLicencia::Notificacion => (s.mal, tema::critico()),
    };
    let mut tramos = vec![Span::styled(
        format!("{marca} {}", a.estado.texto()),
        estilo,
    )];
    let mut detalle = Vec::new();
    if !a.canal.is_empty() {
        detalle.push(format!("licencia {}", a.canal));
    }
    if !a.clave_parcial.is_empty() {
        detalle.push(format!("clave acabada en {}", a.clave_parcial));
    }
    if !detalle.is_empty() {
        tramos.push(Span::styled(
            format!("  {}", detalle.join(" · ")),
            tema::tenue(),
        ));
    }
    tramos
}

fn office(o: Option<&Office>, lineas: &mut Vec<Line<'static>>) {
    let Some(o) = o else {
        lineas.push(piezas::texto_tenue(
            "No está instalado. Un Office antiguo (instalador MSI) aparecería en la lista de programas.",
        ));
        return;
    };
    let productos = if o.productos.is_empty() {
        "Office".to_owned()
    } else {
        o.productos.join(", ")
    };
    lineas.push(piezas::campo(
        "Producto",
        vec![Span::styled(productos, tema::negrita())],
    ));
    lineas.push(piezas::campo("Versión", vec![Span::raw(o.version.clone())]));
    lineas.push(piezas::campo("Canal", vec![Span::raw(o.canal.clone())]));
    let mut plataforma = Vec::new();
    if !o.arquitectura.is_empty() {
        plataforma.push(o.arquitectura.clone());
    }
    if !o.idioma.is_empty() {
        plataforma.push(o.idioma.clone());
    }
    lineas.push(piezas::campo(
        "Plataforma",
        vec![texto_o_raya(&plataforma.join(" · "))],
    ));
    let actualizaciones = match o.actualizaciones {
        Some(true) => Span::styled("activadas", tema::correcto()),
        Some(false) => Span::styled("desactivadas", tema::critico()),
        // Sin el valor en el registro, Office aplica su comportamiento
        // de fábrica, que es actualizarse solo.
        None => Span::styled("sin configurar (por defecto, activadas)", tema::tenue()),
    };
    lineas.push(piezas::campo("Actualizaciones", vec![actualizaciones]));
}

fn programas(lista: &[Programa], app: &App, ancho: usize, lineas: &mut Vec<Line<'static>>) {
    let vista = &app.software;
    let visibles: Vec<&Programa> = lista.iter().filter(|p| p.coincide(&vista.filtro)).collect();

    let recuento = if visibles.len() == lista.len() {
        format!("{} programas", lista.len())
    } else {
        format!("{} de {} programas", visibles.len(), lista.len())
    };
    let mut cabecera = if vista.editando_filtro {
        vec![
            Span::styled("Buscar: ", tema::titulo()),
            Span::raw(vista.filtro.clone()),
            Span::styled(simbolos::actual().cursor, tema::acento()),
        ]
    } else if vista.filtro.trim().is_empty() {
        vec![Span::styled(INVITACION_BUSCAR, tema::tenue())]
    } else {
        vec![
            Span::styled("Buscar: ", tema::tenue()),
            Span::raw(vista.filtro.clone()),
            Span::styled(
                "  (/ para cambiar, Esc al escribir para quitar)",
                tema::tenue(),
            ),
        ]
    };
    cabecera.push(Span::styled(format!("   {recuento}"), tema::tenue()));
    lineas.push(Line::from(cabecera));

    if visibles.is_empty() {
        lineas.push(piezas::texto_tenue(if lista.is_empty() {
            "Windows no tiene ningún programa registrado."
        } else {
            "Ningún programa coincide con la búsqueda."
        }));
        return;
    }
    let fijas = ANCHO_VERSION + ANCHO_EDITOR + ANCHO_FECHA + ANCHO_ORIGEN + 4;
    let ancho_nombre = ancho.saturating_sub(fijas).max(ANCHO_NOMBRE_MINIMO);
    lineas.push(piezas::texto_tenue(format!(
        "{:<ancho_nombre$} {:<ANCHO_VERSION$} {:<ANCHO_EDITOR$} {:<ANCHO_FECHA$} {}",
        "Programa", "Versión", "Editor", "Instalado", "Ámbito"
    )));
    for p in visibles {
        lineas.push(Line::from(vec![
            Span::raw(format!(
                "{:<ancho_nombre$} ",
                piezas::recortar(&p.nombre, ancho_nombre)
            )),
            Span::raw(format!(
                "{:<ANCHO_VERSION$} ",
                piezas::recortar(&p.version, ANCHO_VERSION)
            )),
            Span::styled(
                format!(
                    "{:<ANCHO_EDITOR$} {:<ANCHO_FECHA$} {}",
                    piezas::recortar(&p.editor, ANCHO_EDITOR),
                    p.instalado_el,
                    p.origen.texto()
                ),
                tema::tenue(),
            ),
        ]));
    }
}
