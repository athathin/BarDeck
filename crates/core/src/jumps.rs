//! What the menu of an app offers of its own.

#[derive(Clone, Debug, PartialEq)]
pub struct Group {
    pub name: String,
    pub jumps: Vec<Jump>,
}
#[derive(Clone, Debug, PartialEq)]
pub struct Jump {
    pub title: String,
    pub to: To,
}
#[derive(Clone, Debug, PartialEq)]
pub enum To {
    /// Open it with that app.
    File(String),
    Run {
        path: String,
        args: String,
        dir: String,
    },
    /// A store app and what it is told.
    App(String, String),
}

/// The number Windows files the list of an app under: a CRC of its id in capitals.
pub fn number(id: &str) -> u64 {
    let mut n = u64::MAX;
    for b in id.to_uppercase().encode_utf16().flat_map(u16::to_le_bytes) {
        n ^= b as u64;
        for _ in 0..8 {
            n = if n & 1 == 1 { n >> 1 ^ 0x92C6_4265_D321_39A4 } else { n >> 1 };
        }
    }
    n
}

/// A path as a program gets it on its command line.
pub fn quoted(path: &str) -> String {
    // A backslash before the last quote would take it away.
    let end = if path.ends_with('\\') { "\\" } else { "" };
    format!("\"{path}{end}\"")
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn numbers_as_windows_has_them() {
        assert_eq!(format!("{:x}", number("Microsoft.Windows.Explorer")), "f01b4d95cf55d32a");
        assert_eq!(number("microsoft.windows.EXPLORER"), number("Microsoft.Windows.Explorer"));
    }
    #[test]
    fn paths_keep_their_end() {
        assert_eq!((quoted(r"C:\a b.txt"), quoted(r"D:\")), (r#""C:\a b.txt""#.into(), r#""D:\\""#.into()));
    }
}
