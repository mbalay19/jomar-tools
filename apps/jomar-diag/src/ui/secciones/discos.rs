use jomar_core::format;
use jomar_core::pool::Estado;
use jomar_core::types::{DiscoFisico, FiabilidadDisco, SaludDisco};
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::text::{Line, Span};

use crate::app::{App, Seccion};
use crate::live::Instantanea;
use crate::sondas::{Datos, id};
use crate::ui::{piezas, simbolos, tema};

/// Temperatura a partir de la cual un disco se marca como caliente.
const TEMPERATURA_ALTA_C: u32 = 60;
/// Desgaste de un SSD a partir del cual conviene planificar el cambio.
const DESGASTE_ALTO_PCT: u32 = 80;

pub fn dibujar(frame: &mut Frame, area: Rect, app: &mut App) {
    let Some(vivo) = &app.vivo else {
        piezas::cargando(frame, area);
        return;
    };
    let mut lineas = vec![piezas::apartado("Volúmenes", area.width)];
    lineas_volumenes(vivo, area.width, &mut lineas);

    lineas.push(piezas::apartado("Discos físicos", area.width));
    if let Some(Datos::DiscosFisicos(discos)) =
        piezas::datos_o_motivo(&app.sonda(id::DISCOS_FISICOS), &mut lineas).as_deref()
    {
        lineas_discos(discos, &app.sonda(id::FIABILIDAD_DISCOS), &mut lineas);
    }
    piezas::parrafo_desplazable(
        frame,
        area,
        lineas,
        &mut app.desplazamiento[Seccion::Discos.indice()],
    );
}

fn lineas_volumenes(vivo: &Instantanea, ancho: u16, lineas: &mut Vec<Line<'static>>) {
    let ancho_barra = (ancho as usize).saturating_sub(2 + 7 + 50).clamp(10, 50);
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
        lineas.push(Line::raw(""));
    }
}

fn lineas_discos(
    discos: &[DiscoFisico],
    fiabilidad: &Estado<Datos>,
    lineas: &mut Vec<Line<'static>>,
) {
    if discos.is_empty() {
        lineas.push(piezas::texto_tenue(
            "Windows no informa de ningún disco físico.",
        ));
        return;
    }
    let contadores = match fiabilidad {
        Estado::Lista { datos, .. } => match datos.as_ref() {
            Datos::FiabilidadDiscos(lista) => Some(lista.clone()),
            _ => None,
        },
        _ => None,
    };
    let s = simbolos::actual();
    for d in discos {
        let (marca, estilo) = match d.salud {
            SaludDisco::Sano => (s.bien, tema::correcto()),
            SaludDisco::Aviso => (s.alerta_aviso, tema::aviso()),
            SaludDisco::Malo => (s.mal, tema::critico()),
            SaludDisco::Desconocida => (s.raya, tema::tenue()),
        };
        lineas.push(Line::from(vec![
            Span::styled(format!("{marca} {}", d.salud.texto()), estilo),
            Span::raw("  "),
            Span::styled(d.nombre.clone(), tema::negrita()),
            Span::styled(
                format!("  {} · {} · {}", d.tipo, d.bus, format::bytes(d.tamano)),
                tema::tenue(),
            ),
        ]));
        let mut detalle = Vec::new();
        if !d.estado.is_empty() {
            detalle.push(format!("estado: {}", d.estado));
        }
        if !d.serie.is_empty() {
            detalle.push(format!("serie {}", d.serie));
        }
        if !d.firmware.is_empty() {
            detalle.push(format!("firmware {}", d.firmware));
        }
        if !detalle.is_empty() {
            lineas.push(piezas::texto_tenue(format!("  {}", detalle.join(" · "))));
        }
        if let Some(f) = contadores
            .as_ref()
            .and_then(|lista| lista.iter().find(|f| f.id == d.id))
        {
            lineas.push(linea_fiabilidad(f));
        }
        lineas.push(Line::raw(""));
    }
    // Si los contadores no han llegado, se dice una sola vez por qué.
    if let Some(motivo) = piezas::sin_datos(fiabilidad) {
        let mut tramos = vec![Span::styled(
            "Temperatura, desgaste y horas de uso: ",
            tema::tenue(),
        )];
        tramos.extend(motivo.spans);
        lineas.push(Line::from(tramos));
    }
}

fn linea_fiabilidad(f: &FiabilidadDisco) -> Line<'static> {
    let mut tramos = vec![Span::raw("  ")];
    let separar = |tramos: &mut Vec<Span<'static>>| {
        if tramos.len() > 1 {
            tramos.push(Span::styled(" · ", tema::tenue()));
        }
    };
    if let Some(t) = f.temperatura_c {
        separar(&mut tramos);
        let estilo = if t >= TEMPERATURA_ALTA_C {
            tema::critico()
        } else {
            tema::tenue()
        };
        tramos.push(Span::styled(format!("{t} °C"), estilo));
    }
    if let Some(d) = f.desgaste_pct {
        separar(&mut tramos);
        let estilo = if d >= DESGASTE_ALTO_PCT {
            tema::aviso()
        } else {
            tema::tenue()
        };
        tramos.push(Span::styled(format!("desgaste {d} %"), estilo));
    }
    if let Some(h) = f.horas_encendido {
        separar(&mut tramos);
        tramos.push(Span::styled(
            format!("{h} h encendido ({})", format::duracion(h * 3600)),
            tema::tenue(),
        ));
    }
    let errores = f.errores_lectura.unwrap_or(0) + f.errores_escritura.unwrap_or(0);
    if f.errores_lectura.is_some() || f.errores_escritura.is_some() {
        separar(&mut tramos);
        let estilo = if errores > 0 {
            tema::aviso()
        } else {
            tema::tenue()
        };
        tramos.push(Span::styled(
            format!(
                "errores de lectura/escritura: {}/{}",
                f.errores_lectura.unwrap_or(0),
                f.errores_escritura.unwrap_or(0)
            ),
            estilo,
        ));
    }
    if tramos.len() == 1 {
        tramos.push(Span::styled(
            "el disco no ofrece contadores de fiabilidad",
            tema::tenue(),
        ));
    }
    Line::from(tramos)
}
