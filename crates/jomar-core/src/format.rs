//! Formato de cifras para pantalla e informes, con convenciones en castellano
//! (coma decimal, unidades abreviadas).

/// Formatea un número con `decimales` cifras y coma decimal.
pub fn decimal(valor: f64, decimales: usize) -> String {
    format!("{valor:.decimales$}").replace('.', ",")
}

/// Tamaño en bytes con unidades binarias (1 KB = 1024 B), que es como lo
/// muestra el Explorador de Windows: así las cifras coinciden con lo que ve
/// el usuario.
pub fn bytes(n: u64) -> String {
    const UNIDADES: [&str; 6] = ["B", "KB", "MB", "GB", "TB", "PB"];
    if n < 1024 {
        return format!("{n} B");
    }
    let mut valor = n as f64;
    let mut i = 0;
    while valor >= 1024.0 && i < UNIDADES.len() - 1 {
        valor /= 1024.0;
        i += 1;
    }
    let decimales = if valor >= 100.0 { 0 } else { 1 };
    format!("{} {}", decimal(valor, decimales), UNIDADES[i])
}

/// Velocidad de transferencia en bytes por segundo.
pub fn velocidad(bytes_por_segundo: f64) -> String {
    let n = if bytes_por_segundo.is_finite() && bytes_por_segundo > 0.0 {
        bytes_por_segundo.round() as u64
    } else {
        0
    };
    format!("{}/s", bytes(n))
}

/// Duración legible con las dos unidades más significativas:
/// `3 d 4 h`, `4 h 12 min`, `12 min 5 s`, `5 s`.
pub fn duracion(segundos: u64) -> String {
    let d = segundos / 86_400;
    let h = (segundos % 86_400) / 3_600;
    let m = (segundos % 3_600) / 60;
    let s = segundos % 60;
    if d > 0 {
        format!("{d} d {h} h")
    } else if h > 0 {
        format!("{h} h {m} min")
    } else if m > 0 {
        format!("{m} min {s} s")
    } else {
        format!("{s} s")
    }
}

/// Porcentaje de `parte` sobre `total`, acotado a 0–100. Con `total == 0`
/// devuelve 0 (por ejemplo, un equipo sin fichero de paginación).
pub fn porcentaje(parte: u64, total: u64) -> f64 {
    if total == 0 {
        return 0.0;
    }
    (parte as f64 / total as f64 * 100.0).clamp(0.0, 100.0)
}

/// Frecuencia de CPU a partir de MHz: `3,60 GHz` o `800 MHz`.
pub fn frecuencia_mhz(mhz: u64) -> String {
    if mhz >= 1000 {
        format!("{} GHz", decimal(mhz as f64 / 1000.0, 2))
    } else {
        format!("{mhz} MHz")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bytes_por_debajo_de_un_kb() {
        assert_eq!(bytes(0), "0 B");
        assert_eq!(bytes(1023), "1023 B");
    }

    #[test]
    fn bytes_con_unidades_y_coma_decimal() {
        assert_eq!(bytes(1024), "1,0 KB");
        assert_eq!(bytes(1536), "1,5 KB");
        assert_eq!(bytes(5 * 1024 * 1024), "5,0 MB");
        assert_eq!(bytes(16 * 1024 * 1024 * 1024), "16,0 GB");
        assert_eq!(bytes(465 * 1024 * 1024 * 1024), "465 GB");
        assert_eq!(bytes(2 * 1024u64.pow(4)), "2,0 TB");
    }

    #[test]
    fn bytes_no_desborda_con_el_maximo() {
        assert!(bytes(u64::MAX).ends_with("PB"));
    }

    #[test]
    fn velocidad_normal_y_valores_raros() {
        assert_eq!(velocidad(2048.0), "2,0 KB/s");
        assert_eq!(velocidad(0.0), "0 B/s");
        assert_eq!(velocidad(-5.0), "0 B/s");
        assert_eq!(velocidad(f64::NAN), "0 B/s");
    }

    #[test]
    fn duracion_usa_dos_unidades() {
        assert_eq!(duracion(0), "0 s");
        assert_eq!(duracion(59), "59 s");
        assert_eq!(duracion(65), "1 min 5 s");
        assert_eq!(duracion(3_600), "1 h 0 min");
        assert_eq!(duracion(4 * 3_600 + 12 * 60 + 7), "4 h 12 min");
        assert_eq!(duracion(3 * 86_400 + 4 * 3_600 + 99), "3 d 4 h");
    }

    #[test]
    fn porcentaje_acotado() {
        assert_eq!(porcentaje(50, 200), 25.0);
        assert_eq!(porcentaje(1, 0), 0.0);
        assert_eq!(porcentaje(300, 200), 100.0);
    }

    #[test]
    fn decimal_con_coma() {
        assert_eq!(decimal(6.64, 1), "6,6");
        assert_eq!(decimal(0.0, 1), "0,0");
        assert_eq!(decimal(12.0, 0), "12");
    }

    #[test]
    fn frecuencia() {
        assert_eq!(frecuencia_mhz(3600), "3,60 GHz");
        assert_eq!(frecuencia_mhz(800), "800 MHz");
    }
}
