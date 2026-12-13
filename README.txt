HUDI v1.2.0 - Hardware, Update, Download & Install
(c) 2026 Fallen - https://github.com/Fallemo/HUDI
==================================================

REQUIREMENTS
------------
- Windows 10 / 11 (64-bit). Zero external dependencies (single native Rust executable).
- Administrator rights (requested once on startup so all winget and MSI updates run silently without extra UAC prompts).

USAGE
-----
1. Place HUDI.exe in any writable folder (e.g. C:\Programs\HUDI) and run it.
2. Available Updates: shows only apps that have a newer version online (winget + GitHub Releases), with 1-click silent Update or Update All.
3. Drivers & HWID: checks all hardware devices via SetupAPI, highlights missing drivers (Code 28), and identifies unknown chips offline using embedded PCI/USB/ACPI Hardware ID databases.
4. Quick Install: 1-click silent install from Common winget packages, Fallen Suite, or GitHub Gems (+ add any custom GitHub repository).
5. Self-Update: HUDI automatically checks GitHub Releases for new versions, verifies SHA-256 integrity, and updates itself in-place.
