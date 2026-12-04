//! Red: configuración IP, Wi-Fi, unidades de red, proxy y puertos en
//! escucha.

use core::ffi::c_void;
use std::collections::{BTreeMap, HashMap};

use windows::Win32::Foundation::{FreeLibrary, HMODULE};
use windows::Win32::Foundation::{GlobalFree, HANDLE, HGLOBAL, NO_ERROR};
use windows::Win32::NetworkManagement::IpHelper::{
    GetExtendedTcpTable, TCP_TABLE_OWNER_PID_LISTENER,
};
use windows::Win32::NetworkManagement::WNet::WNetGetConnectionW;
use windows::Win32::NetworkManagement::WiFi::{
    WLAN_CONNECTION_ATTRIBUTES, WLAN_INTERFACE_INFO, WLAN_INTERFACE_INFO_LIST,
    wlan_interface_state_connected, wlan_intf_opcode_current_connection,
};
use windows::Win32::Networking::WinHttp::{
    WINHTTP_CURRENT_USER_IE_PROXY_CONFIG, WINHTTP_PROXY_INFO, WinHttpGetDefaultProxyConfiguration,
    WinHttpGetIEProxyConfigForCurrentUser,
};
use windows::Win32::Storage::FileSystem::{GetDriveTypeW, GetLogicalDrives};
use windows::Win32::System::LibraryLoader::{
    GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW,
};
use windows::core::{GUID, PCSTR, s, w};
use windows::core::{PCWSTR, PWSTR};

use super::registro::{self, Raiz};
use super::{ACCESO_DENEGADO, ancho, error_win32, error_windows, texto, wmi};
use crate::error::ErrorSonda;
use crate::sistema::decodificar;
use crate::types::{ConexionWifi, ConfigRed, Proxy, PuertoEscucha, UnidadRed, Wifi};

/// Versión de la API de WLAN que se pide (la de Windows Vista en adelante).
const VERSION_WLAN: u32 = 2;
/// `ERROR_SERVICE_NOT_ACTIVE`: el servicio de configuración de WLAN está
/// parado, que es lo normal en un equipo sin adaptador Wi-Fi.
const SERVICIO_INACTIVO: u32 = 1062;
/// `DRIVE_REMOTE` de `GetDriveTypeW`.
const UNIDAD_REMOTA: u32 = 4;
/// Clave donde Windows recuerda las unidades de red del usuario.
const CLAVE_UNIDADES: &str = "Network";
/// Familias de direcciones de Winsock.
const AF_INET: u32 = 2;
const AF_INET6: u32 = 23;
/// `ERROR_INSUFFICIENT_BUFFER`.
const BUFER_INSUFICIENTE: u32 = 122;

/// Puerta de enlace, DNS y DHCP de cada adaptador con IP.
pub fn config_red() -> Result<Vec<ConfigRed>, ErrorSonda> {
    let filas = wmi::consultar(
        wmi::CIMV2,
        "SELECT Description, MACAddress, DHCPEnabled, DHCPServer, IPAddress, \
         DefaultIPGateway, DNSServerSearchOrder, DNSDomain, IPSubnet \
         FROM Win32_NetworkAdapterConfiguration WHERE IPEnabled = TRUE",
    )?;
    Ok(filas
        .iter()
        .map(|f| ConfigRed {
            adaptador: wmi::texto(f, "Description").unwrap_or_else(|| "adaptador".into()),
            mac: wmi::texto(f, "MACAddress").unwrap_or_default(),
            dhcp: wmi::booleano(f, "DHCPEnabled"),
            servidor_dhcp: wmi::texto(f, "DHCPServer").unwrap_or_default(),
            ips: wmi::textos(f, "IPAddress"),
            puertas_enlace: wmi::textos(f, "DefaultIPGateway"),
            dns: wmi::textos(f, "DNSServerSearchOrder"),
            sufijo_dns: wmi::texto(f, "DNSDomain").unwrap_or_default(),
            mascaras: wmi::textos(f, "IPSubnet"),
        })
        .collect())
}

type FnAbrir = unsafe extern "system" fn(u32, *const c_void, *mut u32, *mut HANDLE) -> u32;
type FnCerrar = unsafe extern "system" fn(HANDLE, *const c_void) -> u32;
type FnEnumerar =
    unsafe extern "system" fn(HANDLE, *const c_void, *mut *mut WLAN_INTERFACE_INFO_LIST) -> u32;
type FnConsultar = unsafe extern "system" fn(
    HANDLE,
    *const GUID,
    i32,
    *const c_void,
    *mut u32,
    *mut *mut c_void,
    *mut i32,
) -> u32;
type FnLiberar = unsafe extern "system" fn(*const c_void);

/// Funciones de `wlanapi.dll`, cargadas en el momento de usarlas.
///
/// No se enlazan de forma estática porque esa DLL no existe en todos los
/// Windows (las ediciones Server no la traen si no se instala el servicio
/// de LAN inalámbrica): con un enlace estático el ejecutable ni siquiera
/// arrancaría en ellos.
struct ApiWlan {
    modulo: HMODULE,
    abrir: FnAbrir,
    cerrar: FnCerrar,
    enumerar: FnEnumerar,
    consultar: FnConsultar,
    liberar: FnLiberar,
}

impl ApiWlan {
    /// `None` si este Windows no tiene la API de WLAN.
    fn cargar() -> Option<Self> {
        // SAFETY: se carga una DLL del sistema por su nombre, buscándola
        // solo en System32.
        let modulo =
            unsafe { LoadLibraryExW(w!("wlanapi.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32) }
                .ok()?;
        let buscar = |nombre: PCSTR| {
            // SAFETY: `modulo` es un módulo cargado y `nombre` una cadena
            // terminada en nulo.
            unsafe { GetProcAddress(modulo, nombre) }
        };
        let funciones = (|| {
            Some((
                buscar(s!("WlanOpenHandle"))?,
                buscar(s!("WlanCloseHandle"))?,
                buscar(s!("WlanEnumInterfaces"))?,
                buscar(s!("WlanQueryInterface"))?,
                buscar(s!("WlanFreeMemory"))?,
            ))
        })();
        let Some((abrir, cerrar, enumerar, consultar, liberar)) = funciones else {
            // SAFETY: el módulo se acaba de cargar y no se ha usado.
            unsafe {
                let _ = FreeLibrary(modulo);
            }
            return None;
        };
        // SAFETY: cada puntero es la función exportada con ese nombre, cuya
        // firma documentada es la del tipo al que se convierte.
        unsafe {
            Some(Self {
                modulo,
                abrir: std::mem::transmute::<unsafe extern "system" fn() -> isize, FnAbrir>(abrir),
                cerrar: std::mem::transmute::<unsafe extern "system" fn() -> isize, FnCerrar>(
                    cerrar,
                ),
                enumerar: std::mem::transmute::<unsafe extern "system" fn() -> isize, FnEnumerar>(
                    enumerar,
                ),
                consultar: std::mem::transmute::<unsafe extern "system" fn() -> isize, FnConsultar>(
                    consultar,
                ),
                liberar: std::mem::transmute::<unsafe extern "system" fn() -> isize, FnLiberar>(
                    liberar,
                ),
            })
        }
    }
}

impl Drop for ApiWlan {
    fn drop(&mut self) {
        // SAFETY: el módulo lo cargó `cargar` y ya no queda ningún handle
        // ni memoria de la API en uso (sus guardas toman prestada esta
        // estructura, así que se sueltan antes).
        unsafe {
            let _ = FreeLibrary(self.modulo);
        }
    }
}

/// Sesión abierta con el servicio de WLAN.
struct Wlan<'a> {
    api: &'a ApiWlan,
    handle: HANDLE,
}

impl Drop for Wlan<'_> {
    fn drop(&mut self) {
        // SAFETY: el handle lo abrió `WlanOpenHandle` y solo se cierra aquí.
        unsafe {
            (self.api.cerrar)(self.handle, std::ptr::null());
        }
    }
}

/// Memoria reservada por la API de WLAN.
struct MemoriaWlan<'a>(&'a ApiWlan, *const c_void);

impl Drop for MemoriaWlan<'_> {
    fn drop(&mut self) {
        if !self.1.is_null() {
            // SAFETY: el puntero lo devolvió una función `Wlan…` y solo se
            // libera aquí, una vez.
            unsafe { (self.0.liberar)(self.1) };
        }
    }
}

/// Texto de un búfer UTF-16 de tamaño fijo, hasta el primer nulo.
fn de_bufer(bufer: &[u16]) -> String {
    let fin = bufer.iter().position(|c| *c == 0).unwrap_or(bufer.len());
    String::from_utf16_lossy(&bufer[..fin])
}

/// Adaptadores Wi-Fi y la red a la que está conectado cada uno. Una lista
/// vacía significa que el equipo no tiene Wi-Fi.
pub fn wifi() -> Result<Vec<Wifi>, ErrorSonda> {
    let Some(api) = ApiWlan::cargar() else {
        return Ok(Vec::new());
    };
    let mut version = 0u32;
    let mut handle = HANDLE::default();
    // SAFETY: los dos punteros de salida son variables locales.
    let codigo = unsafe {
        (api.abrir)(
            VERSION_WLAN,
            std::ptr::null(),
            &raw mut version,
            &raw mut handle,
        )
    };
    if codigo == SERVICIO_INACTIVO {
        return Ok(Vec::new());
    }
    if codigo != 0 {
        return Err(error_win32(codigo, "abrir el servicio de Wi-Fi"));
    }
    let wlan = Wlan { api: &api, handle };

    let mut lista: *mut WLAN_INTERFACE_INFO_LIST = std::ptr::null_mut();
    // SAFETY: `lista` recibe un puntero reservado por la API, que se libera
    // al soltar la guarda.
    let codigo = unsafe { (api.enumerar)(wlan.handle, std::ptr::null(), &raw mut lista) };
    if codigo != 0 {
        return Err(error_win32(codigo, "enumerar los adaptadores Wi-Fi"));
    }
    let _guarda = MemoriaWlan(&api, lista.cast());
    if lista.is_null() {
        return Ok(Vec::new());
    }
    // SAFETY: la API garantiza que tras la cabecera hay `dwNumberOfItems`
    // elementos consecutivos; la memoria vive hasta soltar la guarda.
    let adaptadores: &[WLAN_INTERFACE_INFO] = unsafe {
        std::slice::from_raw_parts(
            (*lista).InterfaceInfo.as_ptr(),
            (*lista).dwNumberOfItems as usize,
        )
    };
    Ok(adaptadores
        .iter()
        .map(|a| {
            let (conexion, error) = if a.isState == wlan_interface_state_connected {
                match conexion_actual(&wlan, a) {
                    Ok(conexion) => (Some(conexion), None),
                    Err(motivo) => (None, Some(motivo)),
                }
            } else {
                (None, None)
            };
            Wifi {
                adaptador: de_bufer(&a.strInterfaceDescription),
                estado: decodificar::estado_wifi(a.isState.0).into(),
                conexion,
                error,
            }
        })
        .collect())
}

/// Datos de la red a la que está asociado un adaptador.
fn conexion_actual(
    wlan: &Wlan<'_>,
    adaptador: &WLAN_INTERFACE_INFO,
) -> Result<ConexionWifi, String> {
    let mut tamano = 0u32;
    let mut datos: *mut c_void = std::ptr::null_mut();
    // SAFETY: el GUID pertenece a la lista aún viva y los punteros de
    // salida son variables locales.
    let codigo = unsafe {
        (wlan.api.consultar)(
            wlan.handle,
            &raw const adaptador.InterfaceGuid,
            wlan_intf_opcode_current_connection.0,
            std::ptr::null(),
            &raw mut tamano,
            &raw mut datos,
            std::ptr::null_mut(),
        )
    };
    let _guarda = MemoriaWlan(wlan.api, datos);
    if codigo == ACCESO_DENEGADO {
        // Desde Windows 11 24H2 el nombre de la red se considera un dato
        // de ubicación. No es cuestión de elevación.
        return Err(
            "Windows no deja leer la red: hay que activar los servicios de ubicación \
             (Configuración > Privacidad y seguridad > Ubicación)"
                .into(),
        );
    }
    if codigo != 0 {
        return Err(error_win32(codigo, "leer la conexión Wi-Fi").to_string());
    }
    if datos.is_null() || (tamano as usize) < size_of::<WLAN_CONNECTION_ATTRIBUTES>() {
        return Err("Windows no ha devuelto los datos de la conexión".into());
    }
    // SAFETY: se ha comprobado que el bloque tiene al menos el tamaño de la
    // estructura; la API lo reserva alineado y vive hasta soltar la guarda.
    let atributos = unsafe { &*datos.cast::<WLAN_CONNECTION_ATTRIBUTES>() };
    let asociacion = &atributos.wlanAssociationAttributes;
    let largo = (asociacion.dot11Ssid.uSSIDLength as usize).min(asociacion.dot11Ssid.ucSSID.len());
    Ok(ConexionWifi {
        ssid: String::from_utf8_lossy(&asociacion.dot11Ssid.ucSSID[..largo]).into_owned(),
        perfil: de_bufer(&atributos.strProfileName),
        bssid: decodificar::mac(&asociacion.dot11Bssid),
        senal_pct: asociacion.wlanSignalQuality.min(100),
        estandar: decodificar::estandar_wifi(asociacion.dot11PhyType.0).into(),
        seguridad: decodificar::seguridad_wifi(
            atributos.wlanSecurityAttributes.dot11AuthAlgorithm.0,
        )
        .into(),
        recepcion_kbps: asociacion.ulRxRate,
        transmision_kbps: asociacion.ulTxRate,
    })
}

/// Ruta remota de una unidad conectada en esta sesión (`X:` → `\\srv\dir`).
fn ruta_remota(unidad: &str) -> Option<String> {
    let local = ancho(unidad);
    let mut bufer = [0u16; 1024];
    let mut largo = bufer.len() as u32;
    // SAFETY: `local` termina en nulo y el búfer tiene `largo` caracteres.
    let codigo = unsafe {
        WNetGetConnectionW(
            PCWSTR(local.as_ptr()),
            Some(PWSTR(bufer.as_mut_ptr())),
            &raw mut largo,
        )
    };
    (codigo == NO_ERROR).then(|| de_bufer(&bufer))
}

/// Unidades de red: las conectadas ahora y las que Windows recuerda para
/// reconectar al iniciar sesión.
pub fn unidades_red() -> Result<Vec<UnidadRed>, ErrorSonda> {
    let mut unidades: BTreeMap<String, UnidadRed> = BTreeMap::new();
    // SAFETY: llamada sin argumentos; devuelve una máscara de bits.
    let mascara = unsafe { GetLogicalDrives() };
    for indice in 0..26u8 {
        if mascara & (1 << indice) == 0 {
            continue;
        }
        let unidad = format!("{}:", char::from(b'A' + indice));
        let raiz = ancho(&format!("{unidad}\\"));
        // SAFETY: `raiz` es una cadena UTF-16 terminada en nulo. La llamada
        // no accede a la red: solo consulta el tipo de unidad.
        if unsafe { GetDriveTypeW(PCWSTR(raiz.as_ptr())) } != UNIDAD_REMOTA {
            continue;
        }
        let ruta = ruta_remota(&unidad);
        unidades.insert(
            unidad.clone(),
            UnidadRed {
                letra: unidad,
                conectada: ruta.is_some(),
                ruta: ruta.unwrap_or_default(),
                recordada: false,
            },
        );
    }
    for letra in registro::subclaves(Raiz::Usuario, CLAVE_UNIDADES) {
        let ruta = registro::texto_en(
            Raiz::Usuario,
            &format!("{CLAVE_UNIDADES}\\{letra}"),
            "RemotePath",
        )
        .unwrap_or_default();
        let unidad = format!("{}:", letra.to_uppercase());
        let entrada = unidades.entry(unidad.clone()).or_insert(UnidadRed {
            letra: unidad,
            ruta: String::new(),
            conectada: false,
            recordada: false,
        });
        entrada.recordada = true;
        if entrada.ruta.is_empty() {
            entrada.ruta = ruta;
        }
    }
    Ok(unidades.into_values().collect())
}

/// Copia una cadena reservada por WinHTTP y libera su memoria.
///
/// # Safety
/// `cadena` debe ser nula o una cadena UTF-16 terminada en nulo reservada
/// con `GlobalAlloc`, que no se vuelva a usar después.
unsafe fn tomar(cadena: PWSTR) -> String {
    // SAFETY: lo garantiza el llamante.
    unsafe {
        let copia = texto(cadena);
        if !cadena.is_null() {
            // Devuelve un «error» cuando libera bien: no hay nada que mirar.
            let _ = GlobalFree(Some(HGLOBAL(cadena.0.cast())));
        }
        copia
    }
}

/// Proxy de WinHTTP (el del sistema, que usan los servicios) y proxy del
/// usuario (el de Configuración, que usan las aplicaciones).
pub fn proxy() -> Result<Proxy, ErrorSonda> {
    let mut sistema = WINHTTP_PROXY_INFO::default();
    // SAFETY: la estructura es local; las cadenas que devuelve se liberan
    // con `tomar`.
    unsafe { WinHttpGetDefaultProxyConfiguration(&raw mut sistema) }
        .map_err(|e| error_windows(&e, "leer el proxy de WinHTTP"))?;
    // SAFETY: cadenas recién devueltas por WinHTTP, usadas una sola vez.
    let (winhttp, winhttp_excepciones) =
        unsafe { (tomar(sistema.lpszProxy), tomar(sistema.lpszProxyBypass)) };

    let mut usuario = WINHTTP_CURRENT_USER_IE_PROXY_CONFIG::default();
    // SAFETY: igual que arriba.
    let leido = unsafe { WinHttpGetIEProxyConfigForCurrentUser(&raw mut usuario) };
    // SAFETY: si la llamada falló, los punteros siguen siendo nulos.
    let (script, servidor, excepciones) = unsafe {
        (
            tomar(usuario.lpszAutoConfigUrl),
            tomar(usuario.lpszProxy),
            tomar(usuario.lpszProxyBypass),
        )
    };
    Ok(Proxy {
        winhttp,
        winhttp_excepciones,
        usuario_error: leido.err().map(|e| e.message().trim().to_owned()),
        usuario_autodeteccion: usuario.fAutoDetect.as_bool(),
        usuario_script: script,
        usuario_servidor: servidor,
        usuario_excepciones: excepciones,
    })
}

/// Tabla de sockets TCP en escucha de una familia de direcciones, tal como
/// la devuelve `GetExtendedTcpTable`. El búfer es de `u32` porque todos los
/// campos de la tabla son enteros de 32 bits o bytes.
fn tabla_de_escuchas(familia: u32) -> Result<Vec<u32>, ErrorSonda> {
    let mut bufer: Vec<u32> = Vec::new();
    // La tabla puede crecer entre la llamada que pide el tamaño y la que la
    // lee: se reintenta unas pocas veces con margen.
    for _ in 0..5 {
        let mut bytes = u32::try_from(bufer.len() * 4).unwrap_or(u32::MAX);
        let destino = (!bufer.is_empty()).then(|| bufer.as_mut_ptr().cast());
        // SAFETY: si se pasa búfer, tiene `bytes` bytes escribibles; si no,
        // la llamada solo escribe el tamaño necesario en `bytes`.
        let codigo = unsafe {
            GetExtendedTcpTable(
                destino,
                &raw mut bytes,
                false,
                familia,
                TCP_TABLE_OWNER_PID_LISTENER,
                0,
            )
        };
        match codigo {
            0 => return Ok(bufer),
            BUFER_INSUFICIENTE => bufer = vec![0u32; (bytes as usize).div_ceil(4) + 64],
            otro => return Err(error_win32(otro, "leer la tabla de puertos")),
        }
    }
    Err(ErrorSonda::Fallo(
        "la tabla de puertos cambia demasiado deprisa para leerla".into(),
    ))
}

/// Puertos TCP en escucha, con el proceso que los tiene abiertos.
///
/// Se leen de la tabla de sockets del propio sistema (IP Helper) y no de
/// WMI: `MSFT_NetTCPConnection` no informa bien del estado «en escucha» en
/// todas las compilaciones de Windows.
pub fn puertos_escucha() -> Result<Vec<PuertoEscucha>, ErrorSonda> {
    let mut escuchas = decodificar::escuchas_ipv4(&tabla_de_escuchas(AF_INET)?);
    // Un equipo con IPv6 desactivado no tiene tabla: no es un fallo.
    if let Ok(tabla) = tabla_de_escuchas(AF_INET6) {
        escuchas.extend(decodificar::escuchas_ipv6(&tabla));
    }
    // Si no se pueden leer los nombres, los puertos se listan con su PID.
    let nombres: HashMap<u32, String> =
        wmi::consultar(wmi::CIMV2, "SELECT ProcessId, Name FROM Win32_Process")
            .unwrap_or_default()
            .iter()
            .filter_map(|f| {
                let pid = u32::try_from(wmi::entero(f, "ProcessId")?).ok()?;
                Some((pid, wmi::texto(f, "Name")?))
            })
            .collect();
    Ok(decodificar::agrupar_escuchas(escuchas, &nombres))
}
