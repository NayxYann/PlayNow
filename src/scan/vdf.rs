//! Petit lecteur du format texte KeyValues (VDF) de Valve : libraryfolders.vdf, appmanifest_*.acf.

#[derive(Debug, Clone)]
pub enum Vdf {
    Str(String),
    Obj(Vec<(String, Vdf)>),
}

impl Vdf {
    /// Valeur d'une clé (insensible à la casse).
    pub fn get(&self, key: &str) -> Option<&Vdf> {
        match self {
            Vdf::Obj(items) => items
                .iter()
                .find(|(k, _)| k.eq_ignore_ascii_case(key))
                .map(|(_, v)| v),
            Vdf::Str(_) => None,
        }
    }

    pub fn str(&self, key: &str) -> Option<&str> {
        match self.get(key)? {
            Vdf::Str(s) => Some(s.as_str()),
            Vdf::Obj(_) => None,
        }
    }

    pub fn entries(&self) -> &[(String, Vdf)] {
        match self {
            Vdf::Obj(items) => items,
            Vdf::Str(_) => &[],
        }
    }
}

enum Tok {
    Str(String),
    Open,
    Close,
}

fn tokenize(text: &str) -> Vec<Tok> {
    let mut out = Vec::new();
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '{' => out.push(Tok::Open),
            '}' => out.push(Tok::Close),
            '"' => {
                let mut s = String::new();
                while let Some(c) = chars.next() {
                    match c {
                        '\\' => match chars.next() {
                            Some('n') => s.push('\n'),
                            Some('t') => s.push('\t'),
                            Some(other) => s.push(other),
                            None => break,
                        },
                        '"' => break,
                        _ => s.push(c),
                    }
                }
                out.push(Tok::Str(s));
            }
            '/' if chars.peek() == Some(&'/') => {
                // Commentaire jusqu'à la fin de la ligne.
                for c in chars.by_ref() {
                    if c == '\n' {
                        break;
                    }
                }
            }
            c if c.is_whitespace() => {}
            c => {
                // Jeton sans guillemets.
                let mut s = String::from(c);
                while let Some(&n) = chars.peek() {
                    if n.is_whitespace() || n == '{' || n == '}' || n == '"' {
                        break;
                    }
                    s.push(n);
                    chars.next();
                }
                out.push(Tok::Str(s));
            }
        }
    }
    out
}

fn parse_obj(toks: &[Tok], pos: &mut usize) -> Vec<(String, Vdf)> {
    let mut items = Vec::new();
    while *pos < toks.len() {
        match &toks[*pos] {
            Tok::Close => {
                *pos += 1;
                break;
            }
            Tok::Open => {
                // Accolade orpheline : on l'ignore.
                *pos += 1;
            }
            Tok::Str(key) => {
                let key = key.clone();
                *pos += 1;
                match toks.get(*pos) {
                    Some(Tok::Str(v)) => {
                        items.push((key, Vdf::Str(v.clone())));
                        *pos += 1;
                    }
                    Some(Tok::Open) => {
                        *pos += 1;
                        items.push((key, Vdf::Obj(parse_obj(toks, pos))));
                    }
                    _ => {}
                }
            }
        }
    }
    items
}

pub fn parse(text: &str) -> Vdf {
    let toks = tokenize(text);
    let mut pos = 0;
    Vdf::Obj(parse_obj(&toks, &mut pos))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_manifest() {
        let txt = r#"
"AppState"
{
	"appid"		"570"
	"name"		"Dota 2"
	"installdir"		"dota 2 beta"
	"StateFlags"		"4"
	"UserConfig" { "language" "french" }
}"#;
        let v = parse(txt);
        let app = v.get("appstate").unwrap();
        assert_eq!(app.str("appid"), Some("570"));
        assert_eq!(app.str("installdir"), Some("dota 2 beta"));
        assert_eq!(
            app.get("UserConfig").unwrap().str("language"),
            Some("french")
        );
    }

    #[test]
    fn parse_windows_paths() {
        let txt = r#""libraryfolders" { "0" { "path" "C:\\Program Files (x86)\\Steam" } }"#;
        let v = parse(txt);
        let p = v
            .get("libraryfolders")
            .unwrap()
            .get("0")
            .unwrap()
            .str("path");
        assert_eq!(p, Some(r"C:\Program Files (x86)\Steam"));
    }
}
