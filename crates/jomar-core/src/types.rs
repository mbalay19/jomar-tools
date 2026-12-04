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
    /// Último uso del perfil de la cuenta (`AAAA-MM-DD HH:MM`, hora local),
    /// si tiene perfil en disco.
    #[serde(default)]
    pub ultimo_uso_perfil: Option<String>,
}

impl UsuarioLocal {
    /// Días desde el último cambio de contraseña, si el dato merece
    /// confianza. Windows da 0 cuando no lo sabe (cuentas integradas que
    /// nunca han tenido contraseña, cuentas vinculadas a una cuenta de
    /// Microsoft): un 0 solo se cree en una cuenta activa con inicios de
    /// sesión locales registrados.
    pub fn contrasena_dias_fiable(&self) -> Option<u32> {
        (self.contrasena_dias > 0 || (self.activo && self.ultimo_inicio.is_some()))
            .then_some(self.contrasena_dias)
    }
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
    /// Máscara de cada dirección de `ips`, en el mismo orden: notación de
    /// puntos para IPv4 y longitud de prefijo para IPv6.
    #[serde(default)]
    pub mascaras: Vec<String>,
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
    /// Errores de integridad del soporte (lo informan los discos NVMe).
    #[serde(default)]
    pub errores_medio: Option<u64>,
    /// Apagados sin aviso previo al disco (cortes de corriente).
    #[serde(default)]
    pub apagados_bruscos: Option<u64>,
    /// Falta el desgaste o las horas y Windows ha denegado la consulta que
    /// podría darlos: como administrador quizá aparezcan.
    #[serde(default)]
    pub falta_por_admin: bool,
}

impl FiabilidadDisco {
    /// `true` si el disco no ha informado de ningún contador.
    pub fn sin_datos(&self) -> bool {
        self.temperatura_c.is_none()
            && self.desgaste_pct.is_none()
            && self.horas_encendido.is_none()
            && self.errores_lectura.is_none()
            && self.errores_escritura.is_none()
            && self.errores_medio.is_none()
            && self.apagados_bruscos.is_none()
    }
}

// ---------------------------------------------------------------------------
// Hardware
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Equipo {
    pub fabricante: String,
    pub modelo: String,
    pub familia: String,
    pub sku: String,
    /// Número de serie del equipo (la etiqueta de servicio).
    pub serie: String,
    pub uuid: String,
    /// «portátil», «sobremesa», «todo en uno»…
    pub chasis: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Bios {
    pub fabricante: String,
    pub version: String,
    /// `AAAA-MM-DD`.
    pub fecha: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlacaBase {
    pub fabricante: String,
    pub modelo: String,
    pub version: String,
    pub serie: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Procesador {
    pub nombre: String,
    pub nucleos: u32,
    pub hilos: u32,
    /// Frecuencia nominal máxima.
    pub mhz: u32,
    pub zocalo: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Hardware {
    pub equipo: Equipo,
    pub bios: Bios,
    pub placa: PlacaBase,
    pub procesadores: Vec<Procesador>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModuloRam {
    /// Ranura de la placa («DIMM 1», «ChannelA-DIMM0»…).
    pub ranura: String,
    pub capacidad: u64,
    pub velocidad_mhz: Option<u32>,
    /// «DDR4», «DDR5»…
    pub tipo: String,
    /// «DIMM», «SODIMM»…
    pub formato: String,
    pub fabricante: String,
    pub referencia: String,
    pub serie: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MemoriaFisica {
    /// Ranuras de la placa, ocupadas o no.
    pub ranuras: Option<u32>,
    /// Memoria máxima que admite la placa, en bytes.
    pub maximo: Option<u64>,
    pub modulos: Vec<ModuloRam>,
}

impl MemoriaFisica {
    pub fn instalada(&self) -> u64 {
        self.modulos.iter().map(|m| m.capacidad).sum()
    }

    /// `true` si la memoria va soldada a la placa (LPDDR, o módulos que se
    /// declaran soldados): no se puede ampliar, y los datos de ranuras y
    /// de máximo que da la placa no significan nada.
    pub fn soldada(&self) -> bool {
        !self.modulos.is_empty()
            && self
                .modulos
                .iter()
                .all(|m| m.tipo.starts_with("LPDDR") || m.formato == "soldada")
    }

    /// Ranuras libres, si se conoce el total. En muchos portátiles con la
    /// memoria soldada el dato de la placa no es fiable y sale 0.
    pub fn ranuras_libres(&self) -> Option<u32> {
        let ocupadas = u32::try_from(self.modulos.len()).ok()?;
        self.ranuras.map(|total| total.saturating_sub(ocupadas))
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Grafica {
    pub nombre: String,
    /// Memoria de vídeo. Windows la informa con 32 bits: a partir de 4 GB
    /// el valor se queda en el tope.
    pub memoria: Option<u64>,
    pub controlador: String,
    pub controlador_fecha: Option<String>,
    /// «1920 x 1080 a 60 Hz»; vacía si no tiene pantalla activa.
    pub resolucion: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Monitor {
    pub fabricante: String,
    pub nombre: String,
    pub serie: String,
    pub anio: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Video {
    pub graficas: Vec<Grafica>,
    pub monitores: Vec<Monitor>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Bateria {
    pub nombre: String,
    pub carga_pct: Option<u32>,
    /// «cargando», «descargándose», «carga completa»…
    pub estado: String,
    /// Capacidad de fábrica.
    pub diseno_mwh: Option<u64>,
    /// Capacidad que alcanza hoy con la carga completa.
    pub plena_mwh: Option<u64>,
    pub ciclos: Option<u32>,
    /// Windows ha denegado la lectura de las capacidades o los ciclos.
    pub detalle_requiere_admin: bool,
}

impl Bateria {
    /// Capacidad actual respecto a la de fábrica, en tanto por ciento.
    pub fn salud_pct(&self) -> Option<u32> {
        let diseno = self.diseno_mwh.filter(|d| *d > 0)?;
        let plena = self.plena_mwh?;
        // Una batería nueva puede medir algo más que su capacidad nominal.
        u32::try_from((plena.saturating_mul(100) / diseno).min(100)).ok()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Impresora {
    pub nombre: String,
    pub predeterminada: bool,
    pub puerto: String,
    pub controlador: String,
    pub en_red: bool,
    pub compartida: bool,
    pub sin_conexion: bool,
    /// Cómo se conecta: «TCP/IP», «WSD», «IPP», «USB»…
    #[serde(default)]
    pub conexion: String,
    /// Dirección IP o nombre de la impresora en la red, si se conoce.
    #[serde(default)]
    pub direccion: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DispositivoConError {
    pub nombre: String,
    /// Clase del dispositivo («Net», «USB», «Display»…).
    pub clase: String,
    pub id: String,
    /// Código de problema del Administrador de dispositivos.
    pub codigo: u32,
    pub problema: String,
}

impl DispositivoConError {
    /// `false` si alguien lo desactivó a propósito: se lista, pero no es
    /// una avería.
    pub fn es_averia(&self) -> bool {
        // 22 = desactivado por el usuario; 29 = desactivado en el firmware.
        !matches!(self.codigo, 22 | 29)
    }
}

// ---------------------------------------------------------------------------
// Software
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Windows {
    /// «Microsoft Windows 11 Pro».
    pub nombre: String,
    /// Identificador de la edición («Professional», «Enterprise»…).
    pub edicion: String,
    /// Versión comercial («24H2»).
    pub version: String,
    /// Compilación con su revisión («26100.2314»).
    pub compilacion: String,
    pub arquitectura: String,
    /// `AAAA-MM-DD`.
    pub instalado_el: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum EstadoLicencia {
    Activado,
    SinLicencia,
    /// Funciona, pero con un plazo para activarse.
    PeriodoDeGracia,
    /// Sin activar y avisando al usuario.
    Notificacion,
    Desconocido,
}

impl EstadoLicencia {
    /// Interpreta `SoftwareLicensingProduct.LicenseStatus`.
    pub fn de_codigo(codigo: Option<i64>) -> Self {
        match codigo {
            Some(0) => Self::SinLicencia,
            Some(1) => Self::Activado,
            Some(2 | 3 | 4 | 6) => Self::PeriodoDeGracia,
            Some(5) => Self::Notificacion,
            _ => Self::Desconocido,
        }
    }

    pub fn texto(self) -> &'static str {
        match self {
            Self::Activado => "activado",
            Self::SinLicencia => "sin licencia",
            Self::PeriodoDeGracia => "en periodo de gracia",
            Self::Notificacion => "sin activar (modo de notificación)",
            Self::Desconocido => "estado desconocido",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Activacion {
    pub estado: EstadoLicencia,
    /// Nombre de la licencia («Windows(R), Professional edition»).
    pub producto: String,
    /// «OEM», «comercial», «por volumen (KMS)»…
    pub canal: String,
    /// Últimos cinco caracteres de la clave de producto.
    pub clave_parcial: String,
}

/// Microsoft 365 u Office instalado con «Hacer clic y ejecutar».
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Office {
    pub productos: Vec<String>,
    pub version: String,
    /// Canal de actualizaciones («Canal actual»…).
    pub canal: String,
    /// «x64» o «x86».
    pub arquitectura: String,
    pub idioma: String,
    pub actualizaciones: Option<bool>,
}

/// Lista de Windows de la que sale un programa instalado.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum OrigenPrograma {
    /// Para todos los usuarios, de 64 bits.
    Equipo64,
    /// Para todos los usuarios, de 32 bits.
    Equipo32,
    /// Solo para el usuario actual.
    Usuario,
}

impl OrigenPrograma {
    pub fn texto(self) -> &'static str {
        match self {
            Self::Equipo64 => "64 bits",
            Self::Equipo32 => "32 bits",
            Self::Usuario => "usuario",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Programa {
    pub nombre: String,
    pub version: String,
    pub editor: String,
    /// `AAAA-MM-DD`, o vacío si el instalador no la anotó.
    pub instalado_el: String,
    pub origen: OrigenPrograma,
}

impl Programa {
    /// `true` si el nombre o el editor contienen el texto buscado, sin
    /// distinguir mayúsculas. Un texto vacío coincide con todo.
    pub fn coincide(&self, busqueda: &str) -> bool {
        let busqueda = busqueda.trim().to_lowercase();
        busqueda.is_empty()
            || self.nombre.to_lowercase().contains(&busqueda)
            || self.editor.to_lowercase().contains(&busqueda)
    }
}

// ---------------------------------------------------------------------------
// Servicios e inicio
// ---------------------------------------------------------------------------

/// `ERROR_SERVICE_NEVER_STARTED`: Windows aún no ha intentado arrancarlo.
const SERVICIO_NUNCA_ARRANCADO: u32 = 1077;

/// Servicio de inicio automático que no está en marcha.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ServicioDetenido {
    /// Nombre interno («wuauserv»).
    pub nombre: String,
    /// Nombre para mostrar («Windows Update»).
    pub descripcion: String,
    /// «detenido», «arrancando»…
    pub estado: String,
    /// Código con el que terminó la última vez (0 = sin error).
    pub codigo_salida: u32,
    pub cuenta: String,
    /// Inicio automático retardado.
    pub retardado: bool,
    /// Windows lo arranca y lo para según haga falta.
    pub por_desencadenador: bool,
}

impl ServicioDetenido {
    /// `true` si terminó con un error: es el caso que merece atención.
    /// Muchos servicios automáticos están detenidos sin que pase nada
    /// (arrancan bajo demanda o terminan al acabar su trabajo).
    pub fn ha_fallado(&self) -> bool {
        self.codigo_salida != 0 && self.codigo_salida != SERVICIO_NUNCA_ARRANCADO
    }
}

/// Programa que arranca al iniciar sesión.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProgramaInicio {
    pub nombre: String,
    pub comando: String,
    /// «registro del equipo», «registro del usuario», «carpeta Inicio»…
    pub origen: String,
    pub usuario: String,
    /// El usuario lo ha desactivado en el Administrador de tareas.
    pub desactivado: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TareaProgramada {
    pub nombre: String,
    /// Carpeta del Programador de tareas («\», «\Fabricante\»).
    pub ruta: String,
    /// «lista», «desactivada», «en ejecución»…
    pub estado: String,
    pub autor: String,
    /// Programa que ejecuta, con sus argumentos; vacío si no se conoce.
    pub accion: String,
}

// ---------------------------------------------------------------------------
// Eventos
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum NivelEvento {
    Critico,
    Error,
    Aviso,
    Informacion,
}

impl NivelEvento {
    /// Interpreta el nivel de un evento de Windows. El 0 («siempre se
    /// registra») lo usan los orígenes antiguos para eventos informativos.
    pub fn de_codigo(codigo: u8) -> Self {
        match codigo {
            1 => Self::Critico,
            2 => Self::Error,
            3 => Self::Aviso,
            _ => Self::Informacion,
        }
    }

    pub fn texto(self) -> &'static str {
        match self {
            Self::Critico => "crítico",
            Self::Error => "error",
            Self::Aviso => "aviso",
            Self::Informacion => "información",
        }
    }
}

/// Evento del registro de Windows, o grupo de eventos iguales.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Evento {
    /// «System» o «Application».
    pub registro: String,
    /// Origen del evento («Service Control Manager», «Disk»…).
    pub proveedor: String,
    pub id: u32,
    pub nivel: NivelEvento,
    /// Fecha del evento (del más reciente, si es un grupo), en segundos
    /// desde 1970.
    pub fecha: i64,
    /// Mensaje en una sola línea; vacío si Windows no sabe redactarlo.
    pub mensaje: String,
    /// Cuántas veces se ha repetido en el periodo consultado.
    pub veces: u32,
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
    fn memoria_soldada() {
        let modulo = |tipo: &str, formato: &str| ModuloRam {
            ranura: "DIMM 0".into(),
            capacidad: 4 << 30,
            velocidad_mhz: Some(6400),
            tipo: tipo.into(),
            formato: formato.into(),
            fabricante: String::new(),
            referencia: String::new(),
            serie: String::new(),
        };
        let memoria = |modulos| MemoriaFisica {
            ranuras: Some(4),
            maximo: Some(64 << 30),
            modulos,
        };
        assert!(memoria(vec![modulo("LPDDR5", ""), modulo("LPDDR5", "")]).soldada());
        assert!(memoria(vec![modulo("LPDDR4", "")]).soldada());
        assert!(memoria(vec![modulo("DDR4", "soldada")]).soldada());
        assert!(!memoria(vec![modulo("DDR4", "SODIMM")]).soldada());
        // Un portátil con memoria soldada y además una ranura: es ampliable.
        assert!(!memoria(vec![modulo("LPDDR5", ""), modulo("DDR5", "SODIMM")]).soldada());
        assert!(!memoria(Vec::new()).soldada());
    }

    #[test]
    fn contrasena_sin_dato_real_y_contadores_vacios() {
        let usuario = |activo, ultimo_inicio, contrasena_dias| UsuarioLocal {
            nombre: "u".into(),
            nombre_completo: String::new(),
            comentario: String::new(),
            activo,
            bloqueado: false,
            administrador: false,
            ultimo_inicio,
            contrasena_dias,
            contrasena_caduca: true,
            contrasena_obligatoria: true,
            ultimo_uso_perfil: None,
        };
        // Cuenta integrada desactivada: el 0 no es un dato.
        assert_eq!(usuario(false, None, 0).contrasena_dias_fiable(), None);
        // Cuenta vinculada a Microsoft: activa, pero sin inicio local.
        assert_eq!(usuario(true, None, 0).contrasena_dias_fiable(), None);
        // Cambiada hoy de verdad.
        assert_eq!(
            usuario(true, Some(1_796_000_000), 0).contrasena_dias_fiable(),
            Some(0)
        );
        assert_eq!(
            usuario(false, None, 900).contrasena_dias_fiable(),
            Some(900)
        );

        let mut contadores = FiabilidadDisco {
            id: "0".into(),
            temperatura_c: None,
            desgaste_pct: None,
            horas_encendido: None,
            errores_lectura: None,
            errores_escritura: None,
            errores_medio: None,
            apagados_bruscos: None,
            falta_por_admin: false,
        };
        assert!(contadores.sin_datos());
        contadores.errores_medio = Some(0);
        assert!(!contadores.sin_datos());
    }

    #[test]
    fn memoria_instalada_ranuras_libres_y_salud_de_la_bateria() {
        const GB: u64 = 1024 * 1024 * 1024;
        let modulo = |capacidad| ModuloRam {
            ranura: "DIMM".into(),
            capacidad,
            velocidad_mhz: None,
            tipo: "DDR4".into(),
            formato: "SODIMM".into(),
            fabricante: String::new(),
            referencia: String::new(),
            serie: String::new(),
        };
        let mut memoria = MemoriaFisica {
            ranuras: Some(4),
            maximo: None,
            modulos: vec![modulo(8 * GB), modulo(8 * GB)],
        };
        assert_eq!(memoria.instalada(), 16 * GB);
        assert_eq!(memoria.ranuras_libres(), Some(2));
        // Dato de placa incoherente (memoria soldada): nunca negativo.
        memoria.ranuras = Some(1);
        assert_eq!(memoria.ranuras_libres(), Some(0));
        memoria.ranuras = None;
        assert_eq!(memoria.ranuras_libres(), None);

        let bateria = |diseno, plena| Bateria {
            nombre: "BAT0".into(),
            carga_pct: Some(80),
            estado: "cargando".into(),
            diseno_mwh: diseno,
            plena_mwh: plena,
            ciclos: None,
            detalle_requiere_admin: false,
        };
        assert_eq!(bateria(Some(50_000), Some(40_000)).salud_pct(), Some(80));
        assert_eq!(bateria(Some(50_000), Some(51_000)).salud_pct(), Some(100));
        assert_eq!(bateria(Some(0), Some(40_000)).salud_pct(), None);
        assert_eq!(bateria(None, Some(40_000)).salud_pct(), None);
        assert_eq!(bateria(Some(50_000), None).salud_pct(), None);
    }

    #[test]
    fn un_dispositivo_desactivado_a_proposito_no_es_una_averia() {
        let dispositivo = |codigo| DispositivoConError {
            nombre: "Adaptador".into(),
            clase: "Net".into(),
            id: String::new(),
            codigo,
            problema: String::new(),
        };
        assert!(!dispositivo(22).es_averia());
        assert!(!dispositivo(29).es_averia());
        assert!(dispositivo(28).es_averia());
        assert!(dispositivo(43).es_averia());
    }

    #[test]
    fn estado_de_la_licencia_desde_el_codigo_de_windows() {
        assert_eq!(EstadoLicencia::de_codigo(Some(1)), EstadoLicencia::Activado);
        assert_eq!(
            EstadoLicencia::de_codigo(Some(0)),
            EstadoLicencia::SinLicencia
        );
        for gracia in [2, 3, 4, 6] {
            assert_eq!(
                EstadoLicencia::de_codigo(Some(gracia)),
                EstadoLicencia::PeriodoDeGracia
            );
        }
        assert_eq!(
            EstadoLicencia::de_codigo(Some(5)),
            EstadoLicencia::Notificacion
        );
        assert_eq!(EstadoLicencia::de_codigo(None), EstadoLicencia::Desconocido);
        assert_eq!(
            EstadoLicencia::de_codigo(Some(99)),
            EstadoLicencia::Desconocido
        );
    }

    #[test]
    fn busqueda_de_programas_por_nombre_o_editor() {
        let programa = Programa {
            nombre: "Compañía Ñandú Contabilidad".into(),
            version: "1.0".into(),
            editor: "Jomar Software".into(),
            instalado_el: String::new(),
            origen: OrigenPrograma::Equipo64,
        };
        assert!(programa.coincide(""));
        assert!(programa.coincide("  "));
        assert!(programa.coincide("ñandú"));
        assert!(programa.coincide("CONTA"));
        assert!(programa.coincide(" jomar "));
        assert!(!programa.coincide("office"));
    }

    #[test]
    fn un_servicio_detenido_solo_ha_fallado_si_termino_con_error() {
        let servicio = |codigo_salida| ServicioDetenido {
            nombre: "svc".into(),
            descripcion: "Servicio".into(),
            estado: "detenido".into(),
            codigo_salida,
            cuenta: "LocalSystem".into(),
            retardado: false,
            por_desencadenador: false,
        };
        assert!(!servicio(0).ha_fallado());
        // «Nunca arrancado» no es un fallo: aún no le ha tocado.
        assert!(!servicio(1077).ha_fallado());
        assert!(servicio(1).ha_fallado());
        assert!(servicio(1067).ha_fallado());
    }

    #[test]
    fn nivel_de_un_evento_desde_el_codigo_de_windows() {
        assert_eq!(NivelEvento::de_codigo(1), NivelEvento::Critico);
        assert_eq!(NivelEvento::de_codigo(2), NivelEvento::Error);
        assert_eq!(NivelEvento::de_codigo(3), NivelEvento::Aviso);
        assert_eq!(NivelEvento::de_codigo(4), NivelEvento::Informacion);
        assert_eq!(NivelEvento::de_codigo(0), NivelEvento::Informacion);
        assert_eq!(NivelEvento::Critico.texto(), "crítico");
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
