//! Escáner de la red local: inventario de los dispositivos de la subred.
//!
//! Es de **solo lectura**. No hay en este módulo ninguna función que
//! escriba en un dispositivo, que pruebe credenciales (las únicas que se
//! usan son las de la sesión actual de Windows, de forma implícita, al
//! listar recursos compartidos), que pruebe comunidades SNMP distintas de
//! la configurada ni que busque vulnerabilidades. Solo debe usarse en redes
//! propias o con autorización.
//!
//! - [`rangos`]: qué direcciones se escanean.
//! - [`oui`]: fabricante a partir de la MAC.
//! - [`motor`]: el escaneo en sí, sobre una red real o simulada.
//! - [`netbios`]: nombre y grupo de cada equipo.
//! - [`puertos`]: puertos TCP abiertos y detección de SMB 1.
//! - [`snmp`] e [`ipp`]: datos y consumibles de las impresoras.
//! - [`clasificar`]: tipo de cada dispositivo, conocidos y alertas.

pub mod clasificar;
pub mod ipp;
pub mod motor;
pub mod netbios;
pub mod oui;
pub mod paralelo;
pub mod puertos;
pub mod rangos;
pub mod snmp;

use std::net::Ipv4Addr;

use serde::{Deserialize, Serialize};

use crate::alerts::Alerta;

/// Puertos TCP que se prueban si la configuración no dice otra cosa.
pub const PUERTOS_POR_DEFECTO: [u16; 18] = [
    22, 80, 135, 139, 443, 445, 515, 554, 631, 1433, 3389, 5985, 7045, 7046, 7047, 7048, 8080, 9100,
];

/// Direcciones a partir de las cuales el escaneo pide una confirmación más.
pub const LIMITE_POR_DEFECTO: usize = 1024;
/// Tope que no se supera ni con confirmación: más allá, un escaneo desde
/// un portátil deja de ser un inventario de la red local.
pub const LIMITE_ABSOLUTO: usize = 65_536;

/// Dispositivo que el responsable de la red ha dado de alta en la
/// configuración.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Conocido {
    /// MAC en cualquier notación habitual.
    pub mac: String,
    pub nombre: String,
    #[serde(default)]
    pub ubicacion: String,
}

/// Opciones del escáner (sección `[escaner]` de la configuración).
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct Opciones {
    /// Subredes que escanear además de las de los adaptadores (`a.b.c.d/n`).
    pub subredes_extra: Vec<String>,
    /// Direcciones o subredes que no se tocan.
    pub excluir: Vec<String>,
    /// Escanear también las redes de adaptadores virtuales y VPN.
    pub incluir_virtuales: bool,
    pub puertos: Vec<u16>,
    pub tiempo_ping_ms: u64,
    pub tiempo_puerto_ms: u64,
    /// Comunidad SNMP de solo lectura. Es la única que se prueba.
    pub comunidad_snmp: String,
    /// Listar también los recursos administrativos (los acabados en `$`).
    pub recursos_administrativos: bool,
    /// Direcciones a partir de las cuales se pide una confirmación más.
    pub limite_direcciones: usize,
    /// Operaciones de red simultáneas.
    pub paralelismo: usize,
    pub conocidos: Vec<Conocido>,
}

impl Default for Opciones {
    fn default() -> Self {
        Self {
            subredes_extra: Vec::new(),
            excluir: Vec::new(),
            incluir_virtuales: false,
            puertos: PUERTOS_POR_DEFECTO.to_vec(),
            tiempo_ping_ms: 700,
            tiempo_puerto_ms: 300,
            comunidad_snmp: "public".to_owned(),
            recursos_administrativos: false,
            limite_direcciones: LIMITE_POR_DEFECTO,
            paralelismo: 64,
            conocidos: Vec::new(),
        }
    }
}

impl Opciones {
    /// Paralelismo acotado: ni secuencial ni una avalancha.
    pub fn hilos(&self) -> usize {
        self.paralelismo.clamp(4, 128)
    }

    pub fn tiempo_ping(&self) -> std::time::Duration {
        std::time::Duration::from_millis(self.tiempo_ping_ms.clamp(100, 5_000))
    }

    pub fn tiempo_puerto(&self) -> std::time::Duration {
        std::time::Duration::from_millis(self.tiempo_puerto_ms.clamp(50, 5_000))
    }

    /// Puertos que probar, ordenados y sin repetir.
    pub fn puertos_ordenados(&self) -> Vec<u16> {
        let mut puertos: Vec<u16> = self.puertos.iter().copied().filter(|p| *p != 0).collect();
        puertos.sort_unstable();
        puertos.dedup();
        puertos
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum TipoDispositivo {
    Router,
    Servidor,
    PcWindows,
    Impresora,
    Nas,
    Camara,
    Movil,
    Desconocido,
}

impl TipoDispositivo {
    pub fn texto(self) -> &'static str {
        match self {
            Self::Router => "router o equipo de red",
            Self::Servidor => "servidor",
            Self::PcWindows => "PC Windows",
            Self::Impresora => "impresora",
            Self::Nas => "NAS",
            Self::Camara => "cámara",
            Self::Movil => "móvil o tableta",
            Self::Desconocido => "desconocido",
        }
    }
}

/// Nivel de un consumible de impresora (tóner, tambor, tinta…).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Consumible {
    pub descripcion: String,
    /// `None` si la impresora no dice cuánto queda.
    pub nivel_pct: Option<u8>,
}

/// Lo que una impresora cuenta de sí misma por SNMP o IPP.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct DatosImpresora {
    /// «SNMP» o «IPP».
    pub origen: String,
    pub descripcion: String,
    pub nombre: String,
    pub modelo: String,
    pub serie: String,
    pub consumibles: Vec<Consumible>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Recurso {
    pub nombre: String,
    pub comentario: String,
}

/// Recursos compartidos de un equipo, vistos con la sesión actual.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Compartidos {
    /// `false` si el equipo no ha dejado listarlos.
    pub acceso: bool,
    pub recursos: Vec<Recurso>,
}

/// Tipo de recurso «carpeta de disco» y máscara que lo separa de las
/// marcas (valores de `SHARE_TYPE` de Windows).
const RECURSO_DE_DISCO: u32 = 0;
const MASCARA_DE_TIPO: u32 = 0xFF;
const RECURSO_ESPECIAL: u32 = 0x8000_0000;

/// `true` si un recurso compartido debe listarse: solo las carpetas de
/// disco (no las colas de impresión ni los canales entre procesos) y, salvo
/// que se pida, sin los recursos administrativos (`C$`, `ADMIN$`…).
pub fn recurso_visible(nombre: &str, tipo: u32, administrativos: bool) -> bool {
    let es_administrativo = nombre.ends_with('$') || tipo & RECURSO_ESPECIAL != 0;
    tipo & MASCARA_DE_TIPO == RECURSO_DE_DISCO && (administrativos || !es_administrativo)
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Dispositivo {
    pub ip: Ipv4Addr,
    /// MAC principal (`AA:BB:CC:DD:EE:FF`).
    pub mac: Option<String>,
    /// Todas las MAC distintas con las que ha respondido esa IP. Más de
    /// una apunta a un conflicto de direcciones.
    pub macs_vistas: Vec<String>,
    pub mac_aleatoria: bool,
    pub fabricante: Option<String>,
    pub nombre_dns: Option<String>,
    pub nombre_netbios: Option<String>,
    /// Grupo de trabajo o dominio NetBIOS.
    pub grupo: Option<String>,
    pub latencia_ms: Option<u32>,
    /// Puertos TCP abiertos, ordenados.
    pub puertos: Vec<u16>,
    pub tipo: TipoDispositivo,
    pub es_este_equipo: bool,
    pub es_puerta_enlace: bool,
    /// Entrada de la lista de conocidos, si su MAC figura en ella.
    pub conocido: Option<Conocido>,
    pub impresora: Option<DatosImpresora>,
    pub compartidos: Option<Compartidos>,
    /// `Some(true)` si acepta el protocolo SMB 1, obsoleto e inseguro.
    pub smb1: Option<bool>,
}

impl Dispositivo {
    /// Dispositivo recién descubierto, aún sin identificar.
    pub fn nuevo(ip: Ipv4Addr) -> Self {
        Self {
            ip,
            mac: None,
            macs_vistas: Vec::new(),
            mac_aleatoria: false,
            fabricante: None,
            nombre_dns: None,
            nombre_netbios: None,
            grupo: None,
            latencia_ms: None,
            puertos: Vec::new(),
            tipo: TipoDispositivo::Desconocido,
            es_este_equipo: false,
            es_puerta_enlace: false,
            conocido: None,
            impresora: None,
            compartidos: None,
            smb1: None,
        }
    }

    /// El mejor nombre disponible: el que le ha puesto el responsable de
    /// la red, el de NetBIOS, el de DNS o, en una impresora, el suyo.
    pub fn nombre(&self) -> Option<&str> {
        self.conocido
            .as_ref()
            .map(|c| c.nombre.as_str())
            .or(self.nombre_netbios.as_deref())
            .or(self.nombre_dns.as_deref())
            .or(self
                .impresora
                .as_ref()
                .map(|i| i.nombre.as_str())
                .filter(|n| !n.is_empty()))
    }

    /// «192.168.1.20 (PUESTO-07)», para las alertas.
    pub fn etiqueta(&self) -> String {
        match self.nombre() {
            Some(nombre) => format!("{} ({nombre})", self.ip),
            None => self.ip.to_string(),
        }
    }

    pub fn tiene_puerto(&self, puerto: u16) -> bool {
        self.puertos.binary_search(&puerto).is_ok()
    }
}

/// Resultado de un escaneo.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Escaneo {
    /// Subredes escaneadas (`192.168.1.0/24`).
    pub subredes: Vec<String>,
    /// Direcciones probadas.
    pub direcciones: usize,
    pub duracion_ms: u64,
    /// Se interrumpió antes de terminar: el inventario puede estar incompleto.
    pub cancelado: bool,
    /// Se usó el modo profundo (ARP dirigido a las direcciones sin respuesta).
    pub profundo: bool,
    /// Dispositivos encontrados, por orden de dirección.
    pub dispositivos: Vec<Dispositivo>,
    pub alertas: Vec<Alerta>,
}

impl Escaneo {
    /// Cuántos dispositivos hay de cada tipo, por el orden del tipo.
    pub fn por_tipo(&self) -> Vec<(TipoDispositivo, usize)> {
        let mut cuenta = std::collections::BTreeMap::new();
        for dispositivo in &self.dispositivos {
            *cuenta.entry(dispositivo.tipo).or_insert(0usize) += 1;
        }
        cuenta.into_iter().collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn opciones_por_defecto_y_acotadas() {
        let opciones = Opciones::default();
        assert_eq!(opciones.comunidad_snmp, "public");
        assert_eq!(opciones.limite_direcciones, 1024);
        assert_eq!(opciones.hilos(), 64);
        assert_eq!(opciones.puertos_ordenados(), PUERTOS_POR_DEFECTO);
        for puerto in [22, 80, 445, 3389, 7045, 7048, 9100] {
            assert!(PUERTOS_POR_DEFECTO.contains(&puerto), "{puerto}");
        }
        // Valores disparatados en el fichero no se aplican tal cual.
        let raras = Opciones {
            paralelismo: 100_000,
            tiempo_ping_ms: 0,
            tiempo_puerto_ms: 999_999,
            puertos: vec![443, 0, 80, 443],
            ..Opciones::default()
        };
        assert_eq!(raras.hilos(), 128);
        assert_eq!(raras.tiempo_ping().as_millis(), 100);
        assert_eq!(raras.tiempo_puerto().as_millis(), 5_000);
        assert_eq!(raras.puertos_ordenados(), [80, 443]);
    }

    #[test]
    fn recursos_compartidos_que_se_listan() {
        // Carpetas de disco normales.
        assert!(recurso_visible("Datos", 0, false));
        assert!(recurso_visible("Contabilidad 2026", 0, false));
        // Administrativos: por el nombre o por la marca de Windows.
        assert!(!recurso_visible("C$", 0x8000_0000, false));
        assert!(!recurso_visible("ADMIN$", 0x8000_0000, false));
        assert!(!recurso_visible("Oculto$", 0, false));
        assert!(recurso_visible("C$", 0x8000_0000, true));
        // Ni colas de impresión (1) ni canales IPC (3), se pida lo que se pida.
        assert!(!recurso_visible("HP LaserJet", 1, true));
        assert!(!recurso_visible("IPC$", 0x8000_0003, true));
    }

    #[test]
    fn el_mejor_nombre_de_un_dispositivo() {
        let mut d = Dispositivo::nuevo(Ipv4Addr::new(192, 168, 1, 20));
        assert_eq!(d.nombre(), None);
        assert_eq!(d.etiqueta(), "192.168.1.20");
        d.nombre_dns = Some("puesto-07.lan".into());
        assert_eq!(d.nombre(), Some("puesto-07.lan"));
        d.nombre_netbios = Some("PUESTO-07".into());
        assert_eq!(d.etiqueta(), "192.168.1.20 (PUESTO-07)");
        d.conocido = Some(Conocido {
            mac: String::new(),
            nombre: "Recepción".into(),
            ubicacion: String::new(),
        });
        assert_eq!(d.nombre(), Some("Recepción"));
        d.puertos = vec![80, 445];
        assert!(d.tiene_puerto(445) && !d.tiene_puerto(3389));
    }
}
