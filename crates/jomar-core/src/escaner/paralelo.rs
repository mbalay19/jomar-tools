//! Ejecución de muchas operaciones de red cortas con un número acotado de
//! hilos, con plazo y cancelación.
//!
//! Las operaciones son bloqueantes (un ping, un intento de conexión), así
//! que cada una ocupa un hilo mientras dura. Limitar los hilos limita
//! también cuántos paquetes salen a la vez: la red no nota el escaneo.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

/// Cada cuánto se comprueba la cancelación mientras se espera un resultado.
const PASO: Duration = Duration::from_millis(50);

/// Ejecuta `trabajo` sobre cada tarea con `hilos` hilos como mucho y
/// devuelve los resultados que hayan llegado, en el orden en que terminan.
///
/// - Si se activa `cancelar`, no se empiezan tareas nuevas y se devuelve lo
///   hecho hasta entonces (las que estén a medias terminan solas).
/// - Si se cumple `plazo`, igual: lo que no haya terminado se da por
///   perdido. Sirve para operaciones cuyo tiempo de espera no se controla,
///   como una consulta DNS.
/// - `al_avanzar` recibe cuántas tareas van hechas y el total.
pub fn en_paralelo<T, R>(
    tareas: Vec<T>,
    hilos: usize,
    plazo: Option<Duration>,
    cancelar: &Arc<AtomicBool>,
    al_avanzar: &mut dyn FnMut(usize, usize),
    trabajo: Arc<dyn Fn(&T) -> R + Send + Sync>,
) -> Vec<(T, R)>
where
    T: Send + 'static,
    R: Send + 'static,
{
    let total = tareas.len();
    let mut resultados = Vec::with_capacity(total);
    if total == 0 {
        return resultados;
    }
    let cola = Arc::new(Mutex::new(VecDeque::from(tareas)));
    // Se activa al vencer el plazo: los hilos dejan de coger tareas.
    let parar = Arc::new(AtomicBool::new(false));
    let (emisor, receptor) = mpsc::channel();
    for _ in 0..hilos.clamp(1, total) {
        let (cola, parar, cancelar, emisor, trabajo) = (
            Arc::clone(&cola),
            Arc::clone(&parar),
            Arc::clone(cancelar),
            emisor.clone(),
            Arc::clone(&trabajo),
        );
        let lanzado = thread::Builder::new()
            .name("escaner".into())
            .spawn(move || {
                loop {
                    if parar.load(Ordering::Relaxed) || cancelar.load(Ordering::Relaxed) {
                        break;
                    }
                    let tarea = cola
                        .lock()
                        .unwrap_or_else(PoisonError::into_inner)
                        .pop_front();
                    let Some(tarea) = tarea else {
                        break;
                    };
                    let resultado = trabajo(&tarea);
                    if emisor.send((tarea, resultado)).is_err() {
                        break;
                    }
                }
            });
        // Sin poder crear más hilos se sigue con los que haya.
        if lanzado.is_err() {
            break;
        }
    }
    // Solo quedan los emisores de los hilos: cuando terminen todos, el
    // canal se cierra y la espera acaba.
    drop(emisor);

    let fin = plazo.map(|plazo| Instant::now() + plazo);
    loop {
        let espera = match fin {
            Some(fin) => fin.saturating_duration_since(Instant::now()).min(PASO),
            None => PASO,
        };
        match receptor.recv_timeout(espera) {
            Ok(resultado) => {
                resultados.push(resultado);
                al_avanzar(resultados.len(), total);
            }
            Err(RecvTimeoutError::Disconnected) => break,
            Err(RecvTimeoutError::Timeout) => {}
        }
        if fin.is_some_and(|fin| Instant::now() >= fin) {
            parar.store(true, Ordering::Relaxed);
            // Lo que ya esté en el canal sí se aprovecha.
            resultados.extend(receptor.try_iter());
            break;
        }
    }
    resultados
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::AtomicUsize;

    use super::*;

    fn sin_cancelar() -> Arc<AtomicBool> {
        Arc::new(AtomicBool::new(false))
    }

    #[test]
    fn ejecuta_todas_las_tareas_y_avisa_del_progreso() {
        let mut avances = Vec::new();
        let mut resultados = en_paralelo(
            (1..=100u32).collect(),
            8,
            None,
            &sin_cancelar(),
            &mut |hechas, total| avances.push((hechas, total)),
            Arc::new(|n: &u32| n * 2),
        );
        resultados.sort_unstable();
        assert_eq!(resultados.len(), 100);
        assert!(resultados.iter().all(|(n, doble)| *doble == n * 2));
        assert_eq!(avances.len(), 100);
        assert_eq!(avances.last(), Some(&(100, 100)));
        // Sin tareas no se crea ni un hilo.
        let vacio: Vec<(u32, u32)> = en_paralelo(
            Vec::new(),
            8,
            None,
            &sin_cancelar(),
            &mut |_, _| {},
            Arc::new(|n: &u32| *n),
        );
        assert!(vacio.is_empty());
    }

    #[test]
    fn nunca_hay_mas_tareas_a_la_vez_que_hilos() {
        let activas = Arc::new(AtomicUsize::new(0));
        let maximo = Arc::new(AtomicUsize::new(0));
        let (a, m) = (Arc::clone(&activas), Arc::clone(&maximo));
        let resultados = en_paralelo(
            (0..40u32).collect(),
            4,
            None,
            &sin_cancelar(),
            &mut |_, _| {},
            Arc::new(move |_: &u32| {
                let ahora = a.fetch_add(1, Ordering::SeqCst) + 1;
                m.fetch_max(ahora, Ordering::SeqCst);
                thread::sleep(Duration::from_millis(5));
                a.fetch_sub(1, Ordering::SeqCst);
            }),
        );
        assert_eq!(resultados.len(), 40);
        let maximo = maximo.load(Ordering::SeqCst);
        assert!((2..=4).contains(&maximo), "llegó a haber {maximo} a la vez");
    }

    #[test]
    fn la_cancelacion_deja_de_empezar_tareas() {
        let cancelar = sin_cancelar();
        let bandera = Arc::clone(&cancelar);
        let inicio = Instant::now();
        let resultados = en_paralelo(
            (0..200u32).collect(),
            4,
            None,
            &cancelar,
            &mut |hechas, _| {
                if hechas == 8 {
                    bandera.store(true, Ordering::Relaxed);
                }
            },
            Arc::new(|_: &u32| thread::sleep(Duration::from_millis(20))),
        );
        // Se devuelve lo hecho; las 200 habrían tardado un segundo.
        assert!((8..40).contains(&resultados.len()), "{}", resultados.len());
        assert!(inicio.elapsed() < Duration::from_millis(700));
    }

    #[test]
    fn el_plazo_corta_las_operaciones_que_no_terminan() {
        let inicio = Instant::now();
        let resultados = en_paralelo(
            vec![1u64, 2, 3000, 4000],
            4,
            Some(Duration::from_millis(300)),
            &sin_cancelar(),
            &mut |_, _| {},
            Arc::new(|ms: &u64| thread::sleep(Duration::from_millis(*ms))),
        );
        let mut hechas: Vec<u64> = resultados.into_iter().map(|(ms, ())| ms).collect();
        hechas.sort_unstable();
        // Las rápidas llegan; las lentas se abandonan sin esperar a que acaben.
        assert_eq!(hechas, [1, 2]);
        assert!(inicio.elapsed() < Duration::from_millis(1500));
    }
}
