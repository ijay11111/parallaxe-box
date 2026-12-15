//! Capture compile-time release tag and short git commit hash for About / CLI / Web surfaces.
//! Offline-safe: falls back to `"unknown"` when git metadata is absent (e.g. source tarballs).

use std::path::Path;
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-env-changed=PARALLAXE_BUILD_COMMIT");
    println!("cargo:rerun-if-env-changed=PARALLAXE_RELEASE_TAG");

    let git_head = Path::new("../../.git/HEAD");
    if git_head.exists() {
        println!("cargo:rerun-if-changed=../../.git/HEAD");
        if let Ok(head_text) = std::fs::read_to_string(git_head) {
            if let Some(ref_path) = head_text.trim().strip_prefix("ref: ") {
                let ref_file = Path::new("../../.git").join(ref_path);
                if ref_file.exists() {
                    println!("cargo:rerun-if-changed={}", ref_file.display());
                }
            }
        }
    }

    let commit = std::env::var("PARALLAXE_BUILD_COMMIT")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .or_else(|| {
            Command::new("git")
                .args(["rev-parse", "--short", "HEAD"])
                .output()
                .ok()
                .filter(|out| out.status.success())
                .and_then(|out| String::from_utf8(out.stdout).ok())
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
        })
        .unwrap_or_else(|| "unknown".to_string());

    let release_tag = std::env::var("PARALLAXE_RELEASE_TAG")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| "v0.1.0-beta.3".to_string());

    println!("cargo:rustc-env=PARALLAXE_BUILD_COMMIT={commit}");
    println!("cargo:rustc-env=PARALLAXE_RELEASE_TAG={release_tag}");
}
