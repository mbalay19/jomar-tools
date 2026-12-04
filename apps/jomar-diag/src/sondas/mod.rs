//! Sondas de jomar-diag: cada una recoge un bloque de datos en un hilo del
//! pool y lo deja en el almacén como una variante de [`Datos`].

pub mod conectividad;

use std::sync::Arc;

use serde::Serialize;

use jomar_core::error::ErrorSonda;
use jomar_core::probe::{Contexto, Probe};
use jomar_core::sistema;
use jomar_core::types::{
    Activacion, Actualizacion, Antivirus, Bateria, Conexion, ConfigRed, Defender, DiscoFisico,
    DispositivoConError, Evento, FiabilidadDisco, Hardware, Impresora, MemoriaFisica, MiembroGrupo,
    Office, Perfil, PerfilFirewall, Programa, ProgramaInicio, Proxy, PuertoEscucha,
    SeguridadSistema, ServicioDetenido, Sesion, TareaProgramada, Tpm, UnidadRed, Union,
    UsuarioActual, UsuarioLocal, Video, VolumenBitlocker, Wifi, Windows,
};

use crate::app::Seccion;
use crate::config::Config;

/// Identificadores de las sondas (clave en el almacén de resultados).
pub mod id {
    pub const CONECTIVIDAD: &str = "conectividad";
    pub const UNION: &str = "union";
    pub const USUARIO_ACTUAL: &str = "usuario_actual";
    pub const SESIONES: &str = "sesiones";
    pub const USUARIOS_LOCALES: &str = "usuarios_locales";
    pub const ADMINISTRADORES: &str = "administradores";
    pub const PERFILES: &str = "perfiles";
    pub const DEFENDER: &str = "defender";
    pub const ANTIVIRUS: &str = "antivirus";
    pub const FIREWALL: &str = "firewall";
    pub const BITLOCKER: &str = "bitlocker";
    pub const SEGURIDAD_SISTEMA: &str = "seguridad_sistema";
    pub const TPM: &str = "tpm";
    pub const ACTUALIZACIONES: &str = "actualizaciones";
    pub const DISCOS_FISICOS: &str = "discos_fisicos";
    pub const FIABILIDAD_DISCOS: &str = "fiabilidad_discos";
    pub const CONFIG_RED: &str = "config_red";
    pub const WIFI: &str = "wifi";
    pub const UNIDADES_RED: &str = "unidades_red";
    pub const PROXY: &str = "proxy";
    pub const PUERTOS: &str = "puertos";
    pub const HARDWARE: &str = "hardware";
    pub const MEMORIA_FISICA: &str = "memoria_fisica";
    pub const VIDEO: &str = "video";
    pub const BATERIAS: &str = "baterias";
    pub const IMPRESORAS: &str = "impresoras";
    pub const DISPOSITIVOS: &str = "dispositivos";
    pub const WINDOWS: &str = "windows";
    pub const ACTIVACION: &str = "activacion";
    pub const OFFICE: &str = "office";
    pub const PROGRAMAS: &str = "programas";
    pub const SERVICIOS: &str = "servicios";
    pub const INICIO: &str = "inicio";
    pub const TAREAS: &str = "tareas";
    pub const APAGADOS: &str = "apagados";
    pub const EVENTOS_SISTEMA: &str = "eventos_sistema";
    pub const EVENTOS_APLICACION: &str = "eventos_aplicacion";
}

/// Nombre legible de cada sonda, para el progreso de la exportación y
/// para el informe.
pub fn titulo(identificador: &str) -> &'static str {
    match identificador {
        id::CONECTIVIDAD => "Conectividad",
        id::UNION => "Unión a AD y Entra ID",
        id::USUARIO_ACTUAL => "Usuario actual",
        id::SESIONES => "Sesiones abiertas",
        id::USUARIOS_LOCALES => "Usuarios locales",
        id::ADMINISTRADORES => "Grupo de administradores",
        id::PERFILES => "Perfiles en disco",
        id::DEFENDER => "Microsoft Defender",
        id::ANTIVIRUS => "Antivirus registrado",
        id::FIREWALL => "Firewall",
        id::BITLOCKER => "BitLocker",
        id::SEGURIDAD_SISTEMA => "UAC, arranque seguro y reinicio pendiente",
        id::TPM => "TPM",
        id::ACTUALIZACIONES => "Actualizaciones instaladas",
        id::DISCOS_FISICOS => "Discos físicos",
        id::FIABILIDAD_DISCOS => "Fiabilidad de los discos",
        id::CONFIG_RED => "Configuración IP",
        id::WIFI => "Wi-Fi",
        id::UNIDADES_RED => "Unidades de red",
        id::PROXY => "Proxy",
        id::PUERTOS => "Puertos en escucha",
        id::HARDWARE => "Equipo, BIOS y procesador",
        id::MEMORIA_FISICA => "Módulos de memoria",
        id::VIDEO => "Gráficos y pantallas",
        id::BATERIAS => "Batería",
        id::IMPRESORAS => "Impresoras",
        id::DISPOSITIVOS => "Dispositivos con problemas",
        id::WINDOWS => "Versión de Windows",
        id::ACTIVACION => "Activación de Windows",
        id::OFFICE => "Microsoft 365",
        id::PROGRAMAS => "Programas instalados",
        id::SERVICIOS => "Servicios detenidos",
        id::INICIO => "Programas de inicio",
        id::TAREAS => "Tareas programadas",
        id::APAGADOS => "Apagados inesperados",
        id::EVENTOS_SISTEMA => "Errores del sistema",
        id::EVENTOS_APLICACION => "Errores de aplicaciones",
        _ => "Sonda sin nombre",
    }
}

/// Datos que puede devolver una sonda.
// Las variantes tienen tamaños muy distintos, pero solo existe un valor por
// sonda y siempre detrás de un `Arc`: no compensa añadir indirecciones.
#[allow(clippy::large_enum_variant)]
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
// En el informe JSON cada sonda lleva sus datos tal cual, sin el nombre de
// la variante: la sonda ya se identifica por su clave.
#[serde(untagged)]
pub enum Datos {
    Conectividad(Vec<Conexion>),
    Union(Union),
    UsuarioActual(UsuarioActual),
    Sesiones(Vec<Sesion>),
    UsuariosLocales(Vec<UsuarioLocal>),
    Administradores(Vec<MiembroGrupo>),
    Perfiles(Vec<Perfil>),
    Defender(Defender),
    Antivirus(Vec<Antivirus>),
    Firewall(Vec<PerfilFirewall>),
    Bitlocker(Vec<VolumenBitlocker>),
    SeguridadSistema(SeguridadSistema),
    Tpm(Tpm),
    Actualizaciones(Vec<Actualizacion>),
    DiscosFisicos(Vec<DiscoFisico>),
    FiabilidadDiscos(Vec<FiabilidadDisco>),
    ConfigRed(Vec<ConfigRed>),
    Wifi(Vec<Wifi>),
    UnidadesRed(Vec<UnidadRed>),
    Proxy(Proxy),
    Puertos(Vec<PuertoEscucha>),
    Hardware(Hardware),
    MemoriaFisica(MemoriaFisica),
    Video(Video),
    Baterias(Vec<Bateria>),
    Impresoras(Vec<Impresora>),
    Dispositivos(Vec<DispositivoConError>),
    Windows(Windows),
    Activacion(Activacion),
    /// `None` si no hay un Office de «Hacer clic y ejecutar» instalado.
    Office(Option<Office>),
    Programas(Vec<Programa>),
    Servicios(Vec<ServicioDetenido>),
    Inicio(Vec<ProgramaInicio>),
    Tareas(Vec<TareaProgramada>),
    /// La comparten las tres sondas del registro de eventos.
    Eventos(Vec<Evento>),
}

pub type Sonda = Arc<dyn Probe<Datos>>;

/// Sonda que se limita a llamar a una consulta de `jomar_core::sistema`.
struct Consulta {
    id: &'static str,
    consulta: fn() -> Result<Datos, ErrorSonda>,
}

impl Probe<Datos> for Consulta {
    fn id(&self) -> &'static str {
        self.id
    }

    fn ejecutar(&self, _contexto: &Contexto) -> Result<Datos, ErrorSonda> {
        (self.consulta)()
    }
}

fn consulta(id: &'static str, consulta: fn() -> Result<Datos, ErrorSonda>) -> Sonda {
    Arc::new(Consulta { id, consulta })
}

/// Todas las sondas de la herramienta, ya configuradas. El orden es el de
/// lanzamiento: primero lo que alimenta la cabecera y las alertas.
pub fn todas(config: &Config) -> Vec<Sonda> {
    vec![
        consulta(id::UNION, || sistema::union().map(Datos::Union)),
        consulta(id::SEGURIDAD_SISTEMA, || {
            sistema::seguridad_sistema().map(Datos::SeguridadSistema)
        }),
        consulta(id::DEFENDER, || sistema::defender().map(Datos::Defender)),
        consulta(id::FIREWALL, || sistema::firewall().map(Datos::Firewall)),
        consulta(id::BITLOCKER, || sistema::bitlocker().map(Datos::Bitlocker)),
        consulta(id::ANTIVIRUS, || sistema::antivirus().map(Datos::Antivirus)),
        consulta(id::DISCOS_FISICOS, || {
            sistema::discos_fisicos().map(Datos::DiscosFisicos)
        }),
        consulta(id::TPM, || sistema::tpm().map(Datos::Tpm)),
        consulta(id::USUARIO_ACTUAL, || {
            sistema::usuario_actual().map(Datos::UsuarioActual)
        }),
        consulta(id::SESIONES, || sistema::sesiones().map(Datos::Sesiones)),
        consulta(id::USUARIOS_LOCALES, || {
            sistema::usuarios_locales().map(Datos::UsuariosLocales)
        }),
        consulta(id::ADMINISTRADORES, || {
            sistema::administradores().map(Datos::Administradores)
        }),
        consulta(id::PERFILES, || sistema::perfiles().map(Datos::Perfiles)),
        Arc::new(conectividad::Conectividad::new(&config.conectividad)),
        consulta(id::CONFIG_RED, || {
            sistema::config_red().map(Datos::ConfigRed)
        }),
        consulta(id::WIFI, || sistema::wifi().map(Datos::Wifi)),
        consulta(id::UNIDADES_RED, || {
            sistema::unidades_red().map(Datos::UnidadesRed)
        }),
        consulta(id::PROXY, || sistema::proxy().map(Datos::Proxy)),
        consulta(id::PUERTOS, || {
            sistema::puertos_escucha().map(Datos::Puertos)
        }),
        consulta(id::DISPOSITIVOS, || {
            sistema::dispositivos_con_error().map(Datos::Dispositivos)
        }),
        consulta(id::HARDWARE, || sistema::hardware().map(Datos::Hardware)),
        consulta(id::MEMORIA_FISICA, || {
            sistema::memoria_fisica().map(Datos::MemoriaFisica)
        }),
        consulta(id::VIDEO, || sistema::video().map(Datos::Video)),
        consulta(id::BATERIAS, || sistema::baterias().map(Datos::Baterias)),
        consulta(id::IMPRESORAS, || {
            sistema::impresoras().map(Datos::Impresoras)
        }),
        consulta(id::WINDOWS, || sistema::windows().map(Datos::Windows)),
        consulta(id::OFFICE, || sistema::office().map(Datos::Office)),
        consulta(id::PROGRAMAS, || sistema::programas().map(Datos::Programas)),
        consulta(id::SERVICIOS, || {
            sistema::servicios_detenidos().map(Datos::Servicios)
        }),
        consulta(id::INICIO, || {
            sistema::programas_inicio().map(Datos::Inicio)
        }),
        consulta(id::TAREAS, || {
            sistema::tareas_programadas().map(Datos::Tareas)
        }),
        consulta(id::APAGADOS, || {
            sistema::apagados_inesperados().map(Datos::Eventos)
        }),
        consulta(id::EVENTOS_SISTEMA, || {
            sistema::eventos_sistema().map(Datos::Eventos)
        }),
        consulta(id::EVENTOS_APLICACION, || {
            sistema::eventos_aplicacion().map(Datos::Eventos)
        }),
        consulta(id::ACTUALIZACIONES, || {
            sistema::actualizaciones().map(Datos::Actualizaciones)
        }),
        consulta(id::FIABILIDAD_DISCOS, || {
            sistema::fiabilidad_discos().map(Datos::FiabilidadDiscos)
        }),
        // La más lenta de todas (varios segundos): al final de la cola.
        consulta(id::ACTIVACION, || {
            sistema::activacion().map(Datos::Activacion)
        }),
    ]
}

/// Sondas que alimentan cada sección; son las que relanza la tecla `r`.
pub fn de_seccion(seccion: Seccion) -> &'static [&'static str] {
    match seccion {
        // Las que intervienen en el panel de alertas.
        Seccion::Resumen => &[
            id::SEGURIDAD_SISTEMA,
            id::DEFENDER,
            id::FIREWALL,
            id::BITLOCKER,
            id::DISCOS_FISICOS,
            id::DISPOSITIVOS,
            id::CONFIG_RED,
        ],
        Seccion::Discos => &[id::DISCOS_FISICOS, id::FIABILIDAD_DISCOS],
        // El alcance del escáner sale de la configuración IP.
        Seccion::Escaner => &[id::CONFIG_RED],
        Seccion::Red => &[
            id::CONECTIVIDAD,
            id::CONFIG_RED,
            id::WIFI,
            id::UNIDADES_RED,
            id::PROXY,
            id::PUERTOS,
        ],
        Seccion::Dominio => &[id::UNION],
        Seccion::Usuarios => &[
            id::USUARIO_ACTUAL,
            id::SESIONES,
            id::USUARIOS_LOCALES,
            id::ADMINISTRADORES,
            id::PERFILES,
        ],
        Seccion::Seguridad => &[
            id::DEFENDER,
            id::ANTIVIRUS,
            id::FIREWALL,
            id::BITLOCKER,
            id::SEGURIDAD_SISTEMA,
            id::TPM,
            id::ACTUALIZACIONES,
        ],
        Seccion::Hardware => &[
            id::HARDWARE,
            id::MEMORIA_FISICA,
            id::VIDEO,
            id::BATERIAS,
            id::IMPRESORAS,
            id::DISPOSITIVOS,
        ],
        Seccion::Software => &[id::WINDOWS, id::ACTIVACION, id::OFFICE, id::PROGRAMAS],
        Seccion::Servicios => &[id::SERVICIOS, id::INICIO, id::TAREAS],
        Seccion::Eventos => &[id::APAGADOS, id::EVENTOS_SISTEMA, id::EVENTOS_APLICACION],
        _ => &[],
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;

    #[test]
    fn los_identificadores_son_unicos_y_las_secciones_solo_usan_sondas_existentes() {
        let sondas = todas(&Config::default());
        let ids: HashSet<&str> = sondas.iter().map(|s| s.id()).collect();
        assert_eq!(ids.len(), sondas.len(), "hay identificadores repetidos");
        // Todas tienen nombre propio para el informe, y ninguno se repite.
        let titulos: HashSet<&str> = sondas.iter().map(|s| titulo(s.id())).collect();
        assert_eq!(titulos.len(), sondas.len(), "hay títulos repetidos");
        assert!(!titulos.contains(titulo("no existe")));
        for seccion in Seccion::TODAS {
            for id in de_seccion(seccion) {
                assert!(
                    ids.contains(id),
                    "{seccion:?} usa la sonda inexistente {id}"
                );
            }
        }
    }
}
