use crate::catalog::{build_fallen_catalog, build_github_gems_catalog};
use crate::models::{
    is_newer_version, normalize_ver, AppConfig, AppSource, BgMessage, CatalogSource,
    GithubReleaseInfo, InstalledApp, TrackedGithubApp,
};
use serde::Deserialize;
use std::collections::{HashMap, HashSet};
use std::io::{Read, Write};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::mpsc::Sender;
use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ, KEY_WOW64_32KEY};
use winreg::RegKey;

const CREATE_NO_WINDOW: u32 = 0x08000000;

pub fn winget_exe() -> PathBuf {
    if let Ok(local) = std::env::var("LOCALAPPDATA") {
        let p = PathBuf::from(local)
            .join("Microsoft")
            .join("WindowsApps")
            .join("winget.exe");
        if p.exists() {
            return p;
        }
    }
    PathBuf::from("winget.exe")
}

pub fn normalize_github_repo_input(raw: &str) -> Option<String> {
    let mut s = raw.trim().trim_end_matches('/').to_string();
    if s.is_empty() {
        return None;
    }
    for prefix in [
        "https://github.com/",
        "http://github.com/",
        "github.com/",
        "www.github.com/",
    ] {
        if let Some(rest) = s.strip_prefix(prefix) {
            s = rest.to_string();
            break;
        }
    }
    let parts: Vec<&str> = s.split('/').filter(|p| !p.is_empty()).collect();
    if parts.len() >= 2 {
        Some(format!("{}/{}", parts[0], parts[1].trim_end_matches(".git")))
    } else {
        None
    }
}

pub fn scan_all_apps_and_updates(cfg: AppConfig, tx: Sender<BgMessage>, ctx: egui::Context) {
    let send = |msg: BgMessage| {
        let _ = tx.send(msg);
        ctx.request_repaint();
    };

    send(BgMessage::AppsScanProgress(
        "Scanare Registru Windows & aplicații locale...".into(),
    ));

    // 1. Fast Registry scan for all installed apps
    let reg_apps = scan_registry_apps();

    // 2. Winget list + upgrade scan
    send(BgMessage::AppsScanProgress(
        "Verificare pachete și update-uri prin winget...".into(),
    ));
    let (winget_upgrades, winget_all_ids, winget_all_rows) = scan_winget_packages();

    // 3. Collect all GitHub repos to query (Fallen + Gems + Custom + Tracked)
    send(BgMessage::AppsScanProgress(
        "Verificare GitHub Releases online...".into(),
    ));
    let fallen_cat = build_fallen_catalog();
    let gems_cat = build_github_gems_catalog(&cfg.custom_repos);

    let mut repos_to_check: Vec<String> = Vec::new();
    let mut seen_repos = HashSet::new();
    for item in fallen_cat.iter().chain(gems_cat.iter()) {
        if let CatalogSource::GitHub { repo, .. } = &item.source {
            if seen_repos.insert(repo.to_lowercase()) {
                repos_to_check.push(repo.clone());
            }
        }
    }
    for repo in cfg.tracked_github.keys() {
        if seen_repos.insert(repo.to_lowercase()) {
            repos_to_check.push(repo.clone());
        }
    }

    let gh_releases = fetch_github_releases_parallel(&repos_to_check);

    // 4. Merge into unified InstalledApp list
    let mut installed_map: HashMap<String, InstalledApp> = HashMap::new();

    // 4a. Add winget packages (best metadata for upgradeable apps)
    for row in winget_all_rows {
        let upg = winget_upgrades.get(&row.id.to_lowercase());
        let avail = upg.and_then(|u| u.available.clone()).or(row.available);
        installed_map.insert(
            format!("winget:{}", row.id.to_lowercase()),
            InstalledApp {
                id: row.id.clone(),
                name: row.name,
                publisher: String::new(),
                installed_version: row.version,
                available_version: avail,
                source: AppSource::Winget,
                github_repo: None,
                download_url: None,
                asset_name: None,
                install_location: None,
                exe_path: None,
            },
        );
    }

    // Ensure any winget upgrade row that wasn't in winget_all_rows is still included
    for (id_low, u) in &winget_upgrades {
        let key = format!("winget:{id_low}");
        installed_map.entry(key).or_insert_with(|| InstalledApp {
            id: u.id.clone(),
            name: u.name.clone(),
            publisher: String::new(),
            installed_version: u.version.clone(),
            available_version: u.available.clone(),
            source: AppSource::Winget,
            github_repo: None,
            download_url: None,
            asset_name: None,
            install_location: None,
            exe_path: None,
        });
    }

    // 4b. Add Registry apps that aren't already represented by winget (matched by normalized name)
    let mut existing_names: HashSet<String> = installed_map
        .values()
        .map(|a| simplify_name(&a.name))
        .collect();

    for r in &reg_apps {
        let sname = simplify_name(&r.name);
        if sname.is_empty() || existing_names.contains(&sname) {
            continue;
        }
        existing_names.insert(sname);
        installed_map.insert(format!("reg:{}", r.id), r.clone());
    }

    // 4c. Detect local Fallen apps + Tracked/Apps-folder/Registry GitHub apps & attach latest GitHub release!
    let mut local_github_apps: HashMap<String, (String, Option<String>, Option<String>)> =
        HashMap::new();
    for item in fallen_cat.iter().chain(gems_cat.iter()) {
        if let CatalogSource::GitHub {
            repo,
            local_folder_hint,
            exe_hint,
        } = &item.source
        {
            if let Some((local_ver, loc_dir, exe_p)) = detect_local_github_app(
                repo,
                &item.name,
                local_folder_hint.as_deref(),
                exe_hint.as_deref(),
                &cfg,
                &reg_apps,
            ) {
                local_github_apps.insert(
                    repo.to_lowercase(),
                    (local_ver.clone(), loc_dir.clone(), exe_p.clone()),
                );
                let rel = gh_releases.get(&repo.to_lowercase());
                let avail = rel.and_then(|r| {
                    if is_newer_version(&local_ver, &r.tag_name) {
                        Some(r.tag_name.clone())
                    } else {
                        None
                    }
                });

                // HUDI uses its own dedicated SHA-256 self-updater in the sidebar, so skip it from generic app updates
                if repo.eq_ignore_ascii_case(crate::updater::HUDI_REPO) {
                    continue;
                }

                // Replace duplicate registry/winget entry if same app name so we don't list twice
                let sname = simplify_name(&item.name);
                installed_map.retain(|k, v| !(k.starts_with("reg:") && simplify_name(&v.name) == sname));

                installed_map.insert(
                    format!("gh:{}", repo.to_lowercase()),
                    InstalledApp {
                        id: format!("gh:{repo}"),
                        name: item.name.clone(),
                        publisher: repo.split('/').next().unwrap_or("GitHub").to_string(),
                        installed_version: local_ver,
                        available_version: avail,
                        source: AppSource::GitHub,
                        github_repo: Some(repo.clone()),
                        download_url: rel.and_then(|r| r.download_url.clone()),
                        asset_name: rel.and_then(|r| r.asset_name.clone()),
                        install_location: loc_dir,
                        exe_path: exe_p,
                    },
                );
            }
        }
    }

    let mut list: Vec<InstalledApp> = installed_map.into_values().collect();
    list.sort_by(|a, b| {
        b.has_update()
            .cmp(&a.has_update())
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });

    send(BgMessage::AppsReady {
        installed: list,
        registry_apps: reg_apps,
        github_releases: gh_releases,
        local_github_apps,
        winget_installed_ids: winget_all_ids,
    });
}

fn simplify_name(s: &str) -> String {
    s.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(|c| c.to_lowercase())
        .collect()
}

pub fn is_winget_catalog_installed(
    package_id: &str,
    item_name: &str,
    winget_ids: &HashSet<String>,
    reg_apps: &[InstalledApp],
) -> Option<String> {
    let pkg_low = package_id.to_lowercase();
    let pkg_dot = format!("{pkg_low}.");

    // 1. Check winget IDs (exact, locale/variant sub-IDs like `mozilla.firefox.en-us`, or `…` truncated IDs)
    for wid in winget_ids {
        if wid == &pkg_low || wid.starts_with(&pkg_dot) {
            return Some(String::new());
        }
        if let Some(prefix) = wid.strip_suffix('…') {
            if prefix.len() >= 10 && pkg_low.starts_with(prefix) {
                return Some(String::new());
            }
        }
    }

    // 2. Check Windows Registry Uninstall entries by well-known names & exact prefixes
    for r in reg_apps {
        let dn = r.name.to_lowercase();
        let matched = match pkg_low.as_str() {
            "google.chrome" => dn == "google chrome" || dn.starts_with("google chrome "),
            "brave.brave" => dn == "brave" || dn.starts_with("brave "),
            "mozilla.firefox" => dn.starts_with("mozilla firefox"),
            "7zip.7zip" => dn.starts_with("7-zip"),
            "rarlab.winrar" => dn.starts_with("winrar"),
            "voidtools.everything" => dn == "everything" || dn.starts_with("everything "),
            "notepad++.notepad++" => dn.starts_with("notepad++"),
            "microsoft.powertoys" => dn.contains("powertoys"),
            "qbittorrent.qbittorrent" => dn.starts_with("qbittorrent"),
            "rufus.rufus" => dn.starts_with("rufus"),
            "sharex.sharex" => dn.starts_with("sharex"),
            "antibodysoftware.wiztree" => dn.starts_with("wiztree"),
            "cpuid.cpu-z" => dn.contains("cpu-z"),
            "techpowerup.gpu-z" => dn.contains("gpu-z"),
            "realix.hwinfo" => dn.starts_with("hwinfo"),
            "videolan.vlc" => dn == "vlc" || dn.starts_with("vlc media player"),
            "daum.potplayer" => dn.starts_with("potplayer"),
            "stremio.stremio" => dn.starts_with("stremio"),
            "spotify.spotify" => dn == "spotify" || dn.starts_with("spotify "),
            "dotpdn.paintdotnet" => dn.starts_with("paint.net"),
            "irfanskiljan.irfanview" => dn.starts_with("irfanview"),
            "obsproject.obsstudio" => dn.starts_with("obs studio"),
            "telegram.telegramdesktop" => dn.starts_with("telegram desktop"),
            "discord.discord" => dn == "discord" || dn.starts_with("discord "),
            "valve.steam" => dn == "steam",
            "epicgames.epicgameslauncher" => dn.starts_with("epic games launcher"),
            "microsoft.vcredist.2015+.x64" => {
                dn.contains("visual c++")
                    && (dn.contains("2015") || dn.contains("2022") || dn.contains("v14"))
                    && dn.contains("x64")
            }
            "microsoft.dotnet.desktopruntime.8" => {
                dn.contains("windows desktop runtime") && dn.contains("8.")
            }
            "git.git" => dn == "git" || dn.starts_with("git version "),
            "microsoft.visualstudiocode" => dn.starts_with("microsoft visual studio code"),
            _ => {
                let iname = item_name.to_lowercase();
                dn == iname || dn.starts_with(&format!("{iname} "))
            }
        };

        if matched {
            let v = if r.installed_version == "-" {
                String::new()
            } else {
                r.installed_version.clone()
            };
            return Some(v);
        }
    }

    // 3. Special Registry / filesystem checks (e.g. Steam installed on D:\ / E:\ drive, Git in Program Files)
    if pkg_low == "valve.steam" && is_steam_installed() {
        return Some(String::new());
    }
    if pkg_low == "git.git" && Path::new(r"C:\Program Files\Git\cmd\git.exe").exists() {
        return Some(String::new());
    }

    None
}

fn is_steam_installed() -> bool {
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    if let Ok(st) = hkcu.open_subkey_with_flags(r"Software\Valve\Steam", KEY_READ) {
        if let Ok(exe) = st.get_value::<String, _>("SteamExe") {
            if !exe.trim().is_empty() && Path::new(exe.trim()).exists() {
                return true;
            }
        }
    }
    Path::new(r"C:\Program Files (x86)\Steam\steam.exe").exists()
}

pub fn detect_local_github_app(
    repo: &str,
    app_name: &str,
    folder_hint: Option<&str>,
    exe_hint: Option<&str>,
    cfg: &AppConfig,
    reg_apps: &[InstalledApp],
) -> Option<(String, Option<String>, Option<String>)> {
    // 1. Check user-tracked config first
    for (k, tracked) in &cfg.tracked_github {
        if k.eq_ignore_ascii_case(repo) {
            let exists = tracked
                .exe_path
                .as_deref()
                .map(|p| Path::new(p).exists())
                .or_else(|| tracked.install_dir.as_deref().map(|d| Path::new(d).exists()))
                .unwrap_or(true);
            if exists {
                return Some((
                    tracked.installed_version.clone(),
                    tracked.install_dir.clone(),
                    tracked.exe_path.clone(),
                ));
            }
        }
    }

    let home = PathBuf::from(std::env::var("USERPROFILE").unwrap_or_else(|_| r"C:\Users\pirle".into()));
    let repo_short = repo.split('/').last().unwrap_or(app_name);

    let mut candidate_dirs = Vec::new();
    if let Some(h) = folder_hint {
        candidate_dirs.push(home.join(h));
    }
    candidate_dirs.push(home.join("Apps").join(repo_short));
    candidate_dirs.push(home.join("Apps").join(app_name));
    candidate_dirs.push(home.join(repo_short));

    if let Ok(local_app) = std::env::var("LOCALAPPDATA") {
        let programs = PathBuf::from(&local_app).join("Programs");
        candidate_dirs.push(programs.join(repo_short));
        candidate_dirs.push(programs.join(app_name));
    }

    for dir in candidate_dirs {
        if !dir.exists() {
            continue;
        }
        let found_exe = exe_hint
            .map(|e| dir.join(e))
            .filter(|p| p.exists())
            .or_else(|| find_first_exe(&dir));

        let ver = extract_version_from_folder(&dir, found_exe.as_deref())
            .unwrap_or_else(|| "local".to_string());

        return Some((
            ver,
            Some(dir.to_string_lossy().to_string()),
            found_exe.map(|p| p.to_string_lossy().to_string()),
        ));
    }

    // 3. Check Windows Registry Uninstall entries (catches MSI/InnoSetup installs like ZapFast, ytm-rs, RustDesk, LocalSend!)
    let name_low = app_name.to_lowercase();
    let short_low = repo_short.to_lowercase();
    for r in reg_apps {
        let dn = r.name.to_lowercase();
        let is_match = dn == name_low
            || dn == short_low
            || dn.starts_with(&format!("{name_low} "))
            || dn.starts_with(&format!("{short_low} "))
            || (name_low == "artcraft launcher" && dn.contains("craft launcher"))
            || (name_low == "fancontrol" && dn.starts_with("fan control"));
        if is_match {
            let ver = if r.installed_version != "-" && !r.installed_version.is_empty() {
                r.installed_version.clone()
            } else {
                parse_version_token_from_text(&r.name).unwrap_or_else(|| "local".to_string())
            };
            return Some((ver, r.install_location.clone(), r.exe_path.clone()));
        }
    }

    None
}

fn find_first_exe(dir: &Path) -> Option<PathBuf> {
    let entries = std::fs::read_dir(dir).ok()?;
    for e in entries.flatten() {
        let p = e.path();
        if p.is_file() {
            if let Some(ext) = p.extension() {
                if ext.eq_ignore_ascii_case("exe") {
                    let name = p.file_name()?.to_string_lossy().to_lowercase();
                    if !name.contains("unins") && !name.contains("crash") {
                        return Some(p);
                    }
                }
            }
        }
    }
    None
}

pub fn read_exe_file_version(exe_path: &Path) -> Option<String> {
    let p_str = exe_path.to_string_lossy().replace('\'', "''");
    let cmd = format!(
        "$i = (Get-Item -LiteralPath '{p_str}').VersionInfo; if ($i.ProductVersion) {{ $i.ProductVersion }} else {{ $i.FileVersion }}"
    );
    let out = Command::new("powershell.exe")
        .args(["-NoProfile", "-ExecutionPolicy", "Bypass", "-Command", &cmd])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .ok()?;
    let v = String::from_utf8_lossy(&out.stdout).trim().to_string();
    let v_clean = v.split('+').next().unwrap_or(&v).trim().to_string();
    if v_clean.is_empty() || v_clean == "0.0.0.0" {
        None
    } else {
        Some(v_clean)
    }
}

fn extract_version_from_folder(dir: &Path, exe: Option<&Path>) -> Option<String> {
    // Check text/manifest/csproj files in dir and parent/sibling _sursa
    let mut doc_candidates = vec![
        dir.join("README.txt"),
        dir.join("CITESTE-MA.txt"),
        dir.join("README.md"),
        dir.join("_sursa").join("ro.fallen.deck.sdPlugin").join("manifest.json"),
    ];
    let sursa = dir.join("_sursa");
    if let Ok(rd) = std::fs::read_dir(&sursa) {
        for entry in rd.flatten() {
            let p = entry.path();
            if p.extension().map(|e| e == "csproj").unwrap_or(false) {
                doc_candidates.push(p);
            }
        }
        doc_candidates.push(sursa.join("README.md"));
        doc_candidates.push(sursa.join("CITESTE-MA.txt"));
    }

    for doc in doc_candidates {
        if let Ok(txt) = std::fs::read_to_string(&doc) {
            if let Some(v) = parse_version_token_from_text(&txt) {
                return Some(v);
            }
        }
    }

    if let Some(exe_path) = exe {
        if let Some(v) = read_exe_file_version(exe_path) {
            return Some(v);
        }
    }

    None
}

fn parse_version_token_from_text(txt: &str) -> Option<String> {
    // 1. <Version>X.Y.Z</Version> in csproj
    if let Some(idx) = txt.find("<Version>") {
        let rest = &txt[idx + 9..];
        if let Some(end) = rest.find("</Version>") {
            let v = rest[..end].trim();
            if !v.is_empty() {
                return Some(v.to_string());
            }
        }
    }
    // 2. "Version": "X.Y.Z" in manifest.json
    if let Some(idx) = txt.find("\"Version\"") {
        let rest = &txt[idx + 9..];
        if let Some(colon) = rest.find(':') {
            let after = rest[colon + 1..].trim_start();
            if let Some(stripped) = after.strip_prefix('"') {
                if let Some(endq) = stripped.find('"') {
                    let v = stripped[..endq].trim();
                    if v.chars().next().map(|c| c.is_ascii_digit()).unwrap_or(false) {
                        return Some(v.to_string());
                    }
                }
            }
        }
    }
    // 3. First 6 lines of README / CITESTE-MA: e.g. "FallenSec v1.5", "FallenLight 2.1.1", "versiunea 1.9.1"
    for line in txt.lines().take(6) {
        for raw_word in line.split(|c: char| c.is_whitespace() || c == '(' || c == ')' || c == '-') {
            let w = raw_word.trim_matches(|c: char| c == ',' || c == ':' || c == ';');
            let w_num = w.strip_prefix('v').or_else(|| w.strip_prefix('V')).unwrap_or(w);
            if w_num.contains('.')
                && w_num.chars().next().map(|c| c.is_ascii_digit()).unwrap_or(false)
                && w_num.chars().all(|c| c.is_ascii_digit() || c == '.')
            {
                // Skip years like 2026 or Windows 10/11
                if !w_num.starts_with("202") && w_num != "10.0" {
                    return Some(w_num.to_string());
                }
            }
        }
    }
    None
}

pub fn scan_registry_apps() -> Vec<InstalledApp> {
    let mut apps = Vec::new();
    let roots = [
        (HKEY_LOCAL_MACHINE, r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall", KEY_READ),
        (
            HKEY_LOCAL_MACHINE,
            r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall",
            KEY_READ | KEY_WOW64_32KEY,
        ),
        (HKEY_CURRENT_USER, r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall", KEY_READ),
    ];

    for (hive, path, flags) in roots {
        let pre = RegKey::predef(hive);
        let Ok(uninst) = pre.open_subkey_with_flags(path, flags) else {
            continue;
        };
        for key_name in uninst.enum_keys().flatten() {
            let Ok(sub) = uninst.open_subkey_with_flags(&key_name, flags) else {
                continue;
            };
            let sys_comp: u32 = sub.get_value("SystemComponent").unwrap_or(0);
            if sys_comp == 1 {
                continue;
            }
            let release_type: String = sub.get_value("ReleaseType").unwrap_or_default();
            if release_type.contains("Update") || release_type.contains("Hotfix") {
                continue;
            }
            let parent: String = sub.get_value("ParentKeyName").unwrap_or_default();
            if !parent.is_empty() {
                continue;
            }
            let name: String = sub.get_value("DisplayName").unwrap_or_default();
            let name = name.trim().to_string();
            if name.is_empty() {
                continue;
            }
            let ver: String = sub.get_value("DisplayVersion").unwrap_or_default();
            let pub_name: String = sub.get_value("Publisher").unwrap_or_default();
            let loc: String = sub.get_value("InstallLocation").unwrap_or_default();
            let icon_raw: String = sub.get_value("DisplayIcon").unwrap_or_default();

            let icon_exe = clean_icon_exe_path(&icon_raw);
            let final_loc = if !loc.trim().is_empty() {
                Some(loc.trim().to_string())
            } else {
                icon_exe
                    .as_deref()
                    .and_then(|e| Path::new(e).parent())
                    .map(|p| p.to_string_lossy().to_string())
            };

            apps.push(InstalledApp {
                id: key_name,
                name,
                publisher: pub_name.trim().to_string(),
                installed_version: if ver.trim().is_empty() {
                    "-".into()
                } else {
                    ver.trim().to_string()
                },
                available_version: None,
                source: AppSource::Registry,
                github_repo: None,
                download_url: None,
                asset_name: None,
                install_location: final_loc,
                exe_path: icon_exe,
            });
        }
    }
    apps
}

fn clean_icon_exe_path(raw: &str) -> Option<String> {
    let s = raw.trim().trim_matches('"');
    let before_comma = s.split(',').next().unwrap_or(s).trim().trim_matches('"');
    if before_comma.to_lowercase().ends_with(".exe") && Path::new(before_comma).exists() {
        Some(before_comma.to_string())
    } else {
        None
    }
}

#[derive(Clone, Debug)]
struct WingetRow {
    name: String,
    id: String,
    version: String,
    available: Option<String>,
}

fn scan_winget_packages() -> (HashMap<String, WingetRow>, HashSet<String>, Vec<WingetRow>) {
    let wg = winget_exe();

    // Run `winget list` (which ALREADY includes the `Available` version column when an update exists!)
    let list_out = Command::new(&wg)
        .args([
            "list",
            "--accept-source-agreements",
            "--disable-interactivity",
        ])
        .creation_flags(CREATE_NO_WINDOW)
        .output();

    let mut all_rows = Vec::new();
    let mut all_ids = HashSet::new();
    let mut upgrades = HashMap::new();

    if let Ok(out) = list_out {
        let text = String::from_utf8_lossy(&out.stdout);
        for row in parse_winget_table(&text) {
            all_ids.insert(row.id.to_lowercase());
            if row.available.is_some() {
                upgrades.insert(row.id.to_lowercase(), row.clone());
            }
            all_rows.push(row);
        }
    }

    // Also run `winget upgrade --include-unknown` to catch apps with unknown version numbers that have updates
    if let Ok(upg_out) = Command::new(&wg)
        .args([
            "upgrade",
            "--include-unknown",
            "--accept-source-agreements",
            "--disable-interactivity",
        ])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
    {
        let text = String::from_utf8_lossy(&upg_out.stdout);
        for row in parse_winget_table(&text) {
            if row.available.is_some() {
                all_ids.insert(row.id.to_lowercase());
                upgrades.insert(row.id.to_lowercase(), row);
            }
        }
    }

    (upgrades, all_ids, all_rows)
}

fn parse_winget_table(raw: &str) -> Vec<WingetRow> {
    let clean_lines: Vec<&str> = raw
        .lines()
        .map(|l| l.rsplit('\r').next().unwrap_or(l))
        .collect();

    // Locate dashed separator line
    let Some(sep_idx) = clean_lines.iter().position(|l| {
        let trimmed = l.trim();
        trimmed.len() >= 25 && trimmed.chars().all(|c| c == '-')
    }) else {
        return Vec::new();
    };
    if sep_idx == 0 {
        return Vec::new();
    }

    let header = clean_lines[sep_idx - 1];
    let col_starts = detect_header_columns(header);
    if col_starts.len() < 3 {
        return Vec::new();
    }

    let mut rows = Vec::new();
    for &line in &clean_lines[sep_idx + 1..] {
        let t = line.trim();
        if t.is_empty() {
            continue;
        }
        // Skip summary footer lines like "12 upgrades available." or "12 actualizări disponibile."
        if t.ends_with('.') && !t.contains("  ") {
            continue;
        }
        let c0 = slice_chars(line, col_starts[0], col_starts.get(1).copied());
        let c1 = slice_chars(line, col_starts[1], col_starts.get(2).copied());
        let c2 = slice_chars(line, col_starts[2], col_starts.get(3).copied());
        let c3 = if col_starts.len() >= 4 {
            slice_chars(line, col_starts[3], col_starts.get(4).copied())
        } else {
            String::new()
        };

        if c0.is_empty() || c1.is_empty() || c1.contains(' ') {
            continue;
        }

        // Ignore noisy MSIX system stubs (`ARP\...` or `MSIX\Microsoft.Windows...`) unless it's a real package ID
        if c1.starts_with("MSIX\\Microsoft.") || c1.starts_with("ARP\\") {
            continue;
        }

        let avail = if !c3.is_empty() && c3 != "winget" && c3 != "msstore" {
            Some(c3)
        } else {
            None
        };

        rows.push(WingetRow {
            name: c0,
            id: c1,
            version: if c2.is_empty() { "-".into() } else { c2 },
            available: avail,
        });
    }

    rows
}

fn detect_header_columns(header: &str) -> Vec<usize> {
    let chars: Vec<char> = header.chars().collect();
    let mut starts = Vec::new();
    let mut in_word = false;
    let mut space_run = 0usize;

    for (i, &ch) in chars.iter().enumerate() {
        if ch.is_whitespace() {
            space_run += 1;
            if space_run >= 2 {
                in_word = false;
            }
        } else {
            if !in_word {
                starts.push(i);
                in_word = true;
            }
            space_run = 0;
        }
    }
    starts
}

fn slice_chars(s: &str, start: usize, end: Option<usize>) -> String {
    let iter = s.chars().skip(start);
    let collected: String = match end {
        Some(e) if e > start => iter.take(e - start).collect(),
        _ => iter.collect(),
    };
    collected.trim().to_string()
}

#[derive(Deserialize)]
struct GhReleaseDto {
    #[serde(default)]
    tag_name: String,
    #[serde(default)]
    html_url: String,
    #[serde(default)]
    published_at: String,
    #[serde(default)]
    assets: Vec<GhAssetDto>,
}

#[derive(Deserialize)]
struct GhAssetDto {
    #[serde(default)]
    name: String,
    #[serde(default)]
    browser_download_url: String,
}

pub fn fetch_single_github_release(repo: &str) -> Option<GithubReleaseInfo> {
    let agent = crate::updater::build_https_agent(6, 10);

    let latest_url = format!("https://api.github.com/repos/{repo}/releases/latest");
    let dto: GhReleaseDto = match agent
        .get(&latest_url)
        .set("Accept", "application/vnd.github+json")
        .call()
    {
        Ok(resp) => resp.into_json::<GhReleaseDto>().ok()?,
        Err(_) => {
            // Fallback to /releases?per_page=3 for repos using pre-releases!
            let list_url = format!("https://api.github.com/repos/{repo}/releases?per_page=3");
            let resp = agent
                .get(&list_url)
                .set("Accept", "application/vnd.github+json")
                .call()
                .ok()?;
            let mut vec = resp.into_json::<Vec<GhReleaseDto>>().ok()?;
            if vec.is_empty() {
                return None;
            }
            vec.remove(0)
        }
    };

    if dto.tag_name.is_empty() {
        return None;
    }

    let best = pick_best_windows_asset(&dto.assets);
    Some(GithubReleaseInfo {
        repo: repo.to_string(),
        tag_name: dto.tag_name,
        html_url: dto.html_url,
        download_url: best.as_ref().map(|a| a.browser_download_url.clone()),
        asset_name: best.map(|a| a.name),
        published_at: dto.published_at.chars().take(10).collect(),
    })
}

fn fetch_github_releases_parallel(repos: &[String]) -> HashMap<String, GithubReleaseInfo> {
    let mut results = HashMap::new();
    let chunk_size = 6;
    for chunk in repos.chunks(chunk_size) {
        let mut handles = Vec::new();
        for repo in chunk {
            let r = repo.clone();
            handles.push(std::thread::spawn(move || {
                let info = fetch_single_github_release(&r);
                (r.to_lowercase(), info)
            }));
        }
        for h in handles {
            if let Ok((k, Some(info))) = h.join() {
                results.insert(k, info);
            }
        }
    }
    results
}

fn pick_best_windows_asset(assets: &[GhAssetDto]) -> Option<GhAssetDto> {
    let mut scored: Vec<(i32, &GhAssetDto)> = Vec::new();

    for a in assets {
        let n = a.name.to_lowercase();
        // Exclude checksums, signatures, other OSes, and ARM builds
        if n.ends_with(".sha256")
            || n.ends_with(".sha512")
            || n.ends_with(".sig")
            || n.ends_with(".asc")
            || n.ends_with(".blockmap")
            || n.ends_with(".yml")
            || n.ends_with(".yaml")
            || n.ends_with(".pdb")
            || n.ends_with(".dmg")
            || n.ends_with(".appimage")
            || n.ends_with(".deb")
            || n.ends_with(".rpm")
            || n.ends_with(".apk")
            || n.ends_with(".tar.gz")
            || n.ends_with(".tar.xz")
            || n.contains("macos")
            || n.contains("darwin")
            || n.contains("linux")
            || n.contains("android")
            || n.contains("aarch64")
            || n.contains("arm64")
        {
            continue;
        }

        let mut score = 0;
        if n.ends_with(".msi") || (n.ends_with(".exe") && (n.contains("setup") || n.contains("install"))) {
            score += 50;
        } else if n.ends_with(".exe") {
            score += 45;
        } else if n.ends_with(".zip") {
            score += 40;
        } else {
            continue;
        }

        if n.contains("windows") || n.contains("win64") || n.contains("win-x64") || n.contains("pc-windows") {
            score += 30;
        }
        if n.contains("x86_64") || n.contains("x64") || n.contains("amd64") {
            score += 20;
        }
        if n.contains("msvc") {
            score += 5;
        }

        scored.push((score, a));
    }

    scored.sort_by(|a, b| b.0.cmp(&a.0));
    scored.first().map(|(_, a)| GhAssetDto {
        name: a.name.clone(),
        browser_download_url: a.browser_download_url.clone(),
    })
}

pub fn run_winget_action(
    package_id: String,
    display_name: String,
    is_upgrade: bool,
    tx: Sender<BgMessage>,
    ctx: egui::Context,
) {
    use std::process::Stdio;

    let key = format!("winget:{package_id}");
    let verb = if is_upgrade { "Actualizare" } else { "Instalare" };
    let _ = tx.send(BgMessage::TaskStarted {
        key: key.clone(),
        app_name: display_name.clone(),
        stage: format!("{verb}: se pregătește {display_name}..."),
    });
    ctx.request_repaint();

    // Automatically close running instances & tray helpers before upgrading so installers don't fail with 1603!
    if is_upgrade {
        close_running_app_processes(&package_id, &display_name, &key, &tx, &ctx);
    }

    let wg = winget_exe();
    let mut args = vec![
        if is_upgrade { "upgrade" } else { "install" },
        "--id",
        &package_id,
        "-e",
        "--silent",
        "--accept-package-agreements",
        "--accept-source-agreements",
        "--disable-interactivity",
    ];
    if is_upgrade {
        args.push("--include-unknown");
    }

    let _ = tx.send(BgMessage::TaskUpdate {
        key: key.clone(),
        stage: format!("{verb} silențioasă prin winget..."),
        progress: Some(0.03),
        log_line: Some(format!("$ winget {}", args.join(" "))),
    });

    let mut child = match Command::new(&wg)
        .args(&args)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
    {
        Ok(c) => c,
        Err(e) => {
            let _ = tx.send(BgMessage::TaskFinished {
                key,
                app_name: display_name.clone(),
                success: false,
                message: format!("✗ Eroare lansare winget: {e}"),
                installed_github: None,
            });
            ctx.request_repaint();
            return;
        }
    };

    let mut last_meaningful_line = String::new();
    let mut installer_log_path: Option<String> = None;
    let mut saw_already_latest = false;
    let mut saw_no_admin_err = false;
    let mut saw_diff_tech_err = false;

    if let Some(mut stdout) = child.stdout.take() {
        let mut raw_buf = [0u8; 1024];
        let mut line_bytes: Vec<u8> = Vec::with_capacity(256);
        let mut last_dl_emit = std::time::Instant::now()
            .checked_sub(std::time::Duration::from_secs(1))
            .unwrap_or_else(std::time::Instant::now);

        loop {
            match stdout.read(&mut raw_buf) {
                Ok(0) => {
                    if !line_bytes.is_empty() {
                        process_winget_chunk(
                            &line_bytes,
                            &key,
                            &tx,
                            &ctx,
                            &mut last_dl_emit,
                            &mut last_meaningful_line,
                            &mut installer_log_path,
                            &mut saw_already_latest,
                            &mut saw_no_admin_err,
                            &mut saw_diff_tech_err,
                        );
                    }
                    break;
                }
                Ok(n) => {
                    for &b in &raw_buf[..n] {
                        if b == b'\r' || b == b'\n' {
                            if !line_bytes.is_empty() {
                                process_winget_chunk(
                                    &line_bytes,
                                    &key,
                                    &tx,
                                    &ctx,
                                    &mut last_dl_emit,
                                    &mut last_meaningful_line,
                                    &mut installer_log_path,
                                    &mut saw_already_latest,
                                    &mut saw_no_admin_err,
                                    &mut saw_diff_tech_err,
                                );
                                line_bytes.clear();
                            }
                        } else {
                            line_bytes.push(b);
                        }
                    }
                }
                Err(_) => break,
            }
        }
    }

    let status = child.wait();
    let mut exit_ok = status.map(|s| s.success()).unwrap_or(false);

    // Auto-retry 1: If installer refuses Administrator context (e.g. Spotify), re-run de-elevated as standard user!
    if !exit_ok && saw_no_admin_err {
        let _ = tx.send(BgMessage::TaskUpdate {
            key: key.clone(),
            stage: format!("🔄 {display_name} necesită rulare fără drepturi de Admin — se reîncearcă automat..."),
            progress: None,
            log_line: Some("🔄 Reîncercare automată fără elevare (runas /trustlevel:0x20000)...".into()),
        });
        ctx.request_repaint();

        let wg_str = wg.to_string_lossy().to_string();
        let cmd_line = format!("\"{wg_str}\" {}", args.join(" "));
        let retry = Command::new("runas.exe")
            .args(["/trustlevel:0x20000", &cmd_line])
            .creation_flags(CREATE_NO_WINDOW)
            .output();
        if let Ok(ro) = retry {
            if ro.status.success() {
                exit_ok = true;
            }
        }
    }

    // Auto-retry 2: If installer technology changed (e.g. Synology Drive Client), retry with `--uninstall-previous`!
    if !exit_ok && saw_diff_tech_err && is_upgrade {
        let _ = tx.send(BgMessage::TaskUpdate {
            key: key.clone(),
            stage: format!("🔄 Tehnologie de instalare schimbată — se reîncearcă cu --uninstall-previous..."),
            progress: None,
            log_line: Some("🔄 Reîncercare automată cu --uninstall-previous...".into()),
        });
        ctx.request_repaint();

        let mut retry_args = args.clone();
        retry_args.push("--uninstall-previous");
        if let Ok(ro) = Command::new(&wg)
            .args(&retry_args)
            .creation_flags(CREATE_NO_WINDOW)
            .output()
        {
            if ro.status.success() {
                exit_ok = true;
            }
        }
    }

    if exit_ok || saw_already_latest {
        let msg = if saw_already_latest {
            format!("✓ {display_name}: este deja la ultima versiune disponibilă.")
        } else {
            format!("✓ {display_name}: actualizat / instalat cu succes!")
        };
        let _ = tx.send(BgMessage::TaskFinished {
            key,
            app_name: display_name,
            success: true,
            message: msg,
            installed_github: None,
        });
    } else {
        let mut detail = if last_meaningful_line.is_empty() {
            "Instalatorul a returnat eroare.".to_string()
        } else {
            last_meaningful_line
        };

        // If winget provided a diagnostic MSI/installer log file, inspect it for the exact failure reason!
        if let Some(lp) = &installer_log_path {
            if let Some(reason) = extract_msi_log_reason(lp) {
                let _ = tx.send(BgMessage::TaskUpdate {
                    key: key.clone(),
                    stage: reason.clone(),
                    progress: None,
                    log_line: Some(format!("🔍 Detaliu din log-ul instalatorului: {reason}")),
                });
                detail = format!("{detail} — {reason}");
            }
        }

        let _ = tx.send(BgMessage::TaskFinished {
            key,
            app_name: display_name.clone(),
            success: false,
            message: format!("✗ {display_name}: {detail}"),
            installed_github: None,
        });
    }
    ctx.request_repaint();
}

pub fn run_winget_uninstall(
    package_id: String,
    display_name: String,
    tx: Sender<BgMessage>,
    ctx: egui::Context,
) {
    use std::process::Stdio;

    let key = format!("uninstall:{package_id}");
    let _ = tx.send(BgMessage::TaskStarted {
        key: key.clone(),
        app_name: display_name.clone(),
        stage: format!("Dezinstalare: se pregătește {display_name}..."),
    });
    ctx.request_repaint();

    close_running_app_processes(&package_id, &display_name, &key, &tx, &ctx);

    let wg = winget_exe();
    let args = vec![
        "uninstall",
        "--id",
        &package_id,
        "-e",
        "--silent",
        "--accept-source-agreements",
        "--disable-interactivity",
    ];

    let _ = tx.send(BgMessage::TaskUpdate {
        key: key.clone(),
        stage: format!("🗑 Dezinstalare silențioasă pentru {display_name}..."),
        progress: None,
        log_line: Some(format!("$ winget {}", args.join(" "))),
    });

    let mut child = match Command::new(&wg)
        .args(&args)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
    {
        Ok(c) => c,
        Err(e) => {
            let _ = tx.send(BgMessage::TaskFinished {
                key,
                app_name: display_name,
                success: false,
                message: format!("✗ Eroare lansare winget uninstall: {e}"),
                installed_github: None,
            });
            ctx.request_repaint();
            return;
        }
    };

    let mut last_line = String::new();
    let mut log_path: Option<String> = None;
    let mut dummy_latest = false;
    let mut dummy_admin = false;
    let mut dummy_tech = false;

    if let Some(mut stdout) = child.stdout.take() {
        let mut raw_buf = [0u8; 1024];
        let mut line_bytes = Vec::with_capacity(256);
        let mut last_dl = std::time::Instant::now();
        loop {
            match stdout.read(&mut raw_buf) {
                Ok(0) => {
                    if !line_bytes.is_empty() {
                        process_winget_chunk(
                            &line_bytes,
                            &key,
                            &tx,
                            &ctx,
                            &mut last_dl,
                            &mut last_line,
                            &mut log_path,
                            &mut dummy_latest,
                            &mut dummy_admin,
                            &mut dummy_tech,
                        );
                    }
                    break;
                }
                Ok(n) => {
                    for &b in &raw_buf[..n] {
                        if b == b'\r' || b == b'\n' {
                            if !line_bytes.is_empty() {
                                process_winget_chunk(
                                    &line_bytes,
                                    &key,
                                    &tx,
                                    &ctx,
                                    &mut last_dl,
                                    &mut last_line,
                                    &mut log_path,
                                    &mut dummy_latest,
                                    &mut dummy_admin,
                                    &mut dummy_tech,
                                );
                                line_bytes.clear();
                            }
                        } else {
                            line_bytes.push(b);
                        }
                    }
                }
                Err(_) => break,
            }
        }
    }

    let ok = child.wait().map(|s| s.success()).unwrap_or(false);
    let msg = if ok {
        format!("✓ {display_name} a fost dezinstalat cu succes.")
    } else if last_line.is_empty() {
        format!("✗ Dezinstalarea pentru {display_name} a eșuat.")
    } else {
        format!("✗ {display_name}: {last_line}")
    };

    let _ = tx.send(BgMessage::TaskFinished {
        key,
        app_name: display_name,
        success: ok,
        message: msg,
        installed_github: None,
    });
    ctx.request_repaint();
}

fn process_winget_chunk(
    bytes: &[u8],
    key: &str,
    tx: &Sender<BgMessage>,
    ctx: &egui::Context,
    last_dl_emit: &mut std::time::Instant,
    last_meaningful_line: &mut String,
    installer_log_path: &mut Option<String>,
    saw_already_latest: &mut bool,
    saw_no_admin_err: &mut bool,
    saw_diff_tech_err: &mut bool,
) {
    let raw = String::from_utf8_lossy(bytes);
    let t = raw.trim();
    if t.is_empty() {
        return;
    }
    if t.len() <= 2 && t.chars().all(|c| matches!(c, '-' | '\\' | '|' | '/')) {
        return;
    }

    if let Some((pct, label)) = parse_winget_download_progress(t) {
        if last_dl_emit.elapsed() >= std::time::Duration::from_millis(90) || pct >= 0.99 {
            *last_dl_emit = std::time::Instant::now();
            let _ = tx.send(BgMessage::TaskUpdate {
                key: key.to_string(),
                stage: format!("⬇ Descărcare pachet: {label}"),
                progress: Some(pct),
                log_line: None,
            });
            ctx.request_repaint();
        }
        return;
    }

    let low = t.to_lowercase();
    if low.contains("no applicable update")
        || low.contains("no available upgrade")
        || low.contains("already installed")
        || low.contains("nicio actualizare")
        || low.contains("deja instalat")
    {
        *saw_already_latest = true;
    }
    if low.contains("cannot be run from an administrator context")
        || low.contains("context de administrator")
    {
        *saw_no_admin_err = true;
    }
    if low.contains("install technology is different")
        || low.contains("tehnologia de instalare este diferită")
    {
        *saw_diff_tech_err = true;
    }

    // Capture diagnostic log path without clobbering the actual error message!
    if let Some(colon_idx) = t.find(": ") {
        let after = t[colon_idx + 2..].trim();
        if (low.contains("installer log") || low.contains("jurnalul")) && after.ends_with(".log") {
            *installer_log_path = Some(after.to_string());
            let _ = tx.send(BgMessage::TaskUpdate {
                key: key.to_string(),
                stage: last_meaningful_line.clone(),
                progress: None,
                log_line: Some(t.to_string()),
            });
            ctx.request_repaint();
            return;
        }
    }

    let friendly_stage = if low.starts_with("found ") || low.contains("s-a găsit") {
        format!("📦 {t}")
    } else if low.starts_with("downloading ") || low.starts_with("se descarcă") {
        "⬇ Se conectează la server și începe descărcarea...".to_string()
    } else if low.contains("verified installer hash") || low.contains("hash") {
        "🛡 Hash SHA-256 verificat — se lansează instalatorul...".to_string()
    } else if low.contains("starting package install")
        || low.contains("instalarea pachetului")
        || low.contains("installing")
    {
        "⚙ Instalatorul rulează acum silențios în fundal...".to_string()
    } else {
        t.to_string()
    };

    let prog = if low.contains("verified installer hash") {
        Some(0.96)
    } else if low.contains("starting package install") || low.contains("instalarea pachetului") {
        None
    } else {
        None
    };

    *last_meaningful_line = t.to_string();
    let _ = tx.send(BgMessage::TaskUpdate {
        key: key.to_string(),
        stage: friendly_stage,
        progress: prog,
        log_line: Some(t.to_string()),
    });
    ctx.request_repaint();
}

/// Automatically detects and closes running processes (including background/tray helpers) of an app before updating it.
fn close_running_app_processes(
    id_or_repo: &str,
    display_name: &str,
    key: &str,
    tx: &Sender<BgMessage>,
    ctx: &egui::Context,
) {
    use sysinfo::{ProcessesToUpdate, System};

    let my_pid = std::process::id();
    let id_low = id_or_repo.to_lowercase();
    let name_low = display_name.to_lowercase();

    // 1. Known multi-process / tray executable names for popular apps
    let mut target_exes: HashSet<String> = known_exe_names_for_app(&id_low, &name_low)
        .into_iter()
        .map(|s| s.to_lowercase())
        .collect();

    // 2. Look up InstallLocation & DisplayIcon exe from Windows Registry for this app
    let mut install_dirs: Vec<PathBuf> = Vec::new();
    for r in scan_registry_apps() {
        let r_low = r.name.to_lowercase();
        let pkg_slug = id_low.split('.').nth(1).unwrap_or("");
        let matches_app = r_low == name_low
            || (!name_low.is_empty() && name_low.len() >= 4 && r_low.starts_with(&name_low))
            || (!pkg_slug.is_empty() && pkg_slug.len() >= 5 && simplify_name(&r_low).contains(pkg_slug));

        if matches_app {
            if let Some(exe_p) = &r.exe_path {
                if let Some(fname) = Path::new(exe_p).file_name().and_then(|s| s.to_str()) {
                    target_exes.insert(fname.to_lowercase());
                }
            }
            if let Some(loc) = &r.install_location {
                let pb = PathBuf::from(loc);
                if is_safe_app_install_dir(&pb) {
                    install_dirs.push(pb);
                }
            }
        }
    }

    // Also check Epic Games dedicated registry key (since Epic often installs to D:\Epic Games or E:\Epic Games)
    if id_low.contains("epicgames") {
        let hklm = RegKey::predef(HKEY_LOCAL_MACHINE);
        for sub_path in [
            r"SOFTWARE\WOW6432Node\EpicGames\EpicGamesLauncher",
            r"SOFTWARE\EpicGames\EpicGamesLauncher",
        ] {
            if let Ok(k) = hklm.open_subkey_with_flags(sub_path, KEY_READ) {
                if let Ok(app_data) = k.get_value::<String, _>("AppDataPath") {
                    let pb = PathBuf::from(app_data);
                    if let Some(root) = pb.parent().and_then(|p| p.parent()) {
                        if is_safe_app_install_dir(root) {
                            install_dirs.push(root.to_path_buf());
                        }
                    }
                }
            }
        }
    }

    // 3. Generic slug stem fallback (for apps without Registry InstallLocation)
    let norm_disp = simplify_name(&name_low);
    let pkg_product_slug = id_low
        .split(|c| c == '.' || c == '/')
        .nth(1)
        .map(simplify_name)
        .unwrap_or_default();

    let mut sys = System::new();
    sys.refresh_processes(ProcessesToUpdate::All, true);

    let mut pids_to_close: Vec<(u32, String)> = Vec::new();
    for (pid, proc_info) in sys.processes() {
        let pid_u32 = pid.as_u32();
        if pid_u32 == my_pid || pid_u32 <= 4 {
            continue;
        }
        let pname = proc_info.name().to_string_lossy().to_string();
        let pname_low = pname.to_lowercase();
        if is_protected_process(&pname_low) {
            continue;
        }

        let mut matched = target_exes.contains(&pname_low);

        if !matched {
            if let Some(exe_path) = proc_info.exe() {
                // Match by install directory prefix (catches all child/helper/CEF processes inside the app folder!)
                for dir in &install_dirs {
                    if path_starts_with_ci(exe_path, dir) {
                        matched = true;
                        break;
                    }
                }
                // Match by normalized exe stem (>= 5 chars to avoid short false positives)
                if !matched {
                    let stem = exe_path
                        .file_stem()
                        .and_then(|s| s.to_str())
                        .map(simplify_name)
                        .unwrap_or_default();
                    if stem.len() >= 5
                        && (stem == norm_disp
                            || (!pkg_product_slug.is_empty()
                                && pkg_product_slug.len() >= 5
                                && stem == pkg_product_slug))
                    {
                        matched = true;
                    }
                }
            }
        }

        if matched {
            pids_to_close.push((pid_u32, pname));
        }
    }

    if pids_to_close.is_empty() {
        return;
    }

    let mut unique_names: Vec<String> = Vec::new();
    for (_, n) in &pids_to_close {
        if !unique_names.iter().any(|u| u.eq_ignore_ascii_case(n)) {
            unique_names.push(n.clone());
        }
    }
    let names_joined = unique_names.join(", ");

    let _ = tx.send(BgMessage::TaskUpdate {
        key: key.to_string(),
        stage: format!("⏹ Se închid procesele deschise ({names_joined})..."),
        progress: Some(0.02),
        log_line: Some(format!(
            "⏹ Aplicația rulează în fundal — se închid automat: {names_joined}"
        )),
    });
    ctx.request_repaint();

    // Step A: Try polite WM_CLOSE via `taskkill /PID <pid>` first
    for (pid, _) in &pids_to_close {
        let _ = Command::new("taskkill.exe")
            .args(["/PID", &pid.to_string()])
            .creation_flags(CREATE_NO_WINDOW)
            .output();
    }
    std::thread::sleep(std::time::Duration::from_millis(900));

    // Step B: Re-check and force-close (`/F /T`) any tray/helper processes that ignored WM_CLOSE!
    sys.refresh_processes(ProcessesToUpdate::All, true);
    let mut forced_any = false;
    for (pid, proc_info) in sys.processes() {
        let pid_u32 = pid.as_u32();
        if pid_u32 == my_pid {
            continue;
        }
        let pname_low = proc_info.name().to_string_lossy().to_lowercase();
        if is_protected_process(&pname_low) {
            continue;
        }
        let still_target = pids_to_close.iter().any(|(old_pid, _)| *old_pid == pid_u32)
            || target_exes.contains(&pname_low)
            || proc_info
                .exe()
                .map(|ep| install_dirs.iter().any(|d| path_starts_with_ci(ep, d)))
                .unwrap_or(false);

        if still_target {
            forced_any = true;
            let _ = Command::new("taskkill.exe")
                .args(["/F", "/T", "/PID", &pid_u32.to_string()])
                .creation_flags(CREATE_NO_WINDOW)
                .output();
        }
    }

    // Give Windows 700ms to release all file locks on .exe / .dll files
    std::thread::sleep(std::time::Duration::from_millis(if forced_any { 750 } else { 300 }));

    let _ = tx.send(BgMessage::TaskUpdate {
        key: key.to_string(),
        stage: format!("✓ Procesele pentru {display_name} au fost oprite."),
        progress: Some(0.03),
        log_line: Some("✓ Toate procesele aplicației au fost închise cu succes.".into()),
    });
    ctx.request_repaint();
}

fn is_protected_process(pname_low: &str) -> bool {
    matches!(
        pname_low,
        "hudi.exe"
            | "explorer.exe"
            | "cmd.exe"
            | "powershell.exe"
            | "pwsh.exe"
            | "conhost.exe"
            | "windowsterminal.exe"
            | "winget.exe"
            | "msiexec.exe"
            | "svchost.exe"
            | "csrss.exe"
            | "dwm.exe"
            | "lsass.exe"
            | "services.exe"
            | "winlogon.exe"
            | "smss.exe"
            | "system"
    )
}

fn is_safe_app_install_dir(path: &Path) -> bool {
    let s = path
        .to_string_lossy()
        .trim()
        .trim_end_matches(['\\', '/'])
        .to_lowercase();
    if s.len() < 8 {
        return false;
    }
    let comp_count = Path::new(&s).components().count();
    if comp_count < 3 {
        // Wait: allow `E:\Epic Games` or `D:\Steam` (comp_count == 2: Prefix + RootDir + 1 folder = 3 components in Rust Path!)
        return false;
    }
    // Never treat generic OS or shared parent roots as a single app's folder!
    let forbidden_exact = [
        r"c:\windows",
        r"c:\windows\system32",
        r"c:\program files",
        r"c:\program files (x86)",
        r"c:\programdata",
        r"d:\program files",
        r"e:\program files",
    ];
    if forbidden_exact.contains(&s.as_str()) {
        return false;
    }
    if s.ends_with(r"\appdata\local")
        || s.ends_with(r"\appdata\roaming")
        || s.ends_with(r"\appdata\local\programs")
        || s.ends_with(r"\microsoft\windowsapps")
    {
        return false;
    }
    true
}

fn path_starts_with_ci(path: &Path, base: &Path) -> bool {
    let ps = path.to_string_lossy().replace('/', "\\").to_lowercase();
    let mut bs = base
        .to_string_lossy()
        .replace('/', "\\")
        .trim_end_matches('\\')
        .to_lowercase();
    if bs.is_empty() {
        return false;
    }
    bs.push('\\');
    ps.starts_with(&bs)
}

fn known_exe_names_for_app(id_low: &str, name_low: &str) -> Vec<&'static str> {
    if id_low.contains("epicgameslauncher") || name_low.contains("epic games launcher") {
        vec![
            "EpicGamesLauncher.exe",
            "EpicWebHelper.exe",
            "UnrealCEFSubProcess.exe",
            "EOSOverlayRenderer-Win64-Shipping.exe",
            "EOSOverlayRenderer-Win32-Shipping.exe",
            "EpicOnlineServicesUserHelper.exe",
        ]
    } else if id_low == "gog.galaxy" || name_low.contains("gog galaxy") {
        vec![
            "GalaxyClient.exe",
            "GalaxyClientHelper.exe",
            "GalaxyCommunication.exe",
            "GOG Galaxy Notifications Renderer.exe",
        ]
    } else if id_low == "valve.steam" || name_low == "steam" {
        vec!["steam.exe", "steamwebhelper.exe"]
    } else if id_low == "discord.discord" || name_low == "discord" {
        vec!["Discord.exe"]
    } else if id_low.contains("telegramdesktop") || name_low.contains("telegram desktop") {
        vec!["Telegram.exe"]
    } else if id_low == "spotify.spotify" || name_low == "spotify" {
        vec!["Spotify.exe"]
    } else if id_low == "stremio.stremio" || name_low.starts_with("stremio") {
        vec!["stremio.exe", "stremio-runtime.exe"]
    } else if id_low.starts_with("mozilla.firefox") || name_low.starts_with("mozilla firefox") {
        vec!["firefox.exe"]
    } else if id_low.starts_with("google.chrome") || name_low.starts_with("google chrome") {
        vec!["chrome.exe"]
    } else if id_low.starts_with("brave.brave") || name_low.starts_with("brave") {
        vec!["brave.exe"]
    } else if id_low.contains("notepad++") || name_low.starts_with("notepad++") {
        vec!["notepad++.exe"]
    } else if id_low == "videolan.vlc" || name_low.starts_with("vlc") {
        vec!["vlc.exe"]
    } else if id_low.contains("potplayer") || name_low.contains("potplayer") {
        vec!["PotPlayerMini64.exe", "PotPlayerMini.exe"]
    } else if id_low.contains("obsstudio") || name_low.starts_with("obs studio") {
        vec!["obs64.exe", "obs32.exe"]
    } else if id_low.contains("qbittorrent") || name_low.contains("qbittorrent") {
        vec!["qbittorrent.exe"]
    } else if id_low.contains("sharex") || name_low.contains("sharex") {
        vec!["ShareX.exe"]
    } else if id_low.contains("everything") || name_low.starts_with("everything") {
        vec!["Everything.exe", "Everything64.exe"]
    } else if id_low.contains("powertoys") || name_low.contains("powertoys") {
        vec![
            "PowerToys.exe",
            "PowerToys.Settings.exe",
            "PowerToys.PowerLauncher.exe",
            "PowerToys.FancyZones.exe",
            "PowerToys.AlwaysOnTop.exe",
            "PowerToys.Awake.exe",
            "PowerToys.ColorPickerUI.exe",
        ]
    } else if id_low.contains("visualstudiocode") || name_low.contains("visual studio code") {
        vec!["Code.exe"]
    } else if id_low.contains("ubisoft") || name_low.contains("ubisoft connect") {
        vec!["upc.exe", "UbisoftGameLauncher.exe", "UplayWebCore.exe"]
    } else if id_low.contains("eadesktop") || name_low == "ea app" {
        vec!["EADesktop.exe", "EACefSubProcess.exe"]
    } else if id_low.contains("battlenet") || name_low.contains("battle.net") {
        vec!["Battle.net.exe", "Agent.exe"]
    } else if id_low.contains("ghub") || name_low.contains("g hub") {
        vec!["lghub.exe", "lghub_agent.exe", "lghub_system_tray.exe"]
    } else if id_low.contains("streamdeck") || name_low.contains("stream deck") {
        vec!["StreamDeck.exe"]
    } else if id_low.contains("signalrgb") || name_low.contains("signalrgb") {
        vec!["SignalRgb.exe", "SignalRgbLauncher.exe"]
    } else if id_low.contains("bitwarden") || name_low.contains("bitwarden") {
        vec!["Bitwarden.exe"]
    } else if id_low.contains("rustdesk") || name_low.contains("rustdesk") {
        vec!["rustdesk.exe"]
    } else if id_low.contains("anydesk") || name_low.contains("anydesk") {
        vec!["AnyDesk.exe"]
    } else if id_low.contains("zapfast") || name_low == "zapfast" {
        vec!["zapfast.exe"]
    } else if id_low.contains("ytm-rs") || name_low.starts_with("ytm-rs") {
        vec!["ytm-rs.exe"]
    } else if id_low.contains("tracedraw") || name_low == "tracedraw" {
        vec!["tracedraw.exe"]
    } else if id_low.contains("craft-launcher") || name_low.contains("artcraft") {
        vec!["craft-launcher.exe"]
    } else if id_low.contains("localsend") || name_low.contains("localsend") {
        vec!["localsend_app.exe"]
    } else if id_low.contains("fallensec") {
        vec!["FallenSec.exe"]
    } else if id_low.contains("fallenlight") {
        vec!["FallenLight.exe"]
    } else if id_low.contains("telero-stremio") {
        vec!["TeleRO.Stremio.exe"]
    } else if id_low.contains("telero") {
        vec!["TeleRO.exe"]
    } else if id_low.contains("fallenstickers") {
        vec!["FallenStickers.exe"]
    } else {
        Vec::new()
    }
}

/// Reads UTF-16LE or UTF-8 MSI / installer logs to surface the human-readable failure message.
fn extract_msi_log_reason(log_path: &str) -> Option<String> {
    let bytes = std::fs::read(log_path).ok()?;
    let text = if bytes.starts_with(&[0xFF, 0xFE]) {
        let u16s: Vec<u16> = bytes[2..]
            .chunks_exact(2)
            .map(|c| u16::from_le_bytes([c[0], c[1]]))
            .collect();
        String::from_utf16_lossy(&u16s)
    } else {
        String::from_utf8_lossy(&bytes).into_owned()
    };

    for line in text.lines() {
        let t = line.trim();
        // Match localized MSI summary error lines e.g.:
        // `MSI (s) ...: Produs: Epic Games Launcher - Epic Games Launcher rulează momentan...`
        // `MSI (s) ...: Product: Foo -- Error 1234. ...`
        if t.contains("MSI (s)") && (t.contains("Produs:") || t.contains("Product:")) {
            if t.contains("Instalarea nu a reu")
                || t.contains("Installation failed")
                || t.contains("installation success or error status")
            {
                continue;
            }
            if let Some(idx) = t.find(" -- ").or_else(|| t.find(" - ")) {
                let msg = t[idx + 3..].trim().trim_start_matches('-').trim();
                if msg.len() > 10 {
                    return Some(msg.to_string());
                }
            }
        }
    }
    None
}

fn parse_winget_download_progress(line: &str) -> Option<(f32, String)> {
    // Winget prints e.g.: `  ██████████▒▒▒▒▒▒  48.2 MB / 215 MB` or `1024 KB / 14.2 MB`
    if let Some(slash_pos) = line.find('/') {
        let left_part = line[..slash_pos].trim();
        let right_part = line[slash_pos + 1..].trim();

        // Extract last two tokens from left_part: `<num> <unit>`, and first two tokens from right_part: `<num> <unit>`
        let l_tokens: Vec<&str> = left_part.split_whitespace().collect();
        let r_tokens: Vec<&str> = right_part.split_whitespace().collect();
        if l_tokens.len() >= 2 && r_tokens.len() >= 2 {
            let l_unit = l_tokens[l_tokens.len() - 1];
            let l_num = l_tokens[l_tokens.len() - 2];
            let r_num = r_tokens[0];
            let r_unit = r_tokens[1];

            if let (Some(cur_mb), Some(tot_mb)) =
                (size_to_mb(l_num, l_unit), size_to_mb(r_num, r_unit))
            {
                if tot_mb > 0.0 {
                    let pct = (cur_mb / tot_mb).clamp(0.0, 1.0) as f32;
                    return Some((
                        pct,
                        format!(
                            "{l_num} {l_unit} / {r_num} {r_unit} ({:.0}%)",
                            pct * 100.0
                        ),
                    ));
                }
            }
        }
    }

    // Or percentage like `45%` on bar lines containing block characters
    if (line.contains('█') || line.contains('▒')) && line.ends_with('%') {
        let num_str: String = line
            .split_whitespace()
            .last()?
            .trim_end_matches('%')
            .to_string();
        if let Ok(p) = num_str.parse::<f32>() {
            let pct = (p / 100.0).clamp(0.0, 1.0);
            return Some((pct, format!("{p:.0}%")));
        }
    }

    None
}

fn size_to_mb(num_str: &str, unit: &str) -> Option<f64> {
    let clean = num_str.replace(',', ".");
    let val: f64 = clean.parse().ok()?;
    match unit.to_ascii_uppercase().as_str() {
        "B" => Some(val / (1024.0 * 1024.0)),
        "KB" | "KIB" => Some(val / 1024.0),
        "MB" | "MIB" => Some(val),
        "GB" | "GIB" => Some(val * 1024.0),
        _ => None,
    }
}

pub fn run_github_install_or_update(
    repo: String,
    display_name: String,
    rel_opt: Option<GithubReleaseInfo>,
    tx: Sender<BgMessage>,
    ctx: egui::Context,
) {
    let key = format!("gh:{repo}");
    let _ = tx.send(BgMessage::TaskStarted {
        key: key.clone(),
        app_name: display_name.clone(),
        stage: format!("Se verifică ultimul release GitHub pentru {display_name}..."),
    });
    ctx.request_repaint();

    let rel = match rel_opt.or_else(|| fetch_single_github_release(&repo)) {
        Some(r) => r,
        None => {
            let _ = tx.send(BgMessage::TaskFinished {
                key,
                app_name: display_name,
                success: false,
                message: format!("✗ Nu s-a găsit niciun release GitHub pentru {repo}."),
                installed_github: None,
            });
            ctx.request_repaint();
            return;
        }
    };

    let (Some(dl_url), Some(asset_name)) = (rel.download_url.clone(), rel.asset_name.clone()) else {
        let _ = Command::new("cmd.exe")
            .args(["/C", "start", "", &rel.html_url])
            .creation_flags(CREATE_NO_WINDOW)
            .spawn();
        let _ = tx.send(BgMessage::TaskFinished {
            key,
            app_name: display_name.clone(),
            success: false,
            message: format!(
                "ℹ {display_name} ({}) nu are fișier .exe/.msi/.zip direct — am deschis pagina de GitHub.",
                rel.tag_name
            ),
            installed_github: None,
        });
        ctx.request_repaint();
        return;
    };

    let _ = tx.send(BgMessage::TaskUpdate {
        key: key.clone(),
        stage: format!("⬇ Se conectează pentru descărcarea {asset_name} ({})...", rel.tag_name),
        progress: Some(0.02),
        log_line: Some(format!("GET {dl_url}")),
    });
    ctx.request_repaint();

    let temp_dir = std::env::temp_dir().join("HUDI_Downloads");
    let _ = std::fs::create_dir_all(&temp_dir);
    let dest_file = temp_dir.join(&asset_name);

    let agent = crate::updater::build_https_agent(10, 300);

    let resp = match agent.get(&dl_url).call() {
        Ok(r) => r,
        Err(e) => {
            let _ = tx.send(BgMessage::TaskFinished {
                key,
                app_name: display_name,
                success: false,
                message: format!("✗ Eroare descărcare {asset_name}: {e}"),
                installed_github: None,
            });
            ctx.request_repaint();
            return;
        }
    };

    let total_bytes: Option<u64> = resp
        .header("Content-Length")
        .and_then(|s| s.parse::<u64>().ok())
        .filter(|&n| n > 0);

    {
        let mut reader = resp.into_reader();
        let mut file = match std::fs::File::create(&dest_file) {
            Ok(f) => f,
            Err(e) => {
                let _ = tx.send(BgMessage::TaskFinished {
                    key,
                    app_name: display_name,
                    success: false,
                    message: format!("✗ Nu pot scrie fișierul temporar: {e}"),
                    installed_github: None,
                });
                ctx.request_repaint();
                return;
            }
        };
        let mut buf = [0u8; 65536];
        let mut downloaded: u64 = 0;
        let mut last_emit = std::time::Instant::now()
            .checked_sub(std::time::Duration::from_secs(1))
            .unwrap_or_else(std::time::Instant::now);

        loop {
            match reader.read(&mut buf) {
                Ok(0) => break,
                Ok(n) => {
                    if let Err(e) = file.write_all(&buf[..n]) {
                        let _ = tx.send(BgMessage::TaskFinished {
                            key,
                            app_name: display_name,
                            success: false,
                            message: format!("✗ Eroare scriere descărcare: {e}"),
                            installed_github: None,
                        });
                        ctx.request_repaint();
                        return;
                    }
                    downloaded += n as u64;
                    if last_emit.elapsed() >= std::time::Duration::from_millis(85) {
                        last_emit = std::time::Instant::now();
                        let dl_mb = downloaded as f64 / (1024.0 * 1024.0);
                        let (prog, stg) = if let Some(tot) = total_bytes {
                            let tot_mb = tot as f64 / (1024.0 * 1024.0);
                            let pct = (downloaded as f32 / tot as f32).clamp(0.0, 1.0);
                            (
                                Some(pct),
                                format!(
                                    "⬇ Descărcare {asset_name}: {dl_mb:.1} MB / {tot_mb:.1} MB ({:.0}%)",
                                    pct * 100.0
                                ),
                            )
                        } else {
                            (None, format!("⬇ Descărcare {asset_name}: {dl_mb:.1} MB..."))
                        };
                        let _ = tx.send(BgMessage::TaskUpdate {
                            key: key.clone(),
                            stage: stg,
                            progress: prog,
                            log_line: None,
                        });
                        ctx.request_repaint();
                    }
                }
                Err(e) => {
                    let _ = tx.send(BgMessage::TaskFinished {
                        key,
                        app_name: display_name,
                        success: false,
                        message: format!("✗ Conexiune întreruptă: {e}"),
                        installed_github: None,
                    });
                    ctx.request_repaint();
                    return;
                }
            }
        }
    }

    let low_asset = asset_name.to_lowercase();
    let home =
        PathBuf::from(std::env::var("USERPROFILE").unwrap_or_else(|_| r"C:\Users\pirle".into()));
    let repo_folder_name = repo.split('/').last().unwrap_or(&display_name);
    let target_app_dir = home.join("Apps").join(repo_folder_name);

    // Ensure any running instance of this GitHub app is closed before overwriting/installing!
    close_running_app_processes(&repo, &display_name, &key, &tx, &ctx);

    if low_asset.ends_with(".msi") {
        // Stop RustDesk Windows service if updating RustDesk so MSI doesn't fail on locked service binary
        if repo.to_lowercase().contains("rustdesk") {
            let _ = Command::new("sc.exe")
                .args(["stop", "RustDesk"])
                .creation_flags(CREATE_NO_WINDOW)
                .output();
            std::thread::sleep(std::time::Duration::from_millis(600));
        }

        let msi_log = temp_dir.join(format!("{repo_folder_name}_msi.log"));
        let _ = tx.send(BgMessage::TaskUpdate {
            key: key.clone(),
            stage: format!("⚙ Instalare silențioasă MSI pentru {display_name}..."),
            progress: None,
            log_line: Some(format!(
                "$ msiexec /i \"{}\" /qn /norestart",
                dest_file.display()
            )),
        });
        ctx.request_repaint();
        let status = Command::new("msiexec.exe")
            .args([
                "/i",
                &dest_file.to_string_lossy(),
                "/qn",
                "/norestart",
                "/l*v",
                &msi_log.to_string_lossy(),
            ])
            .creation_flags(CREATE_NO_WINDOW)
            .status();
        let ok = status.map(|s| s.success()).unwrap_or(false);
        let reason = if !ok {
            extract_msi_log_reason(&msi_log.to_string_lossy())
        } else {
            None
        };
        let _ = tx.send(BgMessage::TaskFinished {
            key,
            app_name: display_name.clone(),
            success: ok,
            message: if ok {
                format!("✓ {display_name} {} instalat silențios cu succes!", rel.tag_name)
            } else if let Some(r) = reason {
                format!("✗ Instalatorul MSI pentru {display_name} a eșuat: {r}")
            } else {
                format!("✗ Instalatorul MSI pentru {display_name} a returnat eroare.")
            },
            installed_github: if ok {
                Some(TrackedGithubApp {
                    repo,
                    installed_version: normalize_ver(&rel.tag_name),
                    exe_path: None,
                    install_dir: None,
                })
            } else {
                None
            },
        });
    } else if low_asset.ends_with(".exe")
        && (low_asset.contains("setup") || low_asset.contains("install"))
    {
        let _ = tx.send(BgMessage::TaskUpdate {
            key: key.clone(),
            stage: format!("⚙ Instalare silențioasă pentru {display_name}..."),
            progress: None,
            log_line: Some(format!("$ \"{}\" /S", dest_file.display())),
        });
        ctx.request_repaint();
        let status = Command::new(&dest_file)
            .arg("/S")
            .creation_flags(CREATE_NO_WINDOW)
            .status();
        let ok = status.map(|s| s.success()).unwrap_or(false);
        let _ = tx.send(BgMessage::TaskFinished {
            key,
            app_name: display_name.clone(),
            success: ok,
            message: if ok {
                format!("✓ {display_name} {} instalat!", rel.tag_name)
            } else {
                format!("ℹ Instalatorul pentru {display_name} s-a închis.")
            },
            installed_github: if ok {
                Some(TrackedGithubApp {
                    repo,
                    installed_version: normalize_ver(&rel.tag_name),
                    exe_path: None,
                    install_dir: None,
                })
            } else {
                None
            },
        });
    } else if low_asset.ends_with(".zip") {
        let _ = tx.send(BgMessage::TaskUpdate {
            key: key.clone(),
            stage: format!(
                "📂 Se dezarhivează {display_name} în {}...",
                target_app_dir.display()
            ),
            progress: Some(0.95),
            log_line: Some(format!("Unzip -> {}", target_app_dir.display())),
        });
        ctx.request_repaint();
        match extract_zip_clean(&dest_file, &target_app_dir) {
            Ok(()) => {
                let exe = find_first_exe_recursive(&target_app_dir);
                let _ = tx.send(BgMessage::TaskFinished {
                    key,
                    app_name: display_name.clone(),
                    success: true,
                    message: format!(
                        "✓ {display_name} ({}) instalat în {}",
                        rel.tag_name,
                        target_app_dir.display()
                    ),
                    installed_github: Some(TrackedGithubApp {
                        repo,
                        installed_version: normalize_ver(&rel.tag_name),
                        exe_path: exe.map(|p| p.to_string_lossy().to_string()),
                        install_dir: Some(target_app_dir.to_string_lossy().to_string()),
                    }),
                });
            }
            Err(e) => {
                let _ = tx.send(BgMessage::TaskFinished {
                    key,
                    app_name: display_name,
                    success: false,
                    message: format!("✗ Eroare dezarhivare {asset_name}: {e}"),
                    installed_github: None,
                });
            }
        }
    } else if low_asset.ends_with(".exe") {
        let _ = std::fs::create_dir_all(&target_app_dir);
        let final_exe = target_app_dir.join(&asset_name);
        match std::fs::copy(&dest_file, &final_exe) {
            Ok(_) => {
                let _ = tx.send(BgMessage::TaskFinished {
                    key,
                    app_name: display_name.clone(),
                    success: true,
                    message: format!(
                        "✓ {display_name} ({}) salvat în {}",
                        rel.tag_name,
                        final_exe.display()
                    ),
                    installed_github: Some(TrackedGithubApp {
                        repo,
                        installed_version: normalize_ver(&rel.tag_name),
                        exe_path: Some(final_exe.to_string_lossy().to_string()),
                        install_dir: Some(target_app_dir.to_string_lossy().to_string()),
                    }),
                });
            }
            Err(e) => {
                let _ = tx.send(BgMessage::TaskFinished {
                    key,
                    app_name: display_name,
                    success: false,
                    message: format!("✗ Nu s-a putut copia executabilul: {e}"),
                    installed_github: None,
                });
            }
        }
    }

    ctx.request_repaint();
}

fn extract_zip_clean(zip_path: &Path, out_dir: &Path) -> Result<(), String> {
    let f = std::fs::File::open(zip_path).map_err(|e| e.to_string())?;
    let mut archive = zip::ZipArchive::new(f).map_err(|e| e.to_string())?;
    std::fs::create_dir_all(out_dir).map_err(|e| e.to_string())?;

    // Detect if all entries share a single top-level folder so we strip it cleanly
    let mut top_folders: HashSet<String> = HashSet::new();
    for i in 0..archive.len() {
        if let Ok(entry) = archive.by_index(i) {
            if let Some(encl) = entry.enclosed_name() {
                if let Some(first) = encl.components().next() {
                    top_folders.insert(first.as_os_str().to_string_lossy().to_string());
                }
            }
        }
    }
    let strip_single_root = top_folders.len() == 1 && archive.len() > 1;

    for i in 0..archive.len() {
        let mut entry = archive.by_index(i).map_err(|e| e.to_string())?;
        let Some(encl) = entry.enclosed_name().map(|p| p.to_path_buf()) else {
            continue;
        };
        let rel_path: PathBuf = if strip_single_root {
            let comps: Vec<_> = encl.components().skip(1).collect();
            if comps.is_empty() {
                continue;
            }
            comps.into_iter().collect()
        } else {
            encl
        };

        let target = out_dir.join(rel_path);
        if entry.is_dir() {
            let _ = std::fs::create_dir_all(&target);
        } else {
            if let Some(parent) = target.parent() {
                let _ = std::fs::create_dir_all(parent);
            }
            if let Ok(mut out_file) = std::fs::File::create(&target) {
                let _ = std::io::copy(&mut entry, &mut out_file);
            }
        }
    }
    Ok(())
}

fn find_first_exe_recursive(dir: &Path) -> Option<PathBuf> {
    if let Some(e) = find_first_exe(dir) {
        return Some(e);
    }
    if let Ok(rd) = std::fs::read_dir(dir) {
        for sub in rd.flatten() {
            if sub.path().is_dir() {
                if let Some(e) = find_first_exe(&sub.path()) {
                    return Some(e);
                }
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::{build_common_catalog, build_github_gems_catalog};

    #[test]
    fn verify_real_registry_detection() {
        let reg = scan_registry_apps();
        let wg = HashSet::new();
        let cfg = AppConfig::load();
        for c in build_common_catalog() {
            if let CatalogSource::Winget { package_id } = c.source {
                if let Some(v) = is_winget_catalog_installed(&package_id, &c.name, &wg, &reg) {
                    println!("DETECTED_COMMON: {} [{}]", c.name, v);
                }
            }
        }
        for g in build_github_gems_catalog(&cfg.custom_repos) {
            if let CatalogSource::GitHub {
                repo,
                local_folder_hint,
                exe_hint,
            } = g.source
            {
                if let Some((v, loc, exe)) = detect_local_github_app(
                    &repo,
                    &g.name,
                    local_folder_hint.as_deref(),
                    exe_hint.as_deref(),
                    &cfg,
                    &reg,
                ) {
                    println!("DETECTED_GEM: {} v{} loc={:?} exe={:?}", g.name, v, loc, exe);
                }
            }
        }
    }

    #[test]
    fn verify_https_live() {
        let self_upd = crate::updater::check_self_update().expect("HTTPS self-update check failed!");
        let info = self_upd.expect("Expected Fallemo/HUDI release on GitHub!");
        println!("LIVE_HUDI_RELEASE: tag={} exe={}", info.tag, info.exe_url);

        let zap = fetch_single_github_release("crmne/zapfast").expect("Expected ZapFast release!");
        println!("LIVE_ZAPFAST_RELEASE: tag={} asset={:?}", zap.tag_name, zap.asset_name);
    }
}
