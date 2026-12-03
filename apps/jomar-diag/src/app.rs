//! Estado de la aplicación y manejo del teclado. No dibuja nada: eso es
//! cosa de `ui`.

use std::collections::VecDeque;
use std::io;
use std::sync::Arc;
use std::sync::mpsc::Sender;
use std::time::{Duration, Instant};

use jomar_core::alerts::UMBRAL_CPU_PCT;
use jomar_core::format;
use jomar_core::pool::{Estado, Pool};
use jomar_core::probe::Contexto;
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use ratatui::widgets::TableState;

use crate::live::{INTERVALO, Instantanea, Mensaje, Peticion, Proceso};
use crate::sondas::{self, Datos, Sonda};

/// Muestras de historial que se guardan para las gráficas (2 minutos).
pub const HISTORIAL: usize = 120;
/// Tiempo que permanece un aviso en la barra inferior.
const DURACION_AVISO: Duration = Duration::from_secs(5);
/// Hilos del pool de sondas. Suficientes para que una sonda lenta no
/// retenga a las demás, sin saturar un equipo modesto.
const HILOS_SONDAS: usize = 4;
/// Líneas que avanza PgUp/PgDn en las secciones de texto.
const PAGINA: usize = 10;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Seccion {
    Resumen,
    Cpu,
    Memoria,
    Discos,
    Procesos,
    Red,
    Dominio,
    Usuarios,
    Seguridad,
    Hardware,
    Software,
    Servicios,
    Eventos,
    Exportar,
}

impl Seccion {
    pub const TODAS: [Seccion; 14] = [
        Seccion::Resumen,
        Seccion::Cpu,
        Seccion::Memoria,
        Seccion::Discos,
        Seccion::Procesos,
        Seccion::Red,
        Seccion::Dominio,
        Seccion::Usuarios,
        Seccion::Seguridad,
        Seccion::Hardware,
        Seccion::Software,
        Seccion::Servicios,
        Seccion::Eventos,
        Seccion::Exportar,
    ];

    pub fn indice(self) -> usize {
        Self::TODAS.iter().position(|s| *s == self).unwrap_or(0)
    }

    pub fn titulo(self) -> &'static str {
        match self {
            Seccion::Resumen => "Resumen",
            Seccion::Cpu => "CPU",
            Seccion::Memoria => "Memoria",
            Seccion::Discos => "Discos",
            Seccion::Procesos => "Procesos",
            Seccion::Red => "Red",
            Seccion::Dominio => "Dominio / Entra ID",
            Seccion::Usuarios => "Usuarios",
            Seccion::Seguridad => "Seguridad",
            Seccion::Hardware => "Hardware",
            Seccion::Software => "Software",
            Seccion::Servicios => "Servicios / Inicio",
            Seccion::Eventos => "Eventos",
            Seccion::Exportar => "Exportar",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Foco {
    Menu,
    Contenido,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OrdenProcesos {
    Cpu,
    Memoria,
    Nombre,
    Pid,
}

impl OrdenProcesos {
    /// Sentido natural de cada columna: los consumos de mayor a menor, los
    /// identificadores de menor a mayor.
    fn descendente_por_defecto(self) -> bool {
        matches!(self, OrdenProcesos::Cpu | OrdenProcesos::Memoria)
    }
}

/// Estado propio de la tabla de procesos.
#[derive(Debug)]
pub struct VistaProcesos {
    pub orden: OrdenProcesos,
    pub descendente: bool,
    pub filtro: String,
    pub editando_filtro: bool,
    pub indice: usize,
    /// PID elegido por el usuario: la selección sigue a ese proceso aunque
    /// la tabla se reordene en cada refresco. Mientras sea `None` (no se ha
    /// movido el cursor) la selección se queda en su fila.
    pub pid: Option<u32>,
    pub tabla: TableState,
    /// Filas visibles en el último dibujado, para PgUp/PgDn.
    pub pagina: usize,
}

/// Proceso pendiente de confirmación para finalizarlo.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Confirmacion {
    pub pid: u32,
    pub nombre: String,
}

pub struct App {
    pub seccion: Seccion,
    pub foco: Foco,
    pub salir: bool,
    pub ayuda: bool,
    pub equipo: String,
    pub usuario: String,
    /// `None` mientras no se haya comprobado la elevación.
    pub admin: Option<bool>,
    /// Estado de unión (Entra / AD / grupo de trabajo), cuando se conozca.
    pub union: Option<String>,
    pub vivo: Option<Instantanea>,
    /// Motivo por el que no hay datos en vivo, si el hilo no pudo arrancar.
    pub fallo_vivo: Option<String>,
    pub hist_cpu: VecDeque<u64>,
    pub hist_ram: VecDeque<u64>,
    pub hist_swap: VecDeque<u64>,
    /// Segundos consecutivos con la CPU por encima del umbral de alerta.
    pub cpu_alta_segundos: u64,
    /// Desplazamiento vertical de cada sección de texto.
    pub desplazamiento: [usize; Seccion::TODAS.len()],
    pub procesos: VistaProcesos,
    pub confirmacion: Option<Confirmacion>,
    aviso: Option<(String, Instant)>,
    peticiones: Sender<Peticion>,
    pool: Pool<Datos>,
    sondas: Vec<Sonda>,
}

impl App {
    /// Crea la aplicación. Las sondas no se lanzan hasta llamar a
    /// [`App::lanzar_sondas`].
    pub fn new(peticiones: Sender<Peticion>, sondas: Vec<Sonda>) -> io::Result<Self> {
        let pool = Pool::new(HILOS_SONDAS, Contexto::default())?;
        Ok(Self {
            seccion: Seccion::Resumen,
            foco: Foco::Menu,
            salir: false,
            ayuda: false,
            equipo: sysinfo::System::host_name().unwrap_or_else(|_| "EQUIPO".into()),
            usuario: std::env::var("USERNAME")
                .or_else(|_| std::env::var("USER"))
                .unwrap_or_else(|_| "desconocido".into()),
            admin: None,
            union: None,
            vivo: None,
            fallo_vivo: None,
            hist_cpu: VecDeque::with_capacity(HISTORIAL),
            hist_ram: VecDeque::with_capacity(HISTORIAL),
            hist_swap: VecDeque::with_capacity(HISTORIAL),
            cpu_alta_segundos: 0,
            desplazamiento: [0; Seccion::TODAS.len()],
            procesos: VistaProcesos {
                orden: OrdenProcesos::Cpu,
                descendente: true,
                filtro: String::new(),
                editando_filtro: false,
                indice: 0,
                pid: None,
                tabla: TableState::default(),
                pagina: PAGINA,
            },
            confirmacion: None,
            aviso: None,
            peticiones,
            pool,
            sondas,
        })
    }

    /// Encola todas las sondas. Se van resolviendo en segundo plano.
    pub fn lanzar_sondas(&self) {
        for sonda in &self.sondas {
            self.pool.lanzar(Arc::clone(sonda));
        }
    }

    /// Estado actual de una sonda, para dibujarla.
    pub fn sonda(&self, id: &str) -> Estado<Datos> {
        self.pool.almacen().estado(id)
    }

    /// Sondas encoladas o en ejecución.
    pub fn sondas_activas(&self) -> usize {
        self.pool.almacen().activas()
    }

    /// Espera a que terminen las sondas en curso (modo sin interfaz).
    pub fn esperar_sondas(&self, limite: Duration) -> bool {
        self.pool.almacen().esperar_inactivo(limite)
    }

    /// Vuelve a lanzar las sondas de la sección actual.
    fn refrescar_seccion(&mut self) {
        let ids = sondas::de_seccion(self.seccion);
        if ids.is_empty() {
            self.avisar("Esta sección se refresca sola cada segundo");
            return;
        }
        let mut lanzadas = 0;
        for sonda in &self.sondas {
            if ids.contains(&sonda.id()) && self.pool.lanzar(Arc::clone(sonda)) {
                lanzadas += 1;
            }
        }
        if lanzadas == 0 {
            self.avisar("Ya se está actualizando esta sección");
        } else {
            self.avisar(format!("Actualizando {}…", self.seccion.titulo()));
        }
    }

    /// Aviso vigente para la barra inferior, si lo hay.
    pub fn aviso(&self) -> Option<&str> {
        self.aviso
            .as_ref()
            .filter(|(_, cuando)| cuando.elapsed() < DURACION_AVISO)
            .map(|(texto, _)| texto.as_str())
    }

    pub fn avisar(&mut self, texto: impl Into<String>) {
        self.aviso = Some((texto.into(), Instant::now()));
    }

    /// Incorpora un mensaje del hilo de datos en vivo.
    pub fn recibir(&mut self, mensaje: Mensaje) {
        match mensaje {
            Mensaje::Instantanea(instantanea) => {
                let m = &instantanea.memoria;
                empujar(&mut self.hist_cpu, instantanea.cpu.uso.round() as u64);
                empujar(
                    &mut self.hist_ram,
                    format::porcentaje(m.usada, m.total).round() as u64,
                );
                empujar(
                    &mut self.hist_swap,
                    format::porcentaje(m.swap_usada, m.swap_total).round() as u64,
                );
                if f64::from(instantanea.cpu.uso) > UMBRAL_CPU_PCT {
                    self.cpu_alta_segundos += INTERVALO.as_secs();
                } else {
                    self.cpu_alta_segundos = 0;
                }
                self.vivo = Some(*instantanea);
                self.resincronizar_seleccion();
            }
            Mensaje::Fallo(motivo) => self.fallo_vivo = Some(motivo),
            Mensaje::Finalizado {
                pid,
                nombre,
                resultado,
            } => match resultado {
                Ok(()) => self.avisar(format!("Proceso {nombre} (PID {pid}) finalizado")),
                Err(motivo) => {
                    self.avisar(format!("No se pudo finalizar el PID {pid}: {motivo}"));
                }
            },
        }
    }

    /// Procesos tras aplicar filtro y orden, tal como se ven en la tabla.
    pub fn procesos_visibles(&self) -> Vec<&Proceso> {
        let procesos = self.vivo.as_ref().map_or(&[][..], |v| &v.procesos[..]);
        filtrar_y_ordenar(
            procesos,
            &self.procesos.filtro,
            self.procesos.orden,
            self.procesos.descendente,
        )
    }

    /// Tras un refresco o un cambio de filtro, recoloca el cursor sobre el
    /// mismo PID; si el proceso ya no está, conserva la posición.
    fn resincronizar_seleccion(&mut self) {
        let visibles = self.procesos_visibles();
        let posicion = self
            .procesos
            .pid
            .and_then(|pid| visibles.iter().position(|p| p.pid == pid));
        let indice =
            posicion.unwrap_or_else(|| self.procesos.indice.min(visibles.len().saturating_sub(1)));
        // Si el proceso seguido ha desaparecido, se pasa a seguir al que
        // ocupa ahora su fila.
        let pid = self
            .procesos
            .pid
            .and_then(|_| visibles.get(indice).map(|p| p.pid));
        self.procesos.indice = indice;
        self.procesos.pid = pid;
    }

    fn seleccionar_proceso(&mut self, indice: usize) {
        let visibles = self.procesos_visibles();
        let indice = indice.min(visibles.len().saturating_sub(1));
        let pid = visibles.get(indice).map(|p| p.pid);
        self.procesos.indice = indice;
        self.procesos.pid = pid;
    }

    pub fn tecla(&mut self, tecla: KeyEvent) {
        // En Windows, crossterm entrega un evento al pulsar y otro al
        // soltar: sin este filtro cada tecla contaría dos veces.
        if tecla.kind != KeyEventKind::Press {
            return;
        }
        if tecla.modifiers.contains(KeyModifiers::CONTROL) && tecla.code == KeyCode::Char('c') {
            self.salir = true;
            return;
        }
        if self.confirmacion.is_some() {
            self.tecla_confirmacion(tecla.code);
        } else if self.ayuda {
            if matches!(
                tecla.code,
                KeyCode::Esc | KeyCode::Enter | KeyCode::Char('?' | 'q')
            ) {
                self.ayuda = false;
            }
        } else if self.procesos.editando_filtro {
            self.tecla_filtro(tecla.code);
        } else if !self.tecla_global(tecla.code) {
            match self.foco {
                Foco::Menu => self.tecla_menu(tecla.code),
                Foco::Contenido => self.tecla_contenido(tecla.code),
            }
        }
    }

    fn tecla_confirmacion(&mut self, codigo: KeyCode) {
        match codigo {
            // Solo «s» confirma: Enter no, para que no se cierre un proceso
            // por inercia al aceptar un diálogo.
            KeyCode::Char('s' | 'S') => {
                if let Some(c) = self.confirmacion.take()
                    && self
                        .peticiones
                        .send(Peticion::FinalizarProceso(c.pid))
                        .is_err()
                {
                    self.avisar("El hilo de datos no responde");
                }
            }
            KeyCode::Char('n' | 'N') | KeyCode::Esc => self.confirmacion = None,
            _ => {}
        }
    }

    fn tecla_filtro(&mut self, codigo: KeyCode) {
        match codigo {
            KeyCode::Enter => self.procesos.editando_filtro = false,
            KeyCode::Esc => {
                self.procesos.filtro.clear();
                self.procesos.editando_filtro = false;
            }
            KeyCode::Backspace => {
                self.procesos.filtro.pop();
            }
            KeyCode::Char(c) => self.procesos.filtro.push(c),
            _ => return,
        }
        self.resincronizar_seleccion();
    }

    /// Atajos que valen en cualquier foco. Devuelve `true` si consumió la tecla.
    fn tecla_global(&mut self, codigo: KeyCode) -> bool {
        match codigo {
            KeyCode::Char('q') => self.salir = true,
            KeyCode::Char('?') => self.ayuda = true,
            KeyCode::Char(c @ '1'..='9') => {
                let indice = c as usize - '1' as usize;
                self.seccion = Seccion::TODAS[indice];
            }
            KeyCode::Char('r') => self.refrescar_seccion(),
            KeyCode::Char('e') => self.avisar("Exportar: aún no disponible en esta versión"),
            KeyCode::Char('a') => {
                self.avisar("Relanzar como administrador: aún no disponible en esta versión");
            }
            _ => return false,
        }
        true
    }

    fn tecla_menu(&mut self, codigo: KeyCode) {
        let ultimo = Seccion::TODAS.len() - 1;
        let actual = self.seccion.indice();
        let nuevo = match codigo {
            KeyCode::Up | KeyCode::Char('k') => actual.saturating_sub(1),
            KeyCode::Down | KeyCode::Char('j') => (actual + 1).min(ultimo),
            KeyCode::Home => 0,
            KeyCode::End => ultimo,
            KeyCode::Enter | KeyCode::Right | KeyCode::Char('l') => {
                self.foco = Foco::Contenido;
                return;
            }
            _ => return,
        };
        self.seccion = Seccion::TODAS[nuevo];
    }

    fn tecla_contenido(&mut self, codigo: KeyCode) {
        if matches!(codigo, KeyCode::Esc | KeyCode::Left | KeyCode::Char('h')) {
            self.foco = Foco::Menu;
            return;
        }
        if self.seccion == Seccion::Procesos {
            self.tecla_procesos(codigo);
            return;
        }
        let d = &mut self.desplazamiento[self.seccion.indice()];
        match codigo {
            KeyCode::Up | KeyCode::Char('k') => *d = d.saturating_sub(1),
            KeyCode::Down | KeyCode::Char('j') => *d = d.saturating_add(1),
            KeyCode::PageUp => *d = d.saturating_sub(PAGINA),
            KeyCode::PageDown => *d = d.saturating_add(PAGINA),
            KeyCode::Home => *d = 0,
            // El dibujado acota el valor al máximo real del contenido.
            KeyCode::End => *d = usize::MAX,
            _ => {}
        }
    }

    fn tecla_procesos(&mut self, codigo: KeyCode) {
        let indice = self.procesos.indice;
        let pagina = self.procesos.pagina.max(1);
        match codigo {
            KeyCode::Up => self.seleccionar_proceso(indice.saturating_sub(1)),
            KeyCode::Down | KeyCode::Char('j') => {
                self.seleccionar_proceso(indice.saturating_add(1));
            }
            KeyCode::PageUp => self.seleccionar_proceso(indice.saturating_sub(pagina)),
            KeyCode::PageDown => self.seleccionar_proceso(indice.saturating_add(pagina)),
            KeyCode::Home => self.seleccionar_proceso(0),
            KeyCode::End => self.seleccionar_proceso(usize::MAX),
            KeyCode::Char('/') => self.procesos.editando_filtro = true,
            KeyCode::Char('c') => self.ordenar_por(OrdenProcesos::Cpu),
            KeyCode::Char('m') => self.ordenar_por(OrdenProcesos::Memoria),
            KeyCode::Char('n') => self.ordenar_por(OrdenProcesos::Nombre),
            KeyCode::Char('p') => self.ordenar_por(OrdenProcesos::Pid),
            // En esta sección «k» finaliza el proceso; para subir se usa ↑.
            KeyCode::Char('k') => {
                let seleccionado = self.procesos_visibles().get(indice).map(|p| Confirmacion {
                    pid: p.pid,
                    nombre: p.nombre.clone(),
                });
                self.confirmacion = seleccionado;
            }
            _ => {}
        }
    }

    /// Pulsar la columna ya activa invierte el sentido.
    fn ordenar_por(&mut self, orden: OrdenProcesos) {
        if self.procesos.orden == orden {
            self.procesos.descendente = !self.procesos.descendente;
        } else {
            self.procesos.orden = orden;
            self.procesos.descendente = orden.descendente_por_defecto();
        }
        self.resincronizar_seleccion();
    }
}

fn empujar(historial: &mut VecDeque<u64>, valor: u64) {
    if historial.len() == HISTORIAL {
        historial.pop_front();
    }
    historial.push_back(valor);
}

/// Filtra por nombre o PID (sin distinguir mayúsculas) y ordena.
pub fn filtrar_y_ordenar<'a>(
    procesos: &'a [Proceso],
    filtro: &str,
    orden: OrdenProcesos,
    descendente: bool,
) -> Vec<&'a Proceso> {
    let filtro = filtro.trim().to_lowercase();
    let mut visibles: Vec<&Proceso> = procesos
        .iter()
        .filter(|p| {
            filtro.is_empty()
                || p.nombre.to_lowercase().contains(&filtro)
                || p.pid.to_string().contains(&filtro)
        })
        .collect();
    visibles.sort_by(|a, b| {
        let comparacion = match orden {
            OrdenProcesos::Cpu => a.cpu.total_cmp(&b.cpu),
            OrdenProcesos::Memoria => a.memoria.cmp(&b.memoria),
            OrdenProcesos::Nombre => a.nombre.to_lowercase().cmp(&b.nombre.to_lowercase()),
            OrdenProcesos::Pid => a.pid.cmp(&b.pid),
        };
        let comparacion = if descendente {
            comparacion.reverse()
        } else {
            comparacion
        };
        // Desempate por PID para que las filas no bailen entre refrescos.
        comparacion.then(a.pid.cmp(&b.pid))
    });
    visibles
}

#[cfg(test)]
pub(crate) mod pruebas {
    use std::sync::mpsc::{self, Receiver};

    use ratatui::crossterm::event::KeyEventState;

    use jomar_core::error::ErrorSonda;
    use jomar_core::probe::Probe;
    use jomar_core::types::Conexion;

    use super::*;
    use crate::live::{Cpu, Interfaz, Memoria, Volumen};
    use crate::sondas::id;

    const GB: u64 = 1024 * 1024 * 1024;

    fn proceso(pid: u32, nombre: &str, cpu: f32, memoria: u64) -> Proceso {
        Proceso {
            pid,
            nombre: nombre.into(),
            cpu,
            memoria,
            ruta: Some(format!("C:\\Program Files\\{nombre}")),
            usuario: Some("maría".into()),
            segundos_activo: Some(4_000),
        }
    }

    /// Instantánea inventada pero verosímil, compartida con las pruebas de `ui`.
    pub(crate) fn instantanea() -> Instantanea {
        Instantanea {
            so_nombre: "Windows 11 Pro".into(),
            so_version: "11 (26100)".into(),
            segundos_encendido: 20 * 86_400,
            cpu: Cpu {
                modelo: "CPU de pruebas".into(),
                nucleos_fisicos: Some(4),
                frecuencia_mhz: 3_600,
                uso: 42.0,
                por_nucleo: vec![10.0, 95.0, 40.0, 0.0, 77.0, 30.0, 55.0, 20.0],
            },
            memoria: Memoria {
                total: 16 * GB,
                usada: 15 * GB,
                swap_total: 4 * GB,
                swap_usada: GB,
            },
            volumenes: vec![
                Volumen {
                    montaje: "C:\\".into(),
                    etiqueta: "Windows".into(),
                    sistema_archivos: "NTFS".into(),
                    total: 465 * GB,
                    disponible: 20 * GB,
                    extraible: false,
                    tipo: "SSD",
                },
                Volumen {
                    montaje: "E:\\".into(),
                    etiqueta: "PEN".into(),
                    sistema_archivos: "exFAT".into(),
                    total: 0,
                    disponible: 0,
                    extraible: true,
                    tipo: "",
                },
            ],
            interfaces: vec![Interfaz {
                nombre: "Ethernet".into(),
                mac: "00:11:22:33:44:55".into(),
                ips: vec!["192.168.1.20/24".into()],
                bajada_por_s: 150_000.0,
                subida_por_s: 2_000.0,
                total_recibido: 5 * GB,
                total_enviado: GB,
            }],
            procesos: vec![
                proceso(4, "System", 0.5, 200_000),
                proceso(1200, "chrome.exe", 30.0, 2 * GB),
                proceso(880, "Teams.exe", 12.0, GB),
                proceso(77, "añadir-ñ.exe", 1.0, 5_000_000),
            ],
        }
    }

    /// Sonda simulada con una respuesta fija.
    pub(crate) struct SondaFija {
        pub id: &'static str,
        pub respuesta: Result<Datos, ErrorSonda>,
    }

    impl Probe<Datos> for SondaFija {
        fn id(&self) -> &'static str {
            self.id
        }
        fn ejecutar(&self, _contexto: &Contexto) -> Result<Datos, ErrorSonda> {
            self.respuesta.clone()
        }
    }

    pub(crate) fn conexiones() -> Datos {
        Datos::Conectividad(vec![
            Conexion {
                host: "login.microsoftonline.com".into(),
                puerto: 443,
                latencia_ms: Some(23),
                error: None,
            },
            Conexion {
                host: "jomarempuriabrava.com".into(),
                puerto: 443,
                latencia_ms: None,
                error: Some("tiempo de espera agotado".into()),
            },
        ])
    }

    pub(crate) fn app_con_sondas(sondas: Vec<Sonda>) -> (App, Receiver<Peticion>) {
        let (tx, rx) = mpsc::channel();
        let mut app = App::new(tx, sondas).expect("crear la aplicación");
        app.recibir(Mensaje::Instantanea(Box::new(instantanea())));
        (app, rx)
    }

    pub(crate) fn app_con_datos() -> (App, Receiver<Peticion>) {
        app_con_sondas(Vec::new())
    }

    fn pulsar(app: &mut App, codigo: KeyCode) {
        app.tecla(KeyEvent::new(codigo, KeyModifiers::NONE));
    }

    #[test]
    fn soltar_una_tecla_no_cuenta() {
        let (mut app, _rx) = app_con_datos();
        app.tecla(KeyEvent {
            code: KeyCode::Down,
            modifiers: KeyModifiers::NONE,
            kind: KeyEventKind::Release,
            state: KeyEventState::NONE,
        });
        assert_eq!(app.seccion, Seccion::Resumen);
        pulsar(&mut app, KeyCode::Down);
        assert_eq!(app.seccion, Seccion::Cpu);
    }

    #[test]
    fn navegacion_por_menu_y_saltos_numericos() {
        let (mut app, _rx) = app_con_datos();
        pulsar(&mut app, KeyCode::Up);
        assert_eq!(app.seccion, Seccion::Resumen);
        pulsar(&mut app, KeyCode::Char('j'));
        pulsar(&mut app, KeyCode::Char('j'));
        assert_eq!(app.seccion, Seccion::Memoria);
        pulsar(&mut app, KeyCode::End);
        assert_eq!(app.seccion, Seccion::Exportar);
        pulsar(&mut app, KeyCode::Char('5'));
        assert_eq!(app.seccion, Seccion::Procesos);
        pulsar(&mut app, KeyCode::Enter);
        assert_eq!(app.foco, Foco::Contenido);
        pulsar(&mut app, KeyCode::Esc);
        assert_eq!(app.foco, Foco::Menu);
    }

    #[test]
    fn orden_por_defecto_cpu_descendente_y_cambio_de_columna() {
        let (mut app, _rx) = app_con_datos();
        let nombres =
            |app: &App| -> Vec<u32> { app.procesos_visibles().iter().map(|p| p.pid).collect() };
        assert_eq!(nombres(&app), [1200, 880, 77, 4]);
        pulsar(&mut app, KeyCode::Char('5'));
        pulsar(&mut app, KeyCode::Enter);
        pulsar(&mut app, KeyCode::Char('p'));
        assert_eq!(nombres(&app), [4, 77, 880, 1200]);
        pulsar(&mut app, KeyCode::Char('p'));
        assert_eq!(nombres(&app), [1200, 880, 77, 4]);
        pulsar(&mut app, KeyCode::Char('n'));
        assert_eq!(nombres(&app), [77, 1200, 4, 880]);
    }

    #[test]
    fn filtro_por_nombre_con_ene_y_por_pid() {
        let procesos = instantanea().procesos;
        let por_nombre = filtrar_y_ordenar(&procesos, "Ñ", OrdenProcesos::Pid, false);
        assert_eq!(por_nombre.len(), 1);
        assert_eq!(por_nombre[0].pid, 77);
        let por_pid = filtrar_y_ordenar(&procesos, "120", OrdenProcesos::Pid, false);
        assert_eq!(por_pid.len(), 1);
        assert_eq!(por_pid[0].nombre, "chrome.exe");
    }

    #[test]
    fn la_seleccion_sigue_al_proceso_entre_refrescos() {
        let (mut app, _rx) = app_con_datos();
        pulsar(&mut app, KeyCode::Char('5'));
        pulsar(&mut app, KeyCode::Enter);
        pulsar(&mut app, KeyCode::Down);
        assert_eq!(app.procesos.pid, Some(880));
        // En el siguiente refresco Teams pasa a ser el que más consume.
        let mut nueva = instantanea();
        nueva.procesos[2].cpu = 90.0;
        app.recibir(Mensaje::Instantanea(Box::new(nueva)));
        assert_eq!(app.procesos.pid, Some(880));
        assert_eq!(app.procesos.indice, 0);
    }

    #[test]
    fn sin_mover_el_cursor_la_seleccion_se_queda_arriba() {
        let (mut app, _rx) = app_con_datos();
        assert_eq!(app.procesos.pid, None);
        let mut nueva = instantanea();
        nueva.procesos[0].cpu = 99.0;
        app.recibir(Mensaje::Instantanea(Box::new(nueva)));
        assert_eq!(app.procesos.indice, 0);
        assert_eq!(app.procesos_visibles()[0].pid, 4);
    }

    #[test]
    fn finalizar_exige_confirmacion_explicita() {
        let (mut app, rx) = app_con_datos();
        pulsar(&mut app, KeyCode::Char('5'));
        pulsar(&mut app, KeyCode::Enter);
        pulsar(&mut app, KeyCode::Char('k'));
        assert_eq!(app.confirmacion.as_ref().map(|c| c.pid), Some(1200));
        // Enter no confirma y «n» cancela: no sale ninguna petición.
        pulsar(&mut app, KeyCode::Enter);
        assert!(app.confirmacion.is_some());
        pulsar(&mut app, KeyCode::Char('n'));
        assert!(app.confirmacion.is_none());
        assert!(rx.try_recv().is_err());
        // Con «s» sí.
        pulsar(&mut app, KeyCode::Char('k'));
        pulsar(&mut app, KeyCode::Char('s'));
        assert!(matches!(
            rx.try_recv(),
            Ok(Peticion::FinalizarProceso(1200))
        ));
    }

    #[test]
    fn mientras_se_escribe_el_filtro_la_q_no_cierra() {
        let (mut app, _rx) = app_con_datos();
        pulsar(&mut app, KeyCode::Char('5'));
        pulsar(&mut app, KeyCode::Enter);
        pulsar(&mut app, KeyCode::Char('/'));
        pulsar(&mut app, KeyCode::Char('q'));
        assert!(!app.salir);
        assert_eq!(app.procesos.filtro, "q");
        pulsar(&mut app, KeyCode::Esc);
        assert!(app.procesos.filtro.is_empty());
        pulsar(&mut app, KeyCode::Char('q'));
        assert!(app.salir);
    }

    #[test]
    fn la_tecla_r_relanza_solo_las_sondas_de_la_seccion() {
        let (mut app, _rx) = app_con_sondas(vec![Arc::new(SondaFija {
            id: id::CONECTIVIDAD,
            respuesta: Ok(conexiones()),
        })]);
        assert!(matches!(app.sonda(id::CONECTIVIDAD), Estado::Pendiente));

        // En Resumen no hay sondas que relanzar.
        pulsar(&mut app, KeyCode::Char('r'));
        assert!(matches!(app.sonda(id::CONECTIVIDAD), Estado::Pendiente));

        pulsar(&mut app, KeyCode::Char('6'));
        pulsar(&mut app, KeyCode::Char('r'));
        assert!(app.esperar_sondas(Duration::from_secs(10)));
        assert!(matches!(app.sonda(id::CONECTIVIDAD), Estado::Lista { .. }));
        assert_eq!(app.sondas_activas(), 0);
    }

    #[test]
    fn contador_de_cpu_alta() {
        let (mut app, _rx) = app_con_datos();
        assert_eq!(app.cpu_alta_segundos, 0);
        let mut alta = instantanea();
        alta.cpu.uso = 99.0;
        app.recibir(Mensaje::Instantanea(Box::new(alta.clone())));
        app.recibir(Mensaje::Instantanea(Box::new(alta)));
        assert_eq!(app.cpu_alta_segundos, 2);
        app.recibir(Mensaje::Instantanea(Box::new(instantanea())));
        assert_eq!(app.cpu_alta_segundos, 0);
    }
}
