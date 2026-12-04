//! El escaneo en sí: descubre qué direcciones tienen un dispositivo y
//! reúne lo que se puede saber de cada uno.
//!
//! Todo el acceso a la red pasa por el trait [`Red`], de modo que el motor
//! se prueba con una red simulada y la real queda en un único sitio.

use std::collections::BTreeMap;
use std::net::Ipv4Addr;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use super::paralelo::en_paralelo;
use super::rangos::Plan;
use super::{
    Compartidos, DatosImpresora, Dispositivo, Escaneo, Opciones, TipoDispositivo, clasificar, ipp,
    netbios, oui, puertos, snmp,
};

/// Espera a la respuesta NetBIOS de cada equipo.
const ESPERA_NETBIOS: Duration = Duration::from_millis(600);
/// Plazo de toda la fase de nombres: el DNS inverso de Windows no admite
/// un tiempo de espera propio y, con un servidor que no contesta, tarda.
const PLAZO_NOMBRES: Duration = Duration::from_secs(4);
/// Espera a cada respuesta SNMP y a la conexión y la respuesta IPP.
const ESPERA_SNMP: Duration = Duration::from_millis(700);
const ESPERA_IPP: Duration = Duration::from_millis(1500);
/// Espera a la respuesta de la negociación SMB.
const ESPERA_SMB: Duration = Duration::from_millis(1000);
/// Plazo de la fase de detalles: listar los recursos de un equipo que no
/// contesta puede tardar lo que Windows quiera.
const PLAZO_DETALLES: Duration = Duration::from_secs(6);
const PUERTO_IPP: u16 = 631;
const PUERTO_SMB: u16 = 445;

/// Operaciones de red que necesita el escáner.
pub trait Red: Send + Sync + 'static {
    /// Latencia del eco ICMP, o `None` si no contesta.
    fn ping(&self, ip: Ipv4Addr, espera: Duration) -> Option<u32>;
    /// Vecinos que el sistema ya tiene resueltos.
    fn tabla_arp(&self) -> Vec<(Ipv4Addr, [u8; 6])>;
    /// Consulta ARP dirigida; lenta (unos 3 s) si no hay nadie.
    fn arp(&self, ip: Ipv4Addr) -> Option<[u8; 6]>;
    fn nombre_dns(&self, ip: Ipv4Addr) -> Option<String>;
    fn netbios(&self, ip: Ipv4Addr, espera: Duration) -> Option<netbios::Respuesta>;
    fn puerto_abierto(&self, ip: Ipv4Addr, puerto: u16, espera: Duration) -> bool;
    /// Datos de una impresora por SNMP con esa comunidad y, si no contesta
    /// y `con_ipp`, por IPP.
    fn impresora(&self, ip: Ipv4Addr, comunidad: &str, con_ipp: bool) -> Option<DatosImpresora>;
    /// Recursos compartidos visibles con la sesión actual.
    fn compartidos(&self, ip: Ipv4Addr, administrativos: bool) -> Option<Compartidos>;
    /// Si el equipo acepta SMB 1.
    fn smb1(&self, ip: Ipv4Addr) -> Option<bool>;
}

/// La red de verdad.
pub struct RedReal;

impl Red for RedReal {
    fn ping(&self, ip: Ipv4Addr, espera: Duration) -> Option<u32> {
        crate::sistema::descubrir::ping(ip, espera)
    }

    fn tabla_arp(&self) -> Vec<(Ipv4Addr, [u8; 6])> {
        crate::sistema::descubrir::tabla_arp()
    }

    fn arp(&self, ip: Ipv4Addr) -> Option<[u8; 6]> {
        crate::sistema::descubrir::arp(ip)
    }

    fn nombre_dns(&self, ip: Ipv4Addr) -> Option<String> {
        crate::sistema::descubrir::nombre_dns(ip)
    }

    fn netbios(&self, ip: Ipv4Addr, espera: Duration) -> Option<netbios::Respuesta> {
        netbios::consultar(ip, espera)
    }

    fn puerto_abierto(&self, ip: Ipv4Addr, puerto: u16, espera: Duration) -> bool {
        puertos::abierto(ip, puerto, espera)
    }

    fn impresora(&self, ip: Ipv4Addr, comunidad: &str, con_ipp: bool) -> Option<DatosImpresora> {
        snmp::consultar_impresora(ip, comunidad, ESPERA_SNMP).or_else(|| {
            con_ipp
                .then(|| ipp::consultar_impresora(ip, ESPERA_IPP))
                .flatten()
        })
    }

    fn compartidos(&self, ip: Ipv4Addr, administrativos: bool) -> Option<Compartidos> {
        crate::sistema::descubrir::recursos_compartidos(ip, administrativos)
    }

    fn smb1(&self, ip: Ipv4Addr) -> Option<bool> {
        puertos::smb1(ip, ESPERA_SMB)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fase {
    /// Eco ICMP a todas las direcciones.
    Descubrir,
    /// Consulta ARP a las direcciones sin MAC.
    Arp,
    /// DNS inverso y NetBIOS de los dispositivos encontrados.
    Nombres,
    /// Prueba de puertos TCP.
    Puertos,
    /// Impresoras, recursos compartidos y versión de SMB.
    Detalles,
}

impl Fase {
    pub fn texto(self) -> &'static str {
        match self {
            Self::Descubrir => "buscando dispositivos",
            Self::Arp => "preguntando por ARP",
            Self::Nombres => "averiguando nombres",
            Self::Puertos => "probando puertos",
            Self::Detalles => "consultando impresoras y recursos",
        }
    }
}

/// Avance del escaneo, para enseñarlo mientras dura.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Progreso {
    pub fase: Fase,
    pub hechas: usize,
    pub total: usize,
    /// Dispositivos encontrados hasta el momento.
    pub encontrados: usize,
}

/// Anota una MAC con la que ha respondido el dispositivo.
fn anotar_mac(dispositivo: &mut Dispositivo, mac: [u8; 6]) {
    if oui::mac_de_grupo(mac) {
        return;
    }
    let texto = oui::formatear_mac(mac);
    if dispositivo.mac.is_none() {
        dispositivo.mac = Some(texto.clone());
    }
    if !dispositivo.macs_vistas.contains(&texto) {
        dispositivo.macs_vistas.push(texto);
    }
}

/// Escanea las direcciones del plan.
///
/// - Sin `profundo`, solo se pregunta por ARP a los dispositivos que han
///   contestado al eco y aún no tienen MAC. Con `profundo` se pregunta
///   además a todas las direcciones locales que no han dado señales de
///   vida: encuentra equipos que no contestan a nada más, pero cada
///   dirección vacía cuesta unos tres segundos.
/// - `cancelar` interrumpe el escaneo; se devuelve lo reunido hasta ese
///   momento, marcado como cancelado.
/// - `avisar` recibe el progreso desde el hilo que llama.
pub fn escanear(
    red: &Arc<dyn Red>,
    plan: &Plan,
    opciones: &Opciones,
    profundo: bool,
    cancelar: &Arc<AtomicBool>,
    avisar: &mut dyn FnMut(Progreso),
) -> Escaneo {
    let inicio = Instant::now();
    let hilos = opciones.hilos();
    let cancelado = || cancelar.load(Ordering::Relaxed);
    let mut dispositivos: BTreeMap<Ipv4Addr, Dispositivo> = BTreeMap::new();

    // 1. Eco a todas las direcciones. Además de medir la latencia, obliga
    //    al sistema a resolver por ARP cada dirección que exista.
    let vivos = Arc::new(AtomicUsize::new(0));
    let ecos = {
        let (r, cuenta, espera) = (Arc::clone(red), Arc::clone(&vivos), opciones.tiempo_ping());
        let para_avisar = Arc::clone(&vivos);
        en_paralelo(
            plan.direcciones.clone(),
            hilos,
            None,
            cancelar,
            &mut |hechas, total| {
                avisar(Progreso {
                    fase: Fase::Descubrir,
                    hechas,
                    total,
                    encontrados: para_avisar.load(Ordering::Relaxed),
                });
            },
            Arc::new(move |ip: &Ipv4Addr| {
                let latencia = r.ping(*ip, espera);
                if latencia.is_some() {
                    cuenta.fetch_add(1, Ordering::Relaxed);
                }
                latencia
            }),
        )
    };
    for (ip, latencia) in ecos {
        if let Some(ms) = latencia {
            dispositivos
                .entry(ip)
                .or_insert_with(|| Dispositivo::nuevo(ip))
                .latencia_ms = Some(ms);
        }
    }

    // 2. La tabla ARP del sistema: tiene la MAC de todo lo que ha
    //    contestado al ARP, aunque su firewall descarte el eco.
    let en_el_plan = |ip: &Ipv4Addr| plan.direcciones.binary_search(ip).is_ok();
    for (ip, mac) in red.tabla_arp() {
        if en_el_plan(&ip) && !oui::mac_de_grupo(mac) {
            anotar_mac(
                dispositivos
                    .entry(ip)
                    .or_insert_with(|| Dispositivo::nuevo(ip)),
                mac,
            );
        }
    }
    // El propio equipo no figura en su tabla ARP.
    for (ip, mac) in &plan.propias {
        if !en_el_plan(ip) {
            continue;
        }
        let propio = dispositivos
            .entry(*ip)
            .or_insert_with(|| Dispositivo::nuevo(*ip));
        propio.es_este_equipo = true;
        if let Some(mac) = oui::analizar_mac(mac) {
            anotar_mac(propio, mac);
        }
    }

    // 3. ARP dirigido, solo dentro de las redes a las que se está
    //    conectado directamente (más allá de un router no hay ARP).
    if !cancelado() {
        let pendientes: Vec<Ipv4Addr> = if profundo {
            plan.direcciones
                .iter()
                .filter(|ip| dispositivos.get(ip).is_none_or(|d| d.mac.is_none()))
                .filter(|ip| plan.es_local(**ip))
                .copied()
                .collect()
        } else {
            dispositivos
                .values()
                .filter(|d| d.mac.is_none() && plan.es_local(d.ip))
                .map(|d| d.ip)
                .collect()
        };
        let ya = dispositivos.len();
        let nuevos = Arc::new(AtomicUsize::new(0));
        let respuestas = {
            let (r, cuenta, para_avisar) =
                (Arc::clone(red), Arc::clone(&nuevos), Arc::clone(&nuevos));
            en_paralelo(
                pendientes,
                hilos,
                None,
                cancelar,
                &mut |hechas, total| {
                    avisar(Progreso {
                        fase: Fase::Arp,
                        hechas,
                        total,
                        encontrados: ya + para_avisar.load(Ordering::Relaxed),
                    });
                },
                Arc::new(move |ip: &Ipv4Addr| {
                    let mac = r.arp(*ip);
                    if mac.is_some() {
                        cuenta.fetch_add(1, Ordering::Relaxed);
                    }
                    mac
                }),
            )
        };
        for (ip, mac) in respuestas {
            if let Some(mac) = mac {
                anotar_mac(
                    dispositivos
                        .entry(ip)
                        .or_insert_with(|| Dispositivo::nuevo(ip)),
                    mac,
                );
            }
        }
    }

    // 4. Nombres: DNS inverso y NetBIOS de cada dispositivo.
    if !cancelado() {
        let encontrados = dispositivos.len();
        let r = Arc::clone(red);
        let nombres = en_paralelo(
            dispositivos.keys().copied().collect(),
            hilos,
            Some(PLAZO_NOMBRES),
            cancelar,
            &mut |hechas, total| {
                avisar(Progreso {
                    fase: Fase::Nombres,
                    hechas,
                    total,
                    encontrados,
                });
            },
            Arc::new(move |ip: &Ipv4Addr| (r.nombre_dns(*ip), r.netbios(*ip, ESPERA_NETBIOS))),
        );
        for (ip, (dns, nbt)) in nombres {
            let Some(d) = dispositivos.get_mut(&ip) else {
                continue;
            };
            d.nombre_dns = dns.filter(|n| !n.is_empty());
            if let Some(nbt) = nbt {
                d.nombre_netbios = nbt.nombre;
                d.grupo = nbt.grupo;
                // Si el equipo declara una MAC distinta de la que contesta
                // al ARP, hay dos equipos disputándose la dirección.
                if let Some(mac) = nbt.mac {
                    anotar_mac(d, mac);
                }
            }
        }
    }

    // 5. Puertos TCP. Cada intento es una tarea: los puertos cerrados
    //    contestan al instante y los filtrados agotan una espera corta.
    if !cancelado() {
        let lista = opciones.puertos_ordenados();
        let tareas: Vec<(Ipv4Addr, u16)> = dispositivos
            .keys()
            .flat_map(|ip| lista.iter().map(move |puerto| (*ip, *puerto)))
            .collect();
        let encontrados = dispositivos.len();
        let (r, espera) = (Arc::clone(red), opciones.tiempo_puerto());
        let abiertos = en_paralelo(
            tareas,
            hilos,
            None,
            cancelar,
            &mut |hechas, total| {
                avisar(Progreso {
                    fase: Fase::Puertos,
                    hechas,
                    total,
                    encontrados,
                });
            },
            Arc::new(move |(ip, puerto): &(Ipv4Addr, u16)| r.puerto_abierto(*ip, *puerto, espera)),
        );
        for ((ip, puerto), abierto) in abiertos {
            if abierto && let Some(d) = dispositivos.get_mut(&ip) {
                d.puertos.push(puerto);
            }
        }
        for d in dispositivos.values_mut() {
            d.puertos.sort_unstable();
        }
    }

    let mut dispositivos: Vec<Dispositivo> = dispositivos.into_values().collect();
    for d in &mut dispositivos {
        d.es_puerta_enlace = plan.puertas_enlace.contains(&d.ip);
    }
    clasificar::identificar(&mut dispositivos, &opciones.conocidos);

    // 6. Detalles, solo donde tiene sentido: SNMP o IPP en lo que parece
    //    una impresora, y recursos y versión de SMB en lo que comparte
    //    carpetas. El propio equipo no se pregunta a sí mismo por la red.
    if !cancelado() {
        let tareas: Vec<(Ipv4Addr, bool, bool, bool)> = dispositivos
            .iter()
            .map(|d| {
                let con_ipp = d.tiene_puerto(PUERTO_IPP);
                (
                    d.ip,
                    d.tipo == TipoDispositivo::Impresora || con_ipp,
                    con_ipp,
                    d.tiene_puerto(PUERTO_SMB) && !d.es_este_equipo,
                )
            })
            .filter(|(_, impresora, _, smb)| *impresora || *smb)
            .collect();
        let encontrados = dispositivos.len();
        let r = Arc::clone(red);
        let (comunidad, administrativos) = (
            opciones.comunidad_snmp.clone(),
            opciones.recursos_administrativos,
        );
        let detalles = en_paralelo(
            tareas,
            hilos,
            Some(PLAZO_DETALLES),
            cancelar,
            &mut |hechas, total| {
                avisar(Progreso {
                    fase: Fase::Detalles,
                    hechas,
                    total,
                    encontrados,
                });
            },
            Arc::new(
                move |(ip, impresora, con_ipp, smb): &(Ipv4Addr, bool, bool, bool)| {
                    (
                        impresora
                            .then(|| r.impresora(*ip, &comunidad, *con_ipp))
                            .flatten(),
                        smb.then(|| r.compartidos(*ip, administrativos)).flatten(),
                        smb.then(|| r.smb1(*ip)).flatten(),
                    )
                },
            ),
        );
        for ((ip, ..), (impresora, compartidos, smb1)) in detalles {
            if let Ok(indice) = dispositivos.binary_search_by_key(&ip, |d| d.ip) {
                let d = &mut dispositivos[indice];
                d.impresora = impresora;
                d.compartidos = compartidos;
                d.smb1 = smb1;
            }
        }
        // Lo que haya contestado como impresora, lo es.
        clasificar::identificar(&mut dispositivos, &opciones.conocidos);
    }
    let alertas = clasificar::alertas(&dispositivos, !opciones.conocidos.is_empty());
    Escaneo {
        subredes: plan.subredes.iter().map(ToString::to_string).collect(),
        direcciones: plan.direcciones.len(),
        duracion_ms: u64::try_from(inicio.elapsed().as_millis()).unwrap_or(u64::MAX),
        cancelado: cancelado(),
        profundo,
        dispositivos,
        alertas,
    }
}

#[cfg(test)]
pub(crate) mod pruebas {
    use std::collections::HashMap;
    use std::sync::Mutex;

    use super::super::rangos::planificar;
    use super::super::{Conocido, TipoDispositivo};
    use super::*;
    use crate::types::ConfigRed;

    /// Red simulada: responde lo que se le haya cargado y lleva la cuenta
    /// de lo que se le pregunta.
    #[derive(Default)]
    pub(crate) struct RedSimulada {
        pub ecos: HashMap<Ipv4Addr, u32>,
        pub tabla: Vec<(Ipv4Addr, [u8; 6])>,
        pub arp: HashMap<Ipv4Addr, [u8; 6]>,
        pub dns: HashMap<Ipv4Addr, String>,
        pub netbios: HashMap<Ipv4Addr, netbios::Respuesta>,
        pub abiertos: HashMap<Ipv4Addr, Vec<u16>>,
        pub impresoras: HashMap<Ipv4Addr, DatosImpresora>,
        pub compartidos: HashMap<Ipv4Addr, Compartidos>,
        pub con_smb1: HashMap<Ipv4Addr, bool>,
        /// Comunidades SNMP con las que se ha preguntado, y a quién.
        pub consultas_snmp: Mutex<Vec<(Ipv4Addr, String)>>,
        pub consultas_smb: Mutex<Vec<Ipv4Addr>>,
        pub consultas_arp: Mutex<Vec<Ipv4Addr>>,
        pub pings: AtomicUsize,
        /// Si se indica, se activa al llegar a ese número de pings.
        pub cancelar_tras: Option<(usize, Arc<AtomicBool>)>,
    }

    impl Red for RedSimulada {
        fn ping(&self, ip: Ipv4Addr, _espera: Duration) -> Option<u32> {
            let hechos = self.pings.fetch_add(1, Ordering::SeqCst) + 1;
            if let Some((limite, bandera)) = &self.cancelar_tras
                && hechos >= *limite
            {
                bandera.store(true, Ordering::SeqCst);
            }
            self.ecos.get(&ip).copied()
        }

        fn tabla_arp(&self) -> Vec<(Ipv4Addr, [u8; 6])> {
            self.tabla.clone()
        }

        fn arp(&self, ip: Ipv4Addr) -> Option<[u8; 6]> {
            self.consultas_arp
                .lock()
                .expect("cerrojo de pruebas")
                .push(ip);
            self.arp.get(&ip).copied()
        }

        fn nombre_dns(&self, ip: Ipv4Addr) -> Option<String> {
            self.dns.get(&ip).cloned()
        }

        fn netbios(&self, ip: Ipv4Addr, _espera: Duration) -> Option<netbios::Respuesta> {
            self.netbios.get(&ip).cloned()
        }

        fn puerto_abierto(&self, ip: Ipv4Addr, puerto: u16, _espera: Duration) -> bool {
            self.abiertos.get(&ip).is_some_and(|p| p.contains(&puerto))
        }

        fn impresora(
            &self,
            ip: Ipv4Addr,
            comunidad: &str,
            _con_ipp: bool,
        ) -> Option<DatosImpresora> {
            self.consultas_snmp
                .lock()
                .expect("cerrojo de pruebas")
                .push((ip, comunidad.to_owned()));
            self.impresoras.get(&ip).cloned()
        }

        fn compartidos(&self, ip: Ipv4Addr, administrativos: bool) -> Option<Compartidos> {
            self.consultas_smb
                .lock()
                .expect("cerrojo de pruebas")
                .push(ip);
            let mut compartidos = self.compartidos.get(&ip).cloned()?;
            compartidos
                .recursos
                .retain(|r| administrativos || !r.nombre.ends_with('$'));
            Some(compartidos)
        }

        fn smb1(&self, ip: Ipv4Addr) -> Option<bool> {
            self.con_smb1.get(&ip).copied()
        }
    }

    pub(crate) fn ip(ultimo: u8) -> Ipv4Addr {
        Ipv4Addr::new(192, 168, 1, ultimo)
    }

    pub(crate) const MAC_PROPIA: [u8; 6] = [0x00, 0x02, 0xB3, 0x00, 0x00, 0x21];
    pub(crate) const MAC_ROUTER: [u8; 6] = [0x00, 0x00, 0x0C, 0x00, 0x00, 0x01];
    pub(crate) const MAC_PC: [u8; 6] = [0x00, 0x02, 0xB3, 0x00, 0x00, 0x14];
    pub(crate) const MAC_MOVIL: [u8; 6] = [0xDA, 0xA1, 0x19, 0x00, 0x00, 0x1E];
    pub(crate) const MAC_CALLADO: [u8; 6] = [0x00, 0x80, 0x77, 0x00, 0x00, 0x32];

    /// Plan de una /24 doméstica: este equipo en la .33 y el router en la .1.
    pub(crate) fn plan_de_casa(opciones: &Opciones) -> Plan {
        let adaptador = ConfigRed {
            adaptador: "Intel Wi-Fi".into(),
            mac: oui::formatear_mac(MAC_PROPIA),
            dhcp: Some(true),
            servidor_dhcp: String::new(),
            ips: vec!["192.168.1.33".into()],
            puertas_enlace: vec!["192.168.1.1".into()],
            dns: Vec::new(),
            sufijo_dns: String::new(),
            mascaras: vec!["255.255.255.0".into()],
        };
        planificar(&[adaptador], opciones)
    }

    /// Red con un router, un PC, un móvil que no contesta al eco y un
    /// equipo que solo contesta al ARP dirigido.
    pub(crate) fn red_de_casa() -> RedSimulada {
        RedSimulada {
            ecos: HashMap::from([(ip(1), 2), (ip(20), 1), (ip(33), 0)]),
            tabla: vec![
                (ip(1), MAC_ROUTER),
                (ip(20), MAC_PC),
                (ip(30), MAC_MOVIL),
                // Difusión y otra red: no son dispositivos de esta.
                (ip(255), [0xFF; 6]),
                (Ipv4Addr::new(10, 0, 0, 5), MAC_PC),
            ],
            arp: HashMap::from([(ip(50), MAC_CALLADO)]),
            dns: HashMap::from([(ip(1), "router.lan".to_owned())]),
            netbios: HashMap::from([(
                ip(20),
                netbios::Respuesta {
                    nombre: Some("PUESTO-07".into()),
                    grupo: Some("JOMAR".into()),
                    mac: Some(MAC_PC),
                    servidor_de_ficheros: true,
                },
            )]),
            ..RedSimulada::default()
        }
    }

    pub(crate) fn escanear_con(
        red: RedSimulada,
        opciones: &Opciones,
        profundo: bool,
    ) -> (Escaneo, Arc<RedSimulada>, Vec<Progreso>) {
        let red = Arc::new(red);
        let dinamica: Arc<dyn Red> = Arc::clone(&red) as Arc<dyn Red>;
        let mut avances = Vec::new();
        let escaneo = escanear(
            &dinamica,
            &plan_de_casa(opciones),
            opciones,
            profundo,
            &Arc::new(AtomicBool::new(false)),
            &mut |p| avances.push(p),
        );
        (escaneo, red, avances)
    }

    fn con_ip(escaneo: &Escaneo, ultimo: u8) -> &Dispositivo {
        escaneo
            .dispositivos
            .iter()
            .find(|d| d.ip == ip(ultimo))
            .unwrap_or_else(|| panic!("falta la .{ultimo} en {:?}", escaneo.dispositivos))
    }

    #[test]
    fn el_escaneo_normal_junta_eco_tabla_arp_y_nombres() {
        let (escaneo, red, avances) = escanear_con(red_de_casa(), &Opciones::default(), false);
        assert_eq!(escaneo.subredes, ["192.168.1.0/24"]);
        assert_eq!(escaneo.direcciones, 254);
        assert!(!escaneo.cancelado && !escaneo.profundo);
        // Por orden de dirección; la .50 solo aparecería en modo profundo.
        let ips: Vec<Ipv4Addr> = escaneo.dispositivos.iter().map(|d| d.ip).collect();
        assert_eq!(ips, [ip(1), ip(20), ip(30), ip(33)]);

        let router = con_ip(&escaneo, 1);
        assert!(router.es_puerta_enlace && !router.es_este_equipo);
        assert_eq!(router.tipo, TipoDispositivo::Router);
        assert_eq!(router.latencia_ms, Some(2));
        assert_eq!(router.nombre_dns.as_deref(), Some("router.lan"));
        assert_eq!(router.mac.as_deref(), Some("00:00:0C:00:00:01"));
        assert!(
            router
                .fabricante
                .as_deref()
                .is_some_and(|f| f.contains("Cisco"))
        );

        let pc = con_ip(&escaneo, 20);
        assert_eq!(pc.nombre_netbios.as_deref(), Some("PUESTO-07"));
        assert_eq!(pc.grupo.as_deref(), Some("JOMAR"));
        // La MAC de NetBIOS coincide con la del ARP: una sola.
        assert_eq!(pc.macs_vistas.len(), 1);

        // El móvil no contesta al eco, pero está en la tabla ARP.
        let movil = con_ip(&escaneo, 30);
        assert_eq!(movil.latencia_ms, None);
        assert!(movil.mac_aleatoria);
        assert_eq!(movil.tipo, TipoDispositivo::Movil);

        // El propio equipo, con la MAC de su adaptador.
        let este = con_ip(&escaneo, 33);
        assert!(este.es_este_equipo);
        assert_eq!(este.mac.as_deref(), Some("00:02:B3:00:00:21"));

        // Se ha hecho un eco por dirección y ningún ARP dirigido: todos
        // los que contestaron tenían ya su MAC.
        assert_eq!(red.pings.load(Ordering::SeqCst), 254);
        assert!(red.consultas_arp.lock().expect("cerrojo").is_empty());
        assert!(escaneo.alertas.is_empty());

        // Progreso: la búsqueda llega al total, y luego vienen las demás fases.
        assert!(avances.contains(&Progreso {
            fase: Fase::Descubrir,
            hechas: 254,
            total: 254,
            encontrados: 3,
        }));
        assert!(avances.contains(&Progreso {
            fase: Fase::Nombres,
            hechas: 4,
            total: 4,
            encontrados: 4,
        }));
        // Un intento por dispositivo y puerto de la lista por defecto.
        assert_eq!(
            avances.last(),
            Some(&Progreso {
                fase: Fase::Puertos,
                hechas: 4 * 18,
                total: 4 * 18,
                encontrados: 4,
            })
        );
        // Sin impresoras ni carpetas compartidas no hay fase de detalles.
        assert!(avances.iter().all(|p| p.fase != Fase::Detalles));
        assert!(red.consultas_snmp.lock().expect("cerrojo").is_empty());
    }

    /// La red de casa con un servidor, una impresora y puertos abiertos.
    fn red_de_oficina() -> RedSimulada {
        use super::super::{Consumible, Recurso};

        let mut red = red_de_casa();
        // El PC comparte carpetas y acepta SMB 1.
        red.abiertos.insert(ip(20), vec![135, 139, 445, 3389]);
        red.compartidos.insert(
            ip(20),
            Compartidos {
                acceso: true,
                recursos: vec![
                    Recurso {
                        nombre: "Datos".into(),
                        comentario: "Carpeta común".into(),
                    },
                    Recurso {
                        nombre: "C$".into(),
                        comentario: "Recurso predeterminado".into(),
                    },
                ],
            },
        );
        red.con_smb1.insert(ip(20), true);
        // Una impresora con el tóner casi agotado.
        red.ecos.insert(ip(50), 3);
        red.tabla.push((ip(50), MAC_CALLADO));
        red.abiertos.insert(ip(50), vec![80, 631, 9100]);
        red.impresoras.insert(
            ip(50),
            DatosImpresora {
                origen: "SNMP".into(),
                descripcion: "Brother NC-8300h".into(),
                nombre: "BRN001122334455".into(),
                modelo: "Brother HL-L2350DW".into(),
                serie: "E78098K1N123456".into(),
                consumibles: vec![Consumible {
                    descripcion: "Black Toner Cartridge".into(),
                    nivel_pct: Some(7),
                }],
            },
        );
        // Un equipo con el 445 abierto que no deja listar sus recursos.
        red.ecos.insert(ip(60), 1);
        red.tabla.push((ip(60), [0x00, 0x11, 0x32, 0, 0, 0x3C]));
        red.abiertos.insert(ip(60), vec![22, 445]);
        red.compartidos.insert(
            ip(60),
            Compartidos {
                acceso: false,
                recursos: Vec::new(),
            },
        );
        red.con_smb1.insert(ip(60), false);
        // El propio equipo también tiene puertos abiertos.
        red.abiertos.insert(ip(33), vec![135, 445, 3389]);
        red
    }

    #[test]
    fn puertos_impresoras_recursos_y_exposicion() {
        let (escaneo, red, avances) = escanear_con(red_de_oficina(), &Opciones::default(), false);
        let pc = con_ip(&escaneo, 20);
        assert_eq!(pc.puertos, [135, 139, 445, 3389]);
        assert_eq!(pc.tipo, TipoDispositivo::PcWindows);
        assert_eq!(pc.smb1, Some(true));
        // Los administrativos no se listan si no se pide.
        let recursos: Vec<&str> = pc
            .compartidos
            .as_ref()
            .expect("recursos")
            .recursos
            .iter()
            .map(|r| r.nombre.as_str())
            .collect();
        assert_eq!(recursos, ["Datos"]);

        let impresora = con_ip(&escaneo, 50);
        assert_eq!(impresora.tipo, TipoDispositivo::Impresora);
        assert_eq!(impresora.puertos, [80, 631, 9100]);
        assert_eq!(
            impresora.impresora.as_ref().map(|i| i.modelo.as_str()),
            Some("Brother HL-L2350DW")
        );
        assert_eq!(impresora.nombre(), Some("BRN001122334455"));

        let nas = con_ip(&escaneo, 60);
        assert_eq!(nas.tipo, TipoDispositivo::Nas);
        assert_eq!(nas.compartidos.as_ref().map(|c| c.acceso), Some(false));

        // SNMP solo a la impresora y solo con la comunidad configurada.
        assert_eq!(
            *red.consultas_snmp.lock().expect("cerrojo"),
            [(ip(50), "public".to_owned())]
        );
        // Recursos compartidos: a quien tiene el 445, menos a uno mismo.
        let mut smb = red.consultas_smb.lock().expect("cerrojo").clone();
        smb.sort();
        assert_eq!(smb, [ip(20), ip(60)]);
        let este = con_ip(&escaneo, 33);
        assert_eq!((este.compartidos.clone(), este.smb1), (None, None));
        assert!(
            avances
                .iter()
                .any(|p| p.fase == Fase::Detalles && p.hechas == 3)
        );

        let textos: Vec<&str> = escaneo.alertas.iter().map(|a| a.texto.as_str()).collect();
        assert_eq!(
            textos,
            [
                "SMB 1 activado (protocolo obsoleto e inseguro) en: 192.168.1.20 (PUESTO-07)",
                "Escritorio remoto (RDP, 3389) accesible desde la red en: 192.168.1.20 (PUESTO-07)",
                "Carpetas compartidas (SMB, 445) accesible desde la red en: 192.168.1.20 (PUESTO-07), 192.168.1.60",
                "Impresora 192.168.1.50 (BRN001122334455): Black Toner Cartridge al 7 %",
            ]
        );
    }

    #[test]
    fn la_comunidad_y_los_puertos_salen_de_la_configuracion() {
        let opciones = Opciones {
            comunidad_snmp: "jomar-lectura".into(),
            puertos: vec![9100, 445],
            recursos_administrativos: true,
            ..Opciones::default()
        };
        let (escaneo, red, _) = escanear_con(red_de_oficina(), &opciones, false);
        // Solo se prueban los puertos pedidos.
        assert_eq!(con_ip(&escaneo, 20).puertos, [445]);
        assert_eq!(con_ip(&escaneo, 50).puertos, [9100]);
        assert_eq!(
            *red.consultas_snmp.lock().expect("cerrojo"),
            [(ip(50), "jomar-lectura".to_owned())]
        );
        // Con la opción, los administrativos sí aparecen.
        let recursos = &con_ip(&escaneo, 20)
            .compartidos
            .as_ref()
            .expect("recursos")
            .recursos;
        assert_eq!(recursos.len(), 2);
    }

    #[test]
    fn el_arp_normal_solo_pregunta_a_los_que_contestaron_sin_mac() {
        let mut red = red_de_casa();
        // Contesta al eco pero no está en la tabla ARP.
        red.ecos.insert(ip(40), 5);
        red.arp.insert(ip(40), MAC_CALLADO);
        let (escaneo, red, _) = escanear_con(red, &Opciones::default(), false);
        assert_eq!(*red.consultas_arp.lock().expect("cerrojo"), [ip(40)]);
        assert_eq!(
            con_ip(&escaneo, 40).mac.as_deref(),
            Some("00:80:77:00:00:32")
        );
    }

    #[test]
    fn el_modo_profundo_pregunta_por_arp_a_las_direcciones_calladas() {
        let (escaneo, red, avances) = escanear_con(red_de_casa(), &Opciones::default(), true);
        assert!(escaneo.profundo);
        let callado = con_ip(&escaneo, 50);
        assert_eq!(callado.mac.as_deref(), Some("00:80:77:00:00:32"));
        assert_eq!(callado.latencia_ms, None);
        // Se pregunta a todas menos a las cuatro que ya tenían MAC.
        let consultas = red.consultas_arp.lock().expect("cerrojo");
        assert_eq!(consultas.len(), 250);
        for conocida in [1, 20, 30, 33] {
            assert!(!consultas.contains(&ip(conocida)), ".{conocida}");
        }
        assert!(
            avances
                .iter()
                .any(|p| p.fase == Fase::Arp && p.hechas == 250)
        );
    }

    #[test]
    fn dos_mac_para_una_ip_generan_la_alerta_de_conflicto() {
        let mut red = red_de_casa();
        // El equipo de la .20 declara por NetBIOS otra MAC.
        red.netbios.get_mut(&ip(20)).expect("PC").mac = Some(MAC_CALLADO);
        let (escaneo, _, _) = escanear_con(red, &Opciones::default(), false);
        assert_eq!(
            con_ip(&escaneo, 20).macs_vistas,
            ["00:02:B3:00:00:14", "00:80:77:00:00:32"]
        );
        assert_eq!(escaneo.alertas.len(), 1);
        assert!(
            escaneo.alertas[0]
                .texto
                .starts_with("Posible conflicto de direcciones: 192.168.1.20"),
            "{}",
            escaneo.alertas[0].texto
        );
    }

    #[test]
    fn conocidos_y_exclusiones_de_la_configuracion() {
        let opciones = Opciones {
            excluir: vec!["192.168.1.30".into()],
            conocidos: vec![Conocido {
                mac: "00-02-B3-00-00-14".into(),
                nombre: "Recepción".into(),
                ubicacion: "Planta baja".into(),
            }],
            ..Opciones::default()
        };
        let (escaneo, red, _) = escanear_con(red_de_casa(), &opciones, false);
        // La dirección excluida ni se prueba ni se toma de la tabla ARP.
        assert_eq!(red.pings.load(Ordering::SeqCst), 253);
        assert!(escaneo.dispositivos.iter().all(|d| d.ip != ip(30)));
        assert_eq!(con_ip(&escaneo, 20).nombre(), Some("Recepción"));
        // Con lista de conocidos, el router (no dado de alta) se señala.
        assert_eq!(escaneo.alertas.len(), 1);
        assert!(
            escaneo.alertas[0]
                .texto
                .starts_with("1 dispositivo(s) no están en la lista de conocidos: 192.168.1.1"),
            "{}",
            escaneo.alertas[0].texto
        );
    }

    #[test]
    fn la_cancelacion_devuelve_lo_reunido_y_lo_marca() {
        let cancelar = Arc::new(AtomicBool::new(false));
        let mut red = red_de_casa();
        red.cancelar_tras = Some((20, Arc::clone(&cancelar)));
        let red = Arc::new(red);
        let dinamica: Arc<dyn Red> = Arc::clone(&red) as Arc<dyn Red>;
        let opciones = Opciones {
            paralelismo: 4,
            ..Opciones::default()
        };
        let escaneo = escanear(
            &dinamica,
            &plan_de_casa(&opciones),
            &opciones,
            true,
            &cancelar,
            &mut |_| {},
        );
        assert!(escaneo.cancelado);
        // Se paró a los pocos ecos, y no siguió con el ARP ni los nombres.
        assert!(red.pings.load(Ordering::SeqCst) < 60);
        assert!(red.consultas_arp.lock().expect("cerrojo").is_empty());
        assert!(
            escaneo
                .dispositivos
                .iter()
                .all(|d| d.nombre_netbios.is_none())
        );
    }

    /// Escaneo de la red a la que esté conectado el equipo. No se ejecuta
    /// con los demás tests: envía tráfico de verdad, así que solo debe
    /// lanzarse a mano y en una red propia.
    ///
    /// `cargo test -p jomar-core escaneo_real -- --ignored --nocapture`
    #[cfg(windows)]
    #[test]
    #[ignore = "escanea la red local de verdad"]
    fn escaneo_real_de_la_red_local() {
        let adaptadores = crate::sistema::config_red().expect("configuración IP");
        let opciones = Opciones::default();
        let plan = planificar(&adaptadores, &opciones);
        println!(
            "subredes: {:?}; direcciones: {}; omitidos: {:?}",
            plan.subredes
                .iter()
                .map(ToString::to_string)
                .collect::<Vec<_>>(),
            plan.total,
            plan.omitidos
        );
        assert!(
            !plan.supera(opciones.limite_direcciones),
            "red demasiado grande para la prueba"
        );
        let red: Arc<dyn Red> = Arc::new(RedReal);
        let profundo = std::env::var_os("JOMAR_ESCANEO_PROFUNDO").is_some();
        let mut ultima = None;
        let escaneo = escanear(
            &red,
            &plan,
            &opciones,
            profundo,
            &Arc::new(AtomicBool::new(false)),
            &mut |p| {
                if ultima != Some(p.fase) {
                    ultima = Some(p.fase);
                    println!("fase: {}", p.fase.texto());
                }
            },
        );
        println!(
            "{} dispositivos en {} ms (profundo: {profundo})",
            escaneo.dispositivos.len(),
            escaneo.duracion_ms
        );
        for d in &escaneo.dispositivos {
            println!(
                "{:<15} {:<17} {:>4} ms  {:<22} {:<28} {:?} puertos {:?}{}{}",
                d.ip.to_string(),
                d.mac.as_deref().unwrap_or("-"),
                d.latencia_ms.map_or("-".into(), |ms| ms.to_string()),
                d.tipo.texto(),
                d.fabricante
                    .as_deref()
                    .map(|f| f.chars().take(28).collect::<String>())
                    .unwrap_or_else(|| if d.mac_aleatoria {
                        "MAC aleatoria".into()
                    } else {
                        "-".into()
                    }),
                d.nombre(),
                d.puertos,
                if d.es_este_equipo {
                    " [este equipo]"
                } else {
                    ""
                },
                if d.es_puerta_enlace {
                    " [puerta de enlace]"
                } else {
                    ""
                },
            );
        }
        for alerta in &escaneo.alertas {
            println!("ALERTA {:?}: {}", alerta.gravedad, alerta.texto);
        }
        assert!(escaneo.dispositivos.iter().any(|d| d.es_este_equipo));
    }
}
