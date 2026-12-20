use anyhow::{Context, Result, ensure};
use semver::Version;
use serde::Deserialize;
use std::cmp::Ordering;
#[cfg(windows)]
use std::time::Duration;
#[cfg(windows)]
use ureq::{
    Agent,
    tls::{RootCerts, TlsConfig, TlsProvider},
};

const REPOSITORY: &str = "https://github.com/Jordessey/SCTA";
#[cfg(windows)]
const LATEST_RELEASE: &str = "https://api.github.com/repos/Jordessey/SCTA/releases/latest";
const INSTALLER_NAME: &str = "SCTA-Setup-windows-x64.exe";
const MAX_INSTALLER_BYTES: u64 = 64 * 1024 * 1024;
#[cfg(windows)]
pub const RELEASES: &str = "https://github.com/Jordessey/SCTA/releases";

#[derive(Deserialize)]
struct PublishedRelease {
    tag_name: String,
    draft: bool,
    prerelease: bool,
    assets: Vec<Asset>,
}

#[derive(Deserialize)]
struct Asset {
    name: String,
    state: String,
    size: u64,
    digest: Option<String>,
}

pub enum Check {
    NoStableRelease,
    Current,
    Available(Release),
}

pub struct Release {
    pub tag: String,
    pub installer: Option<Installer>,
}

impl Release {
    pub fn notes_url(&self) -> String {
        format!("{REPOSITORY}/releases/tag/{}", self.tag)
    }
}

#[derive(Clone)]
pub struct Installer {
    tag: String,
    size: u64,
    digest: [u8; 32],
}

#[cfg(windows)]
fn agent(timeout: Duration, max_redirects: u32) -> Agent {
    Agent::config_builder()
        .https_only(true)
        .max_redirects(max_redirects)
        .timeout_global(Some(timeout))
        .user_agent("SCTA update checker")
        .tls_config(
            TlsConfig::builder()
                .provider(TlsProvider::NativeTls)
                .root_certs(RootCerts::PlatformVerifier)
                .build(),
        )
        .build()
        .into()
}

#[cfg(windows)]
pub fn check() -> Result<Check> {
    let response = match agent(Duration::from_secs(12), 0)
        .get(LATEST_RELEASE)
        .header("Accept", "application/vnd.github+json")
        .header("X-GitHub-Api-Version", "2022-11-28")
        .call()
    {
        Ok(response) => response,
        Err(ureq::Error::StatusCode(404)) => return Ok(Check::NoStableRelease),
        Err(error) => return Err(error).context("Could not check GitHub Releases"),
    };
    ensure!(response.status().is_success(), "Unexpected GitHub response");
    let release = serde_json::from_reader(
        response
            .into_body()
            .into_with_config()
            .limit(1024 * 1024)
            .reader(),
    )
    .context("Could not read the SCTA release")?;
    let current = Version::parse(env!("CARGO_PKG_VERSION"))?;
    compare_release(release, &current)
}

fn compare_release(release: PublishedRelease, current: &Version) -> Result<Check> {
    if release.draft || release.prerelease {
        return Ok(Check::NoStableRelease);
    }
    let tag = release.tag_name;
    let version = Version::parse(tag.strip_prefix('v').unwrap_or(&tag))
        .context("The published SCTA tag is not a version")?;
    if !version.pre.is_empty() {
        return Ok(Check::NoStableRelease);
    }
    if version.cmp_precedence(current) != Ordering::Greater {
        return Ok(Check::Current);
    }

    let installer = release
        .assets
        .into_iter()
        .find(|asset| {
            asset.name == INSTALLER_NAME
                && asset.state == "uploaded"
                && (1..=MAX_INSTALLER_BYTES).contains(&asset.size)
        })
        .and_then(|asset| {
            let mut digest = [0; 32];
            hex::decode_to_slice(asset.digest?.strip_prefix("sha256:")?, &mut digest).ok()?;
            Some(Installer {
                tag: tag.clone(),
                size: asset.size,
                digest,
            })
        });
    Ok(Check::Available(Release { tag, installer }))
}

#[cfg(any(windows, test))]
impl Installer {
    fn url(&self) -> String {
        format!(
            "{REPOSITORY}/releases/download/{}/{INSTALLER_NAME}",
            self.tag
        )
    }

    fn write_verified(
        &self,
        input: impl std::io::Read,
        mut output: impl std::io::Write,
    ) -> Result<()> {
        use sha2::{Digest, Sha256};
        use std::io::Read;

        let mut reader = input.take(self.size + 1);
        let mut hash = Sha256::new();
        let mut size = 0;
        let mut buffer = [0; 32 * 1024];
        loop {
            let n = reader.read(&mut buffer)?;
            if n == 0 {
                break;
            }
            size += n as u64;
            ensure!(
                size <= self.size,
                "The installer exceeds its published size"
            );
            let bytes = &buffer[..n];
            output.write_all(bytes)?;
            hash.update(bytes);
        }
        ensure!(size == self.size, "The installer download is incomplete");
        ensure!(
            <[u8; 32]>::from(hash.finalize()) == self.digest,
            "The installer checksum differs from GitHub Releases"
        );
        Ok(())
    }
}

#[cfg(windows)]
impl Installer {
    pub fn download(&self) -> Result<std::path::PathBuf> {
        let response = agent(Duration::from_secs(120), 5)
            .get(&self.url())
            .call()
            .context("Could not download the Windows installer")?;
        ensure!(
            response.status().is_success(),
            "Unexpected download response"
        );
        let user_dirs = directories::UserDirs::new().context("Could not locate Downloads")?;
        let downloads = user_dirs
            .download_dir()
            .context("Could not locate Downloads")?;
        self.stage(response.into_body().into_reader(), downloads)
    }

    fn stage(
        &self,
        input: impl std::io::Read,
        downloads: &std::path::Path,
    ) -> Result<std::path::PathBuf> {
        use std::{fs, io::Write};

        let directory = tempfile::Builder::new()
            .prefix(&format!("SCTA {} - ", self.tag))
            .tempdir_in(downloads)
            .context("Could not create a folder in Downloads")?;
        let path = directory.path().join(INSTALLER_NAME);
        let mut temporary = tempfile::NamedTempFile::new_in(directory.path())?;
        self.write_verified(input, &mut temporary)?;
        temporary.as_file().sync_all()?;

        // Mark the downloaded executable as Internet content before asking the
        // Windows shell to open it, just as a browser download would.
        let mut zone = temporary.path().as_os_str().to_os_string();
        zone.push(":Zone.Identifier");
        fs::File::create(zone)
            .context("Could not mark the installer as Internet content")?
            .write_all(
                format!("[ZoneTransfer]\r\nZoneId=3\r\nHostUrl={}\r\n", self.url()).as_bytes(),
            )?;
        temporary.persist_noclobber(path)?;
        Ok(directory.keep())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn release(tag: &str, draft: bool, prerelease: bool, digest: Option<&str>) -> PublishedRelease {
        serde_json::from_value(json!({
            "tag_name": tag,
            "draft": draft,
            "prerelease": prerelease,
            "assets": [{
                "name": INSTALLER_NAME,
                "state": "uploaded",
                "size": 3,
                "digest": digest,
            }],
        }))
        .unwrap()
    }

    #[test]
    fn offers_only_newer_stable_versions() {
        let current = Version::parse("0.3.0").unwrap();
        for tag in ["v0.2.9", "v0.3.0", "v0.3.0+build.2"] {
            assert!(matches!(
                compare_release(release(tag, false, false, None), &current).unwrap(),
                Check::Current
            ));
        }
        for (tag, draft, prerelease) in [
            ("v0.4.0", true, false),
            ("v0.4.0", false, true),
            ("v0.4.0-rc.1", false, false),
        ] {
            assert!(matches!(
                compare_release(release(tag, draft, prerelease, None), &current).unwrap(),
                Check::NoStableRelease
            ));
        }
        assert!(compare_release(release("../installer", false, false, None), &current).is_err());
        assert!(matches!(
            compare_release(release("v0.10.0", false, false, None), &current).unwrap(),
            Check::Available(_)
        ));
    }

    #[test]
    fn checks_asset_metadata_and_installer_bytes() {
        let current = Version::parse("0.3.0").unwrap();
        let digest = "sha256:ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
        let Check::Available(update) =
            compare_release(release("v0.4.0", false, false, Some(digest)), &current).unwrap()
        else {
            panic!("expected a newer release");
        };
        assert_eq!(
            update.notes_url(),
            format!("{REPOSITORY}/releases/tag/v0.4.0")
        );
        let installer = update.installer.unwrap();
        assert_eq!(
            installer.url(),
            format!("{REPOSITORY}/releases/download/v0.4.0/{INSTALLER_NAME}")
        );
        let mut output = Vec::new();
        installer.write_verified(&b"abc"[..], &mut output).unwrap();
        assert_eq!(output, b"abc");
        for input in [&b"ab"[..], &b"abcd"[..], &b"xyz"[..]] {
            assert!(installer.write_verified(input, Vec::new()).is_err());
        }

        let mut unavailable = release("v0.4.0", false, false, Some(digest));
        unavailable.assets[0].state = "new".to_owned();
        assert!(matches!(
            compare_release(unavailable, &current).unwrap(),
            Check::Available(Release {
                installer: None,
                ..
            })
        ));
        assert!(matches!(
            compare_release(
                release("v0.4.0", false, false, Some("sha256:bad")),
                &current
            )
            .unwrap(),
            Check::Available(Release {
                installer: None,
                ..
            })
        ));
    }

    #[cfg(windows)]
    #[test]
    fn exposes_only_complete_downloads_with_the_windows_zone_marker() {
        let downloads = tempfile::tempdir().unwrap();
        let installer = Installer {
            tag: "v0.4.0".into(),
            size: 3,
            digest: <sha2::Sha256 as sha2::Digest>::digest(b"abc").into(),
        };
        assert!(installer.stage(&b"bad"[..], downloads.path()).is_err());
        assert!(downloads.path().read_dir().unwrap().next().is_none());

        let folder = installer.stage(&b"abc"[..], downloads.path()).unwrap();
        let path = folder.join(INSTALLER_NAME);
        assert_eq!(std::fs::read(&path).unwrap(), b"abc");
        let mut zone = path.into_os_string();
        zone.push(":Zone.Identifier");
        assert!(std::fs::read_to_string(zone).unwrap().contains("ZoneId=3"));
    }
}
