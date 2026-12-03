//! Piezas de dibujo reutilizadas por las secciones.
//!
//! Los marcos usan solo líneas sencillas. Cualquier otro símbolo sale del
//! juego de [`simbolos`], que se adapta al terminal: escribir aquí un
//! carácter de dibujo a mano puede acabar como «?» en conhost.

use std::sync::Arc;

use chrono::{DateTime, Local};
use jomar_core::pool::Estado;
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Paragraph, Sparkline};

use super::{simbolos, tema};

/// Panel interior: solo una línea superior con el título, para no anidar
/// marcos dentro del marco del contenido.
pub fn panel(titulo: &str) -> Block<'static> {
    Block::new()
        .borders(Borders::TOP)
        .border_style(tema::tenue())
        .title(Span::styled(format!(" {titulo} "), tema::titulo()))
}

/// Dibuja un panel y devuelve el área interior.
pub fn dibujar_panel(frame: &mut Frame, area: Rect, titulo: &str) -> Rect {
    let bloque = panel(titulo);
    let interior = bloque.inner(area);
    frame.render_widget(bloque, area);
    interior
}

/// Línea «etiqueta ▄▄▄▄▄▄▄▄  42 %  detalle». La barra es de media altura
/// y su parte vacía va atenuada: así, en una lista de medidores, cada fila
/// se lee por separado en lugar de fundirse con la de arriba.
pub fn medidor(
    etiqueta: &str,
    ancho_etiqueta: usize,
    porcentaje: f64,
    ancho_barra: usize,
    detalle: &str,
) -> Line<'static> {
    let porcentaje = if porcentaje.is_finite() {
        porcentaje.clamp(0.0, 100.0)
    } else {
        0.0
    };
    let llenas = ((porcentaje / 100.0 * ancho_barra as f64).round() as usize).min(ancho_barra);
    let color = tema::color_por_uso(porcentaje);
    let tramo = simbolos::actual().barra;
    Line::from(vec![
        Span::raw(format!("{etiqueta:<ancho_etiqueta$} ")),
        Span::styled(tramo.repeat(llenas), Style::new().fg(color)),
        Span::styled(tramo.repeat(ancho_barra - llenas), tema::tenue()),
        Span::styled(
            format!(" {porcentaje:>3.0} % "),
            Style::new().fg(color).add_modifier(Modifier::BOLD),
        ),
        Span::styled(detalle.to_string(), tema::tenue()),
    ])
}

/// Línea «Etiqueta    valor» con la etiqueta atenuada.
pub fn dato(etiqueta: &str, valor: impl Into<String>) -> Line<'static> {
    Line::from(vec![
        Span::styled(format!("{etiqueta:<16} "), tema::tenue()),
        Span::raw(valor.into()),
    ])
}

pub fn texto_tenue(texto: impl Into<String>) -> Line<'static> {
    Line::from(Span::styled(texto.into(), tema::tenue()))
}

/// Recorta un texto a `ancho` caracteres; si no cabe, termina en puntos
/// suspensivos para que se note que sigue.
pub fn recortar(texto: &str, ancho: usize) -> String {
    if texto.chars().count() <= ancho {
        return texto.to_owned();
    }
    let elipsis = simbolos::actual().elipsis;
    let visibles = ancho.saturating_sub(elipsis.chars().count());
    let mut recortado: String = texto.chars().take(visibles).collect();
    recortado.push_str(elipsis);
    recortado
}

/// Parte un texto en líneas de `ancho` caracteres como mucho, cortando
/// por los espacios. Si no cabe en `maximo` líneas, la última termina en
/// puntos suspensivos.
pub fn partir(texto: &str, ancho: usize, maximo: usize) -> Vec<String> {
    let ancho = ancho.max(1);
    let mut lineas: Vec<String> = Vec::new();
    let mut actual = String::new();
    for palabra in texto.split_whitespace() {
        let largo = actual.chars().count();
        let cabe = largo == 0 || largo + 1 + palabra.chars().count() <= ancho;
        if !cabe {
            lineas.push(std::mem::take(&mut actual));
        }
        if !actual.is_empty() {
            actual.push(' ');
        }
        actual.push_str(palabra);
    }
    if !actual.is_empty() {
        lineas.push(actual);
    }
    let sobra = lineas.len() > maximo;
    lineas.truncate(maximo);
    if let Some(ultima) = lineas.last_mut() {
        if sobra {
            // Hueco para los puntos suspensivos aunque la línea esté llena.
            let visible: String = ultima.chars().take(ancho.saturating_sub(1)).collect();
            *ultima = format!("{visible}{}", simbolos::actual().elipsis);
        } else {
            // Una palabra más larga que el ancho (una ruta, una URL).
            *ultima = recortar(ultima, ancho);
        }
    }
    for linea in &mut lineas {
        *linea = recortar(linea, ancho);
    }
    lineas
}

/// Párrafo con desplazamiento vertical. Acota `desplazamiento` al contenido
/// real, de modo que la tecla Fin puede pedir «lo máximo» sin más.
pub fn parrafo_desplazable(
    frame: &mut Frame,
    area: Rect,
    lineas: Vec<Line<'static>>,
    desplazamiento: &mut usize,
) {
    let maximo = lineas.len().saturating_sub(area.height as usize);
    *desplazamiento = (*desplazamiento).min(maximo);
    let hay_mas = *desplazamiento < maximo;
    let desplazado = u16::try_from(*desplazamiento).unwrap_or(u16::MAX);
    frame.render_widget(Paragraph::new(lineas).scroll((desplazado, 0)), area);
    if hay_mas && area.width > 2 && area.height > 0 {
        // Indicador discreto de que queda contenido por debajo.
        let marca = Rect::new(area.right() - 2, area.bottom() - 1, 1, 1);
        frame.render_widget(
            Span::styled(simbolos::actual().hay_mas, tema::acento()),
            marca,
        );
    }
}

/// Gráfica de historial (0–100) que muestra las muestras más recientes que
/// quepan en el ancho disponible.
pub fn historial<'a>(
    frame: &mut Frame,
    area: Rect,
    muestras: impl DoubleEndedIterator<Item = &'a u64> + ExactSizeIterator,
) {
    let sobran = muestras.len().saturating_sub(area.width as usize);
    let datos: Vec<u64> = muestras.skip(sobran).copied().collect();
    let ultimo = datos.last().copied().unwrap_or(0);
    let grafica = Sparkline::default()
        .data(datos)
        .max(100)
        .bar_set(simbolos::actual().grafica.clone())
        .style(Style::new().fg(tema::color_por_uso(ultimo as f64)));
    frame.render_widget(grafica, area);
}

/// Título de un apartado dentro de una lista de líneas desplazable:
/// equivale a [`panel`] pero como una línea más del contenido.
pub fn apartado(titulo: &str, ancho: u16) -> Line<'static> {
    let titulo = format!(" {titulo} ");
    let relleno = (ancho as usize).saturating_sub(titulo.chars().count() + 1);
    Line::from(vec![
        Span::styled("─", tema::tenue()),
        Span::styled(titulo, tema::titulo()),
        Span::styled("─".repeat(relleno), tema::tenue()),
    ])
}

/// Ancho de la etiqueta en las fichas de las secciones de Windows.
const ANCHO_CAMPO: usize = 31;

/// Línea «Etiqueta    valor» con el valor compuesto de varios tramos.
pub fn campo(etiqueta: &str, valor: Vec<Span<'static>>) -> Line<'static> {
    let mut tramos = vec![Span::styled(
        format!("{etiqueta:<ANCHO_CAMPO$} "),
        tema::tenue(),
    )];
    tramos.extend(valor);
    Line::from(tramos)
}

/// «activado» en verde, «desactivado» en rojo o «desconocido» atenuado.
pub fn activado(valor: Option<bool>) -> Span<'static> {
    match valor {
        Some(true) => Span::styled("activado", tema::correcto()),
        Some(false) => Span::styled("desactivado", tema::critico()),
        None => Span::styled("desconocido", tema::tenue()),
    }
}

/// Fecha y hora locales a partir de segundos desde 1970.
pub fn fecha_local(segundos: i64) -> String {
    DateTime::from_timestamp(segundos, 0).map_or_else(
        || "desconocido".to_owned(),
        |utc| {
            utc.with_timezone(&Local)
                .format("%Y-%m-%d %H:%M")
                .to_string()
        },
    )
}

/// Datos de una sonda si ya los tiene; si no, añade a `lineas` el motivo
/// (pendiente, ejecutando, requiere administrador, error…).
pub fn datos_o_motivo<D>(estado: &Estado<D>, lineas: &mut Vec<Line<'static>>) -> Option<Arc<D>> {
    match estado {
        Estado::Lista { datos, .. } => Some(Arc::clone(datos)),
        otro => {
            lineas.extend(sin_datos(otro));
            None
        }
    }
}

/// Línea que explica por qué una sonda aún no tiene datos. Devuelve `None`
/// cuando sí los tiene.
pub fn sin_datos<D>(estado: &Estado<D>) -> Option<Line<'static>> {
    match estado {
        Estado::Lista { .. } => None,
        Estado::Pendiente => Some(texto_tenue("pendiente")),
        Estado::Ejecutando { .. } => Some(Line::from(Span::styled(
            format!("ejecutando{}", simbolos::actual().elipsis),
            tema::acento(),
        ))),
        // Requerir administrador o no existir en este equipo no es un
        // fallo: se cuenta con naturalidad, sin rojo.
        Estado::Fallida { error, .. } if error.es_esperado() => {
            Some(Line::from(Span::styled(error.to_string(), tema::aviso())))
        }
        Estado::Fallida { error, .. } => Some(Line::from(vec![
            Span::styled("error: ", tema::critico()),
            Span::raw(error.to_string()),
        ])),
    }
}

/// Mensaje centrado mientras aún no ha llegado la primera instantánea.
pub fn cargando(frame: &mut Frame, area: Rect) {
    frame.render_widget(
        Paragraph::new(texto_tenue(format!(
            "Recogiendo datos{}",
            simbolos::actual().elipsis
        )))
        .centered(),
        area,
    );
}

/// Error de una fuente de datos, mostrado dentro de su panel.
pub fn error(frame: &mut Frame, area: Rect, motivo: &str) {
    frame.render_widget(
        Paragraph::new(Line::from(vec![
            Span::styled("No se han podido leer los datos: ", tema::critico()),
            Span::raw(motivo.to_string()),
        ]))
        .wrap(ratatui::widgets::Wrap { trim: true }),
        area,
    );
}

/// Sección cuyos datos todavía no están implementados.
pub fn no_disponible(frame: &mut Frame, area: Rect) {
    frame.render_widget(
        Paragraph::new(texto_tenue("Sección aún no disponible en esta versión.")),
        area,
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recortar_cuenta_caracteres_y_avisa_con_puntos_suspensivos() {
        assert_eq!(recortar("corto", 10), "corto");
        assert_eq!(recortar("justo", 5), "justo");
        assert_eq!(recortar("demasiado largo", 9), "demasiad…");
        // La eñe y los acentos cuentan como un carácter.
        assert_eq!(recortar("ñandúes", 7), "ñandúes");
        assert_eq!(recortar("ñandúes", 4), "ñan…");
        assert_eq!(recortar("abc", 0), "…");
    }

    #[test]
    fn partir_corta_por_espacios_y_limita_las_lineas() {
        let texto = "El servicio Cola de impresión terminó de forma inesperada";
        assert_eq!(
            partir(texto, 24, 5),
            [
                "El servicio Cola de",
                "impresión terminó de",
                "forma inesperada"
            ]
        );
        // Si no cabe en las líneas pedidas, la última lo indica.
        assert_eq!(
            partir(texto, 24, 2),
            ["El servicio Cola de", "impresión terminó de…"]
        );
        assert_eq!(partir("cabe entero", 40, 2), ["cabe entero"]);
        assert!(partir("", 40, 2).is_empty());
        assert!(partir("algo", 40, 0).is_empty());
        // Una palabra más larga que el ancho se recorta en su línea.
        let lineas = partir("C:\\ruta\\muy\\larga\\fichero.exe falló", 10, 3);
        assert!(lineas.iter().all(|l| l.chars().count() <= 10), "{lineas:?}");
    }
}
