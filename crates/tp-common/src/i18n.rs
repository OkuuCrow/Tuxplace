//! Translations. Strings go through `tr`, and gettext `.mo` files hold the translations.

use std::collections::HashMap;
use std::env;
use std::fs;
use std::sync::OnceLock;

use crate::paths;

/// The user's languages, best first, like `["de_DE", "de"]`.
pub fn languages() -> &'static [String] {
    static LANGUAGES: OnceLock<Vec<String>> = OnceLock::new();
    LANGUAGES.get_or_init(|| {
        let list = ["LANGUAGE", "LC_ALL", "LC_MESSAGES", "LANG"]
            .iter()
            .find_map(|name| env::var(name).ok().filter(|value| !value.is_empty()))
            .unwrap_or_default();
        let mut out = Vec::new();
        for name in list.split(':') {
            let name = name.split(['.', '@']).next().unwrap_or_default();
            if name.is_empty() || name == "C" || name == "POSIX" {
                continue;
            }
            out.push(name.to_owned());
            if let Some((language, _)) = name.split_once('_') {
                out.push(language.to_owned());
            }
        }
        out
    })
}

fn catalog() -> &'static HashMap<String, String> {
    static CATALOG: OnceLock<HashMap<String, String>> = OnceLock::new();
    CATALOG.get_or_init(|| {
        languages()
            .iter()
            .take_while(|lang| !lang.starts_with("en"))
            .flat_map(|lang| {
                paths::xdg_data_dirs().into_iter().map(move |dir| {
                    dir.join("locale")
                        .join(lang)
                        .join("LC_MESSAGES/tuxplace.mo")
                })
            })
            .find_map(|path| parse_mo(&fs::read(path).ok()?))
            .unwrap_or_default()
    })
}

/// Translates a string, or gives it back unchanged when there's no translation.
pub fn tr(text: &str) -> String {
    catalog()
        .get(text)
        .cloned()
        .unwrap_or_else(|| text.to_owned())
}

/// Reads gettext's binary format: a header, then two tables of (length, position) pairs.
fn parse_mo(data: &[u8]) -> Option<HashMap<String, String>> {
    let big_endian = match data.get(..4)? {
        [0xde, 0x12, 0x04, 0x95] => false,
        [0x95, 0x04, 0x12, 0xde] => true,
        _ => return None,
    };
    let number = |at: usize| -> Option<usize> {
        let bytes = data.get(at..at.checked_add(4)?)?.try_into().ok()?;
        Some(if big_endian {
            u32::from_be_bytes(bytes)
        } else {
            u32::from_le_bytes(bytes)
        } as usize)
    };
    let text = |table: usize, index: usize| -> Option<String> {
        let entry = table.checked_add(index.checked_mul(8)?)?;
        let (length, start) = (number(entry)?, number(entry + 4)?);
        let bytes = data.get(start..start.checked_add(length)?)?;
        String::from_utf8(bytes.to_vec()).ok()
    };
    let (count, originals, translations) = (number(8)?, number(12)?, number(16)?);
    let mut map = HashMap::new();
    for index in 0..count {
        let (from, to) = (text(originals, index)?, text(translations, index)?);
        if !from.is_empty() && !to.is_empty() {
            map.insert(from, to);
        }
    }
    Some(map)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_a_mo_file() {
        let mut data = Vec::new();
        for n in [0x9504_12de_u32, 0, 1, 28, 36, 0, 0] {
            data.extend(n.to_le_bytes());
        }
        for n in [5_u32, 44, 5, 50] {
            data.extend(n.to_le_bytes());
        }
        data.extend(b"Close\0Zumbi\0");
        assert_eq!(parse_mo(&data).unwrap()["Close"], "Zumbi");
        for end in 0..data.len() - 1 {
            // A cut-off file must never crash.
            let _ = parse_mo(&data[..end]);
        }
    }
}
