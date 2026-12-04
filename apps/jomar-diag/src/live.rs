//! Datos en vivo (CPU, memoria, discos, red y procesos) recogidos con
//! `sysinfo` en un hilo propio.
//!
//! La interfaz nunca llama a `sysinfo` directamente: recibe instantáneas ya
//! cocinadas por un canal, así un refresco lento (por ejemplo, un disco de
//! red que tarda en responder) no congela el teclado.

use std::io;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::thread;
use std::time::{Duration, Instant};

use serde::{Serialize, Serializer};

use sysinfo::{
    DiskKind, Disks, Networks, Pid, ProcessRefreshKind, ProcessesToUpdate, System, UpdateKind,
    Users,
};

/// Cadencia de refresco de los datos en vivo.
pub const INTERVALO: Duration = Duration::from_secs(1);

/// Cada cuántos ciclos se vuelve a leer la lista de volúmenes. Es la lectura
/// más cara y la que menos cambia.
const CICLOS_ENTRE_DISCOS: u64 = 5;

/// Redondea a una décima: en el informe JSON, «12.3» en lugar de los
/// catorce decimales que arrastra un `f32`.
fn decima(valor: f32) -> f64 {
    (f64::from(valor) * 10.0).round() / 10.0
}

fn con_un_decimal<S: Serializer>(valor: &f32, serializador: S) -> Result<S::Ok, S::Error> {
    serializador.serialize_f64(decima(*valor))
}

fn lista_con_un_decimal<S: Serializer>(
    valores: &[f32],
    serializador: S,
) -> Result<S::Ok, S::Error> {
    serializador.collect_seq(valores.iter().map(|valor| decima(*valor)))
}

fn sin_decimales<S: Serializer>(valor: &f64, serializador: S) -> Result<S::Ok, S::Error> {
    serializador.serialize_f64(valor.round())
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct Instantanea {
    pub so_nombre: String,
    pub so_version: String,
    pub segundos_encendido: u64,
    pub cpu: Cpu,
    pub memoria: Memoria,
    pub volumenes: Vec<Volumen>,
    pub interfaces: Vec<Interfaz>,
    pub procesos: Vec<Proceso>,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct Cpu {
    pub modelo: String,
    pub nucleos_fisicos: Option<usize>,
    pub frecuencia_mhz: u64,
    /// Uso global, 0–100.
    #[serde(serialize_with = "con_un_decimal")]
    pub uso: f32,
    /// Uso de cada procesador lógico, 0–100.
    #[serde(serialize_with = "lista_con_un_decimal")]
    pub por_nucleo: Vec<f32>,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct Memoria {
    pub total: u64,
    pub usada: u64,
    pub swap_total: u64,
    pub swap_usada: u64,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct Volumen {
    pub montaje: String,
    pub etiqueta: String,
    pub sistema_archivos: String,
    pub total: u64,
    pub disponible: u64,
    pub extraible: bool,
    /// «SSD», «HDD» o vacío si Windows no lo sabe.
    pub tipo: &'static str,
}

impl Volumen {
    pub fn usado(&self) -> u64 {
        self.total.saturating_sub(self.disponible)
    }
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct Interfaz {
    pub nombre: String,
    pub mac: String,
    pub ips: Vec<String>,
    #[serde(serialize_with = "sin_decimales")]
    pub bajada_por_s: f64,
    #[serde(serialize_with = "sin_decimales")]
    pub subida_por_s: f64,
    pub total_recibido: u64,
    pub total_enviado: u64,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct Proceso {
    pub pid: u32,
    pub nombre: String,
    /// Uso de CPU sobre el total del equipo, 0–100 (como el Administrador
    /// de tareas), no por núcleo.
    #[serde(serialize_with = "con_un_decimal")]
    pub cpu: f32,
    pub memoria: u64,
    pub ruta: Option<String>,
    pub usuario: Option<String>,
    /// `None` cuando Windows no deja leer la hora de inicio (procesos
    /// protegidos del sistema).
    pub segundos_activo: Option<u64>,
}

/// Lo que el hilo de datos envía a la interfaz.
#[derive(Debug)]
pub enum Mensaje {
    Instantanea(Box<Instantanea>),
    Finalizado {
        pid: u32,
        nombre: String,
        resultado: Result<(), String>,
    },
    /// El hilo no ha podido arrancar la lectura de datos y ha terminado.
    Fallo(String),
}

/// Lo que la interfaz pide al hilo de datos.
#[derive(Debug)]
pub enum Peticion {
    FinalizarProceso(u32),
}

/// Arranca el hilo de datos en vivo. Termina solo cuando la interfaz suelta
/// cualquiera de los dos extremos de los canales.
pub fn lanzar() -> io::Result<(Receiver<Mensaje>, Sender<Peticion>)> {
    let (tx_mensajes, rx_mensajes) = mpsc::channel();
    let (tx_peticiones, rx_peticiones) = mpsc::channel();
    thread::Builder::new()
        .name("datos-en-vivo".into())
        .spawn(move || bucle(&tx_mensajes, &rx_peticiones))?;
    Ok((rx_mensajes, tx_peticiones))
}

fn bucle(tx: &Sender<Mensaje>, peticiones: &Receiver<Peticion>) {
    let mut recolector = match Recolector::nuevo() {
        Ok(recolector) => recolector,
        Err(error) => {
            // Si la interfaz ya no escucha no hay a quién avisar.
            let _ = tx.send(Mensaje::Fallo(error.to_string()));
            return;
        }
    };
    let mut primera = true;
    loop {
        let inicio = Instant::now();
        let instantanea = recolector.muestrear();
        if tx
            .send(Mensaje::Instantanea(Box::new(instantanea)))
            .is_err()
        {
            return;
        }
        // El uso de CPU es una diferencia entre dos lecturas: la primera
        // siempre sale a 0. Acortamos la primera espera para tener cifras
        // reales cuanto antes, pero contándola desde el final de la lectura:
        // sysinfo descarta la segunda si llega antes de su intervalo mínimo
        // y los procesos se quedarían a 0 un ciclo más.
        let limite = if primera {
            Instant::now() + sysinfo::MINIMUM_CPU_UPDATE_INTERVAL + Duration::from_millis(100)
        } else {
            inicio + INTERVALO
        };
        primera = false;
        loop {
            let resta = limite.saturating_duration_since(Instant::now());
            match peticiones.recv_timeout(resta) {
                Ok(Peticion::FinalizarProceso(pid)) => {
                    if tx.send(recolector.finalizar(pid)).is_err() {
                        return;
                    }
                }
                Err(RecvTimeoutError::Timeout) => break,
                Err(RecvTimeoutError::Disconnected) => return,
            }
        }
    }
}

struct Recolector {
    sys: System,
    // Estas tres fuentes son opcionales: si alguna no se puede abrir, su
    // parte de la pantalla queda vacía pero el resto sigue funcionando.
    discos: Option<Disks>,
    redes: Option<Networks>,
    usuarios: Option<Users>,
    ultima_lectura: Instant,
    ciclo: u64,
    so_nombre: String,
    so_version: String,
    nucleos_fisicos: Option<usize>,
}

impl Recolector {
    fn nuevo() -> Result<Self, sysinfo::Error> {
        Ok(Self {
            sys: System::new()?,
            discos: Disks::new_with_refreshed_list().ok(),
            redes: Networks::new_with_refreshed_list().ok(),
            usuarios: Users::new_with_refreshed_list().ok(),
            ultima_lectura: Instant::now(),
            ciclo: 0,
            so_nombre: System::long_os_version()
                .or_else(|_| System::name())
                .unwrap_or_else(|_| "Desconocido".into()),
            so_version: System::os_version().unwrap_or_default(),
            nucleos_fisicos: System::physical_core_count().ok(),
        })
    }

    fn muestrear(&mut self) -> Instantanea {
        let ahora = Instant::now();
        let transcurrido = ahora
            .duration_since(self.ultima_lectura)
            .as_secs_f64()
            .max(0.001);
        self.ultima_lectura = ahora;

        self.sys.refresh_cpu_all();
        self.sys.refresh_memory();
        // La ruta y el usuario no cambian durante la vida del proceso: se
        // leen una sola vez por proceso para no abrir su token cada segundo.
        self.sys.refresh_processes_specifics(
            ProcessesToUpdate::All,
            true,
            ProcessRefreshKind::nothing()
                .with_cpu()
                .with_memory()
                .with_exe(UpdateKind::OnlyIfNotSet)
                .with_user(UpdateKind::OnlyIfNotSet),
        );
        if let Some(redes) = &mut self.redes {
            redes.refresh(true);
        }
        if self.ciclo.is_multiple_of(CICLOS_ENTRE_DISCOS)
            && let Some(discos) = &mut self.discos
        {
            discos.refresh(true);
        }
        self.ciclo += 1;

        Instantanea {
            so_nombre: self.so_nombre.clone(),
            so_version: self.so_version.clone(),
            segundos_encendido: System::uptime().unwrap_or(0),
            cpu: self.cpu(),
            memoria: Memoria {
                total: self.sys.total_memory(),
                usada: self.sys.used_memory(),
                swap_total: self.sys.total_swap(),
                swap_usada: self.sys.used_swap(),
            },
            volumenes: self.volumenes(),
            interfaces: self.interfaces(transcurrido),
            procesos: self.procesos(),
        }
    }

    fn cpu(&self) -> Cpu {
        let cpus = self.sys.cpus();
        Cpu {
            modelo: cpus
                .first()
                .map(|c| c.brand().trim().to_string())
                .unwrap_or_default(),
            nucleos_fisicos: self.nucleos_fisicos,
            frecuencia_mhz: cpus.first().map(|c| c.frequency()).unwrap_or(0),
            uso: self.sys.global_cpu_usage(),
            por_nucleo: cpus.iter().map(|c| c.usage()).collect(),
        }
    }

    fn volumenes(&self) -> Vec<Volumen> {
        let mut volumenes: Vec<Volumen> = self
            .discos
            .iter()
            .flat_map(|discos| discos.iter())
            .map(|d| Volumen {
                montaje: d.mount_point().to_string_lossy().into_owned(),
                etiqueta: d.name().to_string_lossy().into_owned(),
                sistema_archivos: d.file_system().to_string_lossy().into_owned(),
                total: d.total_space(),
                disponible: d.available_space(),
                extraible: d.is_removable(),
                tipo: match d.kind() {
                    DiskKind::SSD => "SSD",
                    DiskKind::HDD => "HDD",
                    DiskKind::Unknown(_) => "",
                },
            })
            .collect();
        volumenes.sort_by(|a, b| a.montaje.cmp(&b.montaje));
        volumenes
    }

    fn interfaces(&self, transcurrido: f64) -> Vec<Interfaz> {
        let mut interfaces: Vec<Interfaz> = self
            .redes
            .iter()
            .flat_map(|redes| redes.iter())
            .map(|(nombre, datos)| Interfaz {
                nombre: nombre.to_string_lossy().into_owned(),
                mac: datos.mac_address().to_string(),
                ips: datos
                    .ip_networks()
                    .iter()
                    .map(|ip| format!("{}/{}", ip.addr, ip.prefix))
                    .collect(),
                bajada_por_s: datos.received() as f64 / transcurrido,
                subida_por_s: datos.transmitted() as f64 / transcurrido,
                total_recibido: datos.total_received(),
                total_enviado: datos.total_transmitted(),
            })
            .collect();
        // Primero las que tienen dirección IP (las que importan al
        // diagnosticar) y, dentro de cada grupo, por nombre.
        interfaces
            .sort_by(|a, b| (a.ips.is_empty(), &a.nombre).cmp(&(b.ips.is_empty(), &b.nombre)));
        interfaces
    }

    fn procesos(&self) -> Vec<Proceso> {
        // sysinfo da el uso por núcleo (un proceso con 2 hilos a tope marca
        // 200 %). Lo normalizamos al total del equipo.
        let logicos = self.sys.cpus().len().max(1) as f32;
        let encendido = System::uptime().unwrap_or(u64::MAX);
        self.sys
            .processes()
            .iter()
            .map(|(pid, p)| Proceso {
                pid: pid.as_u32(),
                nombre: p.name().to_string_lossy().into_owned(),
                cpu: (p.cpu_usage() / logicos).clamp(0.0, 100.0),
                memoria: p.memory(),
                ruta: p.exe().map(|r| r.to_string_lossy().into_owned()),
                usuario: p
                    .user_id()
                    .and_then(|uid| self.usuarios.as_ref()?.get_user_by_id(uid))
                    .map(|u| u.name().to_string()),
                // Sin acceso a la hora de inicio, sysinfo cuenta desde 1970.
                segundos_activo: Some(p.run_time()).filter(|s| *s <= encendido),
            })
            .collect()
    }

    fn finalizar(&mut self, pid: u32) -> Mensaje {
        let (nombre, resultado) = match self.sys.process(Pid::from_u32(pid)) {
            None => (String::new(), Err("el proceso ya no existe".to_string())),
            Some(p) => {
                let nombre = p.name().to_string_lossy().into_owned();
                // `kill` devuelve false si TerminateProcess falla: sin
                // elevación no se pueden cerrar procesos de otros usuarios
                // ni los protegidos del sistema.
                let resultado = if p.kill() {
                    Ok(())
                } else {
                    Err("acceso denegado o proceso protegido".to_string())
                };
                (nombre, resultado)
            }
        };
        Mensaje::Finalizado {
            pid,
            nombre,
            resultado,
        }
    }
}
