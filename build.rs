use std::{env, error::Error, process::Command};

fn main() -> Result<(), Box<dyn Error>> {
    // SQLx embeds migrations in the binary. Track newly added files as well as edited SQL.
    println!("cargo:rerun-if-changed=migrations");
    println!("cargo:rerun-if-env-changed=RUSTC_BOOTSTRAP");

    // Dalek 4.1.3 only compiles its affected AVX-512 backend with cfg(nightly).
    // Cargo exposes its selected compiler and effective target flags to build scripts.
    let rustc = env::var_os("RUSTC").ok_or("Cargo did not provide the selected rustc")?;
    let version = Command::new(rustc)
        .args(["--version", "--verbose"])
        .output()?;
    if !version.status.success() || !stable_release(std::str::from_utf8(&version.stdout)?) {
        return Err("RUSTSEC-2026-0620: select a stable Rust compiler".into());
    }
    let flags = env::var_os("CARGO_ENCODED_RUSTFLAGS").unwrap_or_default();
    if env::var_os("RUSTC_BOOTSTRAP").is_some_and(|value| !value.is_empty())
        || enables_nightly(&flags.to_string_lossy())
    {
        return Err(
            "RUSTSEC-2026-0620: clear RUSTC_BOOTSTRAP and explicit nightly cfg flags".into(),
        );
    }
    Ok(())
}

fn stable_release(version: &str) -> bool {
    version
        .lines()
        .find_map(|line| line.strip_prefix("release: "))
        .is_some_and(|release| {
            release.split('.').count() == 3
                && release.split('.').all(|part| part.parse::<u32>().is_ok())
        })
}

fn enables_nightly(encoded: &str) -> bool {
    let mut flags = encoded.split('\x1f');
    while let Some(flag) = flags.next() {
        let cfg = if flag == "--cfg" {
            flags.next()
        } else {
            flag.strip_prefix("--cfg=")
        };
        if cfg.is_some_and(|value| value.trim() == "nightly") {
            return true;
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::{enables_nightly, stable_release};

    #[test]
    fn rejects_prerelease_compilers_and_missing_release() {
        assert!(stable_release("rustc sample\nrelease: 1.100.1\n"));
        assert!(!stable_release("release: 1.101.0-nightly\n"));
        assert!(!stable_release("release: 1.101.0-beta.1\n"));
        assert!(!stable_release("rustc sample\n"));
    }

    #[test]
    fn detects_both_nightly_cfg_spellings() {
        assert!(enables_nightly("--cfg\x1fnightly"));
        assert!(enables_nightly("-Copt-level=2\x1f--cfg=nightly"));
        assert!(!enables_nightly(""));
        assert!(!enables_nightly(
            r#"--cfg=curve25519_dalek_backend="serial""#
        ));
    }
}
