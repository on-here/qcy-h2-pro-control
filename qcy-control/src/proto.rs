//! Protocolo RCSP (JieLi) del QCY H2 Pro: frames, atributos y EQ nativo.

pub const QCY_COMPANY_ID: u16 = 0x521C;

pub const CHAR_WRITE: u128 = 0x0000_0001_0000_1000_8000_00805f9b34fb;
pub const CHAR_NOTIFY: u128 = 0x0000_0002_0000_1000_8000_00805f9b34fb;

pub const OP_GET_SYS: u8 = 0x07;
pub const OP_SET_SYS: u8 = 0x08;
pub const OP_HANDSHAKE: u8 = 0x0B;
pub const OP_SET_ADV: u8 = 0xC0;
pub const OP_GET_ADV: u8 = 0xC1;
pub const OP_CUSTOM: u8 = 0xFF;

pub const ATTR_BATTERY: u8 = 0;
pub const ATTR_NAME: u8 = 1;
pub const ATTR_WORK_MODE: u8 = 5;
pub const ATTR_BALANCE: u8 = 12;

pub const WORK_MODE_GAME: u8 = 0x02;
pub const WORK_MODE_NORMAL: u8 = 0x01;

pub const ITEM_POWER_OFF: u8 = 0x14;

pub const SYS_FUNCTION_PUBLIC: u8 = 0xFF;
pub const SYS_ATTR_EQ: u8 = 0x04;

pub const EQ_MIN: i8 = -12;
pub const EQ_MAX: i8 = 12;

pub const EQ_LABELS: [&str; 10] = ["31", "62", "125", "250", "500", "1k", "2k", "4k", "8k", "16k"];
/// Presets oficiales del auricular: nombre, tipo y curva que devuelve al pedirla.
pub const EQ_PRESETS: [(&str, u8, [i8; 10]); 5] = [
    ("Default", 0x01, [5, -3, 1, 1, 1, 0, 0, 1, 0, 0]),
    ("Pop", 0x02, [-6, 5, -3, -2, 5, 4, -4, -3, 6, 4]),
    ("Bass", 0x03, [8, 7, 5, 4, 0, 0, 0, 0, 0, 0]),
    ("Rock", 0x04, [7, 6, 2, 1, -3, -4, 2, 1, 4, 5]),
    ("Soft", 0x05, [5, -5, -4, -4, 3, 2, 4, 4, 0, 0]),
];
pub const EQ_CUSTOM: u8 = 0xFF;
/// El tipo 7 del auricular (la app oficial lo llama "New") es el Bass mode de voz.
pub const EQ_BASS_KIND: u8 = 0x07;
pub const EQ_BASS_CURVE: [i8; 10] = [8, 8, 8, 8, -4, 5, 1, 0, 0, 0];

/// Curva de un preset oficial por su tipo.
pub fn eq_curve(kind: u8) -> Option<[i8; 10]> {
    if kind == EQ_BASS_KIND {
        return Some(EQ_BASS_CURVE);
    }
    EQ_PRESETS.iter().find(|(_, id, _)| *id == kind).map(|(_, _, curve)| *curve)
}

/// Nombre legible del preset actual.
pub fn eq_kind_name(kind: u8) -> String {
    if kind == EQ_CUSTOM {
        return "Custom".into();
    }
    if kind == EQ_BASS_KIND {
        return "Bass mode".into();
    }
    EQ_PRESETS
        .iter()
        .find(|(_, id, _)| *id == kind)
        .map(|(name, _, _)| (*name).to_string())
        .unwrap_or_else(|| "Custom".into())
}

const HEADER: [u8; 3] = [0xFE, 0xDC, 0xBA];
const FOOTER: u8 = 0xEF;

#[derive(Debug, Clone)]
pub struct Frame {
    pub op: u8,
    pub is_command: bool,
    pub sn: u8,
    pub status: Option<u8>,
    pub params: Vec<u8>,
}

/// Arma un frame de comando que pide respuesta.
pub fn command(op: u8, sn: u8, params: &[u8]) -> Vec<u8> {
    let mut body = Vec::with_capacity(params.len() + 1);
    body.push(sn);
    body.extend_from_slice(params);
    let len = body.len() as u16;
    let mut out = Vec::with_capacity(body.len() + 8);
    out.extend_from_slice(&HEADER);
    out.push(0xC0);
    out.push(op);
    out.push((len >> 8) as u8);
    out.push((len & 0xFF) as u8);
    out.extend_from_slice(&body);
    out.push(FOOTER);
    out
}

/// Junta los avisos BLE y devuelve los frames completos.
#[derive(Default)]
pub struct Parser {
    buf: Vec<u8>,
}

impl Parser {
    pub fn push(&mut self, data: &[u8]) -> Vec<Frame> {
        self.buf.extend_from_slice(data);
        let mut out = Vec::new();
        loop {
            let Some(start) = self.buf.windows(3).position(|w| w == HEADER) else {
                if self.buf.len() > 4096 {
                    self.buf.clear();
                }
                break;
            };
            if start > 0 {
                self.buf.drain(..start);
            }
            if self.buf.len() < 8 {
                break;
            }
            let len = ((self.buf[5] as usize) << 8) | self.buf[6] as usize;
            let total = 7 + len + 1;
            if self.buf.len() < total {
                break;
            }
            if self.buf[total - 1] != FOOTER {
                self.buf.remove(0);
                continue;
            }
            let raw: Vec<u8> = self.buf.drain(..total).collect();
            let is_command = raw[3] & 0x80 != 0;
            let op = raw[4];
            if is_command {
                out.push(Frame { op, is_command, sn: raw[7], status: None, params: raw[8..total - 1].to_vec() });
            } else {
                out.push(Frame {
                    op,
                    is_command,
                    sn: raw[8],
                    status: Some(raw[7]),
                    params: raw[9..total - 1].to_vec(),
                });
            }
        }
        out
    }
}

pub fn parse_ltv(data: &[u8]) -> Vec<(u8, Vec<u8>)> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < data.len() {
        let size = data[i] as usize;
        if size < 1 || i + 1 + size > data.len() {
            break;
        }
        out.push((data[i + 1], data[i + 2..i + 1 + size].to_vec()));
        i += 1 + size;
    }
    out
}

// ---- EQ -------------------------------------------------------------------

/// Pedido de lectura del EQ: funcion publica y todos los atributos.
pub fn eq_read_params() -> Vec<u8> {
    let mut params = vec![SYS_FUNCTION_PUBLIC];
    params.extend_from_slice(&0xFFFF_FFFFu32.to_be_bytes());
    params
}

/// Escritura del EQ: tipo de curva y diez ganancias en dB enteros.
pub fn eq_write_params(gains: &[i8; 10], kind: u8) -> Vec<u8> {
    let mut params = vec![SYS_FUNCTION_PUBLIC, 11, SYS_ATTR_EQ, kind];
    params.extend(gains.iter().map(|g| (*g).clamp(EQ_MIN, EQ_MAX) as u8));
    params
}

/// Lee la respuesta del info del sistema y devuelve (ganancias, tipo).
pub fn eq_from_sys(params: &[u8]) -> Option<([i8; 10], u8)> {
    let body = params.get(1..)?;
    for (kind, value) in parse_ltv(body) {
        if kind == SYS_ATTR_EQ && value.len() >= 11 {
            let mut gains = [0i8; 10];
            for (i, gain) in gains.iter_mut().enumerate() {
                *gain = value[1 + i] as i8;
            }
            return Some((gains, value[0]));
        }
    }
    None
}

// ---- otros comandos -------------------------------------------------------

/// Apagado por tiempo en 0 minutos: apaga el auricular.
pub fn power_off_params() -> Vec<u8> {
    vec![ITEM_POWER_OFF, 0x04, 0x00, 0x00, 0x00, 0x00]
}

/// Balance: es un atributo de anuncio (12), igual que el work mode.
pub fn balance_params(value: u8) -> Vec<u8> {
    vec![0x02, ATTR_BALANCE, value.min(100)]
}

pub fn game_mode_params(on: bool) -> Vec<u8> {
    vec![0x02, ATTR_WORK_MODE, if on { WORK_MODE_GAME } else { WORK_MODE_NORMAL }]
}

/// Modelo y bateria del anuncio.
pub fn advert_info(manufacturer: &[u8]) -> (Option<u16>, Option<u8>) {
    let vendor = if manufacturer.len() >= 2 {
        Some(u16::from_be_bytes([manufacturer[0], manufacturer[1]]))
    } else {
        None
    };
    let battery = manufacturer.get(5).map(|v| v & 0x7F).filter(|v| *v > 0 && *v <= 100);
    (vendor, battery)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn comando_arma_el_frame_esperado() {
        let raw = command(OP_GET_ADV, 1, &[0x00, 0x00, 0x00, 0xFF]);
        assert_eq!(raw, vec![0xFE, 0xDC, 0xBA, 0xC0, 0xC1, 0x00, 0x05, 0x01, 0x00, 0x00, 0x00, 0xFF, 0xEF]);
    }

    #[test]
    fn parser_lee_respuesta_con_ltv() {
        let raw = [0xFE, 0xDC, 0xBA, 0x00, 0xC1, 0x00, 0x05, 0x00, 0x01, 0x02, 0x05, 0x02, 0xEF];
        let mut parser = Parser::default();
        let frames = parser.push(&raw);
        assert_eq!(frames.len(), 1);
        assert_eq!(frames[0].op, OP_GET_ADV);
        assert_eq!(frames[0].status, Some(0));
        assert_eq!(frames[0].sn, 1);
        assert_eq!(parse_ltv(&frames[0].params), vec![(5u8, vec![0x02u8])]);
    }

    #[test]
    fn parser_junta_trozos_y_separa_dos_frames() {
        let uno = [0xFE, 0xDC, 0xBA, 0x00, 0xC1, 0x00, 0x05, 0x00, 0x01, 0x02, 0x05, 0x02, 0xEF];
        let dos = [0xFE, 0xDC, 0xBA, 0xC0, 0xC1, 0x00, 0x05, 0x01, 0x00, 0x00, 0x00, 0xFF, 0xEF];
        let mut parser = Parser::default();
        assert!(parser.push(&uno[..3]).is_empty());
        assert_eq!(parser.push(&uno[3..]).len(), 1);
        assert_eq!(parser.push(&[uno, dos].concat()).len(), 2);
    }

    #[test]
    fn eq_escritura_y_lectura() {
        let gains: [i8; 10] = [3, 2, 1, 0, -1, 0, 0, 1, 2, 1];
        let params = eq_write_params(&gains, 0xFF);
        assert_eq!(&params[..4], &[SYS_FUNCTION_PUBLIC, 11, SYS_ATTR_EQ, 0xFF]);
        assert_eq!(params.len(), 14);

        // Respuesta real del auricular: funcion + LTV del atributo 4.
        let mut respuesta = vec![SYS_FUNCTION_PUBLIC, 0x0C, SYS_ATTR_EQ, 0xFF];
        respuesta.extend(gains.iter().map(|g| *g as u8));
        assert_eq!(eq_from_sys(&respuesta), Some((gains, 0xFF)));
    }

    #[test]
    fn eq_recorta_al_maximo() {
        let params = eq_write_params(&[24; 10], 0xFF);
        assert_eq!(&params[4..], &[12u8; 10]);
        let params = eq_write_params(&[-40; 10], 0xFF);
        assert_eq!(&params[4..], &[0xF4u8; 10]);
    }

    #[test]
    fn game_mode_balance_y_apagado() {
        assert_eq!(game_mode_params(true), vec![0x02, 0x05, 0x02]);
        assert_eq!(game_mode_params(false), vec![0x02, 0x05, 0x01]);
        assert_eq!(balance_params(30), vec![0x02, 0x0C, 0x1E]);
        assert_eq!(balance_params(150), vec![0x02, 0x0C, 0x64]);
        assert_eq!(power_off_params(), vec![0x14, 0x04, 0x00, 0x00, 0x00, 0x00]);
    }

    #[test]
    fn classic_ya_no_existe() {
        assert!(eq_curve(0x06).is_none());
        assert!(EQ_PRESETS.iter().all(|(name, _, _)| *name != "Classic"));
        assert_eq!(eq_kind_name(0x06), "Custom");
    }

    #[test]
    fn anuncio_da_bateria() {
        let mut m = vec![0x41, 0x72];
        m.extend_from_slice(&[0x00, 0x00, 0x00, 0x64, 0x00, 0x00]);
        assert_eq!(advert_info(&m), (Some(0x4172), Some(100)));
    }
}
