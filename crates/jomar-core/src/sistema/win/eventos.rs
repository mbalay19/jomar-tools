//! Registro de eventos de Windows, con la API nativa (`Evt…`).
//!
//! Los registros «System» y «Application» los puede leer cualquier usuario
//! con sesión iniciada; no hace falta elevación.

use std::collections::HashMap;

use windows::Win32::Foundation::{
    ERROR_EVT_CHANNEL_NOT_FOUND, ERROR_INSUFFICIENT_BUFFER, ERROR_NO_MORE_ITEMS, ERROR_TIMEOUT,
};
use windows::Win32::System::EventLog::{
    EVT_HANDLE, EVT_VARIANT, EvtClose, EvtCreateRenderContext, EvtFormatMessage,
    EvtFormatMessageEvent, EvtNext, EvtOpenPublisherMetadata, EvtQuery, EvtQueryChannelPath,
    EvtQueryReverseDirection, EvtRender, EvtRenderContextSystem, EvtRenderEventValues,
    EvtSystemEventID, EvtSystemLevel, EvtSystemProviderName, EvtSystemTimeCreated,
};
use windows::core::PCWSTR;

use super::{ancho, error_windows};
use crate::error::ErrorSonda;
use crate::sistema::decodificar;
use crate::types::{Evento, NivelEvento};

/// Eventos que se piden a Windows de cada vez.
const LOTE: usize = 64;
/// Tope de eventos leídos por consulta. Un equipo con un error en bucle
/// puede acumular decenas de miles en un día; a partir de aquí el recuento
/// de repeticiones se queda corto, pero el problema ya queda a la vista.
const MAXIMO_EVENTOS: usize = 5000;
/// Espera máxima a cada lote, en milisegundos.
const ESPERA_LOTE_MS: u32 = 2000;
/// Longitud máxima que se guarda de cada mensaje.
const LARGO_MENSAJE: usize = 600;

// Tipos de `EVT_VARIANT` que interesan (el bit alto marca una matriz).
const TIPO_TEXTO: u32 = 1;
const TIPO_BYTE: u32 = 4;
const TIPO_UINT16: u32 = 6;
const TIPO_FECHA: u32 = 17;

/// Los mensajes cuyos parámetros no se pudieron resolver se devuelven
/// igualmente, con un código de error que aquí no importa.
const ERROR_EVT_UNRESOLVED_VALUE_INSERT: u32 = 15029;
const ERROR_EVT_UNRESOLVED_PARAMETER_INSERT: u32 = 15030;

const ULTIMO_DIA_MS: u64 = 24 * 3600 * 1000;
const ULTIMO_MES_MS: u64 = 30 * ULTIMO_DIA_MS;

/// Handle de la API de eventos; se cierra al soltarlo.
struct Manejador(EVT_HANDLE);

impl Drop for Manejador {
    fn drop(&mut self) {
        // SAFETY: el handle lo devolvió una función `Evt…` y solo se cierra
        // aquí, una vez.
        unsafe {
            let _ = EvtClose(self.0);
        }
    }
}

/// Datos de la cabecera de un evento.
struct Cabecera {
    proveedor: String,
    id: u32,
    nivel: u8,
    fecha: i64,
}

fn es_error(error: &windows::core::Error, codigo: windows::Win32::Foundation::WIN32_ERROR) -> bool {
    error.code() == codigo.to_hresult()
}

/// Lee la cabecera de un evento. `bufer` se reutiliza entre eventos.
fn cabecera(contexto: &Manejador, evento: &Manejador, bufer: &mut Vec<u64>) -> Option<Cabecera> {
    let mut usados = 0u32;
    let mut cuantas = 0u32;
    for _ in 0..2 {
        let bytes = u32::try_from(bufer.len() * 8).unwrap_or(u32::MAX);
        // SAFETY: el búfer tiene `bytes` bytes escribibles, alineados a 8
        // como exige `EVT_VARIANT`; los contadores son variables locales.
        let leido = unsafe {
            EvtRender(
                Some(contexto.0),
                evento.0,
                EvtRenderEventValues.0,
                bytes,
                Some(bufer.as_mut_ptr().cast()),
                &raw mut usados,
                &raw mut cuantas,
            )
        };
        match leido {
            Ok(()) => break,
            Err(error) if es_error(&error, ERROR_INSUFFICIENT_BUFFER) => {
                bufer.resize((usados as usize).div_ceil(8) + 8, 0);
            }
            Err(_) => return None,
        }
    }
    let necesarios = cuantas as usize * size_of::<EVT_VARIANT>();
    if cuantas == 0 || necesarios > bufer.len() * 8 {
        return None;
    }
    // SAFETY: `EvtRender` ha escrito `cuantas` variantes al principio del
    // búfer (se acaba de comprobar que caben) y este no se toca mientras
    // viva la referencia. Los textos apuntan dentro del mismo búfer.
    let valores = unsafe {
        std::slice::from_raw_parts(bufer.as_ptr().cast::<EVT_VARIANT>(), cuantas as usize)
    };
    let valor = |indice: i32, tipo: u32| {
        valores
            .get(usize::try_from(indice).ok()?)
            .filter(|v| v.Type == tipo)
    };
    // SAFETY: cada lectura de la unión se hace tras comprobar el tipo que
    // declara la propia variante.
    unsafe {
        Some(Cabecera {
            proveedor: valor(EvtSystemProviderName.0, TIPO_TEXTO)
                .and_then(|v| v.Anonymous.StringVal.to_string().ok())
                .unwrap_or_default(),
            id: u32::from(valor(EvtSystemEventID.0, TIPO_UINT16)?.Anonymous.UInt16Val),
            nivel: valor(EvtSystemLevel.0, TIPO_BYTE).map_or(0, |v| v.Anonymous.ByteVal),
            fecha: decodificar::filetime_a_unix(
                valor(EvtSystemTimeCreated.0, TIPO_FECHA)?
                    .Anonymous
                    .FileTimeVal,
            ),
        })
    }
}

/// Abre los textos de un proveedor de eventos. `None` si no los tiene
/// registrados (programas desinstalados, orígenes antiguos).
fn metadatos(proveedor: &str) -> Option<Manejador> {
    let nombre = ancho(proveedor);
    // SAFETY: `nombre` es una cadena UTF-16 terminada en nulo.
    unsafe { EvtOpenPublisherMetadata(None, PCWSTR(nombre.as_ptr()), PCWSTR::null(), 0, 0) }
        .ok()
        .map(Manejador)
}

/// Mensaje del evento ya redactado en el idioma del sistema; vacío si no
/// se puede componer.
fn mensaje(metadatos: &Manejador, evento: &Manejador) -> String {
    let mut bufer = vec![0u16; 1024];
    for _ in 0..2 {
        let mut usados = 0u32;
        // SAFETY: el búfer es local y se pasa con su longitud real.
        let formateado = unsafe {
            EvtFormatMessage(
                Some(metadatos.0),
                Some(evento.0),
                0,
                None,
                EvtFormatMessageEvent.0,
                Some(&mut bufer),
                &raw mut usados,
            )
        };
        let aprovechable = match formateado {
            Ok(()) => true,
            Err(error) if es_error(&error, ERROR_INSUFFICIENT_BUFFER) => {
                bufer.resize(usados as usize + 1, 0);
                continue;
            }
            Err(error) => {
                let codigo = error.code().0 as u32 & 0xFFFF;
                codigo == ERROR_EVT_UNRESOLVED_VALUE_INSERT
                    || codigo == ERROR_EVT_UNRESOLVED_PARAMETER_INSERT
            }
        };
        if !aprovechable {
            return String::new();
        }
        let largo = (usados as usize).min(bufer.len());
        let fin = bufer[..largo].iter().position(|c| *c == 0).unwrap_or(largo);
        return decodificar::limpiar_mensaje(
            &String::from_utf16_lossy(&bufer[..fin]),
            LARGO_MENSAJE,
        );
    }
    String::new()
}

/// Ejecuta una consulta XPath sobre un registro, de más reciente a más
/// antiguo. Con `agrupar`, los eventos del mismo origen e identificador se
/// funden en uno con su número de repeticiones.
fn leer(registro: &str, consulta: &str, agrupar: bool) -> Result<Vec<Evento>, ErrorSonda> {
    let canal = ancho(registro);
    let xpath = ancho(consulta);
    // SAFETY: las dos cadenas son UTF-16 terminadas en nulo y viven durante
    // la llamada.
    let resultados = unsafe {
        EvtQuery(
            None,
            PCWSTR(canal.as_ptr()),
            PCWSTR(xpath.as_ptr()),
            EvtQueryChannelPath.0 | EvtQueryReverseDirection.0,
        )
    }
    .map(Manejador)
    .map_err(|error| {
        if es_error(&error, ERROR_EVT_CHANNEL_NOT_FOUND) {
            ErrorSonda::NoDisponible(format!("este equipo no tiene el registro «{registro}»"))
        } else {
            error_windows(&error, &format!("consultar el registro «{registro}»"))
        }
    })?;
    // SAFETY: sin rutas de valores; solo se pide el contexto de sistema.
    let contexto = unsafe { EvtCreateRenderContext(None, EvtRenderContextSystem.0) }
        .map(Manejador)
        .map_err(|error| error_windows(&error, "preparar la lectura de eventos"))?;

    let mut eventos: Vec<Evento> = Vec::new();
    let mut grupos: HashMap<(String, u32), usize> = HashMap::new();
    let mut textos: HashMap<String, Option<Manejador>> = HashMap::new();
    let mut bufer = vec![0u64; 512];
    let mut leidos = 0usize;
    'lectura: while leidos < MAXIMO_EVENTOS {
        let mut lote = [0isize; LOTE];
        let mut devueltos = 0u32;
        // SAFETY: `lote` es un array local y `devueltos` dice cuántos de
        // sus elementos se han rellenado.
        match unsafe {
            EvtNext(
                resultados.0,
                &mut lote,
                ESPERA_LOTE_MS,
                0,
                &raw mut devueltos,
            )
        } {
            Ok(()) => {}
            Err(error)
                if es_error(&error, ERROR_NO_MORE_ITEMS) || es_error(&error, ERROR_TIMEOUT) =>
            {
                break 'lectura;
            }
            Err(error) => return Err(error_windows(&error, "leer eventos")),
        }
        // Se toma posesión de todos los handles del lote antes de usar
        // ninguno: así se cierran aunque se salga a mitad.
        let lote: Vec<Manejador> = lote
            .iter()
            .take(devueltos as usize)
            .map(|handle| Manejador(EVT_HANDLE(*handle)))
            .collect();
        if lote.is_empty() {
            break;
        }
        for evento in &lote {
            leidos += 1;
            let Some(c) = cabecera(&contexto, evento, &mut bufer) else {
                continue;
            };
            let clave = (c.proveedor.clone(), c.id);
            if agrupar && let Some(indice) = grupos.get(&clave) {
                // Ya se tiene el más reciente de este tipo: solo se cuenta.
                eventos[*indice].veces += 1;
                continue;
            }
            let texto = textos
                .entry(c.proveedor.clone())
                .or_insert_with(|| metadatos(&c.proveedor))
                .as_ref()
                .map(|m| mensaje(m, evento))
                .unwrap_or_default();
            grupos.insert(clave, eventos.len());
            eventos.push(Evento {
                registro: registro.to_owned(),
                proveedor: c.proveedor,
                id: c.id,
                nivel: NivelEvento::de_codigo(c.nivel),
                fecha: c.fecha,
                mensaje: texto,
                veces: 1,
            });
        }
    }
    // Los críticos primero; dentro de cada nivel, el más reciente arriba.
    eventos.sort_by_key(|e| (e.nivel != NivelEvento::Critico, std::cmp::Reverse(e.fecha)));
    Ok(eventos)
}

/// Consulta de errores y eventos críticos de las últimas 24 horas.
fn errores_recientes() -> String {
    format!(
        "*[System[(Level=1 or Level=2) and TimeCreated[timediff(@SystemTime) <= {ULTIMO_DIA_MS}]]]"
    )
}

/// Errores y eventos críticos del registro del sistema en las últimas 24 h.
pub fn eventos_sistema() -> Result<Vec<Evento>, ErrorSonda> {
    leer("System", &errores_recientes(), true)
}

/// Errores y eventos críticos del registro de aplicaciones en las últimas
/// 24 h.
pub fn eventos_aplicacion() -> Result<Vec<Evento>, ErrorSonda> {
    leer("Application", &errores_recientes(), true)
}

/// Apagados inesperados y pantallazos azules de los últimos 30 días:
/// Kernel-Power 41, EventLog 6008 y BugCheck 1001.
pub fn apagados_inesperados() -> Result<Vec<Evento>, ErrorSonda> {
    let consulta = format!(
        "*[System[((Provider[@Name='Microsoft-Windows-Kernel-Power'] and EventID=41) \
         or (Provider[@Name='EventLog'] and EventID=6008) \
         or (Provider[@Name='Microsoft-Windows-WER-SystemErrorReporting'] and EventID=1001) \
         or (Provider[@Name='BugCheck'] and EventID=1001)) \
         and TimeCreated[timediff(@SystemTime) <= {ULTIMO_MES_MS}]]]"
    );
    let mut eventos = leer("System", &consulta, false)?;
    // Aquí interesa la cronología, no la gravedad.
    eventos.sort_by_key(|e| std::cmp::Reverse(e.fecha));
    Ok(eventos)
}
