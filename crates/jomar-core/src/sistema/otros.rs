//! Implementación mínima para sistemas que no son Windows. Existe para que
//! el proyecto compile y sus tests se ejecuten en cualquier máquina (CI en
//! Linux incluida); todas las consultas responden «no disponible».

use crate::error::ErrorSonda;
use crate::types::{
    Activacion, Actualizacion, Antivirus, Bateria, ConfigRed, Defender, DiscoFisico,
    DispositivoConError, Elevacion, Evento, FiabilidadDisco, Hardware, Impresora, MemoriaFisica,
    MiembroGrupo, Office, Perfil, PerfilFirewall, Programa, ProgramaInicio, Proxy, PuertoEscucha,
    SeguridadSistema, ServicioDetenido, Sesion, TareaProgramada, Tpm, UnidadRed, Union,
    UsuarioActual, UsuarioLocal, Video, VolumenBitlocker, Wifi, Windows,
};

fn no_disponible<T>() -> Result<T, ErrorSonda> {
    Err(ErrorSonda::NoDisponible(
        "solo disponible en Windows".into(),
    ))
}

pub fn esta_elevado() -> bool {
    false
}

pub fn elevacion() -> Result<Elevacion, ErrorSonda> {
    no_disponible()
}

/// Fuera de Windows no hay ventana de consola a la que poner icono.
pub struct IconoConsola;

pub fn poner_icono_consola() -> Option<IconoConsola> {
    None
}

pub fn abrir_carpeta(_carpeta: &std::path::Path) -> Result<(), ErrorSonda> {
    no_disponible()
}

pub fn relanzar_elevado(_argumentos: &[String]) -> Result<(), ErrorSonda> {
    no_disponible()
}

pub fn union() -> Result<Union, ErrorSonda> {
    no_disponible()
}

pub fn usuario_actual() -> Result<UsuarioActual, ErrorSonda> {
    no_disponible()
}

pub fn sesiones() -> Result<Vec<Sesion>, ErrorSonda> {
    no_disponible()
}

pub fn usuarios_locales() -> Result<Vec<UsuarioLocal>, ErrorSonda> {
    no_disponible()
}

pub fn administradores() -> Result<Vec<MiembroGrupo>, ErrorSonda> {
    no_disponible()
}

pub fn perfiles() -> Result<Vec<Perfil>, ErrorSonda> {
    no_disponible()
}

pub fn defender() -> Result<Defender, ErrorSonda> {
    no_disponible()
}

pub fn antivirus() -> Result<Vec<Antivirus>, ErrorSonda> {
    no_disponible()
}

pub fn firewall() -> Result<Vec<PerfilFirewall>, ErrorSonda> {
    no_disponible()
}

pub fn bitlocker() -> Result<Vec<VolumenBitlocker>, ErrorSonda> {
    no_disponible()
}

pub fn seguridad_sistema() -> Result<SeguridadSistema, ErrorSonda> {
    no_disponible()
}

pub fn tpm() -> Result<Tpm, ErrorSonda> {
    no_disponible()
}

pub fn actualizaciones() -> Result<Vec<Actualizacion>, ErrorSonda> {
    no_disponible()
}

pub fn discos_fisicos() -> Result<Vec<DiscoFisico>, ErrorSonda> {
    no_disponible()
}

pub fn fiabilidad_discos() -> Result<Vec<FiabilidadDisco>, ErrorSonda> {
    no_disponible()
}

pub fn config_red() -> Result<Vec<ConfigRed>, ErrorSonda> {
    no_disponible()
}

pub fn wifi() -> Result<Vec<Wifi>, ErrorSonda> {
    no_disponible()
}

pub fn unidades_red() -> Result<Vec<UnidadRed>, ErrorSonda> {
    no_disponible()
}

pub fn proxy() -> Result<Proxy, ErrorSonda> {
    no_disponible()
}

pub fn puertos_escucha() -> Result<Vec<PuertoEscucha>, ErrorSonda> {
    no_disponible()
}

pub fn hardware() -> Result<Hardware, ErrorSonda> {
    no_disponible()
}

pub fn memoria_fisica() -> Result<MemoriaFisica, ErrorSonda> {
    no_disponible()
}

pub fn video() -> Result<Video, ErrorSonda> {
    no_disponible()
}

pub fn baterias() -> Result<Vec<Bateria>, ErrorSonda> {
    no_disponible()
}

pub fn impresoras() -> Result<Vec<Impresora>, ErrorSonda> {
    no_disponible()
}

pub fn dispositivos_con_error() -> Result<Vec<DispositivoConError>, ErrorSonda> {
    no_disponible()
}

pub fn windows() -> Result<Windows, ErrorSonda> {
    no_disponible()
}

pub fn activacion() -> Result<Activacion, ErrorSonda> {
    no_disponible()
}

pub fn office() -> Result<Option<Office>, ErrorSonda> {
    no_disponible()
}

pub fn programas() -> Result<Vec<Programa>, ErrorSonda> {
    no_disponible()
}

pub fn servicios_detenidos() -> Result<Vec<ServicioDetenido>, ErrorSonda> {
    no_disponible()
}

pub fn programas_inicio() -> Result<Vec<ProgramaInicio>, ErrorSonda> {
    no_disponible()
}

pub fn tareas_programadas() -> Result<Vec<TareaProgramada>, ErrorSonda> {
    no_disponible()
}

pub fn eventos_sistema() -> Result<Vec<Evento>, ErrorSonda> {
    no_disponible()
}

pub fn eventos_aplicacion() -> Result<Vec<Evento>, ErrorSonda> {
    no_disponible()
}

pub fn apagados_inesperados() -> Result<Vec<Evento>, ErrorSonda> {
    no_disponible()
}

/// Descubrimiento de equipos en la red: fuera de Windows no hay nada con
/// que hacerlo, así que nadie contesta.
pub mod descubrir {
    use std::net::Ipv4Addr;
    use std::time::Duration;

    pub fn ping(_ip: Ipv4Addr, _espera: Duration) -> Option<u32> {
        None
    }

    pub fn tabla_arp() -> Vec<(Ipv4Addr, [u8; 6])> {
        Vec::new()
    }

    pub fn arp(_ip: Ipv4Addr) -> Option<[u8; 6]> {
        None
    }

    pub fn nombre_dns(_ip: Ipv4Addr) -> Option<String> {
        None
    }

    pub fn recursos_compartidos(
        _ip: Ipv4Addr,
        _administrativos: bool,
    ) -> Option<crate::escaner::Compartidos> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn todo_responde_no_disponible_sin_fallar() {
        assert!(!esta_elevado());
        assert!(union().expect_err("sin Windows").es_esperado());
        assert!(defender().expect_err("sin Windows").es_esperado());
        assert!(
            relanzar_elevado(&[])
                .expect_err("sin Windows")
                .es_esperado()
        );
    }
}
