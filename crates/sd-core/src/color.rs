use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::fmt;

/// sRGB の色。保存形式では `#rrggbb` または `#rrggbbaa` の文字列で持つ。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Color {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

impl Color {
    pub const fn rgb(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b, a: 255 }
    }

    /// `#rgb`、`#rrggbb`、`#rrggbbaa` を読む。
    pub fn parse(s: &str) -> Result<Self, String> {
        let hex = s
            .strip_prefix('#')
            .ok_or_else(|| format!("色は # で始めてください: {s:?}"))?;
        if !hex.chars().all(|c| c.is_ascii_hexdigit()) {
            return Err(format!("色に16進数以外の文字があります: {s:?}"));
        }
        let n = |i: usize, len: usize| u8::from_str_radix(&hex[i..i + len], 16).unwrap();
        match hex.len() {
            3 => {
                let d = |i: usize| n(i, 1) * 17;
                Ok(Self::rgb(d(0), d(1), d(2)))
            }
            6 => Ok(Self::rgb(n(0, 2), n(2, 2), n(4, 2))),
            8 => Ok(Self { r: n(0, 2), g: n(2, 2), b: n(4, 2), a: n(6, 2) }),
            _ => Err(format!("色は #rgb、#rrggbb、#rrggbbaa のいずれかで書いてください: {s:?}")),
        }
    }
}

impl fmt::Display for Color {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "#{:02x}{:02x}{:02x}", self.r, self.g, self.b)?;
        if self.a != 255 {
            write!(f, "{:02x}", self.a)?;
        }
        Ok(())
    }
}

impl Serialize for Color {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.collect_str(self)
    }
}

impl<'de> Deserialize<'de> for Color {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let s = String::deserialize(d)?;
        Self::parse(&s).map_err(serde::de::Error::custom)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_all_forms() {
        assert_eq!(Color::parse("#fff").unwrap(), Color::rgb(255, 255, 255));
        assert_eq!(Color::parse("#3B82F6").unwrap(), Color::rgb(0x3b, 0x82, 0xf6));
        assert_eq!(
            Color::parse("#10b98180").unwrap(),
            Color { r: 0x10, g: 0xb9, b: 0x81, a: 0x80 }
        );
    }

    #[test]
    fn rejects_invalid() {
        for bad in ["fff", "#ff", "#ggg", "#12345", "#ｆｆｆ"] {
            assert!(Color::parse(bad).is_err(), "{bad} は不正");
        }
    }

    #[test]
    fn displays_shortest_form() {
        assert_eq!(Color::rgb(0x3b, 0x82, 0xf6).to_string(), "#3b82f6");
        assert_eq!(Color { r: 0, g: 0, b: 0, a: 0x80 }.to_string(), "#00000080");
    }
}
