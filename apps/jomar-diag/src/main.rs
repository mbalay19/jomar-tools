//! jomar-diag: diagnóstico portable de equipos Windows.

mod app;
mod cli;
mod config;
mod live;
mod sondas;
mod ui;

use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::time::Duration;

use anyhow::{Context, Result, bail};
use clap::Parser;
use jomar_core::sistema;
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
    if let Some(destino) = &args.volcado {
        return volcado(destino);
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

/// Prepara la aplicación: configuración, hilo de datos en vivo y sondas.
fn preparar() -> Result<(App, Receiver<Mensaje>)> {
    let (configuracion, aviso) = config::cargar();
    let (mensajes, peticiones) =
        live::lanzar().context("no se pudo arrancar el hilo de datos en vivo")?;
    let mut app = App::new(
        peticiones,
        sondas::todas(&configuracion),
        sistema::esta_elevado(),
    )
    .context("no se pudo crear el pool de sondas")?;
    if let Some(aviso) = aviso {
        app.avisar(aviso);
    }
    app.ofrecer_wt = cfg!(windows)
        && !sistema::en_windows_terminal()
        && sistema::ruta_windows_terminal().is_some();
    app.lanzar_sondas();
    Ok((app, mensajes))
}

fn bucle(terminal: &mut DefaultTerminal) -> Result<()> {
    let (mut app, mensajes) = preparar()?;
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

/// Alto del lienzo del volcado: de sobra para que ninguna sección quede
/// cortada. Las filas que sobran se descartan al escribir.
const ALTO_VOLCADO: u16 = 160;
const ANCHO_VOLCADO: u16 = 130;

/// Modo de diagnóstico oculto (`--volcado [FICHERO]`): recoge datos reales
/// y vuelca cada sección completa como texto. Sirve para revisar la
/// interfaz sin terminal interactivo y para enviar una captura de un equipo.
fn volcado(destino: &str) -> Result<()> {
    let (mut app, mensajes) = preparar()?;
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
    let mut texto = String::new();
    if !app.esperar_sondas(Duration::from_secs(90)) {
        texto.push_str("[aviso] quedan sondas sin terminar\n");
    }
    if let Some(aviso) = app.aviso() {
        texto.push_str(&format!("[aviso] {aviso}\n"));
    }
    app.foco = app::Foco::Contenido;
    for seccion in Seccion::TODAS {
        app.seccion = seccion;
        let mut terminal = Terminal::new(TestBackend::new(ANCHO_VOLCADO, ALTO_VOLCADO))?;
        terminal.draw(|frame| ui::dibujar(frame, &mut app))?;
        let pantalla = ui::a_texto(terminal.backend().buffer());
        // Fuera las filas en las que solo quedan los marcos verticales.
        for fila in pantalla.lines() {
            if fila.chars().any(|c| !c.is_whitespace() && c != '│') {
                texto.push_str(fila);
                texto.push('\n');
            }
        }
        texto.push('\n');
    }
    if destino == "-" {
        print!("{texto}");
    } else {
        // Con BOM para que el Bloc de notas lo abra como UTF-8.
        let mut bytes = vec![0xEF, 0xBB, 0xBF];
        bytes.extend_from_slice(texto.replace('\n', "\r\n").as_bytes());
        std::fs::write(destino, bytes).with_context(|| format!("no se pudo escribir {destino}"))?;
        println!("Volcado escrito en {destino}");
    }
    Ok(())
}
