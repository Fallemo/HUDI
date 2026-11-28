use crate::models::{is_newer_version, BgMessage, SelfUpdateInfo};
use serde::Deserialize;
use std::io::{Read, Write};
use std::path::Path;
use std::process::Command;
use std::sync::mpsc::Sender;

pub const APP_VERSION: &str = env!("CARGO_PKG_VERSION");
pub const HUDI_REPO: &str = "Fallemo/HUDI";

/// Builds an HTTPS-capable `ureq::Agent` backed by Windows native SChannel TLS (`native-tls`).
pub fn build_https_agent(connect_secs: u64, read_secs: u64) -> ureq::Agent {
    let mut builder = ureq::AgentBuilder::new()
        .timeout_connect(std::time::Duration::from_secs(connect_secs))
        .timeout_read(std::time::Duration::from_secs(read_secs))
        .user_agent(&format!("HUDI-Updater/{APP_VERSION}"));
    if let Ok(tls) = native_tls::TlsConnector::new() {
        builder = builder.tls_connector(std::sync::Arc::new(tls));
    }
    builder.build()
}

/// Cleans up leftover `HUDI.old*.exe` and `HUDI.update.tmp` from a previous self-update.
pub fn cleanup_old_exe() {
    let Ok(cur_exe) = std::env::current_exe() else {
        return;
    };
    let Some(dir) = cur_exe.parent() else {
        return;
    };
    if let Ok(rd) = std::fs::read_dir(dir) {
        for entry in rd.flatten() {
            let p = entry.path();
            if let Some(name) = p.file_name().and_then(|s| s.to_str()) {
                let low = name.to_ascii_lowercase();
                if (low.starts_with("hudi.old") && low.ends_with(".exe"))
                    || low == "hudi.update.tmp"
                {
                    let _ = std::fs::remove_file(&p);
                }
            }
        }
    }
}

#[derive(Deserialize)]
struct GhRel {
    #[serde(default)]
    tag_name: String,
    #[serde(default)]
    body: String,
    #[serde(default)]
    html_url: String,
    #[serde(default)]
    assets: Vec<GhAsset>,
}

#[derive(Deserialize)]
struct GhAsset {
    #[serde(default)]
    name: String,
    #[serde(default)]
    browser_download_url: String,
}

pub fn check_self_update() -> Result<Option<SelfUpdateInfo>, String> {
    let agent = build_https_agent(6, 10);

    let url = format!("https://api.github.com/repos/{HUDI_REPO}/releases/latest");
    let resp = match agent
        .get(&url)
        .set("Accept", "application/vnd.github+json")
        .call()
    {
        Ok(r) => r,
        Err(ureq::Error::Status(404, _)) => return Ok(None),
        Err(e) => return Err(e.to_string()),
    };

    let rel: GhRel = resp.into_json().map_err(|e| e.to_string())?;
    if rel.tag_name.is_empty() {
        return Ok(None);
    }

    let mut exe_url: Option<String> = None;
    let mut sha_url: Option<String> = None;
    for a in &rel.assets {
        if a.name.eq_ignore_ascii_case("HUDI.exe") {
            exe_url = Some(a.browser_download_url.clone());
        } else if a.name.eq_ignore_ascii_case("HUDI.exe.sha256") {
            sha_url = Some(a.browser_download_url.clone());
        }
    }

    let Some(exe_url) = exe_url else {
        return Ok(None);
    };

    let info = SelfUpdateInfo {
        tag: rel.tag_name.clone(),
        is_newer: is_newer_version(APP_VERSION, &rel.tag_name),
        notes: rel.body,
        exe_url,
        sha_url,
        html_url: if rel.html_url.is_empty() {
            format!("https://github.com/{HUDI_REPO}/releases")
        } else {
            rel.html_url
        },
    };

    Ok(Some(info))
}

pub fn install_self_update_and_stage(
    info: SelfUpdateInfo,
    tx: Sender<BgMessage>,
    ctx: egui::Context,
) {
    let key = "self:hudi".to_string();
    let _ = tx.send(BgMessage::TaskStarted {
        key: key.clone(),
        app_name: format!("HUDI {}", info.tag),
        stage: format!("Se descarcă actualizarea HUDI {} din GitHub...", info.tag),
    });
    ctx.request_repaint();

    let cur_exe = match std::env::current_exe() {
        Ok(p) => p,
        Err(e) => {
            let _ = tx.send(BgMessage::SelfUpdateFinished {
                success: false,
                message: format!("✗ Nu pot determina calea HUDI.exe: {e}"),
            });
            ctx.request_repaint();
            return;
        }
    };
    let Some(dir) = cur_exe.parent() else {
        let _ = tx.send(BgMessage::SelfUpdateFinished {
            success: false,
            message: "✗ Director părinte invalid pentru HUDI.exe.".into(),
        });
        ctx.request_repaint();
        return;
    };

    let tmp_path = dir.join("HUDI.update.tmp");
    let agent = build_https_agent(10, 300);

    let resp = match agent.get(&info.exe_url).call() {
        Ok(r) => r,
        Err(e) => {
            let _ = tx.send(BgMessage::SelfUpdateFinished {
                success: false,
                message: format!("✗ Eroare descărcare HUDI.exe: {e}"),
            });
            ctx.request_repaint();
            return;
        }
    };

    let total_bytes: Option<u64> = resp
        .header("Content-Length")
        .and_then(|s| s.parse::<u64>().ok())
        .filter(|&n| n > 0);

    let mut hasher = Sha256::new();
    {
        let mut reader = resp.into_reader();
        let mut out_file = match std::fs::File::create(&tmp_path) {
            Ok(f) => f,
            Err(e) => {
                let _ = tx.send(BgMessage::SelfUpdateFinished {
                    success: false,
                    message: format!("✗ Nu pot scrie în folderul curent ({}): {e}", dir.display()),
                });
                ctx.request_repaint();
                return;
            }
        };

        let mut buf = [0u8; 65536];
        let mut done: u64 = 0;
        let mut last_emit = std::time::Instant::now()
            .checked_sub(std::time::Duration::from_secs(1))
            .unwrap_or_else(std::time::Instant::now);

        loop {
            match reader.read(&mut buf) {
                Ok(0) => break,
                Ok(n) => {
                    if let Err(e) = out_file.write_all(&buf[..n]) {
                        let _ = std::fs::remove_file(&tmp_path);
                        let _ = tx.send(BgMessage::SelfUpdateFinished {
                            success: false,
                            message: format!("✗ Eroare scriere HUDI.update.tmp: {e}"),
                        });
                        ctx.request_repaint();
                        return;
                    }
                    hasher.update(&buf[..n]);
                    done += n as u64;
                    if last_emit.elapsed() >= std::time::Duration::from_millis(80) {
                        last_emit = std::time::Instant::now();
                        let mb = done as f64 / (1024.0 * 1024.0);
                        let (prog, stg) = if let Some(tot) = total_bytes {
                            let tot_mb = tot as f64 / (1024.0 * 1024.0);
                            let pct = (done as f32 / tot as f32).clamp(0.0, 1.0);
                            (
                                Some(pct),
                                format!(
                                    "⬇ Descărcare HUDI {}: {mb:.2} MB / {tot_mb:.2} MB ({:.0}%)",
                                    info.tag,
                                    pct * 100.0
                                ),
                            )
                        } else {
                            (None, format!("⬇ Descărcare HUDI {}: {mb:.2} MB...", info.tag))
                        };
                        let _ = tx.send(BgMessage::TaskUpdate {
                            key: key.clone(),
                            stage: stg,
                            progress: prog,
                            log_line: None,
                        });
                        ctx.request_repaint();
                    }
                }
                Err(e) => {
                    let _ = std::fs::remove_file(&tmp_path);
                    let _ = tx.send(BgMessage::SelfUpdateFinished {
                        success: false,
                        message: format!("✗ Conexiune întreruptă la descărcare: {e}"),
                    });
                    ctx.request_repaint();
                    return;
                }
            }
        }
    }

    let actual_sha = hasher.finalize_hex();

    // Verify SHA-256 against HUDI.exe.sha256 if attached to the GitHub Release
    if let Some(sha_url) = &info.sha_url {
        let _ = tx.send(BgMessage::TaskUpdate {
            key: key.clone(),
            stage: "🛡 Se verifică amprenta SHA-256 a actualizării...".into(),
            progress: Some(0.98),
            log_line: Some(format!("SHA-256 calculat: {actual_sha}")),
        });
        ctx.request_repaint();

        if let Ok(sresp) = agent.get(sha_url).call() {
            if let Ok(txt) = sresp.into_string() {
                let expected = txt
                    .split_whitespace()
                    .next()
                    .unwrap_or("")
                    .trim()
                    .to_ascii_lowercase();
                if !expected.is_empty() && expected != actual_sha {
                    let _ = std::fs::remove_file(&tmp_path);
                    let _ = tx.send(BgMessage::SelfUpdateFinished {
                        success: false,
                        message: format!(
                            "✗ Verificare SHA-256 eșuată! Așteptat {expected}, primit {actual_sha}."
                        ),
                    });
                    ctx.request_repaint();
                    return;
                }
            }
        }
    }

    // Atomic swap on Windows: rename running HUDI.exe -> HUDI.old.exe, then move HUDI.update.tmp -> HUDI.exe
    let mut old_exe = dir.join("HUDI.old.exe");
    if old_exe.exists() && std::fs::remove_file(&old_exe).is_err() {
        let ts = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(1);
        old_exe = dir.join(format!("HUDI.old.{ts}.exe"));
    }

    if let Err(e) = std::fs::rename(&cur_exe, &old_exe) {
        let _ = std::fs::remove_file(&tmp_path);
        let _ = tx.send(BgMessage::SelfUpdateFinished {
            success: false,
            message: format!("✗ Nu pot redenumi executabilul curent: {e}"),
        });
        ctx.request_repaint();
        return;
    }

    if let Err(e) = std::fs::rename(&tmp_path, &cur_exe) {
        let _ = std::fs::rename(&old_exe, &cur_exe);
        let _ = tx.send(BgMessage::SelfUpdateFinished {
            success: false,
            message: format!("✗ Nu pot muta noul HUDI.exe pe poziție: {e}"),
        });
        ctx.request_repaint();
        return;
    }

    let _ = tx.send(BgMessage::TaskFinished {
        key,
        app_name: format!("HUDI {}", info.tag),
        success: true,
        message: format!("✓ HUDI actualizat la {}! Repornire automată...", info.tag),
        installed_github: None,
    });
    let _ = tx.send(BgMessage::SelfUpdateFinished {
        success: true,
        message: format!("✓ HUDI {} instalat — repornire...", info.tag),
    });
    ctx.request_repaint();
}

pub fn relaunch_current_exe_and_close(ctx: &egui::Context) {
    if let Ok(cur_exe) = std::env::current_exe() {
        if Path::new(&cur_exe).exists() {
            let _ = Command::new(&cur_exe).spawn();
        }
    }
    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
}

// =============================================================================
// Dependency-free FIPS 180-4 SHA-256 implementation for cryptographic asset check
// =============================================================================
struct Sha256 {
    state: [u32; 8],
    buf: [u8; 64],
    buf_len: usize,
    total_bits: u64,
}

const K256: [u32; 64] = [
    0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5,
    0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174,
    0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da,
    0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967,
    0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85,
    0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
    0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
    0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
];

impl Sha256 {
    fn new() -> Self {
        Self {
            state: [
                0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a,
                0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19,
            ],
            buf: [0u8; 64],
            buf_len: 0,
            total_bits: 0,
        }
    }

    fn update(&mut self, mut data: &[u8]) {
        self.total_bits = self.total_bits.wrapping_add((data.len() as u64) * 8);
        if self.buf_len > 0 {
            let need = 64 - self.buf_len;
            if data.len() < need {
                self.buf[self.buf_len..self.buf_len + data.len()].copy_from_slice(data);
                self.buf_len += data.len();
                return;
            }
            self.buf[self.buf_len..64].copy_from_slice(&data[..need]);
            let block = self.buf;
            self.compress(&block);
            self.buf_len = 0;
            data = &data[need..];
        }
        while data.len() >= 64 {
            let mut block = [0u8; 64];
            block.copy_from_slice(&data[..64]);
            self.compress(&block);
            data = &data[64..];
        }
        if !data.is_empty() {
            self.buf[..data.len()].copy_from_slice(data);
            self.buf_len = data.len();
        }
    }

    fn finalize_hex(mut self) -> String {
        let bits = self.total_bits;
        self.buf[self.buf_len] = 0x80;
        self.buf_len += 1;
        if self.buf_len > 56 {
            for b in &mut self.buf[self.buf_len..64] {
                *b = 0;
            }
            let block = self.buf;
            self.compress(&block);
            self.buf_len = 0;
        }
        for b in &mut self.buf[self.buf_len..56] {
            *b = 0;
        }
        self.buf[56..64].copy_from_slice(&bits.to_be_bytes());
        let block = self.buf;
        self.compress(&block);

        let mut out = String::with_capacity(64);
        for word in self.state {
            out.push_str(&format!("{word:08x}"));
        }
        out
    }

    fn compress(&mut self, block: &[u8; 64]) {
        let mut w = [0u32; 64];
        for (i, chunk) in block.chunks_exact(4).enumerate() {
            w[i] = u32::from_be_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }

        let mut a = self.state[0];
        let mut b = self.state[1];
        let mut c = self.state[2];
        let mut d = self.state[3];
        let mut e = self.state[4];
        let mut f = self.state[5];
        let mut g = self.state[6];
        let mut h = self.state[7];

        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let temp1 = h
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(K256[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let temp2 = s0.wrapping_add(maj);

            h = g;
            g = f;
            f = e;
            e = d.wrapping_add(temp1);
            d = c;
            c = b;
            b = a;
            a = temp1.wrapping_add(temp2);
        }

        self.state[0] = self.state[0].wrapping_add(a);
        self.state[1] = self.state[1].wrapping_add(b);
        self.state[2] = self.state[2].wrapping_add(c);
        self.state[3] = self.state[3].wrapping_add(d);
        self.state[4] = self.state[4].wrapping_add(e);
        self.state[5] = self.state[5].wrapping_add(f);
        self.state[6] = self.state[6].wrapping_add(g);
        self.state[7] = self.state[7].wrapping_add(h);
    }
}
