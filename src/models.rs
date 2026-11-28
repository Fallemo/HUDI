use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Lang {
    Ro,
    En,
}

impl Default for Lang {
    fn default() -> Self {
        Lang::Ro
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum AppTheme {
    Aurora,
    CyberViolet,
    Emerald,
    SunsetEmber,
    NordicLight,
}

impl Default for AppTheme {
    fn default() -> Self {
        AppTheme::Aurora
    }
}

impl AppTheme {
    pub const ALL: [AppTheme; 5] = [
        AppTheme::Aurora,
        AppTheme::CyberViolet,
        AppTheme::Emerald,
        AppTheme::SunsetEmber,
        AppTheme::NordicLight,
    ];

    pub fn label(&self, lang: Lang) -> &'static str {
        match (self, lang) {
            (AppTheme::Aurora, Lang::Ro) => "Aurora",
            (AppTheme::Aurora, Lang::En) => "Aurora",
            (AppTheme::CyberViolet, Lang::Ro) => "Cyber",
            (AppTheme::CyberViolet, Lang::En) => "Cyber",
            (AppTheme::Emerald, Lang::Ro) => "Smarald",
            (AppTheme::Emerald, Lang::En) => "Emerald",
            (AppTheme::SunsetEmber, Lang::Ro) => "Amurg",
            (AppTheme::SunsetEmber, Lang::En) => "Ember",
            (AppTheme::NordicLight, Lang::Ro) => "Luminos",
            (AppTheme::NordicLight, Lang::En) => "Frost",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Page {
    Updates,
    Drivers,
    Install,
    Specs,
    Journal,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InstallTab {
    Common,
    Fallen,
    GithubGems,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum AppSource {
    Winget,
    GitHub,
    Registry,
}

impl AppSource {
    pub fn label(&self) -> &'static str {
        match self {
            AppSource::Winget => "winget",
            AppSource::GitHub => "GitHub",
            AppSource::Registry => "Local",
        }
    }
}

#[allow(dead_code)]
#[derive(Debug, Clone)]
pub struct InstalledApp {
    pub id: String,
    pub name: String,
    pub publisher: String,
    pub installed_version: String,
    pub available_version: Option<String>,
    pub source: AppSource,
    pub github_repo: Option<String>,
    pub download_url: Option<String>,
    pub asset_name: Option<String>,
    pub install_location: Option<String>,
    pub exe_path: Option<String>,
}

impl InstalledApp {
    pub fn has_update(&self) -> bool {
        if let Some(avail) = &self.available_version {
            !avail.is_empty() && normalize_ver(avail) != normalize_ver(&self.installed_version)
        } else {
            false
        }
    }
}

pub fn normalize_ver(v: &str) -> String {
    let trimmed = v.trim().trim_start_matches(|c: char| c == 'v' || c == 'V');
    trimmed.to_lowercase()
}

pub fn is_newer_version(installed: &str, latest: &str) -> bool {
    let a = normalize_ver(installed);
    let b = normalize_ver(latest);
    if b.is_empty() || b == "unknown" || b == "-" {
        return false;
    }
    if a.is_empty() || a == "unknown" || a == "-" {
        return true;
    }
    if a == b {
        return false;
    }
    let parse_nums = |s: &str| -> Vec<u64> {
        s.split(|c: char| !c.is_ascii_digit())
            .filter(|p| !p.is_empty())
            .filter_map(|p| p.parse::<u64>().ok())
            .collect()
    };
    let va = parse_nums(&a);
    let vb = parse_nums(&b);
    if !va.is_empty() && !vb.is_empty() {
        let len = va.len().max(vb.len());
        for i in 0..len {
            let na = *va.get(i).unwrap_or(&0);
            let nb = *vb.get(i).unwrap_or(&0);
            if nb > na {
                return true;
            }
            if nb < na {
                return false;
            }
        }
        false
    } else {
        a != b
    }
}

#[allow(dead_code)]
#[derive(Debug, Clone)]
pub struct DriverItem {
    pub name: String,
    pub decoded_hwid_name: Option<String>,
    pub category: String,
    pub manufacturer: String,
    pub driver_version: String,
    pub driver_date: String,
    pub primary_hwid: String,
    pub all_hwids: Vec<String>,
    pub problem_code: u32,
    pub is_disabled: bool,
}

impl DriverItem {
    pub fn has_issue(&self) -> bool {
        self.problem_code != 0 || self.is_disabled
    }

    pub fn status_text(&self, lang: Lang) -> String {
        if self.problem_code == 0 && !self.is_disabled {
            return match lang {
                Lang::Ro => "OK · Instalat".to_string(),
                Lang::En => "OK · Installed".to_string(),
            };
        }
        if self.is_disabled || self.problem_code == 22 {
            return match lang {
                Lang::Ro => "Dezactivat (Cod 22)".to_string(),
                Lang::En => "Disabled (Code 22)".to_string(),
            };
        }
        match (self.problem_code, lang) {
            (1, Lang::Ro) => "Neconfigurat corect (Cod 1)".into(),
            (1, Lang::En) => "Not configured properly (Code 1)".into(),
            (10, Lang::Ro) => "Dispozitivul nu poate porni (Cod 10)".into(),
            (10, Lang::En) => "Device cannot start (Code 10)".into(),
            (18, Lang::Ro) => "Reinstalare driver necesară (Cod 18)".into(),
            (18, Lang::En) => "Reinstall drivers required (Code 18)".into(),
            (28, Lang::Ro) => "DRIVER LIPSĂ (Cod 28)".into(),
            (28, Lang::En) => "MISSING DRIVER (Code 28)".into(),
            (31, Lang::Ro) => "Driverul nu poate fi încărcat (Cod 31)".into(),
            (31, Lang::En) => "Cannot load driver (Code 31)".into(),
            (43, Lang::Ro) => "Eroare raportată de dispozitiv (Cod 43)".into(),
            (43, Lang::En) => "Device reported failure (Code 43)".into(),
            (52, Lang::Ro) => "Semnătură digitală invalidă (Cod 52)".into(),
            (52, Lang::En) => "Unsigned driver error (Code 52)".into(),
            (c, Lang::Ro) => format!("Problemă dispozitiv (Cod {c})"),
            (c, Lang::En) => format!("Device error (Code {c})"),
        }
    }
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct WuDriverUpdate {
    pub title: String,
    pub driver_class: String,
    pub driver_model: String,
    pub driver_ver_date: String,
}

#[derive(Debug, Clone)]
pub enum CatalogSource {
    Winget {
        package_id: String,
    },
    GitHub {
        repo: String,
        local_folder_hint: Option<String>,
        exe_hint: Option<String>,
    },
}

#[derive(Debug, Clone)]
pub struct CatalogItem {
    pub key: String,
    pub name: String,
    pub category_ro: String,
    pub category_en: String,
    pub desc_ro: String,
    pub desc_en: String,
    pub source: CatalogSource,
    pub is_custom: bool,
}

#[allow(dead_code)]
#[derive(Debug, Clone)]
pub struct GithubReleaseInfo {
    pub repo: String,
    pub tag_name: String,
    pub html_url: String,
    pub download_url: Option<String>,
    pub asset_name: Option<String>,
    pub published_at: String,
}

#[derive(Debug, Clone, Default)]
pub struct GpuSpec {
    pub name: String,
    pub vram_gb: f64,
    pub driver_version: String,
}

#[derive(Debug, Clone, Default)]
pub struct MonitorSpec {
    pub name: String,
    pub width: u32,
    pub height: u32,
    pub refresh_hz: u32,
}

#[derive(Debug, Clone, Default)]
pub struct DiskSpec {
    pub model: String,
    pub media_type: String,
    pub health: String,
    pub size_gb: f64,
    pub temp_c: Option<i32>,
    pub wear_pct: Option<u32>,
    pub power_on_hours: Option<u64>,
}

#[derive(Debug, Clone, Default)]
pub struct BatterySpec {
    pub charge_pct: u32,
    pub health_pct: Option<u32>,
    pub cycles: Option<u32>,
    pub status: String,
}

#[derive(Debug, Clone, Default)]
pub struct VolumeSpec {
    pub mount: String,
    pub label: String,
    pub fs: String,
    pub total_gb: f64,
    pub free_gb: f64,
}

#[derive(Debug, Clone, Default)]
pub struct RamStickSpec {
    pub capacity_gb: f64,
    pub speed_mhz: u32,
    pub manufacturer: String,
    pub part_number: String,
}

#[derive(Debug, Clone, Default)]
pub struct PcSpecs {
    pub computer_name: String,
    pub os_name: String,
    pub os_build: String,
    pub os_install_date: String,
    pub os_age_str: String,
    pub last_boot_str: String,
    pub uptime: String,
    pub pending_reboot: bool,
    pub fast_startup_on: Option<bool>,
    pub power_plan: String,
    pub windows_activated: Option<bool>,

    // Network
    pub net_adapter: String,
    pub net_link_speed: String,
    pub local_ip: String,
    pub gateway: String,
    pub dns_servers: String,
    pub mac_address: String,

    // Platform & Security (Anti-Cheat / Win11)
    pub bios_mode: String,
    pub secure_boot: Option<bool>,
    pub tpm_ready: Option<bool>,
    pub tpm_version: String,
    pub virtualization_on: Option<bool>,
    pub hvci_on: Option<bool>,
    pub bitlocker_c_on: Option<bool>,
    pub hags_on: Option<bool>,

    pub cpu_name: String,
    pub cpu_cores: usize,
    pub cpu_threads: usize,
    pub cpu_base_mhz: u64,
    pub cpu_usage_pct: f32,

    pub board_vendor: String,
    pub board_product: String,
    pub bios_vendor: String,
    pub bios_version: String,
    pub bios_date: String,

    pub ram_total_gb: f64,
    pub ram_used_gb: f64,
    pub ram_speed_mhz: u32,
    pub ram_type: String,
    pub ram_slots_used: u32,
    pub ram_slots_total: u32,
    pub ram_sticks: Vec<RamStickSpec>,

    pub gpus: Vec<GpuSpec>,
    pub monitors: Vec<MonitorSpec>,
    pub physical_disks: Vec<DiskSpec>,
    pub volumes: Vec<VolumeSpec>,
    pub battery: Option<BatterySpec>,
}

impl PcSpecs {
    pub fn to_clipboard_summary(&self) -> String {
        let mut out = String::new();
        out.push_str(&format!("=== HUDI PC Specs ({}) ===\n", self.computer_name));
        out.push_str(&format!("OS: {} (Build {})\n", self.os_name, self.os_build));
        if !self.os_install_date.is_empty() {
            out.push_str(&format!(
                "OS Installed: {} ({})\n",
                self.os_install_date, self.os_age_str
            ));
        }
        if !self.last_boot_str.is_empty() {
            out.push_str(&format!(
                "Last Restart: {} (Uptime: {})\n",
                self.last_boot_str, self.uptime
            ));
        }
        out.push_str(&format!(
            "Platform: {} | Secure Boot: {} | TPM: {} | HVCI: {} | HAGS: {}\n",
            if self.bios_mode.is_empty() { "N/A" } else { &self.bios_mode },
            fmt_opt_bool(self.secure_boot),
            if self.tpm_ready == Some(true) {
                if self.tpm_version.is_empty() { "ON" } else { &self.tpm_version }
            } else {
                fmt_opt_bool(self.tpm_ready)
            },
            fmt_opt_bool(self.hvci_on),
            fmt_opt_bool(self.hags_on),
        ));
        out.push_str(&format!(
            "CPU: {} ({}C / {}T)\n",
            self.cpu_name, self.cpu_cores, self.cpu_threads
        ));
        if !self.board_product.is_empty() {
            out.push_str(&format!(
                "Motherboard: {} {} (BIOS {} - {})\n",
                self.board_vendor, self.board_product, self.bios_version, self.bios_date
            ));
        }
        let ram_extra = if self.ram_slots_total > 0 {
            format!(
                " · {} {} MHz ({}/{} slots)",
                self.ram_type, self.ram_speed_mhz, self.ram_slots_used, self.ram_slots_total
            )
        } else {
            String::new()
        };
        out.push_str(&format!(
            "RAM: {:.1} GB total ({:.1} GB used){}\n",
            self.ram_total_gb, self.ram_used_gb, ram_extra
        ));
        for g in &self.gpus {
            if g.vram_gb > 0.1 {
                out.push_str(&format!(
                    "GPU: {} ({:.1} GB VRAM · Driver {})\n",
                    g.name, g.vram_gb, g.driver_version
                ));
            } else {
                out.push_str(&format!("GPU: {} (Driver {})\n", g.name, g.driver_version));
            }
        }
        for m in &self.monitors {
            out.push_str(&format!(
                "Display: {} ({}x{} @ {} Hz)\n",
                m.name, m.width, m.height, m.refresh_hz
            ));
        }
        for d in &self.physical_disks {
            let mut extra = Vec::new();
            if let Some(t) = d.temp_c {
                extra.push(format!("{t}°C"));
            }
            if let Some(w) = d.wear_pct {
                extra.push(format!("{}% life", 100u32.saturating_sub(w)));
            }
            if let Some(h) = d.power_on_hours {
                extra.push(format!("{h}h"));
            }
            let suffix = if extra.is_empty() {
                String::new()
            } else {
                format!(" · {}", extra.join(" · "))
            };
            out.push_str(&format!(
                "Disk: {} ({:.0} GB · {} · {}{})\n",
                d.model, d.size_gb, d.media_type, d.health, suffix
            ));
        }
        if !self.net_adapter.is_empty() {
            out.push_str(&format!(
                "Network: {} ({}) · IP {} · DNS {}\n",
                self.net_adapter, self.net_link_speed, self.local_ip, self.dns_servers
            ));
        }
        if let Some(b) = &self.battery {
            out.push_str(&format!(
                "Battery: {}% ({}) · Health: {}%\n",
                b.charge_pct,
                b.status,
                b.health_pct.map(|v| v.to_string()).unwrap_or_else(|| "N/A".into())
            ));
        }
        for v in &self.volumes {
            out.push_str(&format!(
                "Volume {}: {:.1} GB free / {:.1} GB total ({})\n",
                v.mount, v.free_gb, v.total_gb, v.fs
            ));
        }
        out
    }
}

fn fmt_opt_bool(v: Option<bool>) -> &'static str {
    match v {
        Some(true) => "ON",
        Some(false) => "OFF",
        None => "N/A",
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct CustomRepoConfig {
    pub repo: String,
    pub name: String,
    pub desc: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct TrackedGithubApp {
    pub repo: String,
    pub installed_version: String,
    pub exe_path: Option<String>,
    pub install_dir: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppConfig {
    #[serde(default)]
    pub lang: Lang,
    #[serde(default)]
    pub theme: AppTheme,
    #[serde(default = "default_true")]
    pub ambient_bg: bool,
    #[serde(default)]
    pub pinned_ids: HashSet<String>,
    #[serde(default)]
    pub custom_repos: Vec<CustomRepoConfig>,
    #[serde(default)]
    pub tracked_github: HashMap<String, TrackedGithubApp>,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            lang: Lang::Ro,
            theme: AppTheme::Aurora,
            ambient_bg: true,
            pinned_ids: HashSet::new(),
            custom_repos: Vec::new(),
            tracked_github: HashMap::new(),
        }
    }
}

fn default_true() -> bool {
    true
}

impl AppConfig {
    pub fn config_path() -> std::path::PathBuf {
        if let Ok(exe) = std::env::current_exe() {
            if let Some(dir) = exe.parent() {
                let portable = dir.join("hudi-config.json");
                if portable.exists() {
                    return portable;
                }
                // Try portable write check
                let probe = dir.join(".hudi_write_test");
                if std::fs::write(&probe, b"ok").is_ok() {
                    let _ = std::fs::remove_file(&probe);
                    return portable;
                }
            }
        }
        let base = std::env::var("LOCALAPPDATA").unwrap_or_else(|_| ".".to_string());
        let dir = std::path::PathBuf::from(base).join("HUDI");
        let _ = std::fs::create_dir_all(&dir);
        dir.join("hudi-config.json")
    }

    pub fn load() -> Self {
        let p = Self::config_path();
        if let Ok(txt) = std::fs::read_to_string(p) {
            if let Ok(cfg) = serde_json::from_str::<AppConfig>(&txt) {
                return cfg;
            }
        }
        Self::default()
    }

    pub fn save(&self) {
        let p = Self::config_path();
        if let Ok(txt) = serde_json::to_string_pretty(self) {
            let _ = std::fs::write(p, txt);
        }
    }
}

#[derive(Debug, Clone)]
pub struct SelfUpdateInfo {
    pub tag: String,
    pub is_newer: bool,
    pub notes: String,
    pub exe_url: String,
    pub sha_url: Option<String>,
    pub html_url: String,
}

pub enum BgMessage {
    SpecsReady(PcSpecs),
    DriversReady(Vec<DriverItem>),
    WuDriversReady(Result<Vec<WuDriverUpdate>, String>),
    SelfUpdateChecked(Result<Option<SelfUpdateInfo>, String>),
    SelfUpdateFinished {
        success: bool,
        message: String,
    },
    AppsScanProgress(String),
    AppsReady {
        installed: Vec<InstalledApp>,
        registry_apps: Vec<InstalledApp>,
        github_releases: HashMap<String, GithubReleaseInfo>,
        local_github_apps: HashMap<String, (String, Option<String>, Option<String>)>,
        winget_installed_ids: HashSet<String>,
    },
    SingleGithubRelease(String, Option<GithubReleaseInfo>),
    TaskStarted {
        key: String,
        app_name: String,
        stage: String,
    },
    TaskUpdate {
        key: String,
        stage: String,
        progress: Option<f32>,
        log_line: Option<String>,
    },
    TaskFinished {
        key: String,
        app_name: String,
        success: bool,
        message: String,
        installed_github: Option<TrackedGithubApp>,
    },
}
