use crate::models::{
    BatterySpec, DiskSpec, GpuSpec, MonitorSpec, PcSpecs, RamStickSpec, VolumeSpec,
};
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

    // 1. Fast native sysinfo (CPU, RAM, OS, Volumes, Uptime)
    let mut sys = System::new_all();
    std::thread::sleep(std::time::Duration::from_millis(90));
    sys.refresh_cpu_usage();

    specs.computer_name = System::host_name().unwrap_or_else(|| "PC".to_string());
    specs.os_name = System::long_os_version().unwrap_or_else(|| "Windows".to_string());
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

    // 2. Instant Registry reads: BIOS, OS Install Date & Age, Pending Reboot, Fast Startup, Secure Boot, HVCI, HAGS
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
            let ts = install_ts as u64;
            specs.os_install_date = unix_to_ymd(ts);
            specs.os_age_str = format_age_from_unix(ts);
        }
    }

    // Pending Reboot check (Windows Update / CBS)
    let wu_reboot = hklm
        .open_subkey_with_flags(
            r"SOFTWARE\Microsoft\Windows\CurrentVersion\WindowsUpdate\Auto Update\RebootRequired",
            KEY_READ,
        )
        .is_ok();
    let cbs_reboot = hklm
        .open_subkey_with_flags(
            r"SOFTWARE\Microsoft\Windows\CurrentVersion\Component Based Servicing\RebootPending",
            KEY_READ,
        )
        .is_ok();
    specs.pending_reboot = wu_reboot || cbs_reboot;

    // Fast Startup (HiberbootEnabled)
    if let Ok(pwr) = hklm.open_subkey_with_flags(
        r"SYSTEM\CurrentControlSet\Control\Session Manager\Power",
        KEY_READ,
    ) {
        if let Ok(v) = pwr.get_value::<u32, _>("HiberbootEnabled") {
            specs.fast_startup_on = Some(v == 1);
        }
    }

    // Secure Boot & UEFI Mode
    if let Ok(sb) = hklm.open_subkey_with_flags(
        r"SYSTEM\CurrentControlSet\Control\SecureBoot\State",
        KEY_READ,
    ) {
        specs.bios_mode = "UEFI".into();
        if let Ok(v) = sb.get_value::<u32, _>("UEFISecureBootEnabled") {
            specs.secure_boot = Some(v == 1);
        }
    } else {
        specs.bios_mode = "Legacy / CSM".into();
        specs.secure_boot = Some(false);
    }

    // Core Isolation / Memory Integrity (HVCI)
    if let Ok(hvci) = hklm.open_subkey_with_flags(
        r"SYSTEM\CurrentControlSet\Control\DeviceGuard\Scenarios\HypervisorEnforcedCodeIntegrity",
        KEY_READ,
    ) {
        if let Ok(v) = hvci.get_value::<u32, _>("Enabled") {
            specs.hvci_on = Some(v == 1);
        }
    } else {
        specs.hvci_on = Some(false);
    }

    // Hardware-Accelerated GPU Scheduling (HAGS)
    if let Ok(gd) =
        hklm.open_subkey_with_flags(r"SYSTEM\CurrentControlSet\Control\GraphicsDrivers", KEY_READ)
    {
        if let Ok(v) = gd.get_value::<u32, _>("HwSchMode") {
            specs.hags_on = Some(v == 2);
        }
    }

    // 3. Instant Win32 EnumDisplayDevices + EnumDisplaySettings for active monitors & refresh rates
    specs.monitors = read_active_monitors();

    // 4. Single fast PowerShell CIM snapshot for SMBIOS RAM, GPU VRAM, NVMe SMART, Security, Network, Power Plan & Battery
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

fn format_age_from_unix(install_ts: u64) -> String {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(install_ts);
    if now <= install_ts {
        return "azi".into();
    }
    let total_days = (now - install_ts) / 86400;
    let years = total_days / 365;
    let rem_days = total_days % 365;
    let months = rem_days / 30;
    let days = rem_days % 30;

    if years > 0 && months > 0 {
        format!(
            "{} {}, {} {}",
            years,
            if years == 1 { "an" } else { "ani" },
            months,
            if months == 1 { "lună" } else { "luni" }
        )
    } else if years > 0 {
        format!("{} {}", years, if years == 1 { "an" } else { "ani" })
    } else if months > 0 {
        format!(
            "{} {}, {} zile",
            months,
            if months == 1 { "lună" } else { "luni" },
            days
        )
    } else {
        format!("{total_days} zile")
    }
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
    last_boot: String,
    #[serde(default)]
    power_plan: String,
    #[serde(default)]
    activated: Option<bool>,
    #[serde(default)]
    tpm_ready: Option<bool>,
    #[serde(default)]
    tpm_ver: String,
    #[serde(default)]
    virt_on: Option<bool>,
    #[serde(default)]
    bitlocker_c: Option<bool>,
    #[serde(default)]
    net_adapter: String,
    #[serde(default)]
    net_speed: String,
    #[serde(default)]
    ip: String,
    #[serde(default)]
    gateway: String,
    #[serde(default)]
    dns: String,
    #[serde(default)]
    mac: String,
    #[serde(default)]
    battery: Option<CimBattery>,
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
    temp_c: Option<i32>,
    wear_pct: Option<u32>,
    hours: Option<u64>,
}

#[derive(Deserialize)]
struct CimBattery {
    charge_pct: u32,
    health_pct: Option<u32>,
    cycles: Option<u32>,
    status: String,
}

fn enrich_with_cim(specs: &mut PcSpecs) {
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

$os = Get-CimInstance Win32_OperatingSystem
$lastBoot = if ($os.LastBootUpTime) { $os.LastBootUpTime.ToString('dd.MM.yyyy HH:mm') } else { '' }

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
    $rc = $_ | Get-StorageReliabilityCounter
    $temp = if ($rc -and $rc.Temperature -gt 0) { [int]$rc.Temperature } else { $null }
    $wear = if ($rc -and $null -ne $rc.Wear) { [int]$rc.Wear } else { $null }
    $hrs  = if ($rc -and $rc.PowerOnHours -gt 0) { [uint64]$rc.PowerOnHours } else { $null }
    [PSCustomObject]@{
        model = ([string]$_.FriendlyName).Trim()
        media = [string]$_.MediaType
        health = [string]$_.HealthStatus
        size_gb = [math]::Round($_.Size / 1GB, 0)
        temp_c = $temp
        wear_pct = $wear
        hours = $hrs
    }
})

$pwrOut = (powercfg /getactivescheme) -join ' '
$pwrPlan = if ($pwrOut -match '\(([^)]+)\)') { $matches[1].Trim() } else { '' }

$lic = Get-CimInstance SoftwareLicensingProduct -Filter "ApplicationID='55c92734-d682-4d71-983e-d6ec3f16059f' and PartialProductKey is not null" | Select-Object -First 1
$activated = if ($lic) { $lic.LicenseStatus -eq 1 } else { $null }

$tpmObj = Get-CimInstance -Namespace root\cimv2\security\microsofttpm -ClassName Win32_Tpm
$tpmReady = if ($tpmObj) { [bool]($tpmObj.IsEnabled_InitialValue -and $tpmObj.IsActivated_InitialValue) } else { $false }
$tpmVer = if ($tpmObj -and $tpmObj.SpecVersion) { ($tpmObj.SpecVersion -split ',')[0].Trim() } else { '' }

$cpu = Get-CimInstance Win32_Processor | Select-Object -First 1
$virtOn = if ($cpu) { [bool]$cpu.VirtualizationFirmwareEnabled } else { $null }

$bl = Get-CimInstance -Namespace root\cimv2\security\microsoftvolumeencryption -ClassName Win32_EncryptableVolume -Filter "DriveLetter='C:'"
$blOn = if ($bl) { $bl.ProtectionStatus -eq 1 } else { $false }

$cfgNet = Get-NetIPConfiguration | Where-Object { $_.IPv4DefaultGateway -ne $null -and $_.NetAdapter.Status -eq 'Up' } | Select-Object -First 1
$netAdapter = if ($cfgNet) { [string]$cfgNet.NetAdapter.InterfaceDescription } else { '' }
$netSpeed = if ($cfgNet) { [string]$cfgNet.NetAdapter.LinkSpeed } else { '' }
$ip = if ($cfgNet -and $cfgNet.IPv4Address) { [string]$cfgNet.IPv4Address[0].IPAddress } else { '' }
$gw = if ($cfgNet -and $cfgNet.IPv4DefaultGateway) { [string]$cfgNet.IPv4DefaultGateway[0].NextHop } else { '' }
$dns = if ($cfgNet -and $cfgNet.DNSServer) { (($cfgNet.DNSServer | Where-Object { $_.AddressFamily -eq 2 }).ServerAddresses | Select-Object -First 2) -join ', ' } else { '' }
$mac = if ($cfgNet) { [string]$cfgNet.NetAdapter.MacAddress } else { '' }

$bat = Get-CimInstance Win32_Battery | Select-Object -First 1
$batObj = $null
if ($bat) {
    $stat = Get-CimInstance -Namespace root\wmi -ClassName BatteryStaticData | Select-Object -First 1
    $full = Get-CimInstance -Namespace root\wmi -ClassName BatteryFullChargedCapacity | Select-Object -First 1
    $cyc  = Get-CimInstance -Namespace root\wmi -ClassName BatteryCycleCount | Select-Object -First 1
    $healthPct = if ($stat -and $full -and $stat.DesignedCapacity -gt 0) {
        [int][math]::Min(100, [math]::Round(($full.FullChargedCapacity / $stat.DesignedCapacity) * 100))
    } else { $null }
    $stText = switch ([int]$bat.BatteryStatus) { 2 { 'Charging / AC' } 1 { 'On Battery' } default { 'AC Power' } }
    $batObj = [PSCustomObject]@{
        charge_pct = [int]$bat.EstimatedChargeRemaining
        health_pct = $healthPct
        cycles = if ($cyc -and $cyc.CycleCount -gt 0) { [int]$cyc.CycleCount } else { $null }
        status = $stText
    }
}

[PSCustomObject]@{
    slots_total = $slots
    sticks = $sticks
    gpus = $gpus
    disks = $disks
    last_boot = $lastBoot
    power_plan = $pwrPlan
    activated = $activated
    tpm_ready = $tpmReady
    tpm_ver = $tpmVer
    virt_on = $virtOn
    bitlocker_c = $blOn
    net_adapter = $netAdapter
    net_speed = $netSpeed
    ip = $ip
    gateway = $gw
    dns = $dns
    mac = $mac
    battery = $batObj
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
                        if g.name.eq_ignore_ascii_case(rdesc)
                            || rdesc.contains(&g.name)
                            || g.name.contains(rdesc)
                        {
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
                        temp_c: d.temp_c,
                        wear_pct: d.wear_pct,
                        power_on_hours: d.hours,
                    });
                }

                specs.last_boot_str = p.last_boot;
                specs.power_plan = p.power_plan;
                specs.windows_activated = p.activated;
                specs.tpm_ready = p.tpm_ready;
                specs.tpm_version = p.tpm_ver;
                specs.virtualization_on = p.virt_on;
                specs.bitlocker_c_on = p.bitlocker_c;
                specs.net_adapter = p.net_adapter;
                specs.net_link_speed = p.net_speed;
                specs.local_ip = p.ip;
                specs.gateway = p.gateway;
                specs.dns_servers = p.dns;
                specs.mac_address = p.mac;

                if let Some(b) = p.battery {
                    specs.battery = Some(BatterySpec {
                        charge_pct: b.charge_pct,
                        health_pct: b.health_pct,
                        cycles: b.cycles,
                        status: b.status,
                    });
                }
            }
        }
    }
}
