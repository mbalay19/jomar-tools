use jomar_core::alerts::Gravedad;
use jomar_core::escaner::rangos::Plan;
use jomar_core::escaner::{Dispositivo, Escaneo};
use jomar_core::format;
use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Cell, Clear, Paragraph, Row, Table, Wrap};

use crate::app::{App, Foco};
use crate::escaner::{Estado, Orden, fabricante};
use crate::sondas::{Datos, id};
use crate::ui::{piezas, simbolos, tema};

/// Ancho de la barra de progreso y de las de consumibles.
const ANCHO_BARRA: usize = 40;
const ANCHO_CONSUMIBLE: usize = 20;
/// Alertas que se enseñan sobre la tabla; el resto, en el informe.
const MAXIMO_ALERTAS: usize = 4;
/// Alto del panel de detalle.
const ALTO_DETALLE: u16 = 12;
/// Nivel de consumible por debajo del cual se pinta en rojo.
const CONSUMIBLE_BAJO: u8 = jomar_core::escaner::clasificar::UMBRAL_CONSUMIBLE_PCT;

pub fn dibujar(frame: &mut Frame, area: Rect, app: &mut App) {
    match &app.escaner.estado {
        Estado::EnCurso {
            progreso,
            cancelando,
        } => dibujar_progreso(frame, area, *progreso, *cancelando),
        _ if app.escaner.resultado.is_some() => dibujar_resultado(frame, area, app),
        _ => dibujar_presentacion(frame, area, app),
    }
}

/// Plan del próximo escaneo, si ya se conoce la configuración de red.
fn plan_actual(app: &App) -> Option<Plan> {
    match app.datos(id::CONFIG_RED).as_deref() {
        Some(Datos::ConfigRed(adaptadores)) => {
            Some(app.escaner.plan(adaptadores, &app.opciones_escaner))
        }
        _ => None,
    }
}

fn lineas_de_alcance(plan: &Plan, lineas: &mut Vec<Line<'static>>) {
    if plan.vacio() {
        lineas.push(Line::from(Span::styled(
            "No hay ninguna red local que escanear.",
            tema::aviso(),
        )));
    } else {
        let subredes: Vec<String> = plan.subredes.iter().map(ToString::to_string).collect();
        lineas.push(piezas::dato("Redes", subredes.join(", ")));
        lineas.push(piezas::dato("Direcciones", format!("{}", plan.total)));
    }
    if !plan.omitidos.is_empty() {
        lineas.push(piezas::dato(
            "No se escanean",
            format!("{} (virtuales o VPN)", plan.omitidos.join(", ")),
        ));
    }
    for aviso in &plan.avisos {
        lineas.push(Line::from(Span::styled(
            format!(
                "{} jomar-diag.toml: {aviso}",
                simbolos::actual().alerta_aviso
            ),
            tema::aviso(),
        )));
    }
}

fn dibujar_presentacion(frame: &mut Frame, area: Rect, app: &App) {
    let mut lineas = vec![
        piezas::apartado("Inventario de la red local", area.width),
        Line::raw("Busca los dispositivos conectados a la red de este equipo y averigua qué son:"),
        Line::raw("dirección, fabricante, nombre, tipo y puertos abiertos; consumibles de las"),
        Line::raw("impresoras y carpetas compartidas. Es de solo lectura: no cambia nada en"),
        Line::raw("ningún dispositivo ni prueba contraseñas."),
        Line::raw(""),
        Line::from(Span::styled(
            "Úsalo solo en redes propias o en las que tengas autorización.",
            tema::aviso(),
        )),
        Line::raw(""),
        piezas::apartado("Qué se escanearía", area.width),
    ];
    match plan_actual(app) {
        Some(plan) => lineas_de_alcance(&plan, &mut lineas),
        None => {
            if let Some(motivo) = piezas::sin_datos(&app.sonda(id::CONFIG_RED)) {
                let mut tramos = vec![Span::styled("Configuración de red: ", tema::tenue())];
                tramos.extend(motivo.spans);
                lineas.push(Line::from(tramos));
            }
        }
    }
    lineas.push(piezas::dato(
        "Redes virtuales",
        if app
            .escaner
            .opciones(&app.opciones_escaner)
            .incluir_virtuales
        {
            "incluidas"
        } else {
            "excluidas"
        },
    ));
    lineas.push(Line::raw(""));
    lineas.push(Line::from(vec![
        Span::styled("s", tema::titulo()),
        Span::raw("  escanear      "),
        Span::styled("d", tema::titulo()),
        Span::raw("  escaneo a fondo (más lento: pregunta también a las direcciones calladas)"),
    ]));
    lineas.push(Line::from(vec![
        Span::styled("v", tema::titulo()),
        Span::raw("  incluir o excluir las redes virtuales y de VPN"),
    ]));
    frame.render_widget(Paragraph::new(lineas).wrap(Wrap { trim: false }), area);
}

fn dibujar_progreso(
    frame: &mut Frame,
    area: Rect,
    progreso: Option<jomar_core::escaner::motor::Progreso>,
    cancelando: bool,
) {
    let s = simbolos::actual();
    let mut lineas = vec![piezas::apartado("Escaneando la red", area.width)];
    match progreso {
        Some(p) => {
            let llenas = (p.hechas * ANCHO_BARRA)
                .checked_div(p.total)
                .unwrap_or(ANCHO_BARRA)
                .min(ANCHO_BARRA);
            lineas.push(Line::from(Span::styled(
                format!("{}{}", capitalizar(p.fase.texto()), s.elipsis),
                tema::acento(),
            )));
            lineas.push(Line::from(vec![
                Span::styled(s.barra.repeat(llenas), tema::acento()),
                Span::styled(s.barra.repeat(ANCHO_BARRA - llenas), tema::tenue()),
                Span::raw(format!("  {} de {}", p.hechas, p.total)),
            ]));
            lineas.push(piezas::dato(
                "Encontrados",
                format!("{} dispositivos", p.encontrados),
            ));
        }
        None => lineas.push(Line::from(Span::styled(
            format!("Preparando{}", s.elipsis),
            tema::acento(),
        ))),
    }
    lineas.push(Line::raw(""));
    lineas.push(if cancelando {
        Line::from(Span::styled(
            format!(
                "Cancelando{} se conservará lo encontrado hasta ahora.",
                s.elipsis
            ),
            tema::aviso(),
        ))
    } else {
        Line::from(vec![
            Span::styled("Esc", tema::titulo()),
            Span::raw("  cancelar"),
        ])
    });
    frame.render_widget(Paragraph::new(lineas), area);
}

fn capitalizar(texto: &str) -> String {
    let mut letras = texto.chars();
    match letras.next() {
        Some(primera) => primera.to_uppercase().chain(letras).collect(),
        None => String::new(),
    }
}

/// «5 dispositivos en 3,1 s · 192.168.1.0/24 · 1 router…».
fn linea_resumen(escaneo: &Escaneo) -> Line<'static> {
    let tipos: Vec<String> = escaneo
        .por_tipo()
        .into_iter()
        .map(|(tipo, cuantos)| format!("{cuantos} {}", tipo.texto()))
        .collect();
    let mut tramos = vec![
        Span::styled(
            format!("{} dispositivos", escaneo.dispositivos.len()),
            tema::negrita(),
        ),
        Span::styled(
            format!(
                " en {} s · {} · ",
                format::decimal(escaneo.duracion_ms as f64 / 1000.0, 1),
                escaneo.subredes.join(", ")
            ),
            tema::tenue(),
        ),
        Span::raw(tipos.join(", ")),
    ];
    if escaneo.cancelado {
        tramos.push(Span::styled(
            "  (cancelado: puede estar incompleto)",
            tema::aviso(),
        ));
    }
    Line::from(tramos)
}

fn lineas_de_alertas(escaneo: &Escaneo, ancho: usize) -> Vec<Line<'static>> {
    let s = simbolos::actual();
    if escaneo.alertas.is_empty() {
        return vec![Line::from(Span::styled(
            format!("{} Sin alertas en la red", s.bien),
            tema::correcto(),
        ))];
    }
    let mut lineas: Vec<Line> = escaneo
        .alertas
        .iter()
        .take(MAXIMO_ALERTAS)
        .map(|alerta| {
            let (marca, estilo) = match alerta.gravedad {
                Gravedad::Critica => (s.alerta_critica, tema::critico()),
                Gravedad::Aviso => (s.alerta_aviso, tema::aviso()),
            };
            Line::from(vec![
                Span::styled(format!("{marca} "), estilo),
                Span::raw(piezas::recortar(&alerta.texto, ancho.saturating_sub(2))),
            ])
        })
        .collect();
    if escaneo.alertas.len() > MAXIMO_ALERTAS {
        lineas.push(piezas::texto_tenue(format!(
            "  {} y {} alertas más (todas van en el informe)",
            s.elipsis,
            escaneo.alertas.len() - MAXIMO_ALERTAS
        )));
    }
    lineas
}

fn dibujar_resultado(frame: &mut Frame, area: Rect, app: &mut App) {
    let con_foco = app.foco == Foco::Contenido;
    let vista = &mut app.escaner;
    let Some(escaneo) = &vista.resultado else {
        return;
    };
    let mut cabecera = vec![linea_resumen(escaneo)];
    cabecera.extend(lineas_de_alertas(escaneo, area.width as usize));
    let alto_detalle = if vista.detalle { ALTO_DETALLE } else { 0 };
    let [zona_cabecera, zona_filtro, zona_tabla, zona_detalle] = Layout::vertical([
        Constraint::Length(cabecera.len() as u16),
        Constraint::Length(1),
        Constraint::Min(3),
        Constraint::Length(alto_detalle.min(area.height / 2)),
    ])
    .areas(area);
    frame.render_widget(Paragraph::new(cabecera), zona_cabecera);

    let visibles = crate::escaner::filtrar_y_ordenar(
        &escaneo.dispositivos,
        &vista.filtro,
        vista.orden,
        vista.descendente,
    );
    // Línea de filtro y recuento.
    let texto_filtro = if vista.editando_filtro {
        vec![
            Span::styled("Filtro: ", tema::titulo()),
            Span::raw(vista.filtro.clone()),
            Span::styled(simbolos::actual().cursor, tema::acento()),
        ]
    } else if vista.filtro.is_empty() {
        vec![Span::styled(
            "Pulsa / para filtrar, Enter para ver el detalle",
            tema::tenue(),
        )]
    } else {
        vec![
            Span::styled("Filtro: ", tema::tenue()),
            Span::raw(vista.filtro.clone()),
        ]
    };
    let recuento = format!(
        "{} de {} dispositivos",
        visibles.len(),
        escaneo.dispositivos.len()
    );
    let [izquierda, derecha] = Layout::horizontal([
        Constraint::Min(0),
        Constraint::Length(recuento.chars().count() as u16),
    ])
    .areas(zona_filtro);
    frame.render_widget(Paragraph::new(Line::from(texto_filtro)), izquierda);
    frame.render_widget(
        Paragraph::new(Span::styled(recuento, tema::tenue())),
        derecha,
    );

    // Tabla. La flecha de la cabecera indica la columna y el sentido.
    let cabecera_de = |texto: &str, orden: Orden| {
        if vista.orden == orden {
            let s = simbolos::actual();
            let flecha = if vista.descendente {
                s.orden_descendente
            } else {
                s.orden_ascendente
            };
            Cell::from(Span::styled(format!("{texto} {flecha}"), tema::titulo()))
        } else {
            Cell::from(Span::styled(texto.to_owned(), tema::tenue()))
        }
    };
    let fila_cabecera = Row::new([
        cabecera_de("IP", Orden::Ip),
        cabecera_de("MAC", Orden::Mac),
        cabecera_de("Fabricante", Orden::Fabricante),
        cabecera_de("Nombre", Orden::Nombre),
        cabecera_de("Tipo", Orden::Tipo),
        cabecera_de("Puertos", Orden::Puertos),
        cabecera_de("ms", Orden::Latencia),
    ]);
    let raya = simbolos::actual().raya;
    let filas = visibles.iter().map(|d| {
        let mut nombre = d.nombre().unwrap_or(raya).to_owned();
        if d.es_este_equipo {
            nombre.push_str(" (este equipo)");
        }
        let puertos = if d.puertos.is_empty() {
            raya.to_owned()
        } else {
            d.puertos
                .iter()
                .map(ToString::to_string)
                .collect::<Vec<_>>()
                .join(" ")
        };
        Row::new([
            Cell::from(d.ip.to_string()),
            Cell::from(Span::styled(
                d.mac.clone().unwrap_or_else(|| raya.to_owned()),
                tema::tenue(),
            )),
            Cell::from(match fabricante(d) {
                "" => raya.to_owned(),
                otro => otro.to_owned(),
            }),
            Cell::from(Span::styled(nombre, tema::negrita())),
            Cell::from(d.tipo.texto()),
            Cell::from(puertos),
            Cell::from(
                d.latencia_ms
                    .map_or_else(|| raya.to_owned(), |ms| ms.to_string()),
            ),
        ])
    });
    let tabla = Table::new(
        filas,
        [
            Constraint::Length(15),
            Constraint::Length(17),
            Constraint::Fill(2),
            Constraint::Fill(2),
            Constraint::Length(22),
            Constraint::Fill(2),
            Constraint::Length(5),
        ],
    )
    .header(fila_cabecera)
    .column_spacing(1)
    .row_highlight_style(if con_foco {
        tema::seleccion()
    } else {
        tema::seleccion_inactiva()
    });
    vista.pagina = zona_tabla.height.saturating_sub(1).max(1) as usize;
    let indice = vista.indice.min(visibles.len().saturating_sub(1));
    let seleccionado = visibles.get(indice).copied();
    vista.tabla.select((!visibles.is_empty()).then_some(indice));
    let mut estado_tabla = std::mem::take(&mut vista.tabla);
    frame.render_stateful_widget(tabla, zona_tabla, &mut estado_tabla);

    if vista.detalle && zona_detalle.height > 1 {
        let zona = piezas::dibujar_panel(frame, zona_detalle, "Detalle");
        let lineas = match seleccionado {
            Some(d) => lineas_de_detalle(d),
            None => vec![piezas::texto_tenue(
                "Ningún dispositivo coincide con el filtro.",
            )],
        };
        frame.render_widget(Paragraph::new(lineas).wrap(Wrap { trim: false }), zona);
    }
    app.escaner.tabla = estado_tabla;
}

fn si_o_raya(valor: Option<&str>) -> String {
    valor
        .filter(|v| !v.is_empty())
        .unwrap_or(simbolos::actual().raya)
        .to_owned()
}

/// Todo lo que se sabe de un dispositivo.
pub fn lineas_de_detalle(d: &Dispositivo) -> Vec<Line<'static>> {
    let s = simbolos::actual();
    let mut papel = Vec::new();
    if d.es_este_equipo {
        papel.push("este equipo");
    }
    if d.es_puerta_enlace {
        papel.push("puerta de enlace");
    }
    let mut lineas = vec![Line::from(vec![
        Span::styled(format!("{}  ", d.ip), tema::titulo()),
        Span::styled(d.tipo.texto(), tema::negrita()),
        Span::styled(
            if papel.is_empty() {
                String::new()
            } else {
                format!("  ({})", papel.join(", "))
            },
            tema::tenue(),
        ),
    ])];
    let mac = match (&d.mac, d.mac_aleatoria) {
        (Some(mac), true) => format!("{mac} (aleatoria: no identifica al fabricante)"),
        (Some(mac), false) => format!("{mac} · {}", si_o_raya(d.fabricante.as_deref())),
        (None, _) => "desconocida (fuera de la red local o sin respuesta al ARP)".to_owned(),
    };
    lineas.push(piezas::dato("MAC", mac));
    let conocido = match &d.conocido {
        Some(c) if c.ubicacion.is_empty() => c.nombre.clone(),
        Some(c) => format!("{} · {}", c.nombre, c.ubicacion),
        None => "no está en la lista de conocidos".to_owned(),
    };
    lineas.push(piezas::dato("Conocido", conocido));
    let nombres = [
        d.nombre_netbios.as_ref().map(|n| match &d.grupo {
            Some(grupo) => format!("NetBIOS {n} (grupo {grupo})"),
            None => format!("NetBIOS {n}"),
        }),
        d.nombre_dns.as_ref().map(|n| format!("DNS {n}")),
    ]
    .into_iter()
    .flatten()
    .collect::<Vec<_>>();
    lineas.push(piezas::dato(
        "Nombres",
        if nombres.is_empty() {
            s.raya.to_owned()
        } else {
            nombres.join(" · ")
        },
    ));
    lineas.push(piezas::dato(
        "Puertos abiertos",
        if d.puertos.is_empty() {
            "ninguno de los probados".to_owned()
        } else {
            d.puertos
                .iter()
                .map(ToString::to_string)
                .collect::<Vec<_>>()
                .join(", ")
        },
    ));
    if let Some(admite) = d.smb1 {
        lineas.push(Line::from(vec![
            Span::styled(format!("{:<16} ", "SMB 1"), tema::tenue()),
            if admite {
                Span::styled("activado (protocolo obsoleto e inseguro)", tema::critico())
            } else {
                Span::styled("desactivado", tema::correcto())
            },
        ]));
    }
    if let Some(compartidos) = &d.compartidos {
        let texto = if !compartidos.acceso {
            "sin acceso".to_owned()
        } else if compartidos.recursos.is_empty() {
            "ninguno visible".to_owned()
        } else {
            compartidos
                .recursos
                .iter()
                .map(|r| {
                    if r.comentario.is_empty() {
                        r.nombre.clone()
                    } else {
                        format!("{} ({})", r.nombre, r.comentario)
                    }
                })
                .collect::<Vec<_>>()
                .join(", ")
        };
        lineas.push(piezas::dato("Compartidos", texto));
    }
    if let Some(i) = &d.impresora {
        let descripcion = [i.modelo.as_str(), i.descripcion.as_str()]
            .into_iter()
            .find(|t| !t.is_empty())
            .unwrap_or(s.raya);
        lineas.push(piezas::dato(
            "Impresora",
            format!(
                "{descripcion} · serie {} · por {}",
                si_o_raya(Some(&i.serie)),
                i.origen
            ),
        ));
        for consumible in &i.consumibles {
            let nombre = piezas::recortar(&consumible.descripcion, 30);
            match consumible.nivel_pct {
                Some(nivel) => {
                    let llenas = (usize::from(nivel) * ANCHO_CONSUMIBLE).div_ceil(100);
                    let color = if nivel < CONSUMIBLE_BAJO {
                        tema::critico()
                    } else {
                        tema::correcto()
                    };
                    lineas.push(Line::from(vec![
                        Span::raw(format!("  {nombre:<30} ")),
                        Span::styled(s.barra.repeat(llenas), color),
                        Span::styled(s.barra.repeat(ANCHO_CONSUMIBLE - llenas), tema::tenue()),
                        Span::styled(format!(" {nivel} %"), color),
                    ]));
                }
                None => lineas.push(Line::from(vec![
                    Span::raw(format!("  {nombre:<30} ")),
                    Span::styled("nivel no informado", tema::tenue()),
                ])),
            }
        }
    }
    if d.macs_vistas.len() > 1 {
        lineas.push(Line::from(Span::styled(
            format!(
                "{} Esta dirección ha respondido con varias MAC: {}",
                s.alerta_critica,
                d.macs_vistas.join(", ")
            ),
            tema::critico(),
        )));
    }
    lineas
}

/// Diálogo de confirmación previo al escaneo.
pub fn dibujar_confirmacion(frame: &mut Frame, area: Rect, app: &App) {
    let Estado::Confirmando {
        plan,
        profundo,
        falta_confirmar_tamano,
    } = &app.escaner.estado
    else {
        return;
    };
    let subredes: Vec<String> = plan.subredes.iter().map(ToString::to_string).collect();
    let limite = app.opciones_escaner.limite_direcciones;
    let mut lineas = vec![Line::raw("")];
    if plan.supera(limite) && !falta_confirmar_tamano {
        // Segunda pregunta, solo para redes grandes.
        lineas.push(Line::from(Span::styled(
            format!(
                " Son {} direcciones, más del límite de {limite}.",
                plan.total
            ),
            tema::critico(),
        )));
        lineas.push(Line::raw(
            " El escaneo tardará bastante y generará mucho tráfico en la red.",
        ));
        lineas.push(Line::raw(" ¿Seguro que quieres escanearlas todas?"));
    } else {
        lineas.push(Line::from(vec![
            Span::raw(" Se van a comprobar "),
            Span::styled(format!("{} direcciones", plan.total), tema::negrita()),
            Span::raw(format!(" de {}", subredes.join(", "))),
        ]));
        lineas.push(Line::raw(
            " con ping, ARP, NetBIOS y una prueba de los puertos habituales; a las",
        ));
        lineas.push(Line::raw(
            " impresoras se les preguntará por SNMP y a los equipos con carpetas",
        ));
        lineas.push(Line::raw(
            " compartidas, qué comparten. Es de solo lectura.",
        ));
        if *profundo {
            lineas.push(Line::raw(
                " Modo a fondo: se preguntará por ARP a cada dirección sin respuesta.",
            ));
        }
        lineas.push(Line::raw(""));
        lineas.push(Line::from(Span::styled(
            " Hazlo solo en una red propia o en la que tengas autorización.",
            tema::aviso(),
        )));
    }
    lineas.push(Line::raw(""));
    lineas.push(Line::from(vec![
        Span::styled(" s", tema::critico()),
        Span::raw(" sí, escanear    "),
        Span::styled("n", tema::titulo()),
        Span::raw(" no, cancelar"),
    ]));
    let ancho = 76u16.min(area.width);
    let alto = (lineas.len() as u16 + 2).min(area.height);
    let zona = Rect {
        x: area.x + (area.width - ancho) / 2,
        y: area.y + (area.height - alto) / 2,
        width: ancho,
        height: alto,
    };
    frame.render_widget(Clear, zona);
    frame.render_widget(
        Paragraph::new(lineas).wrap(Wrap { trim: false }).block(
            Block::bordered()
                .border_style(tema::aviso())
                .title(" Escanear la red local "),
        ),
        zona,
    );
}
