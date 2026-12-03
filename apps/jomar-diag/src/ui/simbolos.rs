//! Juegos de símbolos de la interfaz.
//!
//! La consola clásica de Windows (conhost) pinta con una fuente que no trae
//! todos los caracteres de dibujo: los bloques parciales del historial
//! (▁▂▃▅▆▇), por ejemplo, salen como «?». Por eso hay dos juegos: el
//! completo, para Windows Terminal, y el de conhost, limitado a caracteres
//! de la página de códigos 437, que cualquier fuente de consola incluye.
//!
//! Todo símbolo que no sea texto corriente debe salir de aquí, para que el
//! test de este módulo pueda garantizar que el juego de conhost es seguro.

use ratatui::symbols::bar;

pub struct Simbolos {
    /// Niveles de la gráfica de historial, de vacío a lleno.
    pub grafica: bar::Set<'static>,
    /// Tramo de una barra de uso. Es de media altura para que las barras de
    /// filas consecutivas no se fundan en una mancha.
    pub barra: &'static str,
    /// Cursor del campo de filtro.
    pub cursor: &'static str,
    pub elipsis: &'static str,
    /// Valor vacío en una ficha.
    pub raya: &'static str,
    /// Signo de «por» en las dimensiones (80 por 20).
    pub por: &'static str,
    pub bien: &'static str,
    pub mal: &'static str,
    pub alerta_critica: &'static str,
    pub alerta_aviso: &'static str,
    pub arriba: &'static str,
    pub abajo: &'static str,
    pub izquierda: &'static str,
    pub derecha: &'static str,
    pub orden_ascendente: &'static str,
    pub orden_descendente: &'static str,
    /// Marca de que queda contenido por debajo.
    pub hay_mas: &'static str,
}

/// Juego completo, para Windows Terminal y terminales modernos.
pub static COMPLETO: Simbolos = Simbolos {
    grafica: bar::NINE_LEVELS,
    barra: "▄",
    cursor: "█",
    elipsis: "…",
    raya: "—",
    por: "×",
    bien: "√",
    mal: "×",
    alerta_critica: "‼",
    alerta_aviso: "!",
    arriba: "↑",
    abajo: "↓",
    izquierda: "←",
    derecha: "→",
    orden_ascendente: "▲",
    orden_descendente: "▼",
    hay_mas: "▼",
};

/// Juego para conhost: solo caracteres de la página de códigos 437.
pub static CONHOST: Simbolos = Simbolos {
    // Sin bloques parciales, la gráfica solo distingue media celda y celda
    // entera. Un octavo se deja vacío para no exagerar los valores bajos.
    grafica: bar::Set {
        empty: " ",
        one_eighth: " ",
        one_quarter: "▄",
        three_eighths: "▄",
        half: "▄",
        five_eighths: "▄",
        three_quarters: "█",
        seven_eighths: "█",
        full: "█",
    },
    barra: "▄",
    cursor: "█",
    elipsis: "...",
    raya: "-",
    por: "x",
    bien: "√",
    mal: "x",
    alerta_critica: "‼",
    alerta_aviso: "!",
    arriba: "↑",
    abajo: "↓",
    izquierda: "←",
    derecha: "→",
    orden_ascendente: "▲",
    orden_descendente: "▼",
    hay_mas: "▼",
};

impl Simbolos {
    /// Todos los textos del juego, para poder comprobarlos.
    #[cfg(test)]
    fn todos(&self) -> Vec<&'static str> {
        let g = &self.grafica;
        vec![
            g.empty,
            g.one_eighth,
            g.one_quarter,
            g.three_eighths,
            g.half,
            g.five_eighths,
            g.three_quarters,
            g.seven_eighths,
            g.full,
            self.barra,
            self.cursor,
            self.elipsis,
            self.raya,
            self.por,
            self.bien,
            self.mal,
            self.alerta_critica,
            self.alerta_aviso,
            self.arriba,
            self.abajo,
            self.izquierda,
            self.derecha,
            self.orden_ascendente,
            self.orden_descendente,
            self.hay_mas,
        ]
    }
}

/// Juego de símbolos que corresponde al terminal en uso. Se decide una vez:
/// el terminal no cambia mientras dura el proceso.
#[cfg(not(test))]
pub fn actual() -> &'static Simbolos {
    use std::sync::OnceLock;

    static ELEGIDO: OnceLock<&'static Simbolos> = OnceLock::new();
    ELEGIDO.get_or_init(|| {
        if cfg!(windows) && !jomar_core::sistema::en_windows_terminal() {
            &CONHOST
        } else {
            &COMPLETO
        }
    })
}

#[cfg(test)]
thread_local! {
    static FORZADO: std::cell::Cell<&'static Simbolos> = const { std::cell::Cell::new(&COMPLETO) };
}

/// En los tests el juego no depende del terminal desde el que se lancen:
/// es el completo salvo que el test fuerce otro para su hilo.
#[cfg(test)]
pub fn actual() -> &'static Simbolos {
    FORZADO.get()
}

#[cfg(test)]
pub fn forzar(simbolos: &'static Simbolos) {
    FORZADO.set(simbolos);
}

/// Página de códigos 437, para comprobar el juego de conhost.
#[cfg(test)]
pub mod cp437 {
    /// Dibujos que la 437 asigna a los códigos 0x01–0x1F y 0x7F.
    const BAJA: &str = "☺☻♥♦♣♠•◘○◙♂♀♪♫☼►◄↕‼¶§▬↨↑↓→←∟↔▲▼⌂";
    /// Mitad alta, de 0x80 a 0xFF (el último es el espacio sin separación).
    const ALTA: &str = "ÇüéâäàåçêëèïîìÄÅÉæÆôöòûùÿÖÜ¢£¥₧ƒáíóúñÑªº¿⌐¬½¼¡«»\
        ░▒▓│┤╡╢╖╕╣║╗╝╜╛┐└┴┬├─┼╞╟╚╔╩╦╠═╬╧╨╤╥╙╘╒╓╫╪┘┌█▄▌▐▀\
        αßΓπΣσµτΦΘΩδ∞φε∩≡±≥≤⌠⌡÷≈°∙·√ⁿ²■\u{a0}";

    pub fn contiene(c: char) -> bool {
        matches!(c, ' '..='~') || BAJA.contains(c) || ALTA.contains(c)
    }

    #[test]
    fn la_tabla_esta_completa() {
        assert_eq!(BAJA.chars().count(), 32);
        assert_eq!(ALTA.chars().count(), 128);
        assert!(contiene('█') && contiene('▄') && contiene('ñ') && contiene('√'));
        assert!(!contiene('▁') && !contiene('▇') && !contiene('…') && !contiene('×'));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn el_juego_de_conhost_solo_usa_la_pagina_437() {
        for texto in CONHOST.todos() {
            assert!(!texto.is_empty());
            for c in texto.chars() {
                assert!(
                    cp437::contiene(c),
                    "«{c}» (U+{:04X}) no está en la página 437",
                    c as u32
                );
            }
        }
    }

    #[test]
    fn los_dos_juegos_ocupan_lo_mismo_en_las_barras() {
        // Las barras y la gráfica se maquetan contando celdas: cada tramo
        // tiene que ocupar exactamente una en ambos juegos.
        for juego in [&COMPLETO, &CONHOST] {
            for texto in &juego.todos()[..11] {
                assert_eq!(texto.chars().count(), 1, "«{texto}»");
            }
        }
    }

    #[test]
    fn el_juego_completo_es_el_predeterminado_en_los_tests() {
        assert_eq!(actual().elipsis, "…");
        forzar(&CONHOST);
        assert_eq!(actual().elipsis, "...");
        forzar(&COMPLETO);
    }
}
