//! Records which commit the program is built from (`STIX_COMMIT`, with `-dirty` for
//! uncommitted changes) and that commit's date (`STIX_COMMIT_DATE`), for `--version`
//! and the About page. A build from a source package with no git sets both from the
//! environment, or gets `unknown`. The same as Magvault's.

use std::path::Path;

fn main() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    for f in [".git/HEAD", ".git/index"] {
        println!("cargo:rerun-if-changed={}", root.join(f).display());
    }
    println!("cargo:rerun-if-env-changed=STIX_COMMIT");
    println!("cargo:rerun-if-env-changed=STIX_COMMIT_DATE");
    let git = |args: &[&str]| {
        std::process::Command::new("git")
            .args(args)
            .current_dir(root)
            .output()
            .ok()
            .filter(|o| o.status.success())
            .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
            .filter(|s| !s.is_empty())
    };
    let commit = std::env::var("STIX_COMMIT")
        .ok()
        .or_else(|| git(&["describe", "--always", "--dirty", "--abbrev=7", "--exclude=*"]))
        .unwrap_or_else(|| "unknown".into());
    let date = std::env::var("STIX_COMMIT_DATE")
        .ok()
        .or_else(|| git(&["log", "-1", "--format=%cs"]))
        .unwrap_or_else(|| "unknown".into());
    println!("cargo:rustc-env=STIX_COMMIT={commit}");
    println!("cargo:rustc-env=STIX_COMMIT_DATE={date}");
}
