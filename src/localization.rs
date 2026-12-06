//! Russian / Kazakh / English strings from `config/strings.json`.

use nanoserde::DeJson;
use std::collections::HashMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lang {
    Ru,
    Kk,
    En,
}

impl Lang {
    pub const ALL: [Lang; 3] = [Lang::Ru, Lang::Kk, Lang::En];

    pub fn code(self) -> &'static str {
        match self {
            Lang::Ru => "ru",
            Lang::Kk => "kk",
            Lang::En => "en",
        }
    }

    pub fn from_code(code: &str) -> Lang {
        match code {
            "kk" | "kz" => Lang::Kk,
            "en" => Lang::En,
            _ => Lang::Ru,
        }
    }

    pub fn next(self) -> Lang {
        match self {
            Lang::Ru => Lang::Kk,
            Lang::Kk => Lang::En,
            Lang::En => Lang::Ru,
        }
    }
}

pub struct Strings {
    tables: HashMap<String, HashMap<String, String>>,
}

pub const DEFAULT_STRINGS: &str = include_str!("../config/strings.json");

impl Strings {
    pub fn parse(src: &str) -> Result<Strings, String> {
        let tables: HashMap<String, HashMap<String, String>> =
            DeJson::deserialize_json(src).map_err(|e| format!("strings.json: {e}"))?;
        Ok(Strings { tables })
    }

    pub fn load_default() -> Strings {
        Strings::parse(DEFAULT_STRINGS).expect("embedded strings.json must parse")
    }

    pub fn get<'a>(&'a self, lang: Lang, key: &'a str) -> &'a str {
        if let Some(s) = self.tables.get(lang.code()).and_then(|t| t.get(key)) {
            return s;
        }
        if let Some(s) = self.tables.get("en").and_then(|t| t.get(key)) {
            return s;
        }
        key
    }

    /// Replace `{NAME}` placeholders.
    pub fn fmt(&self, lang: Lang, key: &str, args: &[(&str, &str)]) -> String {
        let mut s = self.get(lang, key).to_string();
        for (k, v) in args {
            s = s.replace(&format!("{{{k}}}"), v);
        }
        s
    }

    pub fn keys(&self, lang: Lang) -> Vec<String> {
        let mut v: Vec<String> = self
            .tables
            .get(lang.code())
            .map(|t| t.keys().cloned().collect())
            .unwrap_or_default();
        v.sort();
        v
    }

    /// Every character used by any string — used to pre-rasterise font glyphs.
    pub fn charset(&self) -> Vec<char> {
        let mut set: Vec<char> = self
            .tables
            .values()
            .flat_map(|t| t.values())
            .flat_map(|s| s.chars())
            .collect();
        set.extend(
            "0123456789%:/+-×.,!?()[]«»—…ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz "
                .chars(),
        );
        set.sort_unstable();
        set.dedup();
        set
    }
}
