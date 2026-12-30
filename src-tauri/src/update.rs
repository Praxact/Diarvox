//! Update checks: compares this build's version with the release-published
//! `latest.json` manifest and returns the direct download for this platform.

use std::collections::BTreeMap;
use std::time::Duration;

use futures_util::StreamExt;
use serde::{Deserialize, Serialize};

/// Stable URL of the manifest attached to every published GitHub Release.
const MANIFEST_URL: &str =
    "https://github.com/Praxact/Diarvox/releases/latest/download/latest.json";
/// Local-testing override; see `manifest_url`.
const MANIFEST_OVERRIDE_ENV: &str = "DIARVOX_UPDATE_MANIFEST_URL";
/// Only links under this prefix are handed to the frontend.
const ALLOWED_URL_PREFIX: &str = "https://github.com/Praxact/Diarvox/";
const MANIFEST_TIMEOUT: Duration = Duration::from_secs(10);
const MAX_MANIFEST_BYTES: usize = 64 * 1024;
const MAX_REDIRECTS: usize = 5;

/// Parsed `latest.json` published with every GitHub Release.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Manifest {
    version: String,
    date: Option<String>,
    notes_url: Option<String>,
    platforms: BTreeMap<String, PlatformDownloads>,
}

/// Download links for one platform key, e.g. `windows-x86_64`.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct PlatformDownloads {
    download_url: String,
    alternate_download_url: Option<String>,
}

/// Result of one update check, serialized to the frontend.
#[derive(Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct UpdateCheck {
    pub current_version: String,
    pub latest_version: String,
    pub update_available: bool,
    pub download_url: Option<String>,
    pub alternate_download_url: Option<String>,
    pub notes_url: Option<String>,
    pub date: Option<String>,
}

/// Fetches the published manifest and compares it with this build's version.
/// A 404 means no release has published `latest.json` yet, so the build is
/// reported as up to date.
pub(crate) async fn check() -> Result<UpdateCheck, String> {
    let url = manifest_url()?;
    let current_version = env!("CARGO_PKG_VERSION");
    let Some(manifest) = fetch_manifest_from(&url).await? else {
        return Ok(up_to_date_without_manifest(current_version));
    };
    evaluate(manifest, current_version, platform_key())
}

/// Result for releases published before `latest.json` existed.
fn up_to_date_without_manifest(current_version: &str) -> UpdateCheck {
    UpdateCheck {
        current_version: current_version.to_string(),
        latest_version: current_version.to_string(),
        update_available: false,
        download_url: None,
        alternate_download_url: None,
        notes_url: None,
        date: None,
    }
}

/// Manifest platform key for this build, or `None` on unsupported targets.
fn platform_key() -> Option<&'static str> {
    if cfg!(all(target_os = "windows", target_arch = "x86_64")) {
        Some("windows-x86_64")
    } else if cfg!(all(target_os = "linux", target_arch = "x86_64")) {
        Some("linux-x86_64")
    } else {
        None
    }
}

/// Manifest URL: the release asset by default, or the env override for local
/// testing (https anywhere; plain http only for a localhost fixture server).
fn manifest_url() -> Result<String, String> {
    let Ok(override_url) = std::env::var(MANIFEST_OVERRIDE_ENV) else {
        return Ok(MANIFEST_URL.to_string());
    };
    let override_url = override_url.trim();
    if override_url.is_empty() {
        return Ok(MANIFEST_URL.to_string());
    }

    let parsed = reqwest::Url::parse(override_url)
        .map_err(|_| format!("{MANIFEST_OVERRIDE_ENV} is not a valid URL."))?;
    if parsed.scheme() != "https" && !is_local_http(&parsed) {
        return Err(format!(
            "{MANIFEST_OVERRIDE_ENV} must use https (http is allowed for localhost only)."
        ));
    }
    Ok(parsed.to_string())
}

fn is_local_http(url: &reqwest::Url) -> bool {
    url.scheme() == "http" && matches!(url.host_str(), Some("localhost" | "127.0.0.1"))
}

/// Returns `None` when the manifest asset does not exist (HTTP 404).
async fn fetch_manifest_from(url: &str) -> Result<Option<Manifest>, String> {
    let client = reqwest::Client::builder()
        .timeout(MANIFEST_TIMEOUT)
        .redirect(reqwest::redirect::Policy::custom(|attempt| {
            if attempt.previous().len() >= MAX_REDIRECTS {
                attempt.error(std::io::Error::other("too many redirects"))
            } else if attempt.url().scheme() != "https" {
                attempt.error(std::io::Error::other("redirect must use https"))
            } else {
                attempt.follow()
            }
        }))
        .build()
        .map_err(|error| format!("Could not create the update client: {error}"))?;

    let response = client
        .get(url)
        .send()
        .await
        .map_err(|error| format!("Could not reach the update server: {error}"))?;
    if response.status() == reqwest::StatusCode::NOT_FOUND {
        return Ok(None);
    }
    if !response.status().is_success() {
        return Err(format!(
            "The update server returned HTTP {}.",
            response.status().as_u16()
        ));
    }
    if let Some(length) = response.content_length() {
        if length > MAX_MANIFEST_BYTES as u64 {
            return Err(format!(
                "The update manifest is {length} bytes; the limit is 64 KiB."
            ));
        }
    }

    let mut body = Vec::new();
    let mut stream = response.bytes_stream();
    while let Some(chunk) = stream.next().await {
        let chunk =
            chunk.map_err(|error| format!("Could not read the update manifest: {error}"))?;
        if body.len().saturating_add(chunk.len()) > MAX_MANIFEST_BYTES {
            return Err("The update manifest exceeds 64 KiB.".to_string());
        }
        body.extend_from_slice(&chunk);
    }

    serde_json::from_slice(&body)
        .map(Some)
        .map_err(|_| "The update manifest could not be read.".to_string())
}

fn evaluate(
    manifest: Manifest,
    current_version: &str,
    platform: Option<&str>,
) -> Result<UpdateCheck, String> {
    if !is_newer(&manifest.version, current_version)? {
        return Ok(UpdateCheck {
            current_version: current_version.to_string(),
            latest_version: manifest.version,
            update_available: false,
            download_url: None,
            alternate_download_url: None,
            notes_url: None,
            date: None,
        });
    }

    let downloads = platform.and_then(|key| manifest.platforms.get(key));
    Ok(UpdateCheck {
        current_version: current_version.to_string(),
        latest_version: manifest.version,
        update_available: true,
        download_url: downloads.and_then(|entry| sanitize_url(&entry.download_url)),
        alternate_download_url: downloads
            .and_then(|entry| entry.alternate_download_url.as_deref())
            .and_then(sanitize_url),
        notes_url: manifest.notes_url.as_deref().and_then(sanitize_url),
        date: manifest.date,
    })
}

fn is_newer(candidate: &str, current: &str) -> Result<bool, String> {
    Ok(parse_version(candidate)? > parse_version(current)?)
}

fn parse_version(raw: &str) -> Result<(u64, u64, u64), String> {
    let parts: Vec<&str> = raw.split('.').collect();
    if parts.len() != 3 {
        return Err(invalid_version(raw));
    }
    let parse = |part: &str| {
        if part.is_empty() || !part.bytes().all(|byte| byte.is_ascii_digit()) {
            return Err(invalid_version(raw));
        }
        part.parse::<u64>().map_err(|_| invalid_version(raw))
    };
    Ok((parse(parts[0])?, parse(parts[1])?, parse(parts[2])?))
}

fn invalid_version(raw: &str) -> String {
    format!("Version '{raw}' is not in X.Y.Z form.")
}

fn sanitize_url(raw: &str) -> Option<String> {
    if raw.starts_with(ALLOWED_URL_PREFIX) {
        Some(raw.to_string())
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RELEASE_MANIFEST_JSON: &str = r#"{
        "version": "0.3.0",
        "date": "2026-12-30",
        "notesUrl": "https://github.com/Praxact/Diarvox/releases/tag/v0.3.0",
        "platforms": {
            "windows-x86_64": {
                "downloadUrl": "https://github.com/Praxact/Diarvox/releases/download/v0.3.0/Diarvox_0.3.0_x64-setup.exe"
            },
            "linux-x86_64": {
                "downloadUrl": "https://github.com/Praxact/Diarvox/releases/download/v0.3.0/Diarvox_0.3.0_amd64.AppImage",
                "alternateDownloadUrl": "https://github.com/Praxact/Diarvox/releases/download/v0.3.0/Diarvox_0.3.0_amd64.deb"
            }
        }
    }"#;

    fn manifest_from(json: &str) -> Manifest {
        serde_json::from_str(json).unwrap()
    }

    mod parse_version_tests {
        use super::*;

        #[test]
        fn parse_version_should_read_three_numeric_parts() {
            assert_eq!(parse_version("1.22.333").unwrap(), (1, 22, 333));
        }

        #[test]
        fn parse_version_should_reject_malformed_inputs() {
            for raw in ["0.3", "0.3.0.1", "v0.3.0", "0.3.x", "", "0.3.-1", "+0.3.0"] {
                assert!(
                    parse_version(raw).is_err(),
                    "expected `{raw}` to be rejected"
                );
            }
        }
    }

    mod is_newer_tests {
        use super::*;

        #[test]
        fn is_newer_should_detect_a_patch_bump() {
            assert!(is_newer("0.3.1", "0.3.0").unwrap());
        }

        #[test]
        fn is_newer_should_detect_a_minor_bump() {
            assert!(is_newer("0.4.0", "0.3.9").unwrap());
        }

        #[test]
        fn is_newer_should_detect_a_major_bump() {
            assert!(is_newer("1.0.0", "0.9.9").unwrap());
        }

        #[test]
        fn is_newer_should_reject_equal_versions() {
            assert!(!is_newer("0.2.0", "0.2.0").unwrap());
        }

        #[test]
        fn is_newer_should_reject_older_versions() {
            for (candidate, current) in [("0.2.9", "0.3.0"), ("0.3.0", "0.3.1"), ("1.0.0", "1.0.1")]
            {
                assert!(
                    !is_newer(candidate, current).unwrap(),
                    "expected `{candidate}` not to be newer than `{current}`"
                );
            }
        }

        #[test]
        fn is_newer_should_error_when_candidate_is_malformed() {
            assert!(is_newer("latest", "0.2.0").is_err());
        }
    }

    mod evaluate_tests {
        use super::*;

        #[test]
        fn evaluate_should_return_windows_installer_when_update_available() {
            let result = evaluate(
                manifest_from(RELEASE_MANIFEST_JSON),
                "0.2.0",
                Some("windows-x86_64"),
            )
            .unwrap();

            assert_eq!(
                result,
                UpdateCheck {
                    current_version: "0.2.0".to_string(),
                    latest_version: "0.3.0".to_string(),
                    update_available: true,
                    download_url: Some(
                        "https://github.com/Praxact/Diarvox/releases/download/v0.3.0/Diarvox_0.3.0_x64-setup.exe"
                            .to_string()
                    ),
                    alternate_download_url: None,
                    notes_url: Some(
                        "https://github.com/Praxact/Diarvox/releases/tag/v0.3.0".to_string()
                    ),
                    date: Some("2026-12-30".to_string()),
                }
            );
        }

        #[test]
        fn evaluate_should_return_appimage_and_deb_when_update_available_on_linux() {
            let result = evaluate(
                manifest_from(RELEASE_MANIFEST_JSON),
                "0.2.0",
                Some("linux-x86_64"),
            )
            .unwrap();

            assert_eq!(
                result,
                UpdateCheck {
                    current_version: "0.2.0".to_string(),
                    latest_version: "0.3.0".to_string(),
                    update_available: true,
                    download_url: Some(
                        "https://github.com/Praxact/Diarvox/releases/download/v0.3.0/Diarvox_0.3.0_amd64.AppImage"
                            .to_string()
                    ),
                    alternate_download_url: Some(
                        "https://github.com/Praxact/Diarvox/releases/download/v0.3.0/Diarvox_0.3.0_amd64.deb"
                            .to_string()
                    ),
                    notes_url: Some(
                        "https://github.com/Praxact/Diarvox/releases/tag/v0.3.0".to_string()
                    ),
                    date: Some("2026-12-30".to_string()),
                }
            );
        }

        #[test]
        fn evaluate_should_omit_downloads_when_platform_has_no_manifest_entry() {
            let result = evaluate(
                manifest_from(RELEASE_MANIFEST_JSON),
                "0.2.0",
                Some("darwin-aarch64"),
            )
            .unwrap();

            assert_eq!(result.download_url, None);
            assert_eq!(result.alternate_download_url, None);
            assert_eq!(
                result.notes_url,
                Some("https://github.com/Praxact/Diarvox/releases/tag/v0.3.0".to_string())
            );
        }

        #[test]
        fn evaluate_should_omit_downloads_when_platform_is_unknown() {
            let result = evaluate(manifest_from(RELEASE_MANIFEST_JSON), "0.2.0", None).unwrap();

            assert_eq!(result.download_url, None);
            assert_eq!(result.alternate_download_url, None);
        }

        #[test]
        fn evaluate_should_report_up_to_date_without_links() {
            let result = evaluate(
                manifest_from(RELEASE_MANIFEST_JSON),
                "0.3.0",
                Some("windows-x86_64"),
            )
            .unwrap();

            assert_eq!(
                result,
                UpdateCheck {
                    current_version: "0.3.0".to_string(),
                    latest_version: "0.3.0".to_string(),
                    update_available: false,
                    download_url: None,
                    alternate_download_url: None,
                    notes_url: None,
                    date: None,
                }
            );
        }

        #[test]
        fn evaluate_should_drop_links_outside_the_repository_prefix() {
            let manifest = manifest_from(
                r#"{
                    "version": "0.3.0",
                    "notesUrl": "https://example.com/notes",
                    "platforms": {
                        "windows-x86_64": {
                            "downloadUrl": "https://example.com/Diarvox_0.3.0_x64-setup.exe",
                            "alternateDownloadUrl": "http://github.com/Praxact/Diarvox/releases/download/v0.3.0/alt.deb"
                        }
                    }
                }"#,
            );

            let result = evaluate(manifest, "0.2.0", Some("windows-x86_64")).unwrap();

            assert_eq!(result.download_url, None);
            assert_eq!(result.alternate_download_url, None);
            assert_eq!(result.notes_url, None);
        }

        #[test]
        fn evaluate_should_error_when_manifest_version_is_malformed() {
            let manifest = manifest_from(r#"{ "version": "next", "platforms": {} }"#);

            assert!(evaluate(manifest, "0.2.0", Some("windows-x86_64")).is_err());
        }
    }

    mod up_to_date_without_manifest_tests {
        use super::*;

        #[test]
        fn up_to_date_without_manifest_should_report_current_version_without_links() {
            assert_eq!(
                up_to_date_without_manifest("0.2.0"),
                UpdateCheck {
                    current_version: "0.2.0".to_string(),
                    latest_version: "0.2.0".to_string(),
                    update_available: false,
                    download_url: None,
                    alternate_download_url: None,
                    notes_url: None,
                    date: None,
                }
            );
        }
    }

    mod fetch_manifest_tests {
        use super::*;
        use std::io::{Read, Write};
        use std::net::TcpListener;

        fn serve_once(status: &str, body: &'static str) -> String {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            let address = listener.local_addr().unwrap();
            let response = format!(
                "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            std::thread::spawn(move || {
                let (mut stream, _) = listener.accept().unwrap();
                let mut request = [0u8; 1024];
                let _ = stream.read(&mut request);
                let _ = stream.write_all(response.as_bytes());
            });
            format!("http://{address}/latest.json")
        }

        #[tokio::test]
        async fn fetch_manifest_should_report_missing_manifest_on_404() {
            let url = serve_once("404 Not Found", "");

            let result = fetch_manifest_from(&url).await.unwrap();

            assert!(result.is_none());
        }

        #[tokio::test]
        async fn fetch_manifest_should_error_on_other_http_failures() {
            let url = serve_once("500 Internal Server Error", "");

            let error = fetch_manifest_from(&url).await.unwrap_err();

            assert_eq!(error, "The update server returned HTTP 500.");
        }

        #[tokio::test]
        async fn fetch_manifest_should_parse_the_manifest_on_success() {
            let url = serve_once("200 OK", RELEASE_MANIFEST_JSON);

            let manifest = fetch_manifest_from(&url).await.unwrap().unwrap();

            assert_eq!(manifest.version, "0.3.0");
        }
    }

    mod manifest_tests {
        use super::*;

        #[test]
        fn manifest_should_parse_the_release_fixture() {
            let manifest = manifest_from(RELEASE_MANIFEST_JSON);

            assert_eq!(manifest.version, "0.3.0");
            assert_eq!(manifest.date.as_deref(), Some("2026-12-30"));
            assert_eq!(manifest.platforms.len(), 2);
        }

        #[test]
        fn manifest_should_parse_missing_optional_fields_as_none() {
            let manifest = manifest_from(
                r#"{
                    "version": "0.4.0",
                    "platforms": {
                        "windows-x86_64": {
                            "downloadUrl": "https://github.com/Praxact/Diarvox/releases/download/v0.4.0/Diarvox_0.4.0_x64-setup.exe"
                        }
                    }
                }"#,
            );

            assert_eq!(manifest.date, None);
            assert_eq!(manifest.notes_url, None);
            assert_eq!(
                manifest.platforms["windows-x86_64"].alternate_download_url,
                None
            );
        }
    }

    mod sanitize_url_tests {
        use super::*;

        #[test]
        fn sanitize_url_should_keep_repository_urls() {
            let url = "https://github.com/Praxact/Diarvox/releases/tag/v0.3.0";

            assert_eq!(sanitize_url(url), Some(url.to_string()));
        }

        #[test]
        fn sanitize_url_should_reject_other_urls() {
            for raw in [
                "https://example.com/Diarvox_0.3.0_x64-setup.exe",
                "http://github.com/Praxact/Diarvox/releases/tag/v0.3.0",
                "https://github.com/Praxact/Diarvoxevil/releases/tag/v0.3.0",
                "javascript:alert(1)",
            ] {
                assert_eq!(sanitize_url(raw), None, "expected `{raw}` to be dropped");
            }
        }
    }
}
