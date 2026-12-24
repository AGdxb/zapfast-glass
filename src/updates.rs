//! Self-update from GitHub releases, through fastframe-update.
//!
//! The crate checks for a newer release, refuses package-managed copies,
//! downloads and verifies the update against the publisher signature, and
//! hands it to a helper that installs it and rolls back if it does not start.
//! ZapFast keeps its names, its key, its proxy and its interface.

pub use fastframe_update::{
    CHECK_INTERVAL, DownloadState, Installation, Kind, Prepared, Release, Source, Unsupported,
    Updater,
};
use fastframe_update::{MacConfig, MacTarget, ReqwestTransport, UpdateConfig};

/// Custom: the GitHub repository of this build, `owner/name`: where its
/// releases are published and its updater looks for them. One line in
/// `glass/REPOSITORY`, so a copy of this build under another account only
/// changes that file and the key beside it.
pub const REPOSITORY: &str = include_str!("../glass/REPOSITORY").trim_ascii();

/// ZapFast's releases and the names its installations have had.
pub const CONFIG: UpdateConfig = UpdateConfig {
    // Cask and bundle names from before the rename. This also accepts
    // fastsapp-* marker files and `fastsapp <version>` answers, which no
    // release produces.
    legacy_names: &["fastsapp"],
    macos: MacConfig {
        bundle_ids: &["com.agdxb.zapfast-glass"],
        executable_names: &[],
        legacy_bundle_names: &["FastsApp.app"],
    },
    // Custom: this build updates itself from its own releases, which keep
    // its look, and trusts only what its own key signed (glass/build.sh
    // signs; the private half never enters the repository). The original
    // project's releases would replace it with the stock app.
    publisher_key: Some(include_str!("../glass/update-public-key.hex")),
    additional_publisher_keys: &[],
    // Built for Apple silicon only.
    mac_target: MacTarget::Arm64Only,
    ..UpdateConfig::new(REPOSITORY, "ZapFast", "zapfast", env!("CARGO_PKG_VERSION"))
};

/// An updater on the proxy-aware reqwest client.
pub fn updater() -> anyhow::Result<Updater> {
    crate::proxy::https_ready();
    let mut builder = reqwest::blocking::Client::builder();
    if let Some(proxy) = crate::proxy::reqwest_proxy() {
        builder = builder.proxy(proxy);
    }
    Ok(Updater::new(CONFIG, ReqwestTransport::new(builder)?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn update_config_is_valid() {
        CONFIG.validate().unwrap();
        assert_eq!(CONFIG.current_version, env!("CARGO_PKG_VERSION"));
        assert_eq!(CONFIG.slug, "zapfast");
    }

    /// Custom: this build looks for its own releases, never the original
    /// project's, and carries its own key.
    #[test]
    fn this_build_updates_from_its_own_repository_with_its_own_key() {
        assert_ne!(CONFIG.repository, "crmne/zapfast");
        assert_eq!(CONFIG.repository, REPOSITORY);
        let (owner, name) = REPOSITORY.split_once('/').expect("owner/name");
        assert!(!owner.is_empty() && !name.is_empty() && !name.contains(char::is_whitespace));
        let key = CONFIG.publisher_key.expect("a publisher key").trim();
        assert_eq!(key.len(), 64);
        assert_ne!(
            key,
            include_str!("../assets/update-public-key.hex").trim(),
            "the original project's key signs nothing this build installs"
        );
        assert!(CONFIG.additional_publisher_keys.is_empty());
        assert_eq!(CONFIG.mac_target, MacTarget::Arm64Only);
    }

    /// Custom: asks GitHub what a much older copy of this build would be
    /// offered, and checks it as that copy would before installing: the
    /// newest release's checksums are signed by the key this build carries
    /// and list the disk image for this Mac. The release workflow runs it
    /// right after publishing, with the version it expects to find.
    #[test]
    #[ignore = "asks GitHub for this build's newest published release"]
    fn an_older_copy_would_take_the_published_release() {
        let older = UpdateConfig {
            current_version: "0.0.1",
            ..CONFIG
        };
        // As `updater` does: the client has no way to speak HTTPS before this.
        crate::proxy::https_ready();
        // GitHub answers few questions an hour from an address many share,
        // as a workflow's machine does; with the workflow's token it answers.
        let mut builder = reqwest::blocking::Client::builder();
        if let Ok(token) = std::env::var("GH_TOKEN") {
            let mut headers = reqwest::header::HeaderMap::new();
            headers.insert(
                reqwest::header::AUTHORIZATION,
                format!("Bearer {token}").parse().expect("a token"),
            );
            builder = builder.default_headers(headers);
        }
        let updater = Updater::new(older, ReqwestTransport::new(builder).unwrap());
        let release = updater
            .check()
            .expect("GitHub answers")
            .expect("a published release");
        if let Ok(expected) = std::env::var("GLASS_EXPECT_VERSION") {
            assert_eq!(release.version, expected);
        }
        updater
            .verify(&release)
            .expect("signed by this build's key, with this Mac's download");
    }

    #[test]
    fn the_updater_starts_on_github() {
        assert!(updater().unwrap().source().is_github());
    }
}
