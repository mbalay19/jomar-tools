//! Cálculo de alertas del panel de resumen.
//!
//! Es lógica pura: recibe los datos ya recogidos y devuelve la lista de
//! alertas. Cada dato es opcional porque las sondas llegan de forma
//! escalonada (o no llegan, si requieren administrador); un dato ausente
//! nunca genera alerta.

use serde::{Deserialize, Serialize};

use crate::format;
use crate::types::Antivirus;

/// Umbral de uso de RAM a partir del cual se avisa (%).
pub const UMBRAL_RAM_PCT: f64 = 90.0;
/// Espacio libre mínimo por volumen (%).
pub const UMBRAL_DISCO_LIBRE_PCT: f64 = 10.0;
/// Días sin reiniciar a partir de los cuales se avisa.
pub const UMBRAL_DIAS_ENCENDIDO: u64 = 14;
/// Uso de CPU considerado alto (%).
pub const UMBRAL_CPU_PCT: f64 = 85.0;
/// Segundos seguidos por encima de [`UMBRAL_CPU_PCT`] para considerarlo sostenido.
pub const UMBRAL_CPU_SEGUNDOS: u64 = 30;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Gravedad {
    Aviso,
    Critica,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Alerta {
    pub gravedad: Gravedad,
    pub texto: String,
}

/// Espacio libre de un volumen, para la alerta de disco lleno.
#[derive(Debug, Clone, PartialEq)]
pub struct DiscoLibre {
    pub nombre: String,
    pub libre_pct: f64,
}

/// Datos de entrada para [`evaluar`].
#[derive(Debug, Clone, Default)]
pub struct EntradaAlertas {
    pub ram_pct: Option<f64>,
    pub discos: Vec<DiscoLibre>,
    pub segundos_encendido: Option<u64>,
    /// Segundos consecutivos con la CPU por encima de [`UMBRAL_CPU_PCT`].
    pub cpu_alta_segundos: Option<u64>,
    pub defender_tiempo_real: Option<bool>,
    /// Nombres de los perfiles de firewall desactivados.
    pub firewall_apagado: Vec<String>,
    pub reinicio_pendiente: Option<bool>,
    /// Discos físicos cuya salud no es «Healthy», con su estado.
    pub discos_no_sanos: Vec<String>,
    /// Volúmenes fijos sin protección de BitLocker.
    pub bitlocker_apagado: Vec<String>,
    pub dispositivos_con_error: Option<usize>,
    /// Antivirus de terceros registrados pero desactivados; véase
    /// [`antivirus_residuales`].
    pub antivirus_residuales: Vec<String>,
}

/// Antivirus de terceros que siguen registrados en el Centro de seguridad
/// pero están desactivados mientras otro protege el equipo. Suele ser lo
/// que deja una versión de prueba preinstalada que se desinstaló a medias,
/// y a veces estorba a Defender o a las actualizaciones.
///
/// Si no hay ningún antivirus activado no se habla de restos: ese es otro
/// problema, más grave, y tiene su propia alerta.
pub fn antivirus_residuales(registrados: &[Antivirus]) -> Vec<String> {
    if !registrados.iter().any(|a| a.activado) {
        return Vec::new();
    }
    registrados
        .iter()
        .filter(|a| !a.activado && !a.nombre.to_lowercase().contains("defender"))
        .map(|a| a.nombre.clone())
        .collect()
}

/// Texto de la alerta de antivirus residuales.
pub fn texto_antivirus_residuales(nombres: &[String]) -> String {
    format!(
        "Antivirus de terceros registrado pero desactivado: posibles restos de una \
         instalación anterior ({})",
        nombres.join(", ")
    )
}

/// Devuelve las alertas activas, con las críticas primero.
pub fn evaluar(e: &EntradaAlertas) -> Vec<Alerta> {
    let mut alertas = Vec::new();
    let mut añadir = |gravedad, texto: String| alertas.push(Alerta { gravedad, texto });

    if e.defender_tiempo_real == Some(false) {
        añadir(
            Gravedad::Critica,
            "Defender: protección en tiempo real desactivada".into(),
        );
    }
    if !e.firewall_apagado.is_empty() {
        añadir(
            Gravedad::Critica,
            format!("Firewall desactivado: {}", e.firewall_apagado.join(", ")),
        );
    }
    for disco in &e.discos_no_sanos {
        añadir(
            Gravedad::Critica,
            format!("Disco físico con problemas: {disco}"),
        );
    }
    for d in &e.discos {
        if d.libre_pct < UMBRAL_DISCO_LIBRE_PCT {
            añadir(
                Gravedad::Critica,
                format!("Disco {} casi lleno ({:.0} % libre)", d.nombre, d.libre_pct),
            );
        }
    }
    if let Some(ram) = e.ram_pct
        && ram > UMBRAL_RAM_PCT
    {
        añadir(Gravedad::Aviso, format!("Memoria RAM al {ram:.0} %"));
    }
    if let Some(seg) = e.cpu_alta_segundos
        && seg >= UMBRAL_CPU_SEGUNDOS
    {
        añadir(
            Gravedad::Aviso,
            format!(
                "CPU por encima del {UMBRAL_CPU_PCT:.0} % desde hace {}",
                format::duracion(seg)
            ),
        );
    }
    if let Some(seg) = e.segundos_encendido
        && seg > UMBRAL_DIAS_ENCENDIDO * 86_400
    {
        añadir(
            Gravedad::Aviso,
            format!("{} días sin reiniciar", seg / 86_400),
        );
    }
    if e.reinicio_pendiente == Some(true) {
        añadir(Gravedad::Aviso, "Hay un reinicio pendiente".into());
    }
    if !e.bitlocker_apagado.is_empty() {
        añadir(
            Gravedad::Aviso,
            format!(
                "BitLocker desactivado en {}",
                e.bitlocker_apagado.join(", ")
            ),
        );
    }
    if let Some(n) = e.dispositivos_con_error
        && n > 0
    {
        añadir(Gravedad::Aviso, format!("{n} dispositivo(s) con error"));
    }
    if !e.antivirus_residuales.is_empty() {
        añadir(
            Gravedad::Aviso,
            texto_antivirus_residuales(&e.antivirus_residuales),
        );
    }

    // Orden estable: las críticas arriba, respetando el orden de inserción.
    alertas.sort_by_key(|a| std::cmp::Reverse(a.gravedad));
    alertas
}

#[cfg(test)]
mod tests {
    use super::*;

    fn antivirus(nombre: &str, estado_producto: u32, activado: bool) -> Antivirus {
        Antivirus {
            nombre: nombre.into(),
            estado_producto,
            activado,
            actualizado: true,
        }
    }

    #[test]
    fn antivirus_de_terceros_desactivado_junto_a_defender_activo() {
        let registrados = [
            antivirus("Windows Defender", 0x06_1100, true),
            antivirus("McAfee", 0x34_4000, false),
        ];
        let residuales = antivirus_residuales(&registrados);
        assert_eq!(residuales, ["McAfee"]);
        let alertas = evaluar(&EntradaAlertas {
            antivirus_residuales: residuales,
            ..Default::default()
        });
        assert_eq!(
            alertas,
            [Alerta {
                gravedad: Gravedad::Aviso,
                texto: "Antivirus de terceros registrado pero desactivado: posibles restos de \
                        una instalación anterior (McAfee)"
                    .into(),
            }]
        );
    }

    #[test]
    fn casos_que_no_son_restos_de_antivirus() {
        // Solo Defender, o un antivirus de terceros que es el que protege.
        assert!(antivirus_residuales(&[antivirus("Windows Defender", 0x06_1100, true)]).is_empty());
        assert!(
            antivirus_residuales(&[
                antivirus("Windows Defender", 0x06_0100, false),
                antivirus("ESET Security", 0x04_1000, true),
            ])
            .is_empty()
        );
        // Sin ningún antivirus activado el problema es otro.
        assert!(antivirus_residuales(&[antivirus("McAfee", 0x34_4000, false)]).is_empty());
        assert!(antivirus_residuales(&[]).is_empty());
        // Varios restos se citan todos.
        let varios = antivirus_residuales(&[
            antivirus("Microsoft Defender Antivirus", 0x06_1100, true),
            antivirus("McAfee", 0x34_4000, false),
            antivirus("Norton 360", 0x34_4000, false),
        ]);
        assert_eq!(varios, ["McAfee", "Norton 360"]);
        assert!(texto_antivirus_residuales(&varios).ends_with("(McAfee, Norton 360)"));
    }

    fn textos(e: &EntradaAlertas) -> Vec<String> {
        evaluar(e).into_iter().map(|a| a.texto).collect()
    }

    #[test]
    fn sin_datos_no_hay_alertas() {
        assert!(evaluar(&EntradaAlertas::default()).is_empty());
    }

    #[test]
    fn equipo_sano_no_genera_alertas() {
        let e = EntradaAlertas {
            ram_pct: Some(55.0),
            discos: vec![DiscoLibre {
                nombre: "C:".into(),
                libre_pct: 40.0,
            }],
            segundos_encendido: Some(3 * 86_400),
            cpu_alta_segundos: Some(0),
            defender_tiempo_real: Some(true),
            reinicio_pendiente: Some(false),
            dispositivos_con_error: Some(0),
            ..Default::default()
        };
        assert!(evaluar(&e).is_empty());
    }

    #[test]
    fn ram_en_el_umbral_exacto_no_avisa() {
        let mut e = EntradaAlertas {
            ram_pct: Some(90.0),
            ..Default::default()
        };
        assert!(evaluar(&e).is_empty());
        e.ram_pct = Some(90.5);
        assert_eq!(textos(&e), ["Memoria RAM al 90 %"]);
    }

    #[test]
    fn disco_con_poco_espacio_es_critico() {
        let e = EntradaAlertas {
            discos: vec![
                DiscoLibre {
                    nombre: "C:".into(),
                    libre_pct: 4.2,
                },
                DiscoLibre {
                    nombre: "D:".into(),
                    libre_pct: 10.0,
                },
            ],
            ..Default::default()
        };
        let a = evaluar(&e);
        assert_eq!(a.len(), 1);
        assert_eq!(a[0].gravedad, Gravedad::Critica);
        assert_eq!(a[0].texto, "Disco C: casi lleno (4 % libre)");
    }

    #[test]
    fn dias_sin_reiniciar() {
        let mut e = EntradaAlertas {
            segundos_encendido: Some(14 * 86_400),
            ..Default::default()
        };
        assert!(evaluar(&e).is_empty());
        e.segundos_encendido = Some(20 * 86_400 + 5);
        assert_eq!(textos(&e), ["20 días sin reiniciar"]);
    }

    #[test]
    fn cpu_sostenida_solo_tras_el_umbral_de_tiempo() {
        let mut e = EntradaAlertas {
            cpu_alta_segundos: Some(UMBRAL_CPU_SEGUNDOS - 1),
            ..Default::default()
        };
        assert!(evaluar(&e).is_empty());
        e.cpu_alta_segundos = Some(90);
        assert_eq!(
            textos(&e),
            ["CPU por encima del 85 % desde hace 1 min 30 s"]
        );
    }

    #[test]
    fn alertas_de_seguridad_y_orden_por_gravedad() {
        let e = EntradaAlertas {
            ram_pct: Some(95.0),
            defender_tiempo_real: Some(false),
            firewall_apagado: vec!["Público".into(), "Privado".into()],
            reinicio_pendiente: Some(true),
            discos_no_sanos: vec!["Disco 1 (Warning)".into()],
            bitlocker_apagado: vec!["C:".into()],
            dispositivos_con_error: Some(2),
            ..Default::default()
        };
        let a = evaluar(&e);
        assert_eq!(a.len(), 7);
        // Las tres críticas van primero y en su orden de inserción.
        assert!(a[..3].iter().all(|x| x.gravedad == Gravedad::Critica));
        assert!(a[3..].iter().all(|x| x.gravedad == Gravedad::Aviso));
        assert_eq!(
            a[0].texto,
            "Defender: protección en tiempo real desactivada"
        );
        assert_eq!(a[1].texto, "Firewall desactivado: Público, Privado");
        assert_eq!(a[2].texto, "Disco físico con problemas: Disco 1 (Warning)");
        assert_eq!(a[6].texto, "2 dispositivo(s) con error");
    }
}
