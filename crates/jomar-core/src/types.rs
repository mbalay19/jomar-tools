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

#[cfg(test)]
mod tests {
    use super::*;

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
