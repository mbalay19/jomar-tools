//! Descubrimiento de equipos en la red local con las API de Windows: eco
//! ICMP, tabla ARP, consulta ARP dirigida y DNS inverso. Ninguna requiere
//! administrador.

use core::ffi::c_void;
use std::net::Ipv4Addr;
use std::time::Duration;

use windows::Win32::Foundation::{ERROR_ACCESS_DENIED, ERROR_LOGON_FAILURE, HANDLE, NO_ERROR};
use windows::Win32::NetworkManagement::Dns::{
    DNS_QUERY_NO_MULTICAST, DNS_QUERY_NO_NETBT, DNS_RECORDW, DNS_TYPE_PTR, DnsFree,
    DnsFreeRecordList, DnsQuery_W,
};
use windows::Win32::NetworkManagement::IpHelper::{
    FreeMibTable, GetIpNetTable2, ICMP_ECHO_REPLY, IcmpCloseHandle, IcmpCreateFile, IcmpSendEcho2,
    MIB_IPNET_ROW2, MIB_IPNET_TABLE2, SendARP,
};
use windows::Win32::NetworkManagement::NetManagement::MAX_PREFERRED_LENGTH;
use windows::Win32::Networking::WinSock::{
    AF_INET, NlnsDelay, NlnsPermanent, NlnsProbe, NlnsReachable, NlnsStale,
};
use windows::Win32::Storage::FileSystem::{NetShareEnum, SHARE_INFO_1};
use windows::core::PCWSTR;

use super::{BufferNet, ancho, texto};
use crate::escaner::{Compartidos, Recurso, recurso_visible};

/// Estado «sin errores» de una respuesta de eco.
const ECO_CORRECTO: u32 = 0;
/// Datos que viajan en el eco; el contenido es indiferente.
const CARGA: [u8; 8] = *b"jomardia";

/// Dirección en el orden de bytes que esperan estas API (el de la red).
fn en_orden_de_red(ip: Ipv4Addr) -> u32 {
    u32::from_ne_bytes(ip.octets())
}

/// Handle de ICMP; se cierra al soltarlo.
struct Icmp(HANDLE);

impl Drop for Icmp {
    fn drop(&mut self) {
        // SAFETY: el handle lo abrió `IcmpCreateFile` y solo se cierra aquí.
        unsafe {
            let _ = IcmpCloseHandle(self.0);
        }
    }
}

/// Envía un eco ICMP y devuelve la latencia en milisegundos, o `None` si
/// no hay respuesta en `espera`.
pub fn ping(ip: Ipv4Addr, espera: Duration) -> Option<u32> {
    // SAFETY: llamada sin argumentos.
    let icmp = Icmp(unsafe { IcmpCreateFile() }.ok()?);
    // Sitio de sobra para la respuesta, su carga y un mensaje de error
    // ICMP; de `u64` para que la estructura quede alineada.
    let mut respuesta = [0u64; 32];
    let milisegundos = u32::try_from(espera.as_millis()).unwrap_or(u32::MAX);
    // SAFETY: sin evento ni rutina la llamada es síncrona. La carga y el
    // búfer de respuesta son locales y se pasan con su tamaño real.
    let respuestas = unsafe {
        IcmpSendEcho2(
            icmp.0,
            None,
            None,
            None,
            en_orden_de_red(ip),
            CARGA.as_ptr().cast(),
            CARGA.len() as u16,
            None,
            respuesta.as_mut_ptr().cast(),
            size_of_val(&respuesta) as u32,
            milisegundos,
        )
    };
    if respuestas == 0 {
        return None;
    }
    // SAFETY: con al menos una respuesta, el búfer empieza por una
    // `ICMP_ECHO_REPLY` (alineada, por ser de `u64`).
    let eco = unsafe { &*respuesta.as_ptr().cast::<ICMP_ECHO_REPLY>() };
    // Un «destino inaccesible» de un router también cuenta como respuesta
    // para la API: solo vale el eco del propio equipo.
    (eco.Status == ECO_CORRECTO && eco.Address == en_orden_de_red(ip)).then_some(eco.RoundTripTime)
}

/// Tabla de vecinos IPv4 del sistema: las MAC que Windows ya conoce.
/// Solo las entradas con una dirección física resuelta.
pub fn tabla_arp() -> Vec<(Ipv4Addr, [u8; 6])> {
    let mut tabla: *mut MIB_IPNET_TABLE2 = std::ptr::null_mut();
    // SAFETY: `tabla` recibe un puntero reservado por la API, que se
    // libera abajo con `FreeMibTable`.
    if unsafe { GetIpNetTable2(AF_INET, &raw mut tabla) } != NO_ERROR || tabla.is_null() {
        return Vec::new();
    }
    // SAFETY: la API garantiza `NumEntries` filas consecutivas tras la
    // cabecera; la memoria vive hasta `FreeMibTable`.
    let filas: &[MIB_IPNET_ROW2] = unsafe {
        std::slice::from_raw_parts((*tabla).Table.as_ptr(), (*tabla).NumEntries as usize)
    };
    let vecinos = filas
        .iter()
        .filter(|fila| {
            [
                NlnsReachable,
                NlnsStale,
                NlnsDelay,
                NlnsProbe,
                NlnsPermanent,
            ]
            .contains(&fila.State)
                && fila.PhysicalAddressLength == 6
        })
        .map(|fila| {
            // SAFETY: se han pedido solo filas IPv4, así que la unión de la
            // dirección contiene un `SOCKADDR_IN`.
            let direccion = unsafe { fila.Address.Ipv4.sin_addr.S_un.S_addr };
            let mut mac = [0u8; 6];
            mac.copy_from_slice(&fila.PhysicalAddress[..6]);
            (Ipv4Addr::from(direccion.to_ne_bytes()), mac)
        })
        .collect();
    // SAFETY: el puntero lo devolvió `GetIpNetTable2` y ya no se usa.
    unsafe { FreeMibTable(tabla.cast::<c_void>().cast_const()) };
    vecinos
}

/// Pregunta por ARP la MAC de una dirección de la red local. Si nadie
/// contesta, Windows tarda unos tres segundos en rendirse.
pub fn arp(ip: Ipv4Addr) -> Option<[u8; 6]> {
    let mut mac = [0u8; 8];
    let mut largo = mac.len() as u32;
    // SAFETY: el búfer es local y se pasa con su tamaño; origen 0 deja que
    // Windows elija el adaptador.
    let codigo = unsafe {
        SendARP(
            en_orden_de_red(ip),
            0,
            mac.as_mut_ptr().cast(),
            &raw mut largo,
        )
    };
    (codigo == NO_ERROR.0 && largo == 6).then(|| [mac[0], mac[1], mac[2], mac[3], mac[4], mac[5]])
}

/// Nombre que el DNS tiene para una dirección (registro PTR). No pregunta
/// por NetBIOS ni por multidifusión: de eso se encarga el escáner aparte,
/// con sus propios tiempos.
pub fn nombre_dns(ip: Ipv4Addr) -> Option<String> {
    let [a, b, c, d] = ip.octets();
    let consulta = ancho(&format!("{d}.{c}.{b}.{a}.in-addr.arpa"));
    let mut registros: *mut DNS_RECORDW = std::ptr::null_mut();
    // SAFETY: `consulta` es una cadena UTF-16 terminada en nulo; la lista
    // de resultados se libera abajo. La función está declarada con el tipo
    // ANSI del registro, pero la variante «W» devuelve registros anchos.
    let codigo = unsafe {
        DnsQuery_W(
            PCWSTR(consulta.as_ptr()),
            DNS_TYPE_PTR,
            DNS_QUERY_NO_NETBT | DNS_QUERY_NO_MULTICAST,
            None,
            (&raw mut registros).cast(),
            None,
        )
    };
    if codigo != NO_ERROR || registros.is_null() {
        return None;
    }
    let mut nombre = None;
    let mut actual = registros;
    // SAFETY: la lista es válida hasta `DnsFree`; cada registro PTR tiene
    // en su unión de datos un puntero a una cadena terminada en nulo.
    unsafe {
        while !actual.is_null() {
            if (*actual).wType == DNS_TYPE_PTR.0 {
                let anfitrion = texto((*actual).Data.PTR.pNameHost);
                if !anfitrion.is_empty() {
                    nombre = Some(anfitrion.trim_end_matches('.').to_owned());
                    break;
                }
            }
            actual = (*actual).pNext;
        }
        DnsFree(
            Some(registros.cast::<c_void>().cast_const()),
            DnsFreeRecordList,
        );
    }
    nombre
}

/// Recursos compartidos de un equipo, con la sesión actual de Windows:
/// no se presenta ninguna otra credencial.
///
/// - `Some` con `acceso: false`: el equipo existe pero no deja listarlos.
/// - `None`: no se pudo preguntar (no es un servidor de ficheros, no
///   responde…).
pub fn recursos_compartidos(ip: Ipv4Addr, administrativos: bool) -> Option<Compartidos> {
    let servidor = ancho(&format!(r"\\{ip}"));
    let mut bufer: *mut u8 = std::ptr::null_mut();
    let (mut leidos, mut total) = (0u32, 0u32);
    // SAFETY: `servidor` termina en nulo; las salidas son variables
    // locales y el búfer que reserva la API se libera con la guarda.
    let codigo = unsafe {
        NetShareEnum(
            PCWSTR(servidor.as_ptr()),
            1,
            &raw mut bufer,
            MAX_PREFERRED_LENGTH,
            &raw mut leidos,
            &raw mut total,
            None,
        )
    };
    let _guarda = BufferNet(bufer.cast_const().cast());
    if codigo == ERROR_ACCESS_DENIED.0 || codigo == ERROR_LOGON_FAILURE.0 {
        return Some(Compartidos {
            acceso: false,
            recursos: Vec::new(),
        });
    }
    if codigo != NO_ERROR.0 || bufer.is_null() {
        return None;
    }
    // SAFETY: con nivel 1 el búfer contiene `leidos` estructuras
    // SHARE_INFO_1 contiguas, válidas mientras viva la guarda.
    let entradas =
        unsafe { std::slice::from_raw_parts(bufer.cast::<SHARE_INFO_1>(), leidos as usize) };
    let mut recursos: Vec<Recurso> = entradas
        .iter()
        .filter_map(|entrada| {
            // SAFETY: las cadenas son nulas o válidas mientras viva el búfer.
            let (nombre, comentario) =
                unsafe { (texto(entrada.shi1_netname), texto(entrada.shi1_remark)) };
            recurso_visible(&nombre, entrada.shi1_type.0, administrativos)
                .then_some(Recurso { nombre, comentario })
        })
        .collect();
    recursos.sort_by_key(|r| r.nombre.to_lowercase());
    Some(Compartidos {
        acceso: true,
        recursos,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn el_propio_equipo_responde_al_eco() {
        let latencia = ping(Ipv4Addr::LOCALHOST, Duration::from_millis(1000));
        assert!(latencia.is_some_and(|ms| ms < 1000), "{latencia:?}");
    }

    #[test]
    fn una_direccion_sin_nadie_no_responde_y_respeta_la_espera() {
        // Rango reservado para documentación: no existe en ninguna red.
        let inicio = std::time::Instant::now();
        assert_eq!(
            ping(Ipv4Addr::new(192, 0, 2, 1), Duration::from_millis(200)),
            None
        );
        assert!(inicio.elapsed() < Duration::from_secs(3));
    }

    #[test]
    fn la_tabla_arp_solo_trae_direcciones_resueltas() {
        // Puede estar vacía (equipo sin red), pero nunca con MAC a ceros.
        for (ip, mac) in tabla_arp() {
            assert_ne!(mac, [0u8; 6], "{ip}");
        }
    }

    #[test]
    fn los_recursos_del_propio_equipo_no_incluyen_los_administrativos() {
        // Según el equipo puede haber acceso o no, o no haber servicio de
        // servidor; lo que no puede es colarse un recurso administrativo.
        let compartidos = recursos_compartidos(Ipv4Addr::LOCALHOST, false);
        println!("recursos propios: {compartidos:?}");
        if let Some(compartidos) = compartidos {
            assert!(
                compartidos
                    .recursos
                    .iter()
                    .all(|r| !r.nombre.ends_with('$'))
            );
            assert!(compartidos.acceso || compartidos.recursos.is_empty());
        }
        println!(
            "SMB 1 en el propio equipo: {:?}",
            crate::escaner::puertos::smb1(Ipv4Addr::LOCALHOST, Duration::from_millis(800))
        );
    }

    #[test]
    fn el_dns_inverso_no_falla_con_direcciones_sin_nombre() {
        // Sin registro PTR devuelve `None`; lo que no puede es colgarse o
        // devolver un nombre vacío.
        let nombre = nombre_dns(Ipv4Addr::new(192, 0, 2, 1));
        assert!(nombre.is_none_or(|n| !n.is_empty()));
    }
}
