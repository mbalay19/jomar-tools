//! Interpretación de lo descubierto: qué es cada dispositivo, cuáles son
//! conocidos y qué alertas merece la red. Es lógica pura.

use std::collections::HashMap;

use super::oui;
use super::{Conocido, Dispositivo, TipoDispositivo};
use crate::alerts::{Alerta, Gravedad};

/// Nivel de consumible por debajo del cual se avisa (%).
pub const UMBRAL_CONSUMIBLE_PCT: u8 = 15;

/// Dispositivos que se nombran en una alerta antes de resumir con «y N más».
const MAXIMO_EN_ALERTA: usize = 8;

/// Puertos propios de una impresora de red: RAW (JetDirect) y LPD.
const PUERTOS_DE_IMPRESION: [u16; 2] = [9100, 515];
const PUERTO_IPP: u16 = 631;
const PUERTO_RTSP: u16 = 554;
const PUERTO_RPC: u16 = 135;
const PUERTO_NETBIOS: u16 = 139;
const PUERTO_SMB: u16 = 445;
const PUERTO_SQL: u16 = 1433;
const PUERTO_RDP: u16 = 3389;
const PUERTO_WINRM: u16 = 5985;
/// Puertos del servidor de Business Central.
const PUERTOS_DE_SERVIDOR: [u16; 5] = [1433, 7045, 7046, 7047, 7048];
const PUERTOS_WEB: [u16; 3] = [80, 443, 8080];

/// Servicios de administración o de datos que conviene no tener abiertos a
/// toda la red: nombre, puerto y por qué importa.
const SERVICIOS_EXPUESTOS: [(u16, &str); 4] = [
    (PUERTO_RDP, "Escritorio remoto (RDP, 3389)"),
    (PUERTO_SMB, "Carpetas compartidas (SMB, 445)"),
    (PUERTO_SQL, "SQL Server (1433)"),
    (PUERTO_WINRM, "Administración remota (WinRM, 5985)"),
];

// Fabricantes, por lo que hacen casi en exclusiva. Se comparan en
// minúsculas con el nombre del registro del IEEE.
const FABRICANTES_DE_IMPRESORAS: [&str; 14] = [
    "brother",
    "kyocera",
    "lexmark",
    "zebra",
    "oki ",
    "riso",
    "konica",
    "ricoh",
    "xerox",
    "epson",
    "canon",
    "hewlett packard",
    "hp inc",
    "sharp",
];
const FABRICANTES_DE_CAMARAS: [&str; 7] = [
    "hikvision",
    "dahua",
    "axis communications",
    "reolink",
    "ezviz",
    "uniview",
    "vivotek",
];
const FABRICANTES_DE_NAS: [&str; 5] = ["synology", "qnap", "asustor", "terramaster", "buffalo"];
const FABRICANTES_DE_RED: [&str; 19] = [
    "tp-link",
    "ubiquiti",
    "mikrotik",
    "routerboard",
    "cisco",
    "zyxel",
    "netgear",
    "d-link",
    "askey",
    "sagemcom",
    "arcadyan",
    "zte",
    "technicolor",
    "mitrastar",
    "aruba",
    "fortinet",
    "juniper",
    "ruckus",
    "draytek",
];
const FABRICANTES_DE_MOVILES: [&str; 9] = [
    "apple", "samsung", "xiaomi", "oppo", "huawei", "oneplus", "motorola", "google", "realme",
];

fn fabricado_por(fabricante: Option<&str>, lista: &[&str]) -> bool {
    fabricante.is_some_and(|nombre| {
        let nombre = nombre.to_lowercase();
        lista.iter().any(|marca| nombre.contains(marca))
    })
}

/// Decide qué tipo de dispositivo es a partir de sus puertos abiertos, su
/// fabricante y si responde a NetBIOS. Las reglas van de lo más específico
/// a lo más genérico; ante la duda, «desconocido».
pub fn clasificar(d: &Dispositivo) -> TipoDispositivo {
    let fabricante = d.fabricante.as_deref();
    let abierto = |puerto| d.tiene_puerto(puerto);
    let alguno = |puertos: &[u16]| puertos.iter().any(|p| d.tiene_puerto(*p));

    if d.es_puerta_enlace {
        return TipoDispositivo::Router;
    }
    // Si ha contestado como impresora, lo es.
    if d.impresora.is_some() || alguno(&PUERTOS_DE_IMPRESION) {
        return TipoDispositivo::Impresora;
    }
    let es_windows = abierto(PUERTO_RPC)
        || abierto(PUERTO_RDP)
        || abierto(PUERTO_WINRM)
        || (abierto(PUERTO_SMB) && abierto(PUERTO_NETBIOS) && d.nombre_netbios.is_some());
    if fabricado_por(fabricante, &FABRICANTES_DE_NAS) {
        return TipoDispositivo::Nas;
    }
    if es_windows {
        return if alguno(&PUERTOS_DE_SERVIDOR) {
            TipoDispositivo::Servidor
        } else {
            TipoDispositivo::PcWindows
        };
    }
    if abierto(PUERTO_RTSP) || fabricado_por(fabricante, &FABRICANTES_DE_CAMARAS) {
        return TipoDispositivo::Camara;
    }
    // IPP solo no basta (también lo abre un Mac o un Linux que comparte
    // impresoras): tiene que ser de un fabricante de impresoras.
    if fabricado_por(fabricante, &FABRICANTES_DE_IMPRESORAS)
        && (abierto(PUERTO_IPP) || alguno(&PUERTOS_WEB))
        // HP y Canon también fabrican ordenadores: sin IPP no se afirma.
        && (abierto(PUERTO_IPP) || !fabricado_por(fabricante, &["hewlett packard", "hp inc", "canon", "sharp"]))
    {
        return TipoDispositivo::Impresora;
    }
    // Un servidor de bases de datos que no es Windows sigue siendo un servidor.
    if alguno(&PUERTOS_DE_SERVIDOR) {
        return TipoDispositivo::Servidor;
    }
    // Un equipo que solo comparte carpetas y tiene SSH suele ser un NAS.
    if abierto(PUERTO_SMB) && abierto(22) && !abierto(PUERTO_RPC) {
        return TipoDispositivo::Nas;
    }
    if fabricado_por(fabricante, &FABRICANTES_DE_RED) {
        return TipoDispositivo::Router;
    }
    // Los móviles no escuchan en ningún puerto y casi siempre usan una MAC
    // aleatoria; un fabricante de teléfonos sin puertos abiertos también.
    if d.puertos.is_empty()
        && (d.mac_aleatoria || fabricado_por(fabricante, &FABRICANTES_DE_MOVILES))
    {
        return TipoDispositivo::Movil;
    }
    TipoDispositivo::Desconocido
}

/// Rellena el fabricante, la marca de MAC aleatoria, el conocido y el tipo
/// de cada dispositivo a partir de lo que ya se sabe de él.
pub fn identificar(dispositivos: &mut [Dispositivo], conocidos: &[Conocido]) {
    let por_mac: HashMap<[u8; 6], &Conocido> = conocidos
        .iter()
        .filter_map(|c| Some((oui::analizar_mac(&c.mac)?, c)))
        .collect();
    for d in dispositivos {
        if let Some(mac) = d.mac.as_deref().and_then(oui::analizar_mac) {
            d.mac_aleatoria = oui::mac_aleatoria(mac);
            d.fabricante = oui::fabricante(mac).map(str::to_owned);
        }
        // Vale cualquiera de las MAC con las que ha respondido.
        d.conocido = d
            .macs_vistas
            .iter()
            .chain(d.mac.iter())
            .filter_map(|texto| oui::analizar_mac(texto))
            .find_map(|mac| por_mac.get(&mac).map(|c| (*c).clone()));
        d.tipo = clasificar(d);
    }
}

/// Entradas de la lista de conocidos cuya MAC no se entiende.
pub fn conocidos_no_validos(conocidos: &[Conocido]) -> Vec<String> {
    conocidos
        .iter()
        .filter(|c| oui::analizar_mac(&c.mac).is_none())
        .map(|c| format!("{} («{}»)", c.nombre, c.mac))
        .collect()
}

/// Dispositivos cuya IP ha respondido con más de una MAC.
pub fn conflictos(dispositivos: &[Dispositivo]) -> Vec<&Dispositivo> {
    dispositivos
        .iter()
        .filter(|d| {
            let mut macs: Vec<[u8; 6]> = d
                .macs_vistas
                .iter()
                .filter_map(|m| oui::analizar_mac(m))
                .collect();
            macs.sort_unstable();
            macs.dedup();
            macs.len() > 1
        })
        .collect()
}

/// «a, b, c y 4 más».
fn enumerar(etiquetas: &[String]) -> String {
    if etiquetas.len() <= MAXIMO_EN_ALERTA {
        return etiquetas.join(", ");
    }
    format!(
        "{} y {} más",
        etiquetas[..MAXIMO_EN_ALERTA].join(", "),
        etiquetas.len() - MAXIMO_EN_ALERTA
    )
}

/// Alertas de un inventario. `hay_lista_de_conocidos` indica si el
/// responsable ha dado de alta dispositivos: sin lista, todo sería
/// «desconocido» y la alerta no diría nada.
pub fn alertas(dispositivos: &[Dispositivo], hay_lista_de_conocidos: bool) -> Vec<Alerta> {
    let mut alertas = Vec::new();
    let mut añadir = |gravedad, texto: String| alertas.push(Alerta { gravedad, texto });

    for d in conflictos(dispositivos) {
        añadir(
            Gravedad::Critica,
            format!(
                "Posible conflicto de direcciones: {} responde con varias MAC ({})",
                d.ip,
                d.macs_vistas.join(", ")
            ),
        );
    }

    // El propio equipo no cuenta: desde él mismo sus puertos siempre se ven
    // abiertos, los proteja o no el firewall frente a los demás.
    let ajenos = || dispositivos.iter().filter(|d| !d.es_este_equipo);
    let con_smb1: Vec<String> = ajenos()
        .filter(|d| d.smb1 == Some(true))
        .map(Dispositivo::etiqueta)
        .collect();
    if !con_smb1.is_empty() {
        añadir(
            Gravedad::Critica,
            format!(
                "SMB 1 activado (protocolo obsoleto e inseguro) en: {}",
                enumerar(&con_smb1)
            ),
        );
    }
    for (puerto, servicio) in SERVICIOS_EXPUESTOS {
        let expuestos: Vec<String> = ajenos()
            .filter(|d| d.tiene_puerto(puerto))
            .map(Dispositivo::etiqueta)
            .collect();
        if !expuestos.is_empty() {
            añadir(
                Gravedad::Aviso,
                format!(
                    "{servicio} accesible desde la red en: {}",
                    enumerar(&expuestos)
                ),
            );
        }
    }

    for d in dispositivos {
        let Some(impresora) = &d.impresora else {
            continue;
        };
        for consumible in &impresora.consumibles {
            if let Some(nivel) = consumible.nivel_pct.filter(|n| *n < UMBRAL_CONSUMIBLE_PCT) {
                añadir(
                    Gravedad::Aviso,
                    format!(
                        "Impresora {}: {} al {nivel} %",
                        d.etiqueta(),
                        consumible.descripcion
                    ),
                );
            }
        }
    }

    if hay_lista_de_conocidos {
        let desconocidos: Vec<String> = ajenos()
            .filter(|d| d.conocido.is_none())
            .map(|d| match (&d.fabricante, d.mac_aleatoria) {
                (Some(fabricante), _) => format!("{} [{fabricante}]", d.etiqueta()),
                (None, true) => format!("{} [MAC aleatoria]", d.etiqueta()),
                (None, false) => d.etiqueta(),
            })
            .collect();
        if !desconocidos.is_empty() {
            añadir(
                Gravedad::Aviso,
                format!(
                    "{} dispositivo(s) no están en la lista de conocidos: {}",
                    desconocidos.len(),
                    enumerar(&desconocidos)
                ),
            );
        }
    }

    // Las críticas arriba, respetando el orden de inserción.
    alertas.sort_by_key(|a| std::cmp::Reverse(a.gravedad));
    alertas
}

#[cfg(test)]
mod tests {
    use std::net::Ipv4Addr;

    use super::super::{Consumible, DatosImpresora};
    use super::*;

    fn dispositivo(ultimo: u8, mac: &str, puertos: &[u16]) -> Dispositivo {
        let mut d = Dispositivo::nuevo(Ipv4Addr::new(192, 168, 1, ultimo));
        if !mac.is_empty() {
            d.mac = Some(mac.to_owned());
            d.macs_vistas = vec![mac.to_owned()];
        }
        d.puertos = puertos.to_vec();
        d.puertos.sort_unstable();
        d
    }

    /// Dispositivo ya identificado (fabricante, MAC aleatoria y tipo).
    fn identificado(ultimo: u8, mac: &str, puertos: &[u16]) -> Dispositivo {
        let mut lista = [dispositivo(ultimo, mac, puertos)];
        identificar(&mut lista, &[]);
        let [d] = lista;
        d
    }

    // MAC de ejemplo con prefijos reales del registro.
    const MAC_BROTHER: &str = "00:80:77:11:22:33";
    const MAC_SYNOLOGY: &str = "00:11:32:11:22:33";
    const MAC_CISCO: &str = "00:00:0C:11:22:33";
    const MAC_APPLE: &str = "00:1B:63:11:22:33";
    const MAC_INTEL: &str = "00:02:B3:11:22:33";
    const MAC_ALEATORIA: &str = "DA:A1:19:11:22:33";

    #[test]
    fn clasificacion_por_puertos() {
        let tipo = |puertos: &[u16]| identificado(20, MAC_INTEL, puertos).tipo;
        assert_eq!(tipo(&[80, 443, 9100]), TipoDispositivo::Impresora);
        assert_eq!(tipo(&[515]), TipoDispositivo::Impresora);
        assert_eq!(tipo(&[135, 139, 445]), TipoDispositivo::PcWindows);
        assert_eq!(tipo(&[3389]), TipoDispositivo::PcWindows);
        assert_eq!(tipo(&[135, 445, 1433, 3389]), TipoDispositivo::Servidor);
        assert_eq!(tipo(&[135, 445, 7046, 7047]), TipoDispositivo::Servidor);
        assert_eq!(tipo(&[1433]), TipoDispositivo::Servidor);
        assert_eq!(tipo(&[80, 554]), TipoDispositivo::Camara);
        assert_eq!(tipo(&[22, 445]), TipoDispositivo::Nas);
        // Sin nada reconocible, no se inventa.
        assert_eq!(tipo(&[]), TipoDispositivo::Desconocido);
        assert_eq!(tipo(&[80]), TipoDispositivo::Desconocido);
        assert_eq!(tipo(&[22]), TipoDispositivo::Desconocido);
        // IPP solo, de un fabricante cualquiera: puede ser un Mac.
        assert_eq!(tipo(&[631]), TipoDispositivo::Desconocido);
    }

    #[test]
    fn clasificacion_por_fabricante() {
        let tipo = |mac, puertos: &[u16]| identificado(20, mac, puertos).tipo;
        assert_eq!(tipo(MAC_BROTHER, &[80]), TipoDispositivo::Impresora);
        assert_eq!(tipo(MAC_BROTHER, &[631]), TipoDispositivo::Impresora);
        // Una Brother apagada a medias, sin puertos: no se afirma.
        assert_eq!(tipo(MAC_BROTHER, &[]), TipoDispositivo::Desconocido);
        assert_eq!(tipo(MAC_SYNOLOGY, &[80, 443]), TipoDispositivo::Nas);
        // Un NAS con el RPC de Windows abierto sigue siendo un NAS.
        assert_eq!(tipo(MAC_SYNOLOGY, &[135, 445]), TipoDispositivo::Nas);
        assert_eq!(tipo(MAC_CISCO, &[22, 80]), TipoDispositivo::Router);
        assert_eq!(tipo(MAC_APPLE, &[]), TipoDispositivo::Movil);
        // Un Mac con el uso compartido activado no es un móvil.
        assert_eq!(tipo(MAC_APPLE, &[445]), TipoDispositivo::Desconocido);
    }

    #[test]
    fn mac_aleatoria_puerta_de_enlace_y_respuesta_de_impresora() {
        let movil = identificado(30, MAC_ALEATORIA, &[]);
        assert!(movil.mac_aleatoria);
        assert_eq!(movil.fabricante, None);
        assert_eq!(movil.tipo, TipoDispositivo::Movil);
        // Con puertos abiertos ya no parece un móvil (un portátil con MAC
        // aleatoria en la Wi-Fi).
        let portatil = identificado(31, MAC_ALEATORIA, &[135, 445]);
        assert_eq!(portatil.tipo, TipoDispositivo::PcWindows);

        // La puerta de enlace es el router aunque abra otros puertos.
        let mut router = dispositivo(1, MAC_INTEL, &[80, 445]);
        router.es_puerta_enlace = true;
        assert_eq!(clasificar(&router), TipoDispositivo::Router);

        // Si ha contestado por SNMP o IPP como impresora, lo es.
        let mut impresora = dispositivo(50, MAC_INTEL, &[80]);
        impresora.impresora = Some(DatosImpresora::default());
        assert_eq!(clasificar(&impresora), TipoDispositivo::Impresora);

        // NetBIOS, SMB y 139 juntos delatan a un Windows sin RPC visible.
        let mut pc = dispositivo(40, MAC_INTEL, &[139, 445]);
        assert_eq!(clasificar(&pc), TipoDispositivo::Desconocido);
        pc.nombre_netbios = Some("PUESTO-07".into());
        assert_eq!(clasificar(&pc), TipoDispositivo::PcWindows);
    }

    #[test]
    fn identificar_rellena_fabricante_y_conocidos() {
        let conocidos = [
            Conocido {
                mac: "00-80-77-11-22-33".into(),
                nombre: "Etiquetadora".into(),
                ubicacion: "Almacén".into(),
            },
            Conocido {
                mac: "no es una MAC".into(),
                nombre: "Mal escrita".into(),
                ubicacion: String::new(),
            },
        ];
        let mut lista = [
            dispositivo(50, MAC_BROTHER, &[9100]),
            dispositivo(51, MAC_CISCO, &[80]),
            dispositivo(52, "", &[]),
        ];
        identificar(&mut lista, &conocidos);
        assert!(
            lista[0]
                .fabricante
                .as_deref()
                .is_some_and(|f| f.to_lowercase().contains("brother"))
        );
        // La notación de la MAC no importa.
        assert_eq!(
            lista[0].conocido.as_ref().map(|c| c.nombre.as_str()),
            Some("Etiquetadora")
        );
        assert_eq!(lista[0].nombre(), Some("Etiquetadora"));
        assert_eq!(lista[1].conocido, None);
        // Sin MAC no hay fabricante ni conocido, y no falla.
        assert_eq!(
            (lista[2].fabricante.clone(), lista[2].conocido.clone()),
            (None, None)
        );
        assert_eq!(
            conocidos_no_validos(&conocidos),
            ["Mal escrita («no es una MAC»)"]
        );
    }

    #[test]
    fn conflicto_cuando_una_ip_responde_con_dos_mac() {
        let mut duplicada = dispositivo(20, MAC_INTEL, &[]);
        duplicada.macs_vistas.push(MAC_CISCO.to_owned());
        // La misma MAC en otra notación no es otra MAC.
        let mut misma = dispositivo(21, MAC_INTEL, &[]);
        misma.macs_vistas.push("00-02-b3-11-22-33".to_owned());
        let lista = [duplicada, misma, dispositivo(22, MAC_APPLE, &[])];
        let en_conflicto: Vec<Ipv4Addr> = conflictos(&lista).iter().map(|d| d.ip).collect();
        assert_eq!(en_conflicto, [Ipv4Addr::new(192, 168, 1, 20)]);

        let alertas = alertas(&lista, false);
        assert_eq!(alertas.len(), 1);
        assert_eq!(alertas[0].gravedad, Gravedad::Critica);
        assert_eq!(
            alertas[0].texto,
            "Posible conflicto de direcciones: 192.168.1.20 responde con varias MAC \
             (00:02:B3:11:22:33, 00:00:0C:11:22:33)"
        );
    }

    #[test]
    fn alertas_de_exposicion() {
        let mut servidor = identificado(10, MAC_INTEL, &[135, 445, 1433, 3389, 5985]);
        servidor.nombre_netbios = Some("SRV-BC".into());
        servidor.smb1 = Some(true);
        let mut pc = identificado(20, MAC_INTEL, &[135, 445]);
        pc.smb1 = Some(false);
        // El propio equipo no se cuenta, por abiertos que tenga los puertos.
        let mut este = identificado(33, MAC_INTEL, &[135, 445, 3389, 5985]);
        este.es_este_equipo = true;
        este.smb1 = Some(true);
        let impresora = identificado(50, MAC_BROTHER, &[80, 9100]);

        let alertas = alertas(&[servidor, pc, este, impresora], false);
        let textos: Vec<&str> = alertas.iter().map(|a| a.texto.as_str()).collect();
        assert_eq!(
            textos,
            [
                "SMB 1 activado (protocolo obsoleto e inseguro) en: 192.168.1.10 (SRV-BC)",
                "Escritorio remoto (RDP, 3389) accesible desde la red en: 192.168.1.10 (SRV-BC)",
                "Carpetas compartidas (SMB, 445) accesible desde la red en: 192.168.1.10 (SRV-BC), 192.168.1.20",
                "SQL Server (1433) accesible desde la red en: 192.168.1.10 (SRV-BC)",
                "Administración remota (WinRM, 5985) accesible desde la red en: 192.168.1.10 (SRV-BC)",
            ]
        );
        assert_eq!(alertas[0].gravedad, Gravedad::Critica);
        assert!(alertas[1..].iter().all(|a| a.gravedad == Gravedad::Aviso));
        // Una red sin nada de esto no genera alertas.
        assert!(super::alertas(&[identificado(50, MAC_BROTHER, &[80, 9100])], false).is_empty());
    }

    #[test]
    fn las_alertas_largas_se_resumen() {
        let muchos: Vec<Dispositivo> = (1..=12)
            .map(|n| identificado(n, MAC_INTEL, &[3389]))
            .collect();
        let alertas = alertas(&muchos, false);
        assert_eq!(alertas.len(), 1);
        assert!(
            alertas[0].texto.ends_with("192.168.1.8 y 4 más"),
            "{}",
            alertas[0].texto
        );
    }

    #[test]
    fn alerta_de_consumibles_bajos() {
        let mut impresora = identificado(50, MAC_BROTHER, &[9100]);
        impresora.impresora = Some(DatosImpresora {
            origen: "SNMP".into(),
            nombre: "Oficina".into(),
            consumibles: vec![
                Consumible {
                    descripcion: "Tóner negro".into(),
                    nivel_pct: Some(8),
                },
                Consumible {
                    descripcion: "Tambor".into(),
                    nivel_pct: Some(15),
                },
                Consumible {
                    descripcion: "Tóner cian".into(),
                    nivel_pct: None,
                },
            ],
            ..DatosImpresora::default()
        });
        let alertas = alertas(&[impresora], false);
        // Solo el que está por debajo del umbral; el 15 % justo no.
        assert_eq!(alertas.len(), 1);
        assert_eq!(
            alertas[0].texto,
            "Impresora 192.168.1.50 (Oficina): Tóner negro al 8 %"
        );
    }

    #[test]
    fn alerta_de_desconocidos_solo_con_lista() {
        let conocidos = [Conocido {
            mac: MAC_BROTHER.into(),
            nombre: "Etiquetadora".into(),
            ubicacion: String::new(),
        }];
        let mut lista = vec![
            dispositivo(50, MAC_BROTHER, &[9100]),
            dispositivo(60, MAC_SYNOLOGY, &[]),
            dispositivo(61, MAC_ALEATORIA, &[]),
            dispositivo(62, "", &[]),
            dispositivo(33, MAC_INTEL, &[]),
        ];
        lista[4].es_este_equipo = true;
        identificar(&mut lista, &conocidos);

        // Sin lista de conocidos no se alerta: todo sería desconocido.
        assert!(alertas(&lista, false).is_empty());
        let alertas = alertas(&lista, true);
        assert_eq!(alertas.len(), 1);
        let texto = &alertas[0].texto;
        assert!(
            texto.starts_with("3 dispositivo(s) no están en la lista de conocidos: 192.168.1.60 ["),
            "{texto}"
        );
        assert!(texto.contains("192.168.1.61 [MAC aleatoria]"), "{texto}");
        assert!(texto.ends_with("192.168.1.62"), "{texto}");
        // Ni el conocido ni el propio equipo.
        assert!(
            !texto.contains("192.168.1.50") && !texto.contains("192.168.1.33"),
            "{texto}"
        );
    }
}
