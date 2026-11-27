# wow-character-config-copy

A small desktop tool that copies World of Warcraft character settings – AddOn settings, enabled AddOns,
chat, interface options, Edit Mode layout, key bindings, … – from your main character to any number of
other characters.

- Pick the target characters, then choose **exactly what to copy in a tree**:
  - **Game settings** → each file, and each single interface option (CVar) of config-cache.wtf
  - **AddOns** → each AddOn → each saved variable → each top-level entry (e.g. a single profile)
- When copying you decide how to treat the target's existing settings:
  - **Merge** – only the selected parts are replaced, everything else in the target stays as it is.
  - **Replace** – affected files contain only the selected parts afterwards; other settings in those files are deleted.
- Selections are stored as **profiles**. The "default" profile is used and saved automatically;
  create more profiles (e.g. "only UI", "everything") and switch between them.

The UI is available in **English**, **German** and **French**. The language follows your operating
system by default and can be changed in the settings.

## Download

Ready-to-use builds for **Linux**, **Windows** and **macOS** are attached to every
[release](https://github.com/AnnaDamm/wow-character-config-copy/releases).
Unpack the archive and start wow-character-config-copy (.exe on Windows).

- macOS: pick macos-arm64 for Apple Silicon (M1 and newer) or macos-x86_64 for Intel Macs.
  The binary is not signed. On first start, right-click → Open, or run
  xattr -d com.apple.quarantine wow-character-config-copy in a terminal.
- Linux: use the **AppImage** – make it executable (chmod +x) and start it. To get a start menu
  entry (KDE Plasma, GNOME, …), run packaging/linux/install-local.sh path/to/the.AppImage from a
  checkout of this repository; it copies the AppImage to ~/Applications and adds the menu entry.
  The tar.gz with the plain binary is available as well.

## Build from source

Requires [Rust](https://rustup.rs) (stable).

    cargo build --release
    ./target/release/wow-character-config-copy           # GUI
    ./target/release/wow-character-config-copy --list    # list detected characters
    ./target/release/wow-character-config-copy --reset   # discard settings and run the setup again
    ./target/release/wow-character-config-copy --check   # diagnostics: verify all AddOn files can be parsed

    # Linux: build an AppImage and install it with a start menu entry
    packaging/linux/build-appimage.sh      # builds + packs -> target/wow-character-config-copy-x86_64.AppImage
    packaging/linux/install-local.sh       # -> ~/Applications + start menu entry

## Setup

On first start (or via **⚙ Settings**) you choose:

1. the **WoW installation folder** via a folder dialog (the folder that contains \_retail\_, \_classic\_, \_forever\_ …),
2. the **game version** and your **account**,
3. your **main character** (the source),
4. the **language** (automatic by default).

The settings are stored in your user profile, never inside the project folder:

| OS | Path |
|---|---|
| Linux | ~/.config/wow-character-config-copy/config.toml |
| Windows | %APPDATA%\wow-character-config-copy\config.toml |
| macOS | ~/Library/Application Support/wow-character-config-copy/config.toml |

Copy profiles are stored next to it in profiles.toml.

## What gets copied?

Per character (WTF/Account/<ACCOUNT>/<Realm>/<Character>/):

| File | Content |
|---|---|
| SavedVariables/*.lua | per-character AddOn settings (selectable one by one) |
| AddOns.txt | which AddOns are enabled |
| config-cache.wtf | character-specific interface options |
| layout-local.txt | window positions |
| chat-cache.txt | chat windows, tabs, channels |
| edit-mode-cache-character.txt | active Edit Mode layout |
| bindings-cache.wtf, click-bindings-cache.txt | key bindings / click bindings |
| tts-cache-character.txt | text-to-speech settings |
| macros-cache.txt | character macros (off by default) |

**Not** copied: Config.wtf (graphics and server settings), cache.md5, \*.old, \*.bak.
Account-wide data (WTF/Account/<ACCOUNT>/SavedVariables) is shared by all characters anyway.

Before copying, the complete target folder is backed up to the user data directory, e.g.
~/.local/share/wow-character-config-copy/backups/<timestamp>/ on Linux.

## Important

- **WoW running?** WoW keeps the settings in memory and writes the files of the *logged-in*
  character (and account-wide data) on logout or /reload. Copying to other characters is therefore fine
  while you are logged in on your main – type /reload first so the main's latest settings are on disk,
  and log in to the targets only after copying. The tool detects a running WoW (Windows, macOS, Linux
  incl. Wine/Proton) and asks you to confirm that no target character is logged in.
- **AddOns with progress data:** some AddOns store not only settings but also progress per character
  (e.g. quest trackers). Deselect those files in the right column.
- Characters only show up after you have logged in with them at least once.
- **Action bar contents** (which spell sits on which button) are stored on Blizzard's servers, not in the
  WTF folder, so no external tool can copy them. Key bindings are usually account-wide
  (WTF/Account/<ACCOUNT>/bindings-cache.wtf) and therefore already shared by all characters.
  To copy action bars, use an in-game AddOn such as Myslot.
- AddOn tables with more than 300 top-level entries can only be selected as a whole.

## Sources

- warcraft.wiki.gg – "Saving variables between game sessions"
- Blizzard forums – "WOW: Forever – Moving your beta setup to live" (us.forums.blizzard.com/en/wow/t/2386497)

## License

MIT – see [LICENSE](LICENSE).

## Disclaimer

This is an unofficial fan project and is not affiliated with or endorsed by Blizzard Entertainment.
World of Warcraft and Blizzard Entertainment are trademarks or registered trademarks of Blizzard Entertainment, Inc.

## Creating a release (maintainers)

Create a release on GitHub (e.g. tag v0.1.0) and leave the description empty. The Release workflow then

- builds the tool for Linux (AppImage + tar.gz), Windows and macOS and attaches the files to the release,
- writes the release notes from the commits since the previous release.

If you write release notes yourself, they are kept as they are. To regenerate the notes of a release,
run the **Changelog** workflow manually (Actions → Changelog → Run workflow) with the tag.

Optional: AI-written release notes via GitHub Copilot. Create a fine-grained personal access token
with the "Copilot Requests" permission (requires a GitHub Copilot plan; the free plan has a monthly
quota) and store it as repository secret COPILOT_PAT. Without the secret – or if Copilot fails – the
notes are a plain list of the commit subjects.
