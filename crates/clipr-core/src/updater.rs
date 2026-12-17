//! Self-update from GitHub Releases.
//!
//! A release carries `Clipr-win64.zip` and `Clipr-win64.zip.sig`. The signature is an Ed25519 signature
//! over the zip's SHA-256 digest, made in CI with a private key that never leaves GitHub's secrets.
//! Clipr only installs a package whose signature verifies against the public key compiled into it.

use anyhow::{anyhow, bail, Context, Result};
use base64::{engine::general_purpose::STANDARD, Engine};
use ed25519_dalek::{Signature, Signer, SigningKey, Verifier, VerifyingKey};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
    time::Duration,
};

pub const DEFAULT_REPO: &str = "wilhelmbotb-eng/Clipr";
pub const API_BASE: &str = "https://api.github.com";
pub const ASSET_NAME: &str = "Clipr-win64.zip";
/// Base64 Ed25519 public key that update packages must be signed with.
pub const PUBLIC_KEY: &str = "h/Tiuv9BfZ0BsxpKsQVNFR0Z8N9EVnp8XuMa+D/+RLY=";
/// The only files an update may write, all flat in the install folder.
pub const ALLOWED: [&str; 3] = ["clipr.exe", "clipr-app.exe", "ffmpeg.exe"];

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct UpdateInfo {
    pub version: String,
    pub notes: String,
    pub size: u64,
    pub asset_url: String,
    pub sig_url: String,
}

#[derive(Deserialize)]
struct Asset {
    name: String,
    size: u64,
    browser_download_url: String,
}

#[derive(Deserialize)]
struct Release {
    tag_name: String,
    #[serde(default)]
    body: String,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    prerelease: bool,
    #[serde(default)]
    assets: Vec<Asset>,
}

pub fn parse_version(s: &str) -> Option<(u32, u32, u32)> {
    let s = s.trim().trim_start_matches(['v', 'V']);
    let core = s.split(['-', '+']).next()?;
    let mut it = core.split('.').map(|p| p.parse::<u32>());
    Some((it.next()?.ok()?, it.next().unwrap_or(Ok(0)).ok()?, it.next().unwrap_or(Ok(0)).ok()?))
}

pub fn is_newer(latest: &str, current: &str) -> bool {
    match (parse_version(latest), parse_version(current)) {
        (Some(a), Some(b)) => a > b,
        _ => false,
    }
}

fn pick(release: Release, current: &str) -> Result<Option<UpdateInfo>> {
    if release.draft || release.prerelease || !is_newer(&release.tag_name, current) {
        return Ok(None);
    }
    let zip = release.assets.iter().find(|a| a.name == ASSET_NAME);
    let sig = release.assets.iter().find(|a| a.name == format!("{ASSET_NAME}.sig"));
    match (zip, sig) {
        (Some(z), Some(s)) => Ok(Some(UpdateInfo {
            version: release.tag_name.trim_start_matches(['v', 'V']).to_string(),
            notes: release.body.trim().chars().take(600).collect(),
            size: z.size,
            asset_url: z.browser_download_url.clone(),
            sig_url: s.browser_download_url.clone(),
        })),
        _ => Ok(None), // release exists but isn't a signed Windows package: ignore it
    }
}

/// Asks GitHub for the latest release. `Ok(None)` means you are up to date.
pub fn check(api_base: &str, repo: &str, current: &str) -> Result<Option<UpdateInfo>> {
    let url = format!("{api_base}/repos/{repo}/releases/latest");
    let resp = ureq::get(&url)
        .set("User-Agent", "Clipr-updater")
        .set("Accept", "application/vnd.github+json")
        .timeout(Duration::from_secs(15))
        .call();
    match resp {
        Ok(r) => pick(r.into_json().context("unreadable release information")?, current),
        Err(ureq::Error::Status(404, _)) => bail!("No public release found yet, so there is nothing to update to."),
        Err(ureq::Error::Status(403 | 429, _)) => bail!("GitHub is limiting update checks right now. Try again in a few minutes."),
        Err(e) => bail!("Could not check for updates: {e}"),
    }
}

fn check_scheme(url: &str, allow_http: bool) -> Result<()> {
    if url.starts_with("https://") || (allow_http && url.starts_with("http://")) {
        Ok(())
    } else {
        bail!("Refusing to download from a non-HTTPS address")
    }
}

pub fn fetch_text(url: &str, allow_http: bool) -> Result<String> {
    check_scheme(url, allow_http)?;
    let r = ureq::get(url).set("User-Agent", "Clipr-updater").timeout(Duration::from_secs(20)).call().map_err(|e| anyhow!("download failed: {e}"))?;
    Ok(r.into_string()?)
}

/// Streams `url` into `dest`, hashing as it goes. Returns the SHA-256 digest.
pub fn download(url: &str, dest: &Path, progress: &mut dyn FnMut(u64, u64), allow_http: bool) -> Result<[u8; 32]> {
    check_scheme(url, allow_http)?;
    let resp = ureq::get(url).set("User-Agent", "Clipr-updater").timeout(Duration::from_secs(600)).call().map_err(|e| anyhow!("download failed: {e}"))?;
    let total: u64 = resp.header("Content-Length").and_then(|v| v.parse().ok()).unwrap_or(0);
    let mut reader = resp.into_reader();
    let mut file = fs::File::create(dest).context("cannot write the update file")?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; 64 * 1024];
    let mut done = 0u64;
    loop {
        let n = reader.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
        file.write_all(&buf[..n])?;
        done += n as u64;
        progress(done, total.max(done));
    }
    file.flush()?;
    Ok(hasher.finalize().into())
}

pub fn sha256_file(path: &Path) -> Result<[u8; 32]> {
    let mut f = fs::File::open(path)?;
    let mut h = Sha256::new();
    let mut buf = vec![0u8; 64 * 1024];
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
    }
    Ok(h.finalize().into())
}

/// Signs a digest. `seed_b64` is the 32-byte private seed. Used by the release tooling only.
pub fn sign_digest(seed_b64: &str, digest: &[u8; 32]) -> Result<String> {
    let seed: [u8; 32] = STANDARD.decode(seed_b64.trim())?.try_into().map_err(|_| anyhow!("signing key must be 32 bytes"))?;
    Ok(STANDARD.encode(SigningKey::from_bytes(&seed).sign(digest).to_bytes()))
}

pub fn public_key_of(seed_b64: &str) -> Result<String> {
    let seed: [u8; 32] = STANDARD.decode(seed_b64.trim())?.try_into().map_err(|_| anyhow!("signing key must be 32 bytes"))?;
    Ok(STANDARD.encode(SigningKey::from_bytes(&seed).verifying_key().to_bytes()))
}

pub fn verify(digest: &[u8; 32], sig_b64: &str, public_key_b64: &str) -> Result<()> {
    let pk: [u8; 32] = STANDARD.decode(public_key_b64.trim())?.try_into().map_err(|_| anyhow!("bad public key"))?;
    let vk = VerifyingKey::from_bytes(&pk).map_err(|_| anyhow!("bad public key"))?;
    let sig = Signature::from_slice(&STANDARD.decode(sig_b64.trim())?).map_err(|_| anyhow!("bad signature format"))?;
    vk.verify(digest, &sig).map_err(|_| anyhow!("The update's signature is not valid, so it was not installed."))
}

fn retry<T>(mut f: impl FnMut() -> std::io::Result<T>) -> std::io::Result<T> {
    let mut last = None;
    for _ in 0..5 {
        match f() {
            Ok(v) => return Ok(v),
            Err(e) => {
                last = Some(e);
                std::thread::sleep(Duration::from_millis(300)); // antivirus often holds new files for a moment
            }
        }
    }
    Err(last.unwrap())
}

/// Unpacks the zip next to the install and swaps the files in. Running programs can be renamed on Windows
/// but not overwritten, so each current file becomes `<name>.old` and the new one takes its place.
/// If any step fails, everything is put back.
pub fn install(zip_path: &Path, dir: &Path) -> Result<()> {
    let mut zip = zip::ZipArchive::new(fs::File::open(zip_path)?).context("the update package is damaged")?;
    let mut staged: Vec<String> = Vec::new();
    let result = (|| -> Result<()> {
        for i in 0..zip.len() {
            let mut entry = zip.by_index(i)?;
            if entry.is_dir() {
                continue;
            }
            let name = entry.name().rsplit(['/', '\\']).next().unwrap_or("").to_lowercase();
            if !ALLOWED.contains(&name.as_str()) {
                continue;
            }
            let mut out = fs::File::create(dir.join(format!("{name}.new"))).context("cannot write to the install folder")?;
            std::io::copy(&mut entry, &mut out)?;
            staged.push(name);
        }
        for must in ["clipr.exe", "clipr-app.exe"] {
            if !staged.iter().any(|s| s == must) {
                bail!("The update package is incomplete.");
            }
        }
        Ok(())
    })();
    if let Err(e) = result {
        cleanup_new(dir, &staged);
        return Err(e);
    }

    let mut swapped: Vec<(String, bool)> = Vec::new(); // (name, had an old file)
    let swap = (|| -> Result<()> {
        for name in &staged {
            let cur = dir.join(name);
            let old = dir.join(format!("{name}.old"));
            let new = dir.join(format!("{name}.new"));
            let had = cur.exists();
            if had {
                let _ = fs::remove_file(&old);
                retry(|| fs::rename(&cur, &old)).with_context(|| format!("could not replace {name}"))?;
            }
            if let Err(e) = retry(|| fs::rename(&new, &cur)) {
                if had {
                    let _ = fs::rename(&old, &cur);
                }
                return Err(anyhow!("could not install {name}: {e}"));
            }
            swapped.push((name.clone(), had));
        }
        Ok(())
    })();
    if let Err(e) = swap {
        for (name, had) in swapped.iter().rev() {
            let cur = dir.join(name);
            let old = dir.join(format!("{name}.old"));
            if *had {
                let _ = fs::remove_file(&cur);
                let _ = fs::rename(&old, &cur);
            } else {
                let _ = fs::remove_file(&cur);
            }
        }
        cleanup_new(dir, &staged);
        return Err(e);
    }
    Ok(())
}

fn cleanup_new(dir: &Path, names: &[String]) {
    for n in names {
        let _ = fs::remove_file(dir.join(format!("{n}.new")));
    }
}

/// Deletes leftovers from a previous update. Call at startup; files still in use are skipped.
pub fn cleanup_old() {
    if let Some(dir) = std::env::current_exe().ok().and_then(|e| e.parent().map(PathBuf::from)) {
        for n in ALLOWED {
            let _ = fs::remove_file(dir.join(format!("{n}.old")));
            let _ = fs::remove_file(dir.join(format!("{n}.new")));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;

    fn zip_of(path: &Path, files: &[(&str, &[u8])]) {
        let mut w = zip::ZipWriter::new(fs::File::create(path).unwrap());
        let opts = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
        for (n, d) in files {
            w.start_file(*n, opts).unwrap();
            w.write_all(d).unwrap();
        }
        w.finish().unwrap();
    }

    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("clipr-upd-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn version_logic() {
        assert!(is_newer("v0.2.1", "0.2.0"));
        assert!(is_newer("1.0.0", "0.9.9"));
        assert!(!is_newer("0.2.0", "0.2.0"));
        assert!(!is_newer("0.1.9", "0.2.0"));
        assert!(!is_newer("nightly", "0.2.0"));
        assert_eq!(parse_version("v1.2"), Some((1, 2, 0)));
    }

    #[test]
    fn release_selection() {
        let json = r#"{"tag_name":"v0.3.0","body":"Faster.","assets":[
            {"name":"Clipr-win64.zip","size":10,"browser_download_url":"https://x/z"},
            {"name":"Clipr-win64.zip.sig","size":88,"browser_download_url":"https://x/s"}]}"#;
        let r: Release = serde_json::from_str(json).unwrap();
        let u = pick(r, "0.2.0").unwrap().unwrap();
        assert_eq!((u.version.as_str(), u.asset_url.as_str(), u.sig_url.as_str()), ("0.3.0", "https://x/z", "https://x/s"));
        let r: Release = serde_json::from_str(json).unwrap();
        assert!(pick(r, "0.3.0").unwrap().is_none());
        let unsigned: Release = serde_json::from_str(r#"{"tag_name":"v9.0.0","assets":[{"name":"Clipr-win64.zip","size":1,"browser_download_url":"https://x"}]}"#).unwrap();
        assert!(pick(unsigned, "0.2.0").unwrap().is_none(), "unsigned releases are ignored");
    }

    #[test]
    fn signature_roundtrip_and_tamper() {
        let mut seed = [0u8; 32];
        getrandom::getrandom(&mut seed).unwrap();
        let seed_b64 = STANDARD.encode(seed);
        let public = public_key_of(&seed_b64).unwrap();
        let digest: [u8; 32] = Sha256::digest(b"package bytes").into();
        let sig = sign_digest(&seed_b64, &digest).unwrap();
        verify(&digest, &sig, &public).unwrap();
        let other: [u8; 32] = Sha256::digest(b"tampered").into();
        assert!(verify(&other, &sig, &public).is_err());
        let mut seed2 = [0u8; 32];
        getrandom::getrandom(&mut seed2).unwrap();
        assert!(verify(&digest, &sig, &public_key_of(&STANDARD.encode(seed2)).unwrap()).is_err(), "other key must not verify");
    }

    #[test]
    fn install_swaps_files_and_keeps_old() {
        let d = tmp("ok");
        fs::write(d.join("clipr.exe"), b"old tray").unwrap();
        fs::write(d.join("clipr-app.exe"), b"old app").unwrap();
        let z = d.join("pkg.zip");
        zip_of(&z, &[("clipr.exe", b"new tray"), ("clipr-app.exe", b"new app"), ("ffmpeg.exe", b"ffmpeg"), ("evil.exe", b"nope"), ("../escape.exe", b"nope")]);
        install(&z, &d).unwrap();
        assert_eq!(fs::read(d.join("clipr.exe")).unwrap(), b"new tray");
        assert_eq!(fs::read(d.join("clipr-app.exe")).unwrap(), b"new app");
        assert_eq!(fs::read(d.join("ffmpeg.exe")).unwrap(), b"ffmpeg");
        assert_eq!(fs::read(d.join("clipr.exe.old")).unwrap(), b"old tray");
        assert!(!d.join("evil.exe").exists() && !d.parent().unwrap().join("escape.exe").exists());
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn failed_install_restores_everything() {
        let d = tmp("rollback");
        fs::write(d.join("clipr.exe"), b"old tray").unwrap();
        fs::write(d.join("clipr-app.exe"), b"old app").unwrap();
        // A directory squatting on the .old name makes the second swap fail.
        fs::create_dir_all(d.join("clipr-app.exe.old").join("x")).unwrap();
        let z = d.join("pkg.zip");
        zip_of(&z, &[("clipr.exe", b"new tray"), ("clipr-app.exe", b"new app")]);
        assert!(install(&z, &d).is_err());
        assert_eq!(fs::read(d.join("clipr.exe")).unwrap(), b"old tray", "first file must be rolled back");
        assert_eq!(fs::read(d.join("clipr-app.exe")).unwrap(), b"old app");
        assert!(!d.join("clipr.exe.new").exists());
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn incomplete_package_is_refused() {
        let d = tmp("partial");
        fs::write(d.join("clipr.exe"), b"old").unwrap();
        let z = d.join("pkg.zip");
        zip_of(&z, &[("clipr.exe", b"new")]);
        assert!(install(&z, &d).unwrap_err().to_string().contains("incomplete"));
        assert_eq!(fs::read(d.join("clipr.exe")).unwrap(), b"old");
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn check_download_verify_against_mock_github() {
        let d = tmp("net");
        let zpath = d.join("src.zip");
        zip_of(&zpath, &[("clipr.exe", b"N"), ("clipr-app.exe", b"A")]);
        let zbytes = fs::read(&zpath).unwrap();
        let digest: [u8; 32] = Sha256::digest(&zbytes).into();
        let mut seed = [0u8; 32];
        getrandom::getrandom(&mut seed).unwrap();
        let seed_b64 = STANDARD.encode(seed);
        let sig = sign_digest(&seed_b64, &digest).unwrap();

        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", l.local_addr().unwrap());
        let b2 = base.clone();
        let (zb, sg) = (zbytes.clone(), sig.clone());
        std::thread::spawn(move || {
            for mut s in l.incoming().flatten() {
                let mut buf = [0u8; 4096];
                let n = s.read(&mut buf).unwrap_or(0);
                let req = String::from_utf8_lossy(&buf[..n]).into_owned();
                let (ctype, body): (&str, Vec<u8>) = if req.starts_with("GET /repos/o/r/releases/latest") {
                    ("application/json", format!(r#"{{"tag_name":"v0.9.0","body":"notes","assets":[{{"name":"Clipr-win64.zip","size":{},"browser_download_url":"{b2}/zip"}},{{"name":"Clipr-win64.zip.sig","size":88,"browser_download_url":"{b2}/sig"}}]}}"#, zb.len()).into_bytes())
                } else if req.starts_with("GET /zip") {
                    ("application/zip", zb.clone())
                } else {
                    ("text/plain", sg.clone().into_bytes())
                };
                let _ = write!(s, "HTTP/1.1 200 OK\r\nContent-Type: {ctype}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len());
                let _ = s.write_all(&body);
            }
        });

        let info = check(&base, "o/r", "0.2.0").unwrap().expect("update available");
        assert_eq!(info.version, "0.9.0");
        assert!(check(&base, "o/r", "0.9.0").unwrap().is_none());
        assert!(download(&info.asset_url, &d.join("x.zip"), &mut |_, _| {}, false).is_err(), "plain http must be refused in production");
        let mut last = (0, 0);
        let got = download(&info.asset_url, &d.join("dl.zip"), &mut |a, b| last = (a, b), true).unwrap();
        assert_eq!(got, digest);
        assert_eq!(last.0, zbytes.len() as u64);
        let sig_text = fetch_text(&info.sig_url, true).unwrap();
        verify(&got, &sig_text, &public_key_of(&seed_b64).unwrap()).unwrap();

        let inst = tmp("net-install");
        fs::write(inst.join("clipr.exe"), b"o").unwrap();
        fs::write(inst.join("clipr-app.exe"), b"o").unwrap();
        install(&d.join("dl.zip"), &inst).unwrap();
        assert_eq!(fs::read(inst.join("clipr.exe")).unwrap(), b"N");
        let _ = fs::remove_dir_all(&d);
        let _ = fs::remove_dir_all(&inst);
    }
}
