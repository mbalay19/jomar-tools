//! Estado de la sección «Escáner de red»: confirmación, escaneo en
//! segundo plano y tabla de resultados. No dibuja nada: eso es cosa de `ui`.
//!
//! El escaneo nunca arranca solo. Se pide con una tecla, se explica qué va
//! a hacer y sobre qué direcciones, y hay que confirmarlo.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, TryRecvError};

use jomar_core::escaner::motor::{self, Progreso, Red, RedReal};
use jomar_core::escaner::rangos::{Plan, planificar};
use jomar_core::escaner::{Dispositivo, Escaneo, LIMITE_ABSOLUTO, Opciones};
use jomar_core::types::ConfigRed;
use ratatui::crossterm::event::KeyCode;
use ratatui::widgets::TableState;

/// Columna por la que se ordena la tabla de dispositivos.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Orden {
    Ip,
    Mac,
    Fabricante,
    Nombre,
    Tipo,
    Puertos,
    Latencia,
}

/// En qué punto está el escáner.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Estado {
    /// Sin nada en marcha (haya o no un resultado anterior).
    Inactivo,
    /// Esperando el «sí» del usuario.
    Confirmando {
        plan: Plan,
        profundo: bool,
        /// El plan supera el límite de direcciones: tras el primer «sí» se
        /// pide un segundo, explícito.
        falta_confirmar_tamano: bool,
    },
    EnCurso {
        progreso: Option<Progreso>,
        /// Se ha pedido cancelar y se espera a que el motor pare.
        cancelando: bool,
    },
}

/// Lo que el hilo del escaneo envía a la interfaz.
enum Mensaje {
    Progreso(Progreso),
    Fin(Box<Escaneo>),
}

pub struct Vista {
    pub estado: Estado,
    /// Último escaneo terminado en esta sesión.
    pub resultado: Option<Escaneo>,
    pub orden: Orden,
    pub descendente: bool,
    pub filtro: String,
    pub editando_filtro: bool,
    pub indice: usize,
    pub tabla: TableState,
    /// Filas visibles en el último dibujado, para PgUp/PgDn.
    pub pagina: usize,
    /// Se muestra el detalle del dispositivo seleccionado.
    pub detalle: bool,
    /// Incluir las redes de adaptadores virtuales y VPN en el próximo
    /// escaneo (además de lo que diga la configuración).
    pub incluir_virtuales: bool,
    cancelar: Arc<AtomicBool>,
    canal: Option<Receiver<Mensaje>>,
    /// Acceso a la red; es un campo para que los tests usen una simulada.
    pub(crate) red: Arc<dyn Red>,
}

impl Vista {
    pub fn nueva() -> Self {
        Self {
            estado: Estado::Inactivo,
            resultado: None,
            orden: Orden::Ip,
            descendente: false,
            filtro: String::new(),
            editando_filtro: false,
            indice: 0,
            tabla: TableState::default(),
            pagina: 10,
            detalle: false,
            incluir_virtuales: false,
            cancelar: Arc::new(AtomicBool::new(false)),
            canal: None,
            red: Arc::new(RedReal),
        }
    }

    /// Opciones del próximo escaneo: las de la configuración, más lo que
    /// se haya cambiado en pantalla.
    pub fn opciones(&self, configuradas: &Opciones) -> Opciones {
        Opciones {
            incluir_virtuales: configuradas.incluir_virtuales || self.incluir_virtuales,
            ..configuradas.clone()
        }
    }

    /// Lo que se escanearía ahora mismo.
    pub fn plan(&self, adaptadores: &[ConfigRed], configuradas: &Opciones) -> Plan {
        planificar(adaptadores, &self.opciones(configuradas))
    }

    /// Prepara un escaneo y pasa a pedir confirmación. Devuelve el motivo
    /// si no hay nada que escanear o es demasiado.
    pub fn pedir(
        &mut self,
        adaptadores: &[ConfigRed],
        configuradas: &Opciones,
        profundo: bool,
    ) -> Result<(), String> {
        if matches!(self.estado, Estado::EnCurso { .. }) {
            return Err("Ya hay un escaneo en marcha (Esc lo cancela)".into());
        }
        let opciones = self.opciones(configuradas);
        let plan = planificar(adaptadores, &opciones);
        if plan.inabarcable() {
            return Err(format!(
                "La red tiene {} direcciones: más de las {LIMITE_ABSOLUTO} que se escanean como máximo",
                plan.total
            ));
        }
        if plan.vacio() {
            return Err(if plan.omitidos.is_empty() {
                "No hay ninguna red local que escanear".into()
            } else {
                "Solo hay redes virtuales o de VPN: pulsa v para incluirlas".into()
            });
        }
        let falta_confirmar_tamano = plan.supera(opciones.limite_direcciones);
        self.estado = Estado::Confirmando {
            plan,
            profundo,
            falta_confirmar_tamano,
        };
        Ok(())
    }

    /// El usuario ha dicho que sí. Con una red grande, el primer «sí» solo
    /// lleva a la segunda pregunta.
    pub fn confirmar(&mut self, configuradas: &Opciones) {
        let Estado::Confirmando {
            plan,
            profundo,
            falta_confirmar_tamano,
        } = std::mem::replace(&mut self.estado, Estado::Inactivo)
        else {
            return;
        };
        if falta_confirmar_tamano {
            self.estado = Estado::Confirmando {
                plan,
                profundo,
                falta_confirmar_tamano: false,
            };
            return;
        }
        self.lanzar(plan, self.opciones(configuradas), profundo);
    }

    /// El usuario ha dicho que no: no se envía nada a la red.
    pub fn rechazar(&mut self) {
        if matches!(self.estado, Estado::Confirmando { .. }) {
            self.estado = Estado::Inactivo;
        }
    }

    fn lanzar(&mut self, plan: Plan, opciones: Opciones, profundo: bool) {
        let cancelar = Arc::new(AtomicBool::new(false));
        let (emisor, receptor) = mpsc::channel();
        let (red, bandera) = (Arc::clone(&self.red), Arc::clone(&cancelar));
        let lanzado = std::thread::Builder::new()
            .name("escaneo-de-red".into())
            .spawn(move || {
                let progreso = emisor.clone();
                let escaneo =
                    motor::escanear(&red, &plan, &opciones, profundo, &bandera, &mut |p| {
                        let _ = progreso.send(Mensaje::Progreso(p));
                    });
                let _ = emisor.send(Mensaje::Fin(Box::new(escaneo)));
            });
        if lanzado.is_ok() {
            self.cancelar = cancelar;
            self.canal = Some(receptor);
            self.estado = Estado::EnCurso {
                progreso: None,
                cancelando: false,
            };
        }
    }

    /// Pide al escaneo en curso que pare. Lo reunido hasta entonces queda
    /// como resultado, marcado como incompleto.
    pub fn cancelar(&mut self) {
        if let Estado::EnCurso { cancelando, .. } = &mut self.estado {
            self.cancelar.store(true, Ordering::Relaxed);
            *cancelando = true;
        }
    }

    pub fn en_curso(&self) -> bool {
        matches!(self.estado, Estado::EnCurso { .. })
    }

    pub fn confirmando(&self) -> bool {
        matches!(self.estado, Estado::Confirmando { .. })
    }

    /// Recoge lo que haya enviado el hilo del escaneo. Devuelve `true` en
    /// la llamada en la que el escaneo termina.
    pub fn avanzar(&mut self) -> bool {
        let Some(canal) = &self.canal else {
            return false;
        };
        loop {
            match canal.try_recv() {
                Ok(Mensaje::Progreso(nuevo)) => {
                    if let Estado::EnCurso { progreso, .. } = &mut self.estado {
                        *progreso = Some(nuevo);
                    }
                }
                Ok(Mensaje::Fin(escaneo)) => {
                    self.resultado = Some(*escaneo);
                    self.terminar();
                    return true;
                }
                Err(TryRecvError::Empty) => return false,
                Err(TryRecvError::Disconnected) => {
                    // El hilo ha muerto sin avisar: no se deja colgada la
                    // interfaz esperando.
                    self.terminar();
                    return false;
                }
            }
        }
    }

    fn terminar(&mut self) {
        self.canal = None;
        self.estado = Estado::Inactivo;
        self.indice = 0;
        self.detalle = false;
    }

    /// Dispositivos del último escaneo tras aplicar filtro y orden.
    pub fn visibles(&self) -> Vec<&Dispositivo> {
        let dispositivos = self
            .resultado
            .as_ref()
            .map_or(&[][..], |r| &r.dispositivos[..]);
        filtrar_y_ordenar(dispositivos, &self.filtro, self.orden, self.descendente)
    }

    #[cfg(test)]
    pub fn seleccionado(&self) -> Option<&Dispositivo> {
        let visibles = self.visibles();
        visibles
            .get(self.indice.min(visibles.len().saturating_sub(1)))
            .copied()
    }

    fn seleccionar(&mut self, indice: usize) {
        self.indice = indice.min(self.visibles().len().saturating_sub(1));
    }

    fn ordenar_por(&mut self, orden: Orden) {
        if self.orden == orden {
            self.descendente = !self.descendente;
        } else {
            self.orden = orden;
            self.descendente = false;
        }
        self.indice = 0;
    }

    /// Teclas mientras se escribe el filtro.
    pub fn tecla_filtro(&mut self, codigo: KeyCode) {
        match codigo {
            KeyCode::Enter => self.editando_filtro = false,
            KeyCode::Esc => {
                self.filtro.clear();
                self.editando_filtro = false;
            }
            KeyCode::Backspace => {
                self.filtro.pop();
            }
            KeyCode::Char(c) => self.filtro.push(c),
            _ => return,
        }
        self.indice = 0;
    }

    /// Teclas de la tabla de resultados. Devuelve `true` si la tecla era
    /// para la tabla.
    pub fn tecla_tabla(&mut self, codigo: KeyCode) -> bool {
        if self.resultado.is_none() {
            return false;
        }
        let pagina = self.pagina.max(1);
        match codigo {
            KeyCode::Up | KeyCode::Char('k') => self.seleccionar(self.indice.saturating_sub(1)),
            KeyCode::Down | KeyCode::Char('j') => self.seleccionar(self.indice.saturating_add(1)),
            KeyCode::PageUp => self.seleccionar(self.indice.saturating_sub(pagina)),
            KeyCode::PageDown => self.seleccionar(self.indice.saturating_add(pagina)),
            KeyCode::Home => self.seleccionar(0),
            KeyCode::End => self.seleccionar(usize::MAX),
            KeyCode::Enter => self.detalle = !self.detalle,
            KeyCode::Char('/') => self.editando_filtro = true,
            KeyCode::Char('i') => self.ordenar_por(Orden::Ip),
            KeyCode::Char('m') => self.ordenar_por(Orden::Mac),
            KeyCode::Char('f') => self.ordenar_por(Orden::Fabricante),
            KeyCode::Char('n') => self.ordenar_por(Orden::Nombre),
            KeyCode::Char('t') => self.ordenar_por(Orden::Tipo),
            KeyCode::Char('p') => self.ordenar_por(Orden::Puertos),
            KeyCode::Char('l') => self.ordenar_por(Orden::Latencia),
            _ => return false,
        }
        true
    }
}

/// Texto por el que se busca y se ordena el fabricante: su nombre, o la
/// marca de MAC aleatoria.
pub fn fabricante(d: &Dispositivo) -> &str {
    match &d.fabricante {
        Some(nombre) => nombre,
        None if d.mac_aleatoria => "MAC aleatoria",
        None => "",
    }
}

/// Filtra por IP, MAC, fabricante, nombre o tipo (sin distinguir
/// mayúsculas) y ordena. Los datos que faltan van siempre al final.
pub fn filtrar_y_ordenar<'a>(
    dispositivos: &'a [Dispositivo],
    filtro: &str,
    orden: Orden,
    descendente: bool,
) -> Vec<&'a Dispositivo> {
    let filtro = filtro.trim().to_lowercase();
    let contiene = |texto: &str| texto.to_lowercase().contains(&filtro);
    let mut visibles: Vec<&Dispositivo> = dispositivos
        .iter()
        .filter(|d| {
            filtro.is_empty()
                || contiene(&d.ip.to_string())
                || d.mac.as_deref().is_some_and(contiene)
                || contiene(fabricante(d))
                || d.nombre().is_some_and(contiene)
                || contiene(d.tipo.texto())
                || d.puertos.iter().any(|p| p.to_string() == filtro)
        })
        .collect();
    // Clave de texto en la que lo vacío queda detrás de cualquier valor.
    let texto = |valor: &str| (valor.is_empty(), valor.to_lowercase());
    visibles.sort_by(|a, b| {
        let comparacion = match orden {
            Orden::Ip => a.ip.cmp(&b.ip),
            Orden::Mac => {
                texto(a.mac.as_deref().unwrap_or("")).cmp(&texto(b.mac.as_deref().unwrap_or("")))
            }
            Orden::Fabricante => texto(fabricante(a)).cmp(&texto(fabricante(b))),
            Orden::Nombre => texto(a.nombre().unwrap_or("")).cmp(&texto(b.nombre().unwrap_or(""))),
            Orden::Tipo => a.tipo.cmp(&b.tipo),
            // Más puertos abiertos primero: es lo que interesa mirar.
            Orden::Puertos => b.puertos.len().cmp(&a.puertos.len()),
            Orden::Latencia => (a.latencia_ms.is_none(), a.latencia_ms)
                .cmp(&(b.latencia_ms.is_none(), b.latencia_ms)),
        };
        let comparacion = if descendente {
            comparacion.reverse()
        } else {
            comparacion
        };
        comparacion.then(a.ip.cmp(&b.ip))
    });
    visibles
}

#[cfg(test)]
pub(crate) mod pruebas {
    use std::collections::HashMap;
    use std::net::Ipv4Addr;
    use std::time::{Duration, Instant};

    use jomar_core::escaner::netbios;
    use jomar_core::escaner::{Compartidos, DatosImpresora, TipoDispositivo};

    use super::*;

    /// Red simulada mínima: un router, un PC y una impresora.
    #[derive(Default)]
    pub(crate) struct RedDePrueba {
        /// Espera en cada eco, para poder cancelar a mitad.
        pub retardo: Duration,
    }

    fn ip(ultimo: u8) -> Ipv4Addr {
        Ipv4Addr::new(192, 168, 1, ultimo)
    }

    impl Red for RedDePrueba {
        fn ping(&self, direccion: Ipv4Addr, _espera: Duration) -> Option<u32> {
            std::thread::sleep(self.retardo);
            [ip(1), ip(20), ip(50)].contains(&direccion).then_some(2)
        }

        fn tabla_arp(&self) -> Vec<(Ipv4Addr, [u8; 6])> {
            vec![
                (ip(1), [0x00, 0x00, 0x0C, 0, 0, 1]),
                (ip(20), [0x00, 0x02, 0xB3, 0, 0, 0x14]),
                (ip(50), [0x00, 0x80, 0x77, 0, 0, 0x32]),
                (ip(30), [0xDA, 0xA1, 0x19, 0, 0, 0x1E]),
            ]
        }

        fn arp(&self, _ip: Ipv4Addr) -> Option<[u8; 6]> {
            None
        }

        fn nombre_dns(&self, direccion: Ipv4Addr) -> Option<String> {
            (direccion == ip(1)).then(|| "router.lan".to_owned())
        }

        fn netbios(&self, direccion: Ipv4Addr, _espera: Duration) -> Option<netbios::Respuesta> {
            (direccion == ip(20)).then(|| netbios::Respuesta {
                nombre: Some("PUESTO-07".into()),
                grupo: Some("JOMAR".into()),
                mac: None,
                servidor_de_ficheros: true,
            })
        }

        fn puerto_abierto(&self, direccion: Ipv4Addr, puerto: u16, _espera: Duration) -> bool {
            let abiertos: HashMap<Ipv4Addr, &[u16]> = HashMap::from([
                (ip(1), &[80, 443][..]),
                (ip(20), &[135, 139, 445, 3389][..]),
                (ip(50), &[80, 631, 9100][..]),
            ]);
            abiertos
                .get(&direccion)
                .is_some_and(|p| p.contains(&puerto))
        }

        fn impresora(&self, direccion: Ipv4Addr, _c: &str, _ipp: bool) -> Option<DatosImpresora> {
            use jomar_core::escaner::Consumible;
            (direccion == ip(50)).then(|| DatosImpresora {
                origen: "SNMP".into(),
                descripcion: "Brother NC-8300h".into(),
                nombre: "Etiquetas".into(),
                modelo: "Brother HL-L2350DW".into(),
                serie: "E78098K1N123456".into(),
                consumibles: vec![
                    Consumible {
                        descripcion: "Tóner negro".into(),
                        nivel_pct: Some(7),
                    },
                    Consumible {
                        descripcion: "Tambor".into(),
                        nivel_pct: Some(64),
                    },
                ],
            })
        }

        fn compartidos(&self, direccion: Ipv4Addr, _admin: bool) -> Option<Compartidos> {
            use jomar_core::escaner::Recurso;
            (direccion == ip(20)).then(|| Compartidos {
                acceso: true,
                recursos: vec![Recurso {
                    nombre: "Datos".into(),
                    comentario: "Carpeta común".into(),
                }],
            })
        }

        fn smb1(&self, direccion: Ipv4Addr) -> Option<bool> {
            (direccion == ip(20)).then_some(true)
        }
    }

    /// Adaptadores de un portátil: la Wi-Fi de la oficina y una VPN.
    pub(crate) fn adaptadores() -> Vec<ConfigRed> {
        let adaptador = |nombre: &str, ip: &str, puerta: Option<&str>| ConfigRed {
            adaptador: nombre.into(),
            mac: "00:02:B3:00:00:21".into(),
            dhcp: Some(true),
            servidor_dhcp: String::new(),
            ips: vec![ip.into()],
            puertas_enlace: puerta.map(|p| vec![p.to_owned()]).unwrap_or_default(),
            dns: Vec::new(),
            sufijo_dns: String::new(),
            mascaras: vec!["255.255.255.0".into()],
        };
        vec![
            adaptador("Intel Wi-Fi", "192.168.1.33", Some("192.168.1.1")),
            adaptador("WireGuard Tunnel", "10.50.50.3", None),
        ]
    }

    pub(crate) fn vista_de_prueba() -> Vista {
        let mut vista = Vista::nueva();
        vista.red = Arc::new(RedDePrueba::default());
        vista
    }

    /// Hace avanzar la vista hasta que el escaneo termina.
    pub(crate) fn esperar(vista: &mut Vista) {
        let limite = Instant::now() + Duration::from_secs(30);
        while vista.en_curso() {
            assert!(Instant::now() < limite, "el escaneo no termina");
            vista.avanzar();
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// Vista con un escaneo de la red de prueba ya terminado.
    pub(crate) fn vista_escaneada() -> Vista {
        let mut vista = vista_de_prueba();
        let opciones = Opciones::default();
        vista.pedir(&adaptadores(), &opciones, false).expect("plan");
        vista.confirmar(&opciones);
        esperar(&mut vista);
        vista
    }

    #[test]
    fn nada_sale_a_la_red_sin_confirmacion() {
        let mut vista = vista_de_prueba();
        let opciones = Opciones::default();
        assert_eq!(vista.estado, Estado::Inactivo);
        vista.pedir(&adaptadores(), &opciones, false).expect("plan");
        // Se queda preguntando, con el plan a la vista.
        let Estado::Confirmando {
            plan,
            profundo,
            falta_confirmar_tamano,
        } = &vista.estado
        else {
            panic!("{:?}", vista.estado);
        };
        assert_eq!(plan.total, 254);
        assert_eq!(plan.omitidos, ["WireGuard Tunnel"]);
        assert!(!profundo && !falta_confirmar_tamano);
        // Con un «no», ni escaneo ni resultado.
        vista.rechazar();
        assert_eq!(vista.estado, Estado::Inactivo);
        assert!(vista.resultado.is_none() && !vista.avanzar());
    }

    #[test]
    fn con_el_si_se_escanea_y_queda_el_resultado() {
        let vista = vista_escaneada();
        let escaneo = vista.resultado.as_ref().expect("resultado");
        assert!(!escaneo.cancelado);
        assert_eq!(escaneo.subredes, ["192.168.1.0/24"]);
        let tipos: Vec<(Ipv4Addr, TipoDispositivo)> = escaneo
            .dispositivos
            .iter()
            .map(|d| (d.ip, d.tipo))
            .collect();
        assert_eq!(
            tipos,
            [
                (ip(1), TipoDispositivo::Router),
                (ip(20), TipoDispositivo::PcWindows),
                (ip(30), TipoDispositivo::Movil),
                (ip(33), TipoDispositivo::Desconocido),
                (ip(50), TipoDispositivo::Impresora),
            ]
        );
        assert_eq!(vista.estado, Estado::Inactivo);
    }

    #[test]
    fn una_red_grande_pide_dos_confirmaciones() {
        let mut vista = vista_de_prueba();
        let opciones = Opciones {
            limite_direcciones: 100,
            ..Opciones::default()
        };
        vista.pedir(&adaptadores(), &opciones, true).expect("plan");
        assert!(matches!(
            vista.estado,
            Estado::Confirmando {
                falta_confirmar_tamano: true,
                profundo: true,
                ..
            }
        ));
        // El primer «sí» no escanea: lleva a la segunda pregunta.
        vista.confirmar(&opciones);
        assert!(matches!(
            vista.estado,
            Estado::Confirmando {
                falta_confirmar_tamano: false,
                ..
            }
        ));
        assert!(vista.resultado.is_none());
        vista.confirmar(&opciones);
        assert!(vista.en_curso());
        esperar(&mut vista);
        assert!(vista.resultado.as_ref().is_some_and(|r| r.profundo));
    }

    #[test]
    fn redes_que_no_se_escanean() {
        let mut vista = vista_de_prueba();
        let opciones = Opciones::default();
        // Sin red.
        assert!(
            vista
                .pedir(&[], &opciones, false)
                .expect_err("sin red")
                .contains("No hay ninguna red local")
        );
        // Solo una VPN: se explica cómo incluirla.
        let solo_vpn = &adaptadores()[1..];
        assert!(
            vista
                .pedir(solo_vpn, &opciones, false)
                .expect_err("solo VPN")
                .contains("pulsa v")
        );
        vista.incluir_virtuales = true;
        vista.pedir(solo_vpn, &opciones, false).expect("con la VPN");
        assert!(matches!(&vista.estado, Estado::Confirmando { plan, .. } if plan.total == 254));
        vista.rechazar();
        // Una /8 no se escanea ni confirmando.
        let mut enorme = adaptadores();
        enorme[0].ips = vec!["10.0.0.5".into()];
        enorme[0].mascaras = vec!["255.0.0.0".into()];
        let motivo = vista.pedir(&enorme, &opciones, false).expect_err("enorme");
        assert!(motivo.contains("16777214 direcciones"), "{motivo}");
        assert_eq!(vista.estado, Estado::Inactivo);
    }

    #[test]
    fn esc_cancela_el_escaneo_y_conserva_lo_reunido() {
        let mut vista = Vista::nueva();
        vista.red = Arc::new(RedDePrueba {
            retardo: Duration::from_millis(20),
        });
        let opciones = Opciones {
            paralelismo: 4,
            ..Opciones::default()
        };
        vista.pedir(&adaptadores(), &opciones, false).expect("plan");
        vista.confirmar(&opciones);
        // Mientras escanea no se puede pedir otro.
        assert!(vista.pedir(&adaptadores(), &opciones, false).is_err());
        std::thread::sleep(Duration::from_millis(100));
        let inicio = Instant::now();
        vista.cancelar();
        assert!(matches!(
            vista.estado,
            Estado::EnCurso {
                cancelando: true,
                ..
            }
        ));
        esperar(&mut vista);
        // Las 254 direcciones habrían tardado más de un segundo.
        assert!(
            inicio.elapsed() < Duration::from_millis(900),
            "{:?}",
            inicio.elapsed()
        );
        assert!(vista.resultado.as_ref().is_some_and(|r| r.cancelado));
    }

    #[test]
    fn filtro_y_orden_de_la_tabla() {
        let vista = vista_escaneada();
        let dispositivos = &vista.resultado.as_ref().expect("resultado").dispositivos;
        let ips = |filtro: &str, orden, descendente| -> Vec<u8> {
            filtrar_y_ordenar(dispositivos, filtro, orden, descendente)
                .iter()
                .map(|d| d.ip.octets()[3])
                .collect()
        };
        assert_eq!(ips("", Orden::Ip, false), [1, 20, 30, 33, 50]);
        assert_eq!(ips("", Orden::Ip, true), [50, 33, 30, 20, 1]);
        // Por nombre: los que no tienen van al final.
        assert_eq!(ips("", Orden::Nombre, false)[..3], [50, 20, 1]);
        // Por tipo: router, PC, impresora, móvil, desconocido.
        assert_eq!(ips("", Orden::Tipo, false), [1, 20, 50, 30, 33]);
        // Por puertos abiertos: el que más tiene, primero.
        assert_eq!(ips("", Orden::Puertos, false)[0], 20);
        // Por latencia: los que no contestaron al eco, al final.
        assert_eq!(ips("", Orden::Latencia, false)[3..], [30, 33]);
        // Filtro por nombre, fabricante, tipo, IP, MAC y puerto.
        assert_eq!(ips("puesto", Orden::Ip, false), [20]);
        assert_eq!(ips("BROTHER", Orden::Ip, false), [50]);
        assert_eq!(ips("impresora", Orden::Ip, false), [50]);
        assert_eq!(ips("aleatoria", Orden::Ip, false), [30]);
        assert_eq!(ips("1.33", Orden::Ip, false), [33]);
        assert_eq!(ips("00:00:0c", Orden::Ip, false), [1]);
        assert_eq!(ips("3389", Orden::Ip, false), [20]);
        assert!(ips("nada que coincida", Orden::Ip, false).is_empty());
    }

    #[test]
    fn teclas_de_la_tabla() {
        let mut vista = vista_escaneada();
        assert_eq!(vista.seleccionado().map(|d| d.ip), Some(ip(1)));
        assert!(vista.tecla_tabla(KeyCode::Down));
        assert!(vista.tecla_tabla(KeyCode::End));
        assert_eq!(vista.seleccionado().map(|d| d.ip), Some(ip(50)));
        // Enter abre y cierra el detalle.
        assert!(vista.tecla_tabla(KeyCode::Enter) && vista.detalle);
        vista.tecla_tabla(KeyCode::Enter);
        assert!(!vista.detalle);
        // Ordenar por la misma columna invierte el sentido.
        vista.tecla_tabla(KeyCode::Char('t'));
        assert_eq!((vista.orden, vista.descendente), (Orden::Tipo, false));
        vista.tecla_tabla(KeyCode::Char('t'));
        assert!(vista.descendente);
        // Filtro: se escribe, se aplica y se quita.
        vista.tecla_tabla(KeyCode::Char('/'));
        assert!(vista.editando_filtro);
        for letra in "puesto".chars() {
            vista.tecla_filtro(KeyCode::Char(letra));
        }
        vista.tecla_filtro(KeyCode::Enter);
        assert_eq!(vista.visibles().len(), 1);
        vista.tecla_tabla(KeyCode::Char('/'));
        vista.tecla_filtro(KeyCode::Esc);
        assert_eq!(vista.visibles().len(), 5);
        // Teclas ajenas no se consumen, y sin resultado no hay tabla.
        assert!(!vista.tecla_tabla(KeyCode::Char('z')));
        assert!(!vista_de_prueba().tecla_tabla(KeyCode::Down));
    }
}
