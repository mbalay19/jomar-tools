//! Configuración opcional de jomar-diag: `jomar-diag.toml` junto al
//! ejecutable. Si falta o tiene errores se usan los valores por defecto y se
//! avisa; nunca impide arrancar.

use std::time::Duration;

use jomar_core::config::{self, ErrorConfig};
use jomar_core::escaner::Opciones as Escaner;
use serde::Deserialize;

pub const NOMBRE_FICHERO: &str = "jomar-diag.toml";

#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct Config {
    pub conectividad: Conectividad,
    /// Escáner de la red local.
    pub escaner: Escaner,
}

/// Prueba de conectividad TCP de la sección Red.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct Conectividad {
    /// Destinos como `host` o `host:puerto`.
    pub hosts: Vec<String>,
    /// Puerto para los destinos que no indiquen uno.
    pub puerto: u16,
    pub tiempo_espera_ms: u64,
}

impl Default for Conectividad {
    fn default() -> Self {
        Self {
            hosts: [
                "login.microsoftonline.com",
                "graph.microsoft.com",
                "businesscentral.dynamics.com",
                "outlook.office365.com",
                "jomarempuriabrava.com",
                "github.com",
            ]
            .map(String::from)
            .to_vec(),
            puerto: 443,
            tiempo_espera_ms: 3_000,
        }
    }
}

impl Conectividad {
    /// Tiempo de espera acotado a valores razonables, por si en el fichero
    /// se cuela un 0 o una cifra desorbitada.
    pub fn tiempo_espera(&self) -> Duration {
        Duration::from_millis(self.tiempo_espera_ms.clamp(200, 30_000))
    }
}

/// Carga la configuración. El segundo valor es el aviso para la barra de
/// estado cuando no se ha podido usar el fichero.
pub fn cargar() -> (Config, Option<String>) {
    let Some(ruta) = config::junto_al_ejecutable(NOMBRE_FICHERO) else {
        return (
            Config::default(),
            Some(format!(
                "No se pudo localizar {NOMBRE_FICHERO}: se usan los valores por defecto"
            )),
        );
    };
    let (configuracion, error) = config::cargar_o_defecto::<Config>(&ruta);
    (configuracion, error.map(|e| aviso(&e)))
}

fn aviso(error: &ErrorConfig) -> String {
    match error {
        ErrorConfig::NoExiste(_) => {
            format!("Sin {NOMBRE_FICHERO} junto al ejecutable: se usan los valores por defecto")
        }
        otro => format!("{otro}. Se usan los valores por defecto"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn los_valores_por_defecto_incluyen_los_servicios_de_jomar() {
        let c = Config::default().conectividad;
        assert_eq!(c.puerto, 443);
        assert_eq!(c.hosts.len(), 6);
        assert!(c.hosts.iter().any(|h| h == "login.microsoftonline.com"));
        assert!(c.hosts.iter().any(|h| h == "jomarempuriabrava.com"));
    }

    #[test]
    fn un_fichero_parcial_conserva_el_resto_por_defecto() {
        let config: Config =
            toml::from_str("[conectividad]\nhosts = [\"intranet:8443\"]\n").expect("TOML válido");
        assert_eq!(config.conectividad.hosts, ["intranet:8443"]);
        assert_eq!(config.conectividad.puerto, 443);
        assert_eq!(config.conectividad.tiempo_espera_ms, 3_000);
    }

    #[test]
    fn opciones_del_escaner() {
        // Sin sección, todo por defecto.
        let config: Config = toml::from_str("").expect("TOML válido");
        assert_eq!(config.escaner, Escaner::default());
        assert_eq!(config.escaner.comunidad_snmp, "public");
        assert!(config.escaner.conocidos.is_empty());

        let config: Config = toml::from_str(
            r#"
            [escaner]
            subredes_extra = ["10.0.5.0/24"]
            excluir = ["192.168.1.200"]
            incluir_virtuales = true
            puertos = [80, 443, 9100]
            tiempo_ping_ms = 500
            tiempo_puerto_ms = 250
            comunidad_snmp = "jomar-lectura"
            recursos_administrativos = true
            limite_direcciones = 512

            [[escaner.conocidos]]
            mac = "00:80:77:11:22:33"
            nombre = "Etiquetadora"
            ubicacion = "Almacén"

            [[escaner.conocidos]]
            mac = "a8-41-f4-09-81-3e"
            nombre = "Portátil de sistemas"
            "#,
        )
        .expect("TOML válido");
        let e = &config.escaner;
        assert_eq!(e.subredes_extra, ["10.0.5.0/24"]);
        assert_eq!(e.excluir, ["192.168.1.200"]);
        assert!(e.incluir_virtuales && e.recursos_administrativos);
        assert_eq!(e.puertos, [80, 443, 9100]);
        assert_eq!((e.tiempo_ping_ms, e.tiempo_puerto_ms), (500, 250));
        assert_eq!(e.comunidad_snmp, "jomar-lectura");
        assert_eq!(e.limite_direcciones, 512);
        // Lo que no se indica conserva su valor por defecto.
        assert_eq!(e.paralelismo, 64);
        assert_eq!(e.conocidos.len(), 2);
        assert_eq!(e.conocidos[0].ubicacion, "Almacén");
        assert_eq!(e.conocidos[1].ubicacion, "");
        // La conectividad no se ve afectada.
        assert_eq!(config.conectividad, Conectividad::default());
    }

    #[test]
    fn el_tiempo_de_espera_se_acota() {
        let con = |tiempo_espera_ms| Conectividad {
            tiempo_espera_ms,
            ..Default::default()
        };
        assert_eq!(con(0).tiempo_espera(), Duration::from_millis(200));
        assert_eq!(con(10_000_000).tiempo_espera(), Duration::from_secs(30));
    }

    #[test]
    fn aviso_distingue_fichero_ausente_de_fichero_con_errores() {
        let ausente = aviso(&ErrorConfig::NoExiste("x".into()));
        assert!(ausente.starts_with("Sin jomar-diag.toml"));
    }
}
