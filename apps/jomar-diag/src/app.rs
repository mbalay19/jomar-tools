//! Estado de la aplicación y manejo del teclado. No dibuja nada: eso es
//! cosa de `ui`.

use std::collections::VecDeque;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};
use std::time::{Duration, Instant};

use jomar_core::alerts::UMBRAL_CPU_PCT;
use jomar_core::error::ErrorSonda;
use jomar_core::escaner::Opciones as OpcionesEscaner;
use jomar_core::format;
use jomar_core::informe::{ErrorInforme, Escrito};
use jomar_core::pool::{Estado, Pool};
use jomar_core::probe::Contexto;
use jomar_core::{diagnostico, sistema};
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use ratatui::widgets::TableState;

use crate::escaner::Vista as VistaEscaner;
use crate::informe::{self, Formatos};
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
/// Tiempo máximo que la exportación espera a las sondas. Pasado este
/// plazo el informe se escribe con lo que haya, y lo que falte se anota
/// como error.
const LIMITE_EXPORTACION: Duration = Duration::from_secs(120);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Seccion {
    Resumen,
    Cpu,
    Memoria,
    Discos,
    Procesos,
    Red,
    Escaner,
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
    pub const TODAS: [Seccion; 15] = [
        Seccion::Resumen,
        Seccion::Cpu,
        Seccion::Memoria,
        Seccion::Discos,
        Seccion::Procesos,
        Seccion::Red,
        Seccion::Escaner,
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
            Seccion::Escaner => "Escáner de red",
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

/// Estado de la búsqueda de programas en la sección Software.
#[derive(Debug, Default)]
pub struct VistaSoftware {
    pub filtro: String,
    pub editando_filtro: bool,
}

/// Informe ya guardado.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InformeGuardado {
    pub escrito: Escrito,
    /// Sondas que terminaron con error (van detalladas en el informe).
    pub sondas_con_error: usize,
}

/// En qué punto está la generación del informe.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Exportacion {
    Inactiva,
    /// Esperando a que terminen las sondas.
    Recogiendo,
    /// Los ficheros se están escribiendo en otro hilo.
    Escribiendo,
    Hecha(InformeGuardado),
    Fallida(String),
}

/// Avance de las sondas, para enseñarlo mientras se exporta.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Progreso {
    pub terminadas: usize,
    pub total: usize,
    /// Nombres de las sondas en ejecución.
    pub en_curso: Vec<&'static str>,
}

/// Proceso pendiente de confirmación para finalizarlo.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Confirmacion {
    pub pid: u32,
    pub nombre: String,
}

/// Argumentos con los que se lanzó esta instancia, más el del registro de
/// diagnóstico si está activo, para pasárselos a la que la sustituya.
fn argumentos_para_relanzar() -> Vec<String> {
    diagnostico::argumentos_para_relanzar(std::env::args().skip(1).collect())
}

pub struct App {
    pub seccion: Seccion,
    pub foco: Foco,
    pub salir: bool,
    pub ayuda: bool,
    pub equipo: String,
    pub usuario: String,
    /// El proceso se ejecuta elevado.
    pub admin: bool,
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
    pub software: VistaSoftware,
    pub confirmacion: Option<Confirmacion>,
    aviso: Option<(String, Instant)>,
    peticiones: Sender<Peticion>,
    pool: Pool<Datos>,
    sondas: Vec<Sonda>,
    /// Función que relanza la herramienta elevada. Es un campo para que los
    /// tests puedan sustituirla: la real muestra el aviso de UAC.
    pub(crate) relanzar: fn(&[String]) -> Result<(), ErrorSonda>,
    /// La herramienta corre en la consola clásica y Windows Terminal está
    /// instalado: se invita a reabrirla allí, donde se ve mejor.
    pub ofrecer_wt: bool,
    /// Función que reabre la herramienta en Windows Terminal; campo por el
    /// mismo motivo que `relanzar`.
    pub(crate) abrir_wt: fn(&[String]) -> Result<(), ErrorSonda>,
    /// Sección «Escáner de red».
    pub escaner: VistaEscaner,
    /// Opciones del escáner tomadas de la configuración.
    pub opciones_escaner: OpcionesEscaner,
    pub exportacion: Exportacion,
    /// Carpetas donde guardar el informe, por orden de preferencia.
    pub destinos: Vec<PathBuf>,
    exportando_desde: Option<Instant>,
    /// Canal por el que el hilo que escribe el informe avisa del resultado,
    /// junto con el número de sondas en error de ese informe.
    escritura: Option<(Receiver<Result<Escrito, ErrorInforme>>, usize)>,
    /// Función que abre una carpeta en el Explorador; campo por el mismo
    /// motivo que `relanzar`.
    pub(crate) abrir_carpeta: fn(&Path) -> Result<(), ErrorSonda>,
}

impl App {
    /// Crea la aplicación. Las sondas no se lanzan hasta llamar a
    /// [`App::lanzar_sondas`].
    pub fn new(peticiones: Sender<Peticion>, sondas: Vec<Sonda>, admin: bool) -> io::Result<Self> {
        let pool = Pool::new(HILOS_SONDAS, Contexto { admin })?;
        Ok(Self {
            seccion: Seccion::Resumen,
            foco: Foco::Menu,
            salir: false,
            ayuda: false,
            equipo: sysinfo::System::host_name().unwrap_or_else(|_| "EQUIPO".into()),
            usuario: std::env::var("USERNAME")
                .or_else(|_| std::env::var("USER"))
                .unwrap_or_else(|_| "desconocido".into()),
            admin,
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
            software: VistaSoftware::default(),
            confirmacion: None,
            aviso: None,
            peticiones,
            pool,
            sondas,
            relanzar: sistema::relanzar_elevado,
            ofrecer_wt: false,
            abrir_wt: sistema::abrir_en_windows_terminal,
            escaner: VistaEscaner::nueva(),
            opciones_escaner: OpcionesEscaner::default(),
            exportacion: Exportacion::Inactiva,
            destinos: Vec::new(),
            exportando_desde: None,
            escritura: None,
            abrir_carpeta: sistema::abrir_carpeta,
        })
    }

    /// Relanza la herramienta como administrador. Si arranca la instancia
    /// elevada (en su propia ventana), esta se cierra.
    fn relanzar_como_admin(&mut self) {
        if self.admin {
            self.avisar("Ya se está ejecutando como administrador");
            return;
        }
        let argumentos = argumentos_para_relanzar();
        diagnostico::anotar(format!("tecla a: relanzar elevado con {argumentos:?}"));
        match (self.relanzar)(&argumentos) {
            Ok(()) => {
                diagnostico::anotar("tecla a: lanzamiento correcto; esta instancia sale");
                self.salir = true;
            }
            Err(error) => {
                diagnostico::anotar(format!("tecla a: {error}; esta instancia sigue"));
                self.avisar(format!("No se ha elevado: {error}"));
            }
        }
    }

    /// Reabre la herramienta en Windows Terminal y cierra esta instancia.
    fn abrir_en_windows_terminal(&mut self) {
        if !self.ofrecer_wt {
            self.avisar(if sistema::en_windows_terminal() {
                "Ya se está ejecutando en Windows Terminal"
            } else if self.admin {
                "Como administrador no se cambia a Windows Terminal: se perdería la elevación"
            } else {
                "Windows Terminal no está instalado en este equipo"
            });
            return;
        }
        let argumentos = argumentos_para_relanzar();
        diagnostico::anotar(format!(
            "tecla w: abrir en Windows Terminal con {argumentos:?}"
        ));
        match (self.abrir_wt)(&argumentos) {
            Ok(()) => {
                diagnostico::anotar("tecla w: lanzamiento correcto; esta instancia sale");
                self.salir = true;
            }
            Err(error) => {
                diagnostico::anotar(format!("tecla w: {error}; esta instancia sigue"));
                self.avisar(format!("No se ha abierto Windows Terminal: {error}"));
            }
        }
    }

    /// Se está escribiendo en un cuadro de filtro o de búsqueda: las
    /// teclas son texto y no atajos.
    pub fn editando_filtro(&self) -> bool {
        self.procesos.editando_filtro
            || self.software.editando_filtro
            || self.escaner.editando_filtro
    }

    /// Identificadores de todas las sondas, en su orden de lanzamiento.
    pub fn ids_sondas(&self) -> Vec<&'static str> {
        self.sondas.iter().map(|sonda| sonda.id()).collect()
    }

    /// Cuántas sondas han terminado y cuáles están en marcha.
    pub fn progreso_sondas(&self) -> Progreso {
        let mut progreso = Progreso {
            terminadas: 0,
            total: self.sondas.len(),
            en_curso: Vec::new(),
        };
        for sonda in &self.sondas {
            let estado = self.sonda(sonda.id());
            if estado.terminada() {
                progreso.terminadas += 1;
            } else if estado.en_curso() {
                progreso.en_curso.push(sondas::titulo(sonda.id()));
            }
        }
        progreso
    }

    /// Empieza a generar el informe: lanza las sondas que falten y pasa a
    /// la sección Exportar, donde se ve el progreso. El resto lo hace
    /// [`App::tic`], sin bloquear la interfaz.
    pub fn exportar(&mut self) {
        if matches!(
            self.exportacion,
            Exportacion::Recogiendo | Exportacion::Escribiendo
        ) {
            self.avisar("Ya se está generando el informe");
            return;
        }
        self.seccion = Seccion::Exportar;
        for sonda in &self.sondas {
            // Faltan las que no se han ejecutado y las que fallaron de
            // verdad. Repetir una que requiere administrador o que no
            // aplica daría lo mismo.
            let falta = match self.sonda(sonda.id()) {
                Estado::Pendiente => true,
                Estado::Fallida { error, .. } => !error.es_esperado(),
                Estado::Ejecutando { .. } | Estado::Lista { .. } => false,
            };
            if falta {
                self.pool.lanzar(Arc::clone(sonda));
            }
        }
        diagnostico::anotar("exportar: recogiendo datos");
        self.exportacion = Exportacion::Recogiendo;
        self.exportando_desde = Some(Instant::now());
    }

    /// Avanza la exportación en curso. Se llama en cada vuelta del bucle
    /// de la interfaz.
    pub fn tic(&mut self) {
        if self.escaner.avanzar()
            && let Some(escaneo) = &self.escaner.resultado
        {
            let resumen = if escaneo.cancelado {
                format!(
                    "Escaneo cancelado: {} dispositivos hasta ese momento",
                    escaneo.dispositivos.len()
                )
            } else {
                format!(
                    "Escaneo terminado: {} dispositivos",
                    escaneo.dispositivos.len()
                )
            };
            diagnostico::anotar(format!("escáner: {resumen}"));
            self.avisar(resumen);
        }
        match self.exportacion {
            Exportacion::Recogiendo => {
                let agotado = self
                    .exportando_desde
                    .is_some_and(|desde| desde.elapsed() > LIMITE_EXPORTACION);
                let faltan_datos_en_vivo = self.vivo.is_none() && self.fallo_vivo.is_none();
                if agotado || (self.sondas_activas() == 0 && !faltan_datos_en_vivo) {
                    self.escribir_informe();
                }
            }
            Exportacion::Escribiendo => self.recoger_escritura(),
            Exportacion::Inactiva | Exportacion::Hecha(_) | Exportacion::Fallida(_) => {}
        }
    }

    /// Compone el informe con lo que hay y lo manda escribir a otro hilo:
    /// un pen lento no debe congelar el teclado.
    fn escribir_informe(&mut self) {
        let ahora = chrono::Local::now();
        let informe = informe::construir(self, ahora);
        let ficheros = match informe::ficheros(self, &informe, ahora, Formatos::AMBOS) {
            Ok(ficheros) => ficheros,
            Err(motivo) => {
                self.exportacion = Exportacion::Fallida(motivo);
                return;
            }
        };
        let base = jomar_core::informe::nombre_base(&self.equipo, &informe::marca(ahora));
        let destinos = self.destinos.clone();
        let (emisor, receptor) = mpsc::channel();
        let lanzado = std::thread::Builder::new()
            .name("escribir-informe".into())
            .spawn(move || {
                let _ = emisor.send(jomar_core::informe::escribir(&destinos, &base, &ficheros));
            });
        match lanzado {
            Ok(_) => {
                self.escritura = Some((receptor, informe.sondas_con_error().len()));
                self.exportacion = Exportacion::Escribiendo;
            }
            Err(error) => {
                self.exportacion =
                    Exportacion::Fallida(format!("no se pudo iniciar la escritura: {error}"));
            }
        }
    }

    fn recoger_escritura(&mut self) {
        let Some((receptor, sondas_con_error)) = &self.escritura else {
            self.exportacion = Exportacion::Fallida("se ha perdido la escritura en curso".into());
            return;
        };
        let resultado = match receptor.try_recv() {
            Ok(resultado) => resultado.map_err(|error| error.to_string()),
            Err(TryRecvError::Empty) => return,
            Err(TryRecvError::Disconnected) => {
                Err("el hilo que escribía el informe ha terminado sin avisar".to_owned())
            }
        };
        let sondas_con_error = *sondas_con_error;
        self.escritura = None;
        match resultado {
            Ok(escrito) => {
                diagnostico::anotar(format!(
                    "exportar: informe en {}",
                    escrito.carpeta.display()
                ));
                self.avisar(format!("Informe guardado en {}", escrito.carpeta.display()));
                self.exportacion = Exportacion::Hecha(InformeGuardado {
                    escrito,
                    sondas_con_error,
                });
            }
            Err(motivo) => {
                diagnostico::anotar(format!("exportar: {motivo}"));
                self.avisar("No se ha podido guardar el informe");
                self.exportacion = Exportacion::Fallida(motivo);
            }
        }
    }

    /// Abre en el Explorador la carpeta del último informe, sin cerrar la
    /// herramienta.
    fn abrir_carpeta_del_informe(&mut self) {
        let Exportacion::Hecha(hecho) = &self.exportacion else {
            self.avisar("Todavía no hay ningún informe: pulsa e para generarlo");
            return;
        };
        if let Err(error) = (self.abrir_carpeta)(&hecho.escrito.carpeta) {
            self.avisar(format!("No se ha podido abrir la carpeta: {error}"));
        }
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

    /// Datos de una sonda, si ya terminó bien.
    pub fn datos(&self, id: &str) -> Option<Arc<Datos>> {
        self.pool.almacen().datos(id)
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
            self.avisar(format!(
                "Actualizando {}{}",
                self.seccion.titulo(),
                crate::ui::simbolos::actual().elipsis
            ));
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
        } else if self.software.editando_filtro {
            self.tecla_busqueda(tecla.code);
        } else if self.escaner.confirmando() {
            self.tecla_confirmar_escaneo(tecla.code);
        } else if self.escaner.editando_filtro {
            self.escaner.tecla_filtro(tecla.code);
        } else if self.seccion == Seccion::Escaner && self.tecla_escaner(tecla.code) {
            // La sección ya ha atendido la tecla.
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

    /// Teclas mientras se escribe la búsqueda de programas.
    fn tecla_busqueda(&mut self, codigo: KeyCode) {
        match codigo {
            KeyCode::Enter => self.software.editando_filtro = false,
            KeyCode::Esc => {
                self.software.filtro.clear();
                self.software.editando_filtro = false;
            }
            KeyCode::Backspace => {
                self.software.filtro.pop();
            }
            KeyCode::Char(c) => self.software.filtro.push(c),
            _ => return,
        }
        // La lista cambia entera: se vuelve a enseñar desde arriba.
        self.desplazamiento[Seccion::Software.indice()] = 0;
    }

    /// Respuesta a la pregunta previa al escaneo. Solo «s» lo autoriza:
    /// Enter no, para que no se lance por inercia.
    fn tecla_confirmar_escaneo(&mut self, codigo: KeyCode) {
        match codigo {
            KeyCode::Char('s' | 'S') => {
                self.escaner.confirmar(&self.opciones_escaner);
                if self.escaner.en_curso() {
                    diagnostico::anotar("escáner: escaneo confirmado y en marcha");
                }
            }
            KeyCode::Char('n' | 'N') | KeyCode::Esc => self.escaner.rechazar(),
            _ => {}
        }
    }

    /// Prepara un escaneo de la red; lo siguiente es la confirmación.
    fn pedir_escaneo(&mut self, profundo: bool) {
        let Some(datos) = self.datos(sondas::id::CONFIG_RED) else {
            self.avisar("Aún no se conoce la configuración de red: espera un momento o pulsa r");
            return;
        };
        let Datos::ConfigRed(adaptadores) = datos.as_ref() else {
            return;
        };
        if let Err(motivo) = self
            .escaner
            .pedir(adaptadores, &self.opciones_escaner, profundo)
        {
            self.avisar(motivo);
        }
    }

    /// Teclas propias de la sección «Escáner de red». Devuelve `true` si
    /// consumió la tecla.
    fn tecla_escaner(&mut self, codigo: KeyCode) -> bool {
        if self.escaner.en_curso() {
            // Mientras escanea, Esc cancela en lugar de volver al menú.
            if codigo == KeyCode::Esc {
                self.escaner.cancelar();
                return true;
            }
            return matches!(codigo, KeyCode::Char('s' | 'd' | 'v'));
        }
        match codigo {
            KeyCode::Char('s') => self.pedir_escaneo(false),
            KeyCode::Char('d') => self.pedir_escaneo(true),
            KeyCode::Char('v') => {
                self.escaner.incluir_virtuales = !self.escaner.incluir_virtuales;
                self.avisar(if self.escaner.incluir_virtuales {
                    "El próximo escaneo incluirá las redes virtuales y de VPN"
                } else {
                    "El próximo escaneo no incluirá las redes virtuales ni de VPN"
                });
            }
            // El resto solo vale con el foco en la tabla.
            _ if self.foco != Foco::Contenido => return false,
            KeyCode::Esc if self.escaner.detalle => self.escaner.detalle = false,
            _ => return self.escaner.tecla_tabla(codigo),
        }
        true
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
            KeyCode::Char('e') => self.exportar(),
            KeyCode::Char('o') => self.abrir_carpeta_del_informe(),
            KeyCode::Char('a') => self.relanzar_como_admin(),
            KeyCode::Char('w') => self.abrir_en_windows_terminal(),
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
        if self.seccion == Seccion::Exportar && codigo == KeyCode::Enter {
            self.exportar();
            return;
        }
        if self.seccion == Seccion::Software && codigo == KeyCode::Char('/') {
            self.software.editando_filtro = true;
            self.desplazamiento[Seccion::Software.indice()] = 0;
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
    use jomar_core::types::{
        Activacion, Actualizacion, Antivirus, Bateria, Bios, Conexion, ConexionWifi, ConfigRed,
        Defender, DiscoFisico, DispositivoConError, Equipo, EstadoAd, EstadoLicencia, Evento,
        FiabilidadDisco, Grafica, Hardware, Impresora, MemoriaFisica, MiembroGrupo, ModuloRam,
        Monitor, NivelEvento, Office, OrigenPrograma, Perfil, PerfilFirewall, PlacaBase,
        Procesador, Programa, ProgramaInicio, Proxy, PuertoEscucha, SaludDisco, SeguridadSistema,
        ServicioDetenido, Sesion, TareaProgramada, TipoEntra, Tpm, UnidadRed, Union, UnionEntra,
        UsuarioActual, UsuarioLocal, Video, VolumenBitlocker, Wifi, Windows,
    };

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
        let mut app = App::new(tx, sondas, false).expect("crear la aplicación");
        app.recibir(Mensaje::Instantanea(Box::new(instantanea())));
        (app, rx)
    }

    fn fija(id: &'static str, datos: Datos) -> Sonda {
        Arc::new(SondaFija {
            id,
            respuesta: Ok(datos),
        })
    }

    /// Un equipo inventado, unido a Entra ID y con varios problemas de
    /// seguridad, para probar pantallas y alertas.
    pub(crate) fn sondas_de_ejemplo() -> Vec<Sonda> {
        vec![
            fija(id::CONECTIVIDAD, conexiones()),
            fija(
                id::UNION,
                Datos::Union(Union {
                    ad: EstadoAd::GrupoDeTrabajo,
                    ad_nombre: "WORKGROUP".into(),
                    entra: Some(UnionEntra {
                        tipo: TipoEntra::Unido,
                        dispositivo_id: "11111111-2222-3333-4444-555555555555".into(),
                        tenant_id: "aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee".into(),
                        tenant_nombre: "Jomar".into(),
                        idp_dominio: "login.windows.net".into(),
                        usuario_union: "sistemas@jomar.example".into(),
                        usuario_actual: "maria@jomar.example".into(),
                        mdm_url: "https://enrollment.manage.microsoft.com/enrollmentserver".into(),
                        mdm_cumplimiento_url: String::new(),
                    }),
                    entra_error: None,
                    controlador: None,
                    controlador_error: None,
                }),
            ),
            fija(
                id::USUARIO_ACTUAL,
                Datos::UsuarioActual(UsuarioActual {
                    cuenta: "AzureAD\\MaríaPeña".into(),
                    sid: "S-1-12-1-1111-2222-3333-4444".into(),
                    elevado: false,
                }),
            ),
            fija(
                id::SESIONES,
                Datos::Sesiones(vec![Sesion {
                    id: 1,
                    estacion: "Console".into(),
                    usuario: "MaríaPeña".into(),
                    dominio: "AzureAD".into(),
                    estado: "activa".into(),
                }]),
            ),
            fija(
                id::USUARIOS_LOCALES,
                Datos::UsuariosLocales(vec![
                    UsuarioLocal {
                        nombre: "Administrador".into(),
                        nombre_completo: String::new(),
                        comentario: "Cuenta integrada".into(),
                        activo: false,
                        bloqueado: false,
                        administrador: true,
                        ultimo_inicio: None,
                        contrasena_dias: 900,
                        contrasena_caduca: false,
                        contrasena_obligatoria: true,
                        ultimo_uso_perfil: None,
                    },
                    UsuarioLocal {
                        nombre: "soporte".into(),
                        nombre_completo: "Soporte Jomar".into(),
                        comentario: String::new(),
                        activo: true,
                        bloqueado: false,
                        administrador: true,
                        ultimo_inicio: Some(1_790_000_000),
                        contrasena_dias: 40,
                        contrasena_caduca: true,
                        contrasena_obligatoria: false,
                        ultimo_uso_perfil: Some("2026-12-03 08:55".into()),
                    },
                ]),
            ),
            fija(
                id::ADMINISTRADORES,
                Datos::Administradores(vec![
                    MiembroGrupo {
                        cuenta: "EQUIPO\\soporte".into(),
                        sid: "S-1-5-21-1-2-3-1001".into(),
                        tipo: "usuario".into(),
                    },
                    MiembroGrupo {
                        cuenta: String::new(),
                        sid: "S-1-12-1-9-9-9-9".into(),
                        tipo: "desconocido".into(),
                    },
                ]),
            ),
            fija(
                id::PERFILES,
                Datos::Perfiles(vec![Perfil {
                    ruta: "C:\\Users\\MaríaPeña".into(),
                    sid: "S-1-12-1-1111-2222-3333-4444".into(),
                    cuenta: Some("AzureAD\\MaríaPeña".into()),
                    ultimo_uso: Some("2026-12-03 09:10".into()),
                    cargado: true,
                }]),
            ),
            fija(
                id::DEFENDER,
                Datos::Defender(Defender {
                    antivirus_activado: Some(true),
                    tiempo_real: Some(false),
                    antispyware_activado: Some(true),
                    proteccion_manipulacion: Some(true),
                    modo: "Normal".into(),
                    version_producto: "4.18.1".into(),
                    version_motor: "1.1.2".into(),
                    version_firmas: "1.421.5.0".into(),
                    firmas_dias: Some(12),
                    firmas_actualizadas_el: Some("2026-11-21 08:00".into()),
                    ultimo_analisis_rapido: None,
                    ultimo_analisis_completo: None,
                }),
            ),
            fija(
                id::ANTIVIRUS,
                Datos::Antivirus(vec![Antivirus {
                    nombre: "Windows Defender".into(),
                    estado_producto: 397_584,
                    activado: true,
                    actualizado: false,
                }]),
            ),
            fija(
                id::FIREWALL,
                Datos::Firewall(vec![
                    PerfilFirewall {
                        nombre: "Dominio".into(),
                        activado: Some(true),
                        entrada: "bloquear".into(),
                        salida: "permitir".into(),
                    },
                    PerfilFirewall {
                        nombre: "Público".into(),
                        activado: Some(false),
                        entrada: "por defecto".into(),
                        salida: "por defecto".into(),
                    },
                ]),
            ),
            fija(
                id::BITLOCKER,
                Datos::Bitlocker(vec![
                    VolumenBitlocker {
                        unidad: "C:".into(),
                        tipo: "sistema".into(),
                        protegido: Some(false),
                        conversion: "sin cifrar".into(),
                    },
                    VolumenBitlocker {
                        unidad: "E:".into(),
                        tipo: "extraíble".into(),
                        protegido: Some(false),
                        conversion: "sin cifrar".into(),
                    },
                ]),
            ),
            fija(
                id::SEGURIDAD_SISTEMA,
                Datos::SeguridadSistema(SeguridadSistema {
                    uac_activado: Some(true),
                    uac_nivel: "notificar siempre".into(),
                    arranque_seguro: Some(true),
                    reinicio_pendiente: true,
                    reinicio_motivos: vec!["Windows Update necesita reiniciar".into()],
                }),
            ),
            fija(
                id::TPM,
                Datos::Tpm(Tpm {
                    presente: true,
                    activado: Some(true),
                    habilitado: Some(true),
                    con_propietario: Some(true),
                    version: "2.0".into(),
                    fabricante: "AMD".into(),
                }),
            ),
            fija(
                id::ACTUALIZACIONES,
                Datos::Actualizaciones(vec![Actualizacion {
                    id: "KB5031356".into(),
                    descripcion: "Security Update".into(),
                    instalada_el: "2026-11-26".into(),
                }]),
            ),
            fija(
                id::DISCOS_FISICOS,
                Datos::DiscosFisicos(vec![
                    DiscoFisico {
                        id: "0".into(),
                        nombre: "Samsung SSD 980".into(),
                        tipo: "SSD".into(),
                        bus: "NVMe".into(),
                        tamano: 500 * GB,
                        serie: "S64DNX0R".into(),
                        firmware: "2B4QFXO7".into(),
                        salud: SaludDisco::Sano,
                        estado: "correcto".into(),
                    },
                    DiscoFisico {
                        id: "1".into(),
                        nombre: "WDC WD10EZEX".into(),
                        tipo: "HDD".into(),
                        bus: "SATA".into(),
                        tamano: 1000 * GB,
                        serie: String::new(),
                        firmware: String::new(),
                        salud: SaludDisco::Aviso,
                        estado: "fallo previsto".into(),
                    },
                ]),
            ),
            fija(
                id::FIABILIDAD_DISCOS,
                Datos::FiabilidadDiscos(vec![FiabilidadDisco {
                    id: "0".into(),
                    temperatura_c: Some(41),
                    desgaste_pct: Some(3),
                    horas_encendido: Some(5120),
                    errores_lectura: None,
                    errores_escritura: None,
                    errores_medio: Some(0),
                    apagados_bruscos: Some(12),
                    falta_por_admin: false,
                }]),
            ),
            fija(
                id::CONFIG_RED,
                Datos::ConfigRed(vec![ConfigRed {
                    adaptador: "Intel(R) Ethernet I219-V".into(),
                    mac: "00:1A:2B:3C:4D:5E".into(),
                    dhcp: Some(true),
                    servidor_dhcp: "192.168.1.1".into(),
                    ips: vec!["192.168.1.20".into()],
                    mascaras: vec!["255.255.255.0".into()],
                    puertas_enlace: vec!["192.168.1.1".into()],
                    dns: vec!["192.168.1.1".into(), "1.1.1.1".into()],
                    sufijo_dns: "jomar.example".into(),
                }]),
            ),
            fija(
                id::WIFI,
                Datos::Wifi(vec![Wifi {
                    adaptador: "Intel(R) Wi-Fi 6 AX201".into(),
                    estado: "conectado".into(),
                    conexion: Some(ConexionWifi {
                        ssid: "JOMAR-Oficina".into(),
                        perfil: "JOMAR-Oficina".into(),
                        bssid: "AA:BB:CC:DD:EE:FF".into(),
                        senal_pct: 48,
                        estandar: "Wi-Fi 6 (802.11ax)".into(),
                        seguridad: "WPA2-Personal".into(),
                        recepcion_kbps: 866_700,
                        transmision_kbps: 433_300,
                    }),
                    error: None,
                }]),
            ),
            fija(
                id::UNIDADES_RED,
                Datos::UnidadesRed(vec![
                    UnidadRed {
                        letra: "S:".into(),
                        ruta: "\\\\servidor\\compartido".into(),
                        conectada: true,
                        recordada: true,
                    },
                    UnidadRed {
                        letra: "Z:".into(),
                        ruta: "\\\\nas\\copias".into(),
                        conectada: false,
                        recordada: true,
                    },
                ]),
            ),
            fija(
                id::PROXY,
                Datos::Proxy(Proxy {
                    winhttp: String::new(),
                    winhttp_excepciones: String::new(),
                    usuario_error: None,
                    usuario_autodeteccion: true,
                    usuario_script: String::new(),
                    usuario_servidor: "proxy.jomar.example:8080".into(),
                    usuario_excepciones: "<local>".into(),
                }),
            ),
            fija(
                id::PUERTOS,
                Datos::Puertos(vec![
                    PuertoEscucha {
                        puerto: 445,
                        direcciones: vec!["0.0.0.0".into(), "::".into()],
                        pid: 4,
                        proceso: "System".into(),
                    },
                    PuertoEscucha {
                        puerto: 5939,
                        direcciones: vec!["127.0.0.1".into()],
                        pid: 4321,
                        proceso: String::new(),
                    },
                ]),
            ),
            fija(
                id::HARDWARE,
                Datos::Hardware(Hardware {
                    equipo: Equipo {
                        fabricante: "LENOVO".into(),
                        modelo: "ThinkPad E15 Gen 4".into(),
                        familia: "ThinkPad E15".into(),
                        sku: "LENOVO_MT_21E6".into(),
                        serie: "PF3ABC12".into(),
                        uuid: "4C4C4544-0042-3510-8054-B7C04F4A3233".into(),
                        chasis: "portátil".into(),
                    },
                    bios: Bios {
                        fabricante: "LENOVO".into(),
                        version: "R1SET60W".into(),
                        fecha: Some("2026-03-14".into()),
                    },
                    placa: PlacaBase {
                        fabricante: "LENOVO".into(),
                        modelo: "21E6S0A100".into(),
                        version: String::new(),
                        serie: "L1HF2A901XY".into(),
                    },
                    procesadores: vec![Procesador {
                        nombre: "12th Gen Intel(R) Core(TM) i5-1235U".into(),
                        nucleos: 10,
                        hilos: 12,
                        mhz: 2500,
                        zocalo: "U3E1".into(),
                    }],
                }),
            ),
            fija(
                id::MEMORIA_FISICA,
                Datos::MemoriaFisica(MemoriaFisica {
                    ranuras: Some(2),
                    maximo: Some(32 * GB),
                    modulos: vec![ModuloRam {
                        ranura: "DIMM 1".into(),
                        capacidad: 8 * GB,
                        velocidad_mhz: Some(3200),
                        tipo: "DDR4".into(),
                        formato: "SODIMM".into(),
                        fabricante: "Samsung".into(),
                        referencia: "M471A1G44AB0-CWE".into(),
                        serie: "1A2B3C4D".into(),
                    }],
                }),
            ),
            fija(
                id::VIDEO,
                Datos::Video(Video {
                    graficas: vec![Grafica {
                        nombre: "Intel(R) Iris(R) Xe Graphics".into(),
                        memoria: Some(GB),
                        controlador: "31.0.101.5186".into(),
                        controlador_fecha: Some("2026-01-20".into()),
                        resolucion: "1920 x 1080 a 60 Hz".into(),
                    }],
                    monitores: vec![Monitor {
                        fabricante: "Dell".into(),
                        nombre: "DELL U2422H".into(),
                        serie: "7XK2M93".into(),
                        anio: Some(2023),
                    }],
                }),
            ),
            fija(
                id::BATERIAS,
                Datos::Baterias(vec![Bateria {
                    nombre: "5B10W13975".into(),
                    carga_pct: Some(76),
                    estado: "descargándose".into(),
                    diseno_mwh: Some(45_000),
                    plena_mwh: Some(24_750),
                    ciclos: Some(612),
                    detalle_requiere_admin: false,
                }]),
            ),
            fija(
                id::IMPRESORAS,
                Datos::Impresoras(vec![Impresora {
                    nombre: "HP LaserJet Oficina".into(),
                    predeterminada: true,
                    puerto: "IP_192.168.1.50".into(),
                    controlador: "HP Universal Printing PCL 6".into(),
                    en_red: true,
                    compartida: false,
                    sin_conexion: true,
                    conexion: "TCP/IP".into(),
                    direccion: "192.168.1.50".into(),
                }]),
            ),
            fija(
                id::DISPOSITIVOS,
                Datos::Dispositivos(vec![
                    DispositivoConError {
                        nombre: "Controladora de bus serie universal".into(),
                        clase: "USB".into(),
                        id: "USB\\VID_0000&PID_0002\\5&1".into(),
                        codigo: 43,
                        problema: "detenido porque ha notificado problemas".into(),
                    },
                    DispositivoConError {
                        nombre: "Bluetooth".into(),
                        clase: "Bluetooth".into(),
                        id: String::new(),
                        codigo: 22,
                        problema: "desactivado".into(),
                    },
                ]),
            ),
            fija(
                id::WINDOWS,
                Datos::Windows(Windows {
                    nombre: "Microsoft Windows 11 Pro".into(),
                    edicion: "Professional".into(),
                    version: "24H2".into(),
                    compilacion: "26100.2314".into(),
                    arquitectura: "64 bits".into(),
                    instalado_el: Some("2025-01-10".into()),
                }),
            ),
            fija(
                id::ACTIVACION,
                Datos::Activacion(Activacion {
                    estado: EstadoLicencia::Activado,
                    producto: "Windows(R), Professional edition".into(),
                    canal: "OEM (de fábrica)".into(),
                    clave_parcial: "3V66T".into(),
                }),
            ),
            fija(
                id::OFFICE,
                Datos::Office(Some(Office {
                    productos: vec!["Aplicaciones de Microsoft 365 para negocios".into()],
                    version: "16.0.18129.20158".into(),
                    canal: "Canal actual".into(),
                    arquitectura: "x64".into(),
                    idioma: "es-es".into(),
                    actualizaciones: Some(false),
                })),
            ),
            fija(
                id::PROGRAMAS,
                Datos::Programas(vec![
                    Programa {
                        nombre: "7-Zip 24.08 (x64)".into(),
                        version: "24.08".into(),
                        editor: "Igor Pavlov".into(),
                        instalado_el: String::new(),
                        origen: OrigenPrograma::Equipo64,
                    },
                    Programa {
                        nombre: "Google Chrome".into(),
                        version: "131.0.6778.86".into(),
                        editor: "Google LLC".into(),
                        instalado_el: "2026-11-02".into(),
                        origen: OrigenPrograma::Equipo64,
                    },
                    Programa {
                        nombre: "Zoom Workplace".into(),
                        version: "6.2.11".into(),
                        editor: "Zoom Video Communications, Inc.".into(),
                        instalado_el: "2026-10-15".into(),
                        origen: OrigenPrograma::Usuario,
                    },
                ]),
            ),
            fija(
                id::SERVICIOS,
                Datos::Servicios(vec![
                    ServicioDetenido {
                        nombre: "Spooler".into(),
                        descripcion: "Cola de impresión".into(),
                        estado: "detenido".into(),
                        codigo_salida: 1067,
                        cuenta: "LocalSystem".into(),
                        retardado: false,
                        por_desencadenador: false,
                    },
                    ServicioDetenido {
                        nombre: "gupdate".into(),
                        descripcion: "Servicio de Google Update".into(),
                        estado: "detenido".into(),
                        codigo_salida: 0,
                        cuenta: "LocalSystem".into(),
                        retardado: true,
                        por_desencadenador: true,
                    },
                ]),
            ),
            fija(
                id::INICIO,
                Datos::Inicio(vec![
                    ProgramaInicio {
                        nombre: "OneDrive".into(),
                        comando:
                            "\"C:\\Program Files\\Microsoft OneDrive\\OneDrive.exe\" /background"
                                .into(),
                        origen: "registro del usuario".into(),
                        usuario: "EQUIPO\\maria".into(),
                        desactivado: false,
                    },
                    ProgramaInicio {
                        nombre: "Spotify".into(),
                        comando: "Spotify.lnk".into(),
                        origen: "carpeta Inicio del usuario".into(),
                        usuario: "EQUIPO\\maria".into(),
                        desactivado: true,
                    },
                ]),
            ),
            fija(
                id::TAREAS,
                Datos::Tareas(vec![
                    TareaProgramada {
                        nombre: "ActualizarControladores".into(),
                        ruta: "\\Lenovo\\Vantage\\".into(),
                        estado: "lista".into(),
                        autor: "Lenovo".into(),
                        accion: "C:\\Program Files\\Lenovo\\LenovoVantage.exe /update".into(),
                    },
                    TareaProgramada {
                        nombre: "CopiaNocturna".into(),
                        ruta: "\\".into(),
                        estado: "desactivada".into(),
                        autor: String::new(),
                        accion: String::new(),
                    },
                ]),
            ),
            fija(
                id::APAGADOS,
                Datos::Eventos(vec![
                    Evento {
                        registro: "System".into(),
                        proveedor: "Microsoft-Windows-WER-SystemErrorReporting".into(),
                        id: 1001,
                        nivel: NivelEvento::Error,
                        fecha: 1_796_000_000,
                        mensaje:
                            "El equipo se reinició tras una comprobación de errores: 0x0000009f"
                                .into(),
                        veces: 1,
                    },
                    Evento {
                        registro: "System".into(),
                        proveedor: "Microsoft-Windows-Kernel-Power".into(),
                        id: 41,
                        nivel: NivelEvento::Critico,
                        fecha: 1_795_999_000,
                        mensaje: "El sistema se reinició sin apagarse limpiamente primero.".into(),
                        veces: 1,
                    },
                ]),
            ),
            fija(
                id::EVENTOS_SISTEMA,
                Datos::Eventos(vec![
                    Evento {
                        registro: "System".into(),
                        proveedor: "Microsoft-Windows-Kernel-Power".into(),
                        id: 41,
                        nivel: NivelEvento::Critico,
                        fecha: 1_796_250_000,
                        mensaje: "El sistema se reinició sin apagarse limpiamente primero.".into(),
                        veces: 1,
                    },
                    Evento {
                        registro: "System".into(),
                        proveedor: "Service Control Manager".into(),
                        id: 7031,
                        nivel: NivelEvento::Error,
                        fecha: 1_796_290_000,
                        mensaje: "El servicio Cola de impresión terminó de forma inesperada."
                            .into(),
                        veces: 12,
                    },
                ]),
            ),
            fija(
                id::EVENTOS_APLICACION,
                Datos::Eventos(vec![Evento {
                    registro: "Application".into(),
                    proveedor: "Application Error".into(),
                    id: 1000,
                    nivel: NivelEvento::Error,
                    fecha: 1_796_280_000,
                    mensaje: String::new(),
                    veces: 3,
                }]),
            ),
        ]
    }

    /// Aplicación con todas las sondas de ejemplo ya resueltas.
    pub(crate) fn app_de_ejemplo() -> (App, Receiver<Peticion>) {
        let (app, rx) = app_con_sondas(sondas_de_ejemplo());
        app.lanzar_sondas();
        assert!(app.esperar_sondas(Duration::from_secs(10)));
        (app, rx)
    }

    pub(crate) fn app_con_datos() -> (App, Receiver<Peticion>) {
        app_con_sondas(Vec::new())
    }

    /// Carpeta temporal propia de un test; se borra al soltarla.
    pub(crate) struct CarpetaTemporal(pub PathBuf);

    impl CarpetaTemporal {
        pub(crate) fn nueva() -> Self {
            use std::sync::atomic::{AtomicU32, Ordering};
            static CONTADOR: AtomicU32 = AtomicU32::new(0);
            let ruta = std::env::temp_dir().join(format!(
                "jomar-diag-test-{}-{}",
                std::process::id(),
                CONTADOR.fetch_add(1, Ordering::Relaxed)
            ));
            std::fs::create_dir_all(&ruta).expect("carpeta temporal");
            Self(ruta)
        }
    }

    impl Drop for CarpetaTemporal {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    /// Hace avanzar la exportación hasta que termina, bien o mal.
    pub(crate) fn esperar_exportacion(app: &mut App) {
        let limite = Instant::now() + Duration::from_secs(20);
        while matches!(
            app.exportacion,
            Exportacion::Recogiendo | Exportacion::Escribiendo
        ) {
            assert!(Instant::now() < limite, "la exportación no termina");
            app.tic();
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// Aplicación de ejemplo conectada a la red simulada del escáner, con
    /// la sección abierta y sin haber escaneado todavía.
    pub(crate) fn app_con_red_simulada() -> (App, Receiver<Peticion>) {
        let mut sondas = sondas_de_ejemplo();
        sondas.retain(|s| s.id() != id::CONFIG_RED);
        sondas.push(fija(
            id::CONFIG_RED,
            Datos::ConfigRed(crate::escaner::pruebas::adaptadores()),
        ));
        let (mut app, rx) = app_con_sondas(sondas);
        app.lanzar_sondas();
        assert!(app.esperar_sondas(Duration::from_secs(10)));
        app.escaner.red = Arc::new(crate::escaner::pruebas::RedDePrueba::default());
        app.seccion = Seccion::Escaner;
        app.foco = Foco::Contenido;
        (app, rx)
    }

    /// Hace avanzar la aplicación hasta que termina el escaneo en curso.
    pub(crate) fn esperar_escaneo(app: &mut App) {
        let limite = Instant::now() + Duration::from_secs(30);
        while app.escaner.en_curso() {
            assert!(Instant::now() < limite, "el escaneo no termina");
            app.tic();
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// La misma aplicación con un escaneo ya terminado.
    pub(crate) fn app_escaneada() -> (App, Receiver<Peticion>) {
        let (mut app, rx) = app_con_red_simulada();
        pulsar(&mut app, KeyCode::Char('s'));
        pulsar(&mut app, KeyCode::Char('s'));
        esperar_escaneo(&mut app);
        (app, rx)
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
    fn la_busqueda_de_software_se_escribe_se_aplica_y_se_quita() {
        let (mut app, _rx) = app_con_datos();
        app.seccion = Seccion::Software;
        app.foco = Foco::Contenido;
        app.desplazamiento[Seccion::Software.indice()] = 7;
        pulsar(&mut app, KeyCode::Char('/'));
        assert!(app.software.editando_filtro && app.editando_filtro());
        // La lista vuelve arriba para enseñar los resultados.
        assert_eq!(app.desplazamiento[Seccion::Software.indice()], 0);
        // Mientras se escribe, las letras de los atajos son texto.
        for letra in "aqe".chars() {
            pulsar(&mut app, KeyCode::Char(letra));
        }
        assert_eq!(app.software.filtro, "aqe");
        assert!(!app.salir);
        pulsar(&mut app, KeyCode::Backspace);
        pulsar(&mut app, KeyCode::Enter);
        assert_eq!(app.software.filtro, "aq");
        assert!(!app.editando_filtro());
        // Con la búsqueda aplicada, las flechas vuelven a desplazar.
        pulsar(&mut app, KeyCode::Down);
        assert_eq!(app.desplazamiento[Seccion::Software.indice()], 1);
        pulsar(&mut app, KeyCode::Char('/'));
        pulsar(&mut app, KeyCode::Esc);
        assert!(app.software.filtro.is_empty() && !app.editando_filtro());
        // En otra sección «/» no abre la búsqueda.
        app.seccion = Seccion::Hardware;
        pulsar(&mut app, KeyCode::Char('/'));
        assert!(!app.editando_filtro());
    }

    #[test]
    fn la_tecla_e_genera_los_dos_ficheros_sin_bloquear() {
        let temporal = CarpetaTemporal::nueva();
        let destino = temporal.0.join("informes");
        let (mut app, _rx) = app_de_ejemplo();
        app.equipo = "PC: ventas".into();
        app.destinos = vec![destino.clone(), temporal.0.join("actual")];

        pulsar(&mut app, KeyCode::Char('e'));
        // La tecla vuelve enseguida: solo cambia de sección y de estado.
        assert_eq!(app.seccion, Seccion::Exportar);
        assert_eq!(app.exportacion, Exportacion::Recogiendo);
        // Mientras tanto la interfaz sigue atendiendo teclas.
        pulsar(&mut app, KeyCode::Char('e'));
        assert_eq!(app.aviso(), Some("Ya se está generando el informe"));

        esperar_exportacion(&mut app);
        let Exportacion::Hecha(hecho) = &app.exportacion else {
            panic!("{:?}", app.exportacion);
        };
        assert_eq!(hecho.escrito.carpeta, destino);
        assert_eq!(hecho.escrito.motivo_alternativa, None);
        assert_eq!(hecho.sondas_con_error, 0);
        // Dos ficheros con el mismo nombre base, sin caracteres no válidos.
        let nombres: Vec<String> = hecho
            .escrito
            .ficheros
            .iter()
            .map(|f| {
                f.file_name()
                    .expect("nombre")
                    .to_string_lossy()
                    .into_owned()
            })
            .collect();
        assert_eq!(nombres.len(), 2);
        let base = nombres[0].strip_suffix(".txt").expect("txt");
        assert_eq!(nombres[1], format!("{base}.json"));
        assert!(base.starts_with("PC__ventas_20"), "{base}");
        assert_eq!(base.len(), "PC__ventas_".len() + 15, "{base}");
        assert!(hecho.escrito.ficheros.iter().all(|f| f.is_file()));
        assert!(
            app.aviso()
                .is_some_and(|aviso| aviso.starts_with("Informe guardado en "))
        );
        // No se usó la alternativa.
        assert!(!temporal.0.join("actual").exists());
    }

    #[test]
    fn si_no_se_puede_escribir_junto_al_exe_usa_la_alternativa_y_avisa() {
        let temporal = CarpetaTemporal::nueva();
        // Un fichero donde iría la carpeta: como un pen protegido.
        let pen = temporal.0.join("pen");
        std::fs::write(&pen, b"x").expect("bloqueo");
        let actual = temporal.0.join("actual");
        let (mut app, _rx) = app_de_ejemplo();
        app.destinos = vec![pen.join("informes"), actual.clone()];
        app.exportar();
        esperar_exportacion(&mut app);
        let Exportacion::Hecha(hecho) = &app.exportacion else {
            panic!("{:?}", app.exportacion);
        };
        assert_eq!(hecho.escrito.carpeta, actual);
        assert!(hecho.escrito.motivo_alternativa.is_some());
        // El aviso da la ruta final.
        assert_eq!(
            app.aviso(),
            Some(format!("Informe guardado en {}", actual.display()).as_str())
        );

        // Sin ningún sitio donde escribir, se dice y la aplicación sigue.
        app.destinos = vec![pen.join("a")];
        app.exportar();
        esperar_exportacion(&mut app);
        assert!(
            matches!(&app.exportacion, Exportacion::Fallida(m) if m.contains("no se pudo escribir")),
            "{:?}",
            app.exportacion
        );
        assert!(!app.salir);
        app.destinos.clear();
        app.exportar();
        esperar_exportacion(&mut app);
        assert!(matches!(app.exportacion, Exportacion::Fallida(_)));
    }

    #[test]
    fn exportar_lanza_las_sondas_que_faltan_y_cuenta_las_que_fallan() {
        let temporal = CarpetaTemporal::nueva();
        let mut sondas = sondas_de_ejemplo();
        sondas.retain(|s| s.id() != id::TAREAS);
        sondas.push(Arc::new(SondaFija {
            id: id::TAREAS,
            respuesta: Err(ErrorSonda::Fallo("WMI no responde".into())),
        }));
        // Ninguna sonda se ha lanzado todavía.
        let (mut app, _rx) = app_con_sondas(sondas);
        app.destinos = vec![temporal.0.clone()];
        let antes = app.progreso_sondas();
        assert_eq!(antes.terminadas, 0);
        assert_eq!(antes.total, app.ids_sondas().len());

        // Enter dentro de la sección Exportar hace lo mismo que «e».
        app.seccion = Seccion::Exportar;
        app.foco = Foco::Contenido;
        pulsar(&mut app, KeyCode::Enter);
        esperar_exportacion(&mut app);

        let despues = app.progreso_sondas();
        assert_eq!(despues.terminadas, despues.total);
        assert!(despues.en_curso.is_empty());
        let Exportacion::Hecha(hecho) = &app.exportacion else {
            panic!("{:?}", app.exportacion);
        };
        assert_eq!(hecho.sondas_con_error, 1);
        let json = std::fs::read_to_string(&hecho.escrito.ficheros[1]).expect("json");
        let informe: crate::informe::Informe = serde_json::from_str(&json).expect("informe");
        assert_eq!(informe.sondas_con_error(), ["tareas"]);
    }

    #[test]
    fn la_tecla_o_abre_la_carpeta_del_informe_sin_cerrar() {
        use std::sync::Mutex;
        static ABIERTAS: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());
        fn anotar(carpeta: &Path) -> Result<(), ErrorSonda> {
            ABIERTAS
                .lock()
                .expect("cerrojo")
                .push(carpeta.to_path_buf());
            Ok(())
        }
        fn fallar(_carpeta: &Path) -> Result<(), ErrorSonda> {
            Err(ErrorSonda::Fallo("sin Explorador".into()))
        }

        let temporal = CarpetaTemporal::nueva();
        let (mut app, _rx) = app_de_ejemplo();
        app.destinos = vec![temporal.0.clone()];
        app.abrir_carpeta = anotar;
        // Sin informe no hay nada que abrir.
        pulsar(&mut app, KeyCode::Char('o'));
        assert!(ABIERTAS.lock().expect("cerrojo").is_empty());
        assert!(app.aviso().is_some_and(|a| a.contains("pulsa e")));

        app.exportar();
        esperar_exportacion(&mut app);
        pulsar(&mut app, KeyCode::Char('o'));
        assert_eq!(
            *ABIERTAS.lock().expect("cerrojo"),
            std::slice::from_ref(&temporal.0)
        );
        assert!(!app.salir);

        app.abrir_carpeta = fallar;
        pulsar(&mut app, KeyCode::Char('o'));
        assert!(app.aviso().is_some_and(|a| a.contains("sin Explorador")));
    }

    #[test]
    fn el_escaneo_no_arranca_sin_un_si_explicito() {
        let (mut app, _rx) = app_con_red_simulada();
        assert!(!app.escaner.confirmando() && app.escaner.resultado.is_none());
        pulsar(&mut app, KeyCode::Char('s'));
        assert!(app.escaner.confirmando());
        // Ni Enter ni otras teclas valen como «sí», y «q» no cierra.
        for tecla in [KeyCode::Enter, KeyCode::Char('x'), KeyCode::Char('q')] {
            pulsar(&mut app, tecla);
            assert!(app.escaner.confirmando() && !app.escaner.en_curso());
            assert!(!app.salir);
        }
        // Con «n» se descarta sin escanear nada.
        pulsar(&mut app, KeyCode::Char('n'));
        assert!(!app.escaner.confirmando() && !app.escaner.en_curso());
        app.tic();
        assert!(app.escaner.resultado.is_none());
        // Esc también es un «no».
        pulsar(&mut app, KeyCode::Char('d'));
        assert!(app.escaner.confirmando());
        pulsar(&mut app, KeyCode::Esc);
        assert!(!app.escaner.confirmando());
        // Tras el «no», Esc vuelve a ser «volver al menú».
        assert_eq!(app.foco, Foco::Contenido);

        // Con «s» y «s» se escanea, y se avisa al terminar.
        pulsar(&mut app, KeyCode::Char('s'));
        pulsar(&mut app, KeyCode::Char('s'));
        assert!(app.escaner.en_curso());
        esperar_escaneo(&mut app);
        assert_eq!(
            app.escaner.resultado.as_ref().map(|r| r.dispositivos.len()),
            Some(5)
        );
        assert_eq!(app.aviso(), Some("Escaneo terminado: 5 dispositivos"));
    }

    #[test]
    fn la_tecla_s_solo_escanea_en_su_seccion_y_tambien_desde_el_menu() {
        let (mut app, _rx) = app_con_red_simulada();
        app.seccion = Seccion::Red;
        pulsar(&mut app, KeyCode::Char('s'));
        assert!(!app.escaner.confirmando());
        // Desde el menú, con la sección resaltada, también vale.
        app.seccion = Seccion::Escaner;
        app.foco = Foco::Menu;
        pulsar(&mut app, KeyCode::Char('s'));
        assert!(app.escaner.confirmando());
        pulsar(&mut app, KeyCode::Char('n'));
        // «v» cambia si se incluyen las redes virtuales.
        pulsar(&mut app, KeyCode::Char('v'));
        assert!(app.escaner.incluir_virtuales);
        assert!(
            app.aviso()
                .is_some_and(|a| a.contains("incluirá las redes virtuales"))
        );
        pulsar(&mut app, KeyCode::Char('s'));
        assert!(matches!(
            &app.escaner.estado,
            crate::escaner::Estado::Confirmando { plan, .. } if plan.total == 508
        ));
    }

    #[test]
    fn sin_configuracion_de_red_no_se_puede_escanear() {
        let (mut app, _rx) = app_con_datos();
        app.seccion = Seccion::Escaner;
        pulsar(&mut app, KeyCode::Char('s'));
        assert!(!app.escaner.confirmando());
        assert!(
            app.aviso()
                .is_some_and(|a| a.contains("configuración de red"))
        );
    }

    #[test]
    fn esc_cancela_el_escaneo_sin_salir_de_la_seccion() {
        let (mut app, _rx) = app_con_red_simulada();
        app.escaner.red = Arc::new(crate::escaner::pruebas::RedDePrueba {
            retardo: Duration::from_millis(20),
        });
        app.opciones_escaner.paralelismo = 4;
        pulsar(&mut app, KeyCode::Char('s'));
        pulsar(&mut app, KeyCode::Char('s'));
        std::thread::sleep(Duration::from_millis(80));
        app.tic();
        pulsar(&mut app, KeyCode::Esc);
        // Sigue en la tabla: Esc ha cancelado, no ha vuelto al menú.
        assert_eq!(app.foco, Foco::Contenido);
        esperar_escaneo(&mut app);
        assert!(app.escaner.resultado.as_ref().is_some_and(|r| r.cancelado));
        assert!(
            app.aviso()
                .is_some_and(|a| a.starts_with("Escaneo cancelado"))
        );
    }

    #[test]
    fn la_tabla_del_escaner_se_maneja_con_el_teclado() {
        let (mut app, _rx) = app_escaneada();
        pulsar(&mut app, KeyCode::Down);
        assert_eq!(app.escaner.indice, 1);
        // Enter abre el detalle; el primer Esc lo cierra y el segundo vuelve
        // al menú.
        pulsar(&mut app, KeyCode::Enter);
        assert!(app.escaner.detalle);
        pulsar(&mut app, KeyCode::Esc);
        assert!(!app.escaner.detalle);
        assert_eq!(app.foco, Foco::Contenido);
        pulsar(&mut app, KeyCode::Esc);
        assert_eq!(app.foco, Foco::Menu);
        // En el menú, las letras de ordenar no tocan la tabla.
        pulsar(&mut app, KeyCode::Char('t'));
        assert_eq!(app.escaner.orden, crate::escaner::Orden::Ip);
        pulsar(&mut app, KeyCode::Enter);
        pulsar(&mut app, KeyCode::Char('t'));
        assert_eq!(app.escaner.orden, crate::escaner::Orden::Tipo);
        // El filtro captura las letras de los atajos.
        pulsar(&mut app, KeyCode::Char('/'));
        for letra in "sq".chars() {
            pulsar(&mut app, KeyCode::Char(letra));
        }
        assert_eq!(app.escaner.filtro, "sq");
        assert!(!app.salir && !app.escaner.confirmando());
        pulsar(&mut app, KeyCode::Esc);
        assert!(app.escaner.filtro.is_empty());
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
    fn la_tecla_a_relanza_elevado_y_cierra_esta_instancia() {
        let (mut app, _rx) = app_con_datos();
        app.relanzar = |_| Ok(());
        pulsar(&mut app, KeyCode::Char('a'));
        assert!(app.salir);
    }

    #[test]
    fn si_se_cancela_la_elevacion_la_aplicacion_sigue() {
        let (mut app, _rx) = app_con_datos();
        app.relanzar = |_| {
            Err(ErrorSonda::NoDisponible(
                "se ha cancelado la elevación".into(),
            ))
        };
        pulsar(&mut app, KeyCode::Char('a'));
        assert!(!app.salir);
        assert_eq!(
            app.aviso(),
            Some("No se ha elevado: se ha cancelado la elevación")
        );
    }

    #[test]
    fn siendo_admin_la_tecla_a_no_relanza() {
        let (mut app, _rx) = app_con_datos();
        app.admin = true;
        app.relanzar = |_| panic!("no debe relanzar");
        pulsar(&mut app, KeyCode::Char('a'));
        assert!(!app.salir);
    }

    #[test]
    fn la_tecla_w_abre_windows_terminal_y_cierra_esta_instancia() {
        let (mut app, _rx) = app_con_datos();
        app.ofrecer_wt = true;
        app.abrir_wt = |_| Ok(());
        pulsar(&mut app, KeyCode::Char('w'));
        assert!(app.salir);
    }

    #[test]
    fn si_windows_terminal_no_arranca_la_aplicacion_sigue() {
        let (mut app, _rx) = app_con_datos();
        app.ofrecer_wt = true;
        app.abrir_wt = |_| Err(ErrorSonda::Fallo("acceso denegado".into()));
        pulsar(&mut app, KeyCode::Char('w'));
        assert!(!app.salir);
        assert_eq!(
            app.aviso(),
            Some("No se ha abierto Windows Terminal: acceso denegado")
        );
    }

    #[test]
    fn sin_oferta_la_tecla_w_no_lanza_nada() {
        let (mut app, _rx) = app_con_datos();
        app.abrir_wt = |_| panic!("no debe lanzar Windows Terminal");
        pulsar(&mut app, KeyCode::Char('w'));
        assert!(!app.salir);
        assert!(app.aviso().is_some());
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
