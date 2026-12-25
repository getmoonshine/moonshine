//! Moonshine's own updates, for the public version: a small file on the page named in `MOONSHINE_UPDATE_URL` says which
//! version is the newest and which installer brings it. The installer is checked against the file's SHA-256, run over
//! this copy, and opens the launcher again. With no page named, there is nothing to ask.
//!
//! The file, written by `make-installer.ps1` beside the installer:
//! `{ "version": "1.0.1", "file": "MoonshineSetup-1.0.1.exe", "sha256": "…" }`, `file` relative to it or a whole address.

use std::io::{Read, Write};
use std::path::Path;
use std::time::Duration;

use anyhow::{Context, Result, ensure};
use reqwest::Url;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tauri::{AppHandle, Emitter};

const MOST: u64 = 2 << 30;

#[derive(Deserialize)]
struct Newest {
    version: String,
    file: String,
    sha256: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Outcome {
    /// `unlinked`, `current`, or `installing`: then the launcher is about to close.
    status: &'static str,
    version: String,
}

fn page() -> &'static str {
    include_str!("../../../MOONSHINE_UPDATE_URL").trim()
}

/// Where the installer is, if `newest` is newer than `current`.
fn wanted(page: &Url, newest: &Newest, current: &str) -> Result<Option<Url>> {
    if !crate::updater::is_newer(current, &newest.version) {
        return Ok(None);
    }
    ensure!(newest.sha256.len() == 64 && newest.sha256.bytes().all(|b| b.is_ascii_hexdigit()), "The update page is not complete");
    let url = page.join(&newest.file).context("The update page names no installer")?;
    ensure!(url.scheme() == "https", "The update is not on a secure page");
    Ok(Some(url))
}

pub(crate) fn run(app: &AppHandle) -> Result<Outcome> {
    let current = crate::edition::VERSION.trim();
    let outcome = |status, version: &str| Outcome { status, version: version.to_owned() };
    if page().is_empty() {
        return Ok(outcome("unlinked", current));
    }
    let page = Url::parse(page())?;
    let client = reqwest::blocking::Client::builder()
        .https_only(true)
        .connect_timeout(Duration::from_secs(15))
        .timeout(Duration::from_secs(3600))
        .user_agent(format!("Moonshine/{current}"))
        .build()?;
    let ask = client.get(page.clone()).header("Cache-Control", "no-cache").send().and_then(|r| r.error_for_status());
    let mut text = String::new();
    ask.context("The update page did not answer")?.take(64 << 10).read_to_string(&mut text)?;
    let newest: Newest = serde_json::from_str(&text).context("The update page could not be read")?;
    let Some(url) = wanted(&page, &newest, current)? else { return Ok(outcome("current", current)) };

    let here = std::env::current_exe()?;
    let here = here.parent().context("The launcher's folder is not known")?;
    ensure!(here.join("Uninstall.exe").is_file(), "This copy was not installed with the installer, so it can't update itself");
    let installer = std::env::temp_dir().join(format!("MoonshineUpdate-{}.exe", std::process::id()));
    if let Err(error) = download(app, &client, url, &newest.sha256, &installer).and_then(|()| start(&installer, here)) {
        let _ = std::fs::remove_file(&installer);
        return Err(error);
    }
    app.exit(0);
    Ok(outcome("installing", &newest.version))
}

fn download(app: &AppHandle, client: &reqwest::blocking::Client, url: Url, sha256: &str, to: &Path) -> Result<()> {
    let mut from = client.get(url).send().and_then(|r| r.error_for_status()).context("The update did not download")?;
    let total = from.content_length().unwrap_or(0);
    let mut file = std::fs::File::create(to)?;
    let (mut hash, mut got, mut said) = (Sha256::new(), 0u64, u64::MAX);
    let mut part = vec![0; 1 << 20];
    loop {
        let n = from.read(&mut part).context("The update did not download to the end")?;
        if n == 0 {
            break;
        }
        got += n as u64;
        ensure!(got <= MOST, "The update is too large");
        hash.update(&part[..n]);
        file.write_all(&part[..n])?;
        if let Some(percent) = (got * 100).checked_div(total).filter(|&p| p != said) {
            said = percent;
            let _ = app.emit("moonshine-update", percent.min(100));
        }
    }
    file.sync_all()?;
    let got: String = hash.finalize().iter().map(|b| format!("{b:02x}")).collect();
    ensure!(got.eq_ignore_ascii_case(sha256), "The update that arrived is not the one the page describes. Nothing was changed.");
    Ok(())
}

/// The installer waits for this launcher to close, writes over it and opens the new one.
#[cfg(windows)]
fn start(installer: &Path, here: &Path) -> Result<()> {
    use std::os::windows::process::CommandExt;
    // (NSIS takes the folder last, and without quotes.)
    std::process::Command::new(installer).args(["/S", "/UPDATE"]).raw_arg(format!("/D={}", here.display())).spawn().context("The update did not start")?;
    Ok(())
}

#[cfg(not(windows))]
fn start(_: &Path, _: &Path) -> Result<()> {
    anyhow::bail!("Updates are for Windows")
}

#[test]
fn only_a_newer_one_from_a_secure_page_is_taken() {
    let page = Url::parse("https://example.com/moonshine/update.json").unwrap();
    let newest = |version: &str, file: &str| Newest { version: version.into(), file: file.into(), sha256: "ab".repeat(32) };
    assert_eq!(wanted(&page, &newest("1.0.1", "Setup.exe"), "1.0.0").unwrap().unwrap().as_str(), "https://example.com/moonshine/Setup.exe");
    assert!(wanted(&page, &newest("1.0.0", "Setup.exe"), "1.0.0").unwrap().is_none());
    assert!(wanted(&page, &newest("0.9.9", "Setup.exe"), "1.0.0").unwrap().is_none());
    assert!(wanted(&page, &newest("1.0.1", "http://example.com/a.exe"), "1.0.0").is_err());
    assert!(wanted(&page, &Newest { sha256: "short".into(), ..newest("1.0.1", "a.exe") }, "1.0.0").is_err());
}
