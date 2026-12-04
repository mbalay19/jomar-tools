//! Cliente SNMP mínimo, de **solo lectura**, para preguntar a una
//! impresora qué es y cuánto consumible le queda.
//!
//! Solo existen las operaciones `GetRequest` y `GetNextRequest` de SNMP v1
//! y v2c: en este módulo no hay forma de construir un `SetRequest`. La
//! única comunidad que se prueba es la que se le pasa.

use std::net::{Ipv4Addr, SocketAddr, UdpSocket};
use std::time::Duration;

use super::{Consumible, DatosImpresora};

const PUERTO: u16 = 161;
/// Consumibles que se leen como mucho de una impresora.
const MAXIMO_CONSUMIBLES: usize = 24;

// Etiquetas BER.
const ENTERO: u8 = 0x02;
const CADENA: u8 = 0x04;
const NULO: u8 = 0x05;
const IDENTIFICADOR: u8 = 0x06;
const SECUENCIA: u8 = 0x30;
const PDU_GET: u8 = 0xA0;
const PDU_GETNEXT: u8 = 0xA1;
const PDU_RESPUESTA: u8 = 0xA2;

// Objetos que se consultan.
const SYS_DESCR: [u32; 9] = [1, 3, 6, 1, 2, 1, 1, 1, 0];
const SYS_NAME: [u32; 9] = [1, 3, 6, 1, 2, 1, 1, 5, 0];
/// Descripción del dispositivo (el modelo), del MIB de recursos del equipo.
const HR_DEVICE_DESCR: [u32; 12] = [1, 3, 6, 1, 2, 1, 25, 3, 2, 1, 3, 1];
/// Número de serie, del MIB de impresoras.
const PRT_SERIE: [u32; 12] = [1, 3, 6, 1, 2, 1, 43, 5, 1, 1, 17, 1];
/// Columnas de la tabla de consumibles: descripción, capacidad y nivel.
const PRT_CONSUMIBLE: [u32; 10] = [1, 3, 6, 1, 2, 1, 43, 11, 1, 1];
const COLUMNA_DESCRIPCION: u32 = 6;
const COLUMNA_CAPACIDAD: u32 = 8;
const COLUMNA_NIVEL: u32 = 9;

/// Operaciones admitidas. No hay más.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Operacion {
    Get,
    GetNext,
}

/// Valor de un objeto en una respuesta.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Valor {
    Entero(i64),
    Texto(Vec<u8>),
    Identificador(Vec<u32>),
    /// El dispositivo no tiene ese objeto, o se acabó la tabla.
    Ausente,
}

impl Valor {
    fn texto(&self) -> Option<String> {
        match self {
            Self::Texto(bytes) => {
                // Lo habitual es ASCII; si no es UTF-8 válido, Latin-1.
                let texto = String::from_utf8(bytes.clone())
                    .unwrap_or_else(|_| bytes.iter().map(|b| char::from(*b)).collect());
                let texto: String = texto.chars().filter(|c| !c.is_control()).collect();
                let texto = texto.trim();
                (!texto.is_empty()).then(|| texto.to_owned())
            }
            _ => None,
        }
    }

    fn entero(&self) -> Option<i64> {
        match self {
            Self::Entero(n) => Some(*n),
            _ => None,
        }
    }
}

fn longitud(n: usize, salida: &mut Vec<u8>) {
    if n < 0x80 {
        salida.push(n as u8);
    } else if n <= 0xFF {
        salida.extend_from_slice(&[0x81, n as u8]);
    } else {
        salida.extend_from_slice(&[0x82, (n >> 8) as u8, n as u8]);
    }
}

fn tlv(etiqueta: u8, contenido: &[u8]) -> Vec<u8> {
    let mut salida = vec![etiqueta];
    longitud(contenido.len(), &mut salida);
    salida.extend_from_slice(contenido);
    salida
}

/// Entero en complemento a dos con los bytes justos.
fn entero(valor: i64) -> Vec<u8> {
    let bytes = valor.to_be_bytes();
    let mut desde = 0;
    while desde < 7
        && ((bytes[desde] == 0x00 && bytes[desde + 1] & 0x80 == 0)
            || (bytes[desde] == 0xFF && bytes[desde + 1] & 0x80 != 0))
    {
        desde += 1;
    }
    tlv(ENTERO, &bytes[desde..])
}

fn identificador(arcos: &[u32]) -> Vec<u8> {
    let mut contenido = Vec::new();
    // Los dos primeros arcos comparten un byte.
    if let [primero, segundo, ..] = arcos {
        contenido.push((primero * 40 + segundo) as u8);
    }
    for arco in arcos.iter().skip(2) {
        // Base 128, con el bit alto en todos los bytes menos el último.
        let mut grupos = vec![(arco & 0x7F) as u8];
        let mut resto = arco >> 7;
        while resto > 0 {
            grupos.push((resto & 0x7F) as u8 | 0x80);
            resto >>= 7;
        }
        contenido.extend(grupos.iter().rev());
    }
    tlv(IDENTIFICADOR, &contenido)
}

/// Mensaje de consulta para los objetos indicados.
pub fn peticion(
    operacion: Operacion,
    v2c: bool,
    comunidad: &str,
    numero: i32,
    objetos: &[&[u32]],
) -> Vec<u8> {
    let enlaces: Vec<u8> = objetos
        .iter()
        .flat_map(|objeto| {
            let mut enlace = identificador(objeto);
            enlace.extend_from_slice(&[NULO, 0]);
            tlv(SECUENCIA, &enlace)
        })
        .collect();
    let mut pdu = entero(i64::from(numero));
    // Estado e índice de error: a cero en una consulta.
    pdu.extend(entero(0));
    pdu.extend(entero(0));
    pdu.extend(tlv(SECUENCIA, &enlaces));
    let mut mensaje = entero(i64::from(v2c));
    mensaje.extend(tlv(CADENA, comunidad.as_bytes()));
    mensaje.extend(tlv(
        match operacion {
            Operacion::Get => PDU_GET,
            Operacion::GetNext => PDU_GETNEXT,
        },
        &pdu,
    ));
    tlv(SECUENCIA, &mensaje)
}

/// Lee elementos BER de un bloque de bytes sin fiarse de sus longitudes.
struct Lector<'a> {
    datos: &'a [u8],
}

impl<'a> Lector<'a> {
    fn siguiente(&mut self) -> Option<(u8, &'a [u8])> {
        let (&etiqueta, resto) = self.datos.split_first()?;
        let (&primero, resto) = resto.split_first()?;
        let (largo, resto) = match primero {
            n if n < 0x80 => (usize::from(n), resto),
            0x81 => (usize::from(*resto.first()?), resto.get(1..)?),
            0x82 => (
                usize::from(*resto.first()?) << 8 | usize::from(*resto.get(1)?),
                resto.get(2..)?,
            ),
            _ => return None,
        };
        let contenido = resto.get(..largo)?;
        self.datos = &resto[largo..];
        Some((etiqueta, contenido))
    }

    fn con_etiqueta(&mut self, esperada: u8) -> Option<&'a [u8]> {
        let (etiqueta, contenido) = self.siguiente()?;
        (etiqueta == esperada).then_some(contenido)
    }
}

fn leer_entero(contenido: &[u8], con_signo: bool) -> Option<i64> {
    // Un contador de 64 bits con el bit alto a uno lleva un cero delante.
    let contenido = match contenido {
        [0, resto @ ..] if resto.len() == 8 => resto,
        otro => otro,
    };
    if contenido.is_empty() || contenido.len() > 8 {
        return None;
    }
    let negativo = con_signo && contenido[0] & 0x80 != 0;
    let mut valor: i64 = if negativo { -1 } else { 0 };
    for byte in contenido {
        valor = valor.checked_shl(8)? | i64::from(*byte);
    }
    Some(valor)
}

fn leer_identificador(contenido: &[u8]) -> Option<Vec<u32>> {
    let (&primero, resto) = contenido.split_first()?;
    let mut arcos = vec![u32::from(primero / 40), u32::from(primero % 40)];
    let mut actual = 0u32;
    for byte in resto {
        actual = actual.checked_shl(7)? | u32::from(byte & 0x7F);
        if byte & 0x80 == 0 {
            arcos.push(actual);
            actual = 0;
        }
    }
    Some(arcos)
}

/// Interpreta una respuesta. `None` si no es una respuesta válida a la
/// consulta `numero`. Un error del dispositivo (objeto inexistente en SNMP v1)
/// da una lista vacía.
pub fn respuesta(datos: &[u8], numero: i32) -> Option<Vec<(Vec<u32>, Valor)>> {
    let mut mensaje = Lector {
        datos: Lector { datos }.con_etiqueta(SECUENCIA)?,
    };
    mensaje.con_etiqueta(ENTERO)?;
    mensaje.con_etiqueta(CADENA)?;
    let mut pdu = Lector {
        datos: mensaje.con_etiqueta(PDU_RESPUESTA)?,
    };
    if leer_entero(pdu.con_etiqueta(ENTERO)?, true)? != i64::from(numero) {
        return None;
    }
    let error = leer_entero(pdu.con_etiqueta(ENTERO)?, true)?;
    pdu.con_etiqueta(ENTERO)?;
    if error != 0 {
        return Some(Vec::new());
    }
    let mut enlaces = Lector {
        datos: pdu.con_etiqueta(SECUENCIA)?,
    };
    let mut valores = Vec::new();
    while let Some((etiqueta, contenido)) = enlaces.siguiente() {
        if etiqueta != SECUENCIA {
            return None;
        }
        let mut enlace = Lector { datos: contenido };
        let objeto = leer_identificador(enlace.con_etiqueta(IDENTIFICADOR)?)?;
        let (tipo, contenido) = enlace.siguiente()?;
        let valor = match tipo {
            ENTERO => Valor::Entero(leer_entero(contenido, true)?),
            // Contadores, medidores y tiempos: enteros sin signo.
            0x41..=0x43 | 0x46 => Valor::Entero(leer_entero(contenido, false)?),
            CADENA => Valor::Texto(contenido.to_vec()),
            IDENTIFICADOR => Valor::Identificador(leer_identificador(contenido)?),
            // Nulo, «no existe el objeto», «no existe la instancia» y
            // «fin de la tabla».
            _ => Valor::Ausente,
        };
        valores.push((objeto, valor));
    }
    Some(valores)
}

/// Porcentaje que queda de un consumible. El MIB de impresoras usa
/// valores negativos para «sin límite», «desconocido» y «queda algo»: en
/// esos casos no hay porcentaje que dar.
pub fn nivel_pct(nivel: i64, capacidad: i64) -> Option<u8> {
    (nivel >= 0 && capacidad > 0)
        .then(|| (nivel.saturating_mul(100) / capacidad).clamp(0, 100) as u8)
}

/// Conversación con el servicio SNMP de un equipo.
struct Cliente {
    zocalo: UdpSocket,
    comunidad: String,
    v2c: bool,
    numero: i32,
}

impl Cliente {
    fn conectar(ip: Ipv4Addr, comunidad: &str, espera: Duration) -> Option<Self> {
        let zocalo = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).ok()?;
        // «Conectado», el zócalo solo acepta respuestas de ese equipo.
        zocalo.connect(SocketAddr::from((ip, PUERTO))).ok()?;
        zocalo.set_read_timeout(Some(espera)).ok()?;
        Some(Self {
            zocalo,
            comunidad: comunidad.to_owned(),
            v2c: true,
            numero: 0x4A00,
        })
    }

    fn pedir(
        &mut self,
        operacion: Operacion,
        objetos: &[&[u32]],
    ) -> Option<Vec<(Vec<u32>, Valor)>> {
        self.numero += 1;
        let mensaje = peticion(operacion, self.v2c, &self.comunidad, self.numero, objetos);
        let mut bufer = [0u8; 2048];
        // UDP puede perder un paquete: un reintento.
        for _ in 0..2 {
            self.zocalo.send(&mensaje).ok()?;
            while let Ok(leidos) = self.zocalo.recv(&mut bufer) {
                if let Some(valores) = respuesta(&bufer[..leidos], self.numero) {
                    return Some(valores);
                }
            }
        }
        None
    }

    fn uno(&mut self, objeto: &[u32]) -> Option<Valor> {
        self.pedir(Operacion::Get, &[objeto])?
            .into_iter()
            .next()
            .map(|(_, valor)| valor)
    }
}

/// Pregunta a una impresora por SNMP. `None` si no contesta con esa
/// comunidad.
pub fn consultar_impresora(
    ip: Ipv4Addr,
    comunidad: &str,
    espera: Duration,
) -> Option<DatosImpresora> {
    let mut cliente = Cliente::conectar(ip, comunidad, espera)?;
    // Primero v2c; si no contesta, v1 (impresoras antiguas).
    let descripcion = match cliente.uno(&SYS_DESCR) {
        Some(valor) => valor,
        None => {
            cliente.v2c = false;
            cliente.uno(&SYS_DESCR)?
        }
    };
    let texto = |valor: Option<Valor>| valor.and_then(|v| v.texto()).unwrap_or_default();
    let mut datos = DatosImpresora {
        origen: "SNMP".to_owned(),
        descripcion: texto(Some(descripcion)),
        nombre: texto(cliente.uno(&SYS_NAME)),
        modelo: texto(cliente.uno(&HR_DEVICE_DESCR)),
        serie: texto(cliente.uno(&PRT_SERIE)),
        consumibles: Vec::new(),
    };

    // Se recorre la columna de descripciones de la tabla de consumibles.
    let mut columna = PRT_CONSUMIBLE.to_vec();
    columna.push(COLUMNA_DESCRIPCION);
    let mut actual = columna.clone();
    while datos.consumibles.len() < MAXIMO_CONSUMIBLES {
        let Some((objeto, valor)) = cliente
            .pedir(Operacion::GetNext, &[&actual])
            .and_then(|valores| valores.into_iter().next())
        else {
            break;
        };
        // Fuera de la columna, o sin avanzar: se acabó la tabla.
        if !objeto.starts_with(&columna) || objeto <= actual {
            break;
        }
        let fila = &objeto[columna.len()..];
        let de_columna = |numero: u32| {
            let mut oid = PRT_CONSUMIBLE.to_vec();
            oid.push(numero);
            oid.extend_from_slice(fila);
            oid
        };
        let (capacidad, nivel) = (de_columna(COLUMNA_CAPACIDAD), de_columna(COLUMNA_NIVEL));
        let niveles = cliente
            .pedir(Operacion::Get, &[&capacidad, &nivel])
            .unwrap_or_default();
        let entero_de = |oid: &Vec<u32>| {
            niveles
                .iter()
                .find(|(objeto, _)| objeto == oid)
                .and_then(|(_, valor)| valor.entero())
        };
        if let Some(descripcion) = valor.texto() {
            datos.consumibles.push(Consumible {
                descripcion,
                nivel_pct: entero_de(&nivel)
                    .zip(entero_de(&capacidad))
                    .and_then(|(nivel, capacidad)| nivel_pct(nivel, capacidad)),
            });
        }
        actual = objeto;
    }
    Some(datos)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Consulta de `sysDescr` con la comunidad «public», byte a byte como
    /// la envía cualquier gestor SNMP v2c.
    const CONSULTA_SYS_DESCR: [u8; 40] = [
        0x30, 0x26, 0x02, 0x01, 0x01, 0x04, 0x06, b'p', b'u', b'b', b'l', b'i', b'c', 0xA0, 0x19,
        0x02, 0x01, 0x01, 0x02, 0x01, 0x00, 0x02, 0x01, 0x00, 0x30, 0x0E, 0x30, 0x0C, 0x06, 0x08,
        0x2B, 0x06, 0x01, 0x02, 0x01, 0x01, 0x01, 0x00, 0x05, 0x00,
    ];

    /// Respuesta de una impresora a esa consulta: `sysDescr` = «HP LaserJet».
    const RESPUESTA_SYS_DESCR: [u8; 51] = [
        0x30, 0x31, 0x02, 0x01, 0x01, 0x04, 0x06, b'p', b'u', b'b', b'l', b'i', b'c', 0xA2, 0x24,
        0x02, 0x01, 0x01, 0x02, 0x01, 0x00, 0x02, 0x01, 0x00, 0x30, 0x19, 0x30, 0x17, 0x06, 0x08,
        0x2B, 0x06, 0x01, 0x02, 0x01, 0x01, 0x01, 0x00, 0x04, 0x0B, b'H', b'P', b' ', b'L', b'a',
        b's', b'e', b'r', b'J', b'e', b't',
    ];

    /// Construye una respuesta con los enlaces dados, para los casos que
    /// no merecen una captura a mano.
    fn respuesta_con(numero: i32, error: i64, enlaces: &[(&[u32], u8, &[u8])]) -> Vec<u8> {
        let lista: Vec<u8> = enlaces
            .iter()
            .flat_map(|(objeto, tipo, contenido)| {
                let mut enlace = identificador(objeto);
                enlace.extend(tlv(*tipo, contenido));
                tlv(SECUENCIA, &enlace)
            })
            .collect();
        let mut pdu = entero(i64::from(numero));
        pdu.extend(entero(error));
        pdu.extend(entero(0));
        pdu.extend(tlv(SECUENCIA, &lista));
        let mut mensaje = entero(1);
        mensaje.extend(tlv(CADENA, b"public"));
        mensaje.extend(tlv(PDU_RESPUESTA, &pdu));
        tlv(SECUENCIA, &mensaje)
    }

    #[test]
    fn la_consulta_coincide_byte_a_byte_con_la_de_referencia() {
        assert_eq!(
            peticion(Operacion::Get, true, "public", 1, &[&SYS_DESCR]),
            CONSULTA_SYS_DESCR
        );
        // GetNext y SNMP v1 solo cambian la etiqueta del PDU y la versión.
        let siguiente = peticion(Operacion::GetNext, false, "public", 1, &[&SYS_DESCR]);
        assert_eq!(siguiente[4], 0x00);
        assert_eq!(siguiente[13], PDU_GETNEXT);
        assert_eq!(siguiente[14..], CONSULTA_SYS_DESCR[14..]);
    }

    #[test]
    fn solo_se_construyen_operaciones_de_lectura() {
        // La etiqueta del PDU es siempre la de Get o la de GetNext; la de
        // SetRequest (0xA3) no puede salir de este módulo.
        for operacion in [Operacion::Get, Operacion::GetNext] {
            for v2c in [true, false] {
                let mensaje = peticion(operacion, v2c, "public", 7, &[&SYS_NAME, &PRT_SERIE]);
                assert!(
                    [PDU_GET, PDU_GETNEXT].contains(&mensaje[13]),
                    "{:#04X}",
                    mensaje[13]
                );
                // Y todos los valores van nulos: no se envía ningún dato.
                assert_eq!(mensaje[mensaje.len() - 2..], [NULO, 0]);
            }
        }
    }

    #[test]
    fn respuesta_de_referencia() {
        let valores = respuesta(&RESPUESTA_SYS_DESCR, 1).expect("respuesta válida");
        assert_eq!(
            valores,
            [(SYS_DESCR.to_vec(), Valor::Texto(b"HP LaserJet".to_vec()))]
        );
        assert_eq!(valores[0].1.texto().as_deref(), Some("HP LaserJet"));
        // De otra consulta.
        assert_eq!(respuesta(&RESPUESTA_SYS_DESCR, 2), None);
        // La propia consulta no es una respuesta.
        assert_eq!(respuesta(&CONSULTA_SYS_DESCR, 1), None);
    }

    #[test]
    fn tipos_de_valor_y_enteros() {
        let nivel: [u32; 13] = [1, 3, 6, 1, 2, 1, 43, 11, 1, 1, 9, 1, 2];
        let datos = respuesta_con(
            9,
            0,
            &[
                (&nivel, ENTERO, &[0x1D, 0x4C]),
                (&nivel, ENTERO, &[0xFE]),
                (&nivel, 0x42, &[0xFF, 0xFF]),
                (&nivel, 0x81, &[]),
                (&nivel, IDENTIFICADOR, &[0x2B, 0x06, 0x01, 0x89, 0x52]),
                (&nivel, CADENA, "Tóner negro\0".as_bytes()),
                (&nivel, CADENA, &[b'T', 0xF3, b'n', b'e', b'r']),
            ],
        );
        let valores: Vec<Valor> = respuesta(&datos, 9)
            .expect("válida")
            .into_iter()
            .map(|(objeto, valor)| {
                // El identificador sobrevive al viaje, arcos grandes incluidos.
                assert_eq!(objeto, nivel);
                valor
            })
            .collect();
        assert_eq!(valores[0], Valor::Entero(7500));
        // «Desconocido» en el MIB de impresoras.
        assert_eq!(valores[1], Valor::Entero(-2));
        // Un medidor es sin signo aunque tenga el bit alto.
        assert_eq!(valores[2], Valor::Entero(65_535));
        assert_eq!(valores[3], Valor::Ausente);
        assert_eq!(valores[4], Valor::Identificador(vec![1, 3, 6, 1, 1234]));
        assert_eq!(valores[5].texto().as_deref(), Some("Tóner negro"));
        // Latin-1 cuando no es UTF-8.
        assert_eq!(valores[6].texto().as_deref(), Some("Tóner"));
        assert_eq!(valores[0].texto(), None);
        assert_eq!(valores[5].entero(), None);
    }

    #[test]
    fn un_error_del_dispositivo_da_una_lista_vacia() {
        // «noSuchName» de SNMP v1.
        let datos = respuesta_con(3, 2, &[(&SYS_NAME, NULO, &[])]);
        assert_eq!(respuesta(&datos, 3), Some(Vec::new()));
    }

    #[test]
    fn respuestas_largas_y_paquetes_rotos() {
        // Más de 127 bytes: longitudes en formato largo.
        let largo = vec![b'x'; 300];
        let datos = respuesta_con(5, 0, &[(&SYS_DESCR, CADENA, &largo)]);
        assert_eq!(datos[1], 0x82);
        let valores = respuesta(&datos, 5).expect("válida");
        assert_eq!(valores[0].1, Valor::Texto(largo));

        // Truncada en cualquier punto: ni falla ni se cuelga.
        for corte in 0..RESPUESTA_SYS_DESCR.len() {
            assert_eq!(
                respuesta(&RESPUESTA_SYS_DESCR[..corte], 1),
                None,
                "corte {corte}"
            );
        }
        // Longitudes que mienten.
        let mut exagerada = RESPUESTA_SYS_DESCR;
        exagerada[1] = 0x7F;
        assert_eq!(respuesta(&exagerada, 1), None);
        let mut indefinida = RESPUESTA_SYS_DESCR;
        indefinida[1] = 0x80;
        assert_eq!(respuesta(&indefinida, 1), None);
        assert_eq!(respuesta(&[], 1), None);
        assert_eq!(respuesta(&[0xFF; 64], 1), None);
    }

    #[test]
    fn porcentaje_de_un_consumible() {
        assert_eq!(nivel_pct(7500, 10_000), Some(75));
        assert_eq!(nivel_pct(0, 10_000), Some(0));
        assert_eq!(nivel_pct(100, 100), Some(100));
        assert_eq!(nivel_pct(140, 1000), Some(14));
        // Un nivel mayor que la capacidad no pasa del 100 %.
        assert_eq!(nivel_pct(120, 100), Some(100));
        // Valores especiales del MIB: sin límite, desconocido, «queda algo».
        for especial in [-1, -2, -3] {
            assert_eq!(nivel_pct(especial, 100), None);
            assert_eq!(nivel_pct(50, especial), None);
        }
        assert_eq!(nivel_pct(50, 0), None);
    }

    #[test]
    fn un_equipo_sin_snmp_no_contesta() {
        // Rango de documentación: nadie responde, y no se queda esperando.
        let inicio = std::time::Instant::now();
        assert_eq!(
            consultar_impresora(
                Ipv4Addr::new(192, 0, 2, 1),
                "public",
                Duration::from_millis(100)
            ),
            None
        );
        assert!(inicio.elapsed() < Duration::from_secs(3));
    }
}
