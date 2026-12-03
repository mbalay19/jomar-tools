//! Servicios automáticos detenidos, programas que arrancan con la sesión
//! y tareas programadas que no son de Windows.

use std::collections::HashSet;

use super::registro::{self, Raiz};
use super::wmi;
use crate::error::ErrorSonda;
use crate::sistema::decodificar;
use crate::types::{ProgramaInicio, ServicioDetenido, TareaProgramada};

const CLAVE_SERVICIOS: &str = r"SYSTEM\CurrentControlSet\Services";
/// Donde Windows anota qué programas de inicio ha desactivado el usuario
/// (desde el Administrador de tareas o Configuración).
const CLAVE_INICIO_APROBADO: &str =
    r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved";
const LISTAS_INICIO_APROBADO: [&str; 3] = ["Run", "Run32", "StartupFolder"];

/// `true` si el servicio tiene desencadenadores: Windows lo arranca y lo
/// para según haga falta, así que verlo detenido es normal.
fn tiene_desencadenador(nombre: &str) -> bool {
    let con = |servicio: &str| {
        registro::existe_clave(&format!("{CLAVE_SERVICIOS}\\{servicio}\\TriggerInfo"))
    };
    // Los servicios por usuario se llaman «Plantilla_1a2b3c» y heredan los
    // desencadenadores de su plantilla.
    con(nombre)
        || nombre
            .rsplit_once('_')
            .is_some_and(|(plantilla, _)| con(plantilla))
}

/// Servicios de inicio automático que no están en marcha.
pub fn servicios_detenidos() -> Result<Vec<ServicioDetenido>, ErrorSonda> {
    let filas = wmi::consultar(
        wmi::CIMV2,
        "SELECT Name, DisplayName, State, ExitCode, StartName, DelayedAutoStart \
         FROM Win32_Service WHERE StartMode = 'Auto' AND State <> 'Running'",
    )?;
    let mut servicios: Vec<ServicioDetenido> = filas
        .iter()
        .map(|f| {
            let nombre = wmi::texto(f, "Name").unwrap_or_default();
            ServicioDetenido {
                descripcion: wmi::texto(f, "DisplayName").unwrap_or_else(|| nombre.clone()),
                estado: decodificar::estado_servicio(&wmi::texto(f, "State").unwrap_or_default())
                    .into(),
                codigo_salida: wmi::entero(f, "ExitCode")
                    .and_then(|n| u32::try_from(n).ok())
                    .unwrap_or(0),
                cuenta: wmi::texto(f, "StartName").unwrap_or_default(),
                retardado: wmi::booleano(f, "DelayedAutoStart").unwrap_or(false),
                por_desencadenador: tiene_desencadenador(&nombre),
                nombre,
            }
        })
        .collect();
    // Primero los que han fallado; dentro de cada grupo, por nombre.
    servicios.sort_by_key(|s| (!s.ha_fallado(), s.descripcion.to_lowercase()));
    Ok(servicios)
}

/// Nombres (en minúsculas) de los programas de inicio desactivados.
fn inicio_desactivado() -> HashSet<String> {
    let mut desactivados = HashSet::new();
    for raiz in [Raiz::Maquina, Raiz::Usuario] {
        for lista in LISTAS_INICIO_APROBADO {
            let Some(clave) =
                registro::abrir_clave(raiz, &format!("{CLAVE_INICIO_APROBADO}\\{lista}"))
            else {
                continue;
            };
            for valor in clave.valores() {
                if clave
                    .bruto(&valor)
                    .is_some_and(|bytes| decodificar::inicio_desactivado(&bytes))
                {
                    desactivados.insert(valor.to_lowercase());
                }
            }
        }
    }
    desactivados
}

/// Programas que arrancan al iniciar sesión (claves `Run` y carpetas de
/// Inicio).
pub fn programas_inicio() -> Result<Vec<ProgramaInicio>, ErrorSonda> {
    let filas = wmi::consultar(
        wmi::CIMV2,
        "SELECT Name, Command, Location, User FROM Win32_StartupCommand",
    )?;
    let desactivados = inicio_desactivado();
    let mut programas: Vec<ProgramaInicio> = filas
        .iter()
        .filter_map(|f| {
            let ubicacion = wmi::texto(f, "Location").unwrap_or_default();
            // Las entradas de las cuentas de servicio no afectan al usuario.
            if decodificar::inicio_de_cuenta_de_sistema(&ubicacion) {
                return None;
            }
            let nombre = wmi::texto(f, "Name").unwrap_or_default();
            let comando = wmi::texto(f, "Command").unwrap_or_default();
            // El valor «(Predeterminado)» vacío de las claves `Run` sale
            // como una entrada sin nombre ni comando: no es un programa.
            if nombre.is_empty() && comando.is_empty() {
                return None;
            }
            Some(ProgramaInicio {
                desactivado: decodificar::coincide_inicio(&nombre, &comando, &desactivados),
                origen: decodificar::origen_inicio(&ubicacion).into(),
                usuario: wmi::texto(f, "User").unwrap_or_default(),
                nombre,
                comando,
            })
        })
        .collect();
    programas.sort_by_key(|p| (p.desactivado, p.nombre.to_lowercase()));
    programas.dedup();
    Ok(programas)
}

/// Tareas programadas que no están bajo `\Microsoft\`.
pub fn tareas_programadas() -> Result<Vec<TareaProgramada>, ErrorSonda> {
    // Las acciones (qué ejecuta cada tarea) son objetos incrustados: hay
    // que pedirlas con la consulta que los conserva.
    let filas = wmi::consultar_con_objetos(
        wmi::TAREAS,
        "SELECT TaskName, TaskPath, State, Author, Actions FROM MSFT_ScheduledTask",
    )?;
    let mut tareas: Vec<TareaProgramada> = filas
        .iter()
        .filter_map(|f| {
            let ruta = wmi::texto(f, "TaskPath").unwrap_or_else(|| "\\".into());
            if decodificar::tarea_de_windows(&ruta) {
                return None;
            }
            let ejecutables = wmi::textos_de_objetos(f, "Actions", "Execute");
            let argumentos = wmi::textos_de_objetos(f, "Actions", "Arguments");
            Some(TareaProgramada {
                nombre: wmi::texto(f, "TaskName").unwrap_or_default(),
                ruta,
                estado: decodificar::estado_tarea(wmi::entero(f, "State")).into(),
                autor: decodificar::autor_tarea(&wmi::texto(f, "Author").unwrap_or_default()),
                // Lo habitual es una sola acción; si hay más, la primera.
                accion: match (ejecutables.first(), argumentos.first()) {
                    (Some(ejecutable), Some(argumento)) => format!("{ejecutable} {argumento}"),
                    (Some(ejecutable), None) => ejecutable.clone(),
                    _ => String::new(),
                },
            })
        })
        .collect();
    tareas.sort_by_key(|t| (t.ruta.to_lowercase(), t.nombre.to_lowercase()));
    Ok(tareas)
}
