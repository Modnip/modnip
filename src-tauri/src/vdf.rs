//! Minimal parser for Valve KeyValues (.vdf / .acf) files.

use std::collections::BTreeMap;

#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    Str(String),
    Map(BTreeMap<String, Value>),
}

impl Value {
    /// Like `get`, ignoring case: Steam writes "apps" in some files and "Apps" in others.
    #[cfg_attr(windows, allow(dead_code))]
    pub fn get_ci(&self, key: &str) -> Option<&Value> {
        self.as_map()?.iter().find(|(k, _)| k.eq_ignore_ascii_case(key)).map(|(_, v)| v)
    }

    pub fn get(&self, key: &str) -> Option<&Value> {
        match self {
            Value::Map(map) => map.get(key),
            Value::Str(_) => None,
        }
    }

    pub fn as_str(&self) -> Option<&str> {
        match self {
            Value::Str(s) => Some(s),
            Value::Map(_) => None,
        }
    }

    pub fn as_map(&self) -> Option<&BTreeMap<String, Value>> {
        match self {
            Value::Map(map) => Some(map),
            Value::Str(_) => None,
        }
    }
}

enum Token {
    Str(String),
    Open,
    Close,
}

fn tokenize(text: &str) -> Vec<Token> {
    let mut tokens = Vec::new();
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '{' => tokens.push(Token::Open),
            '}' => tokens.push(Token::Close),
            '"' => {
                let mut s = String::new();
                while let Some(c) = chars.next() {
                    match c {
                        '\\' => match chars.next() {
                            Some('\\') => s.push('\\'),
                            Some('"') => s.push('"'),
                            Some(other) => {
                                s.push('\\');
                                s.push(other);
                            }
                            None => break,
                        },
                        '"' => break,
                        other => s.push(other),
                    }
                }
                tokens.push(Token::Str(s));
            }
            _ => {}
        }
    }
    tokens
}

/// Parse KeyValues text into nested maps. Values are strings.
pub fn parse(text: &str) -> Value {
    let mut stack: Vec<(Option<String>, BTreeMap<String, Value>)> = vec![(None, BTreeMap::new())];
    let mut pending: Option<String> = None;
    for token in tokenize(text) {
        match token {
            Token::Open => {
                stack.push((pending.take(), BTreeMap::new()));
            }
            Token::Close => {
                if stack.len() > 1 {
                    let (key, map) = stack.pop().unwrap();
                    if let Some(key) = key {
                        stack.last_mut().unwrap().1.insert(key, Value::Map(map));
                    }
                }
            }
            Token::Str(s) => match pending.take() {
                None => pending = Some(s),
                Some(key) => {
                    stack.last_mut().unwrap().1.insert(key, Value::Str(s));
                }
            },
        }
    }
    // Close anything left open by a truncated file.
    while stack.len() > 1 {
        let (key, map) = stack.pop().unwrap();
        if let Some(key) = key {
            stack.last_mut().unwrap().1.insert(key, Value::Map(map));
        }
    }
    Value::Map(stack.pop().unwrap().1)
}

#[cfg(test)]
mod tests {
    use super::*;

    pub const LIBRARYFOLDERS: &str = r#"
"libraryfolders"
{
    "0"
    {
        "path"      "C:\\Program Files (x86)\\Steam"
        "apps"
        {
        }
    }
    "1"
    {
        "path"      "D:\\SteamLibrary"
    }
}
"#;

    #[test]
    fn nested_keys_and_values() {
        let data = parse(r#""AppState" { "appid" "413150" "installdir" "Stardew Valley" }"#);
        let state = data.get("AppState").unwrap();
        assert_eq!(state.get("appid").unwrap().as_str(), Some("413150"));
        assert_eq!(state.get("installdir").unwrap().as_str(), Some("Stardew Valley"));
    }

    #[test]
    fn library_folder_paths_are_read() {
        let data = parse(LIBRARYFOLDERS);
        let path = data.get("libraryfolders").unwrap().get("1").unwrap().get("path").unwrap();
        assert_eq!(path.as_str(), Some(r"D:\SteamLibrary"));
    }
}
