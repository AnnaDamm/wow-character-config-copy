//! Parser for the subset of Lua that WoW writes into SavedVariables files, plus a
//! merge that copies selected variables / top-level table entries into another file.
//!
//! WoW writes files like:
//!   MyAddonDB = {
//!   ["profile"] = { ... },
//!   [1] = true,
//!   "positional", -- [2]
//!   }
//!   OtherVar = nil
//!
//! Values are kept as raw source text, so nothing is re-encoded (numbers, escapes, …).

use std::collections::{HashMap, HashSet};

#[derive(Debug, Clone)]
pub struct Entry {
    /// Normalized key as written in brackets, e.g. ["profile"] or [1]
    pub key: String,
    /// Human readable key, e.g. profile or 1
    pub label: String,
    /// Raw value text
    pub raw: String,
}

#[derive(Debug, Clone)]
pub struct Var {
    pub name: String,
    pub raw: String,
    /// Top-level entries if the value is a table
    pub entries: Option<Vec<Entry>>,
}

#[derive(Debug, Clone, Default)]
pub struct SvFile {
    pub vars: Vec<Var>,
    pub crlf: bool,
}

impl SvFile {
    pub fn var(&self, name: &str) -> Option<&Var> {
        self.vars.iter().find(|v| v.name == name)
    }
}

struct P<'a> {
    s: &'a str,
    b: &'a [u8],
    i: usize,
}

impl<'a> P<'a> {
    fn err<T>(&self, msg: &str) -> Result<T, String> {
        Err(format!("{msg} (byte {})", self.i))
    }

    fn skip(&mut self) {
        loop {
            while self.i < self.b.len() && self.b[self.i].is_ascii_whitespace() {
                self.i += 1;
            }
            if self.b[self.i..].starts_with(b"--") {
                // Long comment --[[ … ]] / --[==[ … ]==]
                let rest = &self.b[self.i + 2..];
                let eqs = rest.iter().skip(1).take_while(|c| **c == b'=').count();
                if rest.first() == Some(&b'[') && rest.get(1 + eqs) == Some(&b'[') {
                    let close = format!("]{}]", "=".repeat(eqs));
                    let start = self.i + 2 + eqs + 2;
                    match self.s[start..].find(&close) {
                        Some(p) => self.i = start + p + close.len(),
                        None => self.i = self.b.len(),
                    }
                } else {
                    while self.i < self.b.len() && self.b[self.i] != b'\n' {
                        self.i += 1;
                    }
                }
            } else {
                break;
            }
        }
    }

    fn expect(&mut self, c: u8) -> Result<(), String> {
        if self.b.get(self.i) == Some(&c) {
            self.i += 1;
            Ok(())
        } else {
            self.err(&format!("expected '{}'", c as char))
        }
    }

    fn ident(&mut self) -> Option<&'a str> {
        let st = self.i;
        if self.i < self.b.len() && (self.b[self.i].is_ascii_alphabetic() || self.b[self.i] == b'_') {
            self.i += 1;
            while self.i < self.b.len() && (self.b[self.i].is_ascii_alphanumeric() || self.b[self.i] == b'_') {
                self.i += 1;
            }
            Some(&self.s[st..self.i])
        } else {
            None
        }
    }

    fn string(&mut self) -> Result<(), String> {
        let q = self.b[self.i];
        self.i += 1;
        while self.i < self.b.len() {
            match self.b[self.i] {
                b'\\' => self.i += 2,
                c if c == q => {
                    self.i += 1;
                    return Ok(());
                }
                _ => self.i += 1,
            }
        }
        self.err("unterminated string")
    }

    /// Parses one value; returns its entries if it is a table.
    fn value(&mut self) -> Result<Option<Vec<Entry>>, String> {
        match self.b.get(self.i) {
            Some(b'{') => self.table().map(Some),
            Some(b'"') | Some(b'\'') => self.string().map(|_| None),
            Some(_) => {
                let st = self.i;
                while self.i < self.b.len() && (self.b[self.i].is_ascii_alphanumeric() || b".-+_#()".contains(&self.b[self.i])) {
                    self.i += 1;
                }
                if st == self.i { self.err("unexpected character") } else { Ok(None) }
            }
            None => self.err("unexpected end of file"),
        }
    }

    fn table(&mut self) -> Result<Vec<Entry>, String> {
        self.i += 1; // '{'
        let mut out = Vec::new();
        let mut idx = 0usize;
        loop {
            self.skip();
            match self.b.get(self.i) {
                None => return self.err("unterminated table"),
                Some(b'}') => {
                    self.i += 1;
                    return Ok(out);
                }
                Some(b'[') => {
                    self.i += 1;
                    self.skip();
                    let ks = self.i;
                    self.value()?;
                    let key_text = self.s[ks..self.i].trim().to_string();
                    self.skip();
                    self.expect(b']')?;
                    self.skip();
                    self.expect(b'=')?;
                    self.skip();
                    let vs = self.i;
                    self.value()?;
                    let raw = self.s[vs..self.i].to_string();
                    let key = format!("[{}]", normalize_key(&key_text));
                    // Lua: positional entries win over an explicit key with the same index.
                    if !out.iter().any(|e: &Entry| e.key == key) {
                        out.push(Entry { key, label: unquote(&key_text), raw });
                    }
                }
                Some(_) => {
                    let save = self.i;
                    let mut named = None;
                    if let Some(id) = self.ident() {
                        self.skip();
                        if self.b.get(self.i) == Some(&b'=') && self.b.get(self.i + 1) != Some(&b'=') {
                            self.i += 1;
                            self.skip();
                            named = Some(id.to_string());
                        } else {
                            self.i = save;
                        }
                    }
                    let vs = self.i;
                    self.value()?;
                    let raw = self.s[vs..self.i].to_string();
                    match named {
                        Some(id) => out.push(Entry { key: format!("[\"{id}\"]"), label: id, raw }),
                        None => {
                            idx += 1;
                            let key = format!("[{idx}]");
                            out.retain(|e| e.key != key);
                            out.push(Entry { key, label: idx.to_string(), raw });
                        }
                    }
                }
            }
            self.skip();
            if matches!(self.b.get(self.i), Some(b',') | Some(b';')) {
                self.i += 1;
            }
        }
    }
}

/// 'abc' -> "abc" (when that needs no re-escaping), so keys match the way WoW writes them.
fn normalize_key(k: &str) -> String {
    let b = k.as_bytes();
    if b.len() >= 2 && b[0] == b'\'' && b[b.len() - 1] == b'\'' {
        let inner = &k[1..k.len() - 1];
        if !inner.contains('\\') && !inner.contains('"') {
            return format!("\"{inner}\"");
        }
    }
    k.to_string()
}

fn unquote(k: &str) -> String {
    let b = k.as_bytes();
    if b.len() >= 2 && (b[0] == b'"' || b[0] == b'\'') && b[b.len() - 1] == b[0] {
        k[1..k.len() - 1].to_string()
    } else {
        k.to_string()
    }
}

pub fn parse(s: &str) -> Result<SvFile, String> {
    let s = s.strip_prefix('\u{feff}').unwrap_or(s);
    let mut p = P { s, b: s.as_bytes(), i: 0 };
    let mut vars = Vec::new();
    loop {
        p.skip();
        if p.i >= p.b.len() {
            break;
        }
        let Some(name) = p.ident() else { return p.err("expected variable name") };
        let name = name.to_string();
        p.skip();
        p.expect(b'=')?;
        p.skip();
        let vs = p.i;
        let entries = p.value()?;
        vars.push(Var { name, raw: s[vs..p.i].to_string(), entries });
    }
    Ok(SvFile { vars, crlf: s.contains("\r\n") })
}

/// What to take from the source for one variable.
#[derive(Debug, Clone)]
pub enum VarSel {
    /// Replace the whole variable
    Full,
    /// Replace/add only these top-level keys (normalized, e.g. ["profile"])
    Keys(HashSet<String>),
    /// Merge mode for a fully selected variable: replace/add all of the source's
    /// top-level keys but keep keys that only the target has (non-tables: replace).
    AllKeys,
}

fn merge_table(src: &Var, tgt: Option<&Var>, keys: &HashSet<String>, nl: &str) -> String {
    let mut lines: Vec<(String, String)> = tgt
        .and_then(|t| t.entries.clone())
        .unwrap_or_default()
        .into_iter()
        .map(|e| (e.key, e.raw))
        .collect();
    for e in src.entries.iter().flatten().filter(|e| keys.contains(&e.key)) {
        match lines.iter_mut().find(|l| l.0 == e.key) {
            Some(l) => l.1 = e.raw.clone(),
            None => lines.push((e.key.clone(), e.raw.clone())),
        }
    }
    let mut out = format!("{{{nl}");
    for (k, v) in lines {
        out.push_str(&format!("{k} = {v},{nl}"));
    }
    out.push('}');
    out
}

/// Builds the new content of the target file.
pub fn merge(src: &SvFile, tgt: &SvFile, sel: &HashMap<String, VarSel>) -> String {
    let nl = if src.crlf || tgt.crlf { "\r\n" } else { "\n" };
    let mut out = String::new();
    let mut done = HashSet::new();
    let pick = |name: &str, tv: Option<&Var>| -> Option<String> {
        let sv = src.var(name)?;
        match sel.get(name)? {
            VarSel::Full => Some(sv.raw.clone()),
            VarSel::Keys(k) => Some(merge_table(sv, tv, k, nl)),
            VarSel::AllKeys => match &sv.entries {
                Some(entries) => {
                    let all = entries.iter().map(|e| e.key.clone()).collect();
                    Some(merge_table(sv, tv, &all, nl))
                }
                None => Some(sv.raw.clone()),
            },
        }
    };
    for tv in &tgt.vars {
        let raw = pick(&tv.name, Some(tv)).unwrap_or_else(|| tv.raw.clone());
        out.push_str(&format!("{} = {raw}{nl}", tv.name));
        done.insert(tv.name.clone());
    }
    for sv in src.vars.iter().filter(|v| !done.contains(&v.name)) {
        if let Some(raw) = pick(&sv.name, None) {
            out.push_str(&format!("{} = {raw}{nl}", sv.name));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const SRC: &str = "DB = {\r\n[\"profile\"] = {\r\n[\"scale\"] = 1.5,\r\n},\r\n[\"pos\"] = \"TOP\\\"x\",\r\n\"first\", -- [1]\r\n}\r\nOther = nil\r\nFlag = true\r\n";
    const TGT: &str = "DB = {\r\n[\"profile\"] = {\r\n[\"scale\"] = 1,\r\n},\r\n[\"own\"] = 42,\r\n}\r\nOther = 7\r\n";

    #[test]
    fn parses_wow_format() {
        let f = parse(SRC).unwrap();
        assert_eq!(f.vars.len(), 3);
        let db = f.var("DB").unwrap();
        let keys: Vec<_> = db.entries.as_ref().unwrap().iter().map(|e| e.label.clone()).collect();
        assert_eq!(keys, vec!["profile", "pos", "1"]);
        assert_eq!(f.var("Other").unwrap().raw, "nil");
        assert!(f.crlf);
    }

    #[test]
    fn merges_selected_keys_only() {
        let (s, t) = (parse(SRC).unwrap(), parse(TGT).unwrap());
        let mut sel = HashMap::new();
        sel.insert("DB".to_string(), VarSel::Keys(["[\"profile\"]".to_string()].into()));
        sel.insert("Flag".to_string(), VarSel::Full);
        let out = merge(&s, &t, &sel);
        let m = parse(&out).unwrap();
        let db = m.var("DB").unwrap().entries.clone().unwrap();
        assert!(db.iter().any(|e| e.label == "own" && e.raw == "42"), "target-only key kept");
        assert!(db.iter().any(|e| e.label == "profile" && e.raw.contains("1.5")), "selected key copied");
        assert!(!db.iter().any(|e| e.label == "pos"), "unselected key not copied");
        assert_eq!(m.var("Other").unwrap().raw, "7", "unselected var untouched");
        assert_eq!(m.var("Flag").unwrap().raw, "true", "new var appended");
    }

    #[rstest::rstest]
    #[case::neg_exponent("X = -1e-05\n", "-1e-05")]
    #[case::inf("X = inf\n", "inf")]
    #[case::windows_nan("X = -nan(ind)\n", "-nan(ind)")]
    #[case::windows_inf("X = 1.#INF\n", "1.#INF")]
    #[case::long_comment("--[==[ a ]] b ]==]\nX = 1\n", "1")]
    #[case::bom("\u{feff}X = true\n", "true")]
    fn parses_scalars(#[case] src: &str, #[case] raw: &str) {
        assert_eq!(parse(src).unwrap().var("X").unwrap().raw, raw);
    }

    #[test]
    fn normalizes_keys_and_duplicates() {
        let f = parse("T = {\n['a'] = 1,\n[1] = 3,\n\"pos\", -- [1]\n}\n").unwrap();
        let e = f.var("T").unwrap().entries.clone().unwrap();
        assert_eq!(e.len(), 2);
        assert!(e.iter().any(|e| e.key == "[\"a\"]"));
        assert!(e.iter().any(|e| e.key == "[1]" && e.raw == "\"pos\""), "positional wins");
    }

    #[test]
    fn rejects_garbage() {
        assert!(parse("DB = {").is_err());
        assert!(parse("= 5").is_err());
    }
}
