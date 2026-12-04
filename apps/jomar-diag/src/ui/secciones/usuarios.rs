use jomar_core::types::{MiembroGrupo, Perfil, Sesion, UsuarioActual, UsuarioLocal};
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::text::{Line, Span};

use crate::app::{App, Seccion};
use crate::sondas::{Datos, id};
use crate::ui::{piezas, simbolos, tema};

pub fn dibujar(frame: &mut Frame, area: Rect, app: &mut App) {
    let ancho = area.width;
    let mut lineas = Vec::new();

    lineas.push(piezas::apartado("Usuario actual", ancho));
    if let Some(Datos::UsuarioActual(usuario)) =
        piezas::datos_o_motivo(&app.sonda(id::USUARIO_ACTUAL), &mut lineas).as_deref()
    {
        usuario_actual(usuario, &mut lineas);
    }
    lineas.push(Line::raw(""));

    lineas.push(piezas::apartado("Sesiones abiertas", ancho));
    if let Some(Datos::Sesiones(lista)) =
        piezas::datos_o_motivo(&app.sonda(id::SESIONES), &mut lineas).as_deref()
    {
        sesiones(lista, &mut lineas);
    }
    lineas.push(Line::raw(""));

    lineas.push(piezas::apartado("Usuarios locales", ancho));
    if let Some(Datos::UsuariosLocales(lista)) =
        piezas::datos_o_motivo(&app.sonda(id::USUARIOS_LOCALES), &mut lineas).as_deref()
    {
        usuarios_locales(lista, &mut lineas);
    }
    lineas.push(Line::raw(""));

    lineas.push(piezas::apartado("Grupo de administradores", ancho));
    if let Some(Datos::Administradores(lista)) =
        piezas::datos_o_motivo(&app.sonda(id::ADMINISTRADORES), &mut lineas).as_deref()
    {
        administradores(lista, &mut lineas);
    }
    lineas.push(Line::raw(""));

    lineas.push(piezas::apartado("Perfiles en disco", ancho));
    if let Some(Datos::Perfiles(lista)) =
        piezas::datos_o_motivo(&app.sonda(id::PERFILES), &mut lineas).as_deref()
    {
        perfiles(lista, &mut lineas);
    }

    piezas::parrafo_desplazable(
        frame,
        area,
        lineas,
        &mut app.desplazamiento[Seccion::Usuarios.indice()],
    );
}

fn cabecera(texto: String) -> Line<'static> {
    Line::from(Span::styled(texto, tema::tenue()))
}

fn ninguno(lineas: &mut Vec<Line<'static>>, texto: &str) {
    lineas.push(piezas::texto_tenue(texto.to_owned()));
}

fn usuario_actual(usuario: &UsuarioActual, lineas: &mut Vec<Line<'static>>) {
    lineas.push(piezas::campo(
        "Cuenta",
        vec![Span::raw(usuario.cuenta.clone())],
    ));
    lineas.push(piezas::campo("SID", vec![Span::raw(usuario.sid.clone())]));
    lineas.push(piezas::campo(
        "Proceso elevado",
        vec![if usuario.elevado {
            Span::styled("sí", tema::correcto())
        } else {
            Span::raw("no")
        }],
    ));
}

fn sesiones(lista: &[Sesion], lineas: &mut Vec<Line<'static>>) {
    if lista.is_empty() {
        ninguno(lineas, "No hay sesiones de usuario.");
        return;
    }
    lineas.push(cabecera(format!(
        "{:<4} {:<32} {:<14} {}",
        "Id", "Usuario", "Estado", "Estación"
    )));
    for s in lista {
        let cuenta = if s.dominio.is_empty() {
            s.usuario.clone()
        } else {
            format!("{}\\{}", s.dominio, s.usuario)
        };
        let estilo = if s.estado == "activa" {
            tema::correcto()
        } else {
            tema::tenue()
        };
        lineas.push(Line::from(vec![
            Span::raw(format!("{:<4} {:<32} ", s.id, cuenta)),
            Span::styled(format!("{:<14} ", s.estado), estilo),
            Span::raw(s.estacion.clone()),
        ]));
    }
}

fn usuarios_locales(lista: &[UsuarioLocal], lineas: &mut Vec<Line<'static>>) {
    if lista.is_empty() {
        ninguno(lineas, "No hay cuentas locales.");
        return;
    }
    lineas.push(cabecera(format!(
        "{:<22} {:<13} {:<7} {:<18} {}",
        "Cuenta", "Estado", "Admin", "Último inicio", "Contraseña"
    )));
    for u in lista {
        let (estado, estilo) = if u.bloqueado {
            ("bloqueada", tema::critico())
        } else if u.activo {
            ("activa", tema::correcto())
        } else {
            ("desactivada", tema::tenue())
        };
        // Windows no anota los inicios de las cuentas vinculadas a una
        // cuenta de Microsoft: para esas vale el último uso del perfil. Sin
        // ninguno de los dos datos no se afirma «nunca»: no se sabe.
        let raya = simbolos::actual().raya;
        let ultimo = match (u.ultimo_inicio, &u.ultimo_uso_perfil) {
            (Some(inicio), _) => piezas::fecha_local(inicio),
            (None, Some(perfil)) => perfil.clone(),
            (None, None) => raya.to_owned(),
        };
        let mut contrasena = match u.contrasena_dias_fiable() {
            Some(dias) => format!("hace {dias} días"),
            None => raya.to_owned(),
        };
        if !u.contrasena_caduca {
            contrasena.push_str(" · no caduca");
        }
        // Una cuenta activa que admite contraseña vacía es un riesgo.
        let sin_contrasena = (!u.contrasena_obligatoria).then(|| {
            let estilo = if u.activo {
                tema::critico()
            } else {
                tema::tenue()
            };
            Span::styled(" · no obligatoria", estilo)
        });
        let mut tramos = vec![
            Span::styled(format!("{:<22} ", u.nombre), tema::negrita()),
            Span::styled(format!("{estado:<13} "), estilo),
            Span::raw(format!("{:<7} ", if u.administrador { "sí" } else { "no" })),
            Span::raw(format!("{ultimo:<18} ")),
            Span::raw(contrasena),
        ];
        tramos.extend(sin_contrasena);
        lineas.push(Line::from(tramos));
        let descripcion = [u.nombre_completo.as_str(), u.comentario.as_str()]
            .into_iter()
            .filter(|t| !t.is_empty())
            .collect::<Vec<_>>()
            .join(" · ");
        if !descripcion.is_empty() {
            lineas.push(piezas::texto_tenue(format!("  {descripcion}")));
        }
    }
}

fn administradores(lista: &[MiembroGrupo], lineas: &mut Vec<Line<'static>>) {
    if lista.is_empty() {
        ninguno(lineas, "El grupo no tiene miembros.");
        return;
    }
    for m in lista {
        let cuenta = if m.cuenta.is_empty() {
            // Típico de cuentas de Entra ID: Windows solo guarda el SID.
            Span::styled("(cuenta sin resolver)", tema::aviso())
        } else {
            Span::styled(m.cuenta.clone(), tema::negrita())
        };
        lineas.push(Line::from(vec![
            cuenta,
            Span::styled(format!("  {}", m.tipo), tema::tenue()),
        ]));
        lineas.push(piezas::texto_tenue(format!("  {}", m.sid)));
    }
}

fn perfiles(lista: &[Perfil], lineas: &mut Vec<Line<'static>>) {
    if lista.is_empty() {
        ninguno(lineas, "No hay perfiles de usuario.");
        return;
    }
    lineas.push(cabecera(format!(
        "{:<18} {:<32} {}",
        "Último uso", "Cuenta", "Carpeta"
    )));
    for p in lista {
        let ultimo = p.ultimo_uso.clone().unwrap_or_else(|| "desconocido".into());
        let cuenta = p
            .cuenta
            .clone()
            .unwrap_or_else(|| "(cuenta sin resolver)".into());
        let mut tramos = vec![
            Span::raw(format!("{ultimo:<18} {cuenta:<32} ")),
            Span::raw(p.ruta.clone()),
        ];
        if p.cargado {
            tramos.push(Span::styled("  en uso", tema::correcto()));
        }
        lineas.push(Line::from(tramos));
    }
}
