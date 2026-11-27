//! Minimal i18n: English (default), German, French.
//! The language is taken from the OS locale unless the user picks one in the settings.

use std::fmt::Display;
use std::sync::atomic::{AtomicU8, Ordering};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Lang {
    En = 0,
    De = 1,
    Fr = 2,
}

impl Lang {
    pub const ALL: [Lang; 3] = [Lang::En, Lang::De, Lang::Fr];

    pub fn code(self) -> &'static str {
        match self {
            Lang::En => "en",
            Lang::De => "de",
            Lang::Fr => "fr",
        }
    }

    /// Accepts "de", "de-DE", "de_DE.UTF-8", "fr-CA", ...
    pub fn from_code(s: &str) -> Option<Lang> {
        let s = s.to_lowercase();
        Lang::ALL.into_iter().find(|l| s.starts_with(l.code()))
    }

    pub fn native_name(self) -> &'static str {
        match self {
            Lang::En => "English",
            Lang::De => "Deutsch",
            Lang::Fr => "Français",
        }
    }
}

static CURRENT: AtomicU8 = AtomicU8::new(Lang::En as u8);

pub fn system_lang() -> Lang {
    sys_locale::get_locales().find_map(|l| Lang::from_code(&l)).unwrap_or(Lang::En)
}

pub fn current() -> Lang {
    match CURRENT.load(Ordering::Relaxed) {
        1 => Lang::De,
        2 => Lang::Fr,
        _ => Lang::En,
    }
}

/// pref is the saved language code; None = follow the OS.
pub fn apply(pref: Option<&str>) {
    let lang = pref.and_then(Lang::from_code).unwrap_or_else(system_lang);
    CURRENT.store(lang as u8, Ordering::Relaxed);
}

pub fn t() -> &'static Texts {
    match current() {
        Lang::En => &EN,
        Lang::De => &DE,
        Lang::Fr => &FR,
    }
}

/// Fills "{name}" placeholders.
pub fn f(template: &str, args: &[(&str, &dyn Display)]) -> String {
    let mut s = template.to_string();
    for (k, v) in args {
        s = s.replace(&format!("{{{k}}}"), &v.to_string());
    }
    s
}

macro_rules! texts {
    ($($name:ident),* $(,)?) => {
        pub struct Texts {
            $(pub $name: &'static str,)*
            /// (label, tooltip) per entry of wow::CATEGORIES, same order
            pub cats: [(&'static str, &'static str); 9],
        }
        impl Texts {
            #[allow(dead_code)]
            pub fn all(&self) -> Vec<(&'static str, &'static str)> {
                let mut v = vec![$((stringify!($name), self.$name)),*];
                for (l, h) in self.cats { v.push(("cat", l)); v.push(("cat", h)); }
                v
            }
        }
    };
}

texts!(
    settings_title, setup_intro, pick_folder, picker_open, path_hint, picker_title, found, no_wtf,
    game_version, this_folder, account, none_found, main_char, no_chars, language, lang_auto,
    save_continue, cancel, save_failed,
    app_title, settings_btn, reload_btn, account_word, wow_running, no_chars_main, source,
    targets, all, none, filter_hint,
    advanced_btn, choose_title, selection_summary, wow_running_short, no_targets_hint, wow_running_confirm, wow_ack, back, profile, save_as, profile_name_hint, delete_profile, profile_autosave,
    tree_game, tree_addons, whole_file, selected_count, copy_now, targets_summary, log_merge_err, backup_note, mode_label, mode_merge, mode_replace,
    confirm, yes_copy, log_partial,
    log_wow_running, log_header, log_backup_failed, log_ok, log_copy_err, log_backup_dir,
    cli_reset, cli_not_setup, cli_account_dir, cli_addon_files,
);

pub static EN: Texts = Texts {
    settings_title: "Settings",
    setup_intro: "Choose the World of Warcraft installation folder (the one containing _retail_, _classic_, _forever_ …), your account and your main character.",
    pick_folder: "📂 Choose WoW folder …",
    picker_open: "Dialog open …",
    path_hint: "or enter a path",
    picker_title: "Choose the World of Warcraft installation folder",
    found: "Found:",
    no_wtf: "No WTF/Account folder found in this directory.",
    game_version: "Game version:",
    this_folder: "(this folder)",
    account: "Account:",
    none_found: "– none found –",
    main_char: "Main character (source):",
    no_chars: "– no characters found –",
    language: "Language:",
    lang_auto: "Automatic",
    save_continue: "Save & continue",
    cancel: "Cancel",
    save_failed: "Could not save settings: {error}",
    app_title: "Copy WoW settings",
    settings_btn: "⚙ Settings",
    reload_btn: "⟳ Reload",
    account_word: "Account",
    wow_running: "⚠ WoW is running. Only copy to characters that are not logged in, and type /reload on your main first.",
    no_chars_main: "No characters found. Log in once with each character so WoW creates their folders.",
    source: "Source (main):",
    targets: "Target characters",
    all: "All",
    none: "None",
    filter_hint: "Filter …",
    confirm: "Really transfer the selected settings of {source} to {targets}?",
    log_partial: "⚠ {char}: {n} files copied, {failed} failed (see above)",
    yes_copy: "Yes, copy",
    log_wow_running: "❌ WoW is running – please confirm that no target character is logged in.",
    log_header: "── {stamp}: copying from {source} ──",
    log_backup_failed: "❌ {char}: backup failed ({error}) – skipped.",
    log_ok: "✔ {char}: {n} files copied",
    log_copy_err: "❌ {char}: error while copying: {error}",
    log_backup_dir: "Backup of the previous target folders: {path}",
    cli_reset: "Settings reset: {path}",
    cli_not_setup: "Not set up yet – start the program without arguments first.",
    cli_account_dir: "Account folder: {path}",
    cli_addon_files: "{n} AddOn files",
    advanced_btn: "⚙ Advanced settings …",
    selection_summary: "Copies {selected} of {total} items (profile “{profile}”) – change in the advanced settings.",
    wow_running_short: "⚠ WoW is running – see the note when copying",
    wow_running_confirm: "WoW is running. That is fine as long as none of the target characters is logged in: WoW only writes the files of the logged-in character (and account-wide data) on logout or /reload. Type /reload on your main first so its latest settings are saved, and log in to the targets only after copying.",
    wow_ack: "None of the target characters is logged in – copy anyway",
    no_targets_hint: "Select at least one target character.",
    choose_title: "Advanced settings – what should be copied?",
    back: "← Back",
    profile: "Profile:",
    save_as: "Save as new profile",
    profile_name_hint: "Profile name",
    delete_profile: "Delete profile",
    profile_autosave: "Changes are saved to the selected profile automatically.",
    tree_game: "Game settings",
    tree_addons: "AddOns",
    whole_file: "(can only be copied as a whole)",
    selected_count: "{selected} of {total} items selected",
    copy_now: "Copy …",
    targets_summary: "{targets} target character(s) selected",
    log_merge_err: "❌ {char}: {file} skipped: {error}",
    backup_note: "A backup of every target folder is created automatically before copying.",
    mode_label: "How should the target's existing settings be handled?",
    mode_merge: "Merge: replace only the selected parts, keep everything else",
    mode_replace: "Replace: affected files contain only the selected parts afterwards – other existing settings in these files are deleted",
    cats: [
        ("Enabled AddOns", "AddOns.txt: which AddOns are enabled for the character"),
        ("Interface options", "config-cache.wtf: character-specific game settings (CVars)"),
        ("Window positions", "layout-local.txt: positions of moved frames"),
        ("Chat", "chat-cache.txt: chat windows, tabs, channels, colors"),
        ("Edit Mode layout", "edit-mode-cache-character.txt: which Edit Mode layout is active"),
        ("Key bindings (character-specific)", "bindings-cache.wtf: only present if character-specific bindings are used"),
        ("Click bindings", "click-bindings-cache.txt"),
        ("Text-to-speech", "tts-cache-character.txt"),
        ("Character macros", "macros-cache.txt: OVERWRITES the target's character-specific macros"),
    ],
};

pub static DE: Texts = Texts {
    settings_title: "Einstellungen",
    setup_intro: "Wähle den Installationsordner von World of Warcraft (der Ordner, der _retail_, _classic_, _forever_ … enthält), deinen Account und deinen Main-Charakter.",
    pick_folder: "📂 WoW-Ordner auswählen …",
    picker_open: "Dialog geöffnet …",
    path_hint: "oder Pfad eintragen",
    picker_title: "World of Warcraft Installationsordner wählen",
    found: "Gefunden:",
    no_wtf: "In diesem Ordner wurde kein WTF/Account-Verzeichnis gefunden.",
    game_version: "Spielversion:",
    this_folder: "(dieser Ordner)",
    account: "Account:",
    none_found: "– keiner gefunden –",
    main_char: "Main-Charakter (Quelle):",
    no_chars: "– keine Charaktere gefunden –",
    language: "Sprache:",
    lang_auto: "Automatisch",
    save_continue: "Speichern & weiter",
    cancel: "Abbrechen",
    save_failed: "Konnte Einstellungen nicht speichern: {error}",
    app_title: "WoW-Einstellungen kopieren",
    settings_btn: "⚙ Einstellungen",
    reload_btn: "⟳ Neu einlesen",
    account_word: "Account",
    wow_running: "⚠ WoW läuft. Nur auf Charaktere kopieren, die nicht eingeloggt sind, und vorher /reload auf dem Main machen.",
    no_chars_main: "Keine Charaktere gefunden. Logge dich mit jedem Charakter einmal ein, damit WoW die Ordner anlegt.",
    source: "Quelle (Main):",
    targets: "Ziel-Charaktere",
    all: "Alle",
    none: "Keine",
    filter_hint: "Filter …",
    confirm: "Wirklich die ausgewählten Einstellungen von {source} auf {targets} übertragen?",
    log_partial: "⚠ {char}: {n} Dateien kopiert, {failed} fehlgeschlagen (siehe oben)",
    yes_copy: "Ja, kopieren",
    log_wow_running: "❌ WoW läuft – bitte bestätigen, dass kein Ziel-Charakter eingeloggt ist.",
    log_header: "── {stamp}: Kopiere von {source} ──",
    log_backup_failed: "❌ {char}: Backup fehlgeschlagen ({error}) – übersprungen.",
    log_ok: "✔ {char}: {n} Dateien kopiert",
    log_copy_err: "❌ {char}: Fehler beim Kopieren: {error}",
    log_backup_dir: "Backup der vorherigen Zielordner: {path}",
    cli_reset: "Einstellungen zurückgesetzt: {path}",
    cli_not_setup: "Noch nicht eingerichtet – Programm zuerst ohne Argumente starten.",
    cli_account_dir: "Account-Ordner: {path}",
    cli_addon_files: "{n} AddOn-Dateien",
    advanced_btn: "⚙ Erweiterte Einstellungen …",
    selection_summary: "Kopiert {selected} von {total} Einträgen (Profil „{profile}“) – änderbar in den erweiterten Einstellungen.",
    wow_running_short: "⚠ WoW läuft – siehe Hinweis beim Kopieren",
    wow_running_confirm: "WoW läuft. Das ist in Ordnung, solange keiner der Ziel-Charaktere eingeloggt ist: WoW schreibt beim Ausloggen oder /reload nur die Dateien des eingeloggten Charakters (und accountweite Daten). Mach vorher /reload auf deinem Main, damit seine neuesten Einstellungen gespeichert sind, und logge die Ziel-Charaktere erst nach dem Kopieren ein.",
    wow_ack: "Keiner der Ziel-Charaktere ist eingeloggt – trotzdem kopieren",
    no_targets_hint: "Wähle mindestens einen Ziel-Charakter.",
    choose_title: "Erweiterte Einstellungen – was soll übernommen werden?",
    back: "← Zurück",
    profile: "Profil:",
    save_as: "Als neues Profil speichern",
    profile_name_hint: "Profilname",
    delete_profile: "Profil löschen",
    profile_autosave: "Änderungen werden automatisch im gewählten Profil gespeichert.",
    tree_game: "Spieleinstellungen",
    tree_addons: "AddOns",
    whole_file: "(nur komplett kopierbar)",
    selected_count: "{selected} von {total} Einträgen ausgewählt",
    copy_now: "Kopieren …",
    targets_summary: "{targets} Ziel-Charakter(e) ausgewählt",
    log_merge_err: "❌ {char}: {file} übersprungen: {error}",
    backup_note: "Vor dem Kopieren wird automatisch ein Backup jedes Zielordners angelegt.",
    mode_label: "Was soll mit den vorhandenen Einstellungen des Ziels passieren?",
    mode_merge: "Zusammenführen: nur die ausgewählten Teile ersetzen, alles andere bleibt erhalten",
    mode_replace: "Ersetzen: betroffene Dateien enthalten danach nur die Auswahl – andere vorhandene Einstellungen darin werden gelöscht",
    cats: [
        ("Aktivierte AddOns", "AddOns.txt: welche AddOns für den Charakter an/aus sind"),
        ("Interface-Optionen", "config-cache.wtf: charakterspezifische Spieleinstellungen (CVars)"),
        ("Fensterpositionen", "layout-local.txt: Positionen verschobener Fenster"),
        ("Chat", "chat-cache.txt: Chatfenster, Tabs, Kanäle, Farben"),
        ("Edit-Mode-Layout", "edit-mode-cache-character.txt: welches Edit-Mode-Layout aktiv ist"),
        ("Tastenbelegung (charakterspezifisch)", "bindings-cache.wtf: nur vorhanden, wenn charakterspezifische Belegung genutzt wird"),
        ("Klick-Bindings", "click-bindings-cache.txt"),
        ("Text-to-Speech", "tts-cache-character.txt"),
        ("Charakter-Makros", "macros-cache.txt: ÜBERSCHREIBT die charakterspezifischen Makros des Ziels"),
    ],
};

pub static FR: Texts = Texts {
    settings_title: "Paramètres",
    setup_intro: "Choisissez le dossier d'installation de World of Warcraft (celui qui contient _retail_, _classic_, _forever_ …), votre compte et votre personnage principal.",
    pick_folder: "📂 Choisir le dossier WoW …",
    picker_open: "Boîte de dialogue ouverte …",
    path_hint: "ou saisir un chemin",
    picker_title: "Choisir le dossier d'installation de World of Warcraft",
    found: "Trouvé :",
    no_wtf: "Aucun dossier WTF/Account trouvé dans ce répertoire.",
    game_version: "Version du jeu :",
    this_folder: "(ce dossier)",
    account: "Compte :",
    none_found: "– aucun trouvé –",
    main_char: "Personnage principal (source) :",
    no_chars: "– aucun personnage trouvé –",
    language: "Langue :",
    lang_auto: "Automatique",
    save_continue: "Enregistrer et continuer",
    cancel: "Annuler",
    save_failed: "Impossible d'enregistrer les paramètres : {error}",
    app_title: "Copier les paramètres WoW",
    settings_btn: "⚙ Paramètres",
    reload_btn: "⟳ Actualiser",
    account_word: "Compte",
    wow_running: "⚠ WoW est en cours d'exécution. Copiez uniquement vers des personnages non connectés et faites d'abord /reload sur votre principal.",
    no_chars_main: "Aucun personnage trouvé. Connectez-vous une fois avec chaque personnage pour que WoW crée leurs dossiers.",
    source: "Source (principal) :",
    targets: "Personnages cibles",
    all: "Tous",
    none: "Aucun",
    filter_hint: "Filtrer …",
    confirm: "Vraiment transférer les paramètres sélectionnés de {source} vers {targets} ?",
    log_partial: "⚠ {char} : {n} fichiers copiés, {failed} en échec (voir ci-dessus)",
    yes_copy: "Oui, copier",
    log_wow_running: "❌ WoW est en cours d'exécution – confirmez qu'aucun personnage cible n'est connecté.",
    log_header: "── {stamp} : copie depuis {source} ──",
    log_backup_failed: "❌ {char} : échec de la sauvegarde ({error}) – ignoré.",
    log_ok: "✔ {char} : {n} fichiers copiés",
    log_copy_err: "❌ {char} : erreur lors de la copie : {error}",
    log_backup_dir: "Sauvegarde des anciens dossiers cibles : {path}",
    cli_reset: "Paramètres réinitialisés : {path}",
    cli_not_setup: "Pas encore configuré – lancez d'abord le programme sans arguments.",
    cli_account_dir: "Dossier du compte : {path}",
    cli_addon_files: "{n} fichiers d'AddOn",
    advanced_btn: "⚙ Paramètres avancés …",
    selection_summary: "Copie {selected} éléments sur {total} (profil « {profile} ») – modifiable dans les paramètres avancés.",
    wow_running_short: "⚠ WoW est en cours d'exécution – voir la remarque lors de la copie",
    wow_running_confirm: "WoW est en cours d'exécution. Ce n'est pas un problème tant qu'aucun des personnages cibles n'est connecté : à la déconnexion ou avec /reload, WoW n'écrit que les fichiers du personnage connecté (et les données du compte). Faites d'abord /reload sur votre principal pour enregistrer ses derniers paramètres, et ne connectez les cibles qu'après la copie.",
    wow_ack: "Aucun des personnages cibles n'est connecté – copier quand même",
    no_targets_hint: "Sélectionnez au moins un personnage cible.",
    choose_title: "Paramètres avancés – que faut-il copier ?",
    back: "← Retour",
    profile: "Profil :",
    save_as: "Enregistrer comme nouveau profil",
    profile_name_hint: "Nom du profil",
    delete_profile: "Supprimer le profil",
    profile_autosave: "Les modifications sont enregistrées automatiquement dans le profil sélectionné.",
    tree_game: "Paramètres du jeu",
    tree_addons: "AddOns",
    whole_file: "(copiable uniquement en entier)",
    selected_count: "{selected} éléments sur {total} sélectionnés",
    copy_now: "Copier …",
    targets_summary: "{targets} personnage(s) cible(s) sélectionné(s)",
    log_merge_err: "❌ {char} : {file} ignoré : {error}",
    backup_note: "Une sauvegarde de chaque dossier cible est créée automatiquement avant la copie.",
    mode_label: "Que faire des paramètres existants de la cible ?",
    mode_merge: "Fusionner : remplacer uniquement les éléments sélectionnés, conserver tout le reste",
    mode_replace: "Remplacer : les fichiers concernés ne contiennent ensuite que la sélection – les autres paramètres existants y sont supprimés",
    cats: [
        ("AddOns activés", "AddOns.txt : quels AddOns sont activés pour le personnage"),
        ("Options d'interface", "config-cache.wtf : paramètres de jeu propres au personnage (CVars)"),
        ("Positions des fenêtres", "layout-local.txt : positions des fenêtres déplacées"),
        ("Chat", "chat-cache.txt : fenêtres de chat, onglets, canaux, couleurs"),
        ("Disposition du mode Édition", "edit-mode-cache-character.txt : disposition du mode Édition active"),
        ("Raccourcis clavier (par personnage)", "bindings-cache.wtf : présent uniquement si des raccourcis propres au personnage sont utilisés"),
        ("Raccourcis de clic", "click-bindings-cache.txt"),
        ("Synthèse vocale", "tts-cache-character.txt"),
        ("Macros du personnage", "macros-cache.txt : ÉCRASE les macros propres au personnage cible"),
    ],
};

#[cfg(test)]
mod tests {
    use super::*;

    fn placeholders(s: &str) -> Vec<String> {
        let mut v: Vec<String> = s.split('{').skip(1).filter_map(|p| p.split_once('}').map(|(k, _)| k.to_string())).collect();
        v.sort();
        v
    }

    #[test]
    fn translations_complete_and_consistent() {
        let en = EN.all();
        for other in [&DE, &FR] {
            for ((name, e), (_, o)) in en.iter().zip(other.all()) {
                assert!(!o.is_empty(), "empty translation: {name}");
                assert_eq!(placeholders(e), placeholders(o), "placeholder mismatch in {name}");
            }
        }
    }

    #[rstest::rstest]
    #[case::posix("de_DE.UTF-8", Some(Lang::De))]
    #[case::bcp47_region("fr-CA", Some(Lang::Fr))]
    #[case::english("en-US", Some(Lang::En))]
    #[case::bare("de", Some(Lang::De))]
    #[case::unsupported("es-ES", None)]
    fn locale_parsing(#[case] code: &str, #[case] expected: Option<Lang>) {
        assert_eq!(Lang::from_code(code), expected);
    }
}
