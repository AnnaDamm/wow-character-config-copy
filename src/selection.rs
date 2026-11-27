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

/// Visibility under a filter: a node is shown if it, an ancestor or a descendant matches.
pub fn node_matches(n: &Node, filter: &str) -> bool {
    n.label.to_lowercase().contains(filter) || n.children.iter().any(|c| node_matches(c, filter))
}

/// Like set_all, but only for leaves that are visible under the filter
/// (ancestor_matched: an ancestor's label matched, so the whole subtree is visible).
pub fn set_all_visible(n: &Node, leaves: &mut Leaves, v: bool, filter: &str, ancestor_matched: bool) {
    if filter.is_empty() {
        return set_all(n, leaves, v);
    }
    let matched = ancestor_matched || n.label.to_lowercase().contains(filter);
    if !matched && !node_matches(n, filter) {
        return;
    }
    if n.is_leaf() {
        leaves.insert(n.id.clone(), v);
    }
    for c in &n.children {
        set_all_visible(c, leaves, v, filter, matched);
    }
}

pub fn set_all(n: &Node, leaves: &mut Leaves, v: bool) {
    if n.is_leaf() {
        leaves.insert(n.id.clone(), v);
    }
    for c in &n.children {
        set_all(c, leaves, v);
    }
}

/// Stores the current selection in a profile. Entries for nodes that are not in this tree
/// (e.g. AddOns the current main does not have) are kept. Parents are stored only when all
/// their leaves agree; mixed parents are removed, so new children fall back to their defaults.
pub fn update_profile(profile: &mut Profile, tree: &[Node], leaves: &Leaves) {
    fn walk(n: &Node, leaves: &Leaves, out: &mut Profile) {
        let (all, any) = agg(n, leaves);
        if n.is_leaf() || all || !any {
            out.insert(n.id.clone(), all);
        } else {
            out.remove(&n.id);
        }
        for c in &n.children {
            walk(c, leaves, out);
        }
    }
    for n in tree {
        walk(n, leaves, profile);
    }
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
        let path = profiles_path();
        let mut s: ProfileStore = match fs::read_to_string(&path) {
            Ok(t) => toml::from_str(&t).unwrap_or_else(|_| {
                // Keep a broken file instead of silently overwriting it on the next save.
                crate::config::set_aside_corrupt(&path);
                ProfileStore::default()
            }),
            Err(_) => ProfileStore::default(),
        };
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
        let text = toml::to_string_pretty(self).map_err(|e| e.to_string())?;
        crate::wow::write_atomic(&path, text.as_bytes()).map_err(|e| e.to_string())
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
        match self {
            Op::Copy { src, dst } => crate::wow::write_atomic(dst, &fs::read(src)?),
            Op::Write { dst, content } => crate::wow::write_atomic(dst, content.as_bytes()),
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
    // CVars the target does not have yet: append in the source's order
    for l in src.lines() {
        if let Some(n) = cvar_name(l) {
            if names.contains(n) && !done.contains(n) {
                out.push(l.trim_end().to_string());
                done.insert(n.to_string());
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
            // Whole-file copy: files without inner structure, or "replace" with everything selected.
            // In merge mode structured files are always merged, so the target's own entries survive.
            if file.is_leaf() || (all && replace) || (!dst.exists() && all) {
                ops.push(Op::Copy { src, dst });
                continue;
            }
            let merged = (|| -> Result<String, String> {
                let s = fs::read_to_string(&src).map_err(|e| e.to_string())?;
                let tg = if replace { String::new() } else { read_or_empty(&dst)? };
                if root.part == "sv" {
                    let mut sel = HashMap::new();
                    for v in &file.children {
                        let (va, vy) = agg(v, leaves);
                        if va {
                            sel.insert(v.part.clone(), if replace { VarSel::Full } else { VarSel::AllKeys });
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
        let src = Character::new("1", "Erika-Muster", a.clone());
        let dst = Character::new("1", "Max-Muster", b.clone());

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
        let mut prof = Profile::new();
        prof.insert("sv\tOther.lua".into(), false); // entry of another main: must survive
        update_profile(&mut prof, &tree, &leaves);
        assert_eq!(resolve(&tree, &prof), leaves);
        assert_eq!(prof.get("sv\tOther.lua"), Some(&false));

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
    fn merge_mode_keeps_target_only_data_when_all_selected() {
        let root = tmp("mergeall");
        let a = root.join("1/A");
        let b = root.join("1/B");
        fs::create_dir_all(a.join("SavedVariables")).unwrap();
        fs::create_dir_all(b.join("SavedVariables")).unwrap();
        fs::write(a.join("config-cache.wtf"), "SET a \"1\"\n").unwrap();
        fs::write(b.join("config-cache.wtf"), "SET a \"0\"\nSET c \"9\"\n").unwrap();
        fs::write(a.join("SavedVariables/Foo.lua"), "FooDB = {\n[\"x\"] = 1,\n}\n").unwrap();
        fs::write(b.join("SavedVariables/Foo.lua"), "FooDB = {\n[\"z\"] = 3,\n}\n").unwrap();
        let (src, dst) = (Character::new("1", "A", a), Character::new("1", "B", b.clone()));
        let tree = build_tree(&src);
        let mut leaves = resolve(&tree, &Profile::new());
        for n in &tree { set_all(n, &mut leaves, true); }

        let (ops, errs) = plan(&tree, &leaves, &src, &dst, false);
        assert!(errs.is_empty());
        for op in &ops { op.execute().unwrap(); }
        let cfg = fs::read_to_string(b.join("config-cache.wtf")).unwrap();
        assert!(cfg.contains("SET a \"1\"") && cfg.contains("SET c \"9\""), "{cfg}");
        let foo = fs::read_to_string(b.join("SavedVariables/Foo.lua")).unwrap();
        assert!(foo.contains("[\"x\"] = 1") && foo.contains("[\"z\"] = 3"), "{foo}");

        // replace mode with everything selected: exact copy of the source
        let (ops, _) = plan(&tree, &leaves, &src, &dst, true);
        for op in &ops { op.execute().unwrap(); }
        assert_eq!(fs::read_to_string(b.join("config-cache.wtf")).unwrap(), "SET a \"1\"\n");
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn filter_toggles_only_visible_leaves() {
        let mut root = Node::new("", "sv", "AddOns");
        let mut db = Node::new("sv", "DB", "DB");
        db.children.push(Node::new(&db.id, "scale", "scale"));
        db.children.push(Node::new(&db.id, "pos", "pos"));
        root.children.push(db);
        let mut leaves = resolve(&[root.clone()], &Profile::new());
        set_all(&root, &mut leaves, false);
        set_all_visible(&root, &mut leaves, true, "scale", false);
        assert_eq!(leaves[&format!("sv{SEP}DB{SEP}scale")], true);
        assert_eq!(leaves[&format!("sv{SEP}DB{SEP}pos")], false);
        // matching a parent label selects its whole subtree
        set_all_visible(&root, &mut leaves, true, "db", false);
        assert_eq!(leaves[&format!("sv{SEP}DB{SEP}pos")], true);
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
