//! Consulta IPP `Get-Printer-Attributes`: lo que una impresora cuenta de sí
//! misma por el puerto 631, para las que no contestan por SNMP.
//!
//! Es una operación de solo lectura del protocolo de impresión; no se
//! envía ningún trabajo ni se cambia nada. Va por HTTP sin cifrar.

use std::io::{Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpStream};
use std::time::Duration;

use super::snmp::nivel_pct;
use super::{Consumible, DatosImpresora};

const PUERTO: u16 = 631;
/// Rutas donde las impresoras suelen publicar su servicio IPP.
const RUTAS: [&str; 2] = ["/ipp/print", "/ipp"];
/// Tope de la respuesta que se lee.
const MAXIMO_RESPUESTA: usize = 64 * 1024;

const OPERACION_GET_PRINTER_ATTRIBUTES: u16 = 0x000B;
// Etiquetas de grupo y de valor.
const GRUPO_OPERACION: u8 = 0x01;
const FIN_DE_ATRIBUTOS: u8 = 0x03;
const TIPO_ENTERO: u8 = 0x21;
const TIPO_PALABRA_CLAVE: u8 = 0x44;
const TIPO_URI: u8 = 0x45;
const TIPO_JUEGO_DE_CARACTERES: u8 = 0x47;
const TIPO_IDIOMA: u8 = 0x48;
/// Por debajo de este valor, la etiqueta abre un grupo y no un atributo.
const PRIMER_TIPO_DE_VALOR: u8 = 0x10;

/// Atributos que se piden.
const PEDIDOS: [&str; 6] = [
    "printer-make-and-model",
    "printer-name",
    "printer-info",
    "marker-names",
    "marker-levels",
    "printer-device-id",
];

fn atributo(tipo: u8, nombre: &str, valor: &[u8], salida: &mut Vec<u8>) {
    salida.push(tipo);
    salida.extend_from_slice(&(nombre.len() as u16).to_be_bytes());
    salida.extend_from_slice(nombre.as_bytes());
    salida.extend_from_slice(&(valor.len() as u16).to_be_bytes());
    salida.extend_from_slice(valor);
}

/// Cuerpo IPP de la consulta `Get-Printer-Attributes`.
pub fn peticion(uri: &str) -> Vec<u8> {
    // Versión 1.1, operación y número de petición.
    let mut cuerpo = vec![0x01, 0x01];
    cuerpo.extend_from_slice(&OPERACION_GET_PRINTER_ATTRIBUTES.to_be_bytes());
    cuerpo.extend_from_slice(&1u32.to_be_bytes());
    cuerpo.push(GRUPO_OPERACION);
    atributo(
        TIPO_JUEGO_DE_CARACTERES,
        "attributes-charset",
        b"utf-8",
        &mut cuerpo,
    );
    atributo(
        TIPO_IDIOMA,
        "attributes-natural-language",
        b"en",
        &mut cuerpo,
    );
    atributo(TIPO_URI, "printer-uri", uri.as_bytes(), &mut cuerpo);
    // Lista de valores: el primero lleva el nombre y los demás van sin él.
    for (indice, pedido) in PEDIDOS.iter().enumerate() {
        let nombre = if indice == 0 {
            "requested-attributes"
        } else {
            ""
        };
        atributo(TIPO_PALABRA_CLAVE, nombre, pedido.as_bytes(), &mut cuerpo);
    }
    cuerpo.push(FIN_DE_ATRIBUTOS);
    cuerpo
}

/// Un atributo IPP: su nombre y sus valores, cada uno con su tipo.
pub type Atributo = (String, Vec<(u8, Vec<u8>)>);

/// Atributos de una respuesta IPP: nombre y sus valores (tipo y bytes).
/// `None` si el cuerpo no es IPP o la impresora devuelve un error.
pub fn atributos(cuerpo: &[u8]) -> Option<Vec<Atributo>> {
    // Versión (2), estado (2) y número de petición (4).
    let estado = u16::from_be_bytes([*cuerpo.get(2)?, *cuerpo.get(3)?]);
    // Los estados de éxito van de 0x0000 a 0x00FF.
    if estado > 0x00FF {
        return None;
    }
    let mut resto = cuerpo.get(8..)?;
    let mut lista: Vec<Atributo> = Vec::new();
    while let Some((&etiqueta, siguiente)) = resto.split_first() {
        if etiqueta == FIN_DE_ATRIBUTOS {
            break;
        }
        if etiqueta < PRIMER_TIPO_DE_VALOR {
            resto = siguiente;
            continue;
        }
        let largo_nombre = usize::from(u16::from_be_bytes([
            *siguiente.first()?,
            *siguiente.get(1)?,
        ]));
        let nombre = siguiente.get(2..2 + largo_nombre)?;
        let tras_nombre = &siguiente[2 + largo_nombre..];
        let largo_valor = usize::from(u16::from_be_bytes([
            *tras_nombre.first()?,
            *tras_nombre.get(1)?,
        ]));
        let valor = tras_nombre.get(2..2 + largo_valor)?.to_vec();
        resto = &tras_nombre[2 + largo_valor..];
        if nombre.is_empty() {
            // Otro valor del atributo anterior.
            lista.last_mut()?.1.push((etiqueta, valor));
        } else {
            lista.push((
                String::from_utf8_lossy(nombre).into_owned(),
                vec![(etiqueta, valor)],
            ));
        }
    }
    Some(lista)
}

fn texto(valor: &[u8]) -> String {
    String::from_utf8_lossy(valor)
        .chars()
        .filter(|c| !c.is_control())
        .collect::<String>()
        .trim()
        .to_owned()
}

/// Campo de un identificador de dispositivo IEEE 1284
/// (`MFG:HP;MDL:LaserJet;SN:ABC123;`).
fn campo_1284(identificador: &str, claves: &[&str]) -> String {
    identificador
        .split(';')
        .filter_map(|par| par.split_once(':'))
        .find(|(clave, _)| claves.contains(&clave.trim().to_ascii_uppercase().as_str()))
        .map(|(_, valor)| valor.trim().to_owned())
        .unwrap_or_default()
}

/// Convierte los atributos de la respuesta en los datos de la impresora.
pub fn interpretar(cuerpo: &[u8]) -> Option<DatosImpresora> {
    let lista = atributos(cuerpo)?;
    let valores = |nombre: &str| {
        lista
            .iter()
            .find(|(n, _)| n == nombre)
            .map(|(_, valores)| valores.as_slice())
            .unwrap_or_default()
    };
    let primero = |nombre: &str| {
        valores(nombre)
            .first()
            .map(|(_, v)| texto(v))
            .unwrap_or_default()
    };
    let modelo = primero("printer-make-and-model");
    let identificador = primero("printer-device-id");
    let nombre = [primero("printer-name"), primero("printer-info")]
        .into_iter()
        .find(|n| !n.is_empty())
        .unwrap_or_default();
    if modelo.is_empty() && nombre.is_empty() && identificador.is_empty() {
        return None;
    }
    let niveles: Vec<Option<i64>> = valores("marker-levels")
        .iter()
        .map(|(tipo, valor)| {
            let bytes: [u8; 4] = valor.as_slice().try_into().ok()?;
            (*tipo == TIPO_ENTERO).then(|| i64::from(i32::from_be_bytes(bytes)))
        })
        .collect();
    let consumibles = valores("marker-names")
        .iter()
        .enumerate()
        .map(|(indice, (_, valor))| Consumible {
            descripcion: texto(valor),
            // En IPP el nivel ya es un porcentaje; los negativos significan
            // lo mismo que en SNMP.
            nivel_pct: niveles
                .get(indice)
                .copied()
                .flatten()
                .and_then(|nivel| nivel_pct(nivel, 100)),
        })
        .filter(|c| !c.descripcion.is_empty())
        .collect();
    Some(DatosImpresora {
        origen: "IPP".to_owned(),
        descripcion: String::new(),
        nombre,
        modelo: if modelo.is_empty() {
            campo_1284(&identificador, &["MDL", "MODEL"])
        } else {
            modelo
        },
        serie: campo_1284(&identificador, &["SN", "SERN", "SERIALNUMBER"]),
        consumibles,
    })
}

/// Separa el cuerpo de una respuesta HTTP y deshace la codificación por
/// trozos si la lleva. `None` si la respuesta no es un 200.
pub fn cuerpo_http(respuesta: &[u8]) -> Option<Vec<u8>> {
    let fin = respuesta.windows(4).position(|v| v == b"\r\n\r\n")?;
    let cabeceras = String::from_utf8_lossy(&respuesta[..fin]).to_ascii_lowercase();
    let estado = cabeceras.lines().next()?.split_whitespace().nth(1)?;
    if estado != "200" {
        return None;
    }
    let cuerpo = &respuesta[fin + 4..];
    if !cabeceras.contains("transfer-encoding: chunked") {
        return Some(cuerpo.to_vec());
    }
    let mut completo = Vec::new();
    let mut resto = cuerpo;
    loop {
        let fin_de_linea = resto.windows(2).position(|v| v == b"\r\n")?;
        let linea = std::str::from_utf8(&resto[..fin_de_linea]).ok()?;
        // El tamaño va en hexadecimal y puede llevar extensiones tras «;».
        let largo = usize::from_str_radix(linea.split(';').next()?.trim(), 16).ok()?;
        resto = &resto[fin_de_linea + 2..];
        if largo == 0 {
            return Some(completo);
        }
        completo.extend_from_slice(resto.get(..largo)?);
        resto = resto.get(largo + 2..)?;
    }
}

fn intercambiar(ip: Ipv4Addr, ruta: &str, espera: Duration) -> Option<Vec<u8>> {
    let mut conexion = TcpStream::connect_timeout(&SocketAddr::from((ip, PUERTO)), espera).ok()?;
    conexion.set_read_timeout(Some(espera)).ok()?;
    conexion.set_write_timeout(Some(espera)).ok()?;
    let cuerpo = peticion(&format!("ipp://{ip}:{PUERTO}{ruta}"));
    let cabecera = format!(
        "POST {ruta} HTTP/1.1\r\nHost: {ip}:{PUERTO}\r\nContent-Type: application/ipp\r\n\
         Content-Length: {}\r\nConnection: close\r\n\r\n",
        cuerpo.len()
    );
    conexion.write_all(cabecera.as_bytes()).ok()?;
    conexion.write_all(&cuerpo).ok()?;
    let mut respuesta = Vec::new();
    let mut bufer = [0u8; 4096];
    // Hasta que la impresora cierre, se agote la espera o sea demasiado.
    while respuesta.len() < MAXIMO_RESPUESTA {
        match conexion.read(&mut bufer) {
            Ok(0) | Err(_) => break,
            Ok(leidos) => respuesta.extend_from_slice(&bufer[..leidos]),
        }
    }
    cuerpo_http(&respuesta)
}

/// Pregunta a una impresora por IPP. `None` si no contesta o no es una
/// impresora.
pub fn consultar_impresora(ip: Ipv4Addr, espera: Duration) -> Option<DatosImpresora> {
    RUTAS
        .iter()
        .find_map(|ruta| interpretar(&intercambiar(ip, ruta, espera)?))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Respuesta IPP de una impresora con dos consumibles.
    fn respuesta_ipp() -> Vec<u8> {
        // Versión 1.1, «successful-ok», petición 1, grupo de operación.
        let mut c = vec![0x01, 0x01, 0x00, 0x00, 0, 0, 0, 1, GRUPO_OPERACION];
        atributo(
            TIPO_JUEGO_DE_CARACTERES,
            "attributes-charset",
            b"utf-8",
            &mut c,
        );
        // Grupo de atributos de la impresora.
        c.push(0x04);
        atributo(
            0x41,
            "printer-make-and-model",
            b"Brother HL-L2350DW series",
            &mut c,
        );
        atributo(0x42, "printer-name", "Almacén".as_bytes(), &mut c);
        atributo(0x42, "marker-names", b"Black Toner Cartridge", &mut c);
        atributo(0x42, "", b"Drum Unit", &mut c);
        atributo(0x42, "", b"Waste", &mut c);
        atributo(TIPO_ENTERO, "marker-levels", &9i32.to_be_bytes(), &mut c);
        atributo(TIPO_ENTERO, "", &80i32.to_be_bytes(), &mut c);
        atributo(TIPO_ENTERO, "", &(-2i32).to_be_bytes(), &mut c);
        atributo(
            0x41,
            "printer-device-id",
            b"MFG:Brother;CMD:PJL,PCL;MDL:HL-L2350DW series;CLS:PRINTER;SN:E78098K1N123456;",
            &mut c,
        );
        c.push(FIN_DE_ATRIBUTOS);
        c
    }

    #[test]
    fn peticion_de_atributos() {
        let cuerpo = peticion("ipp://192.168.1.50:631/ipp/print");
        // Versión 1.1, Get-Printer-Attributes, petición 1, grupo de operación.
        assert_eq!(&cuerpo[..9], [0x01, 0x01, 0x00, 0x0B, 0, 0, 0, 1, 0x01]);
        assert_eq!(cuerpo.last(), Some(&FIN_DE_ATRIBUTOS));
        // Se puede leer con el mismo analizador que las respuestas.
        let lista = atributos(&cuerpo).expect("bien formada");
        let nombres: Vec<&str> = lista.iter().map(|(n, _)| n.as_str()).collect();
        assert_eq!(
            nombres,
            [
                "attributes-charset",
                "attributes-natural-language",
                "printer-uri",
                "requested-attributes"
            ]
        );
        assert_eq!(lista[2].1[0].1, b"ipp://192.168.1.50:631/ipp/print");
        assert_eq!(lista[3].1.len(), PEDIDOS.len());
        // Es una consulta: ningún atributo de trabajo ni de documento.
        assert!(!cuerpo.windows(3).any(|v| v == b"job"));
    }

    #[test]
    fn datos_de_una_impresora() {
        let datos = interpretar(&respuesta_ipp()).expect("impresora");
        assert_eq!(datos.origen, "IPP");
        assert_eq!(datos.modelo, "Brother HL-L2350DW series");
        assert_eq!(datos.nombre, "Almacén");
        assert_eq!(datos.serie, "E78098K1N123456");
        assert_eq!(
            datos.consumibles,
            [
                Consumible {
                    descripcion: "Black Toner Cartridge".into(),
                    nivel_pct: Some(9),
                },
                Consumible {
                    descripcion: "Drum Unit".into(),
                    nivel_pct: Some(80),
                },
                // Nivel desconocido.
                Consumible {
                    descripcion: "Waste".into(),
                    nivel_pct: None,
                },
            ]
        );
    }

    #[test]
    fn respuestas_de_error_o_que_no_son_de_una_impresora() {
        // «client-error-not-found».
        let mut error = respuesta_ipp();
        error[2] = 0x04;
        error[3] = 0x06;
        assert_eq!(interpretar(&error), None);
        // Bien formada pero sin nada que identifique a una impresora.
        let mut vacia = vec![0x01, 0x01, 0, 0, 0, 0, 0, 1, GRUPO_OPERACION];
        atributo(
            TIPO_JUEGO_DE_CARACTERES,
            "attributes-charset",
            b"utf-8",
            &mut vacia,
        );
        vacia.push(FIN_DE_ATRIBUTOS);
        assert_eq!(interpretar(&vacia), None);
        // Truncada en cualquier punto: nunca falla.
        let buena = respuesta_ipp();
        for corte in 0..buena.len() {
            let _ = interpretar(&buena[..corte]);
        }
        assert_eq!(interpretar(&buena[..6]), None);
        assert_eq!(interpretar(b"<html>no es IPP</html>"), None);
    }

    #[test]
    fn el_modelo_y_la_serie_salen_del_identificador_si_hace_falta() {
        let mut c = vec![0x01, 0x01, 0, 0, 0, 0, 0, 1, 0x04];
        atributo(
            0x41,
            "printer-device-id",
            b"MFG:HP;MODEL:LaserJet M507;SERN:PHBB123456;",
            &mut c,
        );
        c.push(FIN_DE_ATRIBUTOS);
        let datos = interpretar(&c).expect("impresora");
        assert_eq!(
            (datos.modelo.as_str(), datos.serie.as_str()),
            ("LaserJet M507", "PHBB123456")
        );
        assert_eq!(campo_1284("MFG:HP;MDL:X", &["SN"]), "");
    }

    #[test]
    fn cuerpo_de_la_respuesta_http() {
        let simple = b"HTTP/1.1 200 OK\r\nContent-Type: application/ipp\r\n\r\n\x01\x01ABC";
        assert_eq!(cuerpo_http(simple).as_deref(), Some(&b"\x01\x01ABC"[..]));
        let troceada =
            b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n3\r\n\x01\x01A\r\n2;x=y\r\nBC\r\n0\r\n\r\n";
        assert_eq!(cuerpo_http(troceada).as_deref(), Some(&b"\x01\x01ABC"[..]));
        // Errores HTTP, trozos incompletos y basura.
        assert_eq!(cuerpo_http(b"HTTP/1.1 404 Not Found\r\n\r\n"), None);
        assert_eq!(cuerpo_http(b"HTTP/1.1 426 Upgrade Required\r\n\r\n"), None);
        assert_eq!(
            cuerpo_http(b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n9\r\nABC"),
            None
        );
        assert_eq!(cuerpo_http(b"sin cabeceras"), None);
        assert_eq!(cuerpo_http(b""), None);
    }
}
