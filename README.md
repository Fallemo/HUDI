<p align="center">
  <img src="assets/icon.png" width="108" alt="HUDI icon">
</p>

<h1 align="center">HUDI</h1>

<p align="center">
  <strong>H</strong>ardware · <strong>U</strong>pdate · <strong>D</strong>ownload · <strong>I</strong>nstall<br>
  Fast, native Windows 10/11 utility built in <strong>Rust + egui</strong> — zero Electron, zero WebView, single standalone executable.
</p>

---

## Screenshots

<p align="center">
  <img src="assets/screenshots/updates.png" width="880" alt="HUDI Available Updates">
</p>

<details>
<summary><strong>More screenshots (Drivers &amp; HWID, Quick Install, GitHub Gems, PC Specs)</strong></summary>

<p align="center">
  <img src="assets/screenshots/drivers.png" width="880" alt="HUDI Drivers & Hardware ID Decoder">
</p>
<p align="center">
  <img src="assets/screenshots/quick-install.png" width="880" alt="HUDI Quick App Installer">
</p>
<p align="center">
  <img src="assets/screenshots/github-gems.png" width="880" alt="HUDI GitHub Gems">
</p>
<p align="center">
  <img src="assets/screenshots/pc-specs.png" width="880" alt="HUDI System Specifications">
</p>

</details>

## Features

- **Available Updates Only (`winget` + GitHub Releases):** Scans your PC and shows strictly applications with a newer version available online. One-click silent `Update` or `Update All` with zero UAC nagging (elevates once at launch).
- **Drivers & Offline Hardware ID Decoder:** Scans all PnP hardware via native Win32 `SetupAPI` in milliseconds. Surfaces missing drivers (`Code 28`) and errors at the top, automatically identifies unknown `PCI\VEN_...`, `USB\VID_...`, `HDAUDIO\...`, and `ACPI\...` chips using embedded `pci.ids` + `usb.ids` databases, and optionally queries **Microsoft Update** for available drivers.
- **Quick Install (3 Curated Catalogs):**
  - **Common (`winget`):** Browsers, essential utilities, media tools, gaming launchers, and C++/.NET runtimes — batch or single-click silent install, with instant Registry + winget installed detection.
  - **Fallen Suite:** Auto-detects local Fallen apps and tracks updates from GitHub.
  - **GitHub Gems (+ Custom Repos):** High-performance native/Rust desktop apps (`ZapFast`, `ytm-rs`, `TraceDraw`, `ArtCraft Launcher`, `Reclaim`, `BananaV`, `Oculante`, `FanControl`, `LocalSend`, `RustDesk`, `LosslessCut`, `Nilesoft Shell`) + paste any `github.com/owner/repo` URL to track & install its releases.
- **PC Specs Dashboard:** CPU, Motherboard & BIOS version/date, Platform & Security (`UEFI`, `Secure Boot`, `TPM`, `Virtualization`, `HVCI`, `BitLocker`, `HAGS`), System & Boot (OS install date & age, last restart, uptime, pending reboot, power plan, activation), RAM (total, speed, DDR generation, DIMM slots, per-stick SMBIOS), GPU & monitors (`WxH @ Hz`), NVMe/SSD S.M.A.R.T. (temperature, remaining life %, power-on hours), Network (adapter, link speed, IPv4, Gateway, DNS, MAC), Battery (laptops), plus one-click **Copy Specs**.
- **Live Console (`Jurnal Live`) & Themes:** Real-time streaming console log, 5 built-in themes (*Aurora*, *Cyber*, *Emerald*, *Ember*, *Nordic Frost*) with optional ambient aurora backdrop, bilingual **Romanian / English** UI, and built-in **SHA-256 verified GitHub self-updater**.

## Download

Grab `HUDI.exe` (or `HUDI-vX.Y.Z.zip`) from the [**Releases**](../../releases/latest) page and run `HUDI.exe`.

## License

Free for personal, non-commercial use. © 2026 Fallen, all rights reserved: see [LICENSE](LICENSE). The source code is not published. Releases up to v1.3.1 were published under the MIT license.
