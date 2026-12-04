//! Consulta de estado de NetBIOS (NBSTAT, UDP 137): el nombre del equipo,
//! su grupo de trabajo o dominio y su MAC, sin credenciales.
//!
//! Es lo mismo que hace `nbtstat -A`. Lo contestan los Windows con
//! «NetBIOS sobre TCP/IP» activo, los NAS y las impresoras con SMB.

use std::net::{Ipv4Addr, SocketAddr, UdpSocket};
use std::time::{Duration, Instant};

const PUERTO: u16 = 137;
/// Tipo de registro NBSTAT.
const TIPO_NBSTAT: [u8; 2] = [0x00, 0x21];
/// Cada nombre de la respuesta: 15 caracteres, un sufijo y dos de marcas.
const LARGO_NOMBRE: usize = 18;
/// Marca de nombre de grupo (frente a nombre único del equipo).
const MARCA_DE_GRUPO: u8 = 0x80;
/// Sufijos que interesan: puesto de trabajo y servidor de ficheros.
const SUFIJO_PUESTO: u8 = 0x00;
const SUFIJO_SERVIDOR: u8 = 0x20;

/// Lo que un equipo cuenta de sí mismo por NetBIOS.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Respuesta {
    pub nombre: Option<String>,
    /// Grupo de trabajo o dominio.
    pub grupo: Option<String>,
    /// MAC que declara el equipo; `None` si la da a ceros (Samba).
    pub mac: Option<[u8; 6]>,
    /// Tiene activo el servicio de servidor de ficheros.
    pub servidor_de_ficheros: bool,
}

/// Paquete de consulta NBSTAT para el nombre comodín «*».
pub fn consulta(identificador: u16) -> [u8; 50] {
    let mut paquete = [0u8; 50];
    paquete[..2].copy_from_slice(&identificador.to_be_bytes());
    // Marcas a cero (consulta sin recursión) y una sola pregunta.
    paquete[5] = 1;
    // El nombre se codifica en 32 letras: cada byte, en dos mitades sumadas
    // a la «A». El comodín es un asterisco seguido de ceros.
    paquete[12] = 32;
    paquete[13] = b'A' + (b'*' >> 4);
    paquete[14] = b'A' + (b'*' & 0x0F);
    paquete[15..45].fill(b'A');
    paquete[45] = 0;
    paquete[46..48].copy_from_slice(&TIPO_NBSTAT);
    // Clase «Internet».
    paquete[49] = 1;
    paquete
}

/// Salta un nombre DNS/NetBIOS (etiquetas o puntero de compresión) y
/// devuelve la posición siguiente.
fn saltar_nombre(datos: &[u8], mut posicion: usize) -> Option<usize> {
    loop {
        let largo = *datos.get(posicion)?;
        if largo & 0xC0 == 0xC0 {
            return Some(posicion + 2);
        }
        posicion += 1 + usize::from(largo);
        if largo == 0 {
            return Some(posicion);
        }
    }
}

/// Texto de un nombre NetBIOS: 15 bytes rellenos con espacios. Los bytes
/// que no son ASCII se interpretan como Latin-1, que acierta con las
/// letras acentuadas habituales.
fn texto(bytes: &[u8]) -> String {
    bytes
        .iter()
        .map(|b| char::from(*b))
        .filter(|c| !c.is_control())
        .collect::<String>()
        .trim()
        .to_owned()
}

/// Interpreta una respuesta NBSTAT. `None` si el paquete no lo es, está
/// truncado o responde a otra consulta.
pub fn interpretar(datos: &[u8], identificador: u16) -> Option<Respuesta> {
    const CABECERA: usize = 12;
    if datos.len() < CABECERA || datos[..2] != identificador.to_be_bytes() {
        return None;
    }
    // Tiene que ser una respuesta (bit alto de las marcas) con algún registro.
    let respuestas = u16::from_be_bytes([datos[6], datos[7]]);
    if datos[2] & 0x80 == 0 || respuestas == 0 {
        return None;
    }
    // Algunas pilas repiten la pregunta antes de la respuesta.
    let preguntas = u16::from_be_bytes([datos[4], datos[5]]);
    let mut posicion = CABECERA;
    for _ in 0..preguntas {
        posicion = saltar_nombre(datos, posicion)? + 4;
    }
    posicion = saltar_nombre(datos, posicion)?;
    if datos.get(posicion..posicion + 2)? != TIPO_NBSTAT {
        return None;
    }
    // Tipo, clase, vigencia y longitud de los datos: 10 bytes.
    posicion += 10;
    let cuantos = usize::from(*datos.get(posicion)?);
    posicion += 1;
    let nombres = datos.get(posicion..posicion + cuantos * LARGO_NOMBRE)?;

    let mut respuesta = Respuesta::default();
    for entrada in nombres.as_chunks::<LARGO_NOMBRE>().0 {
        let (sufijo, de_grupo) = (entrada[15], entrada[16] & MARCA_DE_GRUPO != 0);
        let nombre = texto(&entrada[..15]);
        if nombre.is_empty() {
            continue;
        }
        match (sufijo, de_grupo) {
            (SUFIJO_PUESTO, false) if respuesta.nombre.is_none() => respuesta.nombre = Some(nombre),
            (SUFIJO_PUESTO, true) if respuesta.grupo.is_none() => respuesta.grupo = Some(nombre),
            (SUFIJO_SERVIDOR, false) => {
                respuesta.servidor_de_ficheros = true;
                // Hay equipos que solo anuncian este nombre.
                respuesta.nombre.get_or_insert(nombre);
            }
            _ => {}
        }
    }
    // Tras los nombres va la MAC del adaptador.
    let fin = posicion + cuantos * LARGO_NOMBRE;
    respuesta.mac = datos
        .get(fin..fin + 6)
        .and_then(|mac| <[u8; 6]>::try_from(mac).ok())
        .filter(|mac| *mac != [0; 6]);
    Some(respuesta)
}

/// Pregunta a `ip` por NetBIOS y espera la respuesta como mucho `espera`.
pub fn consultar(ip: Ipv4Addr, espera: Duration) -> Option<Respuesta> {
    let zocalo = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).ok()?;
    // El identificador solo sirve para casar la respuesta con la pregunta.
    let identificador = u16::from_be_bytes([ip.octets()[2] ^ 0x4A, ip.octets()[3] ^ 0xD1]);
    let destino = SocketAddr::from((ip, PUERTO));
    zocalo.send_to(&consulta(identificador), destino).ok()?;
    let fin = Instant::now() + espera;
    let mut bufer = [0u8; 1024];
    loop {
        let resta = fin.saturating_duration_since(Instant::now());
        if resta.is_zero() {
            return None;
        }
        zocalo.set_read_timeout(Some(resta)).ok()?;
        let (leidos, origen) = zocalo.recv_from(&mut bufer).ok()?;
        // Se descarta cualquier paquete que no venga del equipo preguntado.
        if origen.ip() == ip
            && let Some(respuesta) = interpretar(&bufer[..leidos], identificador)
        {
            return Some(respuesta);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Respuesta de un Windows: tres nombres y la MAC, como en una captura
    /// de red de `nbtstat -A`.
    fn respuesta_windows(identificador: u16) -> Vec<u8> {
        let mut p = Vec::new();
        p.extend_from_slice(&identificador.to_be_bytes());
        // Respuesta autoritativa, sin preguntas, un registro.
        p.extend_from_slice(&[0x84, 0x00, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x00]);
        // Nombre preguntado: el comodín codificado.
        p.push(32);
        p.extend_from_slice(b"CKAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA");
        p.push(0);
        // Tipo NBSTAT, clase IN, vigencia 0, longitud (3 nombres + estadísticas).
        p.extend_from_slice(&[0x00, 0x21, 0x00, 0x01, 0, 0, 0, 0, 0x00, 0x65]);
        p.push(3);
        let mut nombre = |texto: &[u8], sufijo: u8, marcas: [u8; 2]| {
            let mut campo = [b' '; 15];
            campo[..texto.len()].copy_from_slice(texto);
            p.extend_from_slice(&campo);
            p.push(sufijo);
            p.extend_from_slice(&marcas);
        };
        nombre(b"PUESTO-07", 0x00, [0x04, 0x00]);
        nombre(b"JOMAR", 0x00, [0x84, 0x00]);
        nombre(b"PUESTO-07", 0x20, [0x04, 0x00]);
        // MAC y el resto de estadísticas, a ceros.
        p.extend_from_slice(&[0xA8, 0x41, 0xF4, 0x09, 0x81, 0x3E]);
        p.extend_from_slice(&[0u8; 40]);
        p
    }

    #[test]
    fn paquete_de_consulta() {
        let paquete = consulta(0x1234);
        assert_eq!(paquete.len(), 50);
        assert_eq!(&paquete[..12], [0x12, 0x34, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0]);
        // Longitud 32, el comodín codificado como «CK» y relleno de «A».
        assert_eq!(paquete[12], 0x20);
        assert_eq!(&paquete[13..45], b"CKAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA");
        assert_eq!(&paquete[45..], [0x00, 0x00, 0x21, 0x00, 0x01]);
    }

    #[test]
    fn respuesta_de_un_windows() {
        let respuesta = interpretar(&respuesta_windows(0x1234), 0x1234).expect("respuesta válida");
        assert_eq!(
            respuesta,
            Respuesta {
                nombre: Some("PUESTO-07".into()),
                grupo: Some("JOMAR".into()),
                mac: Some([0xA8, 0x41, 0xF4, 0x09, 0x81, 0x3E]),
                servidor_de_ficheros: true,
            }
        );
    }

    #[test]
    fn respuesta_de_un_samba_con_la_mac_a_ceros_y_la_pregunta_repetida() {
        let mut p = vec![0xAB, 0xCD, 0x84, 0x00, 0x00, 0x01, 0x00, 0x01, 0, 0, 0, 0];
        // Pregunta repetida: nombre, tipo y clase.
        p.push(32);
        p.extend_from_slice(b"CKAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA");
        p.extend_from_slice(&[0, 0x00, 0x21, 0x00, 0x01]);
        // Respuesta con el nombre comprimido (puntero a la pregunta).
        p.extend_from_slice(&[0xC0, 0x0C, 0x00, 0x21, 0x00, 0x01, 0, 0, 0, 0, 0x00, 0x2B]);
        p.push(2);
        p.extend_from_slice(b"NAS-ALMACEN    \x20\x04\x00");
        p.extend_from_slice(b"WORKGROUP      \x00\x84\x00");
        p.extend_from_slice(&[0u8; 6]);
        let respuesta = interpretar(&p, 0xABCD).expect("respuesta válida");
        assert_eq!(respuesta.nombre.as_deref(), Some("NAS-ALMACEN"));
        assert_eq!(respuesta.grupo.as_deref(), Some("WORKGROUP"));
        assert_eq!(respuesta.mac, None);
        assert!(respuesta.servidor_de_ficheros);
    }

    #[test]
    fn paquetes_que_no_son_una_respuesta_valida() {
        let buena = respuesta_windows(7);
        // De otra consulta.
        assert_eq!(interpretar(&buena, 8), None);
        // Truncada en cualquier punto: nunca falla, como mucho da menos.
        for largo in 0..buena.len() {
            let _ = interpretar(&buena[..largo], 7);
        }
        assert_eq!(interpretar(&buena[..40], 7), None);
        assert_eq!(interpretar(&buena[..60], 7), None);
        // Sin la MAC al final sigue dando los nombres.
        let sin_mac = interpretar(&buena[..buena.len() - 46], 7).expect("nombres");
        assert_eq!(sin_mac.nombre.as_deref(), Some("PUESTO-07"));
        assert_eq!(sin_mac.mac, None);
        // La propia consulta (no es respuesta) y otro tipo de registro.
        assert_eq!(interpretar(&consulta(7), 7), None);
        let mut otro_tipo = buena.clone();
        otro_tipo[47] = 0x20;
        assert_eq!(interpretar(&otro_tipo, 7), None);
        // Dice traer más nombres de los que caben.
        let mut exagerada = buena;
        exagerada[56] = 200;
        assert_eq!(interpretar(&exagerada, 7), None);
        assert_eq!(interpretar(&[], 7), None);
    }

    #[test]
    fn sin_respuesta_se_agota_la_espera() {
        // Dirección reservada para documentación: nadie contesta.
        let inicio = Instant::now();
        assert_eq!(
            consultar(Ipv4Addr::new(192, 0, 2, 1), Duration::from_millis(150)),
            None
        );
        assert!(inicio.elapsed() < Duration::from_secs(2));
    }
}
