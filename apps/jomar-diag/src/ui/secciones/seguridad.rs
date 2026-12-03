use jomar_core::alerts;
use jomar_core::types::{
    Actualizacion, Antivirus, Defender, PerfilFirewall, SeguridadSistema, Tpm, VolumenBitlocker,
};
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::text::{Line, Span};

use crate::app::{App, Seccion};
use crate::sondas::{Datos, id};
use crate::ui::{piezas, simbolos, tema};

/// Actualizaciones que se listan (las más recientes).
const MAX_ACTUALIZACIONES: usize = 12;
/// Días a partir de los cuales las firmas de Defender se consideran viejas.
const FIRMAS_VIEJAS_DIAS: u32 = 7;

pub fn dibujar(frame: &mut Frame, area: Rect, app: &mut App) {
    let ancho = area.width;
    let mut lineas = Vec::new();

    lineas.push(piezas::apartado("Microsoft Defender", ancho));
    if let Some(Datos::Defender(d)) =
        piezas::datos_o_motivo(&app.sonda(id::DEFENDER), &mut lineas).as_deref()
    {
        defender(d, &mut lineas);
    }
    lineas.push(Line::raw(""));

    lineas.push(piezas::apartado("Antivirus registrado", ancho));
    if let Some(Datos::Antivirus(lista)) =
        piezas::datos_o_motivo(&app.sonda(id::ANTIVIRUS), &mut lineas).as_deref()
    {
        antivirus(lista, &mut lineas);
    }
    lineas.push(Line::raw(""));

    lineas.push(piezas::apartado("Firewall de Windows", ancho));
    if let Some(Datos::Firewall(perfiles)) =
        piezas::datos_o_motivo(&app.sonda(id::FIREWALL), &mut lineas).as_deref()
    {
        firewall(perfiles, &mut lineas);
    }
    lineas.push(Line::raw(""));

    lineas.push(piezas::apartado("BitLocker", ancho));
    if let Some(Datos::Bitlocker(volumenes)) =
        piezas::datos_o_motivo(&app.sonda(id::BITLOCKER), &mut lineas).as_deref()
    {
        bitlocker(volumenes, &mut lineas);
    }
    lineas.push(Line::raw(""));

    lineas.push(piezas::apartado("Sistema", ancho));
    if let Some(Datos::SeguridadSistema(s)) =
        piezas::datos_o_motivo(&app.sonda(id::SEGURIDAD_SISTEMA), &mut lineas).as_deref()
    {
        sistema(s, &mut lineas);
    }
    lineas.push(Line::raw(""));

    lineas.push(piezas::apartado("TPM", ancho));
    if let Some(Datos::Tpm(t)) = piezas::datos_o_motivo(&app.sonda(id::TPM), &mut lineas).as_deref()
    {
        tpm(t, &mut lineas);
    }
    lineas.push(Line::raw(""));

    lineas.push(piezas::apartado("Últimas actualizaciones", ancho));
    if let Some(Datos::Actualizaciones(lista)) =
        piezas::datos_o_motivo(&app.sonda(id::ACTUALIZACIONES), &mut lineas).as_deref()
    {
        actualizaciones(lista, &mut lineas);
    }

    piezas::parrafo_desplazable(
        frame,
        area,
        lineas,
        &mut app.desplazamiento[Seccion::Seguridad.indice()],
    );
}

fn texto_o_raya(texto: &str) -> Span<'static> {
    if texto.is_empty() {
        Span::styled(simbolos::actual().raya, tema::tenue())
    } else {
        Span::raw(texto.to_owned())
    }
}

fn fecha_o_nunca(fecha: Option<&String>) -> Span<'static> {
    match fecha {
        Some(fecha) => Span::raw(fecha.clone()),
        None => Span::styled("nunca o desconocido", tema::tenue()),
    }
}

fn defender(d: &Defender, lineas: &mut Vec<Line<'static>>) {
    lineas.push(piezas::campo(
        "Antivirus",
        vec![piezas::activado(d.antivirus_activado)],
    ));
    lineas.push(piezas::campo(
        "Protección en tiempo real",
        vec![piezas::activado(d.tiempo_real)],
    ));
    lineas.push(piezas::campo(
        "Antispyware",
        vec![piezas::activado(d.antispyware_activado)],
    ));
    lineas.push(piezas::campo(
        "Protección contra alteraciones",
        vec![piezas::activado(d.proteccion_manipulacion)],
    ));
    lineas.push(piezas::campo("Modo", vec![texto_o_raya(&d.modo)]));
    let mut firmas = vec![texto_o_raya(&d.version_firmas)];
    if let Some(dias) = d.firmas_dias {
        let estilo = if dias > FIRMAS_VIEJAS_DIAS {
            tema::critico()
        } else {
            tema::tenue()
        };
        firmas.push(Span::styled(format!("  (hace {dias} días)"), estilo));
    }
    lineas.push(piezas::campo("Firmas", firmas));
    lineas.push(piezas::campo(
        "Firmas actualizadas",
        vec![fecha_o_nunca(d.firmas_actualizadas_el.as_ref())],
    ));
    lineas.push(piezas::campo(
        "Último análisis rápido",
        vec![fecha_o_nunca(d.ultimo_analisis_rapido.as_ref())],
    ));
    lineas.push(piezas::campo(
        "Último análisis completo",
        vec![fecha_o_nunca(d.ultimo_analisis_completo.as_ref())],
    ));
    lineas.push(piezas::campo(
        "Versiones",
        vec![Span::styled(
            format!(
                "producto {} · motor {}",
                if d.version_producto.is_empty() {
                    simbolos::actual().raya
                } else {
                    &d.version_producto
                },
                if d.version_motor.is_empty() {
                    simbolos::actual().raya
                } else {
                    &d.version_motor
                },
            ),
            tema::tenue(),
        )],
    ));
}

fn antivirus(lista: &[Antivirus], lineas: &mut Vec<Line<'static>>) {
    if lista.is_empty() {
        lineas.push(Line::from(Span::styled(
            "No hay ningún antivirus registrado en el Centro de seguridad.",
            tema::critico(),
        )));
        return;
    }
    for a in lista {
        let (motor, estilo_motor) = if a.activado {
            ("activado", tema::correcto())
        } else {
            ("desactivado", tema::tenue())
        };
        let (firmas, estilo_firmas) = if a.actualizado {
            ("al día", tema::correcto())
        } else {
            ("desactualizado", tema::critico())
        };
        lineas.push(Line::from(vec![
            Span::styled(format!("{:<34} ", a.nombre), tema::negrita()),
            Span::styled(format!("{motor:<12} "), estilo_motor),
            Span::styled(format!("{firmas:<15} "), estilo_firmas),
            Span::styled(format!("estado {:#08X}", a.estado_producto), tema::tenue()),
        ]));
    }
    let residuales = alerts::antivirus_residuales(lista);
    if !residuales.is_empty() {
        // En dos líneas: la lista de esta sección no ajusta el texto.
        lineas.push(Line::from(Span::styled(
            format!(
                "{} Antivirus de terceros registrado pero desactivado: {}",
                simbolos::actual().alerta_aviso,
                residuales.join(", ")
            ),
            tema::aviso(),
        )));
        lineas.push(Line::from(Span::styled(
            "  Posibles restos de una instalación anterior.",
            tema::aviso(),
        )));
    }
}

fn firewall(perfiles: &[PerfilFirewall], lineas: &mut Vec<Line<'static>>) {
    if perfiles.is_empty() {
        lineas.push(piezas::texto_tenue("Windows no informa de ningún perfil."));
        return;
    }
    for p in perfiles {
        lineas.push(piezas::campo(
            &p.nombre,
            vec![
                piezas::activado(p.activado),
                Span::styled(
                    format!("   entrada: {} · salida: {}", p.entrada, p.salida),
                    tema::tenue(),
                ),
            ],
        ));
    }
}

fn bitlocker(volumenes: &[VolumenBitlocker], lineas: &mut Vec<Line<'static>>) {
    if volumenes.is_empty() {
        lineas.push(piezas::texto_tenue("No hay volúmenes cifrables."));
        return;
    }
    for v in volumenes {
        let proteccion = match v.protegido {
            Some(true) => Span::styled("protegido", tema::correcto()),
            // En un extraíble es lo habitual; en un disco fijo, un problema.
            Some(false) if v.tipo == "extraíble" => Span::styled("sin protección", tema::tenue()),
            Some(false) => Span::styled("sin protección", tema::critico()),
            None => Span::styled("desconocido (¿bloqueado?)", tema::aviso()),
        };
        lineas.push(piezas::campo(
            &format!("{} ({})", v.unidad, v.tipo),
            vec![
                proteccion,
                Span::styled(format!("   {}", v.conversion), tema::tenue()),
            ],
        ));
    }
}

fn sistema(s: &SeguridadSistema, lineas: &mut Vec<Line<'static>>) {
    lineas.push(piezas::campo(
        "Control de cuentas (UAC)",
        vec![
            piezas::activado(s.uac_activado),
            Span::styled(format!("   {}", s.uac_nivel), tema::tenue()),
        ],
    ));
    let arranque = match s.arranque_seguro {
        Some(_) => piezas::activado(s.arranque_seguro),
        None => Span::styled(
            "no disponible (arranque BIOS heredado o sin acceso)",
            tema::aviso(),
        ),
    };
    lineas.push(piezas::campo("Arranque seguro", vec![arranque]));
    let reinicio = if s.reinicio_pendiente {
        Span::styled("sí", tema::aviso())
    } else {
        Span::styled("no", tema::correcto())
    };
    lineas.push(piezas::campo("Reinicio pendiente", vec![reinicio]));
    for motivo in &s.reinicio_motivos {
        lineas.push(piezas::campo(
            "",
            vec![Span::styled(format!("· {motivo}"), tema::tenue())],
        ));
    }
}

fn tpm(t: &Tpm, lineas: &mut Vec<Line<'static>>) {
    if !t.presente {
        lineas.push(Line::from(Span::styled(
            "Este equipo no tiene TPM o está desactivado en la BIOS.",
            tema::aviso(),
        )));
        return;
    }
    lineas.push(piezas::campo(
        "Presente",
        vec![Span::styled("sí", tema::correcto())],
    ));
    lineas.push(piezas::campo("Versión", vec![texto_o_raya(&t.version)]));
    lineas.push(piezas::campo(
        "Fabricante",
        vec![texto_o_raya(&t.fabricante)],
    ));
    lineas.push(piezas::campo(
        "Habilitado",
        vec![piezas::activado(t.habilitado)],
    ));
    lineas.push(piezas::campo(
        "Activado",
        vec![piezas::activado(t.activado)],
    ));
    lineas.push(piezas::campo(
        "Con propietario",
        vec![piezas::activado(t.con_propietario)],
    ));
}

fn actualizaciones(lista: &[Actualizacion], lineas: &mut Vec<Line<'static>>) {
    if lista.is_empty() {
        lineas.push(piezas::texto_tenue(
            "Windows no informa de actualizaciones instaladas.",
        ));
        return;
    }
    for a in lista.iter().take(MAX_ACTUALIZACIONES) {
        lineas.push(Line::from(vec![
            Span::raw(format!("{:<12} ", a.instalada_el)),
            Span::styled(format!("{:<12} ", a.id), tema::negrita()),
            Span::styled(a.descripcion.clone(), tema::tenue()),
        ]));
    }
    if lista.len() > MAX_ACTUALIZACIONES {
        lineas.push(piezas::texto_tenue(format!(
            "{} y {} más",
            simbolos::actual().elipsis,
            lista.len() - MAX_ACTUALIZACIONES
        )));
    }
}
