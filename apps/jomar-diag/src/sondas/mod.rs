//! Sondas de jomar-diag: cada una recoge un bloque de datos en un hilo del
//! pool y lo deja en el almacén como una variante de [`Datos`].

pub mod conectividad;

use std::sync::Arc;

use jomar_core::error::ErrorSonda;
use jomar_core::probe::{Contexto, Probe};
use jomar_core::sistema;
use jomar_core::types::{
    Actualizacion, Antivirus, Conexion, Defender, MiembroGrupo, Perfil, PerfilFirewall,
    SeguridadSistema, Sesion, Tpm, Union, UsuarioActual, UsuarioLocal, VolumenBitlocker,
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
}

/// Datos que puede devolver una sonda.
// Las variantes tienen tamaños muy distintos, pero solo existe un valor por
// sonda y siempre detrás de un `Arc`: no compensa añadir indirecciones.
#[allow(clippy::large_enum_variant)]
#[derive(Debug, Clone, PartialEq, Eq)]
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
}

pub type Sonda = Arc<dyn Probe<Datos>>;

/// Sonda que se limita a llamar a una consulta de `jomar_core::sistema`.
struct Consulta {
    id: &'static str,
    requiere_admin: bool,
    consulta: fn() -> Result<Datos, ErrorSonda>,
}

impl Probe<Datos> for Consulta {
    fn id(&self) -> &'static str {
        self.id
    }

    fn requiere_admin(&self) -> bool {
        self.requiere_admin
    }

    fn ejecutar(&self, _contexto: &Contexto) -> Result<Datos, ErrorSonda> {
        (self.consulta)()
    }
}

fn consulta(id: &'static str, consulta: fn() -> Result<Datos, ErrorSonda>) -> Sonda {
    Arc::new(Consulta {
        id,
        requiere_admin: false,
        consulta,
    })
}

/// Consulta que Windows solo responde a un proceso elevado.
fn consulta_admin(id: &'static str, consulta: fn() -> Result<Datos, ErrorSonda>) -> Sonda {
    Arc::new(Consulta {
        id,
        requiere_admin: true,
        consulta,
    })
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
        consulta_admin(id::BITLOCKER, || sistema::bitlocker().map(Datos::Bitlocker)),
        consulta(id::ANTIVIRUS, || sistema::antivirus().map(Datos::Antivirus)),
        consulta_admin(id::TPM, || sistema::tpm().map(Datos::Tpm)),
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
        consulta(id::ACTUALIZACIONES, || {
            sistema::actualizaciones().map(Datos::Actualizaciones)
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
        ],
        Seccion::Red => &[id::CONECTIVIDAD],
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
        for seccion in Seccion::TODAS {
            for id in de_seccion(seccion) {
                assert!(
                    ids.contains(id),
                    "{seccion:?} usa la sonda inexistente {id}"
                );
            }
        }
    }

    #[test]
    fn solo_bitlocker_y_tpm_exigen_administrador() {
        let con_admin: Vec<&str> = todas(&Config::default())
            .iter()
            .filter(|s| s.requiere_admin())
            .map(|s| s.id())
            .collect();
        assert_eq!(con_admin, [id::BITLOCKER, id::TPM]);
    }
}
