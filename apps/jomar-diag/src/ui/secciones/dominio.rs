use jomar_core::types::{EstadoAd, TipoEntra, Union};
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::text::{Line, Span};

use crate::app::{App, Seccion};
use crate::sondas::{Datos, id};
use crate::ui::{piezas, simbolos, tema};

pub fn dibujar(frame: &mut Frame, area: Rect, app: &mut App) {
    let mut lineas = Vec::new();
    let estado = app.sonda(id::UNION);
    match piezas::datos_o_motivo(&estado, &mut lineas).as_deref() {
        Some(Datos::Union(union)) => lineas_union(union, area.width, &mut lineas),
        _ => lineas.insert(0, piezas::apartado("Unión del equipo", area.width)),
    }
    piezas::parrafo_desplazable(
        frame,
        area,
        lineas,
        &mut app.desplazamiento[Seccion::Dominio.indice()],
    );
}

/// Valor de texto, o «—» atenuado si está vacío.
fn valor(texto: &str) -> Vec<Span<'static>> {
    if texto.is_empty() {
        vec![Span::styled(simbolos::actual().raya, tema::tenue())]
    } else {
        vec![Span::raw(texto.to_owned())]
    }
}

fn lineas_union(union: &Union, ancho: u16, lineas: &mut Vec<Line<'static>>) {
    lineas.push(piezas::apartado("Active Directory", ancho));
    let estado_ad = match union.ad {
        EstadoAd::Dominio => "Unido a un dominio",
        EstadoAd::GrupoDeTrabajo => "Grupo de trabajo (sin dominio)",
        EstadoAd::SinUnir => "Sin unir",
        EstadoAd::Desconocido => "Desconocido",
    };
    lineas.push(piezas::campo("Estado", vec![Span::raw(estado_ad)]));
    let etiqueta_nombre = if union.ad == EstadoAd::Dominio {
        "Dominio"
    } else {
        "Grupo de trabajo"
    };
    lineas.push(piezas::campo(etiqueta_nombre, valor(&union.ad_nombre)));
    if let Some(dc) = &union.controlador {
        lineas.push(piezas::campo("Controlador de dominio", valor(&dc.nombre)));
        lineas.push(piezas::campo("Dirección", valor(&dc.direccion)));
        lineas.push(piezas::campo("Dominio DNS", valor(&dc.dominio)));
        lineas.push(piezas::campo("Bosque", valor(&dc.bosque)));
        lineas.push(piezas::campo("Sitio", valor(&dc.sitio)));
    } else if let Some(motivo) = &union.controlador_error {
        lineas.push(piezas::campo(
            "Controlador de dominio",
            vec![Span::styled(motivo.clone(), tema::aviso())],
        ));
    }
    lineas.push(Line::raw(""));

    lineas.push(piezas::apartado("Microsoft Entra ID", ancho));
    let Some(entra) = &union.entra else {
        let motivo = match &union.entra_error {
            Some(error) => Span::styled(format!("no se pudo consultar: {error}"), tema::critico()),
            None => Span::raw("No unido a Entra ID"),
        };
        lineas.push(piezas::campo("Estado", vec![motivo]));
        return;
    };
    let bien = simbolos::actual().bien;
    let estado_entra = match (entra.tipo, union.hibrido()) {
        (TipoEntra::Unido, true) => {
            Span::styled(format!("{bien} Unido (híbrido con AD)"), tema::correcto())
        }
        (TipoEntra::Unido, false) => Span::styled(format!("{bien} Unido"), tema::correcto()),
        (TipoEntra::Registrado, _) => Span::styled(
            "Solo hay una cuenta profesional registrada (el equipo no está unido)",
            tema::aviso(),
        ),
        (TipoEntra::Desconocido, _) => Span::styled("Tipo de unión desconocido", tema::aviso()),
    };
    lineas.push(piezas::campo("Estado", vec![estado_entra]));
    lineas.push(piezas::campo("Tenant", valor(&entra.tenant_nombre)));
    lineas.push(piezas::campo("Id. del tenant", valor(&entra.tenant_id)));
    lineas.push(piezas::campo("DeviceId", valor(&entra.dispositivo_id)));
    lineas.push(piezas::campo("Unido por", valor(&entra.usuario_union)));
    lineas.push(piezas::campo(
        "Cuenta del usuario",
        valor(&entra.usuario_actual),
    ));
    lineas.push(piezas::campo(
        "Proveedor de identidad",
        valor(&entra.idp_dominio),
    ));
    lineas.push(Line::raw(""));

    lineas.push(piezas::apartado("MDM / Intune", ancho));
    let gestionado = if entra.gestionado_por_mdm() {
        Span::styled(format!("{bien} Inscrito en MDM"), tema::correcto())
    } else {
        Span::styled("No inscrito en MDM", tema::aviso())
    };
    lineas.push(piezas::campo("Estado", vec![gestionado]));
    lineas.push(piezas::campo("URL de inscripción", valor(&entra.mdm_url)));
    lineas.push(piezas::campo(
        "URL de cumplimiento",
        valor(&entra.mdm_cumplimiento_url),
    ));
}
