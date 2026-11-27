//! The "what to copy" tree, profiles, and turning a selection into file operations.

use crate::i18n::t;
use crate::luasv::{self, VarSel};
use crate::wow::{Character, CATEGORIES};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::path::PathBuf;

/// Separator for node ids (tabs do not appear in file, variable or CVar names).
pub const SEP: char = '\t';
/// Tables with more top-level keys than this are only selectable as a whole.
const MAX_KEYS: usize = 300;
pub const DEFAULT_PROFILE: &str = "default";
const CONFIG_CACHE: &str = "config-cache.wtf";

#[derive(Debug, Clone)]
pub struct Node {
    pub id: String,
    /// Last id segment: file name, variable name, CVar name or table key
    pub part: String,
    pub label: String,
    pub hint: Option<String>,
    pub default_on: bool,
    pub children: Vec<Node>,
}

impl Node {
    fn new(parent: &str, part: &str, label: impl Into<String>) -> Node {
        let id = if parent.is_empty() { part.to_string() } else { format!("{parent}{SEP}{part}") };
        Node { id, part: part.to_string(), label: label.into(), hint: None, default_on: true, children: vec![] }
    }

    pub fn is_leaf(&self) -> bool {
        self.children.is_empty()
    }
}

pub fn cvar_name(line: &str) -> Option<&str> {
    line.strip_prefix("SET ")?.split_whitespace().next()
}

/// Builds the tree from the main character's files.
pub fn build_tree(source: &Character) -> Vec<Node> {
    let tx = t();
    let mut game = Node::new("", "game", tx.tree_game);
    for (cat, (label, hint)) in CATEGORIES.iter().zip(tx.cats) {
        for file in cat.files.iter().filter(|f| source.path.join(f).is_file()) {
            let mut n = Node::new(&game.id, file, label);
            n.hint = Some(hint.to_string());
            n.default_on = cat.default_on;
            if *file == CONFIG_CACHE {
                let text = fs::read_to_string(source.path.join(file)).unwrap_or_default();
                for line in text.lines() {
                    if let Some(name) = cvar_name(line) {
                        let mut c = Node::new(&n.id, name, name);
                        c.hint = Some(line.trim().to_string());
                        n.children.push(c);
                    }
                }
            }
            game.children.push(n);
        }
    }

    let mut addons = Node::new("", "sv", tx.tree_addons);
    for file in crate::wow::saved_variable_files(source) {
        let mut fnode = Node::new(&addons.id, &file, file.trim_end_matches(".lua"));
        let text = fs::read_to_string(source.path.join("SavedVariables").join(&file)).unwrap_or_default();
        match luasv::parse(&text) {
            Ok(sv) => {
                for v in &sv.vars {
                    let mut vnode = Node::new(&fnode.id, &v.name, &v.name);
                    if let Some(entries) = &v.entries {
                        if entries.len() <= MAX_KEYS {
                            for e in entries {
                                vnode.children.push(Node::new(&vnode.id, &e.key, &e.label));
                            }
                        }
                    }
                    fnode.children.push(vnode);
                }
            }
            Err(_) => fnode.hint = Some(tx.whole_file.to_string()),
        }
        if fnode.children.is_empty() && fnode.hint.is_none() {
            fnode.hint = Some(tx.whole_file.to_string());
        }
        addons.children.push(fnode);
    }

    vec![game, addons]
}

pub type Leaves = HashMap<String, bool>;
pub type Profile = BTreeMap<String, bool>;

/// Leaf states from a profile. Nodes missing from the profile inherit the state of the
/// nearest stored ancestor (so new AddOns/keys follow their parent), else their default.
pub fn resolve(tree: &[Node], profile: &Profile) -> Leaves {
    fn walk(n: &Node, p: &Profile, inherited: Option<bool>, out: &mut Leaves) {
        let eff = p.get(&n.id).copied().or(inherited);
        if n.is_leaf() {
            out.insert(n.id.clone(), eff.unwrap_or(n.default_on));
        } else {
            let pass = eff.or(if n.default_on { None } else { Some(false) });
            for c in &n.children {
                walk(c, p, pass, out);
            }
        }
    }
    let mut out = Leaves::new();
    for n in tree {
        walk(n, profile, None, &mut out);
    }
    out
}

/// (all selected, any selected)
pub fn agg(n: &Node, leaves: &Leaves) -> (bool, bool) {
    if n.is_leaf() {
        let v = leaves.get(&n.id).copied().unwrap_or(false);
        return (v, v);
    }
    let mut all = true;
    let mut any = false;
    for c in &n.children {
        let (a, y) = agg(c, leaves);
        all &= a;
        any |= y;
    }
    (all, any)
}

pub fn set_all(n: &Node, leaves: &mut Leaves, v: bool) {
    if n.is_leaf() {
        leaves.insert(n.id.clone(), v);
    }
    for c in &n.children {
        set_all(c, leaves, v);
    }
}

pub fn to_profile(tree: &[Node], leaves: &Leaves) -> Profile {
    fn walk(n: &Node, leaves: &Leaves, out: &mut Profile) {
        out.insert(n.id.clone(), agg(n, leaves).0);
        for c in &n.children {
            walk(c, leaves, out);
        }
    }
    let mut out = Profile::new();
    for n in tree {
        walk(n, leaves, &mut out);
    }
    out
}

pub fn count(tree: &[Node], leaves: &Leaves) -> (usize, usize) {
    fn walk(n: &Node, leaves: &Leaves, acc: &mut (usize, usize)) {
        if n.is_leaf() {
            acc.1 += 1;
            if leaves.get(&n.id).copied().unwrap_or(false) {
                acc.0 += 1;
            }
        }
        for c in &n.children {
            walk(c, leaves, acc);
        }
    }
    let mut acc = (0, 0);
    for n in tree {
        walk(n, leaves, &mut acc);
    }
    acc
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct ProfileStore {
    pub active: String,
    pub profiles: BTreeMap<String, Profile>,
}

fn profiles_path() -> PathBuf {
    crate::config::config_path().with_file_name("profiles.toml")
}

impl ProfileStore {
    pub fn load() -> ProfileStore {
        let mut s: ProfileStore = fs::read_to_string(profiles_path()).ok().and_then(|t| toml::from_str(&t).ok()).unwrap_or_default();
        s.profiles.entry(DEFAULT_PROFILE.to_string()).or_default();
        if !s.profiles.contains_key(&s.active) {
            s.active = DEFAULT_PROFILE.to_string();
        }
        s
    }

    pub fn save(&self) -> Result<(), String> {
        let path = profiles_path();
        if let Some(d) = path.parent() {
            fs::create_dir_all(d).map_err(|e| e.to_string())?;
        }
        fs::write(path, toml::to_string_pretty(self).map_err(|e| e.to_string())?).map_err(|e| e.to_string())
    }

    pub fn active_profile(&self) -> Profile {
        self.profiles.get(&self.active).cloned().unwrap_or_default()
    }
}

pub enum Op {
    Copy { src: PathBuf, dst: PathBuf },
    Write { dst: PathBuf, content: String },
}

impl Op {
    pub fn execute(&self) -> std::io::Result<()> {
        let dst = match self {
            Op::Copy { dst, .. } | Op::Write { dst, .. } => dst,
        };
        if let Some(d) = dst.parent() {
            fs::create_dir_all(d)?;
        }
        match self {
            Op::Copy { src, dst } => fs::copy(src, dst).map(|_| ()),
            Op::Write { dst, content } => fs::write(dst, content),
        }
    }
}

fn read_or_empty(p: &PathBuf) -> Result<String, String> {
    if p.exists() { fs::read_to_string(p).map_err(|e| e.to_string()) } else { Ok(String::new()) }
}

fn merge_cvars(src: &str, tgt: &str, names: &HashSet<&str>) -> String {
    let nl = if src.contains("\r\n") || tgt.contains("\r\n") { "\r\n" } else { "\n" };
    let src_lines: HashMap<&str, &str> = src.lines().filter_map(|l| cvar_name(l).map(|n| (n, l.trim_end()))).collect();
    let mut out: Vec<String> = Vec::new();
    let mut done = HashSet::new();
    for l in tgt.lines() {
        let l = l.trim_end();
        match cvar_name(l) {
            Some(n) if names.contains(n) && src_lines.contains_key(n) => {
                out.push(src_lines[n].to_string());
                done.insert(n.to_string());
            }
            _ => out.push(l.to_string()),
        }
    }
    for n in names {
        if !done.contains(*n) {
            if let Some(l) = src_lines.get(n) {
                out.push(l.to_string());
            }
        }
    }
    let mut s = out.join(nl);
    s.push_str(nl);
    s
}

/// File operations for one target. Errors are (file, message) for files that were skipped.
///
/// replace = false: partial selections are merged into the target's files (everything else is kept).
/// replace = true:  affected files afterwards contain only the selected parts of the source.
pub fn plan(tree: &[Node], leaves: &Leaves, source: &Character, target: &Character, replace: bool) -> (Vec<Op>, Vec<(String, String)>) {
    let mut ops = Vec::new();
    let mut errs = Vec::new();
    for root in tree {
        for file in &root.children {
            let (all, any) = agg(file, leaves);
            if !any {
                continue;
            }
            let (src, dst) = if root.part == "sv" {
                (source.path.join("SavedVariables").join(&file.part), target.path.join("SavedVariables").join(&file.part))
            } else {
                (source.path.join(&file.part), target.path.join(&file.part))
            };
            if all || file.is_leaf() {
                ops.push(Op::Copy { src, dst });
                continue;
            }
            // Partial selection: merge into the target's file.
            let merged = (|| -> Result<String, String> {
                let s = fs::read_to_string(&src).map_err(|e| e.to_string())?;
                let tg = if replace { String::new() } else { read_or_empty(&dst)? };
                if root.part == "sv" {
                    let mut sel = HashMap::new();
                    for v in &file.children {
                        let (va, vy) = agg(v, leaves);
                        if va {
                            sel.insert(v.part.clone(), VarSel::Full);
                        } else if vy {
                            let keys = v.children.iter().filter(|k| leaves.get(&k.id).copied().unwrap_or(false)).map(|k| k.part.clone()).collect();
                            sel.insert(v.part.clone(), VarSel::Keys(keys));
                        }
                    }
                    Ok(luasv::merge(&luasv::parse(&s)?, &luasv::parse(&tg)?, &sel))
                } else {
                    let names = file.children.iter().filter(|c| leaves.get(&c.id).copied().unwrap_or(false)).map(|c| c.part.as_str()).collect();
                    Ok(merge_cvars(&s, &tg, &names))
                }
            })();
            match merged {
                Ok(content) => ops.push(Op::Write { dst, content }),
                Err(e) => errs.push((file.part.clone(), e)),
            }
        }
    }
    (ops, errs)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(name: &str) -> PathBuf {
        let p = std::env::temp_dir().join(format!("wcc-sel-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&p);
        p
    }

    #[test]
    fn tree_profile_and_plan() {
        let root = tmp("plan");
        let a = root.join("1/Erika-Muster");
        let b = root.join("1/Max-Muster");
        fs::create_dir_all(a.join("SavedVariables")).unwrap();
        fs::create_dir_all(b.join("SavedVariables")).unwrap();
        fs::write(a.join("config-cache.wtf"), "SET a \"1\"\r\nSET b \"2\"\r\n").unwrap();
        fs::write(b.join("config-cache.wtf"), "SET a \"0\"\r\nSET c \"9\"\r\n").unwrap();
        fs::write(a.join("macros-cache.txt"), "m").unwrap();
        fs::write(a.join("SavedVariables/Foo.lua"), "FooDB = {\n[\"x\"] = 1,\n[\"y\"] = 2,\n}\n").unwrap();
        fs::write(b.join("SavedVariables/Foo.lua"), "FooDB = {\n[\"x\"] = 0,\n[\"z\"] = 3,\n}\n").unwrap();
        let src = Character { realm: "1".into(), folder: "Erika-Muster".into(), path: a.clone() };
        let dst = Character { realm: "1".into(), folder: "Max-Muster".into(), path: b.clone() };

        let tree = build_tree(&src);
        let mut leaves = resolve(&tree, &Profile::new());
        // defaults: macros off, everything else on
        assert_eq!(leaves[&format!("game{SEP}macros-cache.txt")], false);
        assert_eq!(leaves[&format!("game{SEP}config-cache.wtf{SEP}a")], true);

        // only CVar "b" and key ["x"] of FooDB
        for n in &tree { set_all(n, &mut leaves, false); }
        leaves.insert(format!("game{SEP}config-cache.wtf{SEP}b"), true);
        leaves.insert(format!("sv{SEP}Foo.lua{SEP}FooDB{SEP}[\"x\"]"), true);

        // profile round trip
        let prof = to_profile(&tree, &leaves);
        assert_eq!(resolve(&tree, &prof), leaves);

        // replace mode: only the selected parts remain
        let (rops, _) = plan(&tree, &leaves, &src, &dst, true);
        for op in &rops {
            if let Op::Write { content, .. } = op {
                assert!(!content.contains("SET c") && !content.contains("[\"z\"]"), "replace drops target-only data");
            }
        }

        let (ops, errs) = plan(&tree, &leaves, &src, &dst, false);
        assert!(errs.is_empty());
        assert_eq!(ops.len(), 2);
        for op in &ops { op.execute().unwrap(); }
        let cfg = fs::read_to_string(b.join("config-cache.wtf")).unwrap();
        assert!(cfg.contains("SET a \"0\"") && cfg.contains("SET c \"9\"") && cfg.contains("SET b \"2\""));
        let foo = luasv::parse(&fs::read_to_string(b.join("SavedVariables/Foo.lua")).unwrap()).unwrap();
        let e = foo.var("FooDB").unwrap().entries.clone().unwrap();
        assert!(e.iter().any(|e| e.label == "x" && e.raw == "1"));
        assert!(e.iter().any(|e| e.label == "z" && e.raw == "3"));
        assert!(!e.iter().any(|e| e.label == "y"));
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn unknown_nodes_inherit_parent() {
        let mut p = Profile::new();
        p.insert("sv".into(), true);
        let mut root = Node::new("", "sv", "AddOns");
        root.children.push(Node::new("sv", "New.lua", "New"));
        assert_eq!(resolve(&[root.clone()], &p)[&format!("sv{SEP}New.lua")], true);
        p.insert("sv".into(), false);
        assert_eq!(resolve(&[root], &p)[&format!("sv{SEP}New.lua")], false);
    }
}
