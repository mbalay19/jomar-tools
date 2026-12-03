//! Tipos de datos comunes que producen las sondas. Son serializables para
//! que el informe JSON sirva de base a un inventario.

use serde::{Deserialize, Serialize};

/// Resultado de una prueba de conexión TCP contra un servicio.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Conexion {
    pub host: String,
    pub puerto: u16,
    /// Tiempo del saludo TCP, sin contar la resolución DNS.
    pub latencia_ms: Option<u64>,
    /// Motivo del fallo, si no se pudo conectar.
    pub error: Option<String>,
}

impl Conexion {
    pub fn correcta(&self) -> bool {
        self.latencia_ms.is_some()
    }
}

// ---------------------------------------------------------------------------
// Dominio / Entra ID
// ---------------------------------------------------------------------------

/// Relación del equipo con un dominio de Active Directory local.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum EstadoAd {
    Dominio,
    GrupoDeTrabajo,
    SinUnir,
    Desconocido,
}

/// Tipo de relación del equipo con Microsoft Entra ID.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum TipoEntra {
    /// El equipo está unido (o unido de forma híbrida si además hay dominio).
    Unido,
    /// Solo hay una cuenta profesional registrada (Workplace Join).
    Registrado,
    Desconocido,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UnionEntra {
    pub tipo: TipoEntra,
    pub dispositivo_id: String,
    pub tenant_id: String,
    pub tenant_nombre: String,
    /// Dominio del proveedor de identidad (p. ej. `login.windows.net`).
    pub idp_dominio: String,
    /// Cuenta con la que se unió el equipo.
    pub usuario_union: String,
    /// Cuenta profesional del usuario actual, si Windows la informa.
    pub usuario_actual: String,
    /// URL de inscripción en MDM (Intune). Vacía si no está gestionado.
    pub mdm_url: String,
    pub mdm_cumplimiento_url: String,
}

impl UnionEntra {
    pub fn gestionado_por_mdm(&self) -> bool {
        !self.mdm_url.is_empty()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ControladorDominio {
    pub nombre: String,
    pub direccion: String,
    pub dominio: String,
    pub bosque: String,
    pub sitio: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Union {
    pub ad: EstadoAd,
    /// Nombre del dominio o del grupo de trabajo.
    pub ad_nombre: String,
    pub entra: Option<UnionEntra>,
    /// Motivo por el que no se pudo consultar Entra ID, si falló.
    pub entra_error: Option<String>,
    pub controlador: Option<ControladorDominio>,
    /// Motivo por el que no se localizó un controlador estando en dominio.
    pub controlador_error: Option<String>,
}

impl Union {
    /// Unido a un dominio local y a Entra ID a la vez.
    pub fn hibrido(&self) -> bool {
        self.ad == EstadoAd::Dominio
            && self
                .entra
                .as_ref()
                .is_some_and(|e| e.tipo == TipoEntra::Unido)
    }

    /// Texto corto para la cabecera: «Entra √ Tenant», «AD: dominio» o
    /// «Grupo de trabajo».
    pub fn resumen(&self) -> String {
        let entra = self
            .entra
            .as_ref()
            .filter(|e| e.tipo == TipoEntra::Unido)
            .map(|e| {
                if e.tenant_nombre.is_empty() {
                    e.tenant_id.as_str()
                } else {
                    e.tenant_nombre.as_str()
                }
            });
        match (entra, self.ad) {
            (Some(tenant), EstadoAd::Dominio) => {
                format!("Híbrido √ {tenant} · AD: {}", self.ad_nombre)
            }
            (Some(tenant), _) => format!("Entra √ {tenant}"),
            (None, EstadoAd::Dominio) => format!("AD: {}", self.ad_nombre),
            (None, EstadoAd::GrupoDeTrabajo) => "Grupo de trabajo".to_string(),
            (None, EstadoAd::SinUnir) => "Sin unir".to_string(),
            (None, EstadoAd::Desconocido) => "Unión desconocida".to_string(),
        }
    }
}

// ---------------------------------------------------------------------------
// Usuarios
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UsuarioActual {
    /// `DOMINIO\usuario`.
    pub cuenta: String,
    pub sid: String,
    pub elevado: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Sesion {
    pub id: u32,
    /// «Console», «RDP-Tcp#0»…
    pub estacion: String,
    pub usuario: String,
    pub dominio: String,
    pub estado: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UsuarioLocal {
    pub nombre: String,
    pub nombre_completo: String,
    pub comentario: String,
    pub activo: bool,
    pub bloqueado: bool,
    pub administrador: bool,
    /// Último inicio de sesión local, en segundos desde 1970. `None` si
    /// nunca ha iniciado sesión.
    pub ultimo_inicio: Option<i64>,
    /// Días desde el último cambio de contraseña.
    pub contrasena_dias: u32,
    pub contrasena_caduca: bool,
    pub contrasena_obligatoria: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MiembroGrupo {
    /// `DOMINIO\nombre`; vacío si Windows no sabe resolver el SID (cuentas
    /// de Entra ID sin conexión, cuentas borradas).
    pub cuenta: String,
    pub sid: String,
    /// «usuario», «grupo», «grupo conocido»…
    pub tipo: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Perfil {
    pub ruta: String,
    pub sid: String,
    pub cuenta: Option<String>,
    /// Fecha local `AAAA-MM-DD HH:MM`.
    pub ultimo_uso: Option<String>,
    pub cargado: bool,
}

// ---------------------------------------------------------------------------
// Seguridad
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Defender {
    pub antivirus_activado: Option<bool>,
    pub tiempo_real: Option<bool>,
    pub antispyware_activado: Option<bool>,
    pub proteccion_manipulacion: Option<bool>,
    /// «Normal», «Passive», «EDR Block Mode»…
    pub modo: String,
    pub version_producto: String,
    pub version_motor: String,
    pub version_firmas: String,
    pub firmas_dias: Option<u32>,
    pub firmas_actualizadas_el: Option<String>,
    pub ultimo_analisis_rapido: Option<String>,
    pub ultimo_analisis_completo: Option<String>,
}

/// Antivirus registrado en el Centro de seguridad de Windows.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Antivirus {
    pub nombre: String,
    pub estado_producto: u32,
    pub activado: bool,
    pub actualizado: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PerfilFirewall {
    /// «Dominio», «Privado» o «Público».
    pub nombre: String,
    pub activado: Option<bool>,
    pub entrada: String,
    pub salida: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VolumenBitlocker {
    pub unidad: String,
    /// «sistema», «datos» o «extraíble».
    pub tipo: String,
    /// `Some(true)` protegido, `Some(false)` sin protección, `None` si
    /// Windows no lo sabe (volumen bloqueado).
    pub protegido: Option<bool>,
    /// «cifrado», «sin cifrar», «cifrando»…
    pub conversion: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SeguridadSistema {
    pub uac_activado: Option<bool>,
    /// Descripción del nivel de aviso de UAC para administradores.
    pub uac_nivel: String,
    /// `None` si el equipo arranca en modo BIOS heredado o no se puede leer.
    pub arranque_seguro: Option<bool>,
    pub reinicio_pendiente: bool,
    pub reinicio_motivos: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Tpm {
    pub presente: bool,
    pub activado: Option<bool>,
    pub habilitado: Option<bool>,
    pub con_propietario: Option<bool>,
    /// Versión de la especificación («2.0»).
    pub version: String,
    pub fabricante: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Actualizacion {
    /// Identificador de la actualización («KB5031356»).
    pub id: String,
    pub descripcion: String,
    /// `AAAA-MM-DD` si se pudo interpretar; si no, tal como la da Windows.
    pub instalada_el: String,
}

// ---------------------------------------------------------------------------
// Red
// ---------------------------------------------------------------------------

/// Configuración IP de un adaptador de red.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConfigRed {
    pub adaptador: String,
    pub mac: String,
    pub dhcp: Option<bool>,
    pub servidor_dhcp: String,
    pub ips: Vec<String>,
    pub puertas_enlace: Vec<String>,
    pub dns: Vec<String>,
    pub sufijo_dns: String,
}

/// Adaptador Wi-Fi.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Wifi {
    pub adaptador: String,
    /// «conectado», «desconectado»…
    pub estado: String,
    pub conexion: Option<ConexionWifi>,
    /// Motivo por el que no se pudo leer la conexión estando conectado.
    pub error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConexionWifi {
    pub ssid: String,
    pub perfil: String,
    /// MAC del punto de acceso.
    pub bssid: String,
    /// Calidad de la señal, 0–100.
    pub senal_pct: u32,
    /// «Wi-Fi 6 (802.11ax)»…
    pub estandar: String,
    /// «WPA2-Personal»…
    pub seguridad: String,
    pub recepcion_kbps: u32,
    pub transmision_kbps: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UnidadRed {
    /// «Z:».
    pub letra: String,
    /// `\\servidor\carpeta`.
    pub ruta: String,
    /// Está conectada en esta sesión.
    pub conectada: bool,
    /// Windows la reconecta al iniciar sesión.
    pub recordada: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Proxy {
    /// Proxy del sistema (WinHTTP); vacío si la conexión es directa.
    pub winhttp: String,
    pub winhttp_excepciones: String,
    /// Motivo por el que no se pudo leer el proxy del usuario.
    pub usuario_error: Option<String>,
    pub usuario_autodeteccion: bool,
    /// URL del script de configuración automática (PAC).
    pub usuario_script: String,
    pub usuario_servidor: String,
    pub usuario_excepciones: String,
}

impl Proxy {
    /// Ni el sistema ni el usuario tienen proxy configurado.
    pub fn directo(&self) -> bool {
        self.winhttp.is_empty()
            && self.usuario_script.is_empty()
            && self.usuario_servidor.is_empty()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PuertoEscucha {
    pub puerto: u16,
    /// Direcciones locales en las que escucha (`0.0.0.0`, `::`, `127.0.0.1`…).
    pub direcciones: Vec<String>,
    pub pid: u32,
    /// Nombre del proceso; vacío si no se pudo averiguar.
    pub proceso: String,
}

impl PuertoEscucha {
    /// `true` si solo escucha en direcciones locales: no es accesible
    /// desde la red.
    pub fn solo_local(&self) -> bool {
        self.direcciones
            .iter()
            .all(|d| d.starts_with("127.") || d == "::1")
    }
}

// ---------------------------------------------------------------------------
// Discos físicos
// ---------------------------------------------------------------------------

/// Salud de un disco físico según Windows (`HealthStatus`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SaludDisco {
    Sano,
    /// Windows prevé un fallo o ha visto errores: conviene sustituirlo.
    Aviso,
    Malo,
    Desconocida,
}

impl SaludDisco {
    /// Interpreta `MSFT_PhysicalDisk.HealthStatus`.
    pub fn de_codigo(codigo: Option<i64>) -> Self {
        match codigo {
            Some(0) => Self::Sano,
            Some(1) => Self::Aviso,
            Some(2) => Self::Malo,
            _ => Self::Desconocida,
        }
    }

    pub fn texto(self) -> &'static str {
        match self {
            Self::Sano => "sano",
            Self::Aviso => "con avisos",
            Self::Malo => "en mal estado",
            Self::Desconocida => "salud desconocida",
        }
    }

    /// `true` si Windows ha detectado un problema (no si simplemente no
    /// sabe decir nada del disco, como pasa con algunos USB).
    pub fn con_problemas(self) -> bool {
        matches!(self, Self::Aviso | Self::Malo)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiscoFisico {
    /// Identificador de Windows; enlaza con [`FiabilidadDisco::id`].
    pub id: String,
    pub nombre: String,
    /// «SSD», «HDD»… o «tipo desconocido».
    pub tipo: String,
    /// «NVMe», «SATA», «USB»…
    pub bus: String,
    pub tamano: u64,
    pub serie: String,
    pub firmware: String,
    pub salud: SaludDisco,
    /// Estado operativo («correcto», «fallo previsto»…).
    pub estado: String,
}

/// Contadores de fiabilidad de un disco. Cada uno es opcional porque no
/// todos los discos los ofrecen.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FiabilidadDisco {
    pub id: String,
    pub temperatura_c: Option<u32>,
    /// Vida consumida de un SSD, en tanto por ciento.
    pub desgaste_pct: Option<u32>,
    pub horas_encendido: Option<u64>,
    pub errores_lectura: Option<u64>,
    pub errores_escritura: Option<u64>,
}

/// Tipo de token del proceso, según `TokenElevationType`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum TipoElevacion {
    /// Token único, sin pareja: UAC desactivado, la cuenta Administrador
    /// integrada o un usuario estándar.
    Predeterminado,
    /// Token completo de un administrador: el proceso está elevado.
    Completo,
    /// Token filtrado de un administrador: el proceso no está elevado.
    Limitado,
    Desconocido,
}

impl TipoElevacion {
    /// Interpreta el valor de `TOKEN_ELEVATION_TYPE`.
    pub fn de_codigo(codigo: u32) -> Self {
        match codigo {
            1 => Self::Predeterminado,
            2 => Self::Completo,
            3 => Self::Limitado,
            _ => Self::Desconocido,
        }
    }
}

/// Elevación del proceso.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Elevacion {
    pub elevado: bool,
    pub tipo: TipoElevacion,
}

impl Elevacion {
    /// Interpreta lo leído del token: `TOKEN_ELEVATION.TokenIsElevated` y
    /// `TOKEN_ELEVATION_TYPE`. Manda el primero; si no se pudo leer, solo
    /// un token completo se considera elevado.
    pub fn de_token(token_elevado: Option<u32>, tipo: Option<u32>) -> Self {
        let tipo = tipo.map_or(TipoElevacion::Desconocido, TipoElevacion::de_codigo);
        let elevado = match token_elevado {
            Some(valor) => valor != 0,
            None => tipo == TipoElevacion::Completo,
        };
        Self { elevado, tipo }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tipo_de_elevacion_desde_el_codigo_de_windows() {
        assert_eq!(TipoElevacion::de_codigo(1), TipoElevacion::Predeterminado);
        assert_eq!(TipoElevacion::de_codigo(2), TipoElevacion::Completo);
        assert_eq!(TipoElevacion::de_codigo(3), TipoElevacion::Limitado);
        for raro in [0, 4, u32::MAX] {
            assert_eq!(TipoElevacion::de_codigo(raro), TipoElevacion::Desconocido);
        }
    }

    #[test]
    fn elevacion_desde_los_datos_del_token() {
        let caso = |elevado, tipo| Elevacion::de_token(elevado, tipo);
        // Administrador que ha aceptado el UAC.
        assert_eq!(
            caso(Some(1), Some(2)),
            Elevacion {
                elevado: true,
                tipo: TipoElevacion::Completo
            }
        );
        // El mismo administrador sin elevar.
        assert_eq!(
            caso(Some(0), Some(3)),
            Elevacion {
                elevado: false,
                tipo: TipoElevacion::Limitado
            }
        );
        // UAC desactivado o cuenta Administrador integrada: elevado sin pareja.
        assert!(caso(Some(1), Some(1)).elevado);
        // Usuario estándar.
        assert!(!caso(Some(0), Some(1)).elevado);
        // Cualquier valor distinto de cero cuenta como elevado.
        assert!(caso(Some(0xFFFF_FFFF), None).elevado);
        // Sin TokenElevation decide el tipo, y solo el completo eleva.
        assert!(caso(None, Some(2)).elevado);
        assert!(!caso(None, Some(3)).elevado);
        assert!(!caso(None, Some(1)).elevado);
        assert_eq!(
            caso(None, None),
            Elevacion {
                elevado: false,
                tipo: TipoElevacion::Desconocido
            }
        );
    }

    #[test]
    fn proxy_directo_y_puerto_solo_local() {
        let mut proxy = Proxy {
            winhttp: String::new(),
            winhttp_excepciones: String::new(),
            usuario_error: None,
            usuario_autodeteccion: true,
            usuario_script: String::new(),
            usuario_servidor: String::new(),
            usuario_excepciones: String::new(),
        };
        // La detección automática sin script ni servidor no es un proxy.
        assert!(proxy.directo());
        proxy.usuario_servidor = "proxy.jomar.example:8080".into();
        assert!(!proxy.directo());

        let puerto = |direcciones: &[&str]| PuertoEscucha {
            puerto: 5040,
            direcciones: direcciones.iter().map(|d| (*d).to_owned()).collect(),
            pid: 4,
            proceso: String::new(),
        };
        assert!(puerto(&["127.0.0.1", "::1"]).solo_local());
        assert!(!puerto(&["127.0.0.1", "0.0.0.0"]).solo_local());
        assert!(!puerto(&["192.168.1.20"]).solo_local());
    }

    #[test]
    fn salud_de_un_disco_desde_el_codigo_de_windows() {
        assert_eq!(SaludDisco::de_codigo(Some(0)), SaludDisco::Sano);
        assert_eq!(SaludDisco::de_codigo(Some(1)), SaludDisco::Aviso);
        assert_eq!(SaludDisco::de_codigo(Some(2)), SaludDisco::Malo);
        assert_eq!(SaludDisco::de_codigo(Some(5)), SaludDisco::Desconocida);
        assert_eq!(SaludDisco::de_codigo(None), SaludDisco::Desconocida);
        assert!(SaludDisco::Aviso.con_problemas() && SaludDisco::Malo.con_problemas());
        // No saber no es un problema: no debe disparar una alerta.
        assert!(!SaludDisco::Sano.con_problemas() && !SaludDisco::Desconocida.con_problemas());
    }

    fn entra(tipo: TipoEntra, tenant: &str) -> UnionEntra {
        UnionEntra {
            tipo,
            dispositivo_id: "id".into(),
            tenant_id: "0000-1111".into(),
            tenant_nombre: tenant.into(),
            idp_dominio: String::new(),
            usuario_union: String::new(),
            usuario_actual: String::new(),
            mdm_url: String::new(),
            mdm_cumplimiento_url: String::new(),
        }
    }

    fn union(ad: EstadoAd, nombre: &str, entra: Option<UnionEntra>) -> Union {
        Union {
            ad,
            ad_nombre: nombre.into(),
            entra,
            entra_error: None,
            controlador: None,
            controlador_error: None,
        }
    }

    #[test]
    fn resumen_de_union_para_la_cabecera() {
        let u = union(
            EstadoAd::GrupoDeTrabajo,
            "WORKGROUP",
            Some(entra(TipoEntra::Unido, "Jomar")),
        );
        assert_eq!(u.resumen(), "Entra √ Jomar");
        assert!(!u.hibrido());

        let u = union(EstadoAd::Dominio, "jomar.local", None);
        assert_eq!(u.resumen(), "AD: jomar.local");

        let u = union(
            EstadoAd::Dominio,
            "jomar.local",
            Some(entra(TipoEntra::Unido, "Jomar")),
        );
        assert_eq!(u.resumen(), "Híbrido √ Jomar · AD: jomar.local");
        assert!(u.hibrido());

        let u = union(EstadoAd::GrupoDeTrabajo, "WORKGROUP", None);
        assert_eq!(u.resumen(), "Grupo de trabajo");
    }

    #[test]
    fn una_cuenta_solo_registrada_no_cuenta_como_union() {
        let u = union(
            EstadoAd::GrupoDeTrabajo,
            "WORKGROUP",
            Some(entra(TipoEntra::Registrado, "Jomar")),
        );
        assert_eq!(u.resumen(), "Grupo de trabajo");
    }

    #[test]
    fn sin_nombre_de_tenant_se_muestra_su_id() {
        let u = union(
            EstadoAd::GrupoDeTrabajo,
            "WORKGROUP",
            Some(entra(TipoEntra::Unido, "")),
        );
        assert_eq!(u.resumen(), "Entra √ 0000-1111");
    }
}
