//! Dibujado de la interfaz: cabecera fija, menú lateral, contenido y barra
//! de atajos.

mod piezas;
mod secciones;
pub mod simbolos;
mod tema;

use chrono::Local;
use jomar_core::alerts::{self, Alerta};
use jomar_core::pool::Estado;
use ratatui::backend::TestBackend;
use ratatui::buffer::Buffer;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Clear, List, ListItem, ListState, Paragraph};
use ratatui::{Frame, Terminal};

use crate::app::{App, Foco, Seccion};
use crate::sondas::{Datos, id};

const ANCHO_MINIMO: u16 = 80;
const ALTO_MINIMO: u16 = 20;
const ANCHO_MENU: u16 = 24;

pub fn dibujar(frame: &mut Frame, app: &mut App) {
    let area = frame.area();
    if area.width < ANCHO_MINIMO || area.height < ALTO_MINIMO {
        let por = simbolos::actual().por;
        let aviso = format!(
            "Amplía la ventana (mínimo {ANCHO_MINIMO}{por}{ALTO_MINIMO}, ahora {}{por}{})",
            area.width, area.height
        );
        frame.render_widget(Paragraph::new(aviso), area);
        return;
    }

    // Fuera de Windows Terminal, si está instalado, el pie gana una línea
    // con la invitación a pasarse a él.
    let alto_pie = if app.ofrecer_wt { 2 } else { 1 };
    let [cabecera, cuerpo, pie] = Layout::vertical([
        Constraint::Length(3),
        Constraint::Min(0),
        Constraint::Length(alto_pie),
    ])
    .areas(area);
    let [menu, contenido] =
        Layout::horizontal([Constraint::Length(ANCHO_MENU), Constraint::Min(0)]).areas(cuerpo);

    dibujar_cabecera(frame, cabecera, app);
    dibujar_menu(frame, menu, app);
    dibujar_contenido(frame, contenido, app);
    dibujar_pie(frame, pie, app);

    if app.ayuda {
        dibujar_ayuda(frame, area);
    }
    if app.confirmacion.is_some() {
        dibujar_confirmacion(frame, area, app);
    }
    if app.escaner.confirmando() {
        secciones::escaner::dibujar_confirmacion(frame, area, app);
    }
}

fn dibujar_cabecera(frame: &mut Frame, area: Rect, app: &App) {
    let bloque = Block::bordered().border_style(tema::tenue());
    let interior = bloque.inner(area);
    frame.render_widget(bloque, area);

    let separador = || Span::styled(" │ ", tema::tenue());
    let insignia = if app.admin {
        Span::styled(" ADMIN ", tema::marca())
    } else {
        Span::styled("SIN ADMIN", tema::aviso())
    };
    let union = match app.sonda(id::UNION) {
        Estado::Lista { datos, .. } => match datos.as_ref() {
            Datos::Union(union) => Span::raw(union.resumen()),
            _ => Span::styled("unión desconocida", tema::tenue()),
        },
        Estado::Fallida { .. } => Span::styled("unión desconocida", tema::tenue()),
        Estado::Pendiente | Estado::Ejecutando { .. } => Span::styled(
            format!("unión: {}", simbolos::actual().elipsis),
            tema::tenue(),
        ),
    };
    let izquierda = Line::from(vec![
        Span::styled(
            format!(" JOMAR-DIAG v{} ", env!("CARGO_PKG_VERSION")),
            tema::marca(),
        ),
        Span::raw(" "),
        Span::styled(app.equipo.clone(), tema::negrita()),
        separador(),
        Span::raw(app.usuario.clone()),
        separador(),
        insignia,
        separador(),
        union,
    ]);
    // A la derecha, las sondas que siguen trabajando y la hora.
    let activas = app.sondas_activas();
    let trabajando = match activas {
        0 => String::new(),
        1 => "1 sonda en curso  ".to_string(),
        n => format!("{n} sondas en curso  "),
    };
    let hora = Local::now().format("%d/%m/%Y %H:%M:%S ").to_string();
    let ancho_derecha = (trabajando.chars().count() + hora.chars().count()) as u16;
    let [zona_izquierda, zona_derecha] =
        Layout::horizontal([Constraint::Min(0), Constraint::Length(ancho_derecha)]).areas(interior);
    frame.render_widget(Paragraph::new(izquierda), zona_izquierda);
    frame.render_widget(
        Paragraph::new(Line::from(vec![
            Span::styled(trabajando, tema::acento()),
            Span::raw(hora),
        ])),
        zona_derecha,
    );
}

fn estilo_borde(con_foco: bool) -> ratatui::style::Style {
    if con_foco {
        tema::acento()
    } else {
        tema::tenue()
    }
}

fn dibujar_menu(frame: &mut Frame, area: Rect, app: &App) {
    let con_foco = app.foco == Foco::Menu;
    let elementos: Vec<ListItem> = Seccion::TODAS
        .iter()
        .enumerate()
        .map(|(i, s)| ListItem::new(format!("{:>2} {}", i + 1, s.titulo())))
        .collect();
    let lista = List::new(elementos)
        .block(
            Block::bordered()
                .border_style(estilo_borde(con_foco))
                .title(" Secciones "),
        )
        .highlight_style(if con_foco {
            tema::seleccion()
        } else {
            tema::seleccion_inactiva()
        });
    let mut estado = ListState::default().with_selected(Some(app.seccion.indice()));
    frame.render_stateful_widget(lista, area, &mut estado);
}

fn dibujar_contenido(frame: &mut Frame, area: Rect, app: &mut App) {
    let bloque = Block::bordered()
        .border_style(estilo_borde(app.foco == Foco::Contenido))
        .title(Span::styled(
            format!(" {} ", app.seccion.titulo()),
            tema::titulo(),
        ));
    let interior = bloque.inner(area);
    frame.render_widget(bloque, area);
    // Un carácter de margen lateral: el texto pegado al marco se lee peor.
    let interior = Rect {
        x: interior.x + 1,
        width: interior.width.saturating_sub(2),
        ..interior
    };
    // Las seis primeras secciones viven de los datos en vivo: si su hilo no
    // pudo arrancar, se explica aquí en lugar de dejar «Recogiendo datos…».
    if app.vivo.is_none()
        && app.seccion.indice() <= Seccion::Red.indice()
        && let Some(motivo) = &app.fallo_vivo
    {
        piezas::error(frame, interior, motivo);
        return;
    }
    dibujar_seccion(frame, interior, app);
}

/// Dibuja el contenido de la sección actual, sin marcos.
fn dibujar_seccion(frame: &mut Frame, interior: Rect, app: &mut App) {
    match app.seccion {
        Seccion::Resumen => secciones::resumen::dibujar(frame, interior, app),
        Seccion::Cpu => secciones::cpu::dibujar(frame, interior, app),
        Seccion::Memoria => secciones::memoria::dibujar(frame, interior, app),
        Seccion::Discos => secciones::discos::dibujar(frame, interior, app),
        Seccion::Procesos => secciones::procesos::dibujar(frame, interior, app),
        Seccion::Red => secciones::red::dibujar(frame, interior, app),
        Seccion::Escaner => secciones::escaner::dibujar(frame, interior, app),
        Seccion::Dominio => secciones::dominio::dibujar(frame, interior, app),
        Seccion::Usuarios => secciones::usuarios::dibujar(frame, interior, app),
        Seccion::Seguridad => secciones::seguridad::dibujar(frame, interior, app),
        Seccion::Hardware => secciones::hardware::dibujar(frame, interior, app),
        Seccion::Software => secciones::software::dibujar(frame, interior, app),
        Seccion::Servicios => secciones::servicios::dibujar(frame, interior, app),
        Seccion::Eventos => secciones::eventos::dibujar(frame, interior, app),
        Seccion::Exportar => secciones::exportar::dibujar(frame, interior, app),
    }
}

/// Texto que el informe quita de la sección Software.
pub const INVITACION_BUSCAR: &str = secciones::software::INVITACION_BUSCAR;

/// Alto del lienzo con el que se mide una sección antes de volcarla.
const ALTO_DE_MEDIDA: u16 = 60;

/// Alertas vigentes, las mismas que enseña el panel del resumen. Sin datos
/// en vivo solo cuentan las que salen de las sondas.
pub fn alertas(app: &App) -> Vec<Alerta> {
    let vacia = crate::live::Instantanea::default();
    let entrada = match &app.vivo {
        Some(vivo) => secciones::resumen::entrada_alertas(app, vivo),
        None => {
            let mut entrada = secciones::resumen::entrada_alertas(app, &vacia);
            // Una instantánea vacía no dice nada de la RAM ni del tiempo
            // encendido.
            entrada.ram_pct = None;
            entrada.segundos_encendido = None;
            entrada.cpu_alta_segundos = None;
            entrada
        }
    };
    alerts::evaluar(&entrada)
}

fn pintar_seccion(app: &mut App, ancho: u16, alto: u16) -> Option<String> {
    let mut terminal = Terminal::new(TestBackend::new(ancho, alto)).ok()?;
    terminal
        .draw(|frame| dibujar_seccion(frame, frame.area(), app))
        .ok()?;
    Some(a_texto(terminal.backend().buffer()))
}

/// Contenido completo de una sección como líneas de texto, tal como se ve
/// en pantalla pero sin límite de alto. Lo usa el informe; no altera lo
/// que el usuario tiene en pantalla.
pub fn seccion_a_texto(app: &mut App, seccion: Seccion, ancho: u16) -> Vec<String> {
    let indice = seccion.indice();
    let seccion_anterior = std::mem::replace(&mut app.seccion, seccion);
    let desplazamiento_anterior = app.desplazamiento[indice];
    // Una búsqueda a medias en Software no debe recortar el informe.
    let busqueda = std::mem::take(&mut app.software);

    // Primera pasada para medir: pidiendo «el final», el dibujado deja en
    // el desplazamiento cuántas líneas no han cabido.
    app.desplazamiento[indice] = usize::MAX;
    let mut texto = pintar_seccion(app, ancho, ALTO_DE_MEDIDA);
    let ocultas = app.desplazamiento[indice];
    app.desplazamiento[indice] = 0;
    if ocultas > 0 && ocultas != usize::MAX {
        let alto = u16::try_from(usize::from(ALTO_DE_MEDIDA) + ocultas).unwrap_or(u16::MAX);
        texto = pintar_seccion(app, ancho, alto);
    }

    app.seccion = seccion_anterior;
    app.desplazamiento[indice] = desplazamiento_anterior;
    app.software = busqueda;

    let mut lineas: Vec<String> = texto
        .unwrap_or_default()
        .lines()
        .map(str::to_owned)
        .collect();
    while lineas.last().is_some_and(|linea| linea.trim().is_empty()) {
        lineas.pop();
    }
    lineas
}

fn atajos(pares: &[(&str, &str)]) -> Line<'static> {
    let mut tramos = Vec::with_capacity(pares.len() * 2);
    for (tecla, accion) in pares {
        tramos.push(Span::styled(format!(" {tecla}"), tema::titulo()));
        tramos.push(Span::styled(format!(" {accion} "), tema::tenue()));
    }
    Line::from(tramos)
}

/// Invitación fija a reabrir la herramienta en Windows Terminal.
pub const AVISO_WT: &str = "Pulsa w para abrir en Windows Terminal";

fn dibujar_pie(frame: &mut Frame, area: Rect, app: &App) {
    let area = if app.ofrecer_wt && area.height > 1 {
        let [invitacion, resto] =
            Layout::vertical([Constraint::Length(1), Constraint::Length(1)]).areas(area);
        frame.render_widget(
            Paragraph::new(Span::styled(format!(" {AVISO_WT}"), tema::aviso())),
            invitacion,
        );
        resto
    } else {
        area
    };
    let s = simbolos::actual();
    let flechas = format!("{}{}", s.arriba, s.abajo);
    let flechas_y_paginas = format!("{flechas} PgUp PgDn");
    if let Some(aviso) = app.aviso() {
        frame.render_widget(
            Paragraph::new(Span::styled(format!(" {aviso}"), tema::aviso())),
            area,
        );
        return;
    }
    let mut pares: Vec<(&str, &str)> = if app.editando_filtro() {
        vec![("Enter", "aplicar"), ("Esc", "quitar filtro")]
    } else if app.seccion == Seccion::Escaner && app.escaner.en_curso() {
        vec![
            ("Esc", "cancelar el escaneo"),
            ("?", "ayuda"),
            ("q", "salir"),
        ]
    } else if app.seccion == Seccion::Escaner && app.foco == Foco::Contenido {
        if app.escaner.resultado.is_some() {
            vec![
                (&flechas, "mover"),
                ("Enter", "detalle"),
                ("/", "filtrar"),
                ("i m f n t p l", "ordenar"),
                ("s", "escanear"),
                ("Esc", "menú"),
                ("?", "ayuda"),
                ("q", "salir"),
            ]
        } else {
            vec![
                ("s", "escanear"),
                ("d", "a fondo"),
                ("v", "virtuales"),
                ("Esc", "menú"),
                ("?", "ayuda"),
                ("q", "salir"),
            ]
        }
    } else if app.foco == Foco::Menu && app.seccion == Seccion::Escaner {
        vec![
            (&flechas, "sección"),
            ("Enter", "entrar"),
            ("s", "escanear"),
            ("d", "a fondo"),
            ("e", "exportar"),
            ("?", "ayuda"),
            ("q", "salir"),
        ]
    } else if app.foco == Foco::Menu {
        vec![
            (&flechas, "sección"),
            ("Enter", "entrar"),
            ("1-9", "saltar"),
            ("r", "refrescar"),
            ("e", "exportar"),
            ("?", "ayuda"),
            ("q", "salir"),
        ]
    } else if app.seccion == Seccion::Procesos {
        vec![
            (&flechas, "mover"),
            ("/", "filtrar"),
            ("c m n p", "ordenar"),
            ("k", "finalizar"),
            ("Esc", "menú"),
            ("?", "ayuda"),
            ("q", "salir"),
        ]
    } else if app.seccion == Seccion::Exportar {
        vec![
            ("Enter", "generar informe"),
            ("o", "abrir carpeta"),
            ("Esc", "menú"),
            ("?", "ayuda"),
            ("q", "salir"),
        ]
    } else if app.seccion == Seccion::Software {
        vec![
            (&flechas_y_paginas, "desplazar"),
            ("/", "buscar"),
            ("Esc", "menú"),
            ("e", "exportar"),
            ("?", "ayuda"),
            ("q", "salir"),
        ]
    } else {
        vec![
            (&flechas_y_paginas, "desplazar"),
            ("Esc", "menú"),
            ("e", "exportar"),
            ("?", "ayuda"),
            ("q", "salir"),
        ]
    };
    // Mientras no se sea administrador, la forma de serlo está siempre a la
    // vista (salvo al escribir el filtro, donde la «a» es una letra más).
    if !app.admin && !app.editando_filtro() {
        let antes_de_ayuda = pares.len().saturating_sub(2);
        pares.insert(antes_de_ayuda, ("a", "admin"));
    }
    let linea = atajos(&pares);
    frame.render_widget(Paragraph::new(linea), area);
}

/// Rectángulo centrado de tamaño fijo, recortado al área disponible.
fn centrado(area: Rect, ancho: u16, alto: u16) -> Rect {
    let ancho = ancho.min(area.width);
    let alto = alto.min(area.height);
    Rect {
        x: area.x + (area.width - ancho) / 2,
        y: area.y + (area.height - alto) / 2,
        width: ancho,
        height: alto,
    }
}

fn dibujar_ayuda(frame: &mut Frame, area: Rect) {
    let s = simbolos::actual();
    let moverse = format!("{} {}  j k", s.arriba, s.abajo);
    let entrar = format!("Enter  {}", s.derecha);
    let volver = format!("Esc  {}", s.izquierda);
    let atajos: [(&str, &str); 21] = [
        (&moverse, "Moverse por el menú o desplazar el contenido"),
        (&entrar, "Entrar en el contenido de la sección"),
        (&volver, "Volver al menú"),
        ("1 - 9", "Saltar a una sección"),
        ("PgUp PgDn", "Desplazar una página"),
        ("Inicio Fin", "Ir al principio o al final"),
        ("r", "Refrescar la sección"),
        ("e", "Generar el informe (.txt y .json)"),
        ("o", "Abrir la carpeta del último informe"),
        ("a", "Relanzar como administrador"),
        ("w", "Abrir en Windows Terminal (si está instalado)"),
        ("?", "Mostrar esta ayuda"),
        ("q", "Salir"),
        ("", ""),
        ("/", "Procesos: filtrar por nombre o PID"),
        (
            "c m n p",
            "Procesos: ordenar por CPU, memoria, nombre o PID",
        ),
        (
            "k",
            "Procesos: finalizar el seleccionado (pide confirmación)",
        ),
        ("/", "Software: buscar por programa o editor"),
        (
            "s  d",
            "Escáner: escanear la red (d: a fondo); pide confirmación",
        ),
        ("v", "Escáner: incluir o no las redes virtuales y de VPN"),
        (
            "i m f n t p l",
            "Escáner: ordenar por IP, MAC, fabricante, nombre, tipo, etc.",
        ),
    ];
    let lineas: Vec<Line> = atajos
        .iter()
        .map(|(tecla, accion)| {
            Line::from(vec![
                Span::styled(format!(" {tecla:<14}"), tema::titulo()),
                Span::raw(format!("{accion} ")),
            ])
        })
        .collect();
    let zona = centrado(area, 76, lineas.len() as u16 + 2);
    frame.render_widget(Clear, zona);
    frame.render_widget(
        Paragraph::new(lineas).block(
            Block::bordered()
                .border_style(tema::acento())
                .title(" Ayuda ")
                .title_bottom(Line::from(" Esc para cerrar ").right_aligned()),
        ),
        zona,
    );
}

fn dibujar_confirmacion(frame: &mut Frame, area: Rect, app: &App) {
    let Some(confirmacion) = &app.confirmacion else {
        return;
    };
    let lineas = vec![
        Line::raw(""),
        Line::from(vec![
            Span::raw(" ¿Finalizar "),
            Span::styled(confirmacion.nombre.clone(), tema::negrita()),
            Span::raw(format!(" (PID {})? ", confirmacion.pid)),
        ]),
        Line::raw(" Se perderán los datos que no haya guardado."),
        Line::raw(""),
        Line::from(vec![
            Span::styled(" s", tema::critico()),
            Span::raw(" sí, finalizar    "),
            Span::styled("n", tema::titulo()),
            Span::raw(" no, cancelar"),
        ]),
    ];
    let zona = centrado(area, 64, lineas.len() as u16 + 2);
    frame.render_widget(Clear, zona);
    frame.render_widget(
        Paragraph::new(lineas).block(
            Block::bordered()
                .border_style(tema::critico())
                .title(" Finalizar proceso "),
        ),
        zona,
    );
}

/// Convierte un búfer de pantalla en texto plano (para `--volcado` y tests).
pub fn a_texto(buffer: &Buffer) -> String {
    let area = buffer.area;
    let mut texto = String::new();
    for y in area.top()..area.bottom() {
        let mut fila = String::new();
        for x in area.left()..area.right() {
            fila.push_str(buffer[(x, y)].symbol());
        }
        texto.push_str(fila.trim_end());
        texto.push('\n');
    }
    texto
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc;

    use super::*;
    use std::sync::Arc;
    use std::time::Duration;

    use jomar_core::error::ErrorSonda;

    use crate::app::pruebas::{
        SondaFija, app_con_datos, app_con_sondas, app_de_ejemplo, conexiones,
    };
    use crate::app::{Confirmacion, Foco};
    use crate::sondas::id;

    fn pintar(app: &mut App, ancho: u16, alto: u16) -> String {
        let mut terminal =
            Terminal::new(TestBackend::new(ancho, alto)).expect("terminal de pruebas");
        terminal
            .draw(|frame| dibujar(frame, app))
            .expect("dibujado");
        a_texto(terminal.backend().buffer())
    }

    #[test]
    fn todas_las_secciones_se_dibujan_en_varios_tamanos() {
        let (mut app, _rx) = app_con_datos();
        for (ancho, alto) in [(80, 20), (100, 30), (120, 36), (200, 60)] {
            for foco in [Foco::Menu, Foco::Contenido] {
                app.foco = foco;
                for seccion in Seccion::TODAS {
                    app.seccion = seccion;
                    let texto = pintar(&mut app, ancho, alto);
                    assert!(texto.contains("JOMAR-DIAG"), "{seccion:?} {ancho}×{alto}");
                    assert!(
                        texto.contains(seccion.titulo()),
                        "{seccion:?} {ancho}×{alto}"
                    );
                }
            }
        }
    }

    #[test]
    fn sin_datos_muestra_que_esta_recogiendo() {
        let (tx, _rx) = mpsc::channel();
        let mut app = App::new(tx, Vec::new(), false).expect("crear la aplicación");
        for seccion in &Seccion::TODAS[..6] {
            app.seccion = *seccion;
            assert!(pintar(&mut app, 100, 30).contains("Recogiendo datos"));
        }
    }

    #[test]
    fn ventana_pequena_pide_ampliar_sin_fallar() {
        let (mut app, _rx) = app_con_datos();
        pintar(&mut app, 1, 1);
        for (ancho, alto) in [(40, 10), (79, 30), (120, 19)] {
            assert!(pintar(&mut app, ancho, alto).contains("Amplía la ventana"));
        }
    }

    #[test]
    fn resumen_muestra_alertas_de_los_datos_en_vivo() {
        let (mut app, _rx) = app_con_datos();
        let texto = pintar(&mut app, 120, 36);
        assert!(texto.contains("Memoria RAM al 94 %"), "{texto}");
        assert!(texto.contains("Disco C: casi lleno"), "{texto}");
        assert!(texto.contains("20 días sin reiniciar"), "{texto}");
    }

    #[test]
    fn procesos_muestra_tabla_detalle_y_dialogos() {
        let (mut app, _rx) = app_con_datos();
        app.seccion = Seccion::Procesos;
        app.foco = Foco::Contenido;
        let texto = pintar(&mut app, 120, 36);
        assert!(texto.contains("chrome.exe"));
        assert!(texto.contains("añadir-ñ.exe"));
        assert!(texto.contains("C:\\Program Files\\chrome.exe"));

        app.confirmacion = Some(Confirmacion {
            pid: 1200,
            nombre: "chrome.exe".into(),
        });
        assert!(pintar(&mut app, 120, 36).contains("¿Finalizar chrome.exe (PID 1200)?"));
        app.confirmacion = None;
        app.ayuda = true;
        assert!(pintar(&mut app, 120, 36).contains("Relanzar como administrador"));
    }

    fn red_con(respuesta: Result<crate::sondas::Datos, ErrorSonda>) -> String {
        let (mut app, _rx) = app_con_sondas(vec![Arc::new(SondaFija {
            id: id::CONECTIVIDAD,
            respuesta,
        })]);
        app.seccion = Seccion::Red;
        let antes = pintar(&mut app, 120, 36);
        assert!(antes.contains("pendiente"), "{antes}");
        app.lanzar_sondas();
        assert!(app.esperar_sondas(Duration::from_secs(10)));
        pintar(&mut app, 120, 36)
    }

    #[test]
    fn red_muestra_la_conectividad_con_latencias_y_fallos() {
        let texto = red_con(Ok(conexiones()));
        assert!(texto.contains("login.microsoftonline.com:443"), "{texto}");
        assert!(texto.contains("23 ms"), "{texto}");
        assert!(texto.contains("tiempo de espera agotado"), "{texto}");
    }

    #[test]
    fn una_sonda_fallida_muestra_el_error_en_su_panel() {
        let texto = red_con(Err(ErrorSonda::Fallo("sin acceso a la red".into())));
        assert!(texto.contains("error: sin acceso a la red"), "{texto}");
        // El resto de la sección sigue ahí.
        assert!(texto.contains("Ethernet"), "{texto}");

        let texto = red_con(Err(ErrorSonda::RequiereAdmin));
        assert!(texto.contains("requiere administrador"), "{texto}");
        assert!(!texto.contains("error:"), "{texto}");
    }

    fn seccion_de_ejemplo(seccion: Seccion) -> String {
        let (mut app, _rx) = app_de_ejemplo();
        app.seccion = seccion;
        // Alto de sobra para que quepa la sección entera sin desplazar.
        pintar(&mut app, 140, 90)
    }

    #[test]
    fn la_cabecera_muestra_union_e_insignia() {
        let (mut app, _rx) = app_de_ejemplo();
        let texto = pintar(&mut app, 120, 36);
        assert!(texto.contains("Entra √ Jomar"), "{texto}");
        assert!(texto.contains("SIN ADMIN"), "{texto}");
        app.admin = true;
        let texto = pintar(&mut app, 120, 36);
        assert!(texto.contains(" ADMIN "), "{texto}");
        assert!(!texto.contains("SIN ADMIN"), "{texto}");
    }

    #[test]
    fn dominio_muestra_entra_y_mdm() {
        let texto = seccion_de_ejemplo(Seccion::Dominio);
        for esperado in [
            "Grupo de trabajo (sin dominio)",
            "√ Unido",
            "Jomar",
            "11111111-2222-3333-4444-555555555555",
            "sistemas@jomar.example",
            "√ Inscrito en MDM",
            "enrollment.manage.microsoft.com",
        ] {
            assert!(texto.contains(esperado), "falta «{esperado}» en:\n{texto}");
        }
    }

    #[test]
    fn usuarios_muestra_cuentas_sesiones_administradores_y_perfiles() {
        let texto = seccion_de_ejemplo(Seccion::Usuarios);
        for esperado in [
            "AzureAD\\MaríaPeña",
            "S-1-12-1-1111-2222-3333-4444",
            "Console",
            "Administrador",
            "desactivada",
            "no caduca",
            "no obligatoria",
            "EQUIPO\\soporte",
            "(cuenta sin resolver)",
            "C:\\Users\\MaríaPeña",
            "en uso",
        ] {
            assert!(texto.contains(esperado), "falta «{esperado}» en:\n{texto}");
        }
    }

    #[test]
    fn seguridad_muestra_todos_los_apartados() {
        let texto = seccion_de_ejemplo(Seccion::Seguridad);
        for esperado in [
            "Protección en tiempo real",
            "desactivado",
            "(hace 12 días)",
            "Windows Defender",
            "desactualizado",
            "Público",
            "C: (sistema)",
            "sin protección",
            "notificar siempre",
            "Reinicio pendiente",
            "Windows Update necesita reiniciar",
            "AMD",
            "KB5031356",
        ] {
            assert!(texto.contains(esperado), "falta «{esperado}» en:\n{texto}");
        }
    }

    #[test]
    fn las_sondas_alimentan_las_alertas_del_resumen() {
        let texto = seccion_de_ejemplo(Seccion::Resumen);
        for esperado in [
            "Defender: protección en tiempo real desactivada",
            "Firewall desactivado: Público",
            "Hay un reinicio pendiente",
            // Solo el disco fijo: el extraíble sin cifrar no es una alerta.
            "BitLocker desactivado en C:",
        ] {
            assert!(texto.contains(esperado), "falta «{esperado}» en:\n{texto}");
        }
        assert!(!texto.contains("C:, E:"), "{texto}");
    }

    #[test]
    fn red_muestra_configuracion_wifi_unidades_proxy_y_puertos() {
        let texto = seccion_de_ejemplo(Seccion::Red);
        for esperado in [
            "Intel(R) Ethernet I219-V",
            "Puerta enlace  192.168.1.1",
            "DNS            192.168.1.1, 1.1.1.1",
            "activado (servidor 192.168.1.1)",
            "jomar.example",
            "Intel(R) Wi-Fi 6 AX201  conectado",
            "JOMAR-Oficina",
            "▄▄▄▄▄▄▄▄▄▄ 48 %",
            "Wi-Fi 6 (802.11ax) · WPA2-Personal",
            "↓ 867 Mbps · ↑ 433 Mbps",
            "AA:BB:CC:DD:EE:FF",
            "S:  \\\\servidor\\compartido  conectada · se reconecta al iniciar sesión",
            "Z:  \\\\nas\\copias  sin conectar",
            "conexión directa",
            "proxy.jomar.example:8080",
            "<local>",
            "445  System",
            "red: 0.0.0.0, ::",
            "5939  (proceso desconocido)",
            "solo este equipo: 127.0.0.1",
        ] {
            assert!(texto.contains(esperado), "falta «{esperado}» en:\n{texto}");
        }
        // Sin elevar no se avisa de las unidades de otra sesión.
        assert!(!texto.contains("Como administrador"), "{texto}");
    }

    #[test]
    fn red_explica_la_falta_de_wifi_y_de_unidades() {
        use crate::sondas::Datos;

        let sondas = crate::app::pruebas::sondas_de_ejemplo()
            .into_iter()
            .map(|sonda| -> crate::sondas::Sonda {
                let respuesta = match sonda.id() {
                    id::WIFI => Ok(Datos::Wifi(Vec::new())),
                    id::UNIDADES_RED => Ok(Datos::UnidadesRed(Vec::new())),
                    id::CONFIG_RED => Ok(Datos::ConfigRed(Vec::new())),
                    _ => return sonda,
                };
                Arc::new(SondaFija {
                    id: sonda.id(),
                    respuesta,
                })
            })
            .collect();
        let (mut app, _rx) = app_con_sondas(sondas);
        app.lanzar_sondas();
        assert!(app.esperar_sondas(Duration::from_secs(10)));
        app.seccion = Seccion::Red;
        app.admin = true;
        let texto = pintar(&mut app, 140, 90);
        for esperado in [
            "no tiene adaptador Wi-Fi",
            "No hay unidades de red.",
            "Como administrador no se ven las unidades",
            "Ningún adaptador tiene dirección IP",
        ] {
            assert!(texto.contains(esperado), "falta «{esperado}» en:\n{texto}");
        }
    }

    #[test]
    fn hardware_muestra_equipo_memoria_video_bateria_e_impresoras() {
        let texto = seccion_de_ejemplo(Seccion::Hardware);
        for esperado in [
            "ThinkPad E15 Gen 4",
            "PF3ABC12",
            "portátil",
            "LENOVO · R1SET60W · 2026-03-14",
            "LENOVO · 21E6S0A100",
            "12th Gen Intel(R) Core(TM) i5-1235U",
            "10 núcleos · 12 hilos",
            "8,0 GB en 1 módulo(s) · 2 ranuras, 1 libres · máximo 32,0 GB",
            "DDR4 · SODIMM · 3200 MHz",
            "Samsung · M471A1G44AB0-CWE · serie 1A2B3C4D",
            "Intel(R) Iris(R) Xe Graphics",
            "1920 x 1080 a 60 Hz",
            "controlador 31.0.101.5186 · 2026-01-20",
            "Dell · DELL U2422H",
            "serie 7XK2M93 · año 2023",
            "76 %",
            "55 %",
            "24750 de 45000 mWh de fábrica",
            "612",
            "HP LaserJet Oficina  predeterminada  sin conexión",
            "en red: TCP/IP 192.168.1.50 · puerto IP_192.168.1.50",
            "detenido porque ha notificado problemas (código 43)",
            "desactivado (código 22)",
        ] {
            assert!(texto.contains(esperado), "falta «{esperado}» en:\n{texto}");
        }
        // Solo el dispositivo averiado cuenta para la alerta del resumen.
        let texto = seccion_de_ejemplo(Seccion::Resumen);
        assert!(texto.contains("1 dispositivo(s) con error"), "{texto}");
    }

    #[test]
    fn hardware_explica_lo_que_no_hay() {
        use crate::sondas::Datos;
        use jomar_core::types::{Bateria, MemoriaFisica};

        let sondas = crate::app::pruebas::sondas_de_ejemplo()
            .into_iter()
            .map(|sonda| -> crate::sondas::Sonda {
                let respuesta = match sonda.id() {
                    id::BATERIAS => Ok(Datos::Baterias(vec![Bateria {
                        nombre: "BAT0".into(),
                        carga_pct: None,
                        estado: "cargando".into(),
                        diseno_mwh: None,
                        plena_mwh: None,
                        ciclos: None,
                        detalle_requiere_admin: true,
                    }])),
                    id::IMPRESORAS => Ok(Datos::Impresoras(Vec::new())),
                    id::DISPOSITIVOS => Ok(Datos::Dispositivos(Vec::new())),
                    id::MEMORIA_FISICA => Ok(Datos::MemoriaFisica(MemoriaFisica {
                        ranuras: None,
                        maximo: None,
                        modulos: Vec::new(),
                    })),
                    _ => return sonda,
                };
                Arc::new(SondaFija {
                    id: sonda.id(),
                    respuesta,
                })
            })
            .collect();
        let (mut app, _rx) = app_con_sondas(sondas);
        app.lanzar_sondas();
        assert!(app.esperar_sondas(Duration::from_secs(10)));
        app.seccion = Seccion::Hardware;
        let texto = pintar(&mut app, 140, 90);
        for esperado in [
            "Windows no informa de los módulos",
            "carga desconocida",
            "requiere administrador",
            "No hay impresoras instaladas.",
            "√ Ningún dispositivo con problemas.",
        ] {
            assert!(texto.contains(esperado), "falta «{esperado}» en:\n{texto}");
        }
    }

    #[test]
    fn software_muestra_windows_office_y_programas() {
        let texto = seccion_de_ejemplo(Seccion::Software);
        for esperado in [
            "Microsoft Windows 11 Pro",
            "24H2 · compilación 26100.2314 · 64 bits",
            "Professional",
            "2025-01-10",
            "√ activado  licencia OEM (de fábrica) · clave acabada en 3V66T",
            "Aplicaciones de Microsoft 365 para negocios",
            "16.0.18129.20158",
            "Canal actual",
            "x64 · es-es",
            "desactivadas",
            "Pulsa / para buscar   3 programas",
            "7-Zip 24.08 (x64)",
            "Google Chrome",
            "Google LLC",
            "2026-11-02",
            "usuario",
        ] {
            assert!(texto.contains(esperado), "falta «{esperado}» en:\n{texto}");
        }
        // Sin elevar, el pie de la sección ofrece la búsqueda.
        let (mut app, _rx) = app_de_ejemplo();
        app.seccion = Seccion::Software;
        app.foco = Foco::Contenido;
        let texto = pintar(&mut app, 120, 36);
        assert!(texto.contains("/ buscar"), "{texto}");
    }

    #[test]
    fn la_busqueda_de_software_deja_solo_los_programas_que_coinciden() {
        let (mut app, _rx) = app_de_ejemplo();
        app.seccion = Seccion::Software;
        app.foco = Foco::Contenido;
        app.software.editando_filtro = true;
        app.software.filtro = "goo".into();
        let texto = pintar(&mut app, 120, 36);
        assert!(texto.contains("Buscar: goo"), "{texto}");
        assert!(texto.contains("1 de 3 programas"), "{texto}");
        assert!(texto.contains("Google Chrome"), "{texto}");
        assert!(!texto.contains("7-Zip"), "{texto}");
        // Al buscar se ocultan Windows y Microsoft 365.
        assert!(!texto.contains("Canal actual"), "{texto}");
        // Mientras se escribe, el pie no ofrece «a admin»: es una letra más.
        let pie = texto.lines().last().expect("pie");
        assert!(
            pie.contains("Enter aplicar") && !pie.contains(" a admin "),
            "{pie}"
        );

        app.software.filtro = "nada que coincida".into();
        let texto = pintar(&mut app, 120, 36);
        assert!(texto.contains("Ningún programa coincide"), "{texto}");
    }

    #[test]
    fn software_explica_la_falta_de_office_y_de_licencia() {
        use crate::sondas::Datos;

        let sondas = crate::app::pruebas::sondas_de_ejemplo()
            .into_iter()
            .map(|sonda| -> crate::sondas::Sonda {
                let respuesta = match sonda.id() {
                    id::OFFICE => Ok(Datos::Office(None)),
                    id::ACTIVACION => Err(ErrorSonda::RequiereAdmin),
                    _ => return sonda,
                };
                Arc::new(SondaFija {
                    id: sonda.id(),
                    respuesta,
                })
            })
            .collect();
        let (mut app, _rx) = app_con_sondas(sondas);
        app.lanzar_sondas();
        assert!(app.esperar_sondas(Duration::from_secs(10)));
        app.seccion = Seccion::Software;
        let texto = pintar(&mut app, 140, 90);
        assert!(texto.contains("No está instalado."), "{texto}");
        assert!(texto.contains("requiere administrador"), "{texto}");
        assert!(!texto.contains("error:"), "{texto}");
    }

    #[test]
    fn servicios_muestra_fallos_inicio_y_tareas() {
        let texto = seccion_de_ejemplo(Seccion::Servicios);
        for esperado in [
            "! 1 servicio(s) terminaron con error; 1 detenidos por diseño.",
            "× Cola de impresión (Spooler)  detenido · terminó con el código 1067",
            "Servicio de Google Update (gupdate)  detenido · arranca bajo demanda",
            "OneDrive  registro del usuario",
            "OneDrive.exe\" /background",
            "Spotify  carpeta Inicio del usuario  desactivado",
            "\\Lenovo\\Vantage\\ActualizarControladores  lista  autor: Lenovo",
            "LenovoVantage.exe /update",
            "\\CopiaNocturna  desactivada",
        ] {
            assert!(texto.contains(esperado), "falta «{esperado}» en:\n{texto}");
        }
    }

    #[test]
    fn servicios_sin_nada_que_señalar() {
        use crate::sondas::Datos;

        let sondas = crate::app::pruebas::sondas_de_ejemplo()
            .into_iter()
            .map(|sonda| -> crate::sondas::Sonda {
                let respuesta = match sonda.id() {
                    id::SERVICIOS => Ok(Datos::Servicios(Vec::new())),
                    id::INICIO => Ok(Datos::Inicio(Vec::new())),
                    id::TAREAS => Err(ErrorSonda::RequiereAdmin),
                    _ => return sonda,
                };
                Arc::new(SondaFija {
                    id: sonda.id(),
                    respuesta,
                })
            })
            .collect();
        let (mut app, _rx) = app_con_sondas(sondas);
        app.lanzar_sondas();
        assert!(app.esperar_sondas(Duration::from_secs(10)));
        app.seccion = Seccion::Servicios;
        let texto = pintar(&mut app, 140, 90);
        for esperado in [
            "√ Todos los servicios automáticos están en marcha.",
            "Ningún programa arranca con la sesión.",
            "requiere administrador",
        ] {
            assert!(texto.contains(esperado), "falta «{esperado}» en:\n{texto}");
        }
        assert!(!texto.contains("error:"), "{texto}");
    }

    #[test]
    fn eventos_muestra_apagados_y_errores_agrupados() {
        let texto = seccion_de_ejemplo(Seccion::Eventos);
        for esperado in [
            "pantallazo azul  (WER-SystemErrorReporting 1001)",
            "El equipo se reinició tras una comprobación de errores: 0x0000009f",
            "el equipo se reinició sin apagarse bien",
            "(Kernel-Power 41)",
            "× crítico Kernel-Power 41  1 vez",
            "! error   Service Control Manager 7031  12 veces",
            "El servicio Cola de impresión terminó de forma inesperada.",
            "! error   Application Error 1000  3 veces",
            "(Windows no tiene la descripción de este evento)",
        ] {
            assert!(texto.contains(esperado), "falta «{esperado}» en:\n{texto}");
        }
    }

    #[test]
    fn eventos_sin_nada_que_señalar() {
        use crate::sondas::Datos;

        let sondas = crate::app::pruebas::sondas_de_ejemplo()
            .into_iter()
            .map(|sonda| -> crate::sondas::Sonda {
                let respuesta = match sonda.id() {
                    id::APAGADOS | id::EVENTOS_SISTEMA => Ok(Datos::Eventos(Vec::new())),
                    id::EVENTOS_APLICACION => Err(ErrorSonda::RequiereAdmin),
                    _ => return sonda,
                };
                Arc::new(SondaFija {
                    id: sonda.id(),
                    respuesta,
                })
            })
            .collect();
        let (mut app, _rx) = app_con_sondas(sondas);
        app.lanzar_sondas();
        assert!(app.esperar_sondas(Duration::from_secs(10)));
        app.seccion = Seccion::Eventos;
        let texto = pintar(&mut app, 140, 90);
        for esperado in [
            "√ Ninguno en los últimos 30 días.",
            "√ Sin errores en las últimas 24 horas.",
            "requiere administrador",
        ] {
            assert!(texto.contains(esperado), "falta «{esperado}» en:\n{texto}");
        }
        assert!(!texto.contains("error:"), "{texto}");
    }

    #[test]
    fn exportar_muestra_destino_progreso_y_resultado() {
        use crate::app::Exportacion;
        use crate::app::pruebas::{CarpetaTemporal, esperar_exportacion};

        let temporal = CarpetaTemporal::nueva();
        let pen = temporal.0.join("pen");
        std::fs::write(&pen, b"x").expect("bloqueo");
        // Sondas sin lanzar: el progreso empieza en cero.
        let (mut app, _rx) = app_con_sondas(crate::app::pruebas::sondas_de_ejemplo());
        app.destinos = vec![pen.join("informes"), temporal.0.join("actual")];
        app.seccion = Seccion::Exportar;
        app.foco = Foco::Contenido;
        let total = app.ids_sondas().len();

        let texto = pintar(&mut app, 140, 40);
        for esperado in [
            "un .txt para leerlo y un .json para consolidar el inventario.".to_owned(),
            "Carpeta".to_owned(),
            "Si no se puede".to_owned(),
            "Todavía no se ha generado ningún informe".to_owned(),
            format!("0 de {total} sondas"),
            "Enter generar informe".to_owned(),
            "o abrir carpeta".to_owned(),
        ] {
            assert!(texto.contains(&esperado), "falta «{esperado}» en:\n{texto}");
        }

        app.exportacion = Exportacion::Recogiendo;
        assert!(pintar(&mut app, 140, 40).contains("Recogiendo los datos que faltan"));
        app.exportacion = Exportacion::Escribiendo;
        assert!(pintar(&mut app, 140, 40).contains("Escribiendo el informe"));

        app.exportacion = Exportacion::Inactiva;
        app.exportar();
        esperar_exportacion(&mut app);
        let texto = pintar(&mut app, 140, 40);
        for esperado in [
            "√ Informe guardado".to_owned(),
            ".txt".to_owned(),
            ".json".to_owned(),
            "No se pudo guardar en la carpeta prevista; se ha usado la alternativa.".to_owned(),
            "Generado sin administrador".to_owned(),
            "Pulsa o para abrir la carpeta".to_owned(),
        ] {
            assert!(texto.contains(&esperado), "falta «{esperado}» en:\n{texto}");
        }
        assert!(
            texto.contains(&temporal.0.join("actual").display().to_string()),
            "{texto}"
        );

        app.exportacion =
            Exportacion::Fallida("no se pudo escribir el informe: E:\\: acceso denegado".into());
        let texto = pintar(&mut app, 140, 40);
        assert!(
            texto.contains("× No se ha podido guardar el informe"),
            "{texto}"
        );
        assert!(texto.contains("acceso denegado"), "{texto}");
    }

    #[test]
    fn mientras_se_exporta_se_ve_la_sonda_en_curso() {
        use crate::app::Exportacion;
        use jomar_core::probe::{Contexto, Probe};
        use std::sync::Mutex;
        use std::sync::mpsc::{Receiver, Sender, channel};

        /// Sonda que no termina hasta que el test le da paso.
        struct Lenta(Mutex<Receiver<()>>);
        impl Probe<crate::sondas::Datos> for Lenta {
            fn id(&self) -> &'static str {
                id::ACTIVACION
            }
            fn ejecutar(&self, _c: &Contexto) -> Result<crate::sondas::Datos, ErrorSonda> {
                let _ = self.0.lock().map(|paso| paso.recv());
                Err(ErrorSonda::NoDisponible("prueba".into()))
            }
        }
        let (dar_paso, paso): (Sender<()>, Receiver<()>) = channel();
        let (mut app, _rx) = app_con_sondas(vec![Arc::new(Lenta(Mutex::new(paso)))]);
        app.exportar();
        // Hasta que la sonda arranca en su hilo.
        let limite = std::time::Instant::now() + Duration::from_secs(10);
        while app.progreso_sondas().en_curso.is_empty() {
            assert!(std::time::Instant::now() < limite, "la sonda no arranca");
            std::thread::sleep(Duration::from_millis(5));
        }
        app.tic();
        // Con una sonda sin terminar, la exportación espera y lo enseña.
        assert_eq!(app.exportacion, Exportacion::Recogiendo);
        let texto = pintar(&mut app, 140, 40);
        assert!(texto.contains("0 de 1 sondas"), "{texto}");
        assert!(texto.contains("En curso: Activación de Windows"), "{texto}");
        dar_paso.send(()).expect("dar paso");
        assert!(app.esperar_sondas(Duration::from_secs(10)));
    }

    /// Sección de ejemplo en la que algunas sondas responden otra cosa.
    fn seccion_con(seccion: Seccion, cambios: Vec<(&'static str, crate::sondas::Datos)>) -> String {
        let mut sondas = crate::app::pruebas::sondas_de_ejemplo();
        for (identificador, datos) in cambios {
            sondas.retain(|s| s.id() != identificador);
            sondas.push(Arc::new(SondaFija {
                id: identificador,
                respuesta: Ok(datos),
            }));
        }
        let (mut app, _rx) = app_con_sondas(sondas);
        app.lanzar_sondas();
        assert!(app.esperar_sondas(Duration::from_secs(10)));
        app.seccion = seccion;
        pintar(&mut app, 140, 90)
    }

    #[test]
    fn un_disco_sin_contadores_lo_dice_en_lugar_de_callar() {
        use crate::sondas::Datos;
        use jomar_core::types::FiabilidadDisco;

        let vacio = |id: &str, falta_por_admin| FiabilidadDisco {
            id: id.into(),
            temperatura_c: None,
            desgaste_pct: None,
            horas_encendido: None,
            errores_lectura: None,
            errores_escritura: None,
            errores_medio: None,
            apagados_bruscos: None,
            falta_por_admin,
        };
        let texto = seccion_con(
            Seccion::Discos,
            vec![(
                id::FIABILIDAD_DISCOS,
                Datos::FiabilidadDiscos(vec![vacio("0", false), {
                    // Un SATA sin elevar: solo llega la temperatura.
                    let mut parcial = vacio("1", true);
                    parcial.temperatura_c = Some(33);
                    parcial
                }]),
            )],
        );
        assert!(
            texto
                .contains("el disco no informa de estos contadores (temperatura, desgaste, horas)"),
            "{texto}"
        );
        assert!(
            texto.contains("33 °C · desgaste y horas: requiere administrador"),
            "{texto}"
        );
    }

    #[test]
    fn la_memoria_soldada_no_habla_de_ranuras() {
        use crate::sondas::Datos;
        use jomar_core::types::{MemoriaFisica, ModuloRam};

        let chip = ModuloRam {
            ranura: "DIMM 0".into(),
            capacidad: 4 * 1024 * 1024 * 1024,
            velocidad_mhz: Some(6400),
            tipo: "LPDDR5".into(),
            formato: String::new(),
            fabricante: String::new(),
            referencia: "MT62F1G32D4DR-031 WT".into(),
            serie: String::new(),
        };
        let texto = seccion_con(
            Seccion::Hardware,
            vec![(
                id::MEMORIA_FISICA,
                Datos::MemoriaFisica(MemoriaFisica {
                    ranuras: Some(4),
                    maximo: Some(64 * 1024 * 1024 * 1024),
                    modulos: vec![chip.clone(), chip.clone(), chip.clone(), chip],
                }),
            )],
        );
        assert!(
            texto.contains("16,0 GB  memoria soldada a la placa: no ampliable"),
            "{texto}"
        );
        assert!(
            texto.contains("4 × 4,0 GB  LPDDR5 · 6400 MHz  MT62F1G32D4DR-031 WT"),
            "{texto}"
        );
        for sobra in ["ranuras", "libres", "máximo", "DIMM 0"] {
            assert!(!texto.contains(sobra), "sobra «{sobra}» en:\n{texto}");
        }
    }

    #[test]
    fn usuarios_sin_dato_de_inicio_ni_de_contrasena() {
        let texto = seccion_de_ejemplo(Seccion::Usuarios);
        // Cuenta integrada desactivada, sin inicio ni perfil: una raya, no «nunca».
        let administrador = texto
            .lines()
            .find(|l| l.contains("Administrador") && l.contains("desactivada"))
            .expect("fila del administrador");
        assert!(
            administrador.contains("—") && !administrador.contains("nunca"),
            "{administrador}"
        );
        assert!(administrador.contains("hace 900 días"), "{administrador}");
        assert!(!texto.contains("nunca"), "{texto}");
    }

    #[test]
    fn el_ultimo_inicio_cae_al_uso_del_perfil_y_la_contrasena_sin_dato_va_con_raya() {
        use crate::sondas::Datos;
        use jomar_core::types::UsuarioLocal;

        let texto = seccion_con(
            Seccion::Usuarios,
            vec![(
                id::USUARIOS_LOCALES,
                Datos::UsuariosLocales(vec![UsuarioLocal {
                    nombre: "vinculada".into(),
                    nombre_completo: String::new(),
                    comentario: String::new(),
                    activo: true,
                    bloqueado: false,
                    administrador: true,
                    ultimo_inicio: None,
                    contrasena_dias: 0,
                    contrasena_caduca: false,
                    contrasena_obligatoria: true,
                    ultimo_uso_perfil: Some("2026-12-04 08:01".into()),
                }]),
            )],
        );
        let fila = texto
            .lines()
            .find(|l| l.contains("vinculada"))
            .expect("fila de la cuenta");
        assert!(fila.contains("2026-12-04 08:01"), "{fila}");
        assert!(
            fila.contains("— · no caduca") && !fila.contains("hace 0 días"),
            "{fila}"
        );
    }

    #[test]
    fn una_red_local_publica_se_avisa_en_red_y_en_el_resumen() {
        use crate::sondas::Datos;
        use jomar_core::types::ConfigRed;

        let publica = || {
            vec![(
                id::CONFIG_RED,
                Datos::ConfigRed(vec![ConfigRed {
                    adaptador: "Ethernet".into(),
                    mac: String::new(),
                    dhcp: Some(true),
                    servidor_dhcp: String::new(),
                    ips: vec!["203.0.1.33".into()],
                    puertas_enlace: vec!["203.0.1.1".into()],
                    dns: vec!["203.0.1.1".into()],
                    sufijo_dns: String::new(),
                    mascaras: vec!["255.255.255.0".into()],
                }]),
            )]
        };
        let aviso = "La red local usa direcciones públicas (203.0.1.0/24): conviene migrar a un rango privado";
        assert!(seccion_con(Seccion::Red, publica()).contains(aviso));
        let resumen = seccion_con(Seccion::Resumen, publica());
        let seguido: String = resumen.split_whitespace().collect::<Vec<_>>().join(" ");
        assert!(
            seguido.contains("La red local usa direcciones públicas (203.0.1.0/24)"),
            "{resumen}"
        );
        // Con una red privada, ni rastro.
        assert!(!seccion_de_ejemplo(Seccion::Red).contains("direcciones públicas"));
        assert!(!seccion_de_ejemplo(Seccion::Resumen).contains("direcciones públicas"));
    }

    #[test]
    fn el_escaner_explica_que_hara_y_sobre_que_red() {
        let (mut app, _rx) = crate::app::pruebas::app_con_red_simulada();
        let texto = pintar(&mut app, 140, 40);
        for esperado in [
            "Es de solo lectura",
            "Úsalo solo en redes propias o en las que tengas autorización.",
            "Redes            192.168.1.0/24",
            "Direcciones      254",
            "No se escanean   WireGuard Tunnel (virtuales o VPN)",
            "Redes virtuales  excluidas",
            "s escanear",
            "d a fondo",
            "v virtuales",
        ] {
            assert!(texto.contains(esperado), "falta «{esperado}» en:\n{texto}");
        }
        // Nada de esto es un escaneo: no hay tabla ni resultado.
        assert!(!texto.contains("dispositivos en"), "{texto}");
    }

    #[test]
    fn la_confirmacion_del_escaneo_dice_cuanto_y_pide_una_s() {
        use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

        let (mut app, _rx) = crate::app::pruebas::app_con_red_simulada();
        app.tecla(KeyEvent::new(KeyCode::Char('d'), KeyModifiers::NONE));
        let texto = pintar(&mut app, 140, 40);
        for esperado in [
            "Escanear la red local",
            "Se van a comprobar 254 direcciones de 192.168.1.0/24",
            "Es de solo lectura.",
            "Modo a fondo",
            "Hazlo solo en una red propia o en la que tengas autorización.",
            "s sí, escanear    n no, cancelar",
        ] {
            assert!(texto.contains(esperado), "falta «{esperado}» en:\n{texto}");
        }
        // Por encima del límite, tras el primer «sí» llega la segunda pregunta.
        app.tecla(KeyEvent::new(KeyCode::Char('n'), KeyModifiers::NONE));
        app.opciones_escaner.limite_direcciones = 100;
        app.tecla(KeyEvent::new(KeyCode::Char('s'), KeyModifiers::NONE));
        app.tecla(KeyEvent::new(KeyCode::Char('s'), KeyModifiers::NONE));
        let texto = pintar(&mut app, 140, 40);
        assert!(
            texto.contains("Son 254 direcciones, más del límite de 100."),
            "{texto}"
        );
        assert!(
            texto.contains("¿Seguro que quieres escanearlas todas?"),
            "{texto}"
        );
        assert!(!app.escaner.en_curso());
    }

    #[test]
    fn el_progreso_del_escaneo_se_ve_y_se_puede_cancelar() {
        use crate::escaner::Estado;
        use jomar_core::escaner::motor::{Fase, Progreso};

        let (mut app, _rx) = crate::app::pruebas::app_con_red_simulada();
        app.escaner.estado = Estado::EnCurso {
            progreso: Some(Progreso {
                fase: Fase::Descubrir,
                hechas: 127,
                total: 254,
                encontrados: 3,
            }),
            cancelando: false,
        };
        let texto = pintar(&mut app, 140, 40);
        for esperado in [
            "Buscando dispositivos",
            "▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄  127 de 254",
            "Encontrados      3 dispositivos",
            "Esc  cancelar",
            "Esc cancelar el escaneo",
        ] {
            assert!(texto.contains(esperado), "falta «{esperado}» en:\n{texto}");
        }
        app.escaner.estado = Estado::EnCurso {
            progreso: None,
            cancelando: true,
        };
        let texto = pintar(&mut app, 140, 40);
        assert!(
            texto.contains("Preparando") && texto.contains("Cancelando"),
            "{texto}"
        );
    }

    #[test]
    fn el_resultado_del_escaneo_muestra_resumen_alertas_y_tabla() {
        let (mut app, _rx) = crate::app::pruebas::app_escaneada();
        let texto = pintar(&mut app, 160, 40);
        for esperado in [
            "5 dispositivos en",
            "192.168.1.0/24",
            "1 router o equipo de red, 1 PC Windows, 1 impresora, 1 móvil o tableta, 1 desconocido",
            "‼ SMB 1 activado (protocolo obsoleto e inseguro) en: 192.168.1.20 (PUESTO-07)",
            "! Escritorio remoto (RDP, 3389) accesible desde la red en: 192.168.1.20 (PUESTO-07)",
            "! Carpetas compartidas (SMB, 445) accesible desde la red en: 192.168.1.20 (PUESTO-07)",
            "! Impresora 192.168.1.50 (Etiquetas): Tóner negro al 7 %",
            "5 de 5 dispositivos",
            "IP ▲",
            "192.168.1.1",
            "00:00:0C:00:00:01",
            "router.lan",
            "PUESTO-07",
            "135 139 445 3389",
            "MAC aleatoria",
            "(este equipo)",
            "Etiquetas",
            "80 631 9100",
        ] {
            assert!(texto.contains(esperado), "falta «{esperado}» en:\n{texto}");
        }
        // El pie (sin el aviso de «escaneo terminado») ofrece las teclas de
        // la tabla.
        let (mut sin_aviso, _rx) = crate::app::pruebas::app_con_red_simulada();
        sin_aviso.escaner = crate::escaner::pruebas::vista_escaneada();
        let pie = pintar(&mut sin_aviso, 160, 40);
        let pie = pie.lines().last().expect("pie");
        for esperado in [
            "Enter detalle",
            "/ filtrar",
            "i m f n t p l ordenar",
            "s escanear",
        ] {
            assert!(pie.contains(esperado), "falta «{esperado}» en: {pie}");
        }

        // Con filtro solo quedan las filas que coinciden.
        app.escaner.filtro = "impresora".into();
        let texto = pintar(&mut app, 160, 40);
        assert!(texto.contains("1 de 5 dispositivos"), "{texto}");
        assert!(
            texto.contains("Etiquetas") && !texto.contains("router.lan"),
            "{texto}"
        );
    }

    #[test]
    fn el_detalle_muestra_consumibles_recursos_y_smb1() {
        let (mut app, _rx) = crate::app::pruebas::app_escaneada();
        app.escaner.detalle = true;
        // La impresora es la última por dirección.
        app.escaner.indice = 4;
        let texto = pintar(&mut app, 160, 44);
        for esperado in [
            "192.168.1.50  impresora",
            "00:80:77:00:00:32 · ",
            "no está en la lista de conocidos",
            "Puertos abiertos 80, 631, 9100",
            "Brother HL-L2350DW · serie E78098K1N123456 · por SNMP",
            "Tóner negro",
            " 7 %",
            "Tambor",
            " 64 %",
        ] {
            assert!(texto.contains(esperado), "falta «{esperado}» en:\n{texto}");
        }
        // El PC: nombres, carpetas compartidas y SMB 1.
        app.escaner.indice = 1;
        let texto = pintar(&mut app, 160, 44);
        for esperado in [
            "192.168.1.20  PC Windows",
            "NetBIOS PUESTO-07 (grupo JOMAR)",
            "SMB 1            activado (protocolo obsoleto e inseguro)",
            "Compartidos      Datos (Carpeta común)",
        ] {
            assert!(texto.contains(esperado), "falta «{esperado}» en:\n{texto}");
        }
        // El móvil: MAC aleatoria, sin fabricante.
        app.escaner.indice = 2;
        let texto = pintar(&mut app, 160, 44);
        assert!(
            texto.contains("(aleatoria: no identifica al fabricante)"),
            "{texto}"
        );
        assert!(texto.contains("ninguno de los probados"), "{texto}");
    }

    #[test]
    fn discos_muestra_la_salud_fisica_y_la_fiabilidad() {
        let texto = seccion_de_ejemplo(Seccion::Discos);
        for esperado in [
            "√ sano",
            "Samsung SSD 980",
            "SSD · NVMe",
            "41 °C",
            "desgaste 3 %",
            "5120 h encendido",
            "errores del soporte: 0",
            "apagados bruscos: 12",
            "! con avisos",
            "WDC WD10EZEX",
            "estado: fallo previsto",
        ] {
            assert!(texto.contains(esperado), "falta «{esperado}» en:\n{texto}");
        }
        let texto = seccion_de_ejemplo(Seccion::Resumen);
        assert!(
            texto.contains("Disco físico con problemas: WDC WD10EZEX (con avisos)"),
            "{texto}"
        );
    }

    #[test]
    fn sin_elevacion_la_fiabilidad_de_los_discos_pide_administrador() {
        let sondas = crate::app::pruebas::sondas_de_ejemplo()
            .into_iter()
            .map(|sonda| -> crate::sondas::Sonda {
                if sonda.id() == id::FIABILIDAD_DISCOS {
                    Arc::new(SondaFija {
                        id: id::FIABILIDAD_DISCOS,
                        respuesta: Err(ErrorSonda::RequiereAdmin),
                    })
                } else {
                    sonda
                }
            })
            .collect();
        let (mut app, _rx) = app_con_sondas(sondas);
        app.lanzar_sondas();
        assert!(app.esperar_sondas(Duration::from_secs(10)));
        app.seccion = Seccion::Discos;
        let texto = pintar(&mut app, 140, 90);
        // Los discos se listan igual; solo faltan los contadores.
        assert!(texto.contains("Samsung SSD 980"), "{texto}");
        assert!(
            texto.contains("Temperatura, desgaste y horas de uso: requiere administrador"),
            "{texto}"
        );
        assert!(!texto.contains("error:"), "{texto}");
    }

    #[test]
    fn sin_elevacion_bitlocker_y_tpm_piden_administrador() {
        use jomar_core::error::ErrorSonda;

        let sondas = crate::app::pruebas::sondas_de_ejemplo()
            .into_iter()
            .map(|sonda| -> crate::sondas::Sonda {
                if [id::BITLOCKER, id::TPM].contains(&sonda.id()) {
                    Arc::new(SondaFija {
                        id: sonda.id(),
                        respuesta: Err(ErrorSonda::RequiereAdmin),
                    })
                } else {
                    sonda
                }
            })
            .collect();
        let (mut app, _rx) = app_con_sondas(sondas);
        app.lanzar_sondas();
        assert!(app.esperar_sondas(Duration::from_secs(10)));
        app.seccion = Seccion::Seguridad;
        let texto = pintar(&mut app, 140, 90);
        assert_eq!(
            texto.matches("requiere administrador").count(),
            2,
            "{texto}"
        );
        assert!(!texto.contains("error:"), "{texto}");
    }

    /// Letras del castellano que no están en la página 437 pero sí en
    /// cualquier fuente de consola (son Latin-1).
    const MAYUSCULAS_ACENTUADAS: &str = "ÁÍÓÚ";

    #[test]
    fn con_el_juego_de_conhost_no_se_pinta_nada_fuera_de_la_pagina_437() {
        simbolos::forzar(&simbolos::CONHOST);
        let mut vistas = Vec::new();
        for (mut app, _rx) in [app_de_ejemplo(), app_con_datos()] {
            app.ofrecer_wt = true;
            app.procesos.editando_filtro = true;
            for seccion in Seccion::TODAS {
                app.seccion = seccion;
                vistas.push((seccion, pintar(&mut app, 140, 90)));
            }
            app.ayuda = true;
            vistas.push((app.seccion, pintar(&mut app, 140, 90)));
        }
        // También los estados sin datos: pendiente, ejecutando y ventana pequeña.
        let (mut app, _rx) = app_con_sondas(crate::app::pruebas::sondas_de_ejemplo());
        for seccion in Seccion::TODAS {
            app.seccion = seccion;
            vistas.push((seccion, pintar(&mut app, 140, 90)));
        }
        vistas.push((app.seccion, pintar(&mut app, 40, 10)));
        // El escáner: resultado, detalle de cada dispositivo y confirmación.
        let (mut app, _rx) = crate::app::pruebas::app_escaneada();
        app.escaner.detalle = true;
        for indice in 0..5 {
            app.escaner.indice = indice;
            vistas.push((app.seccion, pintar(&mut app, 140, 50)));
        }
        app.tecla(ratatui::crossterm::event::KeyEvent::new(
            ratatui::crossterm::event::KeyCode::Char('s'),
            ratatui::crossterm::event::KeyModifiers::NONE,
        ));
        vistas.push((app.seccion, pintar(&mut app, 140, 50)));
        simbolos::forzar(&simbolos::COMPLETO);

        for (seccion, texto) in vistas {
            for c in texto.chars().filter(|c| *c != '\n') {
                assert!(
                    simbolos::cp437::contiene(c) || MAYUSCULAS_ACENTUADAS.contains(c),
                    "{seccion:?}: «{c}» (U+{:04X}) no está en la página 437\n{texto}",
                    c as u32
                );
            }
        }
    }

    #[test]
    fn la_grafica_de_conhost_no_usa_bloques_parciales() {
        simbolos::forzar(&simbolos::CONHOST);
        let (mut app, _rx) = app_con_datos();
        app.seccion = Seccion::Cpu;
        app.hist_cpu = (0..=100).step_by(5).collect();
        let texto = pintar(&mut app, 120, 36);
        simbolos::forzar(&simbolos::COMPLETO);
        assert!(texto.contains('█') && texto.contains('▄'), "{texto}");
        assert!(!texto.contains(['▁', '▂', '▃', '▅', '▆', '▇']), "{texto}");
    }

    #[test]
    fn las_barras_son_de_media_altura() {
        let (mut app, _rx) = app_con_datos();
        app.seccion = Seccion::Cpu;
        app.hist_cpu.clear();
        let texto = pintar(&mut app, 120, 36);
        // Sin gráfica, el único bloque de la sección es el de las barras.
        assert!(texto.contains("▄▄▄▄"), "{texto}");
        assert!(!texto.contains('█') && !texto.contains('░'), "{texto}");
    }

    #[test]
    fn el_pie_invita_a_windows_terminal_solo_si_se_ofrece() {
        let (mut app, _rx) = app_con_datos();
        assert!(!pintar(&mut app, 120, 36).contains(AVISO_WT));
        app.ofrecer_wt = true;
        let texto = pintar(&mut app, 120, 36);
        assert!(texto.contains(AVISO_WT), "{texto}");
        // Los atajos siguen visibles en su propia línea.
        assert!(texto.contains("q salir"), "{texto}");
    }

    #[test]
    fn sin_elevar_el_pie_ofrece_admin_en_todas_las_secciones() {
        let (mut app, _rx) = app_de_ejemplo();
        for foco in [Foco::Menu, Foco::Contenido] {
            app.foco = foco;
            for seccion in Seccion::TODAS {
                app.seccion = seccion;
                app.admin = false;
                let pie = pintar(&mut app, 120, 36);
                let pie = pie.lines().last().expect("pie");
                assert!(pie.contains(" a admin "), "{seccion:?} {foco:?}: {pie}");
                app.admin = true;
                let pie = pintar(&mut app, 120, 36);
                let pie = pie.lines().last().expect("pie");
                assert!(!pie.contains(" a admin "), "{seccion:?} {foco:?}: {pie}");
            }
        }
    }

    #[test]
    fn el_antivirus_residual_se_avisa_en_resumen_y_en_seguridad() {
        use jomar_core::types::Antivirus;

        let sondas = crate::app::pruebas::sondas_de_ejemplo()
            .into_iter()
            .map(|sonda| -> crate::sondas::Sonda {
                if sonda.id() == id::ANTIVIRUS {
                    Arc::new(SondaFija {
                        id: id::ANTIVIRUS,
                        respuesta: Ok(crate::sondas::Datos::Antivirus(vec![
                            Antivirus {
                                nombre: "Windows Defender".into(),
                                estado_producto: 0x06_1100,
                                activado: true,
                                actualizado: true,
                            },
                            Antivirus {
                                nombre: "McAfee".into(),
                                estado_producto: 0x34_4000,
                                activado: false,
                                actualizado: true,
                            },
                        ])),
                    })
                } else {
                    sonda
                }
            })
            .collect();
        let (mut app, _rx) = app_con_sondas(sondas);
        app.lanzar_sondas();
        assert!(app.esperar_sondas(Duration::from_secs(10)));
        for seccion in [Seccion::Resumen, Seccion::Seguridad] {
            app.seccion = seccion;
            let texto = pintar(&mut app, 120, 60);
            // En el Resumen el texto se reparte en varias líneas.
            let seguido: String = texto.split_whitespace().collect::<Vec<_>>().join(" ");
            assert!(
                texto.contains("Antivirus de terceros")
                    && seguido.contains("McAfee")
                    && seguido.to_lowercase().contains("restos de una"),
                "{seccion:?}:\n{texto}"
            );
        }
        // Con un solo antivirus, activo, no hay nada que avisar.
        let texto = seccion_de_ejemplo(Seccion::Seguridad);
        assert!(!texto.contains("Antivirus de terceros"), "{texto}");
    }

    #[test]
    fn fin_no_desborda_el_desplazamiento() {
        let (mut app, _rx) = app_con_datos();
        app.seccion = Seccion::Cpu;
        app.desplazamiento[Seccion::Cpu.indice()] = usize::MAX;
        pintar(&mut app, 80, 20);
        assert!(app.desplazamiento[Seccion::Cpu.indice()] < 100);
    }
}
