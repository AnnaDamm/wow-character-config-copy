use crate::config::{backup_root, Config};
use crate::i18n::{self, f, t, Lang};
use crate::selection::{self as sel, Leaves, Node, ProfileStore, DEFAULT_PROFILE};
use crate::wow::{self, Character};
use eframe::egui;
use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver};
use std::time::{Duration, Instant};

pub struct WowApp {
    screen: Screen,
    /// Window title currently shown (updated when the language changes)
    title: &'static str,
}

enum Screen {
    Setup(SetupState),
    Main(MainState),
}

enum SetupOutcome {
    Stay,
    Saved(Config),
    Cancel,
}

struct SetupState {
    /// Config that was active before opening the settings (enables "Cancel").
    previous: Option<Config>,
    install_input: String,
    last_scanned: String,
    suggestions: Vec<PathBuf>,
    flavors: Vec<String>,
    flavor_idx: usize,
    accounts: Vec<String>,
    account_idx: usize,
    chars: Vec<Character>,
    main_idx: usize,
    /// None = follow the OS language
    lang: Option<Lang>,
    picker: Option<Receiver<Option<PathBuf>>>,
    error: Option<String>,
}

struct MainState {
    cfg: Config,
    chars: Vec<Character>,
    source_idx: usize,
    targets: Vec<bool>,
    log: Vec<String>,
    wow_running: bool,
    last_check: Instant,
    /// Selection tree + profiles for the current source character
    choose: Option<ChooseState>,
    /// true = the advanced settings (selection tree) are shown
    advanced: bool,
}

struct ChooseState {
    /// Character::key() of the source the tree was built from
    source_key: String,
    tree: Vec<Node>,
    leaves: Leaves,
    store: ProfileStore,
    new_name: String,
    filter: String,
    confirm: bool,
    /// false = merge into target, true = replace affected files
    replace: bool,
    /// WoW is running and the user confirmed that no target character is logged in
    wow_ack: bool,
}

impl ChooseState {
    fn new(source: &Character) -> Self {
        let tree = sel::build_tree(source);
        let store = ProfileStore::load();
        let leaves = sel::resolve(&tree, &store.active_profile());
        ChooseState { source_key: source.key(), tree, leaves, store, new_name: String::new(), filter: String::new(), confirm: false, replace: false, wow_ack: false }
    }

    fn switch_profile(&mut self, name: String) {
        self.store.active = name;
        self.leaves = sel::resolve(&self.tree, &self.store.active_profile());
        let _ = self.store.save();
    }

    /// Saves the current selection into the active profile.
    fn autosave(&mut self) {
        let mut p = self.store.active_profile();
        sel::update_profile(&mut p, &self.tree, &self.leaves);
        self.store.profiles.insert(self.store.active.clone(), p);
        let _ = self.store.save();
    }
}

/// Renders one tree node with a (tri-state) checkbox. Returns true if something changed.
/// With a filter, a node is shown if it, an ancestor (ancestor_matched) or a descendant matches;
/// toggling a parent then only affects the visible leaves.
fn render_node(ui: &mut egui::Ui, n: &Node, leaves: &mut Leaves, filter: &str, ancestor_matched: bool) -> bool {
    let matched = filter.is_empty() || ancestor_matched || n.label.to_lowercase().contains(filter);
    if !matched && !sel::node_matches(n, filter) {
        return false;
    }
    let mut changed = false;
    if n.is_leaf() {
        let mut v = leaves.get(&n.id).copied().unwrap_or(false);
        let r = ui.checkbox(&mut v, &n.label);
        let r = match &n.hint { Some(h) => r.on_hover_text(h), None => r };
        if r.changed() {
            leaves.insert(n.id.clone(), v);
            changed = true;
        }
        return changed;
    }
    let (all, any) = sel::agg(n, leaves);
    let mut state = egui::collapsing_header::CollapsingState::load_with_default_open(ui.ctx(), ui.make_persistent_id(&n.id), false);
    if !filter.is_empty() {
        state.set_open(true);
    }
    state
        .show_header(ui, |ui| {
            let mut v = all;
            let r = ui.add(egui::Checkbox::new(&mut v, &n.label).indeterminate(any && !all));
            let r = match &n.hint { Some(h) => r.on_hover_text(h), None => r };
            if r.changed() {
                sel::set_all_visible(n, leaves, v, filter, ancestor_matched);
                changed = true;
            }
        })
        .body(|ui| {
            for c in &n.children {
                changed |= render_node(ui, c, leaves, filter, matched && !filter.is_empty());
            }
        });
    changed
}

impl WowApp {
    pub fn new() -> Self {
        let screen = match Config::load() {
            Some(cfg) => Screen::Main(MainState::new(cfg)),
            // Not (fully) set up or WoW folder not reachable: start the setup with what we know.
            None => Screen::Setup(SetupState::new(Config::load_raw(), false)),
        };
        Self { screen, title: t().app_title }
    }
}

/// Also accepts a selected _flavor_ or WTF folder and walks up to the install folder.
fn normalize_install_dir(p: PathBuf) -> PathBuf {
    let mut p = p;
    if p.file_name().is_some_and(|n| n.eq_ignore_ascii_case("WTF")) {
        if let Some(parent) = p.parent() {
            p = parent.to_path_buf();
        }
    }
    let name = p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    if name.starts_with('_') && name.ends_with('_') && name.len() > 2 {
        if let Some(parent) = p.parent() {
            return parent.to_path_buf();
        }
    }
    p
}

impl SetupState {
    /// can_cancel: opened from the main screen with a valid config (shows "Cancel").
    fn new(existing: Option<Config>, can_cancel: bool) -> Self {
        let suggestions = wow::guess_install_dirs();
        let install_input = existing
            .as_ref()
            .map(|c| c.install_dir.clone())
            .or_else(|| suggestions.first().cloned())
            .map(|p| p.to_string_lossy().to_string())
            .unwrap_or_default();
        let mut s = SetupState {
            lang: existing.as_ref().and_then(|c| c.language.as_deref()).and_then(Lang::from_code),
            previous: if can_cancel { existing.clone() } else { None },
            install_input,
            last_scanned: String::from("\u{0}"),
            suggestions,
            flavors: vec![],
            flavor_idx: 0,
            accounts: vec![],
            account_idx: 0,
            chars: vec![],
            main_idx: 0,
            picker: None,
            error: None,
        };
        s.rescan();
        if let Some(c) = &existing {
            if let Some(i) = s.flavors.iter().position(|f| *f == c.flavor) {
                s.flavor_idx = i;
                s.rescan_accounts();
            }
            if let Some(i) = s.accounts.iter().position(|a| *a == c.account) {
                s.account_idx = i;
                s.rescan_chars();
            }
            if let Some(i) = s.chars.iter().position(|ch| Some(ch.key()) == c.source_char) {
                s.main_idx = i;
            }
        } else if s.install_input.is_empty() {
            // Nothing detected automatically: open the folder dialog right away.
            s.open_picker();
        }
        s
    }

    /// Opens the native folder dialog on its own thread so the window keeps repainting.
    fn open_picker(&mut self) {
        if self.picker.is_some() {
            return;
        }
        let (tx, rx) = channel();
        let start = self.install_input.trim().to_string();
        let title = t().picker_title;
        std::thread::spawn(move || {
            let mut dlg = rfd::FileDialog::new().set_title(title);
            if !start.is_empty() {
                dlg = dlg.set_directory(start);
            }
            let _ = tx.send(dlg.pick_folder());
        });
        self.picker = Some(rx);
    }

    fn poll_picker(&mut self) {
        let Some(rx) = &self.picker else { return };
        if let Ok(res) = rx.try_recv() {
            self.picker = None;
            if let Some(p) = res {
                self.install_input = normalize_install_dir(p).to_string_lossy().to_string();
            }
        }
    }

    fn flavor_dir(&self) -> PathBuf {
        let base = PathBuf::from(self.install_input.trim());
        match self.flavors.get(self.flavor_idx) {
            Some(f) if !f.is_empty() => base.join(f),
            _ => base,
        }
    }

    fn rescan(&mut self) {
        if self.last_scanned == self.install_input {
            return;
        }
        self.last_scanned = self.install_input.clone();
        self.flavors = wow::find_flavors(&PathBuf::from(self.install_input.trim()));
        // Prefer _retail_, then _forever_
        self.flavor_idx = ["_retail_", "_forever_"]
            .iter()
            .find_map(|p| self.flavors.iter().position(|f| f == p))
            .unwrap_or(0);
        self.rescan_accounts();
    }

    fn rescan_accounts(&mut self) {
        self.accounts = if self.flavors.is_empty() { vec![] } else { wow::find_accounts(&self.flavor_dir()) };
        self.account_idx = 0;
        self.rescan_chars();
    }

    fn rescan_chars(&mut self) {
        self.chars = match self.accounts.get(self.account_idx) {
            Some(a) => wow::find_characters(&self.flavor_dir().join("WTF").join("Account").join(a)),
            None => vec![],
        };
        self.main_idx = 0;
    }

    fn lang_label(lang: Option<Lang>) -> String {
        match lang {
            None => format!("{} ({})", t().lang_auto, i18n::system_lang().native_name()),
            Some(l) => l.native_name().to_string(),
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui) -> SetupOutcome {
        let tx = t();
        ui.heading(tx.settings_title);
        ui.label(tx.setup_intro);
        ui.add_space(8.0);

        self.poll_picker();
        if self.picker.is_some() {
            ui.ctx().request_repaint_after(Duration::from_millis(200));
        }
        ui.horizontal(|ui| {
            let label = if self.picker.is_some() { tx.picker_open } else { tx.pick_folder };
            if ui.add_enabled(self.picker.is_none(), egui::Button::new(label)).clicked() {
                self.open_picker();
            }
            ui.add(egui::TextEdit::singleline(&mut self.install_input).hint_text(tx.path_hint).desired_width(480.0));
        });
        if !self.suggestions.is_empty() {
            ui.horizontal_wrapped(|ui| {
                ui.label(tx.found);
                for s in self.suggestions.clone() {
                    if ui.link(s.to_string_lossy()).clicked() {
                        self.install_input = s.to_string_lossy().to_string();
                    }
                }
            });
        }
        self.rescan();
        ui.add_space(8.0);

        let prev_flavor = self.flavor_idx;
        let prev_account = self.account_idx;
        let prev_lang = self.lang;
        egui::Grid::new("setup_grid").num_columns(2).spacing([12.0, 8.0]).show(ui, |ui| {
            ui.label(tx.language);
            egui::ComboBox::from_id_salt("lang").selected_text(Self::lang_label(self.lang)).show_ui(ui, |ui| {
                ui.selectable_value(&mut self.lang, None, Self::lang_label(None));
                for l in Lang::ALL {
                    ui.selectable_value(&mut self.lang, Some(l), l.native_name());
                }
            });
            ui.end_row();

            if self.flavors.is_empty() {
                return;
            }
            ui.label(tx.game_version);
            let txt = |f: &String| if f.is_empty() { tx.this_folder.to_string() } else { f.clone() };
            egui::ComboBox::from_id_salt("flavor").selected_text(txt(&self.flavors[self.flavor_idx])).show_ui(ui, |ui| {
                for (i, f) in self.flavors.iter().enumerate() {
                    ui.selectable_value(&mut self.flavor_idx, i, txt(f));
                }
            });
            ui.end_row();

            ui.label(tx.account);
            if self.accounts.is_empty() {
                ui.label(tx.none_found);
            } else {
                egui::ComboBox::from_id_salt("account").selected_text(&self.accounts[self.account_idx]).show_ui(ui, |ui| {
                    for (i, a) in self.accounts.iter().enumerate() {
                        ui.selectable_value(&mut self.account_idx, i, a);
                    }
                });
            }
            ui.end_row();

            ui.label(tx.main_char);
            if self.chars.is_empty() {
                ui.label(tx.no_chars);
            } else {
                egui::ComboBox::from_id_salt("main").selected_text(self.chars[self.main_idx].display()).show_ui(ui, |ui| {
                    for (i, c) in self.chars.iter().enumerate() {
                        ui.selectable_value(&mut self.main_idx, i, c.display());
                    }
                });
            }
            ui.end_row();
        });
        if prev_lang != self.lang {
            i18n::apply(self.lang.map(Lang::code));
        }
        if prev_flavor != self.flavor_idx {
            self.rescan_accounts();
        } else if prev_account != self.account_idx {
            self.rescan_chars();
        }

        if self.flavors.is_empty() && !self.install_input.trim().is_empty() {
            ui.colored_label(egui::Color32::LIGHT_RED, tx.no_wtf);
        }
        if let Some(e) = &self.error {
            ui.colored_label(egui::Color32::LIGHT_RED, e);
        }
        ui.add_space(12.0);

        let mut outcome = SetupOutcome::Stay;
        ui.horizontal(|ui| {
            let ready = !self.accounts.is_empty();
            if ui.add_enabled(ready, egui::Button::new(tx.save_continue)).clicked() {
                let cfg = Config {
                    install_dir: PathBuf::from(self.install_input.trim()),
                    flavor: self.flavors[self.flavor_idx].clone(),
                    account: self.accounts[self.account_idx].clone(),
                    source_char: self.chars.get(self.main_idx).map(|c| c.key()),
                    language: self.lang.map(|l| l.code().to_string()),
                };
                match cfg.save() {
                    Ok(()) => outcome = SetupOutcome::Saved(cfg),
                    Err(e) => self.error = Some(f(tx.save_failed, &[("error", &e)])),
                }
            }
            if self.previous.is_some() && ui.button(tx.cancel).clicked() {
                outcome = SetupOutcome::Cancel;
            }
        });
        outcome
    }
}

impl MainState {
    fn new(cfg: Config) -> Self {
        let mut s = MainState {
            cfg,
            chars: vec![],
            source_idx: 0,
            targets: vec![],
            log: vec![],
            wow_running: wow::wow_running(),
            last_check: Instant::now(),
            choose: None,
            advanced: false,
        };
        s.reload();
        s
    }

    fn reload(&mut self) {
        self.chars = wow::find_characters(&self.cfg.account_dir());
        let wanted = self.cfg.source_char.clone();
        self.source_idx = self.chars.iter().position(|c| Some(c.key()) == wanted).unwrap_or(0);
        self.targets = vec![false; self.chars.len()];
        self.choose = None;
        self.advanced = false;
    }

    fn selected_targets(&self) -> Vec<usize> {
        (0..self.chars.len()).filter(|&i| i != self.source_idx && self.targets[i]).collect()
    }

    fn run_copy(&mut self) {
        let tx = t();
        let Some(ch) = &self.choose else { return };
        // WoW only writes the logged-in character's files, so copying to other characters
        // is fine – but only after the user confirmed that no target is logged in.
        if wow::wow_running() && !ch.wow_ack {
            self.log.push(tx.log_wow_running.into());
            return;
        }
        let source = self.chars[self.source_idx].clone();
        let stamp = chrono::Local::now().format("%Y-%m-%d_%H-%M-%S").to_string();
        let bdir = match wow::new_backup_dir(&backup_root(), &stamp) {
            Ok(d) => d.join(&self.cfg.account),
            Err(e) => {
                self.log.push(f(tx.log_backup_failed, &[("char", &"–"), ("error", &e)]));
                return;
            }
        };
        let mut log = vec![f(tx.log_header, &[("stamp", &stamp), ("source", &source.display())])];
        for i in self.selected_targets() {
            let target = self.chars[i].clone();
            let name = target.display();
            if let Err(e) = wow::backup_character(&target, &bdir) {
                log.push(f(tx.log_backup_failed, &[("char", &name), ("error", &e)]));
                continue;
            }
            let (ops, errs) = sel::plan(&ch.tree, &ch.leaves, &source, &target, ch.replace);
            let mut failed = errs.len();
            for (file, e) in errs {
                log.push(f(tx.log_merge_err, &[("char", &name), ("file", &file), ("error", &e)]));
            }
            let mut n = 0;
            for op in &ops {
                match op.execute() {
                    Ok(()) => n += 1,
                    Err(e) => {
                        failed += 1;
                        log.push(f(tx.log_copy_err, &[("char", &name), ("error", &e)]));
                    }
                }
            }
            if failed == 0 {
                log.push(f(tx.log_ok, &[("char", &name), ("n", &n)]));
            } else {
                log.push(f(tx.log_partial, &[("char", &name), ("n", &n), ("failed", &failed)]));
            }
        }
        log.push(f(tx.log_backup_dir, &[("path", &bdir.display())]));
        self.log.extend(log);
    }

    fn log_ui(&self, ui: &mut egui::Ui) {
        if !self.log.is_empty() {
            egui::ScrollArea::vertical().id_salt("log").stick_to_bottom(true).max_height(90.0).show(ui, |ui| {
                for l in &self.log {
                    ui.label(l);
                }
            });
        }
    }

    /// Returns true when the settings screen should be opened.
    fn ui(&mut self, ui: &mut egui::Ui) -> bool {
        let tx = t();
        let mut open_setup = false;
        if self.last_check.elapsed() > Duration::from_secs(3) {
            self.wow_running = wow::wow_running();
            self.last_check = Instant::now();
        }
        ui.ctx().request_repaint_after(Duration::from_secs(3));

        ui.horizontal(|ui| {
            ui.heading(tx.app_title);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button(tx.settings_btn).clicked() {
                    open_setup = true;
                }
                if ui.button(tx.reload_btn).clicked() {
                    self.reload();
                }
            });
        });
        ui.label(format!("{}  ·  {} {}", self.cfg.flavor_dir().display(), tx.account_word, self.cfg.account));
        if self.wow_running {
            ui.colored_label(egui::Color32::from_rgb(255, 170, 60), tx.wow_running);
        }
        ui.separator();

        if self.chars.is_empty() {
            ui.label(tx.no_chars_main);
            return open_setup;
        }
        if self.advanced {
            self.advanced_ui(ui);
        } else {
            self.pick_ui(ui);
        }
        open_setup
    }

    /// Makes sure the selection tree belongs to the current source character.
    fn ensure_choose(&mut self) {
        let Some(source) = self.chars.get(self.source_idx) else { return };
        if self.choose.as_ref().map(|c| c.source_key != source.key()).unwrap_or(true) {
            self.choose = Some(ChooseState::new(source));
        }
    }

    /// Profile selection shared by both views. Returns true if the profile changed.
    fn profile_combo(ui: &mut egui::Ui, ch: &mut ChooseState) {
        let mut switch_to = None;
        egui::ComboBox::from_id_salt("profile").selected_text(&ch.store.active).show_ui(ui, |ui| {
            for name in ch.store.profiles.keys() {
                if ui.selectable_label(*name == ch.store.active, name).clicked() {
                    switch_to = Some(name.clone());
                }
            }
        });
        if let Some(n) = switch_to {
            ch.switch_profile(n);
        }
    }

    /// Main view: source, targets, profile and the copy button.
    fn pick_ui(&mut self, ui: &mut egui::Ui) {
        let tx = t();
        let prev = self.source_idx;
        ui.horizontal(|ui| {
            ui.label(tx.source);
            egui::ComboBox::from_id_salt("source").selected_text(self.chars[self.source_idx].display()).show_ui(ui, |ui| {
                for (i, c) in self.chars.iter().enumerate() {
                    ui.selectable_value(&mut self.source_idx, i, c.display());
                }
            });
        });
        if prev != self.source_idx {
            self.cfg.source_char = Some(self.chars[self.source_idx].key());
            let _ = self.cfg.save();
        }
        self.ensure_choose();
        ui.add_space(6.0);

        ui.strong(tx.targets);
        ui.horizontal(|ui| {
            if ui.small_button(tx.all).clicked() {
                self.targets.iter_mut().for_each(|t| *t = true);
            }
            if ui.small_button(tx.none).clicked() {
                self.targets.iter_mut().for_each(|t| *t = false);
            }
        });
        let h = ui.available_height() - 230.0;
        egui::ScrollArea::vertical().id_salt("targets").max_height(h.max(80.0)).show(ui, |ui| {
            for (i, c) in self.chars.iter().enumerate() {
                if i == self.source_idx {
                    continue;
                }
                ui.checkbox(&mut self.targets[i], c.display()).on_hover_text(c.path.to_string_lossy());
            }
        });
        ui.separator();

        let targets = self.selected_targets();
        let target_names: Vec<String> = targets.iter().map(|&i| self.chars[i].display()).collect();
        let source_name = self.chars[self.source_idx].display();
        let wow_running = self.wow_running;
        let mut do_copy = false;
        let Some(ch) = self.choose.as_mut() else { return };

        // What gets copied: the selected profile ("default" unless changed).
        ui.horizontal(|ui| {
            ui.label(tx.profile);
            Self::profile_combo(ui, ch);
            if ui.button(tx.advanced_btn).clicked() {
                self.advanced = true;
            }
        });
        let (selected, total) = sel::count(&ch.tree, &ch.leaves);
        ui.label(f(tx.selection_summary, &[("selected", &selected), ("total", &total), ("profile", &ch.store.active)]));
        ui.small(tx.backup_note);
        ui.add_space(4.0);

        if !ch.confirm {
            ui.horizontal(|ui| {
                let can = !targets.is_empty() && selected > 0;
                if ui.add_enabled(can, egui::Button::new(tx.copy_now)).clicked() {
                    ch.confirm = true;
                    ch.wow_ack = false;
                }
                // Say why the button is disabled.
                if wow_running {
                    ui.colored_label(egui::Color32::from_rgb(255, 170, 60), tx.wow_running_short);
                } else if targets.is_empty() {
                    ui.weak(tx.no_targets_hint);
                }
            });
        } else {
            let msg = f(tx.confirm, &[("source", &source_name), ("targets", &target_names.join(", "))]);
            ui.colored_label(egui::Color32::from_rgb(255, 210, 80), msg);
            ui.label(tx.mode_label);
            ui.radio_value(&mut ch.replace, false, tx.mode_merge);
            ui.radio_value(&mut ch.replace, true, tx.mode_replace);
            if wow_running {
                ui.add_space(4.0);
                ui.colored_label(egui::Color32::from_rgb(255, 170, 60), tx.wow_running_confirm);
                ui.checkbox(&mut ch.wow_ack, tx.wow_ack);
            }
            ui.horizontal(|ui| {
                if ui.add_enabled(!wow_running || ch.wow_ack, egui::Button::new(tx.yes_copy)).clicked() {
                    ch.confirm = false;
                    do_copy = true;
                }
                if ui.button(tx.cancel).clicked() {
                    ch.confirm = false;
                }
            });
        }
        if do_copy {
            self.run_copy();
        }
        self.log_ui(ui);
    }

    /// Advanced settings: the "what to copy" tree and profile management.
    fn advanced_ui(&mut self, ui: &mut egui::Ui) {
        let tx = t();
        self.ensure_choose();
        let source_name = self.chars[self.source_idx].display();
        let mut go_back = false;
        let Some(ch) = self.choose.as_mut() else { return };

        ui.horizontal(|ui| {
            if ui.button(tx.back).clicked() {
                go_back = true;
            }
            ui.heading(tx.choose_title);
        });
        ui.label(format!("{} {source_name}", tx.source));
        ui.add_space(4.0);

        // Profiles
        ui.horizontal(|ui| {
            ui.label(tx.profile);
            Self::profile_combo(ui, ch);
            if ch.store.active != DEFAULT_PROFILE && ui.button(tx.delete_profile).clicked() {
                let active = ch.store.active.clone();
                ch.store.profiles.remove(&active);
                ch.switch_profile(DEFAULT_PROFILE.to_string());
            }
            ui.separator();
            ui.add(egui::TextEdit::singleline(&mut ch.new_name).hint_text(tx.profile_name_hint).desired_width(140.0));
            let name = ch.new_name.trim().to_string();
            let can_save = !name.is_empty() && !ch.store.profiles.contains_key(&name);
            if ui.add_enabled(can_save, egui::Button::new(tx.save_as)).clicked() {
                // The new profile starts as a copy of the current one (incl. entries of other mains).
                let base = ch.store.active_profile();
                ch.store.profiles.insert(name.clone(), base);
                ch.store.active = name;
                ch.new_name.clear();
                ch.autosave();
            }
        });
        ui.small(tx.profile_autosave);
        ui.add_space(4.0);

        // Filter + all/none (with a filter: only the visible entries)
        let mut changed = false;
        ui.horizontal(|ui| {
            ui.add(egui::TextEdit::singleline(&mut ch.filter).hint_text(tx.filter_hint).desired_width(200.0));
            let filter = ch.filter.trim().to_lowercase();
            for (label, v) in [(tx.all, true), (tx.none, false)] {
                if ui.small_button(label).clicked() {
                    ch.tree.iter().for_each(|n| sel::set_all_visible(n, &mut ch.leaves, v, &filter, false));
                    changed = true;
                }
            }
        });

        let filter = ch.filter.trim().to_lowercase();
        let h = ui.available_height() - 60.0;
        egui::ScrollArea::vertical().id_salt("tree").max_height(h.max(120.0)).auto_shrink([false, true]).show(ui, |ui| {
            for n in &ch.tree {
                changed |= render_node(ui, n, &mut ch.leaves, &filter, false);
            }
        });
        if changed {
            ch.autosave();
        }

        ui.separator();
        let (selected, total) = sel::count(&ch.tree, &ch.leaves);
        ui.horizontal(|ui| {
            ui.label(f(tx.selected_count, &[("selected", &selected), ("total", &total)]));
            if ui.button(tx.back).clicked() {
                go_back = true;
            }
        });
        if go_back {
            self.advanced = false;
        }
    }
}

impl eframe::App for WowApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let next = match &mut self.screen {
            Screen::Setup(s) => match s.ui(ui) {
                SetupOutcome::Stay => None,
                SetupOutcome::Saved(cfg) => Some(Screen::Main(MainState::new(cfg))),
                SetupOutcome::Cancel => s.previous.take().map(|cfg| {
                    i18n::apply(cfg.language.as_deref());
                    Screen::Main(MainState::new(cfg))
                }),
            },
            Screen::Main(m) => m.ui(ui).then(|| Screen::Setup(SetupState::new(Some(m.cfg.clone()), true))),
        };
        if let Some(n) = next {
            self.screen = n;
        }
        if self.title != t().app_title {
            self.title = t().app_title;
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::Title(self.title.to_string()));
        }
    }
}
