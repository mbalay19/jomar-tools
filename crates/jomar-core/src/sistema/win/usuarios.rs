//! Usuario actual, sesiones, cuentas locales, administradores y perfiles.

use windows::Win32::Foundation::ERROR_MORE_DATA;
use windows::Win32::NetworkManagement::NetManagement::{
    FILTER_NORMAL_ACCOUNT, LOCALGROUP_MEMBERS_INFO_2, MAX_PREFERRED_LENGTH, NERR_Success,
    NetLocalGroupGetMembers, NetUserEnum, UF_ACCOUNTDISABLE, UF_DONT_EXPIRE_PASSWD, UF_LOCKOUT,
    UF_PASSWD_NOTREQD, USER_INFO_2, USER_PRIV_ADMIN,
};
use windows::Win32::Security::Authorization::ConvertStringSidToSidW;
use windows::Win32::Security::{
    CreateWellKnownSid, PSID, SID_NAME_USE, TOKEN_USER, TokenUser, WinBuiltinAdministratorsSid,
};
use windows::Win32::System::RemoteDesktop::{
    WTS_CONNECTSTATE_CLASS, WTS_INFO_CLASS, WTS_SESSION_INFOW, WTSDomainName,
    WTSEnumerateSessionsW, WTSFreeMemory, WTSQuerySessionInformationW, WTSUserName,
};
use windows::core::{PCWSTR, PWSTR};

use super::{
    BufferNet, MemoriaLocal, TokenProceso, ancho, cuenta_de_sid, error_win32, error_windows,
    esta_elevado, sid_a_texto, texto, wmi,
};
use crate::error::ErrorSonda;
use crate::sistema::decodificar;
use crate::types::{MiembroGrupo, Perfil, Sesion, UsuarioActual, UsuarioLocal};

const SEGUNDOS_POR_DIA: u32 = 86_400;

pub fn usuario_actual() -> Result<UsuarioActual, ErrorSonda> {
    let leer = || -> windows::core::Result<UsuarioActual> {
        let token = TokenProceso::abrir()?;
        let bufer = token.informacion(TokenUser)?;
        // SAFETY: `GetTokenInformation(TokenUser)` ha escrito un TOKEN_USER
        // al principio del búfer (alineado a 8 bytes); su SID apunta dentro
        // del mismo búfer, que sigue vivo en todo el bloque.
        unsafe {
            let usuario = &*bufer.as_ptr().cast::<TOKEN_USER>();
            let sid = usuario.User.Sid;
            Ok(UsuarioActual {
                cuenta: cuenta_de_sid(sid).map(|c| c.completa()).unwrap_or_default(),
                sid: sid_a_texto(sid),
                elevado: esta_elevado(),
            })
        }
    };
    leer().map_err(|e| error_windows(&e, "no se pudo identificar al usuario actual"))
}

/// Memoria devuelta por las APIs `WTS…`.
struct MemoriaWts(*mut core::ffi::c_void);

impl Drop for MemoriaWts {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: el puntero lo reservó una API WTS y solo se libera aquí.
            unsafe { WTSFreeMemory(self.0) };
        }
    }
}

/// Dato de texto de una sesión (usuario, dominio). Vacío si no se puede leer.
fn dato_de_sesion(sesion: u32, clase: WTS_INFO_CLASS) -> String {
    let mut bufer = PWSTR::null();
    let mut bytes = 0u32;
    // SAFETY: servidor `None` = equipo local; las salidas son variables
    // locales y el búfer se libera con la guarda.
    unsafe {
        if WTSQuerySessionInformationW(None, sesion, clase, &raw mut bufer, &raw mut bytes).is_err()
        {
            return String::new();
        }
        let _guarda = MemoriaWts(bufer.0.cast());
        texto(bufer)
    }
}

fn estado_de_sesion(estado: WTS_CONNECTSTATE_CLASS) -> &'static str {
    // Valores de WTS_CONNECTSTATE_CLASS.
    match estado.0 {
        0 => "activa",
        1 => "conectada",
        2 => "conectando",
        3 => "en sombra",
        4 => "desconectada",
        5 => "inactiva",
        6 => "a la escucha",
        7 => "reiniciándose",
        8 => "caída",
        9 => "iniciándose",
        _ => "desconocido",
    }
}

/// Sesiones con un usuario dentro (se omiten la sesión de servicios y los
/// puertos a la escucha de Escritorio remoto).
pub fn sesiones() -> Result<Vec<Sesion>, ErrorSonda> {
    let mut lista: *mut WTS_SESSION_INFOW = std::ptr::null_mut();
    let mut cuantas = 0u32;
    // SAFETY: servidor `None` = equipo local; `reserved` debe ser 0 y
    // `version` 1 según la documentación. Las salidas son variables locales.
    unsafe { WTSEnumerateSessionsW(None, 0, 1, &raw mut lista, &raw mut cuantas) }
        .map_err(|e| error_windows(&e, "no se pudieron enumerar las sesiones"))?;
    let _guarda = MemoriaWts(lista.cast());
    if lista.is_null() {
        return Ok(Vec::new());
    }
    // SAFETY: la API devuelve `cuantas` estructuras contiguas, válidas
    // hasta que se libera la guarda.
    let entradas = unsafe { std::slice::from_raw_parts(lista, cuantas as usize) };
    let sesiones = entradas
        .iter()
        .filter_map(|entrada| {
            let usuario = dato_de_sesion(entrada.SessionId, WTSUserName);
            if usuario.is_empty() {
                return None;
            }
            Some(Sesion {
                id: entrada.SessionId,
                // SAFETY: nulo o cadena válida mientras viva la lista.
                estacion: unsafe { texto(entrada.pWinStationName) },
                usuario,
                dominio: dato_de_sesion(entrada.SessionId, WTSDomainName),
                estado: estado_de_sesion(entrada.State).to_owned(),
            })
        })
        .collect();
    Ok(sesiones)
}

pub fn usuarios_locales() -> Result<Vec<UsuarioLocal>, ErrorSonda> {
    let mut usuarios = Vec::new();
    let mut reanudar = 0u32;
    loop {
        let mut bufer: *mut u8 = std::ptr::null_mut();
        let mut leidas = 0u32;
        let mut total = 0u32;
        // SAFETY: servidor nulo = equipo local; nivel 2 = USER_INFO_2. Las
        // salidas son variables locales y el búfer se libera con la guarda.
        let codigo = unsafe {
            NetUserEnum(
                PCWSTR::null(),
                2,
                FILTER_NORMAL_ACCOUNT,
                &raw mut bufer,
                MAX_PREFERRED_LENGTH,
                &raw mut leidas,
                &raw mut total,
                Some(&raw mut reanudar),
            )
        };
        let _guarda = BufferNet(bufer.cast_const().cast());
        if codigo != NERR_Success && codigo != ERROR_MORE_DATA.0 {
            return Err(error_win32(
                codigo,
                "no se pudieron enumerar los usuarios locales",
            ));
        }
        if !bufer.is_null() {
            // SAFETY: con nivel 2 el búfer contiene `leidas` USER_INFO_2
            // contiguas y bien alineadas (lo reserva la propia API).
            let entradas =
                unsafe { std::slice::from_raw_parts(bufer.cast::<USER_INFO_2>(), leidas as usize) };
            for u in entradas {
                let marcas = u.usri2_flags;
                // SAFETY: las cadenas son nulas o válidas mientras viva el búfer.
                usuarios.push(unsafe {
                    UsuarioLocal {
                        nombre: texto(u.usri2_name),
                        nombre_completo: texto(u.usri2_full_name),
                        comentario: texto(u.usri2_comment),
                        activo: !marcas.contains(UF_ACCOUNTDISABLE),
                        bloqueado: marcas.contains(UF_LOCKOUT),
                        administrador: u.usri2_priv == USER_PRIV_ADMIN,
                        // 0 = nunca ha iniciado sesión.
                        ultimo_inicio: (u.usri2_last_logon != 0)
                            .then_some(i64::from(u.usri2_last_logon)),
                        contrasena_dias: u.usri2_password_age / SEGUNDOS_POR_DIA,
                        contrasena_caduca: !marcas.contains(UF_DONT_EXPIRE_PASSWD),
                        contrasena_obligatoria: !marcas.contains(UF_PASSWD_NOTREQD),
                        ultimo_uso_perfil: None,
                    }
                });
            }
        }
        if codigo != ERROR_MORE_DATA.0 {
            break;
        }
    }
    // Windows no anota el último inicio de las cuentas vinculadas a una
    // cuenta de Microsoft: para esas queda el último uso de su perfil.
    if let Ok(perfiles) = perfiles() {
        let equipo = std::env::var("COMPUTERNAME").unwrap_or_default();
        for usuario in &mut usuarios {
            usuario.ultimo_uso_perfil = perfiles
                .iter()
                .find(|perfil| {
                    perfil.cuenta.as_deref().is_some_and(|cuenta| {
                        decodificar::es_cuenta_local(cuenta, &equipo, &usuario.nombre)
                    })
                })
                .and_then(|perfil| perfil.ultimo_uso.clone());
        }
    }
    usuarios.sort_by_key(|u| u.nombre.to_lowercase());
    Ok(usuarios)
}

fn tipo_de_cuenta(uso: SID_NAME_USE) -> &'static str {
    // Valores de SID_NAME_USE.
    match uso.0 {
        1 => "usuario",
        2 => "grupo",
        4 => "grupo local",
        5 => "grupo conocido",
        6 => "cuenta eliminada",
        9 => "equipo",
        _ => "desconocido",
    }
}

/// Miembros del grupo local de administradores.
///
/// El grupo se localiza por su SID fijo (S-1-5-32-544) y no por su nombre,
/// que cambia con el idioma de Windows («Administradores», «Administrators»,
/// «Administrateurs»…).
pub fn administradores() -> Result<Vec<MiembroGrupo>, ErrorSonda> {
    // Búfer de 72 bytes alineado a 8: un SID ocupa como mucho 68.
    let mut sid = [0u64; 9];
    let mut bytes = (sid.len() * 8) as u32;
    let psid = PSID(sid.as_mut_ptr().cast());
    // SAFETY: `psid` apunta a un búfer local de `bytes` bytes.
    unsafe {
        CreateWellKnownSid(
            WinBuiltinAdministratorsSid,
            None,
            Some(psid),
            &raw mut bytes,
        )
    }
    .map_err(|e| error_windows(&e, "no se pudo construir el SID de administradores"))?;
    // SAFETY: CreateWellKnownSid acaba de escribir un SID válido en el búfer.
    let grupo = unsafe { cuenta_de_sid(psid) }.ok_or_else(|| {
        ErrorSonda::Fallo("no se pudo resolver el nombre del grupo de administradores".into())
    })?;
    let nombre_grupo = ancho(&grupo.nombre);

    let mut bufer: *mut u8 = std::ptr::null_mut();
    let mut leidas = 0u32;
    let mut total = 0u32;
    // SAFETY: servidor nulo = equipo local; nivel 2 = LOCALGROUP_MEMBERS_INFO_2;
    // el nombre del grupo es UTF-16 terminado en nulo y vive durante la llamada.
    let codigo = unsafe {
        NetLocalGroupGetMembers(
            PCWSTR::null(),
            PCWSTR(nombre_grupo.as_ptr()),
            2,
            &raw mut bufer,
            MAX_PREFERRED_LENGTH,
            &raw mut leidas,
            &raw mut total,
            None,
        )
    };
    let _guarda = BufferNet(bufer.cast_const().cast());
    if codigo != NERR_Success {
        return Err(error_win32(
            codigo,
            "no se pudieron leer los administradores",
        ));
    }
    if bufer.is_null() {
        return Ok(Vec::new());
    }
    // SAFETY: con nivel 2 el búfer contiene `leidas` estructuras contiguas;
    // sus SID y cadenas son válidos mientras viva el búfer.
    let miembros = unsafe {
        std::slice::from_raw_parts(bufer.cast::<LOCALGROUP_MEMBERS_INFO_2>(), leidas as usize)
            .iter()
            .map(|m| MiembroGrupo {
                cuenta: texto(m.lgrmi2_domainandname),
                sid: sid_a_texto(m.lgrmi2_sid),
                tipo: tipo_de_cuenta(m.lgrmi2_sidusage).to_owned(),
            })
            .collect()
    };
    Ok(miembros)
}

/// Cuenta (`DOMINIO\nombre`) de un SID en formato de texto.
fn cuenta_de_sid_texto(sid: &str) -> Option<String> {
    let sid_ancho = ancho(sid);
    let mut psid = PSID::default();
    // SAFETY: la cadena es UTF-16 terminada en nulo; `psid` recibe memoria
    // reservada con LocalAlloc que se libera con la guarda.
    unsafe {
        ConvertStringSidToSidW(PCWSTR(sid_ancho.as_ptr()), &raw mut psid).ok()?;
        let _guarda = MemoriaLocal(psid.0);
        cuenta_de_sid(psid).map(|c| c.completa())
    }
}

/// Perfiles de usuario en disco (se omiten los de sistema).
pub fn perfiles() -> Result<Vec<Perfil>, ErrorSonda> {
    let filas = wmi::consultar(
        wmi::CIMV2,
        "SELECT LocalPath, SID, LastUseTime, Loaded, Special FROM Win32_UserProfile",
    )?;
    let mut perfiles: Vec<Perfil> = filas
        .iter()
        .filter(|f| wmi::booleano(f, "Special") != Some(true))
        .map(|f| {
            let sid = wmi::texto(f, "SID").unwrap_or_default();
            Perfil {
                ruta: wmi::texto(f, "LocalPath").unwrap_or_default(),
                cuenta: cuenta_de_sid_texto(&sid),
                sid,
                ultimo_uso: wmi::texto(f, "LastUseTime")
                    .and_then(|fecha| decodificar::fecha_cim(&fecha)),
                cargado: wmi::booleano(f, "Loaded").unwrap_or(false),
            }
        })
        .collect();
    // Los usados más recientemente primero; los que no tienen fecha, al final.
    perfiles.sort_by(|a, b| b.ultimo_uso.cmp(&a.ultimo_uso).then(a.ruta.cmp(&b.ruta)));
    Ok(perfiles)
}
