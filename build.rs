// Build script: embeds the Windows icon/version resource AND the house build stamp.
//
// Stamp standard: _agent-commons/reference/build-stamp-standard.md
//   stamp = "v<version> <emoji> <CODEWORD> · <shortSha> · <date>"
// Derivation is deterministic from the 40-hex commit SHA (emoji from sha[0:8] % 128,
// codeword from sha[8:16] % 1024) and is byte-identical to the reference Python/JS ports.
use std::path::{Path, PathBuf};
use std::process::Command;

/// Frozen, ordered 128-entry emoji list from the standard (do not edit).
const EMOJIS: [&str; 128] = [
    "🦑", "🐙", "🦐", "🦀", "🐡", "🐠", "🐟", "🐬", "🐳", "🐋", "🦈", "🐊", "🐢", "🦎", "🐍", "🦖",
    "🦕", "🐉", "🦩", "🦚", "🦜", "🦉", "🦅", "🐧", "🐦", "🐤", "🦆", "🦢", "🕊", "🦇", "🐺", "🦊",
    "🦝", "🐱", "🦁", "🐯", "🐴", "🦄", "🦓", "🦌", "🐮", "🐷", "🐗", "🐫", "🦙", "🦒", "🐘", "🦏",
    "🐭", "🐹", "🐰", "🐿", "🦔", "🦥", "🦦", "🦨", "🐾", "🦋", "🐌", "🐛", "🐜", "🐝", "🐞", "🦗",
    "🌵", "🌲", "🌳", "🌴", "🌱", "🍀", "🍁", "🍄", "🌰", "🦂", "🌸", "🌼", "🌻", "🌙", "⭐", "🔥",
    "❄", "🌈", "💧", "🌊", "⚡", "☄", "🪐", "🌍", "🍎", "🍊", "🍋", "🍉", "🍇", "🍓", "🍒", "🍑",
    "🥝", "🍍", "🥥", "🌽", "🥕", "🥭", "🌶", "🧀", "🍰", "🍩", "🍪", "🍫", "🍬", "🍭", "☕", "🍵",
    "⚓", "🚀", "🛸", "🎈", "🎲", "🧭", "🔑", "💎", "🔔", "🎁", "🪁", "🎯", "🧩", "🎸", "🎺", "🥁",
];

const WORD_LIST_TXT: &str = include_str!("tools/build_stamp/bip39-1024.txt");

struct Stamp {
    sha: String,
    short: String,
    date: String,
    emoji: String,
    codeword: String,
    stamp: String,
}

fn git(cwd: &Path, args: &[&str]) -> Option<String> {
    let out = Command::new("git").args(args).current_dir(cwd).output().ok()?;
    if !out.status.success() {
        return None;
    }
    let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
    if s.is_empty() {
        None
    } else {
        Some(s)
    }
}

/// Pull a `"key": "value"` string out of the flat build-stamp.json written by this script.
fn read_json_field(text: &str, key: &str) -> Option<String> {
    let needle = format!("\"{key}\"");
    for line in text.lines() {
        let t = line.trim();
        if let Some(rest) = t.strip_prefix(&needle) {
            let rest = rest.trim_start().strip_prefix(':')?.trim().trim_end_matches(',');
            let v = rest.trim_matches('"').to_string();
            if !v.is_empty() {
                return Some(v);
            }
        }
    }
    None
}

fn is_ancestor_or_same(cwd: &Path, sha: &str) -> bool {
    match Command::new("git")
        .args(["merge-base", "--is-ancestor", sha, "HEAD"])
        .current_dir(cwd)
        .status()
    {
        Ok(st) => st.success(),
        // No git available (archive build): trust the committed stamp file.
        Err(_) => true,
    }
}

fn derive(sha: &str, date: &str, version: &str) -> Option<Stamp> {
    let full = sha.to_lowercase();
    if full.len() != 40 || !full.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    let words: Vec<&str> = WORD_LIST_TXT.lines().map(|l| l.trim()).filter(|l| !l.is_empty()).collect();
    if words.len() != 1024 {
        return None;
    }
    let ei = usize::from_str_radix(&full[0..8], 16).ok()? % EMOJIS.len();
    let wi = usize::from_str_radix(&full[8..16], 16).ok()? % words.len();
    let emoji = EMOJIS[ei].to_string();
    let codeword = words[wi].to_uppercase();
    let short = full[0..6].to_string();
    let prefix = if version.trim().is_empty() {
        String::new()
    } else {
        format!("v{} ", version.trim())
    };
    let stamp = format!("{prefix}{emoji} {codeword} · {short} · {date}");
    Some(Stamp { sha: full, short, date: date.to_string(), emoji, codeword, stamp })
}

fn parse_version(s: &str) -> u64 {
    let mut parts = s.split('.').map(|p| p.trim().parse::<u64>().unwrap_or(0));
    let major = parts.next().unwrap_or(0) & 0xffff;
    let minor = parts.next().unwrap_or(0) & 0xffff;
    let patch = parts.next().unwrap_or(0) & 0xffff;
    (major << 48) | (minor << 32) | (patch << 16)
}

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=assets/icon.ico");
    println!("cargo:rerun-if-changed=Cargo.toml");
    println!("cargo:rerun-if-changed=tools/build_stamp/bip39-1024.txt");
    // Re-derive the stamp when the checked-out commit changes.
    println!("cargo:rerun-if-changed=.git/HEAD");
    println!("cargo:rerun-if-changed=.git/refs/heads/main");
    println!("cargo:rerun-if-env-changed=MATRIXRAIN_STAMP_SHA");

    let manifest = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap_or_else(|_| ".".into()));
    let version = std::env::var("CARGO_PKG_VERSION").unwrap_or_default();
    let json_path = manifest.join("build-stamp.json");

    // Resolution order:
    //  1. MATRIXRAIN_STAMP_SHA env override (CI / explicit release sha)
    //  2. existing build-stamp.json whose version matches Cargo.toml and whose sha is an
    //     ancestor of HEAD (or is HEAD): stamps a release even after the stamp file itself was
    //     committed, so rebuilds of the same release keep the same stamp
    //  3. derive from git HEAD and write build-stamp.json (the standard's generator behaviour)
    let mut picked: Option<(String, String, bool)> = None; // (sha, date, write_json)
    if let Ok(s) = std::env::var("MATRIXRAIN_STAMP_SHA") {
        let s = s.trim().to_lowercase();
        if s.len() == 40 {
            let date = git(&manifest, &["show", "-s", "--format=%cd", "--date=short", &s]).unwrap_or_default();
            if !date.is_empty() {
                picked = Some((s, date, true));
            }
        }
    }
    if picked.is_none() {
        if let Ok(txt) = std::fs::read_to_string(&json_path) {
            let psha = read_json_field(&txt, "sha").unwrap_or_default();
            let pdate = read_json_field(&txt, "date").unwrap_or_default();
            let pver = read_json_field(&txt, "version").unwrap_or_default();
            if psha.len() == 40 && !pdate.is_empty() && pver == version && is_ancestor_or_same(&manifest, &psha) {
                picked = Some((psha, pdate, false));
            }
        }
    }
    if picked.is_none() {
        if let Some(sha) = git(&manifest, &["rev-parse", "HEAD"]) {
            let date = git(&manifest, &["show", "-s", "--format=%cd", "--date=short", "HEAD"]).unwrap_or_default();
            if !date.is_empty() {
                picked = Some((sha.to_lowercase(), date, true));
            }
        }
    }

    let stamp = picked
        .as_ref()
        .and_then(|(sha, date, _)| derive(sha, date, &version));
    let stamp_text = stamp.as_ref().map(|s| s.stamp.clone()).unwrap_or_else(|| "dev/unknown".to_string());
    if let (Some(st), Some((_, _, true))) = (&stamp, &picked) {
        let json = format!(
            "{{\n  \"sha\": \"{}\",\n  \"shortSha\": \"{}\",\n  \"date\": \"{}\",\n  \"version\": \"{}\",\n  \"emoji\": \"{}\",\n  \"codeword\": \"{}\",\n  \"stamp\": \"{}\"\n}}\n",
            st.sha, st.short, st.date, version, st.emoji, st.codeword, st.stamp
        );
        let _ = std::fs::write(&json_path, json);
    }
    println!("cargo:rustc-env=MATRIXRAIN_STAMP={stamp_text}");
    println!("cargo:rustc-env=MATRIXRAIN_STAMP_SHORT={}", stamp.as_ref().map(|s| s.short.clone()).unwrap_or_default());
    println!("cargo:rustc-env=MATRIXRAIN_STAMP_DATE={}", stamp.as_ref().map(|s| s.date.clone()).unwrap_or_default());
    println!("cargo:rustc-env=MATRIXRAIN_STAMP_SHA={}", stamp.as_ref().map(|s| s.sha.clone()).unwrap_or_default());

    #[cfg(windows)]
    {
        let v = parse_version(&version);
        let mut res = winresource::WindowsResource::new();
        res.set_icon("assets/icon.ico");
        res.set("ProductName", "MatrixRain");
        res.set("FileDescription", "MatrixRain screensaver");
        res.set("OriginalFilename", "MatrixRain.scr");
        res.set("InternalName", "MatrixRain");
        res.set("CompanyName", "Grayson Chalmers");
        res.set("LegalCopyright", "Copyright (c) 2026 Grayson Chalmers");
        res.set("Comments", "Fast GPU-instanced Matrix rain screensaver");
        res.set("FileVersion", &version);
        res.set("ProductVersion", &stamp_text);
        res.set_version_info(winresource::VersionInfo::FILEVERSION, v);
        res.set_version_info(winresource::VersionInfo::PRODUCTVERSION, v);
        if let Err(e) = res.compile() {
            println!("cargo:warning=winresource failed: {e}");
        }
    }
}
