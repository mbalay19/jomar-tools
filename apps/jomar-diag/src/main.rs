//! jomar-diag: diagnóstico portable de equipos Windows.

mod app;
mod cli;
mod config;
mod escaner;
mod informe;
mod live;
mod sondas;
mod ui;

use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};
use chrono::Local;
use jomar_core::informe::Escrito;
use jomar_core::{diagnostico, sistema};
use ratatui::DefaultTerminal;
use ratatui::crossterm::event::{self, Event};

use crate::app::App;
use crate::informe::{Formatos, Informe};
use crate::live::Mensaje;

/// Espera máxima a un evento de teclado antes de redibujar. Marca también
/// el retraso máximo con que se pinta una instantánea nueva.
const ESPERA_EVENTOS: Duration = Duration::from_millis(200);

/// Códigos de salida de `--report`.
const SALIDA_CORRECTA: u8 = 0;
const SALIDA_CON_ERRORES: u8 = 1;
const SALIDA_SIN_INFORME: u8 = 2;

/// Tiempo máximo que `--report` espera a las sondas. Las que no hayan
/// terminado se anotan en el informe como error.
const LIMITE_SONDAS: Duration = Duration::from_secs(120);

fn main() -> ExitCode {
    let arranque = Instant::now();
    let args = match cli::leer() {
        cli::Orden::Ejecutar(args) => args,
        cli::Orden::Informado => return ExitCode::SUCCESS,
        cli::Orden::UsoIncorrecto(mensaje) => {
            eprintln!("{mensaje}");
            return ExitCode::from(cli::SALIDA_USO_INCORRECTO);
        }
    };
    activar_diagnostico(&args);
    let codigo = if args.report {
        match informe_sin_interfaz(&args) {
            Ok(codigo) => codigo,
            Err(error) => {
                eprintln!("No se ha podido generar el informe: {error:#}");
                SALIDA_SIN_INFORME
            }
        }
    } else {
        match ejecutar_tui(arranque) {
            Ok(()) => SALIDA_CORRECTA,
            Err(error) => {
                eprintln!("Error: {error:#}");
                SALIDA_CON_ERRORES
            }
        }
    };
    diagnostico::anotar(format!("fin: código de salida {codigo}"));
    ExitCode::from(codigo)
}

/// Activa el registro de diagnóstico si se ha pedido (argumento oculto o
/// variable de entorno) y anota con qué identidad arranca este proceso.
fn activar_diagnostico(args: &cli::Args) {
    let fichero = args.log.clone().or_else(|| {
        std::env::var_os(diagnostico::VARIABLE)
            .filter(|valor| !valor.is_empty())
            .map(PathBuf::from)
    });
    let Some(fichero) = fichero else {
        return;
    };
    diagnostico::activar(&fichero);
    // Un pánico también queda anotado. El hook se instala antes que el de
    // ratatui, que lo encadena tras restaurar el terminal.
    let anterior = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        diagnostico::anotar(format!("fin: pánico: {info}"));
        anterior(info);
    }));
    let (padre, nombre_padre) = proceso_padre();
    diagnostico::anotar(format!(
        "inicio: jomar-diag {} exe={:?} padre={padre} ({nombre_padre}) elevacion={:?} \
         WT_SESSION={:?} directorio={:?} argumentos={:?}",
        env!("CARGO_PKG_VERSION"),
        std::env::current_exe().unwrap_or_default(),
        sistema::elevacion(),
        std::env::var_os("WT_SESSION"),
        std::env::current_dir().unwrap_or_default(),
        std::env::args_os().skip(1).collect::<Vec<_>>(),
    ));
}

/// PID y nombre del proceso padre, para el registro de diagnóstico.
fn proceso_padre() -> (String, String) {
    let desconocido = || ("?".to_owned(), "desconocido".to_owned());
    let Ok(mut sistema) = sysinfo::System::new() else {
        return desconocido();
    };
    sistema.refresh_processes_specifics(
        sysinfo::ProcessesToUpdate::All,
        true,
        sysinfo::ProcessRefreshKind::nothing(),
    );
    let Some(padre) = sistema
        .process(sysinfo::Pid::from_u32(std::process::id()))
        .and_then(sysinfo::Process::parent)
    else {
        return desconocido();
    };
    let nombre = sistema.process(padre).map_or_else(
        || "ya no existe".to_owned(),
        |proceso| proceso.name().to_string_lossy().into_owned(),
    );
    (padre.to_string(), nombre)
}

fn ejecutar_tui(arranque: Instant) -> Result<()> {
    // `try_init` activa el modo raw y la pantalla alternativa, e instala un
    // hook de pánico que restaura el terminal antes de mostrar el mensaje.
    // Con `panic = "abort"` el hook se ejecuta igualmente antes de abortar.
    let mut terminal = ratatui::try_init().context("no se pudo inicializar el terminal")?;
    diagnostico::anotar("interfaz: terminal inicializado");
    // En la consola clásica la ventana lleva el icono genérico de conhost:
    // se le pone el de la herramienta hasta que esta termine.
    let _icono = if sistema::en_windows_terminal() {
        None
    } else {
        sistema::poner_icono_consola()
    };
    let resultado = bucle(&mut terminal, arranque);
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
    // Estando elevado no se ofrece: Windows Terminal abriría la herramienta
    // en su ventana de siempre, sin elevar, y se perdería el administrador.
    app.ofrecer_wt = cfg!(windows)
        && !app.admin
        && !sistema::en_windows_terminal()
        && sistema::ruta_windows_terminal().is_some();
    app.destinos = informe::destinos_por_defecto();
    app.opciones_escaner = configuracion.escaner;
    app.lanzar_sondas();
    Ok((app, mensajes))
}

fn bucle(terminal: &mut DefaultTerminal, arranque: Instant) -> Result<()> {
    let (mut app, mensajes) = preparar()?;
    let mut primera_pantalla = true;
    loop {
        while let Ok(mensaje) = mensajes.try_recv() {
            app.recibir(mensaje);
        }
        // Avanza lo que esté en marcha en segundo plano (la exportación).
        app.tic();
        terminal.draw(|frame| ui::dibujar(frame, &mut app))?;
        if primera_pantalla {
            // Sirve para medir el arranque: de aquí en adelante el usuario
            // ya ve la interfaz, aunque las sondas sigan trabajando.
            primera_pantalla = false;
            diagnostico::anotar(format!(
                "interfaz: primera pantalla a los {} ms del arranque",
                arranque.elapsed().as_millis()
            ));
        }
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

/// Código de salida de `--report` una vez escrito el informe: distingue el
/// informe completo del que lleva alguna sonda en error.
fn codigo_de_salida(informe: &Informe) -> u8 {
    if informe.sondas_con_error().is_empty() {
        SALIDA_CORRECTA
    } else {
        SALIDA_CON_ERRORES
    }
}

/// Modo sin interfaz (`--report`): ejecuta todas las sondas, escribe el
/// informe, imprime dónde ha quedado y devuelve el código de salida.
fn informe_sin_interfaz(args: &cli::Args) -> Result<u8> {
    let (mut app, mensajes) = preparar()?;
    if let Some(carpeta) = &args.out {
        // Si se pide una carpeta concreta no hay alternativa: escribir en
        // otro sitio sin avisar rompería el script que la espera ahí.
        app.destinos = vec![carpeta.clone()];
    }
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
    let completas = app.esperar_sondas(LIMITE_SONDAS);
    if args.escanear_red {
        escanear_red(&mut app);
    }

    let ahora = Local::now();
    let informe = informe::construir(&app, ahora);
    let formatos = Formatos {
        txt: !args.solo_json,
        json: !args.solo_txt,
    };
    let ficheros =
        informe::ficheros(&mut app, &informe, ahora, formatos).map_err(anyhow::Error::msg)?;
    let base = jomar_core::informe::nombre_base(&app.equipo, &informe::marca(ahora));
    let escrito = jomar_core::informe::escribir(&app.destinos, &base, &ficheros)?;
    imprimir_resultado(&escrito, &informe, completas);
    Ok(codigo_de_salida(&informe))
}

/// Escanea la red local para incluirla en el informe (`--escanear-red`).
/// Pedirlo en la línea de órdenes es la confirmación; lo que no se hace
/// sin más es pasar del límite de direcciones, porque aquí no hay a quién
/// preguntar una segunda vez.
fn escanear_red(app: &mut App) {
    let Some(datos) = app.datos(sondas::id::CONFIG_RED) else {
        eprintln!("Aviso: no se ha escaneado la red: no se conoce su configuración.");
        return;
    };
    let sondas::Datos::ConfigRed(adaptadores) = datos.as_ref() else {
        return;
    };
    let opciones = app.opciones_escaner.clone();
    let plan = app.escaner.plan(adaptadores, &opciones);
    if plan.vacio() || plan.inabarcable() {
        eprintln!("Aviso: no se ha escaneado la red: no hay ninguna red local que escanear.");
        return;
    }
    if plan.supera(opciones.limite_direcciones) {
        eprintln!(
            "Aviso: no se ha escaneado la red: son {} direcciones, más del límite de {}. \
             Para escanearla, sube «limite_direcciones» en la sección [escaner] de {}.",
            plan.total,
            opciones.limite_direcciones,
            config::NOMBRE_FICHERO
        );
        return;
    }
    let subredes: Vec<String> = plan.subredes.iter().map(ToString::to_string).collect();
    eprintln!(
        "Escaneando la red {} ({} direcciones)…",
        subredes.join(", "),
        plan.total
    );
    let red: std::sync::Arc<dyn jomar_core::escaner::motor::Red> =
        std::sync::Arc::new(jomar_core::escaner::motor::RedReal);
    let escaneo = jomar_core::escaner::motor::escanear(
        &red,
        &plan,
        &opciones,
        false,
        &std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false)),
        &mut |_| {},
    );
    eprintln!(
        "Encontrados {} dispositivos en {} ms.",
        escaneo.dispositivos.len(),
        escaneo.duracion_ms
    );
    app.escaner.resultado = Some(escaneo);
}

fn imprimir_resultado(escrito: &Escrito, informe: &Informe, completas: bool) {
    println!("Informe escrito:");
    for fichero in &escrito.ficheros {
        println!("  {}", fichero.display());
    }
    if let Some(motivo) = &escrito.motivo_alternativa {
        eprintln!("Aviso: no se pudo guardar en la carpeta prevista ({motivo}).");
    }
    if !informe.equipo.elevado {
        eprintln!("Aviso: generado sin administrador; hay secciones incompletas.");
    }
    if !completas {
        eprintln!("Aviso: alguna sonda no terminó a tiempo.");
    }
    let errores = informe.sondas_con_error();
    if !errores.is_empty() {
        eprintln!("Sondas con error: {}", errores.join(", "));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::pruebas::{SondaFija, app_con_sondas, sondas_de_ejemplo};
    use crate::sondas::id;
    use jomar_core::error::ErrorSonda;
    use std::sync::Arc;

    fn informe_con(respuesta: Result<sondas::Datos, ErrorSonda>) -> Informe {
        let mut sondas = sondas_de_ejemplo();
        sondas.retain(|s| s.id() != id::WIFI);
        sondas.push(Arc::new(SondaFija {
            id: id::WIFI,
            respuesta,
        }));
        let (app, _rx) = app_con_sondas(sondas);
        app.lanzar_sondas();
        assert!(app.esperar_sondas(Duration::from_secs(10)));
        informe::construir(&app, Local::now())
    }

    #[test]
    fn codigos_de_salida_del_informe() {
        // Todo bien.
        let bien = informe_con(Ok(sondas::Datos::Wifi(Vec::new())));
        assert_eq!(codigo_de_salida(&bien), SALIDA_CORRECTA);
        // Que falte la elevación o que algo no exista no es un error.
        for esperado in [
            ErrorSonda::RequiereAdmin,
            ErrorSonda::NoDisponible("sin Wi-Fi".into()),
        ] {
            assert_eq!(
                codigo_de_salida(&informe_con(Err(esperado))),
                SALIDA_CORRECTA
            );
        }
        // Una sonda que falla de verdad deja el informe escrito, con código 1.
        for fallo in [
            ErrorSonda::Fallo("WMI no responde".into()),
            ErrorSonda::TiempoAgotado,
        ] {
            assert_eq!(
                codigo_de_salida(&informe_con(Err(fallo))),
                SALIDA_CON_ERRORES
            );
        }
        assert_eq!(
            (SALIDA_CORRECTA, SALIDA_CON_ERRORES, SALIDA_SIN_INFORME),
            (0, 1, 2)
        );
    }
}
