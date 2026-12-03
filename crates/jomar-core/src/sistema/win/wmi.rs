//! Consultas WMI.
//!
//! Las conexiones WMI son objetos COM ligados al hilo que las crea: no se
//! pueden pasar a otro hilo. Cada hilo del pool guarda las suyas en una
//! variable local al hilo y las reutiliza entre consultas (abrir un espacio
//! de nombres cuesta decenas de milisegundos). El crate `wmi` inicializa COM
//! en el hilo la primera vez que se crea una conexión.
//!
//! Las filas se leen como mapas propiedad → valor en lugar de estructuras:
//! así una propiedad ausente o con otro tipo numérico en una versión
//! distinta de Windows no invalida la fila entera.

use std::cell::RefCell;
use std::collections::HashMap;

use ::wmi::{AuthLevel, Variant, WMIConnection, WMIError};

use crate::error::ErrorSonda;

pub const CIMV2: &str = r"ROOT\CIMV2";
pub const DEFENDER: &str = r"ROOT\Microsoft\Windows\Defender";
pub const CENTRO_SEGURIDAD: &str = r"ROOT\SecurityCenter2";
pub const RED: &str = r"ROOT\StandardCimv2";
pub const BITLOCKER: &str = r"ROOT\CIMV2\Security\MicrosoftVolumeEncryption";
pub const TPM: &str = r"ROOT\CIMV2\Security\MicrosoftTpm";
pub const ALMACENAMIENTO: &str = r"ROOT\Microsoft\Windows\Storage";
pub const WMI: &str = r"ROOT\WMI";
pub const TAREAS: &str = r"ROOT\Microsoft\Windows\TaskScheduler";

pub type Fila = HashMap<String, Variant>;

// Códigos HRESULT de WMI y COM que tienen un significado claro.
const WBEM_E_ACCESS_DENIED: u32 = 0x8004_1003;
const WBEM_E_INVALID_NAMESPACE: u32 = 0x8004_100E;
const WBEM_E_INVALID_CLASS: u32 = 0x8004_1010;
const WBEM_E_NOT_FOUND: u32 = 0x8004_1002;
const E_ACCESSDENIED: u32 = 0x8007_0005;

thread_local! {
    /// Conexiones abiertas en este hilo, por espacio de nombres y nivel de
    /// autenticación.
    static CONEXIONES: RefCell<HashMap<(String, bool), WMIConnection>> =
        RefCell::new(HashMap::new());
}

/// Ejecuta una consulta WQL en el espacio de nombres indicado.
pub fn consultar(espacio: &str, wql: &str) -> Result<Vec<Fila>, ErrorSonda> {
    ejecutar(espacio, wql, false)
}

/// Como [`consultar`], pero cifrando la comunicación (`PktPrivacy`). Lo
/// exige el proveedor de BitLocker; sin ello devuelve acceso denegado
/// incluso a un administrador.
pub fn consultar_cifrado(espacio: &str, wql: &str) -> Result<Vec<Fila>, ErrorSonda> {
    ejecutar(espacio, wql, true)
}

/// Ejecuta `operacion` con la conexión de este hilo al espacio de nombres,
/// abriéndola si hace falta.
fn con_conexion<T>(
    espacio: &str,
    cifrado: bool,
    operacion: impl FnOnce(&WMIConnection) -> Result<T, WMIError>,
) -> Result<T, ErrorSonda> {
    CONEXIONES.with(|conexiones| {
        let mut conexiones = conexiones.borrow_mut();
        let clave = (espacio.to_owned(), cifrado);
        if !conexiones.contains_key(&clave) {
            let conexion = WMIConnection::with_namespace_path(espacio).map_err(|e| traducir(&e))?;
            if cifrado {
                conexion
                    .set_proxy_blanket(AuthLevel::PktPrivacy)
                    .map_err(|e| traducir(&e))?;
            }
            conexiones.insert(clave.clone(), conexion);
        }
        let Some(conexion) = conexiones.get(&clave) else {
            return Err(ErrorSonda::Fallo("WMI: conexión no disponible".into()));
        };
        let resultado = operacion(conexion);
        if resultado.is_err() {
            // La conexión puede haberse quedado inservible (servicio WMI
            // reiniciado): se descarta para abrir otra la próxima vez.
            conexiones.remove(&clave);
        }
        resultado.map_err(|e| traducir(&e))
    })
}

fn ejecutar(espacio: &str, wql: &str, cifrado: bool) -> Result<Vec<Fila>, ErrorSonda> {
    con_conexion(espacio, cifrado, |conexion| conexion.raw_query::<Fila>(wql))
}

/// Como [`consultar`], pero conserva las propiedades que son objetos
/// incrustados (o matrices de ellos), que la lectura normal no admite. Se
/// leen después con [`textos_de_objetos`]. Es más lenta: pide las
/// propiedades una a una.
pub fn consultar_con_objetos(espacio: &str, wql: &str) -> Result<Vec<Fila>, ErrorSonda> {
    con_conexion(espacio, false, |conexion| {
        let mut filas = Vec::new();
        for objeto in conexion.exec_query(wql)? {
            let objeto = objeto?;
            let mut fila = Fila::new();
            for propiedad in objeto.list_properties()? {
                // Una propiedad ilegible no invalida la fila.
                if let Ok(valor) = objeto.get_property(&propiedad) {
                    fila.insert(propiedad, valor);
                }
            }
            filas.push(fila);
        }
        Ok(filas)
    })
}

/// Traduce un error de WMI. Que no exista el espacio de nombres o la clase
/// es normal en algunas ediciones de Windows y no se trata como fallo.
fn traducir(error: &WMIError) -> ErrorSonda {
    let codigo = match error {
        WMIError::HResultError { hres } => Some(*hres as u32),
        _ => None,
    };
    let descripcion = error.to_string();
    let es =
        |buscado: u32| codigo == Some(buscado) || descripcion.contains(&format!("{buscado:#X}"));
    if es(WBEM_E_ACCESS_DENIED) || es(E_ACCESSDENIED) {
        ErrorSonda::RequiereAdmin
    } else if es(WBEM_E_INVALID_NAMESPACE) || es(WBEM_E_INVALID_CLASS) || es(WBEM_E_NOT_FOUND) {
        ErrorSonda::NoDisponible("no disponible en este equipo o edición de Windows".into())
    } else {
        ErrorSonda::Fallo(format!("WMI: {descripcion}"))
    }
}

/// Texto de una propiedad; `None` si falta, es nula o está vacía.
pub fn texto(fila: &Fila, propiedad: &str) -> Option<String> {
    let valor = match fila.get(propiedad)? {
        Variant::String(s) => s.trim().to_owned(),
        Variant::Empty | Variant::Null => return None,
        otro => entero_de(otro)?.to_string(),
    };
    (!valor.is_empty()).then_some(valor)
}

fn entero_de(valor: &Variant) -> Option<i64> {
    Some(match valor {
        Variant::I1(n) => i64::from(*n),
        Variant::I2(n) => i64::from(*n),
        Variant::I4(n) => i64::from(*n),
        Variant::I8(n) => *n,
        Variant::UI1(n) => i64::from(*n),
        Variant::UI2(n) => i64::from(*n),
        Variant::UI4(n) => i64::from(*n),
        Variant::UI8(n) => i64::try_from(*n).ok()?,
        Variant::Bool(b) => i64::from(*b),
        // Los enteros de 64 bits viajan como texto en WMI.
        Variant::String(s) => s.trim().parse().ok()?,
        _ => return None,
    })
}

/// Entero de una propiedad, sea cual sea su tipo numérico en WMI.
pub fn entero(fila: &Fila, propiedad: &str) -> Option<i64> {
    entero_de(fila.get(propiedad)?)
}

/// Elementos de una propiedad que es una matriz. Una propiedad ausente,
/// nula o que no es una matriz da una lista vacía.
fn elementos<'a>(fila: &'a Fila, propiedad: &str) -> &'a [Variant] {
    match fila.get(propiedad) {
        Some(Variant::Array(elementos)) => elementos,
        _ => &[],
    }
}

/// Enteros de una propiedad matriz (los elementos no numéricos se omiten).
pub fn enteros(fila: &Fila, propiedad: &str) -> Vec<i64> {
    elementos(fila, propiedad)
        .iter()
        .filter_map(entero_de)
        .collect()
}

/// Textos no vacíos de una propiedad matriz.
pub fn textos(fila: &Fila, propiedad: &str) -> Vec<String> {
    elementos(fila, propiedad)
        .iter()
        .filter_map(|elemento| match elemento {
            Variant::String(s) => Some(s.trim().to_owned()),
            _ => None,
        })
        .filter(|s| !s.is_empty())
        .collect()
}

/// De una propiedad que es una matriz de objetos incrustados, el texto de
/// la propiedad `campo` de cada objeto (los que no la tengan se omiten).
pub fn textos_de_objetos(fila: &Fila, propiedad: &str, campo: &str) -> Vec<String> {
    elementos(fila, propiedad)
        .iter()
        .filter_map(|elemento| {
            let valor = match elemento {
                Variant::Object(objeto) => objeto.get_property(campo).ok()?,
                Variant::Unknown(desconocido) => desconocido
                    .to_wbem_class_obj()
                    .ok()?
                    .get_property(campo)
                    .ok()?,
                _ => return None,
            };
            match valor {
                Variant::String(texto) => Some(texto.trim().to_owned()),
                _ => None,
            }
        })
        .filter(|texto| !texto.is_empty())
        .collect()
}

/// Booleano de una propiedad (acepta también enteros 0/1).
pub fn booleano(fila: &Fila, propiedad: &str) -> Option<bool> {
    match fila.get(propiedad)? {
        Variant::Bool(b) => Some(*b),
        otro => entero_de(otro).map(|n| n != 0),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fila() -> Fila {
        HashMap::from([
            ("Nombre".to_owned(), Variant::String("  Jomar ".into())),
            ("Vacio".to_owned(), Variant::String(String::new())),
            ("Nulo".to_owned(), Variant::Null),
            ("Corto".to_owned(), Variant::UI2(4)),
            ("Largo".to_owned(), Variant::String("17179869184".into())),
            ("Activo".to_owned(), Variant::Bool(true)),
            ("Marca".to_owned(), Variant::UI1(0)),
            (
                "Estados".to_owned(),
                Variant::Array(vec![Variant::UI2(2), Variant::Null, Variant::UI2(5)]),
            ),
            (
                "Servidores".to_owned(),
                Variant::Array(vec![
                    Variant::String(" 10.0.0.1 ".into()),
                    Variant::String(String::new()),
                    Variant::String("10.0.0.2".into()),
                ]),
            ),
        ])
    }

    #[test]
    fn lectura_tolerante_de_propiedades() {
        let f = fila();
        assert_eq!(texto(&f, "Nombre").as_deref(), Some("Jomar"));
        assert_eq!(texto(&f, "Vacio"), None);
        assert_eq!(texto(&f, "Nulo"), None);
        assert_eq!(texto(&f, "NoExiste"), None);
        assert_eq!(texto(&f, "Corto").as_deref(), Some("4"));
        assert_eq!(entero(&f, "Corto"), Some(4));
        assert_eq!(entero(&f, "Largo"), Some(17_179_869_184));
        assert_eq!(entero(&f, "Nombre"), None);
        assert_eq!(booleano(&f, "Activo"), Some(true));
        assert_eq!(booleano(&f, "Marca"), Some(false));
        assert_eq!(booleano(&f, "Nulo"), None);
        assert_eq!(enteros(&f, "Estados"), [2, 5]);
        assert_eq!(textos(&f, "Servidores"), ["10.0.0.1", "10.0.0.2"]);
        // Lo que no es una matriz, o no existe, da una lista vacía.
        assert!(enteros(&f, "Corto").is_empty());
        assert!(enteros(&f, "NoExiste").is_empty());
        assert!(textos(&f, "NoExiste").is_empty());
    }

    #[test]
    fn traduccion_de_errores() {
        let error = |codigo: u32| WMIError::HResultError {
            hres: codigo as i32,
        };
        assert_eq!(
            traducir(&error(WBEM_E_ACCESS_DENIED)),
            ErrorSonda::RequiereAdmin
        );
        assert!(traducir(&error(WBEM_E_INVALID_NAMESPACE)).es_esperado());
        assert!(traducir(&error(WBEM_E_INVALID_CLASS)).es_esperado());
        assert!(!traducir(&error(0x8004_1017)).es_esperado());
    }

    #[test]
    fn consulta_real_al_sistema_operativo() {
        let filas = consultar(
            CIMV2,
            "SELECT Caption, BuildNumber FROM Win32_OperatingSystem",
        )
        .expect("WMI debe responder");
        assert_eq!(filas.len(), 1);
        assert!(texto(&filas[0], "Caption").is_some());
        // La segunda consulta reutiliza la conexión del hilo.
        assert!(consultar(CIMV2, "SELECT Name FROM Win32_ComputerSystem").is_ok());
    }

    #[test]
    fn la_consulta_con_objetos_da_las_mismas_propiedades_simples() {
        let filas = consultar_con_objetos(
            CIMV2,
            "SELECT Caption, BuildNumber FROM Win32_OperatingSystem",
        )
        .expect("WMI debe responder");
        assert_eq!(filas.len(), 1);
        assert!(texto(&filas[0], "Caption").is_some());
        assert!(texto(&filas[0], "BuildNumber").is_some());
        // Sin objetos incrustados no hay nada que extraer.
        assert!(textos_de_objetos(&filas[0], "Caption", "Execute").is_empty());
    }

    #[test]
    fn un_espacio_de_nombres_inexistente_no_es_un_fallo() {
        let error =
            consultar(r"ROOT\JomarNoExiste", "SELECT * FROM Nada").expect_err("no debe existir");
        assert!(error.es_esperado(), "{error:?}");
    }
}
