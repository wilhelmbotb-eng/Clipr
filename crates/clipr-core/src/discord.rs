//! "Sign in with Discord" through Supabase Auth: OAuth with PKCE and a loopback redirect.
//! Nothing but the Discord name and avatar is kept; the Supabase session is discarded after reading it.
//! Supabase needs `http://127.0.0.1:53682/callback` in Authentication -> URL Configuration -> Redirect URLs.

use crate::config::Config;
use anyhow::{anyhow, bail, Context, Result};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{Read, Write},
    net::{TcpListener, TcpStream},
    path::PathBuf,
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant},
};

pub const REDIRECT_PORT: u16 = 53682;

pub struct Supabase {
    /// https://<project>.supabase.co
    pub url: String,
    /// The public "anon" key. Safe to ship in a desktop app.
    pub anon_key: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct DiscordUser {
    pub id: String,
    pub username: String,
    pub display_name: String,
    pub avatar_url: String,
}

pub fn random_string(bytes: usize) -> String {
    let mut b = vec![0u8; bytes];
    getrandom::getrandom(&mut b).expect("system random source");
    URL_SAFE_NO_PAD.encode(b)
}

pub fn pkce_challenge(verifier: &str) -> String {
    URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()))
}

fn url_encode(s: &str) -> String {
    let mut o = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            o.push(b as char);
        } else {
            o.push_str(&format!("%{b:02X}"));
        }
    }
    o
}

fn url_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'%' if i + 2 < b.len() => {
                if let Some(v) = std::str::from_utf8(&b[i + 1..i + 3]).ok().and_then(|h| u8::from_str_radix(h, 16).ok()) {
                    out.push(v);
                    i += 3;
                    continue;
                }
                out.push(b'%');
                i += 1;
            }
            b'+' => {
                out.push(b' ');
                i += 1;
            }
            c => {
                out.push(c);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

pub fn auth_url(sb: &Supabase, redirect: &str, challenge: &str) -> String {
    format!(
        "{}/auth/v1/authorize?provider=discord&redirect_to={}&code_challenge={}&code_challenge_method=s256",
        sb.url.trim_end_matches('/'),
        url_encode(redirect),
        url_encode(challenge)
    )
}

/// "GET /callback?code=abc&state=xyz HTTP/1.1" -> code. Errors become readable messages.
pub fn parse_callback(request_line: &str) -> Result<String> {
    let target = request_line.split_whitespace().nth(1).ok_or_else(|| anyhow!("malformed request"))?;
    let (path, query) = target.split_once('?').unwrap_or((target, ""));
    if path != "/callback" {
        bail!("not the callback");
    }
    let (mut code, mut error, mut desc) = (None, None, None::<String>);
    for kv in query.split('&') {
        if let Some((k, v)) = kv.split_once('=') {
            match k {
                "code" => code = Some(url_decode(v)),
                "error_description" => desc = Some(url_decode(v)),
                "error" => error = Some(url_decode(v)),
                _ => {}
            }
        }
    }
    if let Some(e) = error {
        if e.contains("access_denied") {
            bail!("You cancelled the Discord sign-in");
        }
        bail!("Sign-in failed: {}", desc.unwrap_or(e));
    }
    code.ok_or_else(|| anyhow!("Discord did not send a sign-in code"))
}

const PAGE: &str = "<!doctype html><meta charset=utf-8><title>Clipr</title><body style=\"font-family:system-ui;background:#0c0c0e;color:#ecebe5;display:grid;place-items:center;height:100vh;margin:0\"><div style=\"text-align:center\"><h1 style=\"margin:0 0 8px\">MSG</h1><p style=\"color:#8c8a83\">You can close this tab and go back to Clipr.</p></div>";

fn respond(mut s: TcpStream, status: &str, msg: &str) {
    let body = PAGE.replace("MSG", msg);
    let _ = write!(s, "HTTP/1.1 {status}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
}

/// Waits for the browser to come back to the loopback address.
pub fn wait_for_callback(listener: &TcpListener, cancel: &AtomicBool, timeout: Duration) -> Result<String> {
    listener.set_nonblocking(true)?;
    let deadline = Instant::now() + timeout;
    loop {
        if cancel.load(Ordering::SeqCst) {
            bail!("Sign-in cancelled");
        }
        if Instant::now() > deadline {
            bail!("Sign-in timed out. Try again.");
        }
        match listener.accept() {
            Ok((mut stream, _)) => {
                let _ = stream.set_nonblocking(false);
                let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
                let mut buf = [0u8; 4096];
                let n = stream.read(&mut buf).unwrap_or(0);
                let first = String::from_utf8_lossy(&buf[..n]).lines().next().unwrap_or("").to_string();
                match parse_callback(&first) {
                    Ok(r) => {
                        respond(stream, "200 OK", "Signed in");
                        return Ok(r);
                    }
                    Err(e) if e.to_string() == "not the callback" || e.to_string() == "malformed request" => {
                        respond(stream, "404 Not Found", "Not found");
                    }
                    Err(e) => {
                        respond(stream, "200 OK", "Sign-in failed");
                        return Err(e);
                    }
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => std::thread::sleep(Duration::from_millis(100)),
            Err(e) => return Err(e.into()),
        }
    }
}

#[derive(Deserialize)]
struct SessionResp {
    user: SbUser,
}
#[derive(Deserialize)]
struct SbUser {
    id: String,
    #[serde(default)]
    user_metadata: Meta,
}
#[derive(Deserialize, Default)]
struct Meta {
    full_name: Option<String>,
    name: Option<String>,
    user_name: Option<String>,
    preferred_username: Option<String>,
    avatar_url: Option<String>,
    provider_id: Option<String>,
    custom_claims: Option<Claims>,
}
#[derive(Deserialize, Default)]
struct Claims {
    global_name: Option<String>,
}

fn http_err(e: ureq::Error) -> anyhow::Error {
    match e {
        ureq::Error::Status(code, r) => {
            let body = r.into_string().unwrap_or_default();
            anyhow!("Sign-in server answered {code}: {}", body.chars().take(200).collect::<String>())
        }
        other => anyhow!("could not reach the sign-in server: {other}"),
    }
}

fn exchange(sb: &Supabase, code: &str, verifier: &str) -> Result<DiscordUser> {
    let r: SessionResp = ureq::post(&format!("{}/auth/v1/token?grant_type=pkce", sb.url.trim_end_matches('/')))
        .set("apikey", &sb.anon_key)
        .timeout(Duration::from_secs(20))
        .send_json(serde_json::json!({ "auth_code": code, "code_verifier": verifier }))
        .map_err(http_err)?
        .into_json()
        .context("unexpected sign-in response")?;
    let m = r.user.user_metadata;
    let username = m.user_name.or(m.preferred_username).or_else(|| m.name.clone()).unwrap_or_else(|| "discord user".into());
    let display = m
        .custom_claims
        .and_then(|c| c.global_name)
        .filter(|n| !n.is_empty())
        .or(m.full_name)
        .or(m.name)
        .unwrap_or_else(|| username.clone());
    Ok(DiscordUser { id: m.provider_id.unwrap_or(r.user.id), username, display_name: display, avatar_url: m.avatar_url.unwrap_or_default() })
}

/// Runs the whole sign-in on an already-bound listener. `open_browser` receives the sign-in URL.
pub fn login_on(listener: &TcpListener, sb: &Supabase, open_browser: &dyn Fn(&str), cancel: &AtomicBool, timeout: Duration) -> Result<DiscordUser> {
    if sb.url.trim().is_empty() || sb.anon_key.trim().is_empty() {
        bail!("Sign-in is not set up yet");
    }
    let port = listener.local_addr()?.port();
    let redirect = format!("http://127.0.0.1:{port}/callback");
    let verifier = random_string(48);
    open_browser(&auth_url(sb, &redirect, &pkce_challenge(&verifier)));
    let code = wait_for_callback(listener, cancel, timeout)?;
    let user = exchange(sb, &code, &verifier)?;
    save(&user)?;
    Ok(user)
}

pub fn login(sb: &Supabase, open_browser: &dyn Fn(&str), cancel: &AtomicBool) -> Result<DiscordUser> {
    cancel.store(false, Ordering::SeqCst);
    let listener = TcpListener::bind(("127.0.0.1", REDIRECT_PORT))
        .map_err(|_| anyhow!("Port {REDIRECT_PORT} is in use. Close other sign-in windows and try again."))?;
    login_on(&listener, sb, open_browser, cancel, Duration::from_secs(180))
}

fn profile_path() -> PathBuf {
    Config::dir().join("account.json")
}

fn save(u: &DiscordUser) -> Result<()> {
    fs::create_dir_all(Config::dir())?;
    fs::write(profile_path(), serde_json::to_string(u)?)?;
    Ok(())
}

pub fn load() -> Option<DiscordUser> {
    serde_json::from_str(&fs::read_to_string(profile_path()).ok()?).ok()
}

pub fn clear() {
    let _ = fs::remove_file(profile_path());
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    #[test]
    fn pkce_matches_rfc7636_example() {
        // Appendix B of RFC 7636.
        assert_eq!(pkce_challenge("dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk"), "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM");
    }

    fn sb(url: &str) -> Supabase {
        Supabase { url: url.into(), anon_key: "anon-key".into() }
    }

    #[test]
    fn callback_parsing() {
        assert_eq!(parse_callback("GET /callback?code=a%20b HTTP/1.1").unwrap(), "a b");
        assert!(parse_callback("GET /callback?error=access_denied HTTP/1.1").unwrap_err().to_string().contains("cancelled"));
        assert!(parse_callback("GET /callback?error=server_error&error_description=Bad+thing HTTP/1.1").unwrap_err().to_string().contains("Bad thing"));
        assert_eq!(parse_callback("GET /favicon.ico HTTP/1.1").unwrap_err().to_string(), "not the callback");
        assert!(parse_callback("GET /callback HTTP/1.1").is_err());
    }

    #[test]
    fn auth_url_targets_supabase_discord() {
        let u = auth_url(&sb("https://abc.supabase.co/"), "http://127.0.0.1:53682/callback", "ch");
        assert!(u.starts_with("https://abc.supabase.co/auth/v1/authorize?provider=discord&redirect_to=http%3A%2F%2F127.0.0.1%3A53682%2Fcallback"));
        assert!(u.contains("code_challenge=ch") && u.contains("code_challenge_method=s256"));
    }

    fn mock_supabase() -> (String, Arc<std::sync::Mutex<String>>) {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", l.local_addr().unwrap());
        let seen = Arc::new(std::sync::Mutex::new(String::new()));
        let s2 = seen.clone();
        std::thread::spawn(move || {
            for stream in l.incoming().flatten() {
                let mut stream = stream;
                let mut data = Vec::new();
                let mut buf = [0u8; 2048];
                loop {
                    let n = stream.read(&mut buf).unwrap_or(0);
                    data.extend_from_slice(&buf[..n]);
                    let text = String::from_utf8_lossy(&data).into_owned();
                    if let Some(i) = text.find("\r\n\r\n") {
                        let len = text[..i].to_lowercase().split("content-length:").nth(1).and_then(|x| x.split("\r\n").next()).and_then(|x| x.trim().parse::<usize>().ok()).unwrap_or(0);
                        if data.len() >= i + 4 + len || n == 0 {
                            break;
                        }
                    } else if n == 0 {
                        break;
                    }
                }
                let text = String::from_utf8_lossy(&data).into_owned();
                *s2.lock().unwrap() = text.clone();
                let body = if text.starts_with("POST /auth/v1/token?grant_type=pkce") {
                    r#"{"access_token":"t","user":{"id":"uuid-1","user_metadata":{"full_name":"fraxz#0","name":"fraxz","user_name":"fraxz","avatar_url":"https://cdn.discordapp.com/avatars/1/a.png","provider_id":"80351110224678912","custom_claims":{"global_name":"FRAXZ"}}}}"#
                } else {
                    "{}"
                };
                let _ = write!(stream, "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
            }
        });
        (base, seen)
    }

    #[test]
    fn full_login_flow_against_mock_supabase() {
        let (base, seen) = mock_supabase();
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let url_seen = Arc::new(std::sync::Mutex::new(String::new()));
        let u2 = url_seen.clone();
        let browser = move |url: &str| {
            *u2.lock().unwrap() = url.to_string();
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_millis(200));
                let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
                write!(s, "GET /callback?code=CODE42 HTTP/1.1\r\nHost: x\r\n\r\n").unwrap();
                let mut r = String::new();
                let _ = s.read_to_string(&mut r);
                assert!(r.contains("200 OK"));
            });
        };
        let u = login_on(&listener, &sb(&base), &browser, &AtomicBool::new(false), Duration::from_secs(10)).unwrap();
        assert_eq!((u.display_name.as_str(), u.username.as_str(), u.id.as_str()), ("FRAXZ", "fraxz", "80351110224678912"));
        assert_eq!(u.avatar_url, "https://cdn.discordapp.com/avatars/1/a.png");
        let req = seen.lock().unwrap().clone();
        assert!(req.contains("\"auth_code\":\"CODE42\"") && req.contains("code_verifier") && req.to_lowercase().contains("apikey: anon-key"));
        // The challenge sent to the browser belongs to the verifier sent to the server.
        let challenge = url_seen.lock().unwrap().split("code_challenge=").nth(1).unwrap().split('&').next().unwrap().to_string();
        let verifier = req.split("\"code_verifier\":\"").nth(1).unwrap().split('"').next().unwrap();
        assert_eq!(pkce_challenge(verifier), challenge);
    }

    #[test]
    fn refuses_when_not_configured() {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let e = login_on(&l, &Supabase { url: String::new(), anon_key: String::new() }, &|_| {}, &AtomicBool::new(false), Duration::from_secs(1)).unwrap_err();
        assert!(e.to_string().contains("not set up"));
    }

    #[test]
    fn cancel_stops_waiting() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let cancel = AtomicBool::new(true);
        let err = wait_for_callback(&listener, &cancel, Duration::from_secs(5)).unwrap_err();
        assert!(err.to_string().contains("cancelled"));
    }
}
