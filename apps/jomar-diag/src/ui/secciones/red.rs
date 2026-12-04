use jomar_core::alerts;
use jomar_core::format;
use jomar_core::pool::Estado;
use jomar_core::types::{ConfigRed, Proxy, PuertoEscucha, UnidadRed, Wifi};
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::Style;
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

/// Calidad de señal Wi-Fi por debajo de la cual se considera mala o justa.
const SENAL_MALA_PCT: u32 = 35;
const SENAL_JUSTA_PCT: u32 = 60;

pub fn dibujar(frame: &mut Frame, area: Rect, app: &mut App) {
    let Some(vivo) = &app.vivo else {
        piezas::cargando(frame, area);
        return;
    };
    let ancho = area.width;
    // Toda la sección es una única lista desplazable: en un portátil con
    // varias interfaces no cabría en paneles de alto fijo.
    let mut lineas = vec![piezas::apartado("Interfaces", ancho)];
    lineas_interfaces(vivo, &mut lineas);

    lineas.push(piezas::apartado("Configuración IP", ancho));
    if let Some(Datos::ConfigRed(adaptadores)) =
        piezas::datos_o_motivo(&app.sonda(id::CONFIG_RED), &mut lineas).as_deref()
    {
        lineas_config(adaptadores, &mut lineas);
    }
    lineas.push(Line::raw(""));

    lineas.push(piezas::apartado("Wi-Fi", ancho));
    if let Some(Datos::Wifi(adaptadores)) =
        piezas::datos_o_motivo(&app.sonda(id::WIFI), &mut lineas).as_deref()
    {
        lineas_wifi(adaptadores, &mut lineas);
    }
    lineas.push(Line::raw(""));

    lineas.push(piezas::apartado("Conectividad (TCP)", ancho));
    lineas_conectividad(&app.sonda(id::CONECTIVIDAD), &mut lineas);
    lineas.push(Line::raw(""));

    lineas.push(piezas::apartado("Unidades de red", ancho));
    if let Some(Datos::UnidadesRed(unidades)) =
        piezas::datos_o_motivo(&app.sonda(id::UNIDADES_RED), &mut lineas).as_deref()
    {
        lineas_unidades(unidades, app.admin, &mut lineas);
    }
    lineas.push(Line::raw(""));

    lineas.push(piezas::apartado("Proxy", ancho));
    if let Some(Datos::Proxy(proxy)) =
        piezas::datos_o_motivo(&app.sonda(id::PROXY), &mut lineas).as_deref()
    {
        lineas_proxy(proxy, &mut lineas);
    }
    lineas.push(Line::raw(""));

    lineas.push(piezas::apartado("Puertos en escucha (TCP)", ancho));
    if let Some(Datos::Puertos(puertos)) =
        piezas::datos_o_motivo(&app.sonda(id::PUERTOS), &mut lineas).as_deref()
    {
        lineas_puertos(puertos, &mut lineas);
    }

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

/// Lista separada por comas, o un texto atenuado si está vacía.
fn lista_o(valores: &[String], vacio: &str) -> Line<'static> {
    if valores.is_empty() {
        Line::from(Span::styled(vacio.to_owned(), tema::aviso()))
    } else {
        Line::raw(valores.join(", "))
    }
}

fn con_etiqueta(etiqueta: &str, valor: Line<'static>) -> Line<'static> {
    let mut tramos = vec![Span::styled(format!("{etiqueta:<16} "), tema::tenue())];
    tramos.extend(valor.spans);
    Line::from(tramos)
}

fn lineas_config(adaptadores: &[ConfigRed], lineas: &mut Vec<Line<'static>>) {
    if adaptadores.is_empty() {
        lineas.push(piezas::texto_tenue(
            "Ningún adaptador tiene dirección IP: el equipo no está conectado.",
        ));
        return;
    }
    for (i, a) in adaptadores.iter().enumerate() {
        if i > 0 {
            lineas.push(Line::raw(""));
        }
        lineas.push(Line::from(vec![
            Span::styled(a.adaptador.clone(), tema::negrita()),
            Span::styled(format!("  {}", a.mac), tema::tenue()),
        ]));
        lineas.push(con_etiqueta("  IP", lista_o(&a.ips, "sin dirección")));
        lineas.push(con_etiqueta(
            "  Puerta enlace",
            lista_o(&a.puertas_enlace, "sin puerta de enlace"),
        ));
        lineas.push(con_etiqueta("  DNS", lista_o(&a.dns, "sin servidores DNS")));
        let dhcp = match a.dhcp {
            Some(true) if a.servidor_dhcp.is_empty() => "activado".to_owned(),
            Some(true) => format!("activado (servidor {})", a.servidor_dhcp),
            Some(false) => "desactivado (dirección fija)".to_owned(),
            None => "desconocido".to_owned(),
        };
        lineas.push(piezas::dato("  DHCP", dhcp));
        if !a.sufijo_dns.is_empty() {
            lineas.push(piezas::dato("  Sufijo DNS", a.sufijo_dns.clone()));
        }
    }
    let publicas = alerts::redes_publicas(adaptadores);
    if !publicas.is_empty() {
        lineas.push(Line::raw(""));
        lineas.push(Line::from(Span::styled(
            format!(
                "{} {}.",
                simbolos::actual().alerta_aviso,
                alerts::texto_redes_publicas(&publicas)
            ),
            tema::aviso(),
        )));
    }
}

/// Velocidad de enlace en Mbps a partir de kbps.
fn mbps(kbps: u32) -> String {
    format!("{} Mbps", format::decimal(f64::from(kbps) / 1000.0, 0))
}

fn lineas_wifi(adaptadores: &[Wifi], lineas: &mut Vec<Line<'static>>) {
    if adaptadores.is_empty() {
        lineas.push(piezas::texto_tenue(
            "Este equipo no tiene adaptador Wi-Fi (o está desactivado).",
        ));
        return;
    }
    let s = simbolos::actual();
    for (i, w) in adaptadores.iter().enumerate() {
        if i > 0 {
            lineas.push(Line::raw(""));
        }
        let estilo = if w.estado == "conectado" {
            tema::correcto()
        } else {
            tema::tenue()
        };
        lineas.push(Line::from(vec![
            Span::styled(w.adaptador.clone(), tema::negrita()),
            Span::raw("  "),
            Span::styled(w.estado.clone(), estilo),
        ]));
        if let Some(motivo) = &w.error {
            lineas.push(Line::from(Span::styled(
                format!("  {motivo}"),
                tema::aviso(),
            )));
        }
        let Some(c) = &w.conexion else {
            continue;
        };
        let red = if c.perfil.is_empty() || c.perfil == c.ssid {
            c.ssid.clone()
        } else {
            format!("{} (perfil {})", c.ssid, c.perfil)
        };
        lineas.push(piezas::dato("  Red", red));
        let color = if c.senal_pct < SENAL_MALA_PCT {
            tema::critico()
        } else if c.senal_pct < SENAL_JUSTA_PCT {
            tema::aviso()
        } else {
            tema::correcto()
        };
        let llenas = (c.senal_pct as usize).div_ceil(10).min(10);
        lineas.push(Line::from(vec![
            Span::styled(format!("{:<16} ", "  Señal"), tema::tenue()),
            Span::styled(s.barra.repeat(llenas), color),
            Span::styled(s.barra.repeat(10 - llenas), tema::tenue()),
            Span::styled(format!(" {} %", c.senal_pct), color),
        ]));
        lineas.push(piezas::dato(
            "  Tipo",
            format!("{} · {}", c.estandar, c.seguridad),
        ));
        lineas.push(piezas::dato(
            "  Velocidad",
            format!(
                "{} {} · {} {}",
                s.abajo,
                mbps(c.recepcion_kbps),
                s.arriba,
                mbps(c.transmision_kbps)
            ),
        ));
        lineas.push(piezas::dato("  Punto acceso", c.bssid.clone()));
    }
}

fn lineas_unidades(unidades: &[UnidadRed], admin: bool, lineas: &mut Vec<Line<'static>>) {
    if unidades.is_empty() {
        lineas.push(piezas::texto_tenue("No hay unidades de red."));
    }
    for u in unidades {
        let (estado, estilo) = if u.conectada {
            ("conectada", tema::correcto())
        } else {
            ("sin conectar", tema::aviso())
        };
        let mut tramos = vec![
            Span::styled(format!("{:<4}", u.letra), tema::negrita()),
            Span::raw(format!("{}  ", u.ruta)),
            Span::styled(estado, estilo),
        ];
        if u.recordada {
            tramos.push(Span::styled(
                " · se reconecta al iniciar sesión",
                tema::tenue(),
            ));
        }
        lineas.push(Line::from(tramos));
    }
    if admin {
        // Las unidades se conectan por sesión de inicio: el token elevado
        // es otra sesión y no ve las del usuario.
        lineas.push(piezas::texto_tenue(
            "Como administrador no se ven las unidades que el usuario tiene conectadas.",
        ));
    }
}

fn lineas_proxy(p: &Proxy, lineas: &mut Vec<Line<'static>>) {
    let directo = || Span::styled("conexión directa", tema::correcto());
    if p.winhttp.is_empty() {
        lineas.push(piezas::campo("Sistema (WinHTTP)", vec![directo()]));
    } else {
        lineas.push(piezas::campo(
            "Sistema (WinHTTP)",
            vec![Span::styled(p.winhttp.clone(), tema::aviso())],
        ));
        if !p.winhttp_excepciones.is_empty() {
            lineas.push(piezas::campo(
                "  excepciones",
                vec![Span::raw(p.winhttp_excepciones.clone())],
            ));
        }
    }
    if let Some(motivo) = &p.usuario_error {
        lineas.push(piezas::campo(
            "Usuario",
            vec![Span::styled(
                format!("no se pudo leer: {motivo}"),
                tema::aviso(),
            )],
        ));
        return;
    }
    if p.usuario_servidor.is_empty() && p.usuario_script.is_empty() {
        lineas.push(piezas::campo("Usuario", vec![directo()]));
    }
    if !p.usuario_servidor.is_empty() {
        lineas.push(piezas::campo(
            "Usuario",
            vec![Span::styled(p.usuario_servidor.clone(), tema::aviso())],
        ));
        if !p.usuario_excepciones.is_empty() {
            lineas.push(piezas::campo(
                "  excepciones",
                vec![Span::raw(p.usuario_excepciones.clone())],
            ));
        }
    }
    if !p.usuario_script.is_empty() {
        lineas.push(piezas::campo(
            "Script de configuración",
            vec![Span::styled(p.usuario_script.clone(), tema::aviso())],
        ));
    }
    lineas.push(piezas::campo(
        "Detección automática",
        vec![Span::raw(if p.usuario_autodeteccion {
            "activada"
        } else {
            "desactivada"
        })],
    ));
}

fn lineas_puertos(puertos: &[PuertoEscucha], lineas: &mut Vec<Line<'static>>) {
    if puertos.is_empty() {
        lineas.push(piezas::texto_tenue("Ningún proceso escucha en la red."));
        return;
    }
    lineas.push(piezas::texto_tenue(format!(
        "{:>6}  {:<30} {:>7}  {}",
        "Puerto", "Proceso", "PID", "Escucha en"
    )));
    for p in puertos {
        let proceso = if p.proceso.is_empty() {
            "(proceso desconocido)"
        } else {
            &p.proceso
        };
        // Lo que solo escucha en el propio equipo no está expuesto a la red.
        let (alcance, estilo) = if p.solo_local() {
            ("solo este equipo", tema::tenue())
        } else {
            ("red", Style::new())
        };
        lineas.push(Line::from(vec![
            Span::styled(format!("{:>6}  ", p.puerto), tema::negrita()),
            Span::raw(format!("{proceso:<30} ")),
            Span::styled(format!("{:>7}  ", p.pid), tema::tenue()),
            Span::styled(format!("{alcance}: {}", p.direcciones.join(", ")), estilo),
        ]));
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
