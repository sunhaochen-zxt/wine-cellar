// SPDX-License-Identifier: GPL-3.0-only
//! Optional, explicit metadata-only lookups against a closed set of official
//! GitHub release feeds. Never consume asset URLs, write the catalog, install
//! a component, or compare tags across Wine families.
use crate::{
    components::{UpstreamProvider, UpstreamRelease},
    domain::{CellarError, Result},
};
use serde::Deserialize;
use std::{
    fs::{self, File},
    io::Read,
    path::Path,
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};

const BODY_LIMIT: u64 = 256 * 1024;
const HEADER_LIMIT: u64 = 64 * 1024;
const TIMEOUT: Duration = Duration::from_secs(8);

fn error(code: &str, message: impl Into<String>) -> CellarError {
    CellarError::new(code, message)
}

fn repository(provider: UpstreamProvider) -> &'static str {
    match provider {
        UpstreamProvider::Dxvk => "doitsujin/dxvk",
        UpstreamProvider::Vkd3dProton => "HansKristian-Work/vkd3d-proton",
        UpstreamProvider::DxvkNvapi => "jp7677/dxvk-nvapi",
        UpstreamProvider::Kron4ekWine => "Kron4ek/Wine-Builds",
        UpstreamProvider::BottlesWine => "bottlesdevs/wine",
    }
}
fn api(provider: UpstreamProvider) -> String {
    format!(
        "https://api.github.com/repos/{}/releases/latest",
        repository(provider)
    )
}
fn page(provider: UpstreamProvider) -> String {
    format!("https://github.com/{}/releases", repository(provider))
}

struct Response {
    status: u16,
    body: Vec<u8>,
    remaining: Option<u64>,
    retry_after: Option<u64>,
}
trait Transport {
    fn latest(&self, provider: UpstreamProvider) -> Result<Response>;
}
struct Curl;

fn bounded(path: &Path, limit: u64) -> Result<Vec<u8>> {
    let mut bytes = Vec::new();
    File::open(path)?.take(limit + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > limit {
        return Err(error(
            "upstream_response_limit",
            "Release metadata response exceeded its size limit",
        ));
    }
    Ok(bytes)
}
/// Only inspect final response headers. Duplicate/malformed rate-limit
/// headers are treated as unknown, not invented policy.
fn rate_header(headers: &[u8], name: &str) -> Option<u64> {
    let s = std::str::from_utf8(headers).ok()?;
    let block = s
        .split_terminator("\r\n\r\n")
        .filter(|b| b.starts_with("HTTP/"))
        .last()?;
    let mut matches = block
        .split("\r\n")
        .filter_map(|l| l.split_once(':'))
        .filter(|(key, _)| key.eq_ignore_ascii_case(name))
        .map(|(_, v)| v.trim());
    let v = matches.next()?.parse().ok()?;
    if matches.next().is_some() {
        None
    } else {
        Some(v)
    }
}
impl Transport for Curl {
    fn latest(&self, provider: UpstreamProvider) -> Result<Response> {
        let temp = tempfile::tempdir()?;
        let body = temp.path().join("body");
        let headers = temp.path().join("headers");
        // A single fixed, unauthenticated URL. No curl configuration,
        // credentials, redirect-following, asset fetch or arbitrary URLs.
        let mut child = Command::new("curl")
            .args([
                "--disable",
                "--silent",
                "--show-error",
                "--proto",
                "=https",
                "--proto-redir",
                "=https",
                "--connect-timeout",
                "3",
                "--max-time",
                "8",
                "--max-filesize",
                &BODY_LIMIT.to_string(),
                "--user-agent",
                "WineCellar-release-metadata",
                "--header",
                "Accept: application/vnd.github+json",
                "--header",
                "X-GitHub-Api-Version: 2022-11-28",
                "--write-out",
                "%{http_code}",
                "--dump-header",
            ])
            .arg(&headers)
            .arg("--output")
            .arg(&body)
            .arg("--url")
            .arg(api(provider))
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| {
                error(
                    "upstream_unavailable",
                    format!("Could not start HTTPS metadata transfer: {e}"),
                )
            })?;
        let deadline = Instant::now() + TIMEOUT;
        loop {
            let failure = if Instant::now() >= deadline {
                Some(error(
                    "upstream_timeout",
                    "Release metadata lookup timed out",
                ))
            } else if fs::metadata(&body).is_ok_and(|m| m.len() > BODY_LIMIT)
                || fs::metadata(&headers).is_ok_and(|m| m.len() > HEADER_LIMIT)
            {
                Some(error(
                    "upstream_response_limit",
                    "Release metadata response exceeded its size limit",
                ))
            } else {
                None
            };
            if let Some(e) = failure {
                let _ = child.kill();
                let _ = child.wait();
                return Err(e);
            }
            match child.try_wait() {
                Ok(Some(_)) => break,
                Ok(None) => thread::sleep(Duration::from_millis(30)),
                Err(e) => {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(error("upstream_unavailable", e.to_string()));
                }
            }
        }
        let output = child.wait_with_output()?;
        if !output.status.success() {
            return Err(match output.status.code() {
                Some(28) => error("upstream_timeout", "Release metadata lookup timed out"),
                Some(63) => error(
                    "upstream_response_limit",
                    "Release metadata response exceeded its size limit",
                ),
                _ => error(
                    "upstream_unavailable",
                    format!(
                        "HTTPS metadata transfer failed: {}; check network access",
                        output.status
                    ),
                ),
            });
        }
        let status = std::str::from_utf8(&output.stdout)
            .ok()
            .filter(|s| s.len() == 3)
            .and_then(|s| s.parse::<u16>().ok())
            .ok_or_else(|| error("upstream_invalid_response", "Invalid HTTPS response status"))?;
        let body = bounded(&body, BODY_LIMIT)?;
        let headers = bounded(&headers, HEADER_LIMIT)?;
        Ok(Response {
            status,
            body,
            remaining: rate_header(&headers, "x-ratelimit-remaining"),
            retry_after: rate_header(&headers, "retry-after"),
        })
    }
}

#[derive(Deserialize)]
struct ReleaseMetadata {
    tag_name: String,
    published_at: String,
    draft: bool,
    prerelease: bool,
}
fn valid_date(s: &str) -> bool {
    let b = s.as_bytes();
    if b.len() != 20
        || !s.is_ascii()
        || b[4] != b'-'
        || b[7] != b'-'
        || b[10] != b'T'
        || b[13] != b':'
        || b[16] != b':'
        || b[19] != b'Z'
    {
        return false;
    }
    let numeric = |start, end| {
        s.get(start..end)
            .filter(|v| v.bytes().all(|b| b.is_ascii_digit()))
            .and_then(|v| v.parse::<u32>().ok())
    };
    let (Some(year), Some(month), Some(day)) = (numeric(0, 4), numeric(5, 7), numeric(8, 10))
    else {
        return false;
    };
    let days = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if year.is_multiple_of(400) || (year.is_multiple_of(4) && !year.is_multiple_of(100)) => {
            29
        }
        2 => 28,
        _ => return false,
    };
    year > 0
        && (1..=days).contains(&day)
        && matches!(numeric(11, 13), Some(0..=23))
        && matches!(numeric(14, 16), Some(0..=59))
        && matches!(numeric(17, 19), Some(0..=60))
}

fn lookup_with(provider: UpstreamProvider, transport: &dyn Transport) -> UpstreamRelease {
    let mut result = UpstreamRelease {
        provider,
        repository: repository(provider).into(),
        releases_url: page(provider),
        tag: None,
        published_at: None,
        error: None,
        retry_after_seconds: None,
    };
    let response = match transport.latest(provider) {
        Ok(r) => r,
        Err(e) => {
            result.error = Some(e);
            return result;
        }
    };
    result.retry_after_seconds = response.retry_after;
    if response.body.len() as u64 > BODY_LIMIT {
        result.error = Some(error(
            "upstream_response_limit",
            "Release metadata response exceeded its size limit",
        ));
        return result;
    }
    if response.status != 200 {
        result.error = Some(match response.status {
            429 => error(
                "upstream_rate_limited",
                "GitHub release metadata rate limit reached; retry later",
            ),
            403 if response.remaining == Some(0) => error(
                "upstream_rate_limited",
                "GitHub release metadata rate limit reached; retry later",
            ),
            403 => error(
                "upstream_forbidden",
                "GitHub release metadata returned HTTP 403; access was denied (rate-limit status unknown or not exhausted)",
            ),
            404 => error(
                "upstream_not_found",
                "GitHub did not provide a latest release for this repository",
            ),
            300..=399 => error(
                "upstream_redirect_refused",
                "Unexpected release endpoint redirect was not followed",
            ),
            other => error(
                "upstream_http_error",
                format!("GitHub release metadata returned HTTP {other}"),
            ),
        });
        return result;
    }
    match serde_json::from_slice::<ReleaseMetadata>(&response.body) {
        Ok(record)
            if !record.draft
                && !record.prerelease
                && !record.tag_name.trim().is_empty()
                && record.tag_name.len() <= 128
                && !record.tag_name.chars().any(char::is_control)
                && valid_date(&record.published_at) =>
        {
            result.tag = Some(record.tag_name);
            result.published_at = Some(record.published_at);
        }
        _ => {
            result.error = Some(error(
                "upstream_invalid_response",
                "The response did not contain a bounded published stable release tag and UTC date",
            ))
        }
    }
    result
}
pub(crate) fn lookup(provider: UpstreamProvider) -> UpstreamRelease {
    lookup_with(provider, &Curl)
}

#[cfg(test)]
mod tests {
    use super::*;
    struct Fixture {
        status: u16,
        body: Vec<u8>,
        remaining: Option<u64>,
        retry: Option<u64>,
    }
    impl Transport for Fixture {
        fn latest(&self, _provider: UpstreamProvider) -> Result<Response> {
            Ok(Response {
                status: self.status,
                body: self.body.clone(),
                remaining: self.remaining,
                retry_after: self.retry,
            })
        }
    }
    #[test]
    fn closed_endpoints_and_metadata_only() {
        for (provider, repo) in [
            (UpstreamProvider::Dxvk, "doitsujin/dxvk"),
            (
                UpstreamProvider::Vkd3dProton,
                "HansKristian-Work/vkd3d-proton",
            ),
            (UpstreamProvider::DxvkNvapi, "jp7677/dxvk-nvapi"),
            (UpstreamProvider::Kron4ekWine, "Kron4ek/Wine-Builds"),
            (UpstreamProvider::BottlesWine, "bottlesdevs/wine"),
        ] {
            assert_eq!(
                api(provider),
                format!("https://api.github.com/repos/{repo}/releases/latest")
            );
            let response=lookup_with(provider,&Fixture{
                status:200,body:br#"{"tag_name":"v1.2","published_at":"2026-12-31T11:22:33Z","draft":false,"prerelease":false,"html_url":"http://unexpected.invalid","assets":[{"browser_download_url":"http://unexpected.invalid/file"}]}"#.to_vec(),
                remaining:Some(42),retry:None,
            });
            assert_eq!(response.tag.as_deref(), Some("v1.2"));
            assert_eq!(
                response.published_at.as_deref(),
                Some("2026-12-31T11:22:33Z")
            );
            assert_eq!(response.repository, repo);
            assert_eq!(
                response.releases_url,
                format!("https://github.com/{repo}/releases")
            );
            assert!(response.error.is_none());
            assert!(
                !serde_json::to_string(&response)
                    .unwrap()
                    .contains("unexpected.invalid")
            );
        }
    }
    #[test]
    fn ipc_rejects_unknown_provider_and_url_fields_before_network() {
        use serde_json::json;
        let temp = tempfile::tempdir().unwrap();
        let core = crate::protocol::Core::new(crate::platform_linux::services(temp.path().into()));
        for params in [
            json!({"provider":"arbitrary"}),
            json!({"provider":"dxvk","url":"https://unexpected.invalid"}),
        ] {
            let reply=serde_json::to_value(core.handle(&json!({"api_version":1,"id":1,"method":"check_upstream_release","params":params}).to_string())).unwrap();
            assert_eq!(reply["error"]["code"], "invalid_request", "{reply}");
        }
    }
    #[test]
    fn truthful_errors_and_limits() {
        let provider = UpstreamProvider::Dxvk;
        for (status, remaining, expected) in [
            (403, Some(0), "upstream_rate_limited"),
            (403, None, "upstream_forbidden"),
            (429, Some(10), "upstream_rate_limited"),
            (404, None, "upstream_not_found"),
            (302, None, "upstream_redirect_refused"),
            (503, None, "upstream_http_error"),
        ] {
            let r = lookup_with(
                provider,
                &Fixture {
                    status,
                    body: vec![],
                    remaining,
                    retry: Some(60),
                },
            );
            assert_eq!(r.error.unwrap().code, expected);
            assert!(r.tag.is_none());
            assert_eq!(r.retry_after_seconds, Some(60));
        }
        for body in [b"not json".to_vec(),br#"{"tag_name":"bad","published_at":"missing","draft":false,"prerelease":false}"#.to_vec(),
            br#"{"tag_name":"preview","published_at":"2026-12-31T11:22:33Z","draft":false,"prerelease":true}"#.to_vec(),vec![0;BODY_LIMIT as usize+1]] {
            let r=lookup_with(provider,&Fixture{status:200,body,remaining:None,retry:None});
            assert!(r.error.is_some());assert!(r.tag.is_none());
        }
        struct Offline;
        impl Transport for Offline {
            fn latest(&self, _: UpstreamProvider) -> Result<Response> {
                Err(error("upstream_unavailable", "offline fixture"))
            }
        }
        assert_eq!(
            lookup_with(provider, &Offline).error.unwrap().code,
            "upstream_unavailable"
        );
        assert_eq!(rate_header(b"HTTP/1.1 200 Connection established\r\n\r\nHTTP/2 403\r\nX-RateLimit-Remaining: 0\r\nRetry-After: 60\r\n\r\n","X-RateLimit-Remaining"),Some(0));
    }
}
