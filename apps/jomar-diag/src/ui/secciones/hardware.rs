use jomar_core::format;
use jomar_core::types::{
    Bateria, DispositivoConError, Hardware, Impresora, MemoriaFisica, ModuloRam, Video,
};
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::text::{Line, Span};

use crate::app::{App, Seccion};
use crate::sondas::{Datos, id};
use crate::ui::{piezas, simbolos, tema};

/// Salud de batería por debajo de la cual conviene cambiarla.
const SALUD_BATERIA_BAJA_PCT: u32 = 60;
/// Tope del dato de memoria de vídeo que da Windows (32 bits).
const TOPE_MEMORIA_VIDEO: u64 = 4 * 1024 * 1024 * 1024 - 1024 * 1024;

pub fn dibujar(frame: &mut Frame, area: Rect, app: &mut App) {
    let ancho = area.width;
    let mut lineas = Vec::new();

    lineas.push(piezas::apartado("Equipo", ancho));
    if let Some(Datos::Hardware(h)) =
        piezas::datos_o_motivo(&app.sonda(id::HARDWARE), &mut lineas).as_deref()
    {
        equipo(h, &mut lineas);
    }
    lineas.push(Line::raw(""));

    lineas.push(piezas::apartado("Memoria", ancho));
    if let Some(Datos::MemoriaFisica(m)) =
        piezas::datos_o_motivo(&app.sonda(id::MEMORIA_FISICA), &mut lineas).as_deref()
    {
        memoria(m, &mut lineas);
    }
    lineas.push(Line::raw(""));

    lineas.push(piezas::apartado("Gráficos y pantallas", ancho));
    if let Some(Datos::Video(v)) =
        piezas::datos_o_motivo(&app.sonda(id::VIDEO), &mut lineas).as_deref()
    {
        video(v, &mut lineas);
    }
    lineas.push(Line::raw(""));

    lineas.push(piezas::apartado("Batería", ancho));
    if let Some(Datos::Baterias(lista)) =
        piezas::datos_o_motivo(&app.sonda(id::BATERIAS), &mut lineas).as_deref()
    {
        baterias(lista, &mut lineas);
    }
    lineas.push(Line::raw(""));

    lineas.push(piezas::apartado("Impresoras", ancho));
    if let Some(Datos::Impresoras(lista)) =
        piezas::datos_o_motivo(&app.sonda(id::IMPRESORAS), &mut lineas).as_deref()
    {
        impresoras(lista, &mut lineas);
    }
    lineas.push(Line::raw(""));

    lineas.push(piezas::apartado("Dispositivos con problemas", ancho));
    if let Some(Datos::Dispositivos(lista)) =
        piezas::datos_o_motivo(&app.sonda(id::DISPOSITIVOS), &mut lineas).as_deref()
    {
        dispositivos(lista, &mut lineas);
    }

    piezas::parrafo_desplazable(
        frame,
        area,
        lineas,
        &mut app.desplazamiento[Seccion::Hardware.indice()],
    );
}

fn texto_o_raya(texto: &str) -> Span<'static> {
    if texto.is_empty() {
        Span::styled(simbolos::actual().raya, tema::tenue())
    } else {
        Span::raw(texto.to_owned())
    }
}

/// Une los textos no vacíos con « · ».
fn unir(partes: &[&str]) -> String {
    partes
        .iter()
        .filter(|p| !p.is_empty())
        .copied()
        .collect::<Vec<_>>()
        .join(" · ")
}

fn equipo(h: &Hardware, lineas: &mut Vec<Line<'static>>) {
    let e = &h.equipo;
    lineas.push(piezas::campo(
        "Fabricante",
        vec![texto_o_raya(&e.fabricante)],
    ));
    lineas.push(piezas::campo(
        "Modelo",
        vec![Span::styled(
            if e.modelo.is_empty() {
                simbolos::actual().raya.to_owned()
            } else {
                e.modelo.clone()
            },
            tema::negrita(),
        )],
    ));
    let serie = if e.serie.is_empty() {
        Span::styled("el fabricante no lo ha grabado", tema::aviso())
    } else {
        Span::styled(e.serie.clone(), tema::titulo())
    };
    lineas.push(piezas::campo("Número de serie", vec![serie]));
    lineas.push(piezas::campo("Tipo", vec![Span::raw(e.chasis.clone())]));
    let familia = unir(&[&e.familia, &e.sku]);
    if !familia.is_empty() {
        lineas.push(piezas::campo("Familia / SKU", vec![Span::raw(familia)]));
    }
    lineas.push(piezas::campo("UUID", vec![texto_o_raya(&e.uuid)]));
    let bios = unir(&[
        &h.bios.fabricante,
        &h.bios.version,
        h.bios.fecha.as_deref().unwrap_or(""),
    ]);
    lineas.push(piezas::campo("BIOS", vec![texto_o_raya(&bios)]));
    let placa = unir(&[&h.placa.fabricante, &h.placa.modelo, &h.placa.version]);
    lineas.push(piezas::campo("Placa base", vec![texto_o_raya(&placa)]));
    if !h.placa.serie.is_empty() {
        lineas.push(piezas::campo(
            "  serie de la placa",
            vec![Span::raw(h.placa.serie.clone())],
        ));
    }
    for p in &h.procesadores {
        lineas.push(piezas::campo(
            "Procesador",
            vec![Span::raw(p.nombre.clone())],
        ));
        lineas.push(piezas::campo(
            "",
            vec![Span::styled(
                unir(&[
                    &format!("{} núcleos", p.nucleos),
                    &format!("{} hilos", p.hilos),
                    &format::frecuencia_mhz(u64::from(p.mhz)),
                    &p.zocalo,
                ]),
                tema::tenue(),
            )],
        ));
    }
}

/// Velocidad, fabricante y referencia de un módulo, para describirlo.
fn rasgos_de_modulo(modulo: &ModuloRam) -> (String, String) {
    let velocidad = modulo
        .velocidad_mhz
        .map(|v| format!("{v} MHz"))
        .unwrap_or_default();
    (
        unir(&[&modulo.tipo, &modulo.formato, &velocidad]),
        unir(&[&modulo.fabricante, &modulo.referencia]),
    )
}

fn memoria(m: &MemoriaFisica, lineas: &mut Vec<Line<'static>>) {
    if m.modulos.is_empty() {
        lineas.push(piezas::texto_tenue(
            "Windows no informa de los módulos (habitual en máquinas virtuales).",
        ));
        return;
    }
    if m.soldada() {
        memoria_soldada(m, lineas);
        return;
    }
    let mut resumen = format!(
        "{} en {} módulo(s)",
        format::bytes(m.instalada()),
        m.modulos.len()
    );
    if let (Some(total), Some(libres)) = (m.ranuras, m.ranuras_libres()) {
        resumen.push_str(&format!(" · {total} ranuras, {libres} libres"));
    }
    if let Some(maximo) = m.maximo {
        resumen.push_str(&format!(" · máximo {}", format::bytes(maximo)));
    }
    lineas.push(Line::raw(resumen));
    for modulo in &m.modulos {
        let (tipo, origen) = rasgos_de_modulo(modulo);
        lineas.push(Line::from(vec![
            Span::styled(format!("{:<22} ", modulo.ranura), tema::negrita()),
            Span::raw(format!("{:>7}  ", format::bytes(modulo.capacidad))),
            Span::raw(tipo),
        ]));
        let detalle = unir(&[
            &origen,
            &if modulo.serie.is_empty() {
                String::new()
            } else {
                format!("serie {}", modulo.serie)
            },
        ]);
        if !detalle.is_empty() {
            lineas.push(piezas::texto_tenue(format!("  {detalle}")));
        }
    }
}

/// Memoria soldada: no hay ranuras que contar ni nada que ampliar, y los
/// chips iguales (que Windows lista uno a uno, todos en la misma «ranura»)
/// se agrupan en una línea.
fn memoria_soldada(m: &MemoriaFisica, lineas: &mut Vec<Line<'static>>) {
    lineas.push(Line::from(vec![
        Span::raw(format!("{}  ", format::bytes(m.instalada()))),
        Span::styled("memoria soldada a la placa: no ampliable", tema::aviso()),
    ]));
    let mut grupos: Vec<(usize, u64, String, String)> = Vec::new();
    for modulo in &m.modulos {
        let (tipo, origen) = rasgos_de_modulo(modulo);
        match grupos
            .iter_mut()
            .find(|g| g.1 == modulo.capacidad && g.2 == tipo && g.3 == origen)
        {
            Some(grupo) => grupo.0 += 1,
            None => grupos.push((1, modulo.capacidad, tipo, origen)),
        }
    }
    let por = simbolos::actual().por;
    for (cuantos, capacidad, tipo, origen) in grupos {
        lineas.push(Line::from(vec![
            Span::styled(
                format!("{cuantos} {por} {}  ", format::bytes(capacidad)),
                tema::negrita(),
            ),
            Span::raw(tipo),
            Span::styled(
                if origen.is_empty() {
                    String::new()
                } else {
                    format!("  {origen}")
                },
                tema::tenue(),
            ),
        ]));
    }
}

fn video(v: &Video, lineas: &mut Vec<Line<'static>>) {
    if v.graficas.is_empty() {
        lineas.push(piezas::texto_tenue(
            "Windows no informa de adaptadores gráficos.",
        ));
    }
    for g in &v.graficas {
        let memoria = match g.memoria {
            // Windows no sabe expresar más de 4 GB en este dato.
            Some(bytes) if bytes >= TOPE_MEMORIA_VIDEO => "4 GB o más".to_owned(),
            Some(bytes) => format::bytes(bytes),
            None => String::new(),
        };
        lineas.push(Line::from(vec![
            Span::styled(g.nombre.clone(), tema::negrita()),
            Span::styled(
                format!("  {}", unir(&[&memoria, &g.resolucion])),
                tema::tenue(),
            ),
        ]));
        let controlador = unir(&[&g.controlador, g.controlador_fecha.as_deref().unwrap_or("")]);
        if !controlador.is_empty() {
            lineas.push(piezas::texto_tenue(format!("  controlador {controlador}")));
        }
    }
    for m in &v.monitores {
        let nombre = unir(&[&m.fabricante, &m.nombre]);
        let anio = m.anio.map(|a| format!("año {a}")).unwrap_or_default();
        let serie = if m.serie.is_empty() {
            String::new()
        } else {
            format!("serie {}", m.serie)
        };
        lineas.push(Line::from(vec![
            Span::styled("Pantalla  ", tema::tenue()),
            Span::raw(if nombre.is_empty() {
                "sin nombre".to_owned()
            } else {
                nombre
            }),
            Span::styled(format!("  {}", unir(&[&serie, &anio])), tema::tenue()),
        ]));
    }
}

fn baterias(lista: &[Bateria], lineas: &mut Vec<Line<'static>>) {
    if lista.is_empty() {
        lineas.push(piezas::texto_tenue(
            "Este equipo no tiene batería (sobremesa).",
        ));
        return;
    }
    for b in lista {
        let carga = b
            .carga_pct
            .map_or_else(|| "carga desconocida".to_owned(), |c| format!("{c} %"));
        lineas.push(piezas::campo(
            &b.nombre,
            vec![
                Span::styled(carga, tema::negrita()),
                Span::styled(format!("  {}", b.estado), tema::tenue()),
            ],
        ));
        match b.salud_pct() {
            Some(salud) => {
                let estilo = if salud < SALUD_BATERIA_BAJA_PCT {
                    tema::critico()
                } else {
                    tema::correcto()
                };
                lineas.push(piezas::campo(
                    "  salud",
                    vec![
                        Span::styled(format!("{salud} %"), estilo),
                        Span::styled(
                            format!(
                                "  {} de {} mWh de fábrica",
                                b.plena_mwh.unwrap_or(0),
                                b.diseno_mwh.unwrap_or(0)
                            ),
                            tema::tenue(),
                        ),
                    ],
                ));
            }
            None if b.detalle_requiere_admin => lineas.push(piezas::campo(
                "  salud",
                vec![Span::styled("requiere administrador", tema::aviso())],
            )),
            None => lineas.push(piezas::campo(
                "  salud",
                vec![Span::styled(
                    "el equipo no informa de la capacidad",
                    tema::tenue(),
                )],
            )),
        }
        if let Some(ciclos) = b.ciclos {
            lineas.push(piezas::campo(
                "  ciclos de carga",
                vec![Span::raw(ciclos.to_string())],
            ));
        }
    }
}

fn impresoras(lista: &[Impresora], lineas: &mut Vec<Line<'static>>) {
    if lista.is_empty() {
        lineas.push(piezas::texto_tenue("No hay impresoras instaladas."));
        return;
    }
    for i in lista {
        let mut tramos = vec![Span::styled(i.nombre.clone(), tema::negrita())];
        if i.predeterminada {
            tramos.push(Span::styled("  predeterminada", tema::correcto()));
        }
        if i.sin_conexion {
            tramos.push(Span::styled("  sin conexión", tema::aviso()));
        }
        lineas.push(Line::from(tramos));
        let mut rasgos = Vec::new();
        if i.en_red {
            // «en red: TCP/IP 192.168.1.50», o solo el tipo si no hay IP.
            rasgos.push(format!(
                "en red: {}",
                unir_con_espacio(&i.conexion, &i.direccion)
            ));
        } else if !i.conexion.is_empty() {
            rasgos.push(i.conexion.clone());
        }
        // El puerto solo aporta si no es la propia dirección.
        if !i.puerto.is_empty() && i.puerto != i.direccion {
            rasgos.push(format!("puerto {}", i.puerto));
        }
        if i.compartida {
            rasgos.push("compartida".into());
        }
        if !i.controlador.is_empty() {
            rasgos.push(format!("controlador {}", i.controlador));
        }
        lineas.push(piezas::texto_tenue(format!("  {}", rasgos.join(" · "))));
    }
}

fn unir_con_espacio(a: &str, b: &str) -> String {
    [a, b]
        .into_iter()
        .filter(|parte| !parte.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

fn dispositivos(lista: &[DispositivoConError], lineas: &mut Vec<Line<'static>>) {
    if lista.is_empty() {
        lineas.push(Line::from(Span::styled(
            format!(
                "{} Ningún dispositivo con problemas.",
                simbolos::actual().bien
            ),
            tema::correcto(),
        )));
        return;
    }
    for d in lista {
        let estilo = if d.es_averia() {
            tema::critico()
        } else {
            tema::tenue()
        };
        lineas.push(Line::from(vec![
            Span::styled(d.nombre.clone(), tema::negrita()),
            Span::raw("  "),
            Span::styled(format!("{} (código {})", d.problema, d.codigo), estilo),
        ]));
        let detalle = unir(&[&d.clase, &d.id]);
        if !detalle.is_empty() {
            lineas.push(piezas::texto_tenue(format!("  {detalle}")));
        }
    }
}
