use crate::models::{DiskSpec, GpuSpec, MonitorSpec, PcSpecs, RamStickSpec, VolumeSpec};
use serde::Deserialize;
use std::os::windows::process::CommandExt;
use std::process::Command;
use sysinfo::{Disks, System};
use windows_sys::Win32::Graphics::Gdi::{
    EnumDisplayDevicesW, EnumDisplaySettingsW, DEVMODEW, DISPLAY_DEVICEW,
    DISPLAY_DEVICE_ACTIVE, ENUM_CURRENT_SETTINGS,
};
use winreg::enums::{HKEY_LOCAL_MACHINE, KEY_READ};
use winreg::RegKey;

const CREATE_NO_WINDOW: u32 = 0x08000000;

pub fn collect_specs() -> PcSpecs {
    let mut specs = PcSpecs::default();

    // 1. Fast native sysinfo (CPU, RAM, OS, Volumes)
    let mut sys = System::new_all();
    std::thread::sleep(std::time::Duration::from_millis(90));
    sys.refresh_cpu_usage();

    specs.computer_name = System::host_name().unwrap_or_else(|| "PC".to_string());
    let os_ver = System::long_os_version().unwrap_or_else(|| "Windows".to_string());
    specs.os_name = os_ver;
    specs.os_build = System::kernel_version().unwrap_or_default();

    let up_secs = System::uptime();
    let days = up_secs / 86400;
    let hours = (up_secs % 86400) / 3600;
    let mins = (up_secs % 3600) / 60;
    specs.uptime = if days > 0 {
        format!("{days}z {hours}h {mins}m")
    } else {
        format!("{hours}h {mins}m")
    };

    if let Some(first_cpu) = sys.cpus().first() {
        specs.cpu_name = first_cpu.brand().trim().to_string();
        specs.cpu_base_mhz = first_cpu.frequency();
    }
    specs.cpu_cores = sys.physical_core_count().unwrap_or(sys.cpus().len());
    specs.cpu_threads = sys.cpus().len();
    if !sys.cpus().is_empty() {
        let sum: f32 = sys.cpus().iter().map(|c| c.cpu_usage()).sum();
        specs.cpu_usage_pct = sum / (sys.cpus().len() as f32);
    }

    specs.ram_total_gb = sys.total_memory() as f64 / (1024.0 * 1024.0 * 1024.0);
    specs.ram_used_gb = sys.used_memory() as f64 / (1024.0 * 1024.0 * 1024.0);

    let disks = Disks::new_with_refreshed_list();
    for d in disks.list() {
        let total = d.total_space() as f64 / (1024.0 * 1024.0 * 1024.0);
        if total < 0.5 {
            continue;
        }
        let free = d.available_space() as f64 / (1024.0 * 1024.0 * 1024.0);
        specs.volumes.push(VolumeSpec {
            mount: d.mount_point().to_string_lossy().to_string(),
            label: d.name().to_string_lossy().to_string(),
            fs: d.file_system().to_string_lossy().to_string(),
            total_gb: total,
            free_gb: free,
        });
    }

    // 2. Instant Registry read for BIOS, Motherboard, and Windows DisplayVersion/InstallDate
    let hklm = RegKey::predef(HKEY_LOCAL_MACHINE);
    if let Ok(bios) = hklm.open_subkey_with_flags(r"HARDWARE\DESCRIPTION\System\BIOS", KEY_READ) {
        specs.board_vendor = bios.get_value("BaseBoardManufacturer").unwrap_or_default();
        specs.board_product = bios.get_value("BaseBoardProduct").unwrap_or_default();
        specs.bios_vendor = bios.get_value("BIOSVendor").unwrap_or_default();
        specs.bios_version = bios.get_value("BIOSVersion").unwrap_or_default();
        specs.bios_date = bios.get_value("BIOSReleaseDate").unwrap_or_default();
    }
    if let Ok(cv) =
        hklm.open_subkey_with_flags(r"SOFTWARE\Microsoft\Windows NT\CurrentVersion", KEY_READ)
    {
        let disp_ver: String = cv.get_value("DisplayVersion").unwrap_or_default();
        let ubr: u32 = cv.get_value("UBR").unwrap_or(0);
        if !disp_ver.is_empty() {
            if ubr > 0 {
                specs.os_build = format!("{disp_ver} · {}.{}", specs.os_build, ubr);
            } else {
                specs.os_build = format!("{disp_ver} · {}", specs.os_build);
            }
        }
        if let Ok(install_ts) = cv.get_value::<u32, _>("InstallDate") {
            specs.os_install_date = unix_to_ymd(install_ts as u64);
        }
    }

    // 3. Instant Win32 EnumDisplayDevices + EnumDisplaySettings for active monitors & refresh rates
    specs.monitors = read_active_monitors();

    // 4. Single fast PowerShell CIM snapshot for SMBIOS RAM sticks/slots, GPU VRAM, Physical Disks S.M.A.R.T., and Local IP
    enrich_with_cim(&mut specs);

    specs
}

fn read_active_monitors() -> Vec<MonitorSpec> {
    let mut list = Vec::new();
    unsafe {
        let mut dev_idx = 0u32;
        loop {
            let mut adapter: DISPLAY_DEVICEW = core::mem::zeroed();
            adapter.cb = core::mem::size_of::<DISPLAY_DEVICEW>() as u32;
            if EnumDisplayDevicesW(core::ptr::null(), dev_idx, &mut adapter, 0) == 0 {
                break;
            }
            dev_idx += 1;
            if (adapter.StateFlags & DISPLAY_DEVICE_ACTIVE) == 0 {
                continue;
            }

            let mut dm: DEVMODEW = core::mem::zeroed();
            dm.dmSize = core::mem::size_of::<DEVMODEW>() as u16;
            if EnumDisplaySettingsW(
                adapter.DeviceName.as_ptr(),
                ENUM_CURRENT_SETTINGS,
                &mut dm,
            ) == 0
            {
                continue;
            }

            let mut mon: DISPLAY_DEVICEW = core::mem::zeroed();
            mon.cb = core::mem::size_of::<DISPLAY_DEVICEW>() as u32;
            let mon_name =
                if EnumDisplayDevicesW(adapter.DeviceName.as_ptr(), 0, &mut mon, 0) != 0 {
                    let s = utf16_z(&mon.DeviceString);
                    if s.is_empty() {
                        "Monitor".to_string()
                    } else {
                        s
                    }
                } else {
                    "Monitor".to_string()
                };

            if dm.dmPelsWidth > 0 && dm.dmPelsHeight > 0 {
                list.push(MonitorSpec {
                    name: mon_name,
                    width: dm.dmPelsWidth,
                    height: dm.dmPelsHeight,
                    refresh_hz: dm.dmDisplayFrequency,
                });
            }
        }
    }
    list
}

fn utf16_z(buf: &[u16]) -> String {
    let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..end]).trim().to_string()
}

fn unix_to_ymd(secs: u64) -> String {
    let days = (secs / 86400) as i64;
    // Howard Hinnant civil-from-days algorithm
    let z = days + 719468;
    let era = if z >= 0 { z } else { z - 146096 } / 146097;
    let doe = (z - era * 146097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if m <= 2 { y + 1 } else { y };
    format!("{year:04}-{m:02}-{d:02}")
}

#[derive(Deserialize, Default)]
struct CimPayload {
    #[serde(default)]
    slots_total: u32,
    #[serde(default)]
    sticks: Vec<CimStick>,
    #[serde(default)]
    gpus: Vec<CimGpu>,
    #[serde(default)]
    disks: Vec<CimDisk>,
    #[serde(default)]
    ip: String,
}

#[derive(Deserialize)]
struct CimStick {
    cap_gb: f64,
    speed: u32,
    smbios_type: u32,
    mfg: String,
    part: String,
}

#[derive(Deserialize)]
struct CimGpu {
    name: String,
    vram_gb: f64,
    drv: String,
}

#[derive(Deserialize)]
struct CimDisk {
    model: String,
    media: String,
    health: String,
    size_gb: f64,
}

fn enrich_with_cim(specs: &mut PcSpecs) {
    // Also check real GPU VRAM from Registry (qwMemorySize handles >4GB GPUs accurately, unlike Win32_VideoController AdapterRAM!)
    let mut reg_vram: Vec<(String, f64)> = Vec::new();
    let hklm = RegKey::predef(HKEY_LOCAL_MACHINE);
    if let Ok(disp_cls) = hklm.open_subkey_with_flags(
        r"SYSTEM\CurrentControlSet\Control\Class\{4d36e968-e325-11ce-bfc1-08002be10318}",
        KEY_READ,
    ) {
        for sub_name in disp_cls.enum_keys().flatten() {
            if !sub_name.chars().all(|c| c.is_ascii_digit()) {
                continue;
            }
            if let Ok(sub) = disp_cls.open_subkey_with_flags(&sub_name, KEY_READ) {
                let desc: String = sub.get_value("DriverDesc").unwrap_or_default();
                if let Ok(qw) = sub.get_value::<u64, _>("HardwareInformation.qwMemorySize") {
                    if !desc.is_empty() && qw > 0 {
                        reg_vram.push((desc, qw as f64 / (1024.0 * 1024.0 * 1024.0)));
                    }
                }
            }
        }
    }

    let ps = r#"
$ErrorActionPreference = 'SilentlyContinue'
[Console]::OutputEncoding = [System.Text.Encoding]::UTF8
$arr = Get-CimInstance Win32_PhysicalMemoryArray | Select-Object -First 1
$slots = if ($arr) { [int]$arr.MemoryDevices } else { 0 }
$sticks = @(Get-CimInstance Win32_PhysicalMemory | ForEach-Object {
    [PSCustomObject]@{
        cap_gb = [math]::Round($_.Capacity / 1GB, 1)
        speed = [int]($_.ConfiguredClockSpeed | ForEach-Object { if ($_ -gt 0) { $_ } else { $_.Speed } })
        smbios_type = [int]$_.SMBIOSMemoryType
        mfg = ([string]$_.Manufacturer).Trim()
        part = ([string]$_.PartNumber).Trim()
    }
})
$gpus = @(Get-CimInstance Win32_VideoController | Where-Object { $_.Name -notmatch 'Remote|Basic Display' } | ForEach-Object {
    [PSCustomObject]@{
        name = ([string]$_.Name).Trim()
        vram_gb = [math]::Round([double]$_.AdapterRAM / 1GB, 1)
        drv = ([string]$_.DriverVersion).Trim()
    }
})
$disks = @(Get-PhysicalDisk | ForEach-Object {
    [PSCustomObject]@{
        model = ([string]$_.FriendlyName).Trim()
        media = [string]$_.MediaType
        health = [string]$_.HealthStatus
        size_gb = [math]::Round($_.Size / 1GB, 0)
    }
})
$ip = (Get-NetIPAddress -AddressFamily IPv4 | Where-Object { $_.IPAddress -notlike '127.*' -and $_.IPAddress -notlike '169.254*' } | Select-Object -First 1 -ExpandProperty IPAddress)
[PSCustomObject]@{
    slots_total = $slots
    sticks = $sticks
    gpus = $gpus
    disks = $disks
    ip = [string]$ip
} | ConvertTo-Json -Depth 4 -Compress
"#;

    if let Ok(out) = Command::new("powershell.exe")
        .args(["-NoProfile", "-ExecutionPolicy", "Bypass", "-Command", ps])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
    {
        if out.status.success() {
            let txt = String::from_utf8_lossy(&out.stdout);
            if let Ok(p) = serde_json::from_str::<CimPayload>(txt.trim()) {
                specs.ram_slots_total = p.slots_total;
                specs.ram_slots_used = p.sticks.len() as u32;
                for st in p.sticks {
                    if specs.ram_speed_mhz == 0 && st.speed > 0 {
                        specs.ram_speed_mhz = st.speed;
                    }
                    if specs.ram_type.is_empty() {
                        specs.ram_type = match st.smbios_type {
                            34 => "DDR5".into(),
                            35 => "LPDDR5".into(),
                            26 => "DDR4".into(),
                            30 => "LPDDR4".into(),
                            24 => "DDR3".into(),
                            _ => String::new(),
                        };
                    }
                    specs.ram_sticks.push(RamStickSpec {
                        capacity_gb: st.cap_gb,
                        speed_mhz: st.speed,
                        manufacturer: st.mfg,
                        part_number: st.part,
                    });
                }

                for mut g in p.gpus {
                    for (rdesc, rvram) in &reg_vram {
                        if g.name.eq_ignore_ascii_case(rdesc) || rdesc.contains(&g.name) || g.name.contains(rdesc) {
                            g.vram_gb = *rvram;
                            break;
                        }
                    }
                    specs.gpus.push(GpuSpec {
                        name: g.name,
                        vram_gb: g.vram_gb,
                        driver_version: g.drv,
                    });
                }

                for d in p.disks {
                    specs.physical_disks.push(DiskSpec {
                        model: d.model,
                        media_type: d.media,
                        health: d.health,
                        size_gb: d.size_gb,
                    });
                }

                if !p.ip.is_empty() {
                    specs.local_ip = p.ip;
                }
            }
        }
    }
}
