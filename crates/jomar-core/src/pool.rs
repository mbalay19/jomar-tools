//! Pool de hilos para ejecutar sondas y almacén compartido de resultados.
//!
//! La interfaz encola sondas con [`Pool::lanzar`] y consulta su estado en el
//! [`Almacen`] cada vez que dibuja; nunca espera a una sonda. El modo sin
//! interfaz usa [`Almacen::esperar_inactivo`] para saber cuándo han
//! terminado todas.
//!
//! Los hilos del pool viven tanto como el pool. Eso importa para WMI/COM:
//! cada hilo inicializa COM una sola vez y reutiliza sus conexiones, que no
//! se pueden compartir entre hilos.

use std::collections::HashMap;
use std::io;
use std::panic::{self, AssertUnwindSafe};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use crate::error::ErrorSonda;
use crate::probe::{Contexto, Probe};

/// Estado de una sonda en el almacén.
#[derive(Debug)]
pub enum Estado<D> {
    /// Nunca se ha lanzado.
    Pendiente,
    Ejecutando {
        desde: Instant,
    },
    Lista {
        datos: Arc<D>,
        duracion: Duration,
    },
    Fallida {
        error: ErrorSonda,
        duracion: Duration,
    },
}

// A mano para no exigir `D: Clone`: los datos van detrás de un `Arc`.
impl<D> Clone for Estado<D> {
    fn clone(&self) -> Self {
        match self {
            Self::Pendiente => Self::Pendiente,
            Self::Ejecutando { desde } => Self::Ejecutando { desde: *desde },
            Self::Lista { datos, duracion } => Self::Lista {
                datos: Arc::clone(datos),
                duracion: *duracion,
            },
            Self::Fallida { error, duracion } => Self::Fallida {
                error: error.clone(),
                duracion: *duracion,
            },
        }
    }
}

impl<D> Estado<D> {
    pub fn en_curso(&self) -> bool {
        matches!(self, Self::Ejecutando { .. })
    }

    /// `true` si ya hay un resultado, sea bueno o malo.
    pub fn terminada(&self) -> bool {
        matches!(self, Self::Lista { .. } | Self::Fallida { .. })
    }
}

struct Interno<D> {
    estados: HashMap<&'static str, Estado<D>>,
    /// Sondas encoladas o en ejecución.
    activas: usize,
}

/// Resultados de las sondas, compartidos entre el pool y quien los muestra.
pub struct Almacen<D> {
    interno: Mutex<Interno<D>>,
    cambio: Condvar,
}

impl<D> Almacen<D> {
    fn nuevo() -> Self {
        Self {
            interno: Mutex::new(Interno {
                estados: HashMap::new(),
                activas: 0,
            }),
            cambio: Condvar::new(),
        }
    }

    /// Un hilo que entra en pánico con el cerrojo tomado lo «envenena».
    /// Aquí las secciones críticas solo copian o sustituyen valores, así que
    /// los datos siguen siendo coherentes y se puede seguir trabajando.
    fn bloquear(&self) -> MutexGuard<'_, Interno<D>> {
        self.interno.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn estado(&self, id: &str) -> Estado<D> {
        self.bloquear()
            .estados
            .get(id)
            .cloned()
            .unwrap_or(Estado::Pendiente)
    }

    /// Datos de la sonda si terminó bien.
    pub fn datos(&self, id: &str) -> Option<Arc<D>> {
        match self.estado(id) {
            Estado::Lista { datos, .. } => Some(datos),
            _ => None,
        }
    }

    /// Número de sondas encoladas o en ejecución.
    pub fn activas(&self) -> usize {
        self.bloquear().activas
    }

    /// Copia del estado de todas las sondas conocidas.
    pub fn instantanea(&self) -> Vec<(&'static str, Estado<D>)> {
        self.bloquear()
            .estados
            .iter()
            .map(|(id, estado)| (*id, estado.clone()))
            .collect()
    }

    /// Espera a que no quede ninguna sonda activa. Devuelve `false` si se
    /// agota `limite` antes.
    pub fn esperar_inactivo(&self, limite: Duration) -> bool {
        let fin = Instant::now() + limite;
        let mut interno = self.bloquear();
        while interno.activas > 0 {
            let resta = fin.saturating_duration_since(Instant::now());
            if resta.is_zero() {
                return false;
            }
            interno = self
                .cambio
                .wait_timeout(interno, resta)
                .unwrap_or_else(PoisonError::into_inner)
                .0;
        }
        true
    }

    /// Marca la sonda como en ejecución. Devuelve `false` si ya lo estaba.
    fn marcar_en_curso(&self, id: &'static str) -> bool {
        let mut interno = self.bloquear();
        if interno.estados.get(id).is_some_and(Estado::en_curso) {
            return false;
        }
        interno.estados.insert(
            id,
            Estado::Ejecutando {
                desde: Instant::now(),
            },
        );
        interno.activas += 1;
        true
    }

    fn terminar(&self, id: &'static str, estado: Estado<D>) {
        let mut interno = self.bloquear();
        interno.estados.insert(id, estado);
        interno.activas = interno.activas.saturating_sub(1);
        drop(interno);
        self.cambio.notify_all();
    }
}

type Sonda<D> = Arc<dyn Probe<D>>;

/// Pool de hilos de trabajo. Al soltarlo, los hilos terminan en cuanto
/// acaban la sonda que tengan entre manos.
pub struct Pool<D> {
    almacen: Arc<Almacen<D>>,
    cola: Sender<Sonda<D>>,
}

impl<D: Send + Sync + 'static> Pool<D> {
    /// Crea el pool con `hilos` hilos de trabajo (al menos uno).
    pub fn new(hilos: usize, contexto: Contexto) -> io::Result<Self> {
        let almacen = Arc::new(Almacen::nuevo());
        let (cola, trabajos) = mpsc::channel::<Sonda<D>>();
        let trabajos = Arc::new(Mutex::new(trabajos));
        for n in 0..hilos.max(1) {
            let almacen = Arc::clone(&almacen);
            let trabajos = Arc::clone(&trabajos);
            thread::Builder::new()
                .name(format!("sonda-{n}"))
                .spawn(move || trabajar(&almacen, &trabajos, contexto))?;
        }
        Ok(Self { almacen, cola })
    }

    pub fn almacen(&self) -> &Arc<Almacen<D>> {
        &self.almacen
    }

    /// Encola una sonda. Devuelve `false` si ya estaba en ejecución (no se
    /// lanza dos veces a la vez) o si el pool se ha quedado sin hilos.
    pub fn lanzar(&self, sonda: Sonda<D>) -> bool {
        let id = sonda.id();
        if !self.almacen.marcar_en_curso(id) {
            return false;
        }
        if self.cola.send(sonda).is_err() {
            self.almacen.terminar(
                id,
                Estado::Fallida {
                    error: ErrorSonda::Fallo("no hay hilos de trabajo disponibles".into()),
                    duracion: Duration::ZERO,
                },
            );
            return false;
        }
        true
    }
}

fn trabajar<D>(almacen: &Almacen<D>, trabajos: &Mutex<Receiver<Sonda<D>>>, contexto: Contexto) {
    loop {
        // El cerrojo se suelta al terminar esta sentencia: solo protege la
        // recogida del trabajo, no su ejecución.
        let trabajo = trabajos
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .recv();
        let Ok(sonda) = trabajo else {
            return; // El pool se ha soltado.
        };
        let inicio = Instant::now();
        let resultado = if sonda.requiere_admin() && !contexto.admin {
            Err(ErrorSonda::RequiereAdmin)
        } else {
            // En release se compila con `panic = "abort"` y esto no captura
            // nada; por eso las sondas devuelven errores en vez de entrar
            // en pánico. En debug y en tests sí evita perder el hilo.
            panic::catch_unwind(AssertUnwindSafe(|| sonda.ejecutar(&contexto))).unwrap_or_else(
                |carga| {
                    let motivo = carga
                        .downcast_ref::<&str>()
                        .map(|s| (*s).to_owned())
                        .or_else(|| carga.downcast_ref::<String>().cloned())
                        .unwrap_or_else(|| "motivo desconocido".into());
                    Err(ErrorSonda::Panico(motivo))
                },
            )
        };
        let duracion = inicio.elapsed();
        let estado = match resultado {
            Ok(datos) => Estado::Lista {
                datos: Arc::new(datos),
                duracion,
            },
            Err(error) => Estado::Fallida { error, duracion },
        };
        almacen.terminar(sonda.id(), estado);
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use super::*;

    const ESPERA: Duration = Duration::from_secs(10);

    /// Sonda simulada: su comportamiento lo decide una función.
    struct Simulada<F> {
        id: &'static str,
        admin: bool,
        accion: F,
    }

    impl<F> Probe<u32> for Simulada<F>
    where
        F: Fn(&Contexto) -> Result<u32, ErrorSonda> + Send + Sync,
    {
        fn id(&self) -> &'static str {
            self.id
        }
        fn requiere_admin(&self) -> bool {
            self.admin
        }
        fn ejecutar(&self, contexto: &Contexto) -> Result<u32, ErrorSonda> {
            (self.accion)(contexto)
        }
    }

    fn sonda<F>(id: &'static str, accion: F) -> Arc<dyn Probe<u32>>
    where
        F: Fn(&Contexto) -> Result<u32, ErrorSonda> + Send + Sync + 'static,
    {
        Arc::new(Simulada {
            id,
            admin: false,
            accion,
        })
    }

    fn pool(admin: bool) -> Pool<u32> {
        Pool::new(3, Contexto { admin }).expect("crear pool")
    }

    #[test]
    fn una_sonda_desconocida_esta_pendiente() {
        let pool = pool(false);
        assert!(matches!(pool.almacen().estado("nada"), Estado::Pendiente));
        assert!(pool.almacen().esperar_inactivo(Duration::ZERO));
    }

    #[test]
    fn guarda_resultados_y_errores() {
        let pool = pool(false);
        assert!(pool.lanzar(sonda("bien", |_| Ok(7))));
        assert!(pool.lanzar(sonda("mal", |_| Err(ErrorSonda::Fallo("roto".into())))));
        assert!(pool.lanzar(sonda("sin-wifi", |_| {
            Err(ErrorSonda::NoDisponible(
                "este equipo no tiene Wi-Fi".into(),
            ))
        })));
        assert!(pool.almacen().esperar_inactivo(ESPERA));

        assert_eq!(pool.almacen().datos("bien").as_deref(), Some(&7));
        match pool.almacen().estado("mal") {
            Estado::Fallida { error, .. } => {
                assert_eq!(error, ErrorSonda::Fallo("roto".into()));
                assert!(!error.es_esperado());
            }
            otro => panic!("estado inesperado: {otro:?}"),
        }
        match pool.almacen().estado("sin-wifi") {
            Estado::Fallida { error, .. } => assert!(error.es_esperado()),
            otro => panic!("estado inesperado: {otro:?}"),
        }
        assert_eq!(pool.almacen().instantanea().len(), 3);
        assert_eq!(pool.almacen().activas(), 0);
    }

    #[test]
    fn sin_elevacion_no_ejecuta_las_sondas_de_admin() {
        let ejecuciones = Arc::new(AtomicUsize::new(0));
        let crear = |ejecuciones: Arc<AtomicUsize>| -> Arc<dyn Probe<u32>> {
            Arc::new(Simulada {
                id: "bitlocker",
                admin: true,
                accion: move |_: &Contexto| {
                    ejecuciones.fetch_add(1, Ordering::SeqCst);
                    Ok(1)
                },
            })
        };

        let sin_admin = pool(false);
        sin_admin.lanzar(crear(Arc::clone(&ejecuciones)));
        assert!(sin_admin.almacen().esperar_inactivo(ESPERA));
        assert!(matches!(
            sin_admin.almacen().estado("bitlocker"),
            Estado::Fallida {
                error: ErrorSonda::RequiereAdmin,
                ..
            }
        ));
        assert_eq!(ejecuciones.load(Ordering::SeqCst), 0);

        let con_admin = pool(true);
        con_admin.lanzar(crear(Arc::clone(&ejecuciones)));
        assert!(con_admin.almacen().esperar_inactivo(ESPERA));
        assert_eq!(con_admin.almacen().datos("bitlocker").as_deref(), Some(&1));
        assert_eq!(ejecuciones.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn muestra_ejecutando_y_no_lanza_dos_veces_a_la_vez() {
        let pool = pool(false);
        let (soltar, esperar) = mpsc::channel::<()>();
        let esperar = Mutex::new(esperar);
        let lenta = sonda("lenta", move |_| {
            // Se queda bloqueada hasta que el test dé paso.
            let _ = esperar
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .recv_timeout(ESPERA);
            Ok(1)
        });

        assert!(pool.lanzar(Arc::clone(&lenta)));
        assert!(pool.almacen().estado("lenta").en_curso());
        assert!(!pool.lanzar(Arc::clone(&lenta)), "no debe duplicarse");
        assert_eq!(pool.almacen().activas(), 1);
        assert!(!pool.almacen().esperar_inactivo(Duration::from_millis(50)));

        soltar.send(()).expect("dar paso");
        assert!(pool.almacen().esperar_inactivo(ESPERA));
        assert!(pool.almacen().estado("lenta").terminada());

        // Una vez terminada sí se puede relanzar (tecla de refresco).
        soltar.send(()).expect("dar paso");
        assert!(pool.lanzar(lenta));
        assert!(pool.almacen().esperar_inactivo(ESPERA));
    }

    #[test]
    fn un_panico_en_una_sonda_no_tumba_el_pool() {
        let pool = pool(false);
        pool.lanzar(sonda("explota", |_| panic!("dato inesperado")));
        assert!(pool.almacen().esperar_inactivo(ESPERA));
        match pool.almacen().estado("explota") {
            Estado::Fallida { error, .. } => {
                assert_eq!(error, ErrorSonda::Panico("dato inesperado".into()));
            }
            otro => panic!("estado inesperado: {otro:?}"),
        }
        // Los hilos siguen vivos y atienden más trabajo que hilos hay.
        for id in ["a", "b", "c", "d", "e", "f"] {
            pool.lanzar(sonda(id, |_| Ok(1)));
        }
        assert!(pool.almacen().esperar_inactivo(ESPERA));
        assert_eq!(pool.almacen().datos("f").as_deref(), Some(&1));
    }
}
