use crate::models::{CatalogItem, CatalogSource, CustomRepoConfig};

pub fn build_common_catalog() -> Vec<CatalogItem> {
    let items = [
        // Browsere
        ("Google.Chrome", "Google Chrome", "Browsere", "Browsers", "Browser rapid și popular", "Fast popular web browser"),
        ("Brave.Brave", "Brave Browser", "Browsere", "Browsers", "Browser rapid cu adblock nativ", "Privacy browser with built-in adblock"),
        ("Mozilla.Firefox", "Mozilla Firefox", "Browsere", "Browsers", "Browser open-source independent", "Independent open-source browser"),
        // Utilitare esențiale
        ("7zip.7zip", "7-Zip", "Utilitare", "Utilities", "Arhivator ultra-rapid și ușor", "Ultra-fast file archiver"),
        ("RARLab.WinRAR", "WinRAR", "Utilitare", "Utilities", "Arhivator clasic RAR / ZIP", "Classic RAR / ZIP archiver"),
        ("voidtools.Everything", "Everything", "Utilitare", "Utilities", "Căutare instantanee fișiere pe NTFS", "Instant NTFS filename search"),
        ("Notepad++.Notepad++", "Notepad++", "Utilitare", "Utilities", "Editor text și cod foarte rapid", "Lightweight text & code editor"),
        ("Microsoft.PowerToys", "PowerToys", "Utilitare", "Utilities", "Utilitare avansate pentru Windows", "Windows power-user utilities"),
        ("qBittorrent.qBittorrent", "qBittorrent", "Utilitare", "Utilities", "Client torrent curat, fără reclame", "Clean ad-free torrent client"),
        ("Rufus.Rufus", "Rufus", "Utilitare", "Utilities", "Stick-uri USB bootabile rapid", "Create bootable USB drives"),
        ("ShareX.ShareX", "ShareX", "Utilitare", "Utilities", "Capturi de ecran și înregistrare rapidă", "Screen capture & sharing tool"),
        ("AntibodySoftware.WizTree", "WizTree", "Utilitare", "Utilities", "Vezi instant ce ocupă spațiul pe disc", "Instant disk space analyzer"),
        ("CPUID.CPU-Z", "CPU-Z", "Utilitare", "Utilities", "Detalii rapide CPU, placă de bază și RAM", "CPU, motherboard & RAM details"),
        ("TechPowerUp.GPU-Z", "GPU-Z", "Utilitare", "Utilities", "Informații complete și senzori placă video", "Video card specs & sensors"),
        ("REALiX.HWiNFO", "HWiNFO", "Utilitare", "Utilities", "Senzori și temperaturi hardware complete", "Comprehensive hardware sensors"),
        // Media & Grafică
        ("VideoLAN.VLC", "VLC Media Player", "Media & Foto", "Media & Photo", "Redă orice format video sau audio", "Plays any video or audio format"),
        ("Daum.PotPlayer", "PotPlayer", "Media & Foto", "Media & Photo", "Player video hardware foarte fluid", "Hardware-accelerated media player"),
        ("Stremio.Stremio", "Stremio", "Media & Foto", "Media & Photo", "Hub media cu addon-uri video și TV", "Media center with video & TV addons"),
        ("Spotify.Spotify", "Spotify", "Media & Foto", "Media & Photo", "Streaming audio și podcasturi", "Music & podcast streaming"),
        ("dotPDN.PaintDotNet", "Paint.NET", "Media & Foto", "Media & Photo", "Editor foto rapid cu layere", "Fast image & photo editor with layers"),
        ("IrfanSkiljan.IrfanView", "IrfanView", "Media & Foto", "Media & Photo", "Vizualizator foto clasic instant", "Lightning-fast image viewer"),
        ("OBSProject.OBSStudio", "OBS Studio", "Media & Foto", "Media & Photo", "Înregistrare ecran și streaming", "Video recording & live streaming"),
        // Comunicare & Gaming
        ("Telegram.TelegramDesktop", "Telegram Desktop", "Comunicare & Jocuri", "Chat & Gaming", "Mesagerie rapidă nativă C++/Qt", "Fast native desktop messenger"),
        ("Discord.Discord", "Discord", "Comunicare & Jocuri", "Chat & Gaming", "Voce, chat și comunități gaming", "Voice, video & text chat"),
        ("Valve.Steam", "Steam", "Comunicare & Jocuri", "Chat & Gaming", "Platforma principală de jocuri PC", "PC gaming platform & store"),
        ("EpicGames.EpicGamesLauncher", "Epic Games Launcher", "Comunicare & Jocuri", "Chat & Gaming", "Jocuri PC și titluri gratuite săptămânal", "PC games & weekly free titles"),
        // Sistem & Runtimes
        ("Microsoft.VCRedist.2015+.x64", "VC++ Redistributable x64", "Sistem & Dev", "System & Dev", "Biblioteci C++ necesare jocurilor și aplicațiilor", "Required C++ runtime for apps & games"),
        ("Microsoft.DotNet.DesktopRuntime.8", ".NET 8 Desktop Runtime", "Sistem & Dev", "System & Dev", "Runtime pentru aplicații moderne .NET 8", "Runtime for .NET 8 desktop apps"),
        ("Git.Git", "Git", "Sistem & Dev", "System & Dev", "Controlul versiunilor și unelte Git", "Distributed version control system"),
        ("Microsoft.VisualStudioCode", "VS Code", "Sistem & Dev", "System & Dev", "Editor modern de cod și extensii", "Popular extensible code editor"),
    ];

    items
        .into_iter()
        .map(|(id, name, cat_ro, cat_en, desc_ro, desc_en)| CatalogItem {
            key: format!("winget:{id}"),
            name: name.to_string(),
            category_ro: cat_ro.to_string(),
            category_en: cat_en.to_string(),
            desc_ro: desc_ro.to_string(),
            desc_en: desc_en.to_string(),
            source: CatalogSource::Winget {
                package_id: id.to_string(),
            },
            is_custom: false,
        })
        .collect()
}

pub fn build_fallen_catalog() -> Vec<CatalogItem> {
    let items = [
        (
            "Fallemo/HUDI",
            "HUDI",
            Some("HUDI"),
            Some("HUDI.exe"),
            "Utilitar nativ în Rust pentru update-uri, drivere (HWID), install și specs",
            "Native Rust utility for app updates, drivers (HWID), quick install & PC specs",
        ),
        (
            "Fallemo/FallenSec",
            "FallenSec",
            Some("FallenSec-aPP"),
            Some("FallenSec.exe"),
            "Firewall și monitor de rețea live cu hartă pe Windows",
            "Live map firewall and per-app network monitor",
        ),
        (
            "Fallemo/FallenLight",
            "FallenLight",
            Some("FallenLight-App"),
            Some("FallenLight.exe"),
            "Ambilight / sincronizare ecran pentru banda LED Robobloq",
            "Screen sync / Ambilight for Robobloq USB LED strips",
        ),
        (
            "Fallemo/TeleRO",
            "TeleRO",
            Some("TeleRO"),
            Some("TeleRO.exe"),
            "Canale TV gratuite din România, Europa și America",
            "Watch free TV channels from Romania, Europe & Americas",
        ),
        (
            "Fallemo/TeleRO-Stremio",
            "TeleRO-Stremio",
            Some("TeleRO-Stremio"),
            Some("TeleRO.Stremio.exe"),
            "Addon Stremio cu cataloagele de canale TV din TeleRO",
            "Stremio addon bringing TeleRO free TV catalogs",
        ),
        (
            "Fallemo/FallenStickers",
            "FallenStickers",
            Some("FallenStickers"),
            Some("FallenStickers.exe"),
            "Trimite poze direct în pack-ul tău de stickere Telegram",
            "One-click Send To Telegram sticker pack uploader",
        ),
        (
            "Fallemo/FallenTabs",
            "FallenTabs",
            Some("Apps\\FallenTabs"),
            None,
            "Extensie Chrome pentru istoricul taburilor închise (13 luni)",
            "Closed tabs history & instant search for Google Chrome",
        ),
        (
            "Fallemo/FallenDeck",
            "FallenDeck",
            Some("FallenDeck"),
            None,
            "Plugin Stream Deck: cutremur EMSC, NAS, ping, BNR, senzori",
            "Stream Deck plugin: EMSC quake, NAS, ping, BNR & sensors",
        ),
        (
            "Fallemo/FotoSort",
            "FotoSort",
            Some("FotoSort"),
            Some("FotoSort.exe"),
            "Sortare ultra-rapidă din taste a pozelor pe foldere NAS",
            "Single-keystroke fast photo sorter for NAS folders",
        ),
    ];

    items
        .into_iter()
        .map(|(repo, name, folder, exe, desc_ro, desc_en)| CatalogItem {
            key: format!("gh:{repo}"),
            name: name.to_string(),
            category_ro: "Suita Fallen".to_string(),
            category_en: "Fallen Suite".to_string(),
            desc_ro: desc_ro.to_string(),
            desc_en: desc_en.to_string(),
            source: CatalogSource::GitHub {
                repo: repo.to_string(),
                local_folder_hint: folder.map(|s| s.to_string()),
                exe_hint: exe.map(|s| s.to_string()),
            },
            is_custom: false,
        })
        .collect()
}

pub fn build_github_gems_catalog(custom_repos: &[CustomRepoConfig]) -> Vec<CatalogItem> {
    let presets = [
        (
            "crmne/zapfast",
            "ZapFast",
            "Favorit · Rust Apps",
            "Featured · Rust Apps",
            "Client WhatsApp nativ ultra-rapid scris în Rust + egui",
            "Ultra-fast native WhatsApp client built in Rust + egui",
            Some("zapfast.exe"),
        ),
        (
            "grapedjuice/ytm-rs",
            "ytm-rs",
            "Favorit · Rust Apps",
            "Featured · Rust Apps",
            "Client desktop nativ YouTube Music în Rust + egui, cu versuri",
            "Fast native YouTube Music client in Rust + egui",
            Some("ytm-rs.exe"),
        ),
        (
            "tracedraw/tracedraw",
            "TraceDraw",
            "Favorit · Rust Apps",
            "Featured · Rust Apps",
            "Editor grafică vectorială (.cdr / SVG) rapid scris în Rust",
            "Open-source vector graphics editor (.cdr / SVG) in Rust",
            Some("tracedraw.exe"),
        ),
        (
            "storytold/craft-launcher",
            "ArtCraft Launcher",
            "Favorit · Rust Apps",
            "Featured · Rust Apps",
            "Launcher nativ în Rust pentru suita creativă foto/video/design Craft",
            "Native Rust launcher for the ArtCraft creative app suite",
            Some("craft-launcher.exe"),
        ),
        (
            "sudo-py-dev/reclaim",
            "Reclaim",
            "Favorit · Rust Apps",
            "Featured · Rust Apps",
            "Recuperare fișiere șterse în Rust nativ, rapid, cu detecție drive-uri și filtre",
            "Fast native Rust desktop file recovery with drive discovery & filters",
            Some("reclaim-windows-x86_64.exe"),
        ),
        (
            "acasoq-web/BananaV",
            "BananaV",
            "Favorit · Rust Apps",
            "Featured · Rust Apps",
            "Editor video open-source în Rust cu timeline, efecte, OpenFX și VST 3",
            "Open-source video editor in Rust with track timeline, effects, OpenFX & VST 3",
            Some("BananaV.exe"),
        ),
        // Extra curated anti-bloat GitHub gems
        (
            "woelper/oculante",
            "Oculante",
            "Utilitare Native & Rust",
            "Native & Rust Gems",
            "Vizualizator și mini-editor foto ultra-rapid în Rust + egui",
            "Minimalist fast image viewer & editor built in Rust",
            Some("oculante.exe"),
        ),
        (
            "Rem0o/FanControl.Releases",
            "FanControl",
            "Utilitare Native & Rust",
            "Native & Rust Gems",
            "Control curbe ventilatoare CPU/GPU ușor, fără bloatware",
            "Focused, lightweight fan & cooling control for Windows",
            Some("FanControl.exe"),
        ),
        (
            "localsend/localsend",
            "LocalSend",
            "Utilitare Native & Rust",
            "Native & Rust Gems",
            "Trimitere rapidă fișiere telefon ↔ PC prin Wi-Fi local, fără cloud",
            "Fast local Wi-Fi file sharing across phone & PC",
            Some("localsend_app.exe"),
        ),
        (
            "rustdesk/rustdesk",
            "RustDesk",
            "Utilitare Native & Rust",
            "Native & Rust Gems",
            "Remote desktop open-source rapid în Rust (alternativă TeamViewer)",
            "Fast open-source remote desktop client written in Rust",
            Some("rustdesk.exe"),
        ),
        (
            "mifi/lossless-cut",
            "LosslessCut",
            "Utilitare Native & Rust",
            "Native & Rust Gems",
            "Tăiere instantanee video/audio fără re-randare și pierdere de calitate",
            "Instant lossless video and audio trimming tool",
            Some("LosslessCut.exe"),
        ),
        (
            "moudey/Shell",
            "Nilesoft Shell",
            "Utilitare Native & Rust",
            "Native & Rust Gems",
            "Meniu click-dreapta rapid și personalizabil în C++ nativ pe Windows 11",
            "Fast native C++ context menu customizer for Windows 11",
            Some("shell.exe"),
        ),
    ];

    let mut out: Vec<CatalogItem> = presets
        .into_iter()
        .map(|(repo, name, cat_ro, cat_en, desc_ro, desc_en, exe)| CatalogItem {
            key: format!("gh:{repo}"),
            name: name.to_string(),
            category_ro: cat_ro.to_string(),
            category_en: cat_en.to_string(),
            desc_ro: desc_ro.to_string(),
            desc_en: desc_en.to_string(),
            source: CatalogSource::GitHub {
                repo: repo.to_string(),
                local_folder_hint: None,
                exe_hint: exe.map(|s| s.to_string()),
            },
            is_custom: false,
        })
        .collect();

    for c in custom_repos {
        let key = format!("gh:{}", c.repo);
        if out.iter().any(|x| x.key.eq_ignore_ascii_case(&key)) {
            continue;
        }
        let desc = if c.desc.trim().is_empty() {
            format!("GitHub repository: {}", c.repo)
        } else {
            c.desc.clone()
        };
        out.push(CatalogItem {
            key,
            name: if c.name.trim().is_empty() {
                c.repo.split('/').last().unwrap_or(&c.repo).to_string()
            } else {
                c.name.clone()
            },
            category_ro: "Adăugate de mine".to_string(),
            category_en: "My Custom Repos".to_string(),
            desc_ro: desc.clone(),
            desc_en: desc,
            source: CatalogSource::GitHub {
                repo: c.repo.clone(),
                local_folder_hint: None,
                exe_hint: None,
            },
            is_custom: true,
        });
    }

    out
}
