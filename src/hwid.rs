use std::collections::HashMap;
use std::sync::OnceLock;

static PCI_RAW_BYTES: &[u8] = include_bytes!("../assets/pci.ids");
static USB_RAW_BYTES: &[u8] = include_bytes!("../assets/usb.ids");

pub struct HwIdDb {
    pci_vendors: HashMap<u16, &'static str>,
    pci_devices: HashMap<u32, &'static str>,
    usb_vendors: HashMap<u16, &'static str>,
    usb_devices: HashMap<u32, &'static str>,
}

static DB: OnceLock<HwIdDb> = OnceLock::new();

impl HwIdDb {
    pub fn get() -> &'static HwIdDb {
        DB.get_or_init(|| {
            let pci_str: &'static str = match std::str::from_utf8(PCI_RAW_BYTES) {
                Ok(s) => s,
                Err(_) => Box::leak(String::from_utf8_lossy(PCI_RAW_BYTES).into_owned().into_boxed_str()),
            };
            let usb_str: &'static str =
                Box::leak(String::from_utf8_lossy(USB_RAW_BYTES).into_owned().into_boxed_str());
            let (pci_vendors, pci_devices) = parse_ids_file(pci_str);
            let (usb_vendors, usb_devices) = parse_ids_file(usb_str);
            HwIdDb {
                pci_vendors,
                pci_devices,
                usb_vendors,
                usb_devices,
            }
        })
    }

    pub fn decode(&self, hwid: &str) -> Option<String> {
        let up = hwid.trim().to_ascii_uppercase();
        if up.is_empty() {
            return None;
        }

        // 1. PCI\VEN_XXXX&DEV_YYYY or HDAUDIO\FUNC_XX&VEN_XXXX&DEV_YYYY or INTELAUDIO\...
        if up.starts_with("PCI\\")
            || up.starts_with("HDAUDIO\\")
            || up.starts_with("INTELAUDIO\\")
            || up.contains("VEN_") && up.contains("&DEV_")
        {
            if let (Some(ven), Some(dev)) = (extract_hex4(&up, "VEN_"), extract_hex4(&up, "DEV_")) {
                // Special HD Audio codecs first
                if up.starts_with("HDAUDIO\\") || up.starts_with("INTELAUDIO\\") {
                    if let Some(codec) = lookup_hdaudio(ven, dev) {
                        return Some(codec.to_string());
                    }
                }
                let key = ((ven as u32) << 16) | (dev as u32);
                let vname = self.pci_vendors.get(&ven).copied();
                let dname = self.pci_devices.get(&key).copied();
                match (vname, dname) {
                    (Some(v), Some(d)) => return Some(format!("{v} — {d}")),
                    (Some(v), None) => return Some(format!("{v} (Device {dev:04X})")),
                    _ => {}
                }
            }
        }

        // 2. USB\VID_XXXX&PID_YYYY or HID\VID_XXXX&PID_YYYY
        if up.contains("VID_") && up.contains("PID_") {
            if let (Some(vid), Some(pid)) = (extract_hex4(&up, "VID_"), extract_hex4(&up, "PID_")) {
                let key = ((vid as u32) << 16) | (pid as u32);
                let vname = self.usb_vendors.get(&vid).copied();
                let dname = self.usb_devices.get(&key).copied();
                match (vname, dname) {
                    (Some(v), Some(d)) => return Some(format!("{v} — {d}")),
                    (Some(v), None) => return Some(format!("{v} (USB Product {pid:04X})")),
                    _ => {}
                }
            }
        }

        // 3. Bluetooth BTHENUM / BTHLE
        if up.starts_with("BTHENUM\\") || up.starts_with("BTHLE\\") {
            if let (Some(vid), Some(pid)) = (extract_hex4(&up, "VID_"), extract_hex4(&up, "PID_")) {
                let key = ((vid as u32) << 16) | (pid as u32);
                if let (Some(v), Some(d)) = (self.usb_vendors.get(&vid), self.usb_devices.get(&key)) {
                    return Some(format!("Bluetooth · {v} — {d}"));
                }
            }
        }

        // 4. ACPI\... common motherboard / chipset / sensor / CPU devices
        if up.starts_with("ACPI\\") {
            if let Some(desc) = lookup_acpi(&up) {
                return Some(desc.to_string());
            }
        }

        None
    }
}

fn parse_ids_file(raw: &'static str) -> (HashMap<u16, &'static str>, HashMap<u32, &'static str>) {
    let mut vendors = HashMap::with_capacity(3000);
    let mut devices = HashMap::with_capacity(28000);
    let mut current_vendor: Option<u16> = None;

    for line in raw.lines() {
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        // Stop at device classes section in pci.ids / usb.ids (lines starting with "C ")
        if line.starts_with("C ") || line.starts_with("AT ") || line.starts_with("HID ") {
            current_vendor = None;
            continue;
        }
        if line.starts_with("\t\t") {
            continue;
        }
        if let Some(rest) = line.strip_prefix('\t') {
            if let Some(vid) = current_vendor {
                if rest.len() > 6 {
                    if let Ok(did) = u16::from_str_radix(&rest[..4], 16) {
                        let name = rest[4..].trim();
                        if !name.is_empty() {
                            let key = ((vid as u32) << 16) | (did as u32);
                            devices.entry(key).or_insert(name);
                        }
                    }
                }
            }
        } else if line.len() > 6 {
            if let Ok(vid) = u16::from_str_radix(&line[..4], 16) {
                let name = line[4..].trim();
                if !name.is_empty() {
                    vendors.entry(vid).or_insert(name);
                    current_vendor = Some(vid);
                }
            } else {
                current_vendor = None;
            }
        }
    }

    (vendors, devices)
}

fn extract_hex4(haystack: &str, prefix: &str) -> Option<u16> {
    let idx = haystack.find(prefix)? + prefix.len();
    if haystack.len() < idx + 4 {
        return None;
    }
    u16::from_str_radix(&haystack[idx..idx + 4], 16).ok()
}

fn lookup_hdaudio(ven: u16, dev: u16) -> Option<&'static str> {
    match (ven, dev) {
        (0x10EC, 0x0887) => Some("Realtek ALC887 High Definition Audio"),
        (0x10EC, 0x0892) => Some("Realtek ALC892 High Definition Audio"),
        (0x10EC, 0x0897) => Some("Realtek ALC897 High Definition Audio"),
        (0x10EC, 0x1168) | (0x10EC, 0x0B00) => Some("Realtek ALC1200 / ALC1220 HD Audio"),
        (0x10EC, 0x1220) => Some("Realtek ALC1220 High Definition Audio"),
        (0x10EC, 0x4080) => Some("Realtek ALC4080 USB/HD Audio"),
        (0x10EC, _) => Some("Realtek High Definition Audio Codec"),
        (0x10DE, _) => Some("NVIDIA HDMI / DisplayPort HD Audio"),
        (0x1002, 0xAA01) => Some("AMD Radeon HDMI / DisplayPort Audio"),
        (0x8086, _) => Some("Intel Display Audio"),
        _ => None,
    }
}

fn lookup_acpi(up: &str) -> Option<&'static str> {
    let table: &[(&str, &str)] = &[
        ("INT3400", "Intel Dynamic Platform & Thermal Framework (DPTF)"),
        ("INT3403", "Intel Dynamic Tuning Thermal Sensor"),
        ("INT3450", "Intel Serial IO GPIO Controller"),
        ("INT34BB", "Intel Serial IO GPIO Controller"),
        ("INTC1055", "Intel Tiger Lake / Alder Lake GPIO Controller"),
        ("INTC1056", "Intel Raptor Lake Serial IO GPIO Controller"),
        ("INTC1057", "Intel Alder/Raptor Lake GPIO Controller"),
        ("INTC1070", "Intel GNA / Gauss Newton Accelerator"),
        ("INTC1085", "Intel Serial IO GPIO Host Controller"),
        ("INTC1040", "Intel Dynamic Tuning Manager"),
        ("INTC1041", "Intel Dynamic Tuning Processor Participant"),
        ("INT0800", "Intel 82802 Firmware Hub Device"),
        ("AMDI0010", "AMD I2C Controller (Chipset Driver)"),
        ("AMDI0020", "AMD UART Controller (Chipset Driver)"),
        ("AMDI0030", "AMD GPIO Controller (Chipset Driver)"),
        ("AMDI0040", "AMD eMMC / SD Controller"),
        ("AMDI0052", "AMD PMF (Platform Management Framework)"),
        ("AMDI0101", "AMD PSP / 3D V-Cache Performance Optimizer"),
        ("AMDIF030", "AMD Provisioning forire / Chipset Device"),
        ("AMDIF031", "AMD 3D V-Cache Performance Optimizer"),
        ("MSFT0101", "Trusted Platform Module (TPM 2.0)"),
        ("ATK0110", "ASUS ATK0110 Motherboard ACPI Utility"),
        ("ASUS2018", "ASUS System Control Interface v3"),
        ("MSI0001", "MSI Motherboard ACPI Control"),
        ("PNP0A08", "PCI Express Root Complex"),
        ("PNP0C02", "Motherboard System Resources"),
        ("PNP0C09", "Microsoft ACPI-Compliant Embedded Controller"),
        ("PNP0C0A", "ACPI Control Method Battery"),
        ("PNP0C0C", "ACPI Power Button"),
        ("PNP0C14", "Microsoft Windows Management Interface for ACPI"),
        ("PNP0B00", "System CMOS / Real-Time Clock"),
    ];

    for (code, desc) in table {
        if up.contains(code) {
            return Some(desc);
        }
    }
    if up.contains("VEN_INTC") || up.contains("VEN_INT") {
        return Some("Intel Chipset / Platform ACPI Device (instalează Intel Chipset / Serial IO)");
    }
    if up.contains("VEN_AMDI") || up.contains("VEN_AMD") {
        return Some("AMD Chipset ACPI Device (instalează AMD Chipset Drivers)");
    }
    if up.contains("VEN_ASUS") || up.contains("ATK") {
        return Some("ASUS System Control Interface / Armoury ACPI Device");
    }
    None
}
