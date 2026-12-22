//! Die öffentliche Release-Liste wird nur nach ausdrücklicher Auswahl gelesen.
//! Sie liefert Versionsnummern. Alle Downloadadressen entstehen in der App.

use std::time::Duration;

use gametunnel_core::config::{ConfigDir, load_toml, save_toml};
use semver::Version;
use serde::{Deserialize, Serialize};

use super::{CHECK_TIMEOUT, CommandError};

const RELEASES_API: &str = "https://api.github.com/repos/iannikde/gametunnel/releases?per_page=30";
const MAX_LIST_BYTES: usize = 2 * 1024 * 1024;

#[derive(Default, Deserialize, Serialize)]
struct Preferences {
    experimental: bool,
}

pub fn enabled(dir: &ConfigDir) -> Result<bool, CommandError> {
    load_toml::<Preferences>(&dir.path().join("updates.toml"))
        .map(|p| p.experimental)
        .map_err(|_| CommandError::failed("Die Update-Einstellung konnte nicht gelesen werden."))
}

pub fn set_enabled(dir: &ConfigDir, experimental: bool) -> Result<(), CommandError> {
    save_toml(
        &dir.path().join("updates.toml"),
        &Preferences { experimental },
    )
    .map_err(|_| CommandError::failed("Die Update-Einstellung konnte nicht gespeichert werden."))
}

pub fn stable(version: &Version) -> bool {
    version.pre.is_empty() && version.build.is_empty()
}

pub fn experimental(version: &Version) -> bool {
    version.build.is_empty()
        && version
            .pre
            .as_str()
            .strip_prefix("experimental.")
            .is_some_and(|number| {
                !number.starts_with('0')
                    && !number.is_empty()
                    && number.bytes().all(|b| b.is_ascii_digit())
            })
}

pub fn eligible(current: &Version, next: &Version, opt_in: bool) -> bool {
    next > current && (stable(next) || (opt_in && experimental(next)))
}

#[derive(Deserialize)]
struct Release {
    tag_name: String,
    prerelease: bool,
    draft: bool,
}

fn select(list: &[Release], current: &Version, latest: &Version) -> Option<Version> {
    list.iter()
        .filter(|item| item.prerelease && !item.draft)
        .filter_map(|item| Version::parse(item.tag_name.strip_prefix('v')?).ok())
        .filter(|version| experimental(version) && version > current && version > latest)
        .max()
}

/// Ein nicht erreichbarer oder gedrosselter Zusatzkanal verhindert kein
/// reguläres Update. Die Oberfläche kennt diesen Fall getrennt vom leeren Kanal.
pub async fn latest_experimental(
    current: &Version,
    latest: &Version,
) -> Result<Option<Version>, ()> {
    let mut response = reqwest::Client::builder()
        .https_only(true)
        .redirect(reqwest::redirect::Policy::none())
        .timeout(CHECK_TIMEOUT)
        .connect_timeout(Duration::from_secs(8))
        .user_agent(concat!("GameTunnel/", env!("CARGO_PKG_VERSION")))
        .build()
        .map_err(|_| ())?
        .get(RELEASES_API)
        .header("Accept", "application/vnd.github+json")
        .send()
        .await
        .map_err(|_| ())?;
    if !response.status().is_success() {
        return Err(());
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|_| ())? {
        if bytes.len() + chunk.len() > MAX_LIST_BYTES {
            return Err(());
        }
        bytes.extend_from_slice(&chunk);
    }
    let releases: Vec<Release> = serde_json::from_slice(&bytes).map_err(|_| ())?;
    Ok(select(&releases, current, latest))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn version(value: &str) -> Version {
        Version::parse(value).unwrap()
    }

    #[test]
    fn experimental_is_opt_in_and_never_a_downgrade() {
        let current = version("0.3.0");
        let next = version("0.3.1-experimental.1");
        let stable = version("0.3.1");
        assert!(!eligible(&current, &next, false));
        assert!(eligible(&current, &next, true));
        for enabled in [false, true] {
            assert!(!eligible(&next, &current, enabled));
            assert!(!eligible(&stable, &next, enabled));
            assert!(!eligible(&next, &next, enabled));
            assert!(eligible(&next, &stable, enabled));
            for other in [
                "0.4.0-beta.1",
                "0.4.0-experimental.0",
                "0.4.0-experimental.2.1",
                "0.4.0-experimental.2+local",
                "0.4.0+build",
            ] {
                assert!(!eligible(&current, &version(other), enabled));
            }
        }
    }

    #[test]
    fn release_list_is_filtered_and_sorted_by_semver() {
        let list: Vec<Release> = serde_json::from_str(
            r#"[
            {"tag_name":"v3.0.0-experimental.1","draft":true,"prerelease":true},
            {"tag_name":"v2.0.0-experimental.1","draft":false,"prerelease":false},
            {"tag_name":"v9.0.0","draft":false,"prerelease":true},
            {"tag_name":"v5.0.0-beta.3","draft":false,"prerelease":true},
            {"tag_name":"v0.3.1-experimental.10","draft":false,"prerelease":true},
            {"tag_name":"v0.3.1-experimental.9","draft":false,"prerelease":true}
        ]"#,
        )
        .unwrap();
        let v = version("0.3.0");
        let exp = version("0.3.1-experimental.10");
        assert_eq!(select(&list, &v, &v), Some(exp.clone()));
        assert_eq!(select(&list, &exp, &v), None);
        assert_eq!(select(&list, &v, &version("0.3.1")), None);
    }
}
