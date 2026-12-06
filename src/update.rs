//! Whether a newer release is out, from GitHub's releases.

use std::{sync::Arc, time::Duration};

use anyhow::{Context, Result};

/// Where the releases are, to download a newer one.
pub const RELEASES_PAGE: &str = "https://github.com/andunieee/flipflop/releases";
const LATEST_RELEASE: &str = "https://api.github.com/repos/andunieee/flipflop/releases/latest";
/// The release this build comes from (see build.rs).
const RELEASE: &str = env!("FLIPFLOP_RELEASE");

/// An HTTP client that trusts webpki's roots (so Android needs no platform verifier).
pub(crate) fn client(timeout: Duration) -> Result<reqwest::Client> {
    let tls = rustls::ClientConfig::builder_with_provider(Arc::new(
        rustls::crypto::ring::default_provider(),
    ))
    .with_safe_default_protocol_versions()?
    .with_root_certificates(rustls::RootCertStore {
        roots: webpki_roots::TLS_SERVER_ROOTS.to_vec(),
    })
    .with_no_client_auth();
    Ok(reqwest::Client::builder()
        .tls_backend_preconfigured(tls)
        .connect_timeout(Duration::from_secs(15))
        .timeout(timeout)
        .build()?)
}

/// The latest release's version (`0.3.1`), if it is newer than this build's.
pub async fn newer_release() -> Result<Option<String>> {
    let body = client(Duration::from_secs(30))?
        .get(LATEST_RELEASE)
        // GitHub's API turns away requests without one.
        .header("User-Agent", concat!("flipflop/", env!("FLIPFLOP_VERSION")))
        .header("Accept", "application/vnd.github+json")
        .send()
        .await
        .context("cannot reach GitHub")?
        .error_for_status()?
        .bytes()
        .await?;
    let latest: serde_json::Value = serde_json::from_slice(&body)?;
    let tag = latest["tag_name"]
        .as_str()
        .context("no tag in the latest release")?;
    let version = tag.strip_prefix('v').unwrap_or(tag);
    Ok(newer(version, RELEASE).then(|| version.to_owned()))
}

/// `latest` is a later version than `current` (both `x.y.z`). A build without a tag (`0.0.0`) knows
/// no release to compare with.
fn newer(latest: &str, current: &str) -> bool {
    let parse = |v: &str| -> Option<Vec<u64>> { v.split('.').map(|n| n.parse().ok()).collect() };
    match (parse(latest), parse(current)) {
        (Some(latest), Some(current)) => current != [0, 0, 0] && latest > current,
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_compare_as_numbers() {
        assert!(newer("0.3.1", "0.3.0"));
        assert!(newer("0.10.0", "0.9.4"));
        assert!(!newer("0.3.0", "0.3.0"));
        assert!(!newer("0.2.5", "0.3.0"));
        assert!(!newer("0.3.1", "0.0.0"));
        assert!(!newer("nightly", "0.3.0"));
    }
}
