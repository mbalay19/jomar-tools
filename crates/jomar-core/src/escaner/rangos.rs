//! Qué direcciones se escanean: las subredes de los adaptadores con puerta
//! de enlace, más las que añada la configuración y menos las excluidas.

use std::fmt;
use std::net::Ipv4Addr;
use std::str::FromStr;

use super::{LIMITE_ABSOLUTO, Opciones};
use crate::types::ConfigRed;

/// Palabras que delatan a un adaptador virtual o de VPN en su descripción.
const VIRTUALES: [&str; 22] = [
    "hyper-v",
    "wsl",
    "virtual",
    "vmware",
    "virtualbox",
    "wireguard",
    "wintun",
    "openvpn",
    "tap-windows",
    "tap adapter",
    "tunnel",
    "vpn",
    "tailscale",
    "zerotier",
    "loopback",
    "bluetooth",
    "fortinet",
    "anyconnect",
    "docker",
    "npcap",
    "teredo",
    "isatap",
];

/// Subred IPv4 en notación `red/prefijo`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Subred {
    red: u32,
    prefijo: u8,
}

fn mascara(prefijo: u8) -> u32 {
    match prefijo {
        0 => 0,
        p => u32::MAX << (32 - u32::from(p.min(32))),
    }
}

impl Subred {
    /// Subred a la que pertenece `ip` con ese prefijo.
    pub fn nueva(ip: Ipv4Addr, prefijo: u8) -> Option<Self> {
        (prefijo <= 32).then(|| Self {
            red: u32::from(ip) & mascara(prefijo),
            prefijo,
        })
    }

    /// Subred de una dirección y su máscara en notación de puntos. `None`
    /// si la máscara no es válida (bits a uno no contiguos).
    pub fn de_mascara(ip: Ipv4Addr, mascara_texto: &str) -> Option<Self> {
        let bits = u32::from(mascara_texto.trim().parse::<Ipv4Addr>().ok()?);
        let prefijo = bits.leading_ones() as u8;
        (bits == mascara(prefijo)).then(|| Self::nueva(ip, prefijo))?
    }

    pub fn red(&self) -> Ipv4Addr {
        Ipv4Addr::from(self.red)
    }

    pub fn prefijo(&self) -> u8 {
        self.prefijo
    }

    pub fn contiene(&self, ip: Ipv4Addr) -> bool {
        u32::from(ip) & mascara(self.prefijo) == self.red
    }

    /// Primera y última dirección de equipo. En una subred normal no
    /// cuentan la de red ni la de difusión; las /31 y /32 no las tienen.
    fn extremos(&self) -> (u32, u32) {
        let ultima = self.red | !mascara(self.prefijo);
        if self.prefijo >= 31 {
            (self.red, ultima)
        } else {
            (self.red + 1, ultima - 1)
        }
    }

    /// Número de direcciones de equipo.
    pub fn equipos(&self) -> u64 {
        let (primera, ultima) = self.extremos();
        u64::from(ultima - primera) + 1
    }

    /// Direcciones de equipo, de menor a mayor.
    pub fn direcciones(&self) -> impl Iterator<Item = Ipv4Addr> + use<> {
        let (primera, ultima) = self.extremos();
        (primera..=ultima).map(Ipv4Addr::from)
    }
}

impl fmt::Display for Subred {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}/{}", self.red(), self.prefijo)
    }
}

impl FromStr for Subred {
    type Err = ();

    /// Acepta `a.b.c.d/n` y también una dirección suelta (que es una /32).
    fn from_str(texto: &str) -> Result<Self, ()> {
        let texto = texto.trim();
        let (ip, prefijo) = match texto.split_once('/') {
            Some((ip, prefijo)) => (ip, prefijo.trim().parse::<u8>().map_err(|_| ())?),
            None => (texto, 32),
        };
        let ip = ip.trim().parse::<Ipv4Addr>().map_err(|_| ())?;
        Self::nueva(ip, prefijo).ok_or(())
    }
}

/// `true` si la descripción del adaptador es la de uno virtual o de VPN:
/// sus redes no son la red local de la oficina.
pub fn adaptador_virtual(descripcion: &str) -> bool {
    let descripcion = descripcion.to_lowercase();
    VIRTUALES
        .iter()
        .any(|palabra| descripcion.contains(palabra))
}

/// Lo que se va a escanear, y lo que se ha dejado fuera y por qué.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Plan {
    pub subredes: Vec<Subred>,
    /// Direcciones que probar, ordenadas y sin repetir. Vacía si el total
    /// supera el tope absoluto.
    pub direcciones: Vec<Ipv4Addr>,
    /// Direcciones del propio equipo dentro de esas subredes, con su MAC.
    pub propias: Vec<(Ipv4Addr, String)>,
    pub puertas_enlace: Vec<Ipv4Addr>,
    /// Adaptadores no escaneados por ser virtuales o de VPN.
    pub omitidos: Vec<String>,
    /// Entradas de la configuración que no se entienden.
    pub avisos: Vec<String>,
    /// Direcciones que resultarían, aunque no se hayan generado.
    pub total: u64,
}

impl Plan {
    pub fn vacio(&self) -> bool {
        self.total == 0
    }

    /// Hay tantas direcciones que el escaneo necesita una confirmación más.
    pub fn supera(&self, limite: usize) -> bool {
        self.total > limite as u64
    }

    /// `true` si la dirección está en una red a la que este equipo se
    /// conecta directamente: solo ahí tiene sentido el ARP.
    pub fn es_local(&self, ip: Ipv4Addr) -> bool {
        self.subredes.iter().any(|subred| {
            subred.contiene(ip)
                && self
                    .propias
                    .iter()
                    .any(|(propia, _)| subred.contiene(*propia))
        })
    }

    /// Hay más direcciones de las que se escanean en ningún caso.
    pub fn inabarcable(&self) -> bool {
        self.total > LIMITE_ABSOLUTO as u64
    }
}

/// Decide qué se escanea a partir de la configuración IP de los
/// adaptadores y de las opciones.
pub fn planificar(adaptadores: &[ConfigRed], opciones: &Opciones) -> Plan {
    let mut plan = Plan::default();
    let añadir = |subredes: &mut Vec<Subred>, subred: Subred| {
        // Una subred contenida en otra ya planificada no aporta nada.
        if !subredes
            .iter()
            .any(|otra| otra.prefijo <= subred.prefijo && otra.contiene(subred.red()))
        {
            subredes
                .retain(|otra| !(subred.prefijo <= otra.prefijo && subred.contiene(otra.red())));
            subredes.push(subred);
        }
    };

    for adaptador in adaptadores {
        let subredes_del_adaptador: Vec<(Ipv4Addr, Subred)> = adaptador
            .ips
            .iter()
            .enumerate()
            .filter_map(|(indice, ip)| {
                let ip = ip.parse::<Ipv4Addr>().ok()?;
                let subred = Subred::de_mascara(ip, adaptador.mascaras.get(indice)?)?;
                // Las direcciones automáticas (169.254) indican que no hay red.
                (!ip.is_link_local() && !ip.is_loopback()).then_some((ip, subred))
            })
            .collect();
        if subredes_del_adaptador.is_empty() {
            continue;
        }
        // Los virtuales y las VPN solo entran si se pide. Los demás, solo
        // si tienen puerta de enlace: sin ella no es la red de la oficina,
        // sino un cable a un equipo aislado.
        let incluir = if adaptador_virtual(&adaptador.adaptador) {
            if !opciones.incluir_virtuales {
                plan.omitidos.push(adaptador.adaptador.clone());
            }
            opciones.incluir_virtuales
        } else {
            !adaptador.puertas_enlace.is_empty()
        };
        if !incluir {
            continue;
        }
        for (ip, subred) in subredes_del_adaptador {
            añadir(&mut plan.subredes, subred);
            plan.propias.push((ip, adaptador.mac.clone()));
        }
        plan.puertas_enlace.extend(
            adaptador
                .puertas_enlace
                .iter()
                .filter_map(|p| p.parse::<Ipv4Addr>().ok()),
        );
    }

    for texto in &opciones.subredes_extra {
        match texto.parse::<Subred>() {
            Ok(subred) => añadir(&mut plan.subredes, subred),
            Err(()) => plan
                .avisos
                .push(format!("subred extra no válida: «{texto}»")),
        }
    }
    let excluidas: Vec<Subred> = opciones
        .excluir
        .iter()
        .filter_map(|texto| match texto.parse::<Subred>() {
            Ok(subred) => Some(subred),
            Err(()) => {
                plan.avisos.push(format!("exclusión no válida: «{texto}»"));
                None
            }
        })
        .collect();

    plan.subredes.sort_by_key(|s| (s.red, s.prefijo));
    plan.puertas_enlace.sort();
    plan.puertas_enlace.dedup();
    plan.propias.sort();
    plan.propias.dedup();
    plan.propias
        .retain(|(ip, _)| plan.subredes.iter().any(|s| s.contiene(*ip)));

    // Antes de generar nada se cuenta: una /8 son 16 millones de direcciones.
    let bruto: u64 = plan.subredes.iter().map(Subred::equipos).sum();
    if bruto > LIMITE_ABSOLUTO as u64 {
        plan.total = bruto;
        return plan;
    }
    plan.direcciones = plan
        .subredes
        .iter()
        .flat_map(Subred::direcciones)
        .filter(|ip| !excluidas.iter().any(|excluida| excluida.contiene(*ip)))
        .collect();
    plan.direcciones.sort();
    plan.direcciones.dedup();
    plan.total = plan.direcciones.len() as u64;
    plan
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ip(texto: &str) -> Ipv4Addr {
        texto.parse().expect("IP de prueba")
    }

    fn subred(texto: &str) -> Subred {
        texto.parse().expect("subred de prueba")
    }

    fn adaptador(nombre: &str, direccion: &str, mascara: &str, puerta: Option<&str>) -> ConfigRed {
        ConfigRed {
            adaptador: nombre.into(),
            mac: "A8:41:F4:09:81:3E".into(),
            dhcp: Some(true),
            servidor_dhcp: String::new(),
            ips: vec![direccion.into(), "fe80::1".into()],
            puertas_enlace: puerta.map(|p| vec![p.to_owned()]).unwrap_or_default(),
            dns: Vec::new(),
            sufijo_dns: String::new(),
            mascaras: vec![mascara.into(), "64".into()],
        }
    }

    #[test]
    fn subred_de_una_direccion_y_su_mascara() {
        let s = Subred::de_mascara(ip("192.168.1.33"), "255.255.255.0").expect("válida");
        assert_eq!(s.to_string(), "192.168.1.0/24");
        assert_eq!(s.equipos(), 254);
        let direcciones: Vec<Ipv4Addr> = s.direcciones().collect();
        assert_eq!(direcciones.first(), Some(&ip("192.168.1.1")));
        assert_eq!(direcciones.last(), Some(&ip("192.168.1.254")));
        assert!(s.contiene(ip("192.168.1.200")) && !s.contiene(ip("192.168.2.1")));

        assert_eq!(
            Subred::de_mascara(ip("10.20.30.40"), "255.255.252.0").map(|s| s.to_string()),
            Some("10.20.28.0/22".into())
        );
        assert_eq!(subred("10.20.28.0/22").equipos(), 1022);
        assert_eq!(subred("172.16.0.0/16").equipos(), 65_534);
        // Máscaras imposibles o ilegibles.
        for mala in ["255.0.255.0", "255.255.255.1", "64", "", "ñ"] {
            assert_eq!(Subred::de_mascara(ip("10.0.0.1"), mala), None, "{mala:?}");
        }
    }

    #[test]
    fn subredes_diminutas_y_enormes() {
        // Sin direcciones de red ni de difusión que descontar.
        assert_eq!(
            subred("192.168.1.7").direcciones().collect::<Vec<_>>(),
            [ip("192.168.1.7")]
        );
        assert_eq!(subred("192.168.1.6/31").equipos(), 2);
        assert_eq!(
            subred("192.168.1.4/30").direcciones().collect::<Vec<_>>(),
            [ip("192.168.1.5"), ip("192.168.1.6")]
        );
        assert_eq!(subred("10.0.0.0/8").equipos(), 16_777_214);
        assert_eq!(subred("0.0.0.0/0").equipos(), u64::from(u32::MAX) - 1);
        // La dirección se normaliza a la de red.
        assert_eq!(subred(" 192.168.1.77/24 ").to_string(), "192.168.1.0/24");
        for mala in ["192.168.1.0/33", "192.168.1/24", "hola", "", "1.2.3.4/x"] {
            assert!(mala.parse::<Subred>().is_err(), "{mala:?}");
        }
    }

    #[test]
    fn adaptadores_virtuales_y_de_vpn() {
        for nombre in [
            "Hyper-V Virtual Ethernet Adapter",
            "vEthernet (WSL (Hyper-V firewall))",
            "WireGuard Tunnel",
            "TAP-Windows Adapter V9",
            "OpenVPN Data Channel Offload",
            "VMware Virtual Ethernet Adapter for VMnet8",
            "VirtualBox Host-Only Ethernet Adapter",
            "Tailscale Tunnel",
            "Bluetooth Device (Personal Area Network)",
        ] {
            assert!(adaptador_virtual(nombre), "{nombre}");
        }
        for nombre in [
            "Intel(R) Ethernet Connection I219-V",
            "MediaTek Wi-Fi 6E MT7902 Wireless LAN Card",
            "Realtek PCIe GbE Family Controller",
        ] {
            assert!(!adaptador_virtual(nombre), "{nombre}");
        }
    }

    #[test]
    fn el_plan_toma_la_red_del_adaptador_con_puerta_de_enlace() {
        let adaptadores = [
            adaptador(
                "Intel Wi-Fi",
                "192.168.1.33",
                "255.255.255.0",
                Some("192.168.1.1"),
            ),
            adaptador("WireGuard Tunnel", "10.50.50.3", "255.255.255.0", None),
            adaptador("vEthernet (WSL)", "172.30.160.1", "255.255.240.0", None),
            adaptador(
                "Hyper-V Virtual Ethernet Adapter",
                "172.20.0.1",
                "255.255.0.0",
                Some("172.20.0.254"),
            ),
        ];
        let plan = planificar(&adaptadores, &Opciones::default());
        assert_eq!(plan.subredes, [subred("192.168.1.0/24")]);
        assert_eq!(plan.total, 254);
        assert_eq!(plan.direcciones.len(), 254);
        assert_eq!(
            plan.propias,
            [(ip("192.168.1.33"), "A8:41:F4:09:81:3E".to_owned())]
        );
        assert_eq!(plan.puertas_enlace, [ip("192.168.1.1")]);
        // Los virtuales quedan anotados como omitidos; el túnel sin puerta
        // de enlace también lo es.
        assert_eq!(
            plan.omitidos,
            [
                "WireGuard Tunnel",
                "vEthernet (WSL)",
                "Hyper-V Virtual Ethernet Adapter"
            ]
        );
        assert!(!plan.supera(1024) && !plan.inabarcable() && !plan.vacio());
        assert!(plan.es_local(ip("192.168.1.200")) && !plan.es_local(ip("10.50.50.9")));
    }

    #[test]
    fn con_la_opcion_se_incluyen_las_redes_virtuales() {
        let adaptadores = [
            adaptador(
                "Intel Wi-Fi",
                "192.168.1.33",
                "255.255.255.0",
                Some("192.168.1.1"),
            ),
            adaptador("WireGuard Tunnel", "10.50.50.3", "255.255.255.0", None),
        ];
        let opciones = Opciones {
            incluir_virtuales: true,
            ..Opciones::default()
        };
        let plan = planificar(&adaptadores, &opciones);
        assert_eq!(
            plan.subredes,
            [subred("10.50.50.0/24"), subred("192.168.1.0/24")]
        );
        assert_eq!(plan.total, 508);
        // Un adaptador físico sin puerta de enlace (cable a un equipo
        // aislado) no se escanea ni con la opción.
        let aislado = [adaptador(
            "Realtek GbE",
            "192.168.50.2",
            "255.255.255.0",
            None,
        )];
        assert!(planificar(&aislado, &opciones).vacio());
    }

    #[test]
    fn subredes_extra_exclusiones_y_entradas_no_validas() {
        let adaptadores = [adaptador(
            "Intel Ethernet",
            "192.168.1.33",
            "255.255.255.0",
            Some("192.168.1.1"),
        )];
        let opciones = Opciones {
            subredes_extra: vec![
                "10.0.5.0/29".into(),
                "192.168.1.128/25".into(),
                "nada".into(),
            ],
            excluir: vec![
                "192.168.1.200".into(),
                "192.168.1.0/26".into(),
                "x/y".into(),
            ],
            ..Opciones::default()
        };
        let plan = planificar(&adaptadores, &opciones);
        // La /25 ya estaba dentro de la /24 del adaptador.
        assert_eq!(
            plan.subredes,
            [subred("10.0.5.0/29"), subred("192.168.1.0/24")]
        );
        // 6 de la /29, más 254 menos las 63 de la /26 excluida y la suelta.
        assert_eq!(plan.total, 6 + 254 - 63 - 1);
        assert!(!plan.direcciones.contains(&ip("192.168.1.200")));
        assert!(!plan.direcciones.contains(&ip("192.168.1.10")));
        assert!(plan.direcciones.contains(&ip("192.168.1.64")));
        assert!(plan.direcciones.contains(&ip("10.0.5.6")));
        // La subred extra queda al otro lado de un router: no es local.
        assert!(!plan.es_local(ip("10.0.5.6")) && plan.es_local(ip("192.168.1.64")));
        assert_eq!(
            plan.avisos,
            [
                "subred extra no válida: «nada»",
                "exclusión no válida: «x/y»"
            ]
        );
        // Ordenadas y sin repetir.
        assert!(plan.direcciones.windows(2).all(|par| par[0] < par[1]));
    }

    #[test]
    fn limites_de_direcciones() {
        let grande = [adaptador(
            "Intel Ethernet",
            "10.20.1.5",
            "255.255.248.0",
            Some("10.20.0.1"),
        )];
        let plan = planificar(&grande, &Opciones::default());
        assert_eq!(plan.total, 2046);
        // Supera el límite por defecto: hará falta otra confirmación.
        assert!(plan.supera(1024) && !plan.inabarcable());
        assert_eq!(plan.direcciones.len(), 2046);

        let enorme = [adaptador(
            "Intel Ethernet",
            "10.0.0.5",
            "255.0.0.0",
            Some("10.0.0.1"),
        )];
        let plan = planificar(&enorme, &Opciones::default());
        // Ni se generan las direcciones: no se escanea en ningún caso.
        assert!(plan.inabarcable());
        assert_eq!(plan.total, 16_777_214);
        assert!(plan.direcciones.is_empty());

        // Sin red: direcciones automáticas o ningún adaptador.
        let sin_red = [adaptador(
            "Intel Wi-Fi",
            "169.254.10.20",
            "255.255.0.0",
            Some("169.254.0.1"),
        )];
        assert!(planificar(&sin_red, &Opciones::default()).vacio());
        assert!(planificar(&[], &Opciones::default()).vacio());
    }
}
