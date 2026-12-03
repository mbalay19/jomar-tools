//! Prueba de conectividad: abre una conexión TCP con cada servicio y mide
//! lo que tarda el saludo. No envía datos.

use std::io;
use std::net::{SocketAddr, TcpStream, ToSocketAddrs};
use std::thread;
use std::time::{Duration, Instant};

use jomar_core::error::ErrorSonda;
use jomar_core::probe::{Contexto, Probe};
use jomar_core::types::Conexion;

use super::{Datos, id};
use crate::config;

pub struct Conectividad {
    destinos: Vec<(String, u16)>,
    limite: Duration,
}

impl Conectividad {
    pub fn new(config: &config::Conectividad) -> Self {
        Self {
            destinos: config
                .hosts
                .iter()
                .map(|h| separar_puerto(h, config.puerto))
                .filter(|(host, _)| !host.is_empty())
                .collect(),
            limite: config.tiempo_espera(),
        }
    }
}

impl Probe<Datos> for Conectividad {
    fn id(&self) -> &'static str {
        id::CONECTIVIDAD
    }

    fn ejecutar(&self, _contexto: &Contexto) -> Result<Datos, ErrorSonda> {
        if self.destinos.is_empty() {
            return Err(ErrorSonda::NoDisponible(
                "no hay destinos configurados".into(),
            ));
        }
        // Todos los destinos a la vez: sin red, probarlos en serie haría
        // esperar el tiempo máximo una vez por cada uno.
        let resultados = thread::scope(|ambito| {
            let hilos: Vec<_> = self
                .destinos
                .iter()
                .map(|(host, puerto)| {
                    (
                        host,
                        *puerto,
                        ambito.spawn(|| probar(host, *puerto, self.limite)),
                    )
                })
                .collect();
            hilos
                .into_iter()
                .map(|(host, puerto, hilo)| {
                    hilo.join().unwrap_or_else(|_| Conexion {
                        host: host.clone(),
                        puerto,
                        latencia_ms: None,
                        error: Some("fallo interno de la prueba".into()),
                    })
                })
                .collect()
        });
        Ok(Datos::Conectividad(resultados))
    }
}

/// Separa `host:puerto`; sin puerto válido se usa el de por defecto.
fn separar_puerto(destino: &str, por_defecto: u16) -> (String, u16) {
    let destino = destino.trim();
    if let Some((host, puerto)) = destino.rsplit_once(':')
        && let Ok(puerto) = puerto.parse::<u16>()
    {
        return (host.to_owned(), puerto);
    }
    (destino.to_owned(), por_defecto)
}

fn probar(host: &str, puerto: u16, limite: Duration) -> Conexion {
    let resultado = resolver(host, puerto).and_then(|direccion| {
        // El reloj arranca tras resolver el nombre: se mide la red hasta el
        // servicio, no el DNS.
        let inicio = Instant::now();
        TcpStream::connect_timeout(&direccion, limite)
            .map(|_| u64::try_from(inicio.elapsed().as_millis()).unwrap_or(u64::MAX))
            .map_err(|e| describir(&e))
    });
    let (latencia_ms, error) = match resultado {
        Ok(ms) => (Some(ms), None),
        Err(motivo) => (None, Some(motivo)),
    };
    Conexion {
        host: host.to_owned(),
        puerto,
        latencia_ms,
        error,
    }
}

fn resolver(host: &str, puerto: u16) -> Result<SocketAddr, String> {
    let direcciones: Vec<SocketAddr> = (host, puerto)
        .to_socket_addrs()
        .map_err(|_| "no se pudo resolver el nombre (DNS)".to_string())?
        .collect();
    // Se prefiere IPv4: es lo que usan los puestos y evita falsos fallos en
    // redes con IPv6 a medio configurar.
    direcciones
        .iter()
        .find(|d| d.is_ipv4())
        .or_else(|| direcciones.first())
        .copied()
        .ok_or_else(|| "el nombre no tiene direcciones".to_string())
}

fn describir(error: &io::Error) -> String {
    match error.kind() {
        io::ErrorKind::TimedOut => "tiempo de espera agotado".into(),
        io::ErrorKind::ConnectionRefused => "conexión rechazada".into(),
        io::ErrorKind::NetworkUnreachable | io::ErrorKind::HostUnreachable => {
            "sin ruta hasta el destino".into()
        }
        _ => error.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use std::net::TcpListener;

    use super::*;

    const LIMITE: Duration = Duration::from_secs(3);

    #[test]
    fn separa_host_y_puerto() {
        assert_eq!(
            separar_puerto("github.com", 443),
            ("github.com".into(), 443)
        );
        assert_eq!(
            separar_puerto(" intranet:8443 ", 443),
            ("intranet".into(), 8443)
        );
        assert_eq!(separar_puerto("raro:abc", 443), ("raro:abc".into(), 443));
    }

    #[test]
    fn conecta_con_un_puerto_a_la_escucha() {
        let escucha = TcpListener::bind("127.0.0.1:0").expect("abrir puerto local");
        let puerto = escucha.local_addr().expect("dirección local").port();
        let conexion = probar("127.0.0.1", puerto, LIMITE);
        assert!(conexion.correcta(), "{conexion:?}");
        assert!(conexion.error.is_none());
    }

    #[test]
    fn informa_del_motivo_si_no_hay_nadie_escuchando() {
        // Se reserva un puerto y se suelta para tener uno cerrado seguro.
        let puerto = {
            let escucha = TcpListener::bind("127.0.0.1:0").expect("abrir puerto local");
            escucha.local_addr().expect("dirección local").port()
        };
        let conexion = probar("127.0.0.1", puerto, LIMITE);
        assert!(!conexion.correcta());
        assert!(conexion.error.is_some());
    }

    #[test]
    fn la_sonda_devuelve_un_resultado_por_destino_y_en_orden() {
        let escucha = TcpListener::bind("127.0.0.1:0").expect("abrir puerto local");
        let puerto = escucha.local_addr().expect("dirección local").port();
        let sonda = Conectividad::new(&config::Conectividad {
            hosts: vec![
                format!("127.0.0.1:{puerto}"),
                "nombre-que-no-existe.invalid".into(),
                "  ".into(),
            ],
            puerto: 443,
            tiempo_espera_ms: 2_000,
        });
        let Ok(Datos::Conectividad(resultados)) = sonda.ejecutar(&Contexto::default()) else {
            panic!("la sonda debe devolver datos");
        };
        assert_eq!(resultados.len(), 2);
        assert!(resultados[0].correcta());
        assert_eq!(resultados[1].host, "nombre-que-no-existe.invalid");
        assert!(!resultados[1].correcta());
    }

    #[test]
    fn sin_destinos_no_es_un_error() {
        let sonda = Conectividad::new(&config::Conectividad {
            hosts: Vec::new(),
            ..Default::default()
        });
        let error = sonda
            .ejecutar(&Contexto::default())
            .expect_err("sin destinos");
        assert!(error.es_esperado());
    }
}
