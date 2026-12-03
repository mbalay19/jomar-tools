//! jomar-diag: diagnóstico portable de equipos Windows.

mod app;
mod cli;
mod live;
mod ui;

use std::sync::mpsc::RecvTimeoutError;
use std::time::Duration;

use anyhow::{Context, Result, bail};
use clap::Parser;
use ratatui::backend::TestBackend;
use ratatui::crossterm::event::{self, Event};
use ratatui::{DefaultTerminal, Terminal};

use crate::app::{App, Seccion};
use crate::live::Mensaje;

/// Espera máxima a un evento de teclado antes de redibujar. Marca también
/// el retraso máximo con que se pinta una instantánea nueva.
const ESPERA_EVENTOS: Duration = Duration::from_millis(200);

fn main() -> Result<()> {
    let args = cli::Args::parse();
    if args.volcado {
        return volcado();
    }
    ejecutar_tui()
}

fn ejecutar_tui() -> Result<()> {
    // `try_init` activa el modo raw y la pantalla alternativa, e instala un
    // hook de pánico que restaura el terminal antes de mostrar el mensaje.
    // Con `panic = "abort"` el hook se ejecuta igualmente antes de abortar.
    let mut terminal = ratatui::try_init().context("no se pudo inicializar el terminal")?;
    let resultado = bucle(&mut terminal);
    ratatui::restore();
    resultado
}

fn bucle(terminal: &mut DefaultTerminal) -> Result<()> {
    let (mensajes, peticiones) =
        live::lanzar().context("no se pudo arrancar el hilo de datos en vivo")?;
    let mut app = App::new(peticiones);
    loop {
        while let Ok(mensaje) = mensajes.try_recv() {
            app.recibir(mensaje);
        }
        terminal.draw(|frame| ui::dibujar(frame, &mut app))?;
        if app.salir {
            return Ok(());
        }
        if event::poll(ESPERA_EVENTOS)? {
            // Vacía la cola entera antes de redibujar: al mantener pulsada
            // una flecha no se acumula retraso.
            loop {
                if let Event::Key(tecla) = event::read()? {
                    app.tecla(tecla);
                }
                if !event::poll(Duration::ZERO)? {
                    break;
                }
            }
        }
    }
}

/// Modo de diagnóstico oculto (`--volcado`): recoge datos reales y vuelca
/// cada sección como texto por la salida estándar. Sirve para revisar la
/// interfaz sin terminal interactivo.
fn volcado() -> Result<()> {
    let (mensajes, peticiones) = live::lanzar()?;
    let mut app = App::new(peticiones);
    // Tres instantáneas: la primera siempre trae la CPU a cero y la tercera
    // llega ya con la cadencia normal de un segundo.
    let mut recibidas = 0;
    while recibidas < 3 {
        match mensajes.recv_timeout(Duration::from_secs(10)) {
            Ok(mensaje) => {
                if matches!(mensaje, Mensaje::Instantanea(_)) {
                    recibidas += 1;
                }
                app.recibir(mensaje);
            }
            Err(RecvTimeoutError::Timeout) => bail!("el hilo de datos no responde"),
            Err(RecvTimeoutError::Disconnected) => bail!("el hilo de datos ha terminado"),
        }
    }
    app.foco = app::Foco::Contenido;
    for seccion in Seccion::TODAS {
        app.seccion = seccion;
        let mut terminal = Terminal::new(TestBackend::new(120, 36))?;
        terminal.draw(|frame| ui::dibujar(frame, &mut app))?;
        println!("{}", ui::a_texto(terminal.backend().buffer()));
    }
    Ok(())
}
