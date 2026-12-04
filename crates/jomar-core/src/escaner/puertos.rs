//! Prueba de puertos TCP y detección de SMB 1.
//!
//! La prueba de un puerto es un intento de conexión normal, que se cierra
//! en cuanto se establece: no se envía nada. La de SMB 1 es la primera
//! pregunta de cualquier cliente antiguo («¿hablas este dialecto?»), sin
//! iniciar sesión ni presentar credenciales.

use std::io::{Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpStream};
use std::time::Duration;

const PUERTO_SMB: u16 = 445;
/// Dialecto de SMB 1 por el que se pregunta.
const DIALECTO: &[u8] = b"NT LM 0.12";
/// Cabeceras de los mensajes: SMB 1 y SMB 2 o posterior.
const MARCA_SMB1: [u8; 4] = [0xFF, b'S', b'M', b'B'];
const MARCA_SMB2: [u8; 4] = [0xFE, b'S', b'M', b'B'];
const ORDEN_NEGOCIAR: u8 = 0x72;
/// Índice de dialecto con el que el servidor dice «ninguno me vale».
const NINGUN_DIALECTO: u16 = 0xFFFF;

/// `true` si el equipo acepta conexiones en ese puerto.
pub fn abierto(ip: Ipv4Addr, puerto: u16, espera: Duration) -> bool {
    TcpStream::connect_timeout(&SocketAddr::from((ip, puerto)), espera).is_ok()
}

/// Mensaje de negociación de SMB 1 que ofrece un único dialecto.
pub fn negociacion_smb1() -> Vec<u8> {
    let mut smb = Vec::new();
    smb.extend_from_slice(&MARCA_SMB1);
    smb.push(ORDEN_NEGOCIAR);
    // Estado (4), marcas (1) y marcas extendidas (2): nombres largos,
    // códigos de error de NT y Unicode, como cualquier cliente.
    smb.extend_from_slice(&[0, 0, 0, 0, 0x18, 0x01, 0xC8]);
    // Proceso (alto), firma, reservado, árbol, proceso, usuario y petición.
    smb.extend_from_slice(&[0; 12]);
    smb.extend_from_slice(&[0xFF, 0xFF, 0xFE, 0xFF, 0, 0, 0, 0]);
    // Sin parámetros; los datos son la lista de dialectos.
    smb.push(0);
    smb.extend_from_slice(&((DIALECTO.len() + 2) as u16).to_le_bytes());
    smb.push(0x02);
    smb.extend_from_slice(DIALECTO);
    smb.push(0);
    // Envoltorio de sesión NetBIOS: tipo 0 y longitud en tres bytes.
    let mut mensaje = vec![0, 0];
    mensaje.extend_from_slice(&(smb.len() as u16).to_be_bytes());
    mensaje.extend(smb);
    mensaje
}

/// Interpreta la respuesta a [`negociacion_smb1`].
///
/// - `Some(true)`: el servidor acepta SMB 1.
/// - `Some(false)`: contesta, pero rechaza el dialecto o solo habla SMB 2.
/// - `None`: la respuesta no se entiende.
pub fn interpretar_smb1(respuesta: &[u8]) -> Option<bool> {
    // Tras los cuatro bytes del envoltorio de sesión va el mensaje SMB.
    let smb = respuesta.get(4..)?;
    let marca = smb.get(..4)?;
    if marca == MARCA_SMB2 {
        return Some(false);
    }
    if marca != MARCA_SMB1 || *smb.get(4)? != ORDEN_NEGOCIAR {
        return None;
    }
    let estado = u32::from_le_bytes(smb.get(5..9)?.try_into().ok()?);
    // La cabecera ocupa 32 bytes; después, el número de parámetros y, en
    // los dos primeros bytes de estos, el dialecto elegido.
    let parametros = *smb.get(32)?;
    if estado != 0 || parametros == 0 {
        return Some(false);
    }
    let elegido = u16::from_le_bytes([*smb.get(33)?, *smb.get(34)?]);
    Some(elegido != NINGUN_DIALECTO)
}

/// Pregunta a un equipo si acepta SMB 1.
///
/// Los Windows actuales lo traen desactivado y cortan la conexión al
/// recibir la pregunta: eso cuenta como «no». `None` si no se pudo
/// conectar.
pub fn smb1(ip: Ipv4Addr, espera: Duration) -> Option<bool> {
    let mut conexion =
        TcpStream::connect_timeout(&SocketAddr::from((ip, PUERTO_SMB)), espera).ok()?;
    conexion.set_read_timeout(Some(espera)).ok()?;
    conexion.set_write_timeout(Some(espera)).ok()?;
    if conexion.write_all(&negociacion_smb1()).is_err() {
        return Some(false);
    }
    let mut respuesta = [0u8; 256];
    match conexion.read(&mut respuesta) {
        // Conexión cerrada sin contestar: no admite el protocolo.
        Ok(0) => Some(false),
        Ok(leidos) => interpretar_smb1(&respuesta[..leidos]),
        Err(error) => match error.kind() {
            std::io::ErrorKind::ConnectionReset | std::io::ErrorKind::ConnectionAborted => {
                Some(false)
            }
            // Sin respuesta a tiempo no se puede afirmar nada.
            _ => None,
        },
    }
}

#[cfg(test)]
mod tests {
    use std::net::TcpListener;

    use super::*;

    /// Respuesta de negociación SMB 1 con el estado y el dialecto dados.
    fn respuesta_smb1(estado: u32, dialecto: u16) -> Vec<u8> {
        let mut smb = MARCA_SMB1.to_vec();
        smb.push(ORDEN_NEGOCIAR);
        smb.extend_from_slice(&estado.to_le_bytes());
        // Resto de la cabecera, hasta los 32 bytes.
        smb.extend_from_slice(&[0x98, 0x01, 0xC8]);
        smb.extend_from_slice(&[0; 20]);
        // 17 parámetros; el primero, el dialecto elegido.
        smb.push(17);
        smb.extend_from_slice(&dialecto.to_le_bytes());
        smb.extend_from_slice(&[0; 40]);
        let mut mensaje = vec![0, 0];
        mensaje.extend_from_slice(&(smb.len() as u16).to_be_bytes());
        mensaje.extend(smb);
        mensaje
    }

    #[test]
    fn mensaje_de_negociacion() {
        let mensaje = negociacion_smb1();
        // Envoltorio de sesión con la longitud del resto.
        assert_eq!(mensaje[0], 0);
        assert_eq!(
            usize::from(u16::from_be_bytes([mensaje[2], mensaje[3]])),
            mensaje.len() - 4
        );
        assert_eq!(mensaje[4..8], MARCA_SMB1);
        assert_eq!(mensaje[8], ORDEN_NEGOCIAR);
        // Cabecera de 32 bytes, cero parámetros y un único dialecto.
        assert_eq!(mensaje[4 + 32], 0);
        assert_eq!(&mensaje[4 + 35..], b"\x02NT LM 0.12\0");
        // Solo se negocia: ni inicio de sesión (0x73) ni conexión a un
        // recurso (0x75).
        assert_eq!(
            mensaje
                .iter()
                .filter(|b| **b == 0x73 || **b == 0x75)
                .count(),
            0
        );
    }

    #[test]
    fn respuestas_a_la_negociacion() {
        // Acepta el dialecto ofrecido (índice 0).
        assert_eq!(interpretar_smb1(&respuesta_smb1(0, 0)), Some(true));
        // Contesta en SMB 1, pero no acepta ningún dialecto.
        assert_eq!(
            interpretar_smb1(&respuesta_smb1(0, NINGUN_DIALECTO)),
            Some(false)
        );
        // Error del servidor.
        assert_eq!(
            interpretar_smb1(&respuesta_smb1(0xC000_00BB, 0)),
            Some(false)
        );
        // Contesta directamente en SMB 2.
        let mut smb2 = vec![0, 0, 0, 64];
        smb2.extend_from_slice(&MARCA_SMB2);
        smb2.extend_from_slice(&[0; 60]);
        assert_eq!(interpretar_smb1(&smb2), Some(false));
        // Basura o respuesta truncada.
        assert_eq!(interpretar_smb1(b"HTTP/1.1 400 Bad Request"), None);
        let buena = respuesta_smb1(0, 0);
        assert_eq!(interpretar_smb1(&buena[..20]), None);
        assert_eq!(interpretar_smb1(&[]), None);
        for corte in 0..buena.len() {
            let _ = interpretar_smb1(&buena[..corte]);
        }
    }

    #[test]
    fn puerto_abierto_y_cerrado_en_el_propio_equipo() {
        let escucha = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).expect("puerto libre");
        let puerto = escucha.local_addr().expect("dirección").port();
        let espera = Duration::from_millis(500);
        assert!(abierto(Ipv4Addr::LOCALHOST, puerto, espera));
        drop(escucha);
        assert!(!abierto(Ipv4Addr::LOCALHOST, puerto, espera));
    }

    #[test]
    fn un_servidor_que_corta_al_oir_smb1_cuenta_como_que_no_lo_admite() {
        // `smb1` siempre pregunta en el 445; aquí se prueba la lectura de
        // la respuesta con un servidor de mentira en otro puerto.
        let escucha = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).expect("puerto libre");
        let puerto = escucha.local_addr().expect("dirección").port();
        let servidor = std::thread::spawn(move || {
            let (mut cliente, _) = escucha.accept().expect("conexión");
            let mut pregunta = [0u8; 128];
            let leidos = cliente.read(&mut pregunta).expect("pregunta");
            // Recibe la negociación entera y cierra sin contestar.
            leidos
        });
        let mut conexion = TcpStream::connect((Ipv4Addr::LOCALHOST, puerto)).expect("conectar");
        conexion.write_all(&negociacion_smb1()).expect("enviar");
        let mut respuesta = [0u8; 16];
        assert_eq!(conexion.read(&mut respuesta).unwrap_or(0), 0);
        assert_eq!(servidor.join().expect("servidor"), negociacion_smb1().len());
    }
}
