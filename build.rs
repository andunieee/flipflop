//! The version comes from the git tags, never from Cargo.toml:
//! - `FLIPFLOP_VERSION`: `git describe`, so `0.2.5` on the tag `v0.2.5` and `0.2.5-8-g208d396` past it;
//! - `FLIPFLOP_RELEASE`: the last `v*` tag, `0.2.5` in both cases (the guest page of that release).
//!
//! Without git or a tag both are `0.0.0`.

use std::{path::Path, process::Command};

fn git(args: &[&str]) -> Option<String> {
    let out = Command::new("git").args(args).output().ok()?;
    if !out.status.success() {
        return None;
    }
    Some(String::from_utf8(out.stdout).ok()?.trim().to_owned())
}

fn version(args: &[&str]) -> String {
    let mut describe = vec!["describe", "--tags", "--match", "v[0-9]*"];
    describe.extend(args);
    git(&describe)
        .and_then(|tag| tag.strip_prefix('v').map(str::to_owned))
        .unwrap_or_else(|| "0.0.0".to_owned())
}

fn main() {
    println!("cargo:rustc-env=FLIPFLOP_VERSION={}", version(&[]));
    println!(
        "cargo:rustc-env=FLIPFLOP_RELEASE={}",
        version(&["--abbrev=0"])
    );

    // Again when a commit or a tag is made, or another branch checked out.
    let mut watch = vec![
        "HEAD".to_owned(),
        "refs/tags".to_owned(),
        "packed-refs".to_owned(),
    ];
    watch.extend(git(&["symbolic-ref", "-q", "HEAD"]));
    for name in watch {
        if let Some(path) = git(&["rev-parse", "--git-path", &name])
            && Path::new(&path).exists()
        {
            println!("cargo:rerun-if-changed={path}");
        }
    }
}
