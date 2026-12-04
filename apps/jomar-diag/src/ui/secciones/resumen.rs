use jomar_core::alerts::{self, DiscoLibre, EntradaAlertas, Gravedad};
use jomar_core::format;
use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Paragraph, Wrap};

use crate::app::{App, OrdenProcesos, filtrar_y_ordenar};
use crate::live::Instantanea;
use crate::sondas::{Datos, id};
use crate::ui::{piezas, simbolos, tema};

const ANCHO_ETIQUETA: usize = 6;

pub fn dibujar(frame: &mut Frame, area: Rect, app: &mut App) {
    let Some(vivo) = &app.vivo else {
        piezas::cargando(frame, area);
        return;
    };

    // Arriba, sistema y medidores; abajo, procesos y alertas. La parte de
    // arriba crece con el número de volúmenes, sin comerse más de la mitad.
    let filas_medidores = 3 + vivo.volumenes.len() as u16;
    let alto_superior = (filas_medidores.max(5) + 2).min(area.height / 2 + 1);
    let [superior, inferior] =
        Layout::vertical([Constraint::Length(alto_superior), Constraint::Min(0)]).areas(area);
    let [sistema, medidores] =
        Layout::horizontal([Constraint::Percentage(42), Constraint::Percentage(58)])
            .spacing(2)
            .areas(superior);
    let [procesos, alertas] =
        Layout::horizontal([Constraint::Percentage(42), Constraint::Percentage(58)])
            .spacing(2)
            .areas(inferior);

    let zona = piezas::dibujar_panel(frame, sistema, "Sistema");
    frame.render_widget(Paragraph::new(lineas_sistema(app, vivo)), zona);

    let zona = piezas::dibujar_panel(frame, medidores, "Uso");
    frame.render_widget(Paragraph::new(lineas_medidores(vivo, zona.width)), zona);

    let zona = piezas::dibujar_panel(frame, procesos, "Top 5 procesos (CPU)");
    frame.render_widget(Paragraph::new(lineas_procesos(vivo, zona.width)), zona);

    let zona = piezas::dibujar_panel(frame, alertas, "Alertas");
    // Con ajuste de línea: una alerta larga no debe quedar cortada.
    frame.render_widget(
        Paragraph::new(lineas_alertas(app, vivo)).wrap(Wrap { trim: false }),
        zona,
    );
}

fn lineas_sistema(app: &App, vivo: &Instantanea) -> Vec<Line<'static>> {
    vec![
        piezas::dato("Equipo", app.equipo.clone()),
        piezas::dato("Sistema", vivo.so_nombre.clone()),
        piezas::dato("Versión", vivo.so_version.clone()),
        piezas::dato("Encendido hace", format::duracion(vivo.segundos_encendido)),
        piezas::dato("Procesos", vivo.procesos.len().to_string()),
    ]
}

fn lineas_medidores(vivo: &Instantanea, ancho: u16) -> Vec<Line<'static>> {
    // Etiqueta + barra + « 100 % » + detalle («465 GB de 465 GB libres»…).
    let ancho_barra = (ancho as usize)
        .saturating_sub(ANCHO_ETIQUETA + 1 + 7 + 24)
        .clamp(8, 40);
    let m = &vivo.memoria;
    let mut lineas = vec![
        piezas::medidor(
            "CPU",
            ANCHO_ETIQUETA,
            f64::from(vivo.cpu.uso),
            ancho_barra,
            &format!("{} hilos", vivo.cpu.por_nucleo.len()),
        ),
        piezas::medidor(
            "RAM",
            ANCHO_ETIQUETA,
            format::porcentaje(m.usada, m.total),
            ancho_barra,
            &format!("{} de {}", format::bytes(m.usada), format::bytes(m.total)),
        ),
        piezas::medidor(
            "Pagin.",
            ANCHO_ETIQUETA,
            format::porcentaje(m.swap_usada, m.swap_total),
            ancho_barra,
            &format!(
                "{} de {}",
                format::bytes(m.swap_usada),
                format::bytes(m.swap_total)
            ),
        ),
    ];
    for v in &vivo.volumenes {
        lineas.push(piezas::medidor(
            v.montaje.trim_end_matches('\\'),
            ANCHO_ETIQUETA,
            format::porcentaje(v.usado(), v.total),
            ancho_barra,
            &format!(
                "{} libres de {}",
                format::bytes(v.disponible),
                format::bytes(v.total)
            ),
        ));
    }
    lineas
}

fn lineas_procesos(vivo: &Instantanea, ancho: u16) -> Vec<Line<'static>> {
    let ancho_nombre = (ancho as usize).saturating_sub(8 + 10).max(8);
    filtrar_y_ordenar(&vivo.procesos, "", OrdenProcesos::Cpu, true)
        .into_iter()
        .take(5)
        .map(|p| {
            let nombre: String = p.nombre.chars().take(ancho_nombre).collect();
            Line::from(vec![
                Span::raw(format!("{nombre:<ancho_nombre$}")),
                Span::styled(
                    format!("{:>6} %", format::decimal(f64::from(p.cpu), 1)),
                    ratatui::style::Style::new().fg(tema::color_por_uso(f64::from(p.cpu))),
                ),
                Span::styled(format!("{:>10}", format::bytes(p.memoria)), tema::tenue()),
            ])
        })
        .collect()
}

/// Reúne los datos disponibles para el cálculo de alertas: los datos en
/// vivo y lo que hayan devuelto ya las sondas. Una sonda sin resultado
/// (pendiente, sin permisos…) simplemente no aporta alertas.
pub fn entrada_alertas(app: &App, vivo: &Instantanea) -> EntradaAlertas {
    let mut entrada = entrada_en_vivo(app, vivo);
    if let Some(Datos::Defender(d)) = app.datos(id::DEFENDER).as_deref() {
        entrada.defender_tiempo_real = d.tiempo_real;
    }
    if let Some(Datos::Firewall(perfiles)) = app.datos(id::FIREWALL).as_deref() {
        entrada.firewall_apagado = perfiles
            .iter()
            .filter(|p| p.activado == Some(false))
            .map(|p| p.nombre.clone())
            .collect();
    }
    if let Some(Datos::Antivirus(registrados)) = app.datos(id::ANTIVIRUS).as_deref() {
        entrada.antivirus_residuales = alerts::antivirus_residuales(registrados);
    }
    if let Some(Datos::SeguridadSistema(s)) = app.datos(id::SEGURIDAD_SISTEMA).as_deref() {
        entrada.reinicio_pendiente = Some(s.reinicio_pendiente);
    }
    if let Some(Datos::DiscosFisicos(discos)) = app.datos(id::DISCOS_FISICOS).as_deref() {
        entrada.discos_no_sanos = discos
            .iter()
            .filter(|d| d.salud.con_problemas())
            .map(|d| format!("{} ({})", d.nombre, d.salud.texto()))
            .collect();
    }
    if let Some(Datos::Dispositivos(dispositivos)) = app.datos(id::DISPOSITIVOS).as_deref() {
        // Los desactivados a propósito no cuentan como avería.
        entrada.dispositivos_con_error =
            Some(dispositivos.iter().filter(|d| d.es_averia()).count());
    }
    if let Some(Datos::ConfigRed(adaptadores)) = app.datos(id::CONFIG_RED).as_deref() {
        entrada.redes_publicas = alerts::redes_publicas(adaptadores);
    }
    if let Some(Datos::Bitlocker(volumenes)) = app.datos(id::BITLOCKER).as_deref() {
        entrada.bitlocker_apagado = volumenes
            .iter()
            // Un pen sin cifrar es lo normal; solo importan los discos fijos.
            .filter(|v| v.protegido == Some(false) && v.tipo != "extraíble")
            .map(|v| v.unidad.clone())
            .collect();
    }
    entrada
}

fn entrada_en_vivo(app: &App, vivo: &Instantanea) -> EntradaAlertas {
    EntradaAlertas {
        ram_pct: Some(format::porcentaje(vivo.memoria.usada, vivo.memoria.total)),
        discos: vivo
            .volumenes
            .iter()
            // Un lector de tarjetas vacío aparece con tamaño 0: no es un
            // disco lleno.
            .filter(|v| v.total > 0)
            .map(|v| DiscoLibre {
                nombre: v.montaje.trim_end_matches('\\').to_string(),
                libre_pct: format::porcentaje(v.disponible, v.total),
            })
            .collect(),
        segundos_encendido: Some(vivo.segundos_encendido),
        cpu_alta_segundos: Some(app.cpu_alta_segundos),
        ..Default::default()
    }
}

fn lineas_alertas(app: &App, vivo: &Instantanea) -> Vec<Line<'static>> {
    let alertas = alerts::evaluar(&entrada_alertas(app, vivo));
    if alertas.is_empty() {
        return vec![Line::from(Span::styled(
            format!("{} Sin alertas", simbolos::actual().bien),
            tema::correcto(),
        ))];
    }
    alertas
        .into_iter()
        .map(|a| {
            let (marca, estilo) = match a.gravedad {
                Gravedad::Critica => (simbolos::actual().alerta_critica, tema::critico()),
                Gravedad::Aviso => (simbolos::actual().alerta_aviso, tema::aviso()),
            };
            Line::from(vec![
                Span::styled(format!("{marca} "), estilo),
                Span::raw(a.texto),
            ])
        })
        .collect()
}
