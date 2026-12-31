//! Icono de bandeja: una bateria de color con el porcentaje oscuro adentro.
//! Blanco arriba de 50%, naranja hasta 50%, rojo hasta 30%. Sin datos: bateria roja llena.

/// Digitos de 3x5 pixeles (un bit por pixel, de arriba hacia abajo).
const DIGITS: [[u8; 5]; 10] = [
    [0b111, 0b101, 0b101, 0b101, 0b111],
    [0b010, 0b110, 0b010, 0b010, 0b111],
    [0b111, 0b001, 0b111, 0b100, 0b111],
    [0b111, 0b001, 0b111, 0b001, 0b111],
    [0b101, 0b101, 0b111, 0b001, 0b001],
    [0b111, 0b100, 0b111, 0b001, 0b111],
    [0b111, 0b100, 0b111, 0b101, 0b111],
    [0b111, 0b001, 0b010, 0b010, 0b010],
    [0b111, 0b101, 0b111, 0b101, 0b111],
    [0b111, 0b101, 0b111, 0b001, 0b111],
];

const SIZE: u32 = 32;
/// Escala de los digitos: 3x para 1-2 cifras (lo habitual) y 2x para "100",
/// que necesita mas ancho para entrar en la bateria.
const BIG_SCALE: u32 = 3;
const SMALL_SCALE: u32 = 2;
const WHITE: [u8; 4] = [242, 242, 246, 255];
const ORANGE: [u8; 4] = [255, 165, 40, 255];
const RED: [u8; 4] = [255, 84, 84, 255];
/// Tinta de los digitos: casi negra, contrasta sobre los tres colores.
const INK: [u8; 4] = [16, 16, 20, 255];

pub fn battery_icon(percent: Option<u8>) -> tray_icon::Icon {
    to_icon(render(percent))
}

fn render(percent: Option<u8>) -> Vec<u8> {
    let mut rgba = vec![0u8; (SIZE * SIZE * 4) as usize];
    let Some(percent) = percent else {
        battery(&mut rgba, RED);
        return rgba;
    };
    let color = if percent <= 30 {
        RED
    } else if percent <= 50 {
        ORANGE
    } else {
        WHITE
    };
    battery(&mut rgba, color);

    let text = percent.min(100).to_string();
    let digits: Vec<u8> = text.bytes().map(|b| b - b'0').collect();
    let scale = if digits.len() >= 3 { SMALL_SCALE } else { BIG_SCALE };
    let glyph_w = 3 * scale;
    let glyph_h = 5 * scale;
    let gap = scale;
    let total = digits.len() as u32 * glyph_w + (digits.len() as u32 - 1) * gap;
    let start_x = 15 - total / 2;
    let start_y = 16 - glyph_h / 2;
    for (index, digit) in digits.iter().enumerate() {
        let origin_x = start_x + index as u32 * (glyph_w + gap);
        for (row, bits) in DIGITS[*digit as usize].iter().enumerate() {
            for col in 0..3u32 {
                if bits & (0b100 >> col) != 0 {
                    for dy in 0..scale {
                        for dx in 0..scale {
                            put(&mut rgba, origin_x + col * scale + dx, start_y + row as u32 * scale + dy, INK);
                        }
                    }
                }
            }
        }
    }
    rgba
}

/// Cuerpo de la bateria (horizontal) con su borne a la derecha, en un solo color.
/// Ocupa 28x26 px del lienzo de 32, un poco mas grande que antes para que los
/// digitos entren a escala 3x y se lean mejor en la bandeja.
fn battery(rgba: &mut [u8], color: [u8; 4]) {
    rounded_rect(rgba, 1, 3, 28, 26, 6, color);
    rounded_rect(rgba, 28, 9, 4, 14, 2, color);
}

fn rounded_rect(rgba: &mut [u8], x: u32, y: u32, w: u32, h: u32, radius: u32, color: [u8; 4]) {
    for iy in 0..h {
        for ix in 0..w {
            let dx = if ix < radius { radius - ix } else if ix > w - radius { ix - (w - radius) } else { 0 };
            let dy = if iy < radius { radius - iy } else if iy > h - radius { iy - (h - radius) } else { 0 };
            if dx * dx + dy * dy <= radius * radius {
                put(rgba, x + ix, y + iy, color);
            }
        }
    }
}

fn put(rgba: &mut [u8], x: u32, y: u32, color: [u8; 4]) {
    if x >= SIZE || y >= SIZE {
        return;
    }
    let index = ((y * SIZE + x) * 4) as usize;
    rgba[index..index + 4].copy_from_slice(&color);
}

fn to_icon(rgba: Vec<u8>) -> tray_icon::Icon {
    tray_icon::Icon::from_rgba(rgba, SIZE, SIZE).expect("icono valido")
}

/// Escribe una tira con los estados, para revisar el dibujo.
pub fn write_preview(path: &std::path::Path) -> std::io::Result<()> {
    let states = [Some(100u8), Some(50), Some(20), None];
    let scale = 4u32;
    let cell = SIZE * scale;
    let width = cell * states.len() as u32;
    let height = cell;
    let mut pixels = vec![0u8; (width * height * 4) as usize];
    for (index, state) in states.iter().enumerate() {
        let rgba = render(*state);
        for y in 0..SIZE {
            for x in 0..SIZE {
                let src = ((y * SIZE + x) * 4) as usize;
                let color = [rgba[src], rgba[src + 1], rgba[src + 2], rgba[src + 3]];
                for dy in 0..scale {
                    for dx in 0..scale {
                        let px = index as u32 * cell + x * scale + dx;
                        let py = y * scale + dy;
                        let dst = ((py * width + px) * 4) as usize;
                        pixels[dst..dst + 4].copy_from_slice(&color);
                    }
                }
            }
        }
    }
    let row = width * 4;
    let size = 54 + row * height;
    let mut out = Vec::with_capacity(size as usize);
    out.extend_from_slice(b"BM");
    out.extend_from_slice(&size.to_le_bytes());
    out.extend_from_slice(&[0, 0, 0, 0]);
    out.extend_from_slice(&54u32.to_le_bytes());
    out.extend_from_slice(&40u32.to_le_bytes());
    out.extend_from_slice(&(width as i32).to_le_bytes());
    out.extend_from_slice(&(height as i32).to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&32u16.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&(row * height).to_le_bytes());
    out.extend_from_slice(&[0; 16]);
    for y in (0..height).rev() {
        for x in 0..width {
            let src = ((y * width + x) * 4) as usize;
            out.extend_from_slice(&[pixels[src + 2], pixels[src + 1], pixels[src], 255]);
        }
    }
    std::fs::write(path, out)
}
