//! Messages échangés (en clair avant chiffrement).
//!
//! Hôte → client : `MSG_FRAME` | largeur u32 | hauteur u32 | tuiles compressées LZ4.
//! Client → hôte : `ClientMsg`.

pub const MSG_FRAME: u8 = 1;

pub const OS_WINDOWS: u8 = 0;
pub const OS_MACOS: u8 = 1;
pub const OS_OTHER: u8 = 2;

pub fn local_os() -> u8 {
    if cfg!(target_os = "windows") {
        OS_WINDOWS
    } else if cfg!(target_os = "macos") {
        OS_MACOS
    } else {
        OS_OTHER
    }
}

pub const MOD_SHIFT: u8 = 1;
pub const MOD_CTRL: u8 = 2;
pub const MOD_ALT: u8 = 4;
pub const MOD_META: u8 = 8; // Cmd (macOS) / touche Windows

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Special {
    Enter,
    Backspace,
    Tab,
    Escape,
    Delete,
    Home,
    End,
    PageUp,
    PageDown,
    Left,
    Right,
    Up,
    Down,
    Space,
    F(u8),
}

impl Special {
    pub fn code(self) -> u32 {
        use Special::*;
        match self {
            Enter => 1,
            Backspace => 2,
            Tab => 3,
            Escape => 4,
            Delete => 5,
            Home => 6,
            End => 7,
            PageUp => 8,
            PageDown => 9,
            Left => 10,
            Right => 11,
            Up => 12,
            Down => 13,
            Space => 14,
            F(n) => 100 + n as u32,
        }
    }

    pub fn from_code(c: u32) -> Option<Self> {
        use Special::*;
        Some(match c {
            1 => Enter,
            2 => Backspace,
            3 => Tab,
            4 => Escape,
            5 => Delete,
            6 => Home,
            7 => End,
            8 => PageUp,
            9 => PageDown,
            10 => Left,
            11 => Right,
            12 => Up,
            13 => Down,
            14 => Space,
            101..=112 => F((c - 100) as u8),
            _ => return None,
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyRef {
    Special(Special),
    Char(char),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ClientMsg {
    MouseMove { x: u32, y: u32 },
    /// 0 = gauche, 1 = droit, 2 = milieu
    MouseButton { button: u8, down: bool },
    /// Lignes ; positif = vers le bas
    Scroll { dy: i32 },
    /// Texte saisi (respecte la disposition du clavier du client)
    Text(String),
    /// Raccourci : modificateurs maintenus + une touche
    Combo { mods: u8, key: KeyRef },
}

fn rd_u32(b: &[u8], pos: &mut usize) -> Result<u32, String> {
    let s = b.get(*pos..*pos + 4).ok_or("message tronqué")?;
    *pos += 4;
    Ok(u32::from_le_bytes(s.try_into().unwrap()))
}

fn rd_u8(b: &[u8], pos: &mut usize) -> Result<u8, String> {
    let v = *b.get(*pos).ok_or("message tronqué")?;
    *pos += 1;
    Ok(v)
}

impl ClientMsg {
    pub fn encode(&self) -> Vec<u8> {
        let mut o = Vec::with_capacity(16);
        match self {
            ClientMsg::MouseMove { x, y } => {
                o.push(10);
                o.extend_from_slice(&x.to_le_bytes());
                o.extend_from_slice(&y.to_le_bytes());
            }
            ClientMsg::MouseButton { button, down } => {
                o.extend_from_slice(&[11, *button, *down as u8]);
            }
            ClientMsg::Scroll { dy } => {
                o.push(12);
                o.extend_from_slice(&dy.to_le_bytes());
            }
            ClientMsg::Text(s) => {
                o.push(13);
                o.extend_from_slice(s.as_bytes());
            }
            ClientMsg::Combo { mods, key } => {
                o.extend_from_slice(&[14, *mods]);
                let (tag, v) = match key {
                    KeyRef::Special(s) => (0u8, s.code()),
                    KeyRef::Char(c) => (1u8, *c as u32),
                };
                o.push(tag);
                o.extend_from_slice(&v.to_le_bytes());
            }
        }
        o
    }

    pub fn decode(b: &[u8]) -> Result<Self, String> {
        let mut p = 0;
        let kind = rd_u8(b, &mut p)?;
        Ok(match kind {
            10 => ClientMsg::MouseMove { x: rd_u32(b, &mut p)?, y: rd_u32(b, &mut p)? },
            11 => ClientMsg::MouseButton { button: rd_u8(b, &mut p)?, down: rd_u8(b, &mut p)? != 0 },
            12 => ClientMsg::Scroll { dy: rd_u32(b, &mut p)? as i32 },
            13 => ClientMsg::Text(String::from_utf8(b[1..].to_vec()).map_err(|_| "texte invalide")?),
            14 => {
                let mods = rd_u8(b, &mut p)?;
                let tag = rd_u8(b, &mut p)?;
                let v = rd_u32(b, &mut p)?;
                let key = match tag {
                    0 => KeyRef::Special(Special::from_code(v).ok_or("touche inconnue")?),
                    1 => KeyRef::Char(char::from_u32(v).ok_or("caractère invalide")?),
                    _ => return Err("touche invalide".into()),
                };
                ClientMsg::Combo { mods, key }
            }
            _ => return Err(format!("type de message inconnu : {kind}")),
        })
    }
}
