#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod apps;
mod catalog;
mod drivers;
mod hwid;
mod models;
mod specs;
mod theme;
mod ui;
mod updater;

use egui::{IconData, ViewportBuilder};
use std::sync::Arc;

pub static ICON_64_RGBA: &[u8] = include_bytes!("../assets/icon_64.rgba");

fn build_app_icon() -> Arc<IconData> {
    Arc::new(IconData {
        rgba: ICON_64_RGBA.to_vec(),
        width: 64,
        height: 64,
    })
}

fn main() -> eframe::Result<()> {
    updater::cleanup_old_exe();
    let args: Vec<String> = std::env::args().collect();
    if let Some(pos) = args.iter().position(|a| a == "--self-test") {
        let out_path = args
            .get(pos + 1)
            .cloned()
            .unwrap_or_else(|| "hudi-selftest.txt".to_string());
        let drvs = drivers::scan_drivers();
        let issues = drvs.iter().filter(|d| d.has_issue()).count();
        let decoded_count = drvs.iter().filter(|d| d.decoded_hwid_name.is_some()).count();
        let sp = specs::collect_specs();
        let cfg = models::AppConfig::load();
        let fallen = catalog::build_fallen_catalog();
        let mut report = String::new();
        report.push_str(&format!(
            "DRIVERS_TOTAL={} ISSUES={} DECODED_HWIDS={}\n",
            drvs.len(),
            issues,
            decoded_count
        ));
        for d in drvs.iter().take(4) {
            report.push_str(&format!(
                "  DRV: [{}] {} | v{} | HWID={} -> {:?}\n",
                d.category, d.name, d.driver_version, d.primary_hwid, d.decoded_hwid_name
            ));
        }
        report.push_str(&sp.to_clipboard_summary());
        let reg_apps = apps::scan_registry_apps();
        for f in &fallen {
            if let models::CatalogSource::GitHub {
                repo,
                local_folder_hint,
                exe_hint,
            } = &f.source
            {
                if let Some((ver, dir, _)) = apps::detect_local_github_app(
                    repo,
                    &f.name,
                    local_folder_hint.as_deref(),
                    exe_hint.as_deref(),
                    &cfg,
                    &reg_apps,
                ) {
                    report.push_str(&format!("FALLEN_LOCAL: {} v{} ({:?})\n", f.name, ver, dir));
                }
            }
        }
        let _ = std::fs::write(out_path, report);
        return Ok(());
    }

    let viewport = ViewportBuilder::default()
        .with_title("HUDI — Hardware · Update · Download · Install")
        .with_inner_size([1160.0, 750.0])
        .with_min_inner_size([920.0, 600.0])
        .with_icon(build_app_icon());

    let native_options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };

    eframe::run_native(
        "HUDI",
        native_options,
        Box::new(|cc| Ok(Box::new(ui::HudiApp::new(cc)))),
    )
}
