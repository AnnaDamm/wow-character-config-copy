// Hide the console window on Windows release builds.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod app;
mod config;
mod i18n;
mod luasv;
mod selection;
mod wow;

use i18n::{f, t};

fn main() -> eframe::Result {
    let args: Vec<String> = std::env::args().collect();
    i18n::apply(config::Config::load_raw().and_then(|c| c.language).as_deref());

    if args.iter().any(|a| a == "--reset") {
        let _ = std::fs::remove_file(config::config_path());
        println!("{}", f(t().cli_reset, &[("path", &config::config_path().display())]));
    }
    if args.iter().any(|a| a == "--list") {
        let Some(cfg) = config::Config::load() else {
            println!("{}", t().cli_not_setup);
            return Ok(());
        };
        println!("{}", f(t().cli_account_dir, &[("path", &cfg.account_dir().display())]));
        for c in wow::find_characters(&cfg.account_dir()) {
            let n = wow::saved_variable_files(&c).len();
            println!("  {:<28} {}", c.display(), f(t().cli_addon_files, &[("n", &n)]));
        }
        return Ok(());
    }

    if args.iter().any(|a| a == "--check") {
        // Diagnostics: can every SavedVariables file be parsed (and re-merged)?
        let Some(cfg) = config::Config::load() else {
            println!("{}", t().cli_not_setup);
            return Ok(());
        };
        let (mut ok, mut bad) = (0, 0);
        for c in wow::find_characters(&cfg.account_dir()) {
            for file in wow::saved_variable_files(&c) {
                let text = std::fs::read_to_string(c.path.join("SavedVariables").join(&file)).unwrap_or_default();
                let res = luasv::parse(&text).and_then(|sv| {
                    let all = sv.vars.iter().map(|v| (v.name.clone(), luasv::VarSel::Full)).collect();
                    let merged = luasv::merge(&sv, &luasv::SvFile::default(), &all);
                    luasv::parse(&merged).map(|m| (sv.vars.len(), m.vars.len()))
                });
                match res {
                    Ok((a, b)) if a == b => ok += 1,
                    Ok((a, b)) => { bad += 1; println!("MISMATCH {} {file}: {a} vs {b} vars", c.display()); }
                    Err(e) => { bad += 1; println!("ERROR {} {file}: {e}", c.display()); }
                }
            }
        }
        println!("{ok} ok, {bad} failed");
        return Ok(());
    }
    let options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_inner_size([1000.0, 640.0])
            .with_title(t().app_title)
            // Must match the .desktop file name so Plasma/GNOME show the right icon and entry.
            .with_app_id("wow-character-config-copy")
            .with_icon(
                eframe::icon_data::from_png_bytes(include_bytes!("../packaging/linux/wow-character-config-copy.png"))
                    .unwrap_or_default(),
            ),
        ..Default::default()
    };
    eframe::run_native("wow-character-config-copy", options, Box::new(|_cc| Ok(Box::new(app::WowApp::new()))))
}
