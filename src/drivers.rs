use crate::hwid::HwIdDb;
use crate::models::{DriverItem, WuDriverUpdate};
use std::process::Command;
use std::os::windows::process::CommandExt;
use windows_sys::Win32::Devices::DeviceAndDriverInstallation::{
    CM_Get_DevNode_Status, SetupDiDestroyDeviceInfoList, SetupDiEnumDeviceInfo,
    SetupDiGetClassDevsW, SetupDiGetDeviceRegistryPropertyW, CR_SUCCESS, DIGCF_ALLCLASSES,
    DIGCF_PRESENT, SP_DEVINFO_DATA, SPDRP_CLASS, SPDRP_COMPATIBLEIDS, SPDRP_DEVICEDESC,
    SPDRP_DRIVER, SPDRP_FRIENDLYNAME, SPDRP_HARDWAREID, SPDRP_MFG,
};
use windows_sys::Win32::Foundation::INVALID_HANDLE_VALUE;
use winreg::enums::{HKEY_LOCAL_MACHINE, KEY_READ};
use winreg::RegKey;

const CREATE_NO_WINDOW: u32 = 0x08000000;
const DN_HAS_PROBLEM: u32 = 0x00000400;

pub fn scan_drivers() -> Vec<DriverItem> {
    let db = HwIdDb::get();
    let hklm = RegKey::predef(HKEY_LOCAL_MACHINE);
    let class_root = hklm
        .open_subkey_with_flags(r"SYSTEM\CurrentControlSet\Control\Class", KEY_READ)
        .ok();

    let mut out = Vec::with_capacity(160);

    unsafe {
        let hdev = SetupDiGetClassDevsW(
            core::ptr::null(),
            core::ptr::null(),
            core::mem::zeroed(),
            DIGCF_ALLCLASSES | DIGCF_PRESENT,
        );
        if hdev == INVALID_HANDLE_VALUE as isize {
            return out;
        }

        let mut index = 0u32;
        loop {
            let mut devinfo: SP_DEVINFO_DATA = core::mem::zeroed();
            devinfo.cbSize = core::mem::size_of::<SP_DEVINFO_DATA>() as u32;
            if SetupDiEnumDeviceInfo(hdev, index, &mut devinfo) == 0 {
                break;
            }
            index += 1;

            let mut status = 0u32;
            let mut problem = 0u32;
            let cm_rc = CM_Get_DevNode_Status(&mut status, &mut problem, devinfo.DevInst, 0);
            if cm_rc != CR_SUCCESS {
                status = 0;
                problem = 0;
            }
            let has_problem = (status & DN_HAS_PROBLEM) != 0 || problem != 0;
            let is_disabled = problem == 22;

            let hwids = get_multi_sz_prop(hdev, &devinfo, SPDRP_HARDWAREID);
            let compat = if hwids.is_empty() {
                get_multi_sz_prop(hdev, &devinfo, SPDRP_COMPATIBLEIDS)
            } else {
                Vec::new()
            };

            let primary_hwid = hwids
                .first()
                .or_else(|| compat.first())
                .cloned()
                .unwrap_or_default();

            let class_raw = get_sz_prop(hdev, &devinfo, SPDRP_CLASS).unwrap_or_default();

            // Skip noisy pure-software virtual nodes unless they have an active problem
            if !has_problem && is_noisy_software_device(&primary_hwid, &class_raw) {
                continue;
            }

            let friendly = get_sz_prop(hdev, &devinfo, SPDRP_FRIENDLYNAME);
            let desc = get_sz_prop(hdev, &devinfo, SPDRP_DEVICEDESC);
            let name = friendly
                .or(desc)
                .unwrap_or_else(|| "Unknown Hardware Device".to_string());

            let mut mfg = get_sz_prop(hdev, &devinfo, SPDRP_MFG).unwrap_or_default();
            let mut drv_ver = String::new();
            let mut drv_date = String::new();

            if let (Some(root), Some(drv_key_path)) =
                (&class_root, get_sz_prop(hdev, &devinfo, SPDRP_DRIVER))
            {
                if let Ok(sub) = root.open_subkey_with_flags(&drv_key_path, KEY_READ) {
                    drv_ver = sub.get_value::<String, _>("DriverVersion").unwrap_or_default();
                    drv_date = sub.get_value::<String, _>("DriverDate").unwrap_or_default();
                    if mfg.is_empty() || mfg.starts_with('(') {
                        if let Ok(prov) = sub.get_value::<String, _>("ProviderName") {
                            if !prov.is_empty() {
                                mfg = prov;
                            }
                        }
                    }
                }
            }

            let mut decoded = None;
            for candidate in hwids.iter().chain(compat.iter()) {
                if let Some(d) = db.decode(candidate) {
                    decoded = Some(d);
                    break;
                }
            }

            let category = normalize_category(&class_raw, &primary_hwid);

            out.push(DriverItem {
                name,
                decoded_hwid_name: decoded,
                category,
                manufacturer: clean_mfg(&mfg),
                driver_version: drv_ver,
                driver_date: drv_date,
                primary_hwid,
                all_hwids: hwids,
                problem_code: if has_problem && problem == 0 { 1 } else { problem },
                is_disabled,
            });
        }

        let _ = SetupDiDestroyDeviceInfoList(hdev);
    }

    // Sort: problems first (missing driver Code 28 at very top!), then by category, then by name
    out.sort_by(|a, b| {
        let pa = problem_priority(a);
        let pb = problem_priority(b);
        pa.cmp(&pb)
            .then_with(|| category_order(&a.category).cmp(&category_order(&b.category)))
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });

    out
}

fn problem_priority(d: &DriverItem) -> u8 {
    if d.problem_code == 28 {
        0 // Missing driver first!
    } else if d.problem_code != 0 && !d.is_disabled {
        1 // Errors next
    } else if d.is_disabled {
        2 // Disabled devices
    } else {
        3 // Healthy drivers
    }
}

fn category_order(cat: &str) -> u8 {
    match cat {
        "GPU / Display" => 0,
        "Network / Wi-Fi" => 1,
        "Audio" => 2,
        "Bluetooth" => 3,
        "NVMe / Storage" => 4,
        "Chipset / System" => 5,
        "Monitor" => 6,
        "USB" => 7,
        "Camera / Biometric" => 8,
        "HID / Peripherals" => 9,
        _ => 10,
    }
}

fn normalize_category(class_raw: &str, hwid: &str) -> String {
    let c = class_raw.to_ascii_lowercase();
    let h = hwid.to_ascii_uppercase();
    if c == "display" {
        "GPU / Display".into()
    } else if c == "net" {
        "Network / Wi-Fi".into()
    } else if c == "media" || c == "audioendpoint" || h.starts_with("HDAUDIO\\") {
        if c == "audioendpoint" {
            "Audio Endpoint".into()
        } else {
            "Audio".into()
        }
    } else if c == "bluetooth" {
        "Bluetooth".into()
    } else if c == "scsiadapter" || c == "hdc" || c == "diskdrive" || c == "nvme" {
        "NVMe / Storage".into()
    } else if c == "monitor" {
        "Monitor".into()
    } else if c == "usb" || c == "usbdevice" {
        "USB".into()
    } else if c == "camera" || c == "image" || c == "biometric" {
        "Camera / Biometric".into()
    } else if c == "hidclass" || c == "keyboard" || c == "mouse" {
        "HID / Peripherals".into()
    } else if c == "system" || c == "processor" || c == "securitydevices" {
        "Chipset / System".into()
    } else if c.is_empty() {
        "Unclassified / Unknown".into()
    } else {
        class_raw.to_string()
    }
}

fn is_noisy_software_device(hwid: &str, class_raw: &str) -> bool {
    let h = hwid.to_ascii_uppercase();
    let c = class_raw.to_ascii_lowercase();
    if h.is_empty() {
        return true;
    }
    if h.starts_with("SWD\\")
        || h.starts_with("ROOT\\")
        || h.starts_with("UMB\\")
        || h.starts_with("STORAGE\\VOLUME")
        || h.starts_with("PRINTENUM\\")
    {
        return true;
    }
    if matches!(
        c.as_str(),
        "volume" | "volmgr" | "printqueue" | "softwaredevice" | "computer" | "audioendpoint" | "processor"
    ) {
        return true;
    }
    // Skip noisy generic ACPI motherboard resource placeholders when healthy
    if h.starts_with("ACPI\\PNP0C02")
        || h.starts_with("ACPI\\PNP0B00")
        || h.starts_with("ACPI\\PNP0000")
        || h.starts_with("ACPI\\PNP0100")
        || h.starts_with("ACPI\\PNP0103")
        || h.starts_with("ACPI\\FIXEDBUTTON")
        || h.starts_with("ACPI\\THERMALZONE")
    {
        return true;
    }
    false
}

fn clean_mfg(mfg: &str) -> String {
    let trimmed = mfg.trim();
    if trimmed.starts_with('(') && trimmed.ends_with(')') {
        "Microsoft / Standard".to_string()
    } else {
        trimmed.to_string()
    }
}

unsafe fn get_sz_prop(
    hdev: windows_sys::Win32::Devices::DeviceAndDriverInstallation::HDEVINFO,
    devinfo: &SP_DEVINFO_DATA,
    prop: u32,
) -> Option<String> {
    let mut buf = [0u16; 512];
    let mut req = 0u32;
    let mut reg_type = 0u32;
    let ok = SetupDiGetDeviceRegistryPropertyW(
        hdev,
        devinfo,
        prop,
        &mut reg_type,
        buf.as_mut_ptr() as *mut u8,
        (buf.len() * 2) as u32,
        &mut req,
    );
    if ok == 0 {
        return None;
    }
    let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    let s = String::from_utf16_lossy(&buf[..len]).trim().to_string();
    if s.is_empty() {
        None
    } else {
        Some(s)
    }
}

unsafe fn get_multi_sz_prop(
    hdev: windows_sys::Win32::Devices::DeviceAndDriverInstallation::HDEVINFO,
    devinfo: &SP_DEVINFO_DATA,
    prop: u32,
) -> Vec<String> {
    let mut buf = [0u16; 1024];
    let mut req = 0u32;
    let mut reg_type = 0u32;
    let ok = SetupDiGetDeviceRegistryPropertyW(
        hdev,
        devinfo,
        prop,
        &mut reg_type,
        buf.as_mut_ptr() as *mut u8,
        (buf.len() * 2) as u32,
        &mut req,
    );
    if ok == 0 {
        return Vec::new();
    }
    let word_len = (req as usize / 2).min(buf.len());
    let mut res = Vec::new();
    let mut start = 0;
    for i in 0..word_len {
        if buf[i] == 0 {
            if i > start {
                let s = String::from_utf16_lossy(&buf[start..i]).trim().to_string();
                if !s.is_empty() {
                    res.push(s);
                }
            }
            start = i + 1;
        }
    }
    res
}

/// Queries Microsoft Update COM API for pending/optional hardware drivers (`Type='Driver' and IsInstalled=0`).
pub fn check_windows_update_drivers() -> Result<Vec<WuDriverUpdate>, String> {
    let ps_script = r#"
$ErrorActionPreference = 'Stop'
[Console]::OutputEncoding = [System.Text.Encoding]::UTF8
$session = New-Object -ComObject Microsoft.Update.Session
$searcher = $session.CreateUpdateSearcher()
$res = $searcher.Search("IsInstalled=0 and Type='Driver'")
$list = @()
foreach ($u in $res.Updates) {
    $verDate = ''
    try { if ($u.DriverVerDate) { $verDate = $u.DriverVerDate.ToString('yyyy-MM-dd') } } catch {}
    $list += [PSCustomObject]@{
        title = [string]$u.Title
        driver_class = [string]$u.DriverClass
        driver_model = [string]$u.DriverModel
        driver_ver_date = [string]$verDate
    }
}
ConvertTo-Json -InputObject @($list) -Compress
"#;

    let output = Command::new("powershell.exe")
        .args(["-NoProfile", "-ExecutionPolicy", "Bypass", "-Command", ps_script])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|e| e.to_string())?;

    if !output.status.success() {
        let err = String::from_utf8_lossy(&output.stderr).trim().to_string();
        return Err(if err.is_empty() {
            "Nu s-a putut interoga serviciul Windows Update.".into()
        } else {
            err
        });
    }

    let stdout = String::from_utf8_lossy(&output.stdout);
    let trimmed = stdout.trim();
    if trimmed.is_empty() || trimmed == "null" {
        return Ok(Vec::new());
    }
    if trimmed.starts_with('[') {
        serde_json::from_str::<Vec<WuDriverUpdate>>(trimmed).map_err(|e| e.to_string())
    } else {
        serde_json::from_str::<WuDriverUpdate>(trimmed)
            .map(|single| vec![single])
            .map_err(|e| e.to_string())
    }
}
