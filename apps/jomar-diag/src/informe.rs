//! Informe del equipo: los mismos datos que enseña la interfaz, en un
//! `.txt` para leer y un `.json` para consolidar inventarios.
//!
//! El esquema del JSON está documentado en `docs/informe-json.md`; si se
//! cambia de forma incompatible hay que subir [`VERSION_ESQUEMA`].

use std::collections::BTreeMap;
use std::path::PathBuf;

use chrono::{DateTime, Local, SecondsFormat};
use jomar_core::alerts::{Alerta, Gravedad};
use jomar_core::error::ErrorSonda;
use jomar_core::escaner::{Dispositivo, Escaneo};
use jomar_core::format;
use jomar_core::informe::{self as base, EstadoSonda, Fichero};
use jomar_core::pool::Estado;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::app::{App, OrdenProcesos, Seccion, filtrar_y_ordenar};
use crate::live::Instantanea;
use crate::sondas::{self, Datos, id};
use crate::ui;

/// Versión del esquema del JSON.
pub const VERSION_ESQUEMA: u32 = 1;
/// Nombre con el que la herramienta se identifica en el informe.
const HERRAMIENTA: &str = "jomar-diag";
/// Ancho, en caracteres, de las secciones del informe de texto.
const ANCHO_TEXTO: u16 = 132;
/// Ancho de la columna de etiquetas en las fichas del informe de texto.
const ANCHO_ETIQUETA: usize = 19;
/// Procesos que se listan en el informe de texto (el JSON los lleva todos).
const PROCESOS_EN_TEXTO: usize = 15;
/// Hilos de CPU por línea en el informe de texto.
const HILOS_POR_LINEA: usize = 8;

/// Datos que identifican el equipo y la ejecución.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EquipoInforme {
    /// Identificador estable: número de serie y nombre; véase [`id_equipo`].
    pub id: String,
    pub nombre: String,
    pub numero_serie: Option<String>,
    pub fabricante: Option<String>,
    pub modelo: Option<String>,
    pub usuario: String,
    /// El informe se generó con un token elevado.
    pub elevado: bool,
    /// Resumen de la unión a AD o Entra ID, si se pudo consultar.
    pub union: Option<String>,
}

/// Resultado de una sonda.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SondaInforme {
    /// Nombre legible de la sonda.
    pub titulo: String,
    pub estado: EstadoSonda,
    /// Por qué no hay datos, cuando el estado no es `ok`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub motivo: Option<String>,
    /// Datos de la sonda; `null` si no los hay.
    #[serde(default)]
    pub datos: Option<Value>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Informe {
    pub schema_version: u32,
    pub tool: String,
    pub tool_version: String,
    /// Fecha de generación en ISO 8601 con zona horaria.
    pub generated_at: String,
    pub equipo: EquipoInforme,
    pub alertas: Vec<Alerta>,
    /// Instantánea de CPU, memoria, discos, red y procesos; `null` si no
    /// se pudieron leer.
    pub en_vivo: Option<Value>,
    /// Una entrada por sonda, con su identificador como clave.
    pub sondas: BTreeMap<String, SondaInforme>,
    /// Inventario de la red local, si se ha escaneado en esta sesión (o
    /// con `--escanear-red`). El escaneo nunca es automático.
    #[serde(default)]
    pub escaneo_red: Option<Escaneo>,
}

impl Informe {
    /// Identificadores de las sondas que terminaron con error (no cuentan
    /// las que requieren administrador ni las que no aplican).
    pub fn sondas_con_error(&self) -> Vec<&str> {
        self.sondas
            .iter()
            .filter(|(_, sonda)| sonda.estado == EstadoSonda::Error)
            .map(|(id, _)| id.as_str())
            .collect()
    }
}

/// Formatos que se escriben.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Formatos {
    pub txt: bool,
    pub json: bool,
}

impl Formatos {
    pub const AMBOS: Self = Self {
        txt: true,
        json: true,
    };
}

/// Identificador estable del equipo para consolidar informes: el número
/// de serie y el nombre, en mayúsculas. Sin número de serie (máquinas
/// virtuales, equipos montados por piezas) solo queda el nombre, y se dice.
pub fn id_equipo(numero_serie: Option<&str>, nombre: &str) -> String {
    let nombre = nombre.trim().to_uppercase();
    match numero_serie.map(str::trim).filter(|s| !s.is_empty()) {
        Some(serie) => format!("{}_{nombre}", serie.to_uppercase()),
        None => format!("SIN-SERIE_{nombre}"),
    }
}

/// Marca de fecha para el nombre de los ficheros: `AAAAMMDD_HHMMSS`.
pub fn marca(ahora: DateTime<Local>) -> String {
    ahora.format("%Y%m%d_%H%M%S").to_string()
}

/// Carpetas donde guardar el informe, por orden de preferencia: `informes`
/// junto al ejecutable (el pen) y, si no se puede escribir ahí, el
/// directorio actual.
pub fn destinos_por_defecto() -> Vec<PathBuf> {
    let mut destinos = Vec::new();
    if let Some(junto_al_exe) = jomar_core::config::junto_al_ejecutable(base::CARPETA) {
        destinos.push(junto_al_exe);
    }
    if let Ok(actual) = std::env::current_dir()
        && !destinos.contains(&actual)
    {
        destinos.push(actual);
    }
    destinos
}

fn sin_datos(
    estado: EstadoSonda,
    motivo: impl Into<String>,
) -> (EstadoSonda, Option<String>, Option<Value>) {
    (estado, Some(motivo.into()), None)
}

/// Reúne en un [`Informe`] lo que la aplicación sabe en este momento. Una
/// sonda que no haya terminado se anota como error.
pub fn construir(app: &App, ahora: DateTime<Local>) -> Informe {
    let mut entradas = BTreeMap::new();
    for identificador in app.ids_sondas() {
        let (estado, motivo, datos) = match app.sonda(identificador) {
            Estado::Lista { datos, .. } => match serde_json::to_value(datos.as_ref()) {
                Ok(valor) => (EstadoSonda::Ok, None, Some(valor)),
                Err(error) => sin_datos(
                    EstadoSonda::Error,
                    format!("no se pudieron serializar los datos: {error}"),
                ),
            },
            Estado::Fallida { error, .. } => {
                sin_datos(EstadoSonda::de_error(&error), error.to_string())
            }
            Estado::Pendiente => sin_datos(EstadoSonda::Error, "la sonda no se ha ejecutado"),
            Estado::Ejecutando { .. } => {
                sin_datos(EstadoSonda::Error, ErrorSonda::TiempoAgotado.to_string())
            }
        };
        entradas.insert(
            identificador.to_owned(),
            SondaInforme {
                titulo: sondas::titulo(identificador).to_owned(),
                estado,
                motivo,
                datos,
            },
        );
    }

    let no_vacio = |texto: &str| (!texto.is_empty()).then(|| texto.to_owned());
    let (numero_serie, fabricante, modelo) = match app.datos(id::HARDWARE).as_deref() {
        Some(Datos::Hardware(h)) => (
            no_vacio(&h.equipo.serie),
            no_vacio(&h.equipo.fabricante),
            no_vacio(&h.equipo.modelo),
        ),
        _ => (None, None, None),
    };
    let union = match app.datos(id::UNION).as_deref() {
        Some(Datos::Union(union)) => Some(union.resumen()),
        _ => None,
    };
    Informe {
        schema_version: VERSION_ESQUEMA,
        tool: HERRAMIENTA.to_owned(),
        tool_version: env!("CARGO_PKG_VERSION").to_owned(),
        generated_at: ahora.to_rfc3339_opts(SecondsFormat::Secs, false),
        equipo: EquipoInforme {
            id: id_equipo(numero_serie.as_deref(), &app.equipo),
            nombre: app.equipo.clone(),
            numero_serie,
            fabricante,
            modelo,
            usuario: app.usuario.clone(),
            elevado: app.admin,
            union,
        },
        alertas: ui::alertas(app),
        en_vivo: app
            .vivo
            .as_ref()
            .and_then(|vivo| serde_json::to_value(vivo).ok()),
        sondas: entradas,
        escaneo_red: app.escaner.resultado.clone(),
    }
}

/// Ficheros del informe, con el contenido listo para escribir.
pub fn ficheros(
    app: &mut App,
    informe: &Informe,
    ahora: DateTime<Local>,
    formatos: Formatos,
) -> Result<Vec<Fichero>, String> {
    let mut ficheros = Vec::new();
    if formatos.txt {
        ficheros.push(Fichero {
            extension: "txt",
            contenido: base::texto_para_bloc(&texto(app, informe, ahora)),
        });
    }
    if formatos.json {
        let mut json = serde_json::to_string_pretty(informe)
            .map_err(|error| format!("no se pudo generar el JSON: {error}"))?;
        json.push('\n');
        ficheros.push(Fichero {
            extension: "json",
            contenido: json.into_bytes(),
        });
    }
    Ok(ficheros)
}

// ---------------------------------------------------------------------------
// Informe de texto
// ---------------------------------------------------------------------------

fn ficha(etiqueta: &str, valor: impl AsRef<str>) -> String {
    format!("{etiqueta:<ANCHO_ETIQUETA$}{}", valor.as_ref())
}

/// Título subrayado con el carácter indicado.
fn titulo(texto: &str, subrayado: char, lineas: &mut Vec<String>) {
    lineas.push(texto.to_owned());
    lineas.push(subrayado.to_string().repeat(texto.chars().count()));
}

fn o_desconocido(valor: Option<&String>) -> &str {
    valor.map_or("desconocido", String::as_str)
}

fn cabecera(informe: &Informe, ahora: DateTime<Local>, lineas: &mut Vec<String>) {
    let e = &informe.equipo;
    titulo(
        &format!(
            "INFORME DE DIAGNÓSTICO · {} {}",
            informe.tool, informe.tool_version
        ),
        '=',
        lineas,
    );
    lineas.push(String::new());
    lineas.push(ficha("Equipo", &e.nombre));
    lineas.push(ficha(
        "Número de serie",
        o_desconocido(e.numero_serie.as_ref()),
    ));
    let modelo = [e.fabricante.as_deref(), e.modelo.as_deref()]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(" ");
    lineas.push(ficha(
        "Modelo",
        if modelo.is_empty() {
            "desconocido"
        } else {
            &modelo
        },
    ));
    lineas.push(ficha("Usuario", &e.usuario));
    lineas.push(ficha(
        "Elevado",
        if e.elevado {
            "sí (informe generado como administrador)"
        } else {
            "no (informe generado sin administrador: algunas secciones están incompletas)"
        },
    ));
    lineas.push(ficha("Unión", o_desconocido(e.union.as_ref())));
    lineas.push(ficha(
        "Fecha",
        ahora.format("%d/%m/%Y %H:%M:%S (UTC%:z)").to_string(),
    ));
    lineas.push(ficha(
        "Herramienta",
        format!("{} {}", informe.tool, informe.tool_version),
    ));
    lineas.push(ficha("Identificador", &e.id));
    lineas.push(String::new());
}

fn alertas(informe: &Informe, lineas: &mut Vec<String>) {
    titulo("ALERTAS", '-', lineas);
    if informe.alertas.is_empty() {
        lineas.push("Sin alertas.".to_owned());
    }
    for alerta in &informe.alertas {
        let etiqueta = match alerta.gravedad {
            Gravedad::Critica => "[CRÍTICA]",
            Gravedad::Aviso => "[AVISO]",
        };
        lineas.push(format!("{etiqueta:<10}{}", alerta.texto));
    }
    lineas.push(String::new());
}

fn resumen(vivo: &Instantanea, lineas: &mut Vec<String>) {
    let m = &vivo.memoria;
    lineas.push(ficha("Sistema", &vivo.so_nombre));
    lineas.push(ficha("Versión", &vivo.so_version));
    lineas.push(ficha(
        "Encendido hace",
        format::duracion(vivo.segundos_encendido),
    ));
    lineas.push(ficha("Procesos", vivo.procesos.len().to_string()));
    lineas.push(ficha("CPU", format!("{:.0} %", vivo.cpu.uso)));
    lineas.push(ficha("RAM", uso(m.usada, m.total)));
    lineas.push(ficha("Paginación", uso(m.swap_usada, m.swap_total)));
    for v in &vivo.volumenes {
        lineas.push(ficha(
            v.montaje.trim_end_matches('\\'),
            if v.total == 0 {
                "sin medio o sin acceso".to_owned()
            } else {
                format!(
                    "{}, {} libres",
                    uso(v.usado(), v.total),
                    format::bytes(v.disponible)
                )
            },
        ));
    }
}

/// «9,1 GB de 15,2 GB (60 %)».
fn uso(usado: u64, total: u64) -> String {
    format!(
        "{} de {} ({:.0} %)",
        format::bytes(usado),
        format::bytes(total),
        format::porcentaje(usado, total)
    )
}

fn cpu(vivo: &Instantanea, lineas: &mut Vec<String>) {
    let c = &vivo.cpu;
    lineas.push(ficha("Modelo", &c.modelo));
    lineas.push(ficha(
        "Núcleos",
        match c.nucleos_fisicos {
            Some(fisicos) => format!("{fisicos} núcleos, {} hilos", c.por_nucleo.len()),
            None => format!("{} hilos", c.por_nucleo.len()),
        },
    ));
    lineas.push(ficha(
        "Frecuencia",
        format::frecuencia_mhz(c.frecuencia_mhz),
    ));
    lineas.push(ficha("Uso global", format!("{:.0} %", c.uso)));
    lineas.push("Uso por hilo en el momento del informe:".to_owned());
    let hilos: Vec<String> = c
        .por_nucleo
        .iter()
        .enumerate()
        .map(|(i, uso)| format!("{i:>3}: {uso:>3.0} %"))
        .collect();
    for fila in hilos.chunks(HILOS_POR_LINEA) {
        lineas.push(format!(" {}", fila.join("  ")));
    }
}

fn tabla_procesos(vivo: &Instantanea, orden: OrdenProcesos, lineas: &mut Vec<String>) {
    lineas.push(format!(
        "{:>7}  {:<34} {:>7}  {:>10}  {}",
        "PID", "Nombre", "CPU %", "Memoria", "Usuario"
    ));
    for p in filtrar_y_ordenar(&vivo.procesos, "", orden, true)
        .into_iter()
        .take(PROCESOS_EN_TEXTO)
    {
        lineas.push(
            format!(
                "{:>7}  {:<34} {:>7}  {:>10}  {}",
                p.pid,
                p.nombre.chars().take(34).collect::<String>(),
                format::decimal(f64::from(p.cpu), 1),
                format::bytes(p.memoria),
                p.usuario.as_deref().unwrap_or("")
            )
            .trim_end()
            .to_owned(),
        );
    }
}

fn memoria(vivo: &Instantanea, lineas: &mut Vec<String>) {
    let m = &vivo.memoria;
    lineas.push(ficha("RAM", uso(m.usada, m.total)));
    lineas.push(ficha("Paginación", uso(m.swap_usada, m.swap_total)));
    lineas.push(String::new());
    lineas.push(format!(
        "Los {PROCESOS_EN_TEXTO} procesos que más memoria usan:"
    ));
    tabla_procesos(vivo, OrdenProcesos::Memoria, lineas);
}

fn procesos(vivo: &Instantanea, lineas: &mut Vec<String>) {
    lineas.push(format!(
        "{} procesos en ejecución. Los {PROCESOS_EN_TEXTO} que más CPU usan (la lista completa está en el JSON):",
        vivo.procesos.len()
    ));
    tabla_procesos(vivo, OrdenProcesos::Cpu, lineas);
}

fn informe_escaneo(app: &App) -> Option<&Escaneo> {
    app.escaner.resultado.as_ref()
}

/// Lo que merece una línea propia de un dispositivo: datos de impresora,
/// carpetas compartidas, SMB 1 y conflictos.
fn detalle_de_dispositivo(d: &Dispositivo) -> Vec<String> {
    let mut detalle = Vec::new();
    if let Some(i) = &d.impresora {
        let modelo = [i.modelo.as_str(), i.descripcion.as_str()]
            .into_iter()
            .find(|t| !t.is_empty())
            .unwrap_or("modelo desconocido");
        let serie = if i.serie.is_empty() {
            String::new()
        } else {
            format!(", serie {}", i.serie)
        };
        detalle.push(format!(
            "impresora {modelo}{serie} (datos por {})",
            i.origen
        ));
        for consumible in &i.consumibles {
            detalle.push(match consumible.nivel_pct {
                Some(nivel) => format!("  {}: {nivel} %", consumible.descripcion),
                None => format!("  {}: nivel no informado", consumible.descripcion),
            });
        }
    }
    if let Some(compartidos) = &d.compartidos {
        detalle.push(if !compartidos.acceso {
            "carpetas compartidas: sin acceso".to_owned()
        } else if compartidos.recursos.is_empty() {
            "carpetas compartidas: ninguna visible".to_owned()
        } else {
            format!(
                "carpetas compartidas: {}",
                compartidos
                    .recursos
                    .iter()
                    .map(|r| if r.comentario.is_empty() {
                        r.nombre.clone()
                    } else {
                        format!("{} ({})", r.nombre, r.comentario)
                    })
                    .collect::<Vec<_>>()
                    .join(", ")
            )
        });
    }
    match d.smb1 {
        Some(true) => detalle.push("SMB 1 activado (protocolo obsoleto e inseguro)".to_owned()),
        Some(false) => detalle.push("SMB 1 desactivado".to_owned()),
        None => {}
    }
    if let Some(conocido) = d.conocido.as_ref().filter(|c| !c.ubicacion.is_empty()) {
        detalle.push(format!("ubicación: {}", conocido.ubicacion));
    }
    if d.macs_vistas.len() > 1 {
        detalle.push(format!(
            "ha respondido con varias MAC: {}",
            d.macs_vistas.join(", ")
        ));
    }
    detalle
}

/// Sección del escáner: resumen, alertas, tabla de dispositivos y el
/// detalle de los que lo tienen.
fn escaner(escaneo: Option<&Escaneo>, lineas: &mut Vec<String>) {
    let Some(e) = escaneo else {
        lineas.push(
            "No se ha escaneado la red. El escaneo no es automático: se lanza desde la sección \
             «Escáner de red» o con --escanear-red."
                .to_owned(),
        );
        return;
    };
    let mut alcance = format!(
        "{} ({} direcciones) en {} s",
        e.subredes.join(", "),
        e.direcciones,
        format::decimal(e.duracion_ms as f64 / 1000.0, 1)
    );
    if e.profundo {
        alcance.push_str(", modo a fondo");
    }
    lineas.push(ficha("Redes escaneadas", alcance));
    if e.cancelado {
        lineas.push(
            "NOTA: el escaneo se canceló antes de terminar; el inventario puede estar incompleto."
                .to_owned(),
        );
    }
    let tipos: Vec<String> = e
        .por_tipo()
        .into_iter()
        .map(|(tipo, cuantos)| format!("{cuantos} {}", tipo.texto()))
        .collect();
    lineas.push(ficha(
        "Dispositivos",
        format!("{}: {}", e.dispositivos.len(), tipos.join(", ")),
    ));
    lineas.push(String::new());
    if e.alertas.is_empty() {
        lineas.push("Sin alertas en la red.".to_owned());
    }
    for alerta in &e.alertas {
        let etiqueta = match alerta.gravedad {
            Gravedad::Critica => "[CRÍTICA]",
            Gravedad::Aviso => "[AVISO]",
        };
        lineas.push(format!("{etiqueta:<10}{}", alerta.texto));
    }
    lineas.push(String::new());
    lineas.push(format!(
        "{:<16}{:<19}{:<24}{:<26}{:<30}{:>5}  {}",
        "IP", "MAC", "Tipo", "Nombre", "Fabricante", "ms", "Puertos"
    ));
    let corto = |texto: &str, ancho: usize| texto.chars().take(ancho).collect::<String>();
    for d in &e.dispositivos {
        let mut nombre = d.nombre().unwrap_or("-").to_owned();
        if d.es_este_equipo {
            nombre.push_str(" (este equipo)");
        }
        let fabricante = match (&d.fabricante, d.mac_aleatoria) {
            (Some(fabricante), _) => fabricante.as_str(),
            (None, true) => "MAC aleatoria",
            (None, false) => "-",
        };
        let puertos = if d.puertos.is_empty() {
            "-".to_owned()
        } else {
            d.puertos
                .iter()
                .map(ToString::to_string)
                .collect::<Vec<_>>()
                .join(" ")
        };
        lineas.push(format!(
            "{:<16}{:<19}{:<24}{:<26}{:<30}{:>5}  {puertos}",
            d.ip.to_string(),
            d.mac.as_deref().unwrap_or("-"),
            d.tipo.texto(),
            corto(&nombre, 25),
            corto(fabricante, 29),
            d.latencia_ms.map_or("-".to_owned(), |ms| ms.to_string()),
        ));
    }
    let con_detalle: Vec<(&Dispositivo, Vec<String>)> = e
        .dispositivos
        .iter()
        .map(|d| (d, detalle_de_dispositivo(d)))
        .filter(|(_, detalle)| !detalle.is_empty())
        .collect();
    if !con_detalle.is_empty() {
        lineas.push(String::new());
        lineas.push("Detalle:".to_owned());
        for (d, detalle) in con_detalle {
            lineas.push(d.etiqueta());
            lineas.extend(detalle.into_iter().map(|linea| format!("  {linea}")));
        }
    }
}

/// Sondas de la sección que Windows no ha dejado leer sin elevación.
fn sin_permiso(app: &App, seccion: Seccion) -> Vec<&'static str> {
    // El resumen repite sondas de otras secciones: la nota va en la suya.
    if seccion == Seccion::Resumen {
        return Vec::new();
    }
    sondas::de_seccion(seccion)
        .iter()
        .filter(|identificador| {
            matches!(
                app.sonda(identificador),
                Estado::Fallida {
                    error: ErrorSonda::RequiereAdmin,
                    ..
                }
            )
        })
        .map(|identificador| sondas::titulo(identificador))
        .collect()
}

fn seccion(app: &mut App, seccion: Seccion, lineas: &mut Vec<String>) {
    titulo(
        &format!(
            "{}. {}",
            seccion.indice() + 1,
            seccion.titulo().to_uppercase()
        ),
        '=',
        lineas,
    );
    let faltan = sin_permiso(app, seccion);
    if !faltan.is_empty() {
        lineas.push(format!(
            "NOTA: informe generado sin administrador. En esta sección falta: {}.",
            faltan.join(", ")
        ));
        lineas.push(String::new());
    }
    // Las secciones de datos en vivo son gráficas en pantalla; en el
    // informe van como fichas y tablas.
    let en_vivo: Option<fn(&Instantanea, &mut Vec<String>)> = match seccion {
        Seccion::Resumen => Some(resumen),
        Seccion::Cpu => Some(cpu),
        Seccion::Memoria => Some(memoria),
        Seccion::Procesos => Some(procesos),
        _ => None,
    };
    if seccion == Seccion::Escaner {
        escaner(informe_escaneo(app), lineas);
        lineas.push(String::new());
        return;
    }
    match (en_vivo, app.vivo.clone()) {
        (Some(escribir), Some(vivo)) => escribir(&vivo, lineas),
        (Some(_), None) => lineas.push("No se han podido leer los datos en vivo.".to_owned()),
        // El resto se escribe igual que se ve en pantalla.
        (None, _) => lineas.extend(
            ui::seccion_a_texto(app, seccion, ANCHO_TEXTO)
                .into_iter()
                .map(|linea| match linea.strip_prefix(ui::INVITACION_BUSCAR) {
                    Some(resto) => resto.trim_start().to_owned(),
                    None => linea,
                }),
        ),
    }
    lineas.push(String::new());
}

fn estado_de_sondas(informe: &Informe, lineas: &mut Vec<String>) {
    titulo("ESTADO DE LAS SONDAS", '-', lineas);
    let mut filas: Vec<(&str, String)> = informe
        .sondas
        .values()
        .map(|sonda| {
            let estado = match sonda.estado {
                EstadoSonda::Ok => "ok".to_owned(),
                EstadoSonda::RequiereAdmin => "requiere administrador".to_owned(),
                EstadoSonda::NoAplica => {
                    format!("no aplica: {}", sonda.motivo.as_deref().unwrap_or(""))
                }
                EstadoSonda::Error => format!("ERROR: {}", sonda.motivo.as_deref().unwrap_or("")),
            };
            (sonda.titulo.as_str(), estado)
        })
        .collect();
    filas.sort();
    let ancho = filas
        .iter()
        .map(|(titulo, _)| titulo.chars().count())
        .max()
        .unwrap_or(0);
    for (titulo, estado) in filas {
        lineas.push(format!("{titulo:<ancho$}  {estado}"));
    }
}

/// Informe completo como texto: cabecera, alertas, las secciones en el
/// orden del menú y el estado de cada sonda.
pub fn texto(app: &mut App, informe: &Informe, ahora: DateTime<Local>) -> String {
    let mut lineas = Vec::new();
    cabecera(informe, ahora, &mut lineas);
    alertas(informe, &mut lineas);
    for s in Seccion::TODAS {
        if s != Seccion::Exportar {
            seccion(app, s, &mut lineas);
        }
    }
    estado_de_sondas(informe, &mut lineas);
    let mut texto = lineas.join("\n");
    texto.push('\n');
    texto
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::time::Duration;

    use jomar_core::types::{DiscoFisico, OrigenPrograma, Programa, Union};

    use super::*;
    use crate::app::pruebas::{SondaFija, app_con_sondas, app_de_ejemplo, sondas_de_ejemplo};
    use crate::sondas::Sonda;

    fn fecha() -> DateTime<Local> {
        DateTime::parse_from_rfc3339("2026-12-04T10:15:30+01:00")
            .expect("fecha de prueba")
            .with_timezone(&Local)
    }

    /// Aplicación de ejemplo en la que algunas sondas responden otra cosa.
    fn app_con(cambios: Vec<(&'static str, Result<Datos, ErrorSonda>)>) -> App {
        let mut sondas: Vec<Sonda> = sondas_de_ejemplo();
        for (identificador, respuesta) in cambios {
            sondas.retain(|s| s.id() != identificador);
            sondas.push(Arc::new(SondaFija {
                id: identificador,
                respuesta,
            }));
        }
        let (mut app, _rx) = app_con_sondas(sondas);
        app.equipo = "puesto-07".into();
        app.usuario = "maria".into();
        app.lanzar_sondas();
        assert!(app.esperar_sondas(Duration::from_secs(10)));
        app
    }

    #[test]
    fn estructura_del_json() {
        let app = app_con(Vec::new());
        let informe = construir(&app, fecha());
        let json: Value =
            serde_json::from_str(&serde_json::to_string(&informe).expect("serializar"))
                .expect("JSON válido");

        assert_eq!(json["schema_version"], 1);
        assert_eq!(json["tool"], "jomar-diag");
        assert_eq!(json["tool_version"], env!("CARGO_PKG_VERSION"));
        // ISO 8601 con zona: se puede interpretar y es el mismo instante.
        let generado = json["generated_at"].as_str().expect("fecha");
        assert_eq!(
            DateTime::parse_from_rfc3339(generado).expect("ISO 8601 con zona"),
            fecha()
        );
        assert!(
            generado.len() == 25 && !generado.ends_with('Z'),
            "{generado}"
        );

        // Identificador estable: número de serie y nombre, en mayúsculas.
        assert_eq!(json["equipo"]["id"], "PF3ABC12_PUESTO-07");
        assert_eq!(json["equipo"]["nombre"], "puesto-07");
        assert_eq!(json["equipo"]["numero_serie"], "PF3ABC12");
        assert_eq!(json["equipo"]["usuario"], "maria");
        assert_eq!(json["equipo"]["elevado"], false);
        assert_eq!(json["equipo"]["union"], "Entra √ Jomar");

        let alertas = json["alertas"].as_array().expect("alertas");
        assert!(alertas.iter().any(|a| {
            a["gravedad"] == "critica"
                && a["texto"] == "Defender: protección en tiempo real desactivada"
        }));
        assert!(alertas.iter().any(|a| a["gravedad"] == "aviso"));

        assert_eq!(
            json["en_vivo"]["memoria"]["total"],
            16u64 * 1024 * 1024 * 1024
        );
        assert!(
            json["en_vivo"]["procesos"]
                .as_array()
                .is_some_and(|p| p.len() == 4)
        );
        // Los porcentajes van con una décima, no con el ruido de un `f32`.
        assert_eq!(json["en_vivo"]["procesos"][1]["cpu"], 30.0);

        // Una entrada por sonda, todas con título y estado.
        let sondas = json["sondas"].as_object().expect("sondas");
        assert_eq!(sondas.len(), app.ids_sondas().len());
        for (identificador, sonda) in sondas {
            assert_eq!(sonda["estado"], "ok", "{identificador}");
            assert!(sonda["titulo"].as_str().is_some_and(|t| !t.is_empty()));
            assert!(!sonda["datos"].is_null(), "{identificador}");
            assert!(sonda.get("motivo").is_none(), "{identificador}");
        }
        // Los datos van sin envoltorio: se leen con los tipos de jomar-core.
        let union: Union =
            serde_json::from_value(json["sondas"]["union"]["datos"].clone()).expect("unión");
        assert_eq!(union.resumen(), "Entra √ Jomar");
        let discos: Vec<DiscoFisico> =
            serde_json::from_value(json["sondas"]["discos_fisicos"]["datos"].clone())
                .expect("discos");
        assert_eq!(discos.len(), 2);
        assert_eq!(json["sondas"]["office"]["datos"]["canal"], "Canal actual");
    }

    #[test]
    fn el_json_se_deserializa_en_el_mismo_informe() {
        let app = app_con(vec![
            (id::BITLOCKER, Err(ErrorSonda::RequiereAdmin)),
            (id::TAREAS, Err(ErrorSonda::Fallo("WMI no responde".into()))),
        ]);
        let informe = construir(&app, fecha());
        for json in [
            serde_json::to_string(&informe).expect("compacto"),
            serde_json::to_string_pretty(&informe).expect("con sangría"),
        ] {
            let leido: Informe = serde_json::from_str(&json).expect("deserializar");
            assert_eq!(leido, informe);
        }
    }

    #[test]
    fn estado_de_cada_sonda() {
        let app = app_con(vec![
            (id::WIFI, Ok(Datos::Wifi(Vec::new()))),
            (id::BITLOCKER, Err(ErrorSonda::RequiereAdmin)),
            (
                id::BATERIAS,
                Err(ErrorSonda::NoDisponible(
                    "este equipo no tiene batería".into(),
                )),
            ),
            (id::TAREAS, Err(ErrorSonda::Fallo("WMI no responde".into()))),
            (id::PROXY, Err(ErrorSonda::TiempoAgotado)),
        ]);
        let informe = construir(&app, fecha());
        let json = serde_json::to_value(&informe).expect("serializar");
        let sonda = |identificador: &str| &json["sondas"][identificador];

        assert_eq!(sonda("wifi")["estado"], "ok");
        // Una lista vacía son datos: «no hay Wi-Fi» no es «no se sabe».
        assert_eq!(sonda("wifi")["datos"], serde_json::json!([]));

        assert_eq!(sonda("bitlocker")["estado"], "requiere_admin");
        assert_eq!(sonda("bitlocker")["motivo"], "requiere administrador");
        assert!(sonda("bitlocker")["datos"].is_null());

        assert_eq!(sonda("baterias")["estado"], "no_aplica");
        assert_eq!(sonda("baterias")["motivo"], "este equipo no tiene batería");

        assert_eq!(sonda("tareas")["estado"], "error");
        assert_eq!(sonda("tareas")["motivo"], "WMI no responde");
        assert_eq!(sonda("proxy")["estado"], "error");

        // Solo los errores de verdad cuentan como tales.
        assert_eq!(informe.sondas_con_error(), ["proxy", "tareas"]);
    }

    #[test]
    fn una_sonda_que_no_ha_corrido_se_anota_como_error() {
        let (app, _rx) = app_con_sondas(sondas_de_ejemplo());
        let informe = construir(&app, fecha());
        assert!(informe.sondas.values().all(|s| {
            s.estado == EstadoSonda::Error
                && s.motivo.as_deref() == Some("la sonda no se ha ejecutado")
                && s.datos.is_none()
        }));
        assert_eq!(informe.sondas_con_error().len(), informe.sondas.len());
        // Sin la sonda de hardware no hay número de serie, y el
        // identificador lo dice en lugar de inventarlo.
        assert_eq!(informe.equipo.numero_serie, None);
        assert!(
            informe.equipo.id.starts_with("SIN-SERIE_"),
            "{}",
            informe.equipo.id
        );
    }

    #[test]
    fn identificador_del_equipo_y_marca_de_fecha() {
        assert_eq!(
            id_equipo(Some("pf3abc12"), "Puesto-07"),
            "PF3ABC12_PUESTO-07"
        );
        assert_eq!(id_equipo(Some("  5CD123 "), " pc "), "5CD123_PC");
        assert_eq!(id_equipo(None, "pc"), "SIN-SERIE_PC");
        assert_eq!(id_equipo(Some("  "), "pc"), "SIN-SERIE_PC");
        let marca = marca(fecha());
        assert_eq!(marca.len(), 15);
        assert!(
            marca.starts_with("202612") && marca.as_bytes()[8] == b'_',
            "{marca}"
        );
    }

    #[test]
    fn el_texto_sigue_el_orden_cabecera_alertas_y_secciones_del_menu() {
        let mut app = app_con(vec![
            (id::BITLOCKER, Err(ErrorSonda::RequiereAdmin)),
            (id::TPM, Err(ErrorSonda::RequiereAdmin)),
        ]);
        let informe = construir(&app, fecha());
        let texto = texto(&mut app, &informe, fecha());

        assert!(
            texto.starts_with(&format!(
                "INFORME DE DIAGNÓSTICO · jomar-diag {}\n=====",
                env!("CARGO_PKG_VERSION")
            )),
            "{texto}"
        );
        let hitos = [
            "Equipo             puesto-07",
            "Número de serie    PF3ABC12",
            "Modelo             LENOVO ThinkPad E15 Gen 4",
            "Usuario            maria",
            "Elevado            no (informe generado sin administrador",
            "Unión              Entra √ Jomar",
            "Fecha              ",
            "Herramienta        jomar-diag",
            "Identificador      PF3ABC12_PUESTO-07",
            "ALERTAS\n-------",
            "[CRÍTICA] Defender: protección en tiempo real desactivada",
            "[AVISO]   Hay un reinicio pendiente",
            "1. RESUMEN\n==========",
            "2. CPU\n",
            "3. MEMORIA\n",
            "4. DISCOS\n",
            "5. PROCESOS\n",
            "6. RED\n",
            "7. ESCÁNER DE RED\n",
            "No se ha escaneado la red.",
            "8. DOMINIO / ENTRA ID\n",
            "9. USUARIOS\n",
            "10. SEGURIDAD\n",
            "NOTA: informe generado sin administrador. En esta sección falta: BitLocker, TPM.",
            "11. HARDWARE\n",
            "12. SOFTWARE\n",
            "13. SERVICIOS / INICIO\n",
            "14. EVENTOS\n",
            "ESTADO DE LAS SONDAS\n--------------------",
        ];
        let mut desde = 0;
        for hito in hitos {
            let posicion = texto[desde..]
                .find(hito)
                .unwrap_or_else(|| panic!("falta o está fuera de orden «{hito}» en:\n{texto}"));
            desde += posicion + hito.len();
        }
        // La sección Exportar no forma parte del informe.
        assert!(!texto.contains("15. EXPORTAR"), "{texto}");
        // La nota de administrador solo va en la sección afectada.
        assert_eq!(texto.matches("NOTA: informe generado sin").count(), 1);
        // Contenido de cada tipo de sección.
        for esperado in [
            "RAM                15,0 GB de 16,0 GB (94 %)",
            "Los 15 procesos que más memoria usan:",
            "4 procesos en ejecución.",
            "chrome.exe",
            "Samsung SSD 980",
            "JOMAR-Oficina",
            "AzureAD\\MaríaPeña",
            "Protección en tiempo real",
            "ThinkPad E15 Gen 4",
            "3 programas",
            "Google Chrome",
            "Cola de impresión",
            "pantallazo azul",
            "BitLocker                                  requiere administrador",
            "Wi-Fi                                      ok",
        ] {
            assert!(texto.contains(esperado), "falta «{esperado}» en:\n{texto}");
        }
        // En un fichero no hay nada que pulsar.
        assert!(!texto.contains("Pulsa / para buscar"), "{texto}");
        assert!(!texto.contains('\r'));
    }

    #[test]
    fn el_texto_de_un_informe_elevado_no_lleva_notas() {
        let mut app = app_con(Vec::new());
        app.admin = true;
        let informe = construir(&app, fecha());
        let texto = texto(&mut app, &informe, fecha());
        assert!(
            texto.contains("Elevado            sí (informe generado como administrador)"),
            "{texto}"
        );
        assert!(!texto.contains("NOTA:"), "{texto}");
    }

    #[test]
    fn las_secciones_largas_van_completas_y_la_pantalla_no_cambia() {
        let programas: Vec<Programa> = (0..300)
            .map(|n| Programa {
                nombre: format!("Programa número {n:03}"),
                version: "1.0".into(),
                editor: "Jomar".into(),
                instalado_el: String::new(),
                origen: OrigenPrograma::Equipo64,
            })
            .collect();
        let mut app = app_con(vec![(id::PROGRAMAS, Ok(Datos::Programas(programas)))]);
        // Lo que el usuario tiene en pantalla en ese momento.
        app.seccion = Seccion::Red;
        app.desplazamiento[Seccion::Software.indice()] = 7;
        app.software.filtro = "número 00".into();
        app.software.editando_filtro = true;

        let informe = construir(&app, fecha());
        let texto = texto(&mut app, &informe, fecha());
        assert!(texto.contains("300 programas"), "{texto}");
        for n in [0, 59, 60, 150, 299] {
            let nombre = format!("Programa número {n:03}");
            assert!(texto.contains(&nombre), "falta {nombre}");
        }
        // Windows y Microsoft 365 siguen ahí: la búsqueda no recorta.
        assert!(texto.contains("Canal actual"), "{texto}");

        assert_eq!(app.seccion, Seccion::Red);
        assert_eq!(app.desplazamiento[Seccion::Software.indice()], 7);
        assert_eq!(app.software.filtro, "número 00");
        assert!(app.software.editando_filtro);
    }

    #[test]
    fn sin_escaneo_el_json_lo_dice_con_un_nulo() {
        let app = app_con(Vec::new());
        let informe = construir(&app, fecha());
        assert_eq!(informe.escaneo_red, None);
        let json = serde_json::to_value(&informe).expect("serializar");
        assert!(json.get("escaneo_red").is_some_and(Value::is_null));
        // Un informe de antes del escáner (sin la clave) sigue leyéndose.
        let mut antiguo = json;
        antiguo
            .as_object_mut()
            .expect("objeto")
            .remove("escaneo_red");
        let leido: Informe = serde_json::from_value(antiguo).expect("compatible");
        assert_eq!(leido.escaneo_red, None);
        assert_eq!(leido.schema_version, 1);
    }

    #[test]
    fn el_escaneo_de_la_sesion_va_en_el_json_y_en_el_texto() {
        let (mut app, _rx) = crate::app::pruebas::app_escaneada();
        let informe = construir(&app, fecha());
        let json = serde_json::to_value(&informe).expect("serializar");
        let escaneo = &json["escaneo_red"];
        // Sigue siendo la versión 1 del esquema: solo se añade.
        assert_eq!(json["schema_version"], 1);
        assert_eq!(escaneo["subredes"], serde_json::json!(["192.168.1.0/24"]));
        assert_eq!(escaneo["direcciones"], 254);
        assert_eq!(escaneo["cancelado"], false);
        assert_eq!(escaneo["profundo"], false);
        let dispositivos = escaneo["dispositivos"].as_array().expect("dispositivos");
        assert_eq!(dispositivos.len(), 5);
        let impresora = &dispositivos[4];
        assert_eq!(impresora["ip"], "192.168.1.50");
        assert_eq!(impresora["mac"], "00:80:77:00:00:32");
        assert_eq!(impresora["tipo"], "Impresora");
        assert_eq!(impresora["puertos"], serde_json::json!([80, 631, 9100]));
        assert_eq!(impresora["impresora"]["origen"], "SNMP");
        assert_eq!(impresora["impresora"]["consumibles"][0]["nivel_pct"], 7);
        let pc = &dispositivos[1];
        assert_eq!(pc["nombre_netbios"], "PUESTO-07");
        assert_eq!(pc["smb1"], true);
        assert_eq!(pc["compartidos"]["recursos"][0]["nombre"], "Datos");
        assert_eq!(dispositivos[2]["mac_aleatoria"], true);
        assert_eq!(dispositivos[3]["es_este_equipo"], true);
        assert_eq!(dispositivos[0]["es_puerta_enlace"], true);
        assert!(escaneo["alertas"].as_array().is_some_and(|a| a.len() == 4));
        assert_eq!(escaneo["alertas"][0]["gravedad"], "critica");
        // Ida y vuelta completa.
        let leido: Informe =
            serde_json::from_str(&serde_json::to_string(&informe).expect("texto")).expect("leer");
        assert_eq!(leido, informe);

        let texto = texto(&mut app, &informe, fecha());
        for esperado in [
            "7. ESCÁNER DE RED\n=================",
            "Redes escaneadas   192.168.1.0/24 (254 direcciones) en ",
            "Dispositivos       5: 1 router o equipo de red, 1 PC Windows, 1 impresora",
            "[CRÍTICA] SMB 1 activado (protocolo obsoleto e inseguro) en: 192.168.1.20 (PUESTO-07)",
            "[AVISO]   Impresora 192.168.1.50 (Etiquetas): Tóner negro al 7 %",
            "192.168.1.1     00:00:0C:00:00:01  router o equipo de red  router.lan",
            "192.168.1.30    DA:A1:19:00:00:1E  móvil o tableta         -                         MAC aleatoria",
            "135 139 445 3389",
            "- (este equipo)",
            "Detalle:\n192.168.1.20 (PUESTO-07)\n  carpetas compartidas: Datos (Carpeta común)\n  SMB 1 activado",
            "192.168.1.50 (Etiquetas)\n  impresora Brother HL-L2350DW, serie E78098K1N123456 (datos por SNMP)\n    Tóner negro: 7 %\n    Tambor: 64 %",
        ] {
            assert!(texto.contains(esperado), "falta «{esperado}» en:\n{texto}");
        }
        assert!(!texto.contains("No se ha escaneado la red"), "{texto}");
        // Las secciones siguientes conservan su sitio.
        assert!(texto.contains("8. DOMINIO / ENTRA ID\n"), "{texto}");
    }

    #[test]
    fn un_escaneo_cancelado_se_advierte_en_el_texto() {
        let (mut app, _rx) = crate::app::pruebas::app_escaneada();
        if let Some(escaneo) = &mut app.escaner.resultado {
            escaneo.cancelado = true;
            escaneo.profundo = true;
            escaneo.alertas.clear();
        }
        let informe = construir(&app, fecha());
        let texto = texto(&mut app, &informe, fecha());
        assert!(texto.contains(", modo a fondo"), "{texto}");
        assert!(
            texto.contains("NOTA: el escaneo se canceló antes de terminar"),
            "{texto}"
        );
        assert!(texto.contains("Sin alertas en la red."), "{texto}");
    }

    #[test]
    fn ficheros_listos_para_escribir() {
        let (mut app, _rx) = app_de_ejemplo();
        let informe = construir(&app, fecha());
        let ambos = ficheros(&mut app, &informe, fecha(), Formatos::AMBOS).expect("ficheros");
        assert_eq!(
            ambos.iter().map(|f| f.extension).collect::<Vec<_>>(),
            ["txt", "json"]
        );
        // Texto: UTF-8 con BOM y solo finales CRLF.
        let txt = &ambos[0].contenido;
        assert_eq!(&txt[..3], [0xEF, 0xBB, 0xBF]);
        let cuerpo = std::str::from_utf8(&txt[3..]).expect("UTF-8");
        assert!(cuerpo.contains("INFORME DE DIAGNÓSTICO") && cuerpo.contains("María"));
        assert!(!cuerpo.replace("\r\n", "").contains(['\r', '\n']));
        // JSON: sin BOM (los analizadores no lo esperan) y válido.
        let json = &ambos[1].contenido;
        assert_eq!(json.first(), Some(&b'{'));
        let leido: Informe = serde_json::from_slice(json).expect("JSON");
        assert_eq!(leido, informe);

        let solo_json = Formatos {
            txt: false,
            json: true,
        };
        let uno = ficheros(&mut app, &informe, fecha(), solo_json).expect("solo JSON");
        assert_eq!(uno.len(), 1);
        assert_eq!(uno[0].extension, "json");
    }
}
