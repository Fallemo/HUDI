use crate::apps::{
    fetch_single_github_release, is_winget_catalog_installed, normalize_github_repo_input,
    read_exe_file_version, run_github_install_or_update, run_winget_action, run_winget_uninstall,
    scan_all_apps_and_updates, scan_registry_apps,
};
use crate::catalog::{build_common_catalog, build_fallen_catalog, build_github_gems_catalog};
use crate::drivers::{check_windows_update_drivers, scan_drivers};
use crate::models::{
    is_newer_version, normalize_ver, AppConfig, AppSource, AppTheme, BgMessage, CatalogItem,
    CatalogSource, CustomRepoConfig, DriverItem, GithubReleaseInfo, InstallTab, InstalledApp, Lang,
    Page, PcSpecs, SelfUpdateInfo, TrackedGithubApp, WuDriverUpdate,
};
use crate::specs::collect_specs;
use crate::theme::{
    apply_theme, draw_ambient_background, install_fonts, lerp_color, palette_for, ThemePalette,
};
use crate::updater::{
    check_self_update, install_self_update_and_stage, relaunch_current_exe_and_close, APP_VERSION,
    HUDI_REPO,
};
use egui::{
    Align, Color32, ColorImage, CursorIcon, FontId, Frame, Id, Layout, Margin, RichText, Rounding,
    ScrollArea, Sense, Stroke, TextureHandle, TextureOptions, Vec2,
};
use std::collections::{HashMap, HashSet, VecDeque};
use std::os::windows::process::CommandExt;
use std::path::Path;
use std::process::Command;
use std::sync::mpsc::{self, Receiver, Sender};

const CREATE_NO_WINDOW: u32 = 0x08000000;

#[derive(PartialEq, Eq, Clone, Copy)]
enum UpdateFilter {
    UpdatesOnly,
    Pinned,
}

#[derive(Clone)]
struct ActiveTaskUi {
    app_name: String,
    stage: String,
    progress: Option<f32>,
    started_at: std::time::Instant,
}

#[derive(Clone)]
struct FinishedTaskUi {
    app_name: String,
    success: bool,
    message: String,
    elapsed_secs: u64,
}

#[derive(Clone)]
enum QueuedTask {
    WingetInstall {
        pkg_id: String,
        name: String,
    },
    WingetUpgrade {
        pkg_id: String,
        name: String,
    },
    WingetUninstall {
        pkg_id: String,
        name: String,
    },
    GithubInstallOrUpdate {
        repo: String,
        name: String,
        rel: Option<GithubReleaseInfo>,
    },
}

impl QueuedTask {
    fn key(&self) -> String {
        match self {
            QueuedTask::WingetInstall { pkg_id, .. } | QueuedTask::WingetUpgrade { pkg_id, .. } => {
                format!("winget:{pkg_id}")
            }
            QueuedTask::WingetUninstall { pkg_id, .. } => format!("uninstall:{pkg_id}"),
            QueuedTask::GithubInstallOrUpdate { repo, .. } => format!("gh:{repo}"),
        }
    }
}

pub struct HudiApp {
    cfg: AppConfig,
    applied_theme: Option<AppTheme>,
    logo_tex: TextureHandle,
    page: Page,
    install_tab: InstallTab,

    tx: Sender<BgMessage>,
    rx: Receiver<BgMessage>,

    // State
    scanning_apps: bool,
    scanning_drivers: bool,
    scanning_specs: bool,
    scanning_wu_drivers: bool,
    busy_tasks: HashSet<String>,
    pending_queue: VecDeque<QueuedTask>,
    active_tasks: HashMap<String, ActiveTaskUi>,
    session_results: HashMap<String, (bool, String)>,
    last_finished: Option<FinishedTaskUi>,
    task_logs: Vec<String>,
    show_log_drawer: bool,
    confirm_uninstall: Option<(String, f64)>,

    // Self-updater state
    checking_self_update: bool,
    installing_self_update: bool,
    self_update: Option<SelfUpdateInfo>,

    status_line: String,
    copied_badge: Option<(String, f64)>,

    // Updates & Installed detection
    installed_apps: Vec<InstalledApp>,
    registry_apps: Vec<InstalledApp>,
    winget_installed_ids: HashSet<String>,
    github_releases: HashMap<String, GithubReleaseInfo>,
    local_github_cache: HashMap<String, (String, Option<String>, Option<String>)>,
    updates_search: String,
    updates_filter: UpdateFilter,

    // Drivers page
    drivers: Vec<DriverItem>,
    drivers_search: String,
    drivers_cat_filter: String,
    drivers_problems_only: bool,
    wu_driver_updates: Option<Result<Vec<WuDriverUpdate>, String>>,

    // Install page
    install_search: String,
    selected_winget_batch: HashSet<String>,
    new_repo_url: String,
    new_repo_desc: String,

    // Specs page
    specs: Option<PcSpecs>,
}

impl HudiApp {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        install_fonts(&cc.egui_ctx);
        let cfg = AppConfig::load();
        apply_theme(&cc.egui_ctx, cfg.theme);

        let logo_img = ColorImage::from_rgba_unmultiplied([64, 64], crate::ICON_64_RGBA);
        let logo_tex = cc
            .egui_ctx
            .load_texture("hudi_brand_logo", logo_img, TextureOptions::LINEAR);

        let (tx, rx) = mpsc::channel();

        let mut app = Self {
            applied_theme: Some(cfg.theme),
            cfg,
            logo_tex,
            page: Page::Updates,
            install_tab: InstallTab::Common,
            tx,
            rx,
            scanning_apps: false,
            scanning_drivers: false,
            scanning_specs: false,
            scanning_wu_drivers: false,
            busy_tasks: HashSet::new(),
            pending_queue: VecDeque::new(),
            active_tasks: HashMap::new(),
            session_results: HashMap::new(),
            last_finished: None,
            task_logs: Vec::new(),
            show_log_drawer: false,
            confirm_uninstall: None,
            checking_self_update: false,
            installing_self_update: false,
            self_update: None,
            status_line: "HUDI pregătit.".into(),
            copied_badge: None,
            installed_apps: Vec::new(),
            registry_apps: scan_registry_apps(),
            winget_installed_ids: HashSet::new(),
            github_releases: HashMap::new(),
            local_github_cache: HashMap::new(),
            updates_search: String::new(),
            updates_filter: UpdateFilter::UpdatesOnly,
            drivers: Vec::new(),
            drivers_search: String::new(),
            drivers_cat_filter: "ALL".into(),
            drivers_problems_only: false,
            wu_driver_updates: None,
            install_search: String::new(),
            selected_winget_batch: HashSet::new(),
            new_repo_url: String::new(),
            new_repo_desc: String::new(),
            specs: None,
        };

        app.trigger_full_refresh(&cc.egui_ctx);
        app
    }

    fn tr<'a>(&self, ro: &'a str, en: &'a str) -> &'a str {
        match self.cfg.lang {
            Lang::Ro => ro,
            Lang::En => en,
        }
    }

    fn trigger_full_refresh(&mut self, ctx: &egui::Context) {
        self.trigger_self_update_check(ctx, false);
        self.trigger_apps_scan(ctx);
        self.trigger_drivers_scan(ctx);
        self.trigger_specs_scan(ctx);
    }

    fn trigger_self_update_check(&mut self, ctx: &egui::Context, manual: bool) {
        if self.checking_self_update || self.installing_self_update {
            return;
        }
        self.checking_self_update = true;
        if manual {
            self.status_line = self
                .tr(
                    "Se verifică dacă există o versiune nouă de HUDI pe GitHub...",
                    "Checking GitHub for a newer version of HUDI...",
                )
                .to_string();
        }
        let tx = self.tx.clone();
        let ctx_c = ctx.clone();
        std::thread::spawn(move || {
            let res = check_self_update();
            let _ = tx.send(BgMessage::SelfUpdateChecked(res));
            ctx_c.request_repaint();
        });
    }

    fn trigger_apps_scan(&mut self, ctx: &egui::Context) {
        if self.scanning_apps {
            return;
        }
        self.scanning_apps = true;
        self.status_line = self
            .tr(
                "Se verifică aplicațiile și update-urile (winget + GitHub + local)...",
                "Checking installed apps and updates (winget + GitHub + local)...",
            )
            .to_string();
        let tx = self.tx.clone();
        let cfg_clone = self.cfg.clone();
        let ctx_clone = ctx.clone();
        std::thread::spawn(move || {
            scan_all_apps_and_updates(cfg_clone, tx, ctx_clone);
        });
    }

    fn trigger_drivers_scan(&mut self, ctx: &egui::Context) {
        if self.scanning_drivers {
            return;
        }
        self.scanning_drivers = true;
        let tx = self.tx.clone();
        let ctx_clone = ctx.clone();
        std::thread::spawn(move || {
            let list = scan_drivers();
            let _ = tx.send(BgMessage::DriversReady(list));
            ctx_clone.request_repaint();
        });
    }

    fn trigger_specs_scan(&mut self, ctx: &egui::Context) {
        if self.scanning_specs {
            return;
        }
        self.scanning_specs = true;
        let tx = self.tx.clone();
        let ctx_clone = ctx.clone();
        std::thread::spawn(move || {
            let s = collect_specs();
            let _ = tx.send(BgMessage::SpecsReady(s));
            ctx_clone.request_repaint();
        });
    }

    fn trigger_wu_driver_search(&mut self, ctx: &egui::Context) {
        if self.scanning_wu_drivers {
            return;
        }
        self.scanning_wu_drivers = true;
        self.status_line = self
            .tr(
                "Se caută drivere disponibile pe serverele Microsoft Update...",
                "Searching Microsoft Update for optional/missing drivers...",
            )
            .to_string();
        let tx = self.tx.clone();
        let ctx_clone = ctx.clone();
        std::thread::spawn(move || {
            let res = check_windows_update_drivers();
            let _ = tx.send(BgMessage::WuDriversReady(res));
            ctx_clone.request_repaint();
        });
    }

    fn trigger_single_github_check(&mut self, repo: &str, ctx: &egui::Context) {
        let r = repo.to_string();
        let tx = self.tx.clone();
        let ctx_clone = ctx.clone();
        self.status_line = format!("Se interoghează GitHub pentru {r}...");
        std::thread::spawn(move || {
            let info = fetch_single_github_release(&r);
            let _ = tx.send(BgMessage::SingleGithubRelease(r, info));
            ctx_clone.request_repaint();
        });
    }

    fn poll_messages(&mut self, ctx: &egui::Context) {
        while let Ok(msg) = self.rx.try_recv() {
            match msg {
                BgMessage::SpecsReady(s) => {
                    self.specs = Some(s);
                    self.scanning_specs = false;
                }
                BgMessage::DriversReady(d) => {
                    self.drivers = d;
                    self.scanning_drivers = false;
                }
                BgMessage::WuDriversReady(res) => {
                    self.scanning_wu_drivers = false;
                    match &res {
                        Ok(list) => {
                            self.status_line = format!(
                                "Windows Update: {} drivere opționale/noi găsite.",
                                list.len()
                            );
                        }
                        Err(e) => {
                            self.status_line = format!("Windows Update: {e}");
                        }
                    }
                    self.wu_driver_updates = Some(res);
                }
                BgMessage::SelfUpdateChecked(res) => {
                    self.checking_self_update = false;
                    match res {
                        Ok(Some(info)) => {
                            if info.is_newer {
                                self.task_logs.push(format!(
                                    "⬆ [HUDI Update] Versiune nouă disponibilă pe GitHub: {} (curent: v{})",
                                    info.tag, APP_VERSION
                                ));
                                self.status_line = format!(
                                    "⬆ HUDI {} este disponibil pe GitHub! Apasă pe butonul din stânga pentru auto-update.",
                                    info.tag
                                );
                            } else {
                                self.task_logs.push(format!(
                                    "✓ [HUDI Update] HUDI v{} este la zi (ultimul release: {}).",
                                    APP_VERSION, info.tag
                                ));
                            }
                            self.self_update = Some(info);
                        }
                        Ok(None) => {
                            self.self_update = None;
                        }
                        Err(e) => {
                            self.task_logs
                                .push(format!("ℹ [HUDI Update] Verificare GitHub: {e}"));
                        }
                    }
                }
                BgMessage::SelfUpdateFinished { success, message } => {
                    self.installing_self_update = false;
                    self.busy_tasks.remove("self:hudi");
                    self.active_tasks.remove("self:hudi");
                    self.status_line = message.clone();
                    self.task_logs.push(message);
                    if success {
                        relaunch_current_exe_and_close(ctx);
                    }
                }
                BgMessage::AppsScanProgress(txt) => {
                    self.task_logs.push(format!("ℹ [Scan] {txt}"));
                    self.status_line = txt;
                }
                BgMessage::AppsReady {
                    installed,
                    registry_apps,
                    github_releases,
                    local_github_apps,
                    winget_installed_ids,
                } => {
                    self.registry_apps = registry_apps;
                    self.local_github_cache = local_github_apps;
                    self.scanning_apps = false;
                    let upd_count = installed
                        .iter()
                        .filter(|a| a.has_update() && !self.cfg.pinned_ids.contains(&a.id))
                        .count();
                    self.status_line = match self.cfg.lang {
                        Lang::Ro => {
                            if upd_count == 0 {
                                "Scanare completă: toate aplicațiile sunt la zi.".to_string()
                            } else {
                                format!("Scanare completă: {upd_count} actualizări disponibile.")
                            }
                        }
                        Lang::En => {
                            if upd_count == 0 {
                                "Scan complete: all apps are up to date.".to_string()
                            } else {
                                format!("Scan complete: {upd_count} updates available.")
                            }
                        }
                    };
                    self.task_logs.push(format!(
                        "✓ [Scan] {} pachete verificate ({} GitHub repos) → {} update-uri găsite.",
                        installed.len(),
                        github_releases.len(),
                        upd_count
                    ));
                    self.installed_apps = installed;
                    for (k, v) in github_releases {
                        self.github_releases.insert(k, v);
                    }
                    self.winget_installed_ids = winget_installed_ids;
                }
                BgMessage::SingleGithubRelease(repo, info_opt) => match info_opt {
                    Some(info) => {
                        self.status_line = format!(
                            "✓ GitHub {}: ultima versiune online este {}",
                            repo, info.tag_name
                        );
                        self.github_releases.insert(repo.to_lowercase(), info);
                    }
                    None => {
                        self.status_line = format!(
                            "ℹ Nu s-a găsit release public pentru {repo} (sau limită API)."
                        );
                    }
                },
                BgMessage::TaskStarted {
                    key,
                    app_name,
                    stage,
                } => {
                    let k_low = key.to_lowercase();
                    self.session_results.remove(&k_low);
                    self.last_finished = None;
                    self.task_logs
                        .push(format!("▶ [{app_name}] {stage}"));
                    self.active_tasks.insert(
                        k_low,
                        ActiveTaskUi {
                            app_name,
                            stage: stage.clone(),
                            progress: Some(0.02),
                            started_at: std::time::Instant::now(),
                        },
                    );
                    self.status_line = stage;
                }
                BgMessage::TaskUpdate {
                    key,
                    stage,
                    progress,
                    log_line,
                } => {
                    let k_low = key.to_lowercase();
                    let elapsed = self
                        .active_tasks
                        .get(&k_low)
                        .map(|t| t.started_at.elapsed().as_secs())
                        .unwrap_or(0);
                    if let Some(entry) = self.active_tasks.get_mut(&k_low) {
                        entry.stage = stage.clone();
                        entry.progress = progress;
                    }
                    if let Some(line) = log_line {
                        self.task_logs
                            .push(format!("  [{:02}:{:02}] {line}", elapsed / 60, elapsed % 60));
                        if self.task_logs.len() > 250 {
                            self.task_logs.remove(0);
                        }
                    }
                    self.status_line = stage;
                }
                BgMessage::TaskFinished {
                    key,
                    app_name,
                    success,
                    message,
                    installed_github,
                } => {
                    self.busy_tasks.retain(|b| !b.eq_ignore_ascii_case(&key));
                    let k_low = key.to_lowercase();
                    let elapsed = self
                        .active_tasks
                        .remove(&k_low)
                        .map(|t| t.started_at.elapsed().as_secs())
                        .unwrap_or(0);
                    self.task_logs.push(format!(
                        "{} [{:02}:{:02}] {message}",
                        if success { "✓" } else { "✗" },
                        elapsed / 60,
                        elapsed % 60
                    ));
                    self.session_results
                        .insert(k_low, (success, message.clone()));
                    self.last_finished = Some(FinishedTaskUi {
                        app_name,
                        success,
                        message: message.clone(),
                        elapsed_secs: elapsed,
                    });
                    self.status_line = message;
                    if let Some(tracked) = installed_github {
                        self.local_github_cache.insert(
                            tracked.repo.to_lowercase(),
                            (
                                tracked.installed_version.clone(),
                                tracked.install_dir.clone(),
                                tracked.exe_path.clone(),
                            ),
                        );
                        self.cfg
                            .tracked_github
                            .insert(tracked.repo.to_lowercase(), tracked);
                        self.cfg.save();
                    }
                    if success {
                        if let Some(pkg) = key.strip_prefix("uninstall:") {
                            self.winget_installed_ids.remove(&pkg.to_lowercase());
                            self.installed_apps
                                .retain(|a| !a.id.eq_ignore_ascii_case(pkg));
                        } else if let Some(pkg) = key.strip_prefix("winget:") {
                            self.winget_installed_ids.insert(pkg.to_lowercase());
                            for app in &mut self.installed_apps {
                                if app.id.eq_ignore_ascii_case(pkg) {
                                    if let Some(av) = app.available_version.take() {
                                        app.installed_version = av;
                                    }
                                }
                            }
                        } else if let Some(repo) = key.strip_prefix("gh:") {
                            for app in &mut self.installed_apps {
                                if app
                                    .github_repo
                                    .as_deref()
                                    .map(|r| r.eq_ignore_ascii_case(repo))
                                    .unwrap_or(false)
                                {
                                    if let Some(av) = app.available_version.take() {
                                        app.installed_version = normalize_ver(&av);
                                    }
                                }
                            }
                        }
                    }
                    // Advance sequential queue to the next waiting task!
                    self.pump_task_queue(ctx);
                    ctx.request_repaint();
                }
            }
        }
    }

    fn is_any_busy(&self) -> bool {
        self.scanning_apps
            || self.scanning_drivers
            || self.scanning_specs
            || self.scanning_wu_drivers
            || !self.busy_tasks.is_empty()
    }

    fn mark_copied(&mut self, ctx: &egui::Context, text: &str, badge_id: &str) {
        ctx.copy_text(text.to_string());
        let now = ctx.input(|i| i.time);
        self.copied_badge = Some((badge_id.to_string(), now + 1.6));
    }

    fn is_just_copied(&self, ctx: &egui::Context, badge_id: &str) -> bool {
        if let Some((id, until)) = &self.copied_badge {
            let now = ctx.input(|i| i.time);
            if id == badge_id && now < *until {
                ctx.request_repaint_after(std::time::Duration::from_millis(100));
                return true;
            }
        }
        false
    }
}

impl eframe::App for HudiApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.poll_messages(ctx);

        let pal = palette_for(self.cfg.theme);
        if self.applied_theme != Some(self.cfg.theme)
            || ctx.style().visuals.override_text_color != Some(pal.text_primary)
        {
            apply_theme(ctx, self.cfg.theme);
            self.applied_theme = Some(self.cfg.theme);
        }

        // Left Sidebar
        egui::SidePanel::left("hudi_sidebar")
            .resizable(false)
            .exact_width(232.0)
            .frame(
                Frame::none()
                    .fill(pal.bg_sidebar)
                    .inner_margin(Margin::symmetric(13.0, 14.0))
                    .stroke(Stroke::new(1.0_f32, pal.border_subtle)),
            )
            .show(ctx, |ui| {
                self.render_sidebar(ui, ctx, &pal);
            });

        // Bottom status bar
        egui::TopBottomPanel::bottom("hudi_statusbar")
            .exact_height(32.0)
            .frame(
                Frame::none()
                    .fill(pal.bg_sidebar)
                    .inner_margin(Margin::symmetric(14.0, 6.0))
                    .stroke(Stroke::new(1.0_f32, pal.border_subtle)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    if self.is_any_busy() {
                        ui.spinner();
                    } else {
                        let (rect, _) = ui.allocate_exact_size(Vec2::splat(8.0), Sense::hover());
                        ui.painter().circle_filled(rect.center(), 3.5, pal.green_ok);
                    }
                    ui.label(
                        RichText::new(&self.status_line)
                            .size(12.0)
                            .color(pal.text_secondary),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let ver_txt = if self.checking_self_update {
                            format!("HUDI v{APP_VERSION} · ⟳")
                        } else {
                            format!(
                                "HUDI v{APP_VERSION} · {}",
                                self.cfg.theme.label(self.cfg.lang)
                            )
                        };
                        if ui
                            .add(
                                egui::Button::new(
                                    RichText::new(ver_txt).size(11.0).color(pal.text_muted),
                                )
                                .frame(false),
                            )
                            .on_hover_text(self.tr(
                                "Click pentru a verifica dacă a apărut un update pentru HUDI pe GitHub",
                                "Click to check GitHub for a new HUDI release",
                            ))
                            .clicked()
                        {
                            self.trigger_self_update_check(ctx, true);
                        }
                        ui.add_space(8.0);
                        let log_lbl = format!(
                            "📜 {} ({})",
                            self.tr("Jurnal", "Log"),
                            self.task_logs.len()
                        );
                        if pill_toggle(ui, &log_lbl, self.page == Page::Journal, &pal) {
                            self.page = Page::Journal;
                        }
                    });
                });
            });

        // Slim live banner above statusbar only when NOT already on the Journal tab
        if self.page != Page::Journal
            && (!self.active_tasks.is_empty() || self.last_finished.is_some())
        {
            self.render_activity_drawer(ctx, &pal);
        }

        // Main Central Canvas with Ambient Aurora & Grid Background
        egui::CentralPanel::default()
            .frame(
                Frame::none()
                    .fill(pal.bg_canvas)
                    .inner_margin(Margin::symmetric(22.0, 16.0)),
            )
            .show(ctx, |ui| {
                if self.cfg.ambient_bg {
                    let full_rect = ctx.available_rect();
                    draw_ambient_background(ui.painter(), full_rect, &pal);
                }

                // Animated shimmer bar when scanning or installing
                if self.is_any_busy() {
                    let t = ui.input(|i| i.time) as f32;
                    let (bar_rect, _) = ui.allocate_exact_size(
                        Vec2::new(ui.available_width(), 3.0),
                        Sense::hover(),
                    );
                    ui.painter()
                        .rect_filled(bar_rect, Rounding::same(2.0), pal.bg_subtle);
                    let w = bar_rect.width() * 0.28;
                    let phase = ((t * 1.35).sin() * 0.5 + 0.5) * (bar_rect.width() - w);
                    let active_rect = egui::Rect::from_min_size(
                        egui::pos2(bar_rect.left() + phase, bar_rect.top()),
                        Vec2::new(w, 3.0),
                    );
                    ui.painter()
                        .rect_filled(active_rect, Rounding::same(2.0), pal.accent_hover);
                    ctx.request_repaint();
                    ui.add_space(6.0);
                }

                match self.page {
                    Page::Updates => self.render_updates_page(ui, ctx, &pal),
                    Page::Drivers => self.render_drivers_page(ui, ctx, &pal),
                    Page::Install => self.render_install_page(ui, ctx, &pal),
                    Page::Specs => self.render_specs_page(ui, ctx, &pal),
                    Page::Journal => self.render_journal_page(ui, ctx, &pal),
                }
            });
    }
}

impl HudiApp {
    fn render_sidebar(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, pal: &ThemePalette) {
        // Brand block with custom glassmorphic HUDI icon!
        ui.horizontal(|ui| {
            ui.add(
                egui::Image::new(&self.logo_tex)
                    .fit_to_exact_size(Vec2::splat(40.0))
                    .rounding(Rounding::same(9.0)),
            );
            ui.add_space(4.0);
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 1.0;
                ui.label(
                    RichText::new("HUDI")
                        .size(19.0)
                        .strong()
                        .color(pal.text_primary),
                );
                ui.label(
                    RichText::new(format!("v{APP_VERSION} · Hardware & Updates"))
                        .size(10.5)
                        .color(pal.text_muted),
                );
            });
        });

        // Self-update notification banner right below the HUDI brand block when a new release exists!
        if let Some(su) = self.self_update.clone() {
            if su.is_newer {
                ui.add_space(10.0);
                Frame::none()
                    .fill(pal.amber_dim)
                    .stroke(Stroke::new(1.0_f32, pal.amber_warn))
                    .rounding(Rounding::same(8.0))
                    .inner_margin(Margin::symmetric(10.0, 8.0))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.label(
                            RichText::new(format!(
                                "⬆ HUDI {} {}",
                                su.tag,
                                self.tr("disponibil!", "available!")
                            ))
                            .size(12.0)
                            .strong()
                            .color(pal.amber_warn),
                        );
                        ui.add_space(4.0);
                        let btn_lbl = if self.installing_self_update {
                            self.tr("⟳ Se actualizează...", "⟳ Updating...")
                        } else {
                            self.tr("Actualizează & Repornește", "Update & Restart")
                        };
                        let btn = egui::Button::new(
                            RichText::new(btn_lbl)
                                .size(11.5)
                                .strong()
                                .color(Color32::WHITE),
                        )
                        .fill(pal.accent)
                        .min_size(Vec2::new(ui.available_width(), 26.0));
                        let hover_notes = if su.notes.trim().is_empty() {
                            format!("https://github.com/{HUDI_REPO}/releases")
                        } else {
                            su.notes.clone()
                        };
                        if ui
                            .add_enabled(!self.installing_self_update, btn)
                            .on_hover_text(hover_notes)
                            .clicked()
                        {
                            self.installing_self_update = true;
                            self.busy_tasks.insert("self:hudi".into());
                            let tx = self.tx.clone();
                            let ctx_c = ctx.clone();
                            std::thread::spawn(move || {
                                install_self_update_and_stage(su, tx, ctx_c);
                            });
                        }
                    });
            }
        }

        ui.add_space(16.0);

        let updates_count = self
            .installed_apps
            .iter()
            .filter(|a| a.has_update() && !self.cfg.pinned_ids.contains(&a.id))
            .count();

        let driver_issues = self.drivers.iter().filter(|d| d.has_issue()).count();

        let nav_items = [
            (
                Page::Updates,
                "↻",
                self.tr("Update-uri", "Updates"),
                if updates_count > 0 {
                    Some((updates_count.to_string(), pal.amber_dim, pal.amber_warn))
                } else if !self.installed_apps.is_empty() {
                    Some(("OK".into(), pal.green_dim, pal.green_ok))
                } else {
                    None
                },
            ),
            (
                Page::Drivers,
                "⚙",
                self.tr("Drivere & HWID", "Drivers & HWID"),
                if driver_issues > 0 {
                    Some((driver_issues.to_string(), pal.red_dim, pal.red_err))
                } else if !self.drivers.is_empty() {
                    Some(("OK".into(), pal.green_dim, pal.green_ok))
                } else {
                    None
                },
            ),
            (
                Page::Install,
                "⬇",
                self.tr("Instalare Rapidă", "Quick Install"),
                None,
            ),
            (
                Page::Specs,
                "▣",
                self.tr("Specs Calculator", "PC Specs"),
                None,
            ),
            (
                Page::Journal,
                "📜",
                self.tr("Jurnal Live", "Live Console"),
                if !self.active_tasks.is_empty() {
                    Some((
                        format!("⟳ {}", self.active_tasks.len()),
                        pal.accent_dim,
                        pal.accent_hover,
                    ))
                } else if !self.task_logs.is_empty() {
                    Some((
                        self.task_logs.len().to_string(),
                        pal.bg_subtle,
                        pal.text_secondary,
                    ))
                } else {
                    None
                },
            ),
        ];

        for (target_page, icon, label, badge) in nav_items {
            let selected = self.page == target_page;
            let id = ui.make_persistent_id(("nav", label));
            let (rect, resp) =
                ui.allocate_exact_size(Vec2::new(ui.available_width(), 39.0), Sense::click());
            if resp.hovered() {
                ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
            }

            let sel_t = ctx.animate_bool_with_time(id.with("sel"), selected, 0.12);
            let hov_t = ctx.animate_bool_with_time(id.with("hov"), resp.hovered(), 0.10);

            let bg = if sel_t > 0.01 {
                lerp_color(pal.bg_sidebar, pal.nav_selected_bg, sel_t)
            } else {
                lerp_color(pal.bg_sidebar, pal.nav_hover_bg, hov_t)
            };

            ui.painter().rect_filled(rect, Rounding::same(8.0), bg);
            if sel_t > 0.01 {
                let bar_h = 18.0 * sel_t;
                let bar_rect = egui::Rect::from_center_size(
                    egui::pos2(rect.left() + 2.0, rect.center().y),
                    Vec2::new(3.5, bar_h),
                );
                ui.painter()
                    .rect_filled(bar_rect, Rounding::same(2.0), pal.accent_hover);
            }

            let fg = if selected || resp.hovered() {
                pal.text_primary
            } else {
                pal.text_secondary
            };

            ui.painter().text(
                egui::pos2(rect.left() + 14.0, rect.center().y),
                egui::Align2::LEFT_CENTER,
                icon,
                FontId::proportional(14.5),
                if selected { pal.accent_hover } else { fg },
            );
            ui.painter().text(
                egui::pos2(rect.left() + 36.0, rect.center().y),
                egui::Align2::LEFT_CENTER,
                label,
                FontId::proportional(13.5),
                fg,
            );

            if let Some((btxt, bbg, bfg)) = badge {
                let galley =
                    ui.painter()
                        .layout_no_wrap(btxt, FontId::proportional(11.0), bfg);
                let bw = (galley.size().x + 12.0).max(22.0);
                let brect = egui::Rect::from_center_size(
                    egui::pos2(rect.right() - bw * 0.5 - 8.0, rect.center().y),
                    Vec2::new(bw, 19.0),
                );
                ui.painter().rect_filled(brect, Rounding::same(9.0), bbg);
                ui.painter().galley(
                    egui::pos2(
                        brect.center().x - galley.size().x * 0.5,
                        brect.center().y - galley.size().y * 0.5,
                    ),
                    galley,
                    bfg,
                );
            }

            if resp.clicked() {
                self.page = target_page;
            }
            ui.add_space(3.0);
        }

        ui.with_layout(Layout::bottom_up(Align::Min), |ui| {
            ui.add_space(2.0);

            // Language + Ambient Background switch row
            ui.horizontal(|ui| {
                let bg_lbl = if self.cfg.ambient_bg {
                    self.tr("✦ Fundal: ON", "✦ Glow: ON")
                } else {
                    self.tr("✧ Fundal: OFF", "✧ Glow: OFF")
                };
                if pill_toggle(ui, bg_lbl, self.cfg.ambient_bg, pal) {
                    self.cfg.ambient_bg = !self.cfg.ambient_bg;
                    self.cfg.save();
                }

                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if pill_toggle(ui, "EN", self.cfg.lang == Lang::En, pal) {
                        self.cfg.lang = Lang::En;
                        self.cfg.save();
                    }
                    if pill_toggle(ui, "RO", self.cfg.lang == Lang::Ro, pal) {
                        self.cfg.lang = Lang::Ro;
                        self.cfg.save();
                    }
                });
            });

            ui.add_space(8.0);

            // Theme Swatch Picker Row
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(self.tr("Temă:", "Theme:"))
                        .size(11.5)
                        .color(pal.text_muted),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    for &th in AppTheme::ALL.iter().rev() {
                        let th_pal = palette_for(th);
                        let is_sel = self.cfg.theme == th;
                        let (r, resp) =
                            ui.allocate_exact_size(Vec2::splat(20.0), Sense::click());
                        if resp.hovered() {
                            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                        }
                        if is_sel {
                            ui.painter().circle_stroke(
                                r.center(),
                                9.5,
                                Stroke::new(2.0_f32, pal.text_primary),
                            );
                        } else if resp.hovered() {
                            ui.painter().circle_stroke(
                                r.center(),
                                9.0,
                                Stroke::new(1.2_f32, pal.text_secondary),
                            );
                        }
                        ui.painter().circle_filled(r.center(), 6.8, th_pal.swatch);
                        if th.label(self.cfg.lang) == "Luminos" || th.label(self.cfg.lang) == "Frost" {
                            ui.painter().circle_stroke(
                                r.center(),
                                6.8,
                                Stroke::new(1.0_f32, Color32::from_rgb(148, 163, 184)),
                            );
                        }
                        if resp.on_hover_text(th.label(self.cfg.lang)).clicked() {
                            self.cfg.theme = th;
                            self.cfg.save();
                            apply_theme(ctx, th);
                            self.applied_theme = Some(th);
                        }
                    }
                });
            });

            ui.add_space(8.0);
            ui.separator();
            ui.add_space(8.0);

            // Force Check All Sources button
            let btn_txt = if self.scanning_apps || self.scanning_drivers {
                self.tr("⟳ Se verifică...", "⟳ Checking...")
            } else {
                self.tr("↻ Verifică tot acum", "↻ Force Check All")
            };
            let btn = egui::Button::new(
                RichText::new(btn_txt)
                    .size(13.0)
                    .strong()
                    .color(Color32::WHITE),
            )
            .fill(pal.accent)
            .min_size(Vec2::new(ui.available_width(), 34.0))
            .rounding(Rounding::same(8.0));
            if ui
                .add_enabled(!self.scanning_apps, btn)
                .on_hover_text(self.tr(
                    "Re-scanează forțat winget, GitHub Releases, Registrul Windows și Driverele",
                    "Force refresh winget, GitHub Releases, Registry, and Drivers",
                ))
                .clicked()
            {
                self.trigger_full_refresh(ctx);
            }
        });
    }

    // =========================================================================
    // PAGE 1: UPDATES & INSTALLED APPS
    // =========================================================================
    fn render_updates_page(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, pal: &ThemePalette) {
        let updatable_apps: Vec<InstalledApp> = self
            .installed_apps
            .iter()
            .filter(|a| a.has_update() && !self.cfg.pinned_ids.contains(&a.id))
            .cloned()
            .collect();
        let upd_count = updatable_apps.len();
        let pinned_count = self
            .installed_apps
            .iter()
            .filter(|a| a.has_update() && self.cfg.pinned_ids.contains(&a.id))
            .count();

        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                ui.label(
                    RichText::new(
                        self.tr("Update-uri Disponibile", "Available Updates"),
                    )
                    .size(21.0)
                    .strong()
                    .color(pal.text_primary),
                );
                ui.label(
                    RichText::new(self.tr(
                        "Doar aplicațiile la care a apărut o versiune nouă (winget + GitHub Releases)",
                        "Showing only applications with a newer version available (winget + GitHub Releases)",
                    ))
                    .size(12.5)
                    .color(pal.text_secondary),
                );
            });

            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if upd_count > 0 {
                    let lbl = format!(
                        "{} ({upd_count})",
                        self.tr("⬆ Actualizează tot", "⬆ Update All")
                    );
                    let btn = egui::Button::new(
                        RichText::new(lbl).size(13.0).strong().color(Color32::WHITE),
                    )
                    .fill(pal.accent)
                    .rounding(Rounding::same(8.0))
                    .min_size(Vec2::new(148.0, 34.0));
                    if ui.add_enabled(self.busy_tasks.is_empty(), btn).clicked() {
                        for app in updatable_apps {
                            self.launch_app_update(&app, ctx);
                        }
                    }
                }
            });
        });

        ui.add_space(12.0);

        if pinned_count == 0 && self.updates_filter == UpdateFilter::Pinned {
            self.updates_filter = UpdateFilter::UpdatesOnly;
        }

        // Filter bar + instant search
        ui.horizontal(|ui| {
            let upd_lbl = format!(
                "{} ({upd_count})",
                self.tr("De actualizat", "Available")
            );
            if pill_toggle(
                ui,
                &upd_lbl,
                self.updates_filter == UpdateFilter::UpdatesOnly,
                pal,
            ) {
                self.updates_filter = UpdateFilter::UpdatesOnly;
            }
            if pinned_count > 0 {
                let pin_lbl = format!("{} ({pinned_count})", self.tr("Ignorate", "Pinned"));
                if pill_toggle(
                    ui,
                    &pin_lbl,
                    self.updates_filter == UpdateFilter::Pinned,
                    pal,
                ) {
                    self.updates_filter = UpdateFilter::Pinned;
                }
            }

            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if !self.updates_search.is_empty() && ui.small_button("✕").clicked() {
                    self.updates_search.clear();
                }
                let hint = self.tr("🔍 Filtrează update-uri...", "🔍 Filter updates...");
                ui.add(
                    egui::TextEdit::singleline(&mut self.updates_search)
                        .text_color(pal.text_primary)
                        .hint_text(hint)
                        .desired_width(230.0)
                        .margin(Margin::symmetric(10.0, 6.0)),
                );
            });
        });

        ui.add_space(10.0);

        if self.scanning_apps && self.installed_apps.is_empty() {
            render_empty_card(
                ui,
                pal,
                self.tr(
                    "Se caută versiuni noi online pentru aplicațiile tale...",
                    "Checking online sources for available application updates...",
                ),
            );
            return;
        }

        let q = self.updates_search.trim().to_lowercase();
        let filtered: Vec<InstalledApp> = self
            .installed_apps
            .iter()
            .filter(|a| {
                let is_pin = self.cfg.pinned_ids.contains(&a.id);
                let tkey = match a.source {
                    AppSource::Winget => format!("winget:{}", a.id).to_lowercase(),
                    _ => a.id.to_lowercase(),
                };
                let currently_updating = self.active_tasks.contains_key(&tkey);
                match self.updates_filter {
                    UpdateFilter::UpdatesOnly => (a.has_update() && !is_pin) || currently_updating,
                    UpdateFilter::Pinned => a.has_update() && is_pin,
                }
            })
            .filter(|a| {
                if q.is_empty() {
                    true
                } else {
                    a.name.to_lowercase().contains(&q)
                        || a.id.to_lowercase().contains(&q)
                        || a.publisher.to_lowercase().contains(&q)
                }
            })
            .cloned()
            .collect();

        if filtered.is_empty() {
            let msg = if self.updates_search.trim().is_empty() {
                self.tr(
                    "✓ Toate aplicațiile tale sunt la zi! Nu există niciun update disponibil momentan.",
                    "✓ Everything is up to date! No application updates available right now.",
                )
            } else {
                self.tr(
                    "Niciun update nu corespunde căutării.",
                    "No updates match your search.",
                )
            };
            render_empty_card(ui, pal, msg);
            return;
        }

        ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                for app in &filtered {
                    self.render_installed_app_row(ui, ctx, pal, app);
                }
            });
    }

    fn render_installed_app_row(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &egui::Context,
        pal: &ThemePalette,
        app: &InstalledApp,
    ) {
        let is_pinned = self.cfg.pinned_ids.contains(&app.id);
        let has_upd = app.has_update() && !is_pinned;
        let task_key = match app.source {
            AppSource::Winget => format!("winget:{}", app.id),
            AppSource::GitHub => app.id.clone(),
            AppSource::Registry => app.id.clone(),
        };
        let k_low = task_key.to_lowercase();
        let active_info = self.active_tasks.get(&k_low).cloned();
        let is_busy = active_info.is_some() || self.busy_tasks.iter().any(|b| b.eq_ignore_ascii_case(&task_key));
        let session_res = self.session_results.get(&k_low).cloned();

        let card_id = ui.make_persistent_id(("app_row", &app.id));
        let border_col = if is_busy {
            pal.accent_hover
        } else if has_upd {
            pal.amber_warn
        } else {
            pal.border_subtle
        };

        animated_card_frame(ui, ctx, pal, card_id, border_col, |ui| {
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 3.0;
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(&app.name)
                                .size(14.0)
                                .strong()
                                .color(pal.text_primary),
                        );
                        let (sbg, sfg) = match app.source {
                            AppSource::Winget => (pal.accent_dim, pal.accent_hover),
                            AppSource::GitHub => (
                                Color32::from_rgba_unmultiplied(168, 85, 247, 42),
                                if pal.is_light {
                                    Color32::from_rgb(126, 34, 206)
                                } else {
                                    Color32::from_rgb(216, 180, 254)
                                },
                            ),
                            AppSource::Registry => (pal.bg_subtle, pal.text_muted),
                        };
                        draw_badge(ui, app.source.label(), sbg, sfg);
                        if is_pinned {
                            draw_badge(
                                ui,
                                self.tr("Ignorat", "Pinned"),
                                pal.bg_subtle,
                                pal.text_secondary,
                            );
                        }
                        if let Some((ok, _)) = &session_res {
                            if *ok {
                                draw_badge(
                                    ui,
                                    self.tr("✓ Actualizat acum", "✓ Just Updated"),
                                    pal.green_dim,
                                    pal.green_ok,
                                );
                            } else {
                                draw_badge(
                                    ui,
                                    self.tr("⚠ Eroare (vezi Jurnal)", "⚠ Failed (see Log)"),
                                    pal.red_dim,
                                    pal.red_err,
                                );
                            }
                        }
                    });

                    let sub = if !app.publisher.is_empty() {
                        format!("{} · {}", app.publisher, app.id)
                    } else {
                        app.id.clone()
                    };
                    ui.label(RichText::new(sub).size(11.5).color(pal.text_muted));
                });

                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if has_upd || is_busy {
                        let elapsed = active_info
                            .as_ref()
                            .map(|a| a.started_at.elapsed().as_secs())
                            .unwrap_or(0);
                        let btn_lbl = if is_busy {
                            format!("⟳ {} ({elapsed}s)", self.tr("În lucru", "Working"))
                        } else {
                            "Update".to_string()
                        };
                        let btn = egui::Button::new(
                            RichText::new(btn_lbl)
                                .size(12.5)
                                .strong()
                                .color(Color32::WHITE),
                        )
                        .fill(pal.accent)
                        .min_size(Vec2::new(88.0, 28.0));
                        if ui.add_enabled(!is_busy, btn).clicked() {
                            self.launch_app_update(app, ctx);
                        }
                    }

                    if !is_busy && (app.has_update() || is_pinned) {
                        // Inline 2-click Uninstall button next to Pin/Ignore (for winget packages)
                        if app.source == AppSource::Winget {
                            let now = ctx.input(|i| i.time);
                            let armed = self
                                .confirm_uninstall
                                .as_ref()
                                .map(|(id, until)| id == &app.id && now < *until)
                                .unwrap_or(false);
                            if armed {
                                ctx.request_repaint_after(std::time::Duration::from_millis(200));
                            }
                            let un_lbl = if armed {
                                self.tr("Sigur? (Click)", "Sure? (Click)")
                            } else {
                                "Uninstall"
                            };
                            let un_btn = egui::Button::new(
                                RichText::new(un_lbl).size(11.5).color(if armed {
                                    Color32::WHITE
                                } else {
                                    pal.red_err
                                }),
                            )
                            .fill(if armed { pal.red_err } else { pal.red_dim });
                            if ui
                                .add(un_btn)
                                .on_hover_text(self.tr(
                                    "Dezinstalează silențios această aplicație (click de 2 ori pentru confirmare)",
                                    "Silently uninstall this application (click twice to confirm)",
                                ))
                                .clicked()
                            {
                                if armed {
                                    self.confirm_uninstall = None;
                                    self.enqueue_task(
                                        QueuedTask::WingetUninstall {
                                            pkg_id: app.id.clone(),
                                            name: app.name.clone(),
                                        },
                                        ctx,
                                    );
                                } else {
                                    self.confirm_uninstall = Some((app.id.clone(), now + 4.0));
                                }
                            }
                        }

                        let pin_lbl = if is_pinned {
                            self.tr("Deblochează", "Unpin")
                        } else {
                            self.tr("Ignoră", "Pin")
                        };
                        if ui
                            .add(
                                egui::Button::new(
                                    RichText::new(pin_lbl).size(11.5).color(pal.text_secondary),
                                )
                                .fill(pal.bg_subtle),
                            )
                            .clicked()
                        {
                            if is_pinned {
                                self.cfg.pinned_ids.remove(&app.id);
                            } else {
                                self.cfg.pinned_ids.insert(app.id.clone());
                            }
                            self.cfg.save();
                        }
                    }

                    if let Some(loc) = &app.install_location {
                        if Path::new(loc).exists()
                            && ui
                                .add(
                                    egui::Button::new(
                                        RichText::new("📂").size(12.0).color(pal.text_primary),
                                    )
                                    .fill(pal.bg_subtle),
                                )
                                .on_hover_text(loc)
                                .clicked()
                        {
                            let _ = Command::new("explorer.exe").arg(loc).spawn();
                        }
                    }

                    ui.add_space(6.0);

                    if let Some(avail) = &app.available_version {
                        if !is_pinned {
                            draw_badge(
                                ui,
                                &format!("{}  →  {}", app.installed_version, avail),
                                pal.amber_dim,
                                pal.amber_warn,
                            );
                        } else {
                            draw_badge(
                                ui,
                                &app.installed_version,
                                pal.bg_subtle,
                                pal.text_secondary,
                            );
                        }
                    } else {
                        draw_badge(
                            ui,
                            &app.installed_version,
                            pal.bg_subtle,
                            pal.text_secondary,
                        );
                    }
                });
            });

            // Inline live progress bar directly inside the app row while updating!
            if let Some(act) = &active_info {
                ui.add_space(6.0);
                render_inline_task_bar(ui, ctx, pal, act);
            }
        });
        ui.add_space(4.0);
    }

    fn enqueue_task(&mut self, task: QueuedTask, ctx: &egui::Context) {
        let key = task.key();
        if self.busy_tasks.iter().any(|b| b.eq_ignore_ascii_case(&key)) {
            return;
        }
        self.busy_tasks.insert(key);
        self.pending_queue.push_back(task);
        self.pump_task_queue(ctx);
    }

    fn pump_task_queue(&mut self, ctx: &egui::Context) {
        if !self.active_tasks.is_empty() {
            return;
        }
        let Some(next) = self.pending_queue.pop_front() else {
            return;
        };
        let tx = self.tx.clone();
        let ctx_c = ctx.clone();
        match next {
            QueuedTask::WingetInstall { pkg_id, name } => {
                std::thread::spawn(move || {
                    run_winget_action(pkg_id, name, false, tx, ctx_c);
                });
            }
            QueuedTask::WingetUpgrade { pkg_id, name } => {
                std::thread::spawn(move || {
                    run_winget_action(pkg_id, name, true, tx, ctx_c);
                });
            }
            QueuedTask::WingetUninstall { pkg_id, name } => {
                std::thread::spawn(move || {
                    run_winget_uninstall(pkg_id, name, tx, ctx_c);
                });
            }
            QueuedTask::GithubInstallOrUpdate { repo, name, rel } => {
                std::thread::spawn(move || {
                    run_github_install_or_update(repo, name, rel, tx, ctx_c);
                });
            }
        }
    }

    fn launch_app_update(&mut self, app: &InstalledApp, ctx: &egui::Context) {
        match app.source {
            AppSource::Winget => {
                self.enqueue_task(
                    QueuedTask::WingetUpgrade {
                        pkg_id: app.id.clone(),
                        name: app.name.clone(),
                    },
                    ctx,
                );
            }
            AppSource::GitHub => {
                if let Some(repo) = &app.github_repo {
                    let rel = self.github_releases.get(&repo.to_lowercase()).cloned();
                    self.enqueue_task(
                        QueuedTask::GithubInstallOrUpdate {
                            repo: repo.clone(),
                            name: app.name.clone(),
                            rel,
                        },
                        ctx,
                    );
                }
            }
            AppSource::Registry => {}
        }
    }

    // =========================================================================
    // PAGE 2: DRIVERS & HARDWARE ID DECODER
    // =========================================================================
    fn render_drivers_page(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, pal: &ThemePalette) {
        let issues_count = self.drivers.iter().filter(|d| d.has_issue()).count();
        let missing_count = self.drivers.iter().filter(|d| d.problem_code == 28).count();

        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                ui.label(
                    RichText::new(
                        self.tr(
                            "Drivere & Identificare Hardware ID",
                            "Drivers & Hardware ID Decoder",
                        ),
                    )
                    .size(21.0)
                    .strong()
                    .color(pal.text_primary),
                );
                ui.label(
                    RichText::new(self.tr(
                        "Scanare nativă SetupAPI + decodare automată PCI / USB / ACPI Hardware IDs",
                        "Native SetupAPI device scan + offline PCI / USB / ACPI Hardware ID identification",
                    ))
                    .size(12.5)
                    .color(pal.text_secondary),
                );
            });

            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui
                    .add(
                        egui::Button::new(
                            RichText::new("Device Manager")
                                .size(12.5)
                                .color(pal.text_primary),
                        )
                        .fill(pal.bg_subtle)
                        .min_size(Vec2::new(118.0, 32.0)),
                    )
                    .clicked()
                {
                    let _ = Command::new("cmd.exe")
                        .args(["/C", "start", "", "devmgmt.msc"])
                        .creation_flags(CREATE_NO_WINDOW)
                        .spawn();
                }

                let wu_lbl = if self.scanning_wu_drivers {
                    self.tr("⟳ Căutare Windows Update...", "⟳ Querying Windows Update...")
                } else {
                    self.tr("☁ Caută drivere lipsă online", "☁ Check Windows Update Drivers")
                };
                let wu_btn = egui::Button::new(
                    RichText::new(wu_lbl)
                        .size(12.5)
                        .strong()
                        .color(Color32::WHITE),
                )
                .fill(pal.accent)
                .min_size(Vec2::new(194.0, 32.0));
                if ui.add_enabled(!self.scanning_wu_drivers, wu_btn).clicked() {
                    self.trigger_wu_driver_search(ctx);
                }
            });
        });

        ui.add_space(10.0);

        let (banner_bg, banner_border, banner_fg, banner_msg) = if issues_count == 0 {
            (
                pal.green_dim,
                pal.green_ok,
                pal.green_ok,
                format!(
                    "✓ {} ({} {})",
                    self.tr(
                        "Toate dispozitivele hardware detectate au driverele instalate și funcționează normal",
                        "All detected hardware devices have drivers installed and report zero errors"
                    ),
                    self.drivers.len(),
                    self.tr("dispozitive verificate", "devices verified")
                ),
            )
        } else {
            (
                pal.red_dim,
                pal.red_err,
                pal.red_err,
                format!(
                    "⚠ {} dispozitive cu probleme detectate ({} fără driver instalat — Cod 28). Vezi mai jos identificarea după Hardware ID!",
                    issues_count, missing_count
                ),
            )
        };

        Frame::none()
            .fill(banner_bg)
            .stroke(Stroke::new(1.0_f32, banner_border))
            .rounding(Rounding::same(8.0))
            .inner_margin(Margin::symmetric(14.0, 10.0))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(RichText::new(banner_msg).size(13.0).strong().color(banner_fg));
            });

        if let Some(wu_res) = &self.wu_driver_updates {
            ui.add_space(8.0);
            Frame::none()
                .fill(pal.bg_card)
                .stroke(Stroke::new(1.0_f32, pal.accent))
                .rounding(Rounding::same(8.0))
                .inner_margin(Margin::symmetric(14.0, 10.0))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    match wu_res {
                        Ok(list) if list.is_empty() => {
                            ui.label(
                                RichText::new(self.tr(
                                    "☁ Microsoft Update: Nu există drivere suplimentare neinstalate pentru acest PC.",
                                    "☁ Microsoft Update: No pending or optional driver updates found for this PC.",
                                ))
                                .size(12.5)
                                .color(pal.green_ok),
                            );
                        }
                        Ok(list) => {
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new(format!(
                                        "☁ Drivere găsite pe Windows Update ({}):",
                                        list.len()
                                    ))
                                    .size(13.0)
                                    .strong()
                                    .color(pal.accent_hover),
                                );
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    if ui
                                        .small_button(self.tr(
                                            "Deschide Windows Optional Updates",
                                            "Open Windows Optional Updates",
                                        ))
                                        .clicked()
                                    {
                                        let _ = Command::new("cmd.exe")
                                            .args([
                                                "/C",
                                                "start",
                                                "",
                                                "ms-settings:windowsupdate-optionalupdates",
                                            ])
                                            .creation_flags(CREATE_NO_WINDOW)
                                            .spawn();
                                    }
                                });
                            });
                            ui.add_space(4.0);
                            for u in list.iter().take(6) {
                                ui.label(
                                    RichText::new(format!(
                                        "• {}  [{} · {}]",
                                        u.title, u.driver_class, u.driver_ver_date
                                    ))
                                    .size(12.0)
                                    .color(pal.text_primary),
                                );
                            }
                        }
                        Err(e) => {
                            ui.label(
                                RichText::new(format!("☁ Eroare interogare: {e}"))
                                    .size(12.0)
                                    .color(pal.amber_warn),
                            );
                        }
                    }
                });
        }

        ui.add_space(10.0);

        ui.horizontal_wrapped(|ui| {
            if pill_toggle(
                ui,
                self.tr("Toate", "All"),
                !self.drivers_problems_only && self.drivers_cat_filter == "ALL",
                pal,
            ) {
                self.drivers_problems_only = false;
                self.drivers_cat_filter = "ALL".into();
            }
            let prob_lbl = format!("{} ({issues_count})", self.tr("Probleme / Lipsă", "Issues"));
            if pill_toggle(ui, &prob_lbl, self.drivers_problems_only, pal) {
                self.drivers_problems_only = !self.drivers_problems_only;
            }

            for cat in [
                "GPU / Display",
                "Network / Wi-Fi",
                "Audio",
                "Bluetooth",
                "NVMe / Storage",
                "Chipset / System",
                "USB",
                "HID / Peripherals",
            ] {
                if pill_toggle(
                    ui,
                    cat,
                    !self.drivers_problems_only && self.drivers_cat_filter == cat,
                    pal,
                ) {
                    self.drivers_problems_only = false;
                    self.drivers_cat_filter = cat.into();
                }
            }

            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if !self.drivers_search.is_empty() && ui.small_button("✕").clicked() {
                    self.drivers_search.clear();
                }
                let drv_hint = self.tr(
                    "🔍 Caută driver sau VEN_xxxx...",
                    "🔍 Search driver or VEN_xxxx...",
                );
                ui.add(
                    egui::TextEdit::singleline(&mut self.drivers_search)
                        .text_color(pal.text_primary)
                        .hint_text(drv_hint)
                        .desired_width(220.0)
                        .margin(Margin::symmetric(10.0, 5.0)),
                );
            });
        });

        ui.add_space(8.0);

        let q = self.drivers_search.trim().to_lowercase();
        let filtered: Vec<DriverItem> = self
            .drivers
            .iter()
            .filter(|d| !self.drivers_problems_only || d.has_issue())
            .filter(|d| {
                self.drivers_problems_only
                    || self.drivers_cat_filter == "ALL"
                    || d.category == self.drivers_cat_filter
            })
            .filter(|d| {
                if q.is_empty() {
                    true
                } else {
                    d.name.to_lowercase().contains(&q)
                        || d.primary_hwid.to_lowercase().contains(&q)
                        || d.manufacturer.to_lowercase().contains(&q)
                        || d.decoded_hwid_name
                            .as_deref()
                            .map(|s| s.to_lowercase().contains(&q))
                            .unwrap_or(false)
                }
            })
            .cloned()
            .collect();

        if filtered.is_empty() {
            render_empty_card(
                ui,
                pal,
                self.tr(
                    "Niciun dispozitiv nu corespunde filtrului selectat.",
                    "No hardware devices match the selected filter.",
                ),
            );
            return;
        }

        ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                for (i, d) in filtered.iter().enumerate() {
                    let card_id = ui.make_persistent_id(("drv_card", i, &d.primary_hwid));
                    let border = if d.problem_code == 28 {
                        pal.red_err
                    } else if d.has_issue() {
                        pal.amber_warn
                    } else {
                        pal.border_subtle
                    };

                    animated_card_frame(ui, ctx, pal, card_id, border, |ui| {
                        ui.horizontal(|ui| {
                            ui.vertical(|ui| {
                                ui.spacing_mut().item_spacing.y = 4.0;

                                ui.horizontal_wrapped(|ui| {
                                    ui.label(
                                        RichText::new(&d.name)
                                            .size(14.0)
                                            .strong()
                                            .color(pal.text_primary),
                                    );
                                    draw_badge(ui, &d.category, pal.bg_subtle, pal.text_secondary);

                                    let (sbg, sfg) = if d.problem_code == 28 {
                                        (pal.red_dim, pal.red_err)
                                    } else if d.has_issue() {
                                        (pal.amber_dim, pal.amber_warn)
                                    } else {
                                        (pal.green_dim, pal.green_ok)
                                    };
                                    draw_badge(ui, &d.status_text(self.cfg.lang), sbg, sfg);
                                });

                                if let Some(decoded) = &d.decoded_hwid_name {
                                    ui.horizontal(|ui| {
                                        ui.label(
                                            RichText::new(self.tr(
                                                "Cip identificat (HWID):",
                                                "Identified chip (HWID):",
                                            ))
                                            .size(12.0)
                                            .color(pal.text_muted),
                                        );
                                        ui.label(
                                            RichText::new(decoded)
                                                .size(12.5)
                                                .strong()
                                                .color(pal.accent_hover),
                                        );
                                    });
                                }

                                if !d.primary_hwid.is_empty() {
                                    ui.horizontal(|ui| {
                                        ui.label(
                                            RichText::new(&d.primary_hwid)
                                                .monospace()
                                                .size(11.5)
                                                .color(pal.text_secondary),
                                        );
                                        let cid = format!("hwid_{i}_{}", d.primary_hwid);
                                        let copied = self.is_just_copied(ctx, &cid);
                                        let copy_lbl = if copied { "✓ Copiat" } else { "Copy ID" };
                                        if ui
                                            .add(
                                                egui::Button::new(
                                                    RichText::new(copy_lbl).size(11.0).color(
                                                        if copied {
                                                            pal.green_ok
                                                        } else {
                                                            pal.text_primary
                                                        },
                                                    ),
                                                )
                                                .fill(pal.bg_subtle)
                                                .rounding(Rounding::same(5.0))
                                                .min_size(Vec2::new(56.0, 20.0)),
                                            )
                                            .clicked()
                                        {
                                            self.mark_copied(ctx, &d.primary_hwid, &cid);
                                        }
                                    });
                                }
                            });

                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                ui.vertical(|ui| {
                                    ui.spacing_mut().item_spacing.y = 3.0;
                                    if !d.driver_version.is_empty() {
                                        ui.label(
                                            RichText::new(format!("v{}", d.driver_version))
                                                .size(12.5)
                                                .strong()
                                                .color(pal.text_primary),
                                        );
                                    } else {
                                        ui.label(
                                            RichText::new(self.tr("Fără driver", "No driver"))
                                                .size(12.5)
                                                .color(pal.red_err),
                                        );
                                    }
                                    let meta =
                                        match (d.manufacturer.is_empty(), d.driver_date.is_empty())
                                        {
                                            (false, false) => {
                                                format!("{} · {}", d.manufacturer, d.driver_date)
                                            }
                                            (false, true) => d.manufacturer.clone(),
                                            (true, false) => d.driver_date.clone(),
                                            _ => String::new(),
                                        };
                                    if !meta.is_empty() {
                                        ui.label(RichText::new(meta).size(11.5).color(pal.text_muted));
                                    }
                                });
                            });
                        });
                    });
                    ui.add_space(5.0);
                }
            });
    }

    // =========================================================================
    // PAGE 3: QUICK INSTALL
    // =========================================================================
    fn render_install_page(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, pal: &ThemePalette) {
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                ui.label(
                    RichText::new(self.tr("Instalare Rapidă", "Quick App Installer"))
                        .size(21.0)
                        .strong()
                        .color(pal.text_primary),
                );
                ui.label(
                    RichText::new(self.tr(
                        "1-click install prin winget sau direct din GitHub Releases, cu verificare de update-uri",
                        "One-click silent install via winget or direct GitHub Releases with update tracking",
                    ))
                    .size(12.5)
                    .color(pal.text_secondary),
                );
            });

            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if self.install_tab == InstallTab::Common && !self.selected_winget_batch.is_empty()
                {
                    let count = self.selected_winget_batch.len();
                    let btn = egui::Button::new(
                        RichText::new(format!(
                            "{} ({count})",
                            self.tr("⬇ Instalează selecția", "⬇ Install Selected")
                        ))
                        .size(13.0)
                        .strong()
                        .color(Color32::WHITE),
                    )
                    .fill(pal.accent)
                    .min_size(Vec2::new(165.0, 34.0));

                    if ui.add(btn).clicked() {
                        let common = build_common_catalog();
                        let batch: Vec<String> = self.selected_winget_batch.drain().collect();
                        for pkg_id in batch {
                            let name = common
                                .iter()
                                .find(|c| {
                                    matches!(&c.source, CatalogSource::Winget { package_id } if package_id == &pkg_id)
                                })
                                .map(|c| c.name.clone())
                                .unwrap_or_else(|| pkg_id.clone());
                            let key = format!("winget:{pkg_id}");
                            if self.busy_tasks.insert(key) {
                                let tx = self.tx.clone();
                                let ctx_c = ctx.clone();
                                std::thread::spawn(move || {
                                    run_winget_action(pkg_id, name, false, tx, ctx_c);
                                });
                            }
                        }
                    }
                }
            });
        });

        ui.add_space(12.0);

        ui.horizontal(|ui| {
            if pill_toggle(
                ui,
                self.tr("📦 Uzuale (winget)", "📦 Common Apps (winget)"),
                self.install_tab == InstallTab::Common,
                pal,
            ) {
                self.install_tab = InstallTab::Common;
            }
            if pill_toggle(
                ui,
                self.tr("⚡ Aplicațiile mele (Fallen)", "⚡ My Apps (Fallen)"),
                self.install_tab == InstallTab::Fallen,
                pal,
            ) {
                self.install_tab = InstallTab::Fallen;
            }
            if pill_toggle(
                ui,
                self.tr("🦀 GitHub Gems (+ Custom)", "🦀 GitHub Gems (+ Custom)"),
                self.install_tab == InstallTab::GithubGems,
                pal,
            ) {
                self.install_tab = InstallTab::GithubGems;
            }

            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if !self.install_search.is_empty() && ui.small_button("✕").clicked() {
                    self.install_search.clear();
                }
                let cat_hint = self.tr("🔍 Filtrează catalogul...", "🔍 Filter catalog...");
                ui.add(
                    egui::TextEdit::singleline(&mut self.install_search)
                        .text_color(pal.text_primary)
                        .hint_text(cat_hint)
                        .desired_width(210.0)
                        .margin(Margin::symmetric(10.0, 5.0)),
                );
            });
        });

        ui.add_space(10.0);

        if self.install_tab == InstallTab::GithubGems {
            Frame::none()
                .fill(pal.bg_card)
                .stroke(Stroke::new(1.0_f32, pal.border_subtle))
                .rounding(Rounding::same(8.0))
                .inner_margin(Margin::symmetric(12.0, 9.0))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(self.tr("+ Adaugă repo GitHub:", "+ Add GitHub Repo:"))
                                .size(12.5)
                                .strong()
                                .color(pal.accent_hover),
                        );
                        ui.add(
                            egui::TextEdit::singleline(&mut self.new_repo_url)
                                .text_color(pal.text_primary)
                                .hint_text("https://github.com/autor/proiect  sau  autor/proiect")
                                .desired_width(290.0)
                                .margin(Margin::symmetric(8.0, 5.0)),
                        );
                        let desc_hint =
                            self.tr("Descriere scurtă (opțional)", "Short note (optional)");
                        ui.add(
                            egui::TextEdit::singleline(&mut self.new_repo_desc)
                                .text_color(pal.text_primary)
                                .hint_text(desc_hint)
                                .desired_width(190.0)
                                .margin(Margin::symmetric(8.0, 5.0)),
                        );
                        let add_btn = egui::Button::new(
                            RichText::new(self.tr("Adaugă & Verifică", "Add & Check"))
                                .size(12.5)
                                .strong()
                                .color(Color32::WHITE),
                        )
                        .fill(pal.accent);
                        if ui.add(add_btn).clicked() {
                            if let Some(repo) = normalize_github_repo_input(&self.new_repo_url) {
                                let exists = self
                                    .cfg
                                    .custom_repos
                                    .iter()
                                    .any(|c| c.repo.eq_ignore_ascii_case(&repo));
                                if !exists {
                                    let short_name =
                                        repo.split('/').last().unwrap_or(&repo).to_string();
                                    self.cfg.custom_repos.push(CustomRepoConfig {
                                        repo: repo.clone(),
                                        name: short_name,
                                        desc: self.new_repo_desc.trim().to_string(),
                                    });
                                    self.cfg.save();
                                }
                                self.new_repo_url.clear();
                                self.new_repo_desc.clear();
                                self.trigger_single_github_check(&repo, ctx);
                            } else {
                                self.status_line = self
                                    .tr(
                                        "Introdu un link valid de forma github.com/autor/proiect.",
                                        "Please enter a valid github.com/owner/repo URL.",
                                    )
                                    .to_string();
                            }
                        }
                    });
                });
            ui.add_space(8.0);
        }

        let catalog: Vec<CatalogItem> = match self.install_tab {
            InstallTab::Common => build_common_catalog(),
            InstallTab::Fallen => build_fallen_catalog(),
            InstallTab::GithubGems => build_github_gems_catalog(&self.cfg.custom_repos),
        };

        let q = self.install_search.trim().to_lowercase();
        let filtered: Vec<CatalogItem> = catalog
            .into_iter()
            .filter(|c| {
                if q.is_empty() {
                    true
                } else {
                    c.name.to_lowercase().contains(&q)
                        || c.desc_ro.to_lowercase().contains(&q)
                        || c.desc_en.to_lowercase().contains(&q)
                        || c.key.to_lowercase().contains(&q)
                }
            })
            .collect();

        ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                let mut current_cat = String::new();
                for item in &filtered {
                    let cat = match self.cfg.lang {
                        Lang::Ro => &item.category_ro,
                        Lang::En => &item.category_en,
                    };
                    if *cat != current_cat {
                        if !current_cat.is_empty() {
                            ui.add_space(8.0);
                        }
                        current_cat = cat.clone();
                        ui.label(
                            RichText::new(current_cat.to_uppercase())
                                .size(11.5)
                                .strong()
                                .color(pal.accent_hover),
                        );
                        ui.add_space(4.0);
                    }

                    self.render_catalog_card(ui, ctx, pal, item);
                    ui.add_space(4.0);
                }
            });
    }

    fn render_catalog_card(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &egui::Context,
        pal: &ThemePalette,
        item: &CatalogItem,
    ) {
        let card_id = ui.make_persistent_id(("cat_card", &item.key));
        let desc = match self.cfg.lang {
            Lang::Ro => &item.desc_ro,
            Lang::En => &item.desc_en,
        };

        let k_low = item.key.to_lowercase();
        let active_info = self.active_tasks.get(&k_low).cloned();
        let session_res = self.session_results.get(&k_low).cloned();
        let card_border = if active_info.is_some() {
            pal.accent_hover
        } else {
            pal.border_subtle
        };

        animated_card_frame(ui, ctx, pal, card_id, card_border, |ui| {
            ui.horizontal(|ui| match &item.source {
                CatalogSource::Winget { package_id } => {
                    let installed_ver = is_winget_catalog_installed(
                        package_id,
                        &item.name,
                        &self.winget_installed_ids,
                        &self.registry_apps,
                    );
                    let installed = installed_ver.is_some();
                    let is_busy = active_info.is_some()
                        || self
                            .busy_tasks
                            .iter()
                            .any(|b| b.eq_ignore_ascii_case(&item.key));

                    if !installed && !is_busy {
                        let mut checked = self.selected_winget_batch.contains(package_id);
                        if ui.checkbox(&mut checked, "").changed() {
                            if checked {
                                self.selected_winget_batch.insert(package_id.clone());
                            } else {
                                self.selected_winget_batch.remove(package_id);
                            }
                        }
                    }

                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 2.0;
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new(&item.name)
                                    .size(14.0)
                                    .strong()
                                    .color(pal.text_primary),
                            );
                            ui.label(RichText::new(package_id).size(11.0).color(pal.text_muted));
                            if let Some((ok, _)) = &session_res {
                                if !*ok {
                                    draw_badge(
                                        ui,
                                        self.tr("⚠ Eroare (vezi Jurnal)", "⚠ Failed (see Log)"),
                                        pal.red_dim,
                                        pal.red_err,
                                    );
                                }
                            }
                        });
                        ui.label(RichText::new(desc).size(12.0).color(pal.text_secondary));
                    });

                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if let Some(ver) = installed_ver.filter(|_| !is_busy) {
                            let badge_txt = if ver.is_empty() {
                                self.tr("✓ Instalat", "✓ Installed").to_string()
                            } else {
                                format!("{} ({ver})", self.tr("✓ Instalat", "✓ Installed"))
                            };
                            draw_badge(ui, &badge_txt, pal.green_dim, pal.green_ok);
                        } else {
                            let elapsed = active_info
                                .as_ref()
                                .map(|a| a.started_at.elapsed().as_secs())
                                .unwrap_or(0);
                            let lbl = if is_busy {
                                format!("⟳ {} ({elapsed}s)", self.tr("În lucru", "Working"))
                            } else {
                                "Install".to_string()
                            };
                            let btn = egui::Button::new(
                                RichText::new(lbl)
                                    .size(12.5)
                                    .strong()
                                    .color(Color32::WHITE),
                            )
                            .fill(pal.accent)
                            .min_size(Vec2::new(88.0, 28.0));
                            if ui.add_enabled(!is_busy, btn).clicked() {
                                if self.busy_tasks.insert(item.key.clone()) {
                                    let pkg = package_id.clone();
                                    let name = item.name.clone();
                                    let tx = self.tx.clone();
                                    let ctx_c = ctx.clone();
                                    std::thread::spawn(move || {
                                        run_winget_action(pkg, name, false, tx, ctx_c);
                                    });
                                }
                            }
                        }
                    });
                }
                CatalogSource::GitHub {
                    repo,
                    local_folder_hint: _,
                    exe_hint: _,
                } => {
                    let local_info = self.local_github_cache.get(&repo.to_lowercase()).cloned();
                    let rel = self.github_releases.get(&repo.to_lowercase()).cloned();
                    let is_busy = self.busy_tasks.contains(&item.key);

                    let has_update = match (&local_info, &rel) {
                        (Some((lver, _, _)), Some(r)) => is_newer_version(lver, &r.tag_name),
                        _ => false,
                    };

                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 3.0;
                        ui.horizontal_wrapped(|ui| {
                            ui.label(
                                RichText::new(&item.name)
                                    .size(14.0)
                                    .strong()
                                    .color(pal.text_primary),
                            );
                            ui.label(RichText::new(repo).size(11.5).color(pal.text_muted));

                            if let Some((lver, _, _)) = &local_info {
                                draw_badge(
                                    ui,
                                    &format!("Local: {lver}"),
                                    pal.green_dim,
                                    pal.green_ok,
                                );
                            }
                            if let Some(r) = &rel {
                                let (bg, fg) = if has_update {
                                    (pal.amber_dim, pal.amber_warn)
                                } else {
                                    (pal.accent_dim, pal.accent_hover)
                                };
                                draw_badge(ui, &format!("Online: {}", r.tag_name), bg, fg);
                            }
                        });
                        ui.label(RichText::new(desc).size(12.0).color(pal.text_secondary));
                    });

                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if item.is_custom
                            && ui
                                .add(
                                    egui::Button::new(
                                        RichText::new("🗑").size(12.0).color(pal.text_primary),
                                    )
                                    .fill(pal.bg_subtle),
                                )
                                .on_hover_text(self.tr("Șterge din listă", "Remove custom repo"))
                                .clicked()
                        {
                            self.cfg
                                .custom_repos
                                .retain(|c| !c.repo.eq_ignore_ascii_case(repo));
                            self.cfg.save();
                        }

                        let is_reinstall = local_info.is_some() && !has_update;
                        let primary_lbl = if is_busy {
                            self.tr("Se descarcă...", "Downloading...")
                        } else if has_update {
                            "Update"
                        } else if is_reinstall {
                            self.tr("Reinstall", "Reinstall")
                        } else {
                            "Install"
                        };
                        let primary_fill = if is_reinstall {
                            pal.bg_subtle
                        } else {
                            pal.accent
                        };
                        let primary_fg = if is_reinstall {
                            pal.text_primary
                        } else {
                            Color32::WHITE
                        };
                        let btn = egui::Button::new(
                            RichText::new(primary_lbl)
                                .size(12.5)
                                .strong()
                                .color(primary_fg),
                        )
                        .fill(primary_fill)
                        .min_size(Vec2::new(82.0, 28.0));

                        if ui.add_enabled(!is_busy, btn).clicked() {
                            if self.busy_tasks.insert(item.key.clone()) {
                                let r = repo.clone();
                                let name = item.name.clone();
                                let rel_c = rel.clone();
                                let tx = self.tx.clone();
                                let ctx_c = ctx.clone();
                                std::thread::spawn(move || {
                                    run_github_install_or_update(r, name, rel_c, tx, ctx_c);
                                });
                            }
                        }

                        if let Some((_, loc_dir, exe_opt)) = &local_info {
                            if let Some(exe_p) = exe_opt {
                                if Path::new(exe_p).exists()
                                    && ui
                                        .add(
                                            egui::Button::new(
                                                RichText::new("▶").size(11.5).color(pal.green_ok),
                                            )
                                            .fill(pal.bg_subtle),
                                        )
                                        .on_hover_text(format!("Pornește {exe_p}"))
                                        .clicked()
                                {
                                    let _ = Command::new(exe_p).spawn();
                                }
                            }
                            if let Some(dir_p) = loc_dir {
                                if Path::new(dir_p).exists()
                                    && ui
                                        .add(
                                            egui::Button::new(
                                                RichText::new("📂").color(pal.text_primary),
                                            )
                                            .fill(pal.bg_subtle),
                                        )
                                        .on_hover_text(dir_p)
                                        .clicked()
                                {
                                    let _ = Command::new("explorer.exe").arg(dir_p).spawn();
                                }
                            }
                        }

                        if ui
                            .add(
                                egui::Button::new(
                                    RichText::new(self.tr("Alege .exe", "Link .exe"))
                                        .size(11.5)
                                        .color(pal.text_secondary),
                                )
                                .fill(pal.bg_subtle),
                            )
                            .on_hover_text(self.tr(
                                "Arată-i manual unde ai deja instalat .exe-ul pe disc pentru urmărire versiune",
                                "Point HUDI to an existing local .exe to track its updates",
                            ))
                            .clicked()
                        {
                            if let Some(picked) = rfd::FileDialog::new()
                                .add_filter("Executable", &["exe"])
                                .pick_file()
                            {
                                let ver = read_exe_file_version(&picked).unwrap_or_else(|| {
                                    rel.as_ref()
                                        .map(|r| normalize_ver(&r.tag_name))
                                        .unwrap_or_else(|| "1.0".into())
                                });
                                let dir = picked.parent().map(|p| p.to_string_lossy().to_string());
                                let exe_str = picked.to_string_lossy().to_string();
                                self.local_github_cache.insert(
                                    repo.to_lowercase(),
                                    (ver.clone(), dir.clone(), Some(exe_str.clone())),
                                );
                                self.cfg.tracked_github.insert(
                                    repo.to_lowercase(),
                                    TrackedGithubApp {
                                        repo: repo.clone(),
                                        installed_version: ver.clone(),
                                        exe_path: Some(exe_str),
                                        install_dir: dir,
                                    },
                                );
                                self.cfg.save();
                                self.status_line = format!(
                                    "✓ {} conectat la {} (v{})",
                                    item.name,
                                    picked.display(),
                                    ver
                                );
                            }
                        }

                        if ui
                            .add(
                                egui::Button::new(RichText::new("↻").color(pal.text_primary))
                                    .fill(pal.bg_subtle),
                            )
                            .on_hover_text(self.tr(
                                "Forțează verificarea acum pe GitHub",
                                "Force check latest GitHub release now",
                            ))
                            .clicked()
                        {
                            self.trigger_single_github_check(repo, ctx);
                        }

                        if ui
                            .add(
                                egui::Button::new(
                                    RichText::new("GitHub ↗")
                                        .size(11.5)
                                        .color(pal.text_secondary),
                                )
                                .fill(pal.bg_subtle),
                            )
                            .clicked()
                        {
                            let url = format!("https://github.com/{repo}");
                            let _ = Command::new("cmd.exe")
                                .args(["/C", "start", "", &url])
                                .creation_flags(CREATE_NO_WINDOW)
                                .spawn();
                        }
                    });
                }
            });

            if let Some(act) = &active_info {
                ui.add_space(6.0);
                render_inline_task_bar(ui, ctx, pal, act);
            }
        });
    }

    fn render_activity_drawer(&mut self, ctx: &egui::Context, pal: &ThemePalette) {
        let mut dismiss_finished = false;
        let first_active = self.active_tasks.values().next().cloned();
        let active_count = self.active_tasks.len();
        let finished_snapshot = self.last_finished.clone();

        egui::TopBottomPanel::bottom("hudi_activity_drawer")
            .resizable(false)
            .frame(
                Frame::none()
                    .fill(pal.bg_card_hover)
                    .inner_margin(Margin::symmetric(16.0, 10.0))
                    .stroke(Stroke::new(
                        1.0_f32,
                        if first_active.is_some() {
                            pal.accent_hover
                        } else if let Some(fin) = &finished_snapshot {
                            if fin.success { pal.green_ok } else { pal.amber_warn }
                        } else {
                            pal.border_hover
                        },
                    )),
            )
            .show(ctx, |ui| {
                if let Some(act) = &first_active {
                    let secs = act.started_at.elapsed().as_secs();
                    ui.horizontal(|ui| {
                        ui.spinner();
                        let title = if !self.pending_queue.is_empty() {
                            format!("{} (+{} în coadă)", act.app_name, self.pending_queue.len())
                        } else if active_count > 1 {
                            format!("{} (+{} în coadă)", act.app_name, active_count - 1)
                        } else {
                            act.app_name.clone()
                        };
                        ui.label(
                            RichText::new(title)
                                .size(13.5)
                                .strong()
                                .color(pal.text_primary),
                        );
                        ui.label(RichText::new("—").color(pal.text_muted));
                        ui.label(
                            RichText::new(&act.stage)
                                .size(12.5)
                                .color(pal.accent_hover),
                        );

                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if ui
                                .add(
                                    egui::Button::new(
                                        RichText::new(self.tr("📜 Deschide Jurnal →", "📜 Open Console →"))
                                            .size(11.5)
                                            .strong()
                                            .color(pal.text_primary),
                                    )
                                    .fill(pal.bg_subtle),
                                )
                                .clicked()
                            {
                                self.page = Page::Journal;
                            }

                            draw_badge(
                                ui,
                                &format!("⏱ {:02}:{:02}", secs / 60, secs % 60),
                                pal.accent_dim,
                                pal.accent_hover,
                            );
                        });
                    });

                    ui.add_space(5.0);
                    draw_task_progress_bar(ui, ctx, pal, act.progress);
                    ctx.request_repaint_after(std::time::Duration::from_millis(120));
                } else if let Some(fin) = &finished_snapshot {
                    ui.horizontal(|ui| {
                        let col = if fin.success { pal.green_ok } else { pal.amber_warn };
                        ui.label(RichText::new(&fin.message).size(13.0).strong().color(col));
                        draw_badge(
                            ui,
                            &format!("{}s", fin.elapsed_secs),
                            pal.bg_subtle,
                            pal.text_secondary,
                        );

                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if ui
                                .add(
                                    egui::Button::new(
                                        RichText::new("✕").size(12.0).color(pal.text_primary),
                                    )
                                    .fill(pal.bg_subtle),
                                )
                                .clicked()
                            {
                                dismiss_finished = true;
                            }
                            if ui
                                .add(
                                    egui::Button::new(
                                        RichText::new(self.tr("📜 Deschide Jurnal →", "📜 Open Console →"))
                                            .size(11.5)
                                            .color(pal.text_primary),
                                    )
                                    .fill(pal.bg_subtle),
                                )
                                .clicked()
                            {
                                self.page = Page::Journal;
                            }
                        });
                    });
                }
            });

        if dismiss_finished {
            self.last_finished = None;
        }
    }

    // =========================================================================
    // PAGE 5: FULL-SIZE LIVE JOURNAL / CONSOLE TAB
    // =========================================================================
    fn render_journal_page(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, pal: &ThemePalette) {
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                ui.label(
                    RichText::new(self.tr("Jurnal & Consolă Live", "Live Activity & Console Log"))
                        .size(21.0)
                        .strong()
                        .color(pal.text_primary),
                );
                ui.label(
                    RichText::new(self.tr(
                        "Toate comenzile silent, progresul descărcărilor și răspunsurile winget / GitHub în timp real",
                        "Real-time silent command output, download stages, and winget / GitHub logs",
                    ))
                    .size(12.5)
                    .color(pal.text_secondary),
                );
            });

            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui
                    .add_enabled(
                        !self.task_logs.is_empty(),
                        egui::Button::new(
                            RichText::new(self.tr("🗑 Curăță", "🗑 Clear"))
                                .size(12.5)
                                .color(pal.text_primary),
                        )
                        .fill(pal.bg_subtle)
                        .min_size(Vec2::new(90.0, 32.0)),
                    )
                    .clicked()
                {
                    self.task_logs.clear();
                    self.last_finished = None;
                }

                let copied = self.is_just_copied(ctx, "journal_copy");
                let cp_lbl = if copied {
                    self.tr("✓ Copiat!", "✓ Copied!")
                } else {
                    self.tr("📋 Copiază Jurnal", "📋 Copy Log")
                };
                if ui
                    .add_enabled(
                        !self.task_logs.is_empty(),
                        egui::Button::new(
                            RichText::new(cp_lbl)
                                .size(12.5)
                                .strong()
                                .color(Color32::WHITE),
                        )
                        .fill(if copied { pal.green_ok } else { pal.accent })
                        .min_size(Vec2::new(135.0, 32.0)),
                    )
                    .clicked()
                {
                    let all = self.task_logs.join("\n");
                    self.mark_copied(ctx, &all, "journal_copy");
                }
            });
        });

        ui.add_space(12.0);

        // Active operations cards at top of Journal
        if !self.active_tasks.is_empty() {
            let active_list: Vec<ActiveTaskUi> = self.active_tasks.values().cloned().collect();
            for act in &active_list {
                let secs = act.started_at.elapsed().as_secs();
                Frame::none()
                    .fill(pal.bg_card_hover)
                    .stroke(Stroke::new(1.0_f32, pal.accent_hover))
                    .rounding(Rounding::same(9.0))
                    .inner_margin(Margin::symmetric(14.0, 11.0))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal(|ui| {
                            ui.spinner();
                            ui.label(
                                RichText::new(&act.app_name)
                                    .size(14.0)
                                    .strong()
                                    .color(pal.text_primary),
                            );
                            ui.label(RichText::new("—").color(pal.text_muted));
                            ui.label(
                                RichText::new(&act.stage)
                                    .size(13.0)
                                    .color(pal.accent_hover),
                            );
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                draw_badge(
                                    ui,
                                    &format!("⏱ {:02}:{:02}", secs / 60, secs % 60),
                                    pal.accent_dim,
                                    pal.accent_hover,
                                );
                            });
                        });
                        ui.add_space(6.0);
                        draw_task_progress_bar(ui, ctx, pal, act.progress);
                    });
                ui.add_space(6.0);
            }
            ctx.request_repaint_after(std::time::Duration::from_millis(120));
        }

        // Spacious full-height terminal view
        Frame::none()
            .fill(pal.bg_input)
            .stroke(Stroke::new(1.0_f32, pal.border_subtle))
            .rounding(Rounding::same(10.0))
            .inner_margin(Margin::symmetric(16.0, 14.0))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.set_min_height(ui.available_height());
                ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .stick_to_bottom(true)
                    .show(ui, |ui| {
                        if self.task_logs.is_empty() {
                            ui.label(
                                RichText::new(self.tr(
                                    "Jurnalul este gol. Pornește o scanare sau un install/update pentru a vedea activitatea live.",
                                    "Console log is empty. Trigger a scan or an install/update to watch live output.",
                                ))
                                .monospace()
                                .size(12.5)
                                .color(pal.text_muted),
                            );
                        } else {
                            for line in &self.task_logs {
                                let trimmed = line.trim_start();
                                let col = if trimmed.starts_with('✓') {
                                    pal.green_ok
                                } else if trimmed.starts_with('✗') {
                                    pal.red_err
                                } else if trimmed.starts_with('▶') {
                                    pal.accent_hover
                                } else if trimmed.contains("$ ") {
                                    pal.amber_warn
                                } else if trimmed.starts_with('ℹ') {
                                    pal.text_muted
                                } else {
                                    pal.text_primary
                                };
                                ui.label(RichText::new(line).monospace().size(12.5).color(col));
                            }
                        }
                    });
            });
    }

    // =========================================================================
    // PAGE 4: PC SPECS DASHBOARD
    // =========================================================================
    fn render_specs_page(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, pal: &ThemePalette) {
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                ui.label(
                    RichText::new(self.tr("Specificații Calculator", "System Specifications"))
                        .size(21.0)
                        .strong()
                        .color(pal.text_primary),
                );
                ui.label(
                    RichText::new(self.tr(
                        "Detalii hardware complete (SMBIOS, Registru, DXGI / Display & S.M.A.R.T.)",
                        "Complete hardware overview (SMBIOS, Registry, Display & S.M.A.R.T.)",
                    ))
                    .size(12.5)
                    .color(pal.text_secondary),
                );
            });

            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui
                    .add_enabled(
                        !self.scanning_specs,
                        egui::Button::new(
                            RichText::new("↻ Refresh").size(12.5).color(pal.text_primary),
                        )
                        .fill(pal.bg_subtle),
                    )
                    .clicked()
                {
                    self.trigger_specs_scan(ctx);
                }

                if let Some(s) = &self.specs {
                    let copied = self.is_just_copied(ctx, "specs_copy");
                    let lbl = if copied {
                        self.tr("✓ Copiat în Clipboard!", "✓ Copied to Clipboard!")
                    } else {
                        self.tr("📋 Copiază Specs", "📋 Copy Specs")
                    };
                    let summary = s.to_clipboard_summary();
                    if ui
                        .add(
                            egui::Button::new(
                                RichText::new(lbl)
                                    .size(12.5)
                                    .strong()
                                    .color(Color32::WHITE),
                            )
                            .fill(if copied { pal.green_ok } else { pal.accent })
                            .min_size(Vec2::new(145.0, 32.0)),
                        )
                        .clicked()
                    {
                        self.mark_copied(ctx, &summary, "specs_copy");
                    }
                }
            });
        });

        ui.add_space(12.0);

        let Some(s) = &self.specs else {
            render_empty_card(
                ui,
                pal,
                self.tr(
                    "Se citesc informațiile hardware (CPU, RAM, GPU, SSD)...",
                    "Reading hardware specifications...",
                ),
            );
            return;
        };

        ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.columns(2, |cols| {
                    spec_section_card(
                        &mut cols[0],
                        pal,
                        self.tr("PROCESOR (CPU)", "PROCESSOR (CPU)"),
                        |ui| {
                            ui.label(
                                RichText::new(&s.cpu_name)
                                    .size(15.0)
                                    .strong()
                                    .color(pal.text_primary),
                            );
                            ui.add_space(4.0);
                            spec_kv(
                                ui,
                                pal,
                                self.tr("Nuclee / Thread-uri", "Cores / Threads"),
                                &format!(
                                    "{} {} · {} {}",
                                    s.cpu_cores,
                                    self.tr("fizice", "physical"),
                                    s.cpu_threads,
                                    self.tr("logice", "logical")
                                ),
                            );
                            if s.cpu_base_mhz > 0 {
                                spec_kv(
                                    ui,
                                    pal,
                                    self.tr("Frecvență raportată", "Reported Clock"),
                                    &format!("{} MHz", s.cpu_base_mhz),
                                );
                            }
                            spec_kv(
                                ui,
                                pal,
                                self.tr("Încărcare curentă", "Current Load"),
                                &format!("{:.1}%", s.cpu_usage_pct),
                            );
                            draw_usage_bar(ui, pal, s.cpu_usage_pct / 100.0, pal.accent);
                        },
                    );

                    cols[0].add_space(10.0);

                    spec_section_card(
                        &mut cols[0],
                        pal,
                        self.tr("PLACĂ DE BAZĂ & BIOS", "MOTHERBOARD & BIOS"),
                        |ui| {
                            let board_title = format!("{} {}", s.board_vendor, s.board_product)
                                .trim()
                                .to_string();
                            ui.label(
                                RichText::new(if board_title.is_empty() {
                                    "-".into()
                                } else {
                                    board_title
                                })
                                .size(14.5)
                                .strong()
                                .color(pal.text_primary),
                            );
                            ui.add_space(4.0);
                            spec_kv(ui, pal, "BIOS Vendor", &s.bios_vendor);
                            spec_kv(
                                ui,
                                pal,
                                self.tr("Versiune BIOS", "BIOS Version"),
                                &s.bios_version,
                            );
                            spec_kv(ui, pal, self.tr("Data BIOS", "BIOS Date"), &s.bios_date);
                        },
                    );

                    cols[0].add_space(10.0);

                    spec_section_card(
                        &mut cols[0],
                        pal,
                        self.tr(
                            "PLATFORMĂ & SECURITATE (WIN 11 / ANTI-CHEAT)",
                            "PLATFORM & SECURITY (WIN 11 / ANTI-CHEAT)",
                        ),
                        |ui| {
                            ui.horizontal_wrapped(|ui| {
                                ui.spacing_mut().item_spacing = Vec2::new(6.0, 6.0);

                                if !s.bios_mode.is_empty() {
                                    let is_uefi = s.bios_mode.eq_ignore_ascii_case("UEFI");
                                    draw_badge(
                                        ui,
                                        &format!("BIOS: {}", s.bios_mode),
                                        if is_uefi { pal.green_dim } else { pal.amber_dim },
                                        if is_uefi { pal.green_ok } else { pal.amber_warn },
                                    );
                                }

                                if let Some(sb) = s.secure_boot {
                                    draw_badge(
                                        ui,
                                        if sb { "Secure Boot: ON" } else { "Secure Boot: OFF" },
                                        if sb { pal.green_dim } else { pal.amber_dim },
                                        if sb { pal.green_ok } else { pal.amber_warn },
                                    );
                                }

                                if let Some(tpm) = s.tpm_ready {
                                    let lbl = if !s.tpm_version.is_empty() {
                                        format!("TPM {}", s.tpm_version)
                                    } else if tpm {
                                        "TPM: ON".to_string()
                                    } else {
                                        "TPM: OFF".to_string()
                                    };
                                    draw_badge(
                                        ui,
                                        &lbl,
                                        if tpm { pal.green_dim } else { pal.amber_dim },
                                        if tpm { pal.green_ok } else { pal.amber_warn },
                                    );
                                }

                                if let Some(virt) = s.virtualization_on {
                                    draw_badge(
                                        ui,
                                        if virt {
                                            self.tr("Virtualizare: ON", "Virtualization: ON")
                                        } else {
                                            self.tr("Virtualizare: OFF", "Virtualization: OFF")
                                        },
                                        if virt { pal.green_dim } else { pal.bg_subtle },
                                        if virt { pal.green_ok } else { pal.text_secondary },
                                    );
                                }

                                if let Some(hvci) = s.hvci_on {
                                    draw_badge(
                                        ui,
                                        if hvci {
                                            "Core Isolation (HVCI): ON"
                                        } else {
                                            "Core Isolation (HVCI): OFF"
                                        },
                                        if hvci { pal.green_dim } else { pal.bg_subtle },
                                        if hvci { pal.green_ok } else { pal.text_secondary },
                                    );
                                }

                                if let Some(bl) = s.bitlocker_c_on {
                                    draw_badge(
                                        ui,
                                        if bl { "BitLocker C:: ON" } else { "BitLocker C:: OFF" },
                                        if bl { pal.green_dim } else { pal.bg_subtle },
                                        if bl { pal.green_ok } else { pal.text_secondary },
                                    );
                                }

                                if let Some(hags) = s.hags_on {
                                    draw_badge(
                                        ui,
                                        if hags { "HAGS: ON" } else { "HAGS: OFF" },
                                        if hags { pal.accent_dim } else { pal.bg_subtle },
                                        if hags { pal.accent_hover } else { pal.text_secondary },
                                    );
                                }
                            });
                        },
                    );

                    cols[0].add_space(10.0);

                    spec_section_card(
                        &mut cols[0],
                        pal,
                        self.tr("SISTEM & PORNIRE", "SYSTEM & BOOT"),
                        |ui| {
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new(&s.os_name)
                                        .size(14.5)
                                        .strong()
                                        .color(pal.text_primary),
                                );
                                if s.pending_reboot {
                                    draw_badge(
                                        ui,
                                        self.tr("⚠ Repornire necesară", "⚠ Pending Reboot"),
                                        pal.amber_dim,
                                        pal.amber_warn,
                                    );
                                }
                            });
                            ui.add_space(4.0);
                            spec_kv(ui, pal, "Build", &s.os_build);
                            spec_kv(
                                ui,
                                pal,
                                self.tr("Nume PC", "Computer Name"),
                                &s.computer_name,
                            );
                            if !s.os_install_date.is_empty() {
                                let installed_val = if !s.os_age_str.is_empty() {
                                    format!("{} ({})", s.os_install_date, s.os_age_str)
                                } else {
                                    s.os_install_date.clone()
                                };
                                spec_kv(
                                    ui,
                                    pal,
                                    self.tr("Data instalării OS", "OS Install Date"),
                                    &installed_val,
                                );
                            }
                            if !s.last_boot_str.is_empty() {
                                spec_kv(
                                    ui,
                                    pal,
                                    self.tr("Ultimul restart", "Last Restart"),
                                    &s.last_boot_str,
                                );
                            }
                            spec_kv(ui, pal, "Uptime", &s.uptime);
                            if let Some(fs) = s.fast_startup_on {
                                spec_kv(
                                    ui,
                                    pal,
                                    "Fast Startup",
                                    if fs {
                                        self.tr("Activ (ON)", "Enabled (ON)")
                                    } else {
                                        self.tr("Dezactivat (OFF)", "Disabled (OFF)")
                                    },
                                );
                            }
                            if !s.power_plan.is_empty() {
                                spec_kv(
                                    ui,
                                    pal,
                                    self.tr("Plan de energie", "Power Plan"),
                                    &s.power_plan,
                                );
                            }
                            if let Some(act) = s.windows_activated {
                                spec_kv(
                                    ui,
                                    pal,
                                    self.tr("Activare Windows", "Windows Activation"),
                                    if act {
                                        self.tr("Activat (Licențiat)", "Activated (Licensed)")
                                    } else {
                                        self.tr("Neactivat", "Not Activated")
                                    },
                                );
                            }
                        },
                    );

                    spec_section_card(
                        &mut cols[1],
                        pal,
                        self.tr("MEMORIE RAM", "MEMORY (RAM)"),
                        |ui| {
                            let header = if !s.ram_type.is_empty() && s.ram_speed_mhz > 0 {
                                format!(
                                    "{:.1} GB {} @ {} MHz",
                                    s.ram_total_gb, s.ram_type, s.ram_speed_mhz
                                )
                            } else if s.ram_speed_mhz > 0 {
                                format!("{:.1} GB @ {} MHz", s.ram_total_gb, s.ram_speed_mhz)
                            } else {
                                format!("{:.1} GB RAM", s.ram_total_gb)
                            };
                            ui.label(
                                RichText::new(header)
                                    .size(15.0)
                                    .strong()
                                    .color(pal.text_primary),
                            );
                            ui.add_space(4.0);
                            spec_kv(
                                ui,
                                pal,
                                self.tr("Utilizare acum", "In Use"),
                                &format!(
                                    "{:.1} GB / {:.1} GB ({:.0}%)",
                                    s.ram_used_gb,
                                    s.ram_total_gb,
                                    (s.ram_used_gb / s.ram_total_gb.max(0.1)) * 100.0
                                ),
                            );
                            if s.ram_slots_total > 0 {
                                spec_kv(
                                    ui,
                                    pal,
                                    self.tr("Sloturi pe placă", "DIMM Slots"),
                                    &format!(
                                        "{} {} {} {}",
                                        s.ram_slots_used,
                                        self.tr("din", "of"),
                                        s.ram_slots_total,
                                        self.tr("ocupate", "populated")
                                    ),
                                );
                            }
                            draw_usage_bar(
                                ui,
                                pal,
                                (s.ram_used_gb / s.ram_total_gb.max(0.1)) as f32,
                                pal.green_ok,
                            );

                            if !s.ram_sticks.is_empty() {
                                ui.add_space(6.0);
                                for (idx, st) in s.ram_sticks.iter().enumerate() {
                                    let detail = format!(
                                        "Slot #{}: {:.0} GB · {} MHz · {} {}",
                                        idx + 1,
                                        st.capacity_gb,
                                        st.speed_mhz,
                                        st.manufacturer,
                                        st.part_number
                                    );
                                    ui.label(
                                        RichText::new(detail.trim())
                                            .size(11.5)
                                            .color(pal.text_muted),
                                    );
                                }
                            }
                        },
                    );

                    cols[1].add_space(10.0);

                    spec_section_card(
                        &mut cols[1],
                        pal,
                        self.tr("VIDEO (GPU) & MONITOARE", "GRAPHICS & DISPLAYS"),
                        |ui| {
                            for g in &s.gpus {
                                ui.label(
                                    RichText::new(&g.name)
                                        .size(14.5)
                                        .strong()
                                        .color(pal.text_primary),
                                );
                                let vram_txt = if g.vram_gb > 0.1 {
                                    format!("{:.1} GB VRAM · Driver {}", g.vram_gb, g.driver_version)
                                } else {
                                    format!("Driver {}", g.driver_version)
                                };
                                ui.label(
                                    RichText::new(vram_txt).size(12.0).color(pal.text_secondary),
                                );
                                ui.add_space(4.0);
                            }
                            if !s.monitors.is_empty() {
                                ui.separator();
                                for m in &s.monitors {
                                    spec_kv(
                                        ui,
                                        pal,
                                        &m.name,
                                        &format!("{}×{} @ {} Hz", m.width, m.height, m.refresh_hz),
                                    );
                                }
                            }
                        },
                    );

                    cols[1].add_space(10.0);

                    spec_section_card(
                        &mut cols[1],
                        pal,
                        self.tr("STOCARE & SĂNĂTATE S.M.A.R.T.", "STORAGE & S.M.A.R.T."),
                        |ui| {
                            for d in &s.physical_disks {
                                ui.horizontal_wrapped(|ui| {
                                    ui.label(
                                        RichText::new(format!(
                                            "{} ({:.0} GB)",
                                            d.model, d.size_gb
                                        ))
                                        .size(13.0)
                                        .strong()
                                        .color(pal.text_primary),
                                    );
                                    draw_badge(ui, &d.media_type, pal.bg_subtle, pal.text_secondary);
                                    let ok = d.health.eq_ignore_ascii_case("Healthy");
                                    draw_badge(
                                        ui,
                                        &d.health,
                                        if ok { pal.green_dim } else { pal.amber_dim },
                                        if ok { pal.green_ok } else { pal.amber_warn },
                                    );
                                });

                                if d.temp_c.is_some()
                                    || d.wear_pct.is_some()
                                    || d.power_on_hours.is_some()
                                {
                                    ui.horizontal_wrapped(|ui| {
                                        ui.spacing_mut().item_spacing = Vec2::new(6.0, 4.0);
                                        if let Some(t) = d.temp_c {
                                            let (bg, fg) = if t >= 65 {
                                                (pal.red_dim, pal.red_err)
                                            } else if t >= 52 {
                                                (pal.amber_dim, pal.amber_warn)
                                            } else {
                                                (pal.green_dim, pal.green_ok)
                                            };
                                            draw_badge(ui, &format!("🌡 {}°C", t), bg, fg);
                                        }
                                        if let Some(w) = d.wear_pct {
                                            let life = 100u32.saturating_sub(w);
                                            let (bg, fg) = if life <= 20 {
                                                (pal.red_dim, pal.red_err)
                                            } else if life <= 50 {
                                                (pal.amber_dim, pal.amber_warn)
                                            } else {
                                                (pal.green_dim, pal.green_ok)
                                            };
                                            draw_badge(
                                                ui,
                                                &format!(
                                                    "{}% {}",
                                                    life,
                                                    self.tr("viață", "life")
                                                ),
                                                bg,
                                                fg,
                                            );
                                        }
                                        if let Some(hrs) = d.power_on_hours {
                                            draw_badge(
                                                ui,
                                                &format!("⏱ {} h", hrs),
                                                pal.bg_subtle,
                                                pal.text_secondary,
                                            );
                                        }
                                    });
                                    ui.add_space(4.0);
                                }
                            }

                            if !s.volumes.is_empty() {
                                ui.add_space(6.0);
                                ui.separator();
                                for v in &s.volumes {
                                    let used = (v.total_gb - v.free_gb).max(0.0);
                                    let ratio = (used / v.total_gb.max(0.1)) as f32;
                                    ui.horizontal(|ui| {
                                        let title = if v.label.is_empty() {
                                            format!("{} ({})", v.mount, v.fs)
                                        } else {
                                            format!("{} {} ({})", v.mount, v.label, v.fs)
                                        };
                                        ui.label(
                                            RichText::new(title)
                                                .size(12.5)
                                                .strong()
                                                .color(pal.text_primary),
                                        );
                                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                            ui.label(
                                                RichText::new(format!(
                                                    "{:.0} GB liberi din {:.0} GB",
                                                    v.free_gb, v.total_gb
                                                ))
                                                .size(11.5)
                                                .color(pal.text_secondary),
                                            );
                                        });
                                    });
                                    let bar_col = if ratio > 0.90 {
                                        pal.red_err
                                    } else if ratio > 0.78 {
                                        pal.amber_warn
                                    } else {
                                        pal.accent
                                    };
                                    draw_usage_bar(ui, pal, ratio, bar_col);
                                    ui.add_space(4.0);
                                }
                            }
                        },
                    );

                    cols[1].add_space(10.0);

                    spec_section_card(
                        &mut cols[1],
                        pal,
                        self.tr("REȚEA", "NETWORK"),
                        |ui| {
                            if !s.net_adapter.is_empty() || !s.net_link_speed.is_empty() {
                                ui.horizontal_wrapped(|ui| {
                                    if !s.net_adapter.is_empty() {
                                        ui.label(
                                            RichText::new(&s.net_adapter)
                                                .size(14.0)
                                                .strong()
                                                .color(pal.text_primary),
                                        );
                                    }
                                    if !s.net_link_speed.is_empty() {
                                        draw_badge(
                                            ui,
                                            &s.net_link_speed,
                                            pal.accent_dim,
                                            pal.accent_hover,
                                        );
                                    }
                                });
                                ui.add_space(4.0);
                            }
                            if !s.local_ip.is_empty() {
                                spec_kv(ui, pal, "IPv4 Local", &s.local_ip);
                            }
                            if !s.gateway.is_empty() {
                                spec_kv(ui, pal, "Gateway", &s.gateway);
                            }
                            if !s.dns_servers.is_empty() {
                                spec_kv(ui, pal, "DNS", &s.dns_servers);
                            }
                            if !s.mac_address.is_empty() {
                                spec_kv(ui, pal, "MAC", &s.mac_address);
                            }
                        },
                    );

                    if let Some(b) = &s.battery {
                        cols[1].add_space(10.0);
                        spec_section_card(
                            &mut cols[1],
                            pal,
                            self.tr("BATERIE", "BATTERY"),
                            |ui| {
                                ui.horizontal(|ui| {
                                    ui.label(
                                        RichText::new(format!("{}%", b.charge_pct))
                                            .size(15.0)
                                            .strong()
                                            .color(pal.text_primary),
                                    );
                                    if !b.status.is_empty() {
                                        draw_badge(ui, &b.status, pal.bg_subtle, pal.text_secondary);
                                    }
                                });
                                ui.add_space(4.0);
                                let pct_ratio = (b.charge_pct as f32 / 100.0).clamp(0.0, 1.0);
                                let bar_col = if b.charge_pct <= 20 {
                                    pal.red_err
                                } else if b.charge_pct <= 45 {
                                    pal.amber_warn
                                } else {
                                    pal.green_ok
                                };
                                draw_usage_bar(ui, pal, pct_ratio, bar_col);
                                ui.add_space(4.0);
                                if let Some(h) = b.health_pct {
                                    spec_kv(
                                        ui,
                                        pal,
                                        self.tr("Sănătate baterie", "Battery Health"),
                                        &format!("{}%", h),
                                    );
                                }
                                if let Some(c) = b.cycles {
                                    spec_kv(
                                        ui,
                                        pal,
                                        self.tr("Cicluri încărcare", "Cycle Count"),
                                        &c.to_string(),
                                    );
                                }
                            },
                        );
                    }
                });
            });
    }
}

// =============================================================================
// THEME-AWARE UI HELPERS
// =============================================================================

fn animated_card_frame<R>(
    ui: &mut egui::Ui,
    ctx: &egui::Context,
    pal: &ThemePalette,
    id: Id,
    base_border: Color32,
    add_contents: impl FnOnce(&mut egui::Ui) -> R,
) -> egui::InnerResponse<R> {
    let was_hovered = ctx.data(|d| d.get_temp::<bool>(id)).unwrap_or(false);
    let t = ctx.animate_bool_with_time(id.with("anim"), was_hovered, 0.11);
    let bg = lerp_color(pal.bg_card, pal.bg_card_hover, t);
    let border = lerp_color(base_border, pal.border_hover, t * 0.75);

    let inner = Frame::none()
        .fill(bg)
        .stroke(Stroke::new(1.0_f32, border))
        .rounding(Rounding::same(9.0))
        .inner_margin(Margin::symmetric(14.0, 10.0))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            add_contents(ui)
        });

    let hovered_now = ui.rect_contains_pointer(inner.response.rect);
    ctx.data_mut(|d| d.insert_temp(id, hovered_now));
    if hovered_now != was_hovered {
        ctx.request_repaint();
    }
    inner
}

fn pill_toggle(ui: &mut egui::Ui, text: &str, active: bool, pal: &ThemePalette) -> bool {
    let id = ui.make_persistent_id(("pill", text));
    let t = ui.ctx().animate_bool_with_time(id, active, 0.11);
    let fill = lerp_color(pal.bg_subtle, pal.accent, t);
    let fg = lerp_color(pal.text_secondary, Color32::WHITE, t);
    let stroke_col = lerp_color(pal.border_subtle, pal.accent_hover, t);

    let btn = egui::Button::new(RichText::new(text).size(12.0).color(fg))
        .fill(fill)
        .stroke(Stroke::new(1.0_f32, stroke_col))
        .rounding(Rounding::same(14.0));
    let resp = ui.add(btn);
    if resp.hovered() {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    resp.clicked()
}

fn draw_badge(ui: &mut egui::Ui, text: &str, bg: Color32, fg: Color32) {
    Frame::none()
        .fill(bg)
        .rounding(Rounding::same(5.0))
        .inner_margin(Margin::symmetric(7.0, 2.0))
        .show(ui, |ui| {
            ui.label(RichText::new(text).size(11.0).strong().color(fg));
        });
}

fn render_empty_card(ui: &mut egui::Ui, pal: &ThemePalette, msg: &str) {
    Frame::none()
        .fill(pal.bg_card)
        .stroke(Stroke::new(1.0_f32, pal.border_subtle))
        .rounding(Rounding::same(9.0))
        .inner_margin(Margin::symmetric(18.0, 26.0))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.vertical_centered(|ui| {
                ui.label(RichText::new(msg).size(13.5).color(pal.text_secondary));
            });
        });
}

fn spec_section_card(
    ui: &mut egui::Ui,
    pal: &ThemePalette,
    title: &str,
    body: impl FnOnce(&mut egui::Ui),
) {
    Frame::none()
        .fill(pal.bg_card)
        .stroke(Stroke::new(1.0_f32, pal.border_subtle))
        .rounding(Rounding::same(10.0))
        .inner_margin(Margin::symmetric(15.0, 13.0))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(
                RichText::new(title)
                    .size(11.0)
                    .strong()
                    .color(pal.accent_hover),
            );
            ui.add_space(5.0);
            body(ui);
        });
}

fn spec_kv(ui: &mut egui::Ui, pal: &ThemePalette, key: &str, val: &str) {
    if val.trim().is_empty() {
        return;
    }
    ui.horizontal(|ui| {
        ui.label(RichText::new(format!("{key}:")).size(12.0).color(pal.text_muted));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.label(RichText::new(val).size(12.5).color(pal.text_primary));
        });
    });
}

fn draw_usage_bar(ui: &mut egui::Ui, pal: &ThemePalette, fraction: f32, fill_color: Color32) {
    let f = fraction.clamp(0.0, 1.0);
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 6.0), Sense::hover());
    ui.painter()
        .rect_filled(rect, Rounding::same(3.0), pal.bg_input);
    if f > 0.01 {
        let filled =
            egui::Rect::from_min_size(rect.min, Vec2::new(rect.width() * f, rect.height()));
        ui.painter()
            .rect_filled(filled, Rounding::same(3.0), fill_color);
    }
}

fn render_inline_task_bar(
    ui: &mut egui::Ui,
    ctx: &egui::Context,
    pal: &ThemePalette,
    act: &ActiveTaskUi,
) {
    let secs = act.started_at.elapsed().as_secs();
    ui.horizontal(|ui| {
        ui.label(
            RichText::new(&act.stage)
                .size(11.5)
                .strong()
                .color(pal.accent_hover),
        );
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.label(
                RichText::new(format!("⏱ {:02}:{:02}", secs / 60, secs % 60))
                    .monospace()
                    .size(11.5)
                    .color(pal.text_secondary),
            );
        });
    });
    draw_task_progress_bar(ui, ctx, pal, act.progress);
    ctx.request_repaint_after(std::time::Duration::from_millis(120));
}

fn draw_task_progress_bar(
    ui: &mut egui::Ui,
    ctx: &egui::Context,
    pal: &ThemePalette,
    progress: Option<f32>,
) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 7.0), Sense::hover());
    ui.painter()
        .rect_filled(rect, Rounding::same(3.5), pal.bg_input);

    match progress {
        Some(pct) => {
            let f = pct.clamp(0.02, 1.0);
            let filled =
                egui::Rect::from_min_size(rect.min, Vec2::new(rect.width() * f, rect.height()));
            ui.painter()
                .rect_filled(filled, Rounding::same(3.5), pal.accent_hover);
        }
        None => {
            // Smooth indeterminate traveling bar when waiting on background installer post-UAC
            let t = ui.input(|i| i.time) as f32;
            let seg_w = rect.width() * 0.30;
            let pos = ((t * 1.6).sin() * 0.5 + 0.5) * (rect.width() - seg_w);
            let seg = egui::Rect::from_min_size(
                egui::pos2(rect.left() + pos, rect.top()),
                Vec2::new(seg_w, rect.height()),
            );
            ui.painter()
                .rect_filled(seg, Rounding::same(3.5), pal.accent_hover);
            ctx.request_repaint();
        }
    }
}
