//! "Sign in with Discord": OAuth2 authorization code flow with PKCE and a loopback redirect.
//! No client secret is involved (the Discord application must have "Public Client" switched on),
//! and no token is kept: we read the user's name and avatar once and then forget the token.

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

/// Register `http://127.0.0.1:53682/callback` as a redirect in the Discord developer portal.
pub const REDIRECT_PORT: u16 = 53682;

pub struct Endpoints {
    pub authorize: String,
    pub token: String,
    pub me: String,
}

impl Default for Endpoints {
    fn default() -> Self {
        Self {
            authorize: "https://discord.com/oauth2/authorize".into(),
            token: "https://discord.com/api/oauth2/token".into(),
            me: "https://discord.com/api/users/@me".into(),
        }
    }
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

pub fn auth_url(ep: &Endpoints, client_id: &str, redirect: &str, state: &str, challenge: &str) -> String {
    format!(
        "{}?client_id={}&response_type=code&redirect_uri={}&scope=identify&state={}&code_challenge={}&code_challenge_method=S256",
        ep.authorize,
        url_encode(client_id),
        url_encode(redirect),
        url_encode(state),
        url_encode(challenge)
    )
}

/// "GET /callback?code=abc&state=xyz HTTP/1.1" -> (code, state). Discord errors become readable messages.
pub fn parse_callback(request_line: &str) -> Result<(String, String)> {
    let target = request_line.split_whitespace().nth(1).ok_or_else(|| anyhow!("malformed request"))?;
    let (path, query) = target.split_once('?').unwrap_or((target, ""));
    if path != "/callback" {
        bail!("not the callback");
    }
    let (mut code, mut state, mut error) = (None, None, None);
    for kv in query.split('&') {
        if let Some((k, v)) = kv.split_once('=') {
            match k {
                "code" => code = Some(url_decode(v)),
                "state" => state = Some(url_decode(v)),
                "error" => error = Some(url_decode(v)),
                _ => {}
            }
        }
    }
    if let Some(e) = error {
        if e == "access_denied" {
            bail!("You cancelled the Discord sign-in");
        }
        bail!("Discord returned an error: {e}");
    }
    match (code, state) {
        (Some(c), Some(s)) => Ok((c, s)),
        _ => bail!("Discord did not send a sign-in code"),
    }
}

const PAGE: &str = "<!doctype html><meta charset=utf-8><title>Clipr</title><body style=\"font-family:system-ui;background:#0c0c0e;color:#ecebe5;display:grid;place-items:center;height:100vh;margin:0\"><div style=\"text-align:center\"><h1 style=\"margin:0 0 8px\">MSG</h1><p style=\"color:#8c8a83\">You can close this tab and go back to Clipr.</p></div>";

fn respond(mut s: TcpStream, status: &str, msg: &str) {
    let body = PAGE.replace("MSG", msg);
    let _ = write!(s, "HTTP/1.1 {status}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
}

/// Waits for the browser to come back to the loopback address.
pub fn wait_for_callback(listener: &TcpListener, cancel: &AtomicBool, timeout: Duration) -> Result<(String, String)> {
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
struct TokenResp {
    access_token: String,
}

#[derive(Deserialize)]
struct MeResp {
    id: String,
    username: String,
    global_name: Option<String>,
    avatar: Option<String>,
}

fn http_err(e: ureq::Error) -> anyhow::Error {
    match e {
        ureq::Error::Status(code, r) => {
            let body = r.into_string().unwrap_or_default();
            anyhow!("Discord answered {code}: {}", body.chars().take(200).collect::<String>())
        }
        other => anyhow!("could not reach Discord: {other}"),
    }
}

fn exchange(ep: &Endpoints, client_id: &str, code: &str, verifier: &str, redirect: &str) -> Result<String> {
    let t: TokenResp = ureq::post(&ep.token)
        .timeout(Duration::from_secs(20))
        .send_form(&[
            ("client_id", client_id),
            ("grant_type", "authorization_code"),
            ("code", code),
            ("redirect_uri", redirect),
            ("code_verifier", verifier),
        ])
        .map_err(http_err)?
        .into_json()
        .context("unexpected token response")?;
    Ok(t.access_token)
}

fn fetch_user(ep: &Endpoints, token: &str) -> Result<DiscordUser> {
    let m: MeResp = ureq::get(&ep.me)
        .set("Authorization", &format!("Bearer {token}"))
        .timeout(Duration::from_secs(20))
        .call()
        .map_err(http_err)?
        .into_json()
        .context("unexpected profile response")?;
    let avatar_url = match &m.avatar {
        Some(h) => format!("https://cdn.discordapp.com/avatars/{}/{h}.png?size=128", m.id),
        None => {
            let idx = m.id.parse::<u64>().map(|v| (v >> 22) % 6).unwrap_or(0);
            format!("https://cdn.discordapp.com/embed/avatars/{idx}.png")
        }
    };
    Ok(DiscordUser {
        display_name: m.global_name.clone().filter(|n| !n.is_empty()).unwrap_or_else(|| m.username.clone()),
        id: m.id,
        username: m.username,
        avatar_url,
    })
}

/// Runs the whole sign-in on an already-bound listener. `open_browser` receives the Discord URL.
pub fn login_on(
    listener: &TcpListener,
    ep: &Endpoints,
    client_id: &str,
    open_browser: &dyn Fn(&str),
    cancel: &AtomicBool,
    timeout: Duration,
) -> Result<DiscordUser> {
    let port = listener.local_addr()?.port();
    let redirect = format!("http://127.0.0.1:{port}/callback");
    let verifier = random_string(48);
    let state = random_string(24);
    open_browser(&auth_url(ep, client_id, &redirect, &state, &pkce_challenge(&verifier)));
    let (code, got_state) = wait_for_callback(listener, cancel, timeout)?;
    if got_state != state {
        bail!("Sign-in was rejected because the security check failed. Try again.");
    }
    let token = exchange(ep, client_id, &code, &verifier, &redirect)?;
    let user = fetch_user(ep, &token)?;
    save(&user)?;
    Ok(user)
}

pub fn login(client_id: &str, open_browser: &dyn Fn(&str), cancel: &AtomicBool) -> Result<DiscordUser> {
    cancel.store(false, Ordering::SeqCst);
    let listener = TcpListener::bind(("127.0.0.1", REDIRECT_PORT))
        .map_err(|_| anyhow!("Port {REDIRECT_PORT} is in use. Close other sign-in windows and try again."))?;
    login_on(&listener, &Endpoints::default(), client_id, open_browser, cancel, Duration::from_secs(180))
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

    #[test]
    fn callback_parsing() {
        assert_eq!(parse_callback("GET /callback?code=a%20b&state=xyz HTTP/1.1").unwrap(), ("a b".into(), "xyz".into()));
        assert!(parse_callback("GET /callback?error=access_denied&state=x HTTP/1.1").unwrap_err().to_string().contains("cancelled"));
        assert_eq!(parse_callback("GET /favicon.ico HTTP/1.1").unwrap_err().to_string(), "not the callback");
        assert!(parse_callback("GET /callback?state=x HTTP/1.1").is_err());
    }

    #[test]
    fn auth_url_is_complete_and_encoded() {
        let u = auth_url(&Endpoints::default(), "123", "http://127.0.0.1:53682/callback", "st", "ch");
        assert!(u.starts_with("https://discord.com/oauth2/authorize?client_id=123&response_type=code"));
        assert!(u.contains("redirect_uri=http%3A%2F%2F127.0.0.1%3A53682%2Fcallback"));
        assert!(u.contains("scope=identify") && u.contains("code_challenge_method=S256") && u.contains("state=st"));
    }

    /// Tiny HTTP server answering the two Discord endpoints; records the token request body.
    fn mock_discord() -> (String, Arc<std::sync::Mutex<String>>) {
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
                let body = if text.starts_with("POST /token") {
                    *s2.lock().unwrap() = text.clone();
                    r#"{"access_token":"tok123","token_type":"Bearer"}"#
                } else if text.starts_with("GET /me") && text.contains("Bearer tok123") {
                    r#"{"id":"80351110224678912","username":"fraxz","global_name":"FRAXZ","avatar":"abc123"}"#
                } else {
                    "{}"
                };
                let _ = write!(stream, "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
            }
        });
        (base, seen)
    }

    #[test]
    fn full_login_flow_against_mock_discord() {
        let (base, seen) = mock_discord();
        let ep = Endpoints { authorize: format!("{base}/authorize"), token: format!("{base}/token"), me: format!("{base}/me") };
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let cancel = AtomicBool::new(false);

        // The "browser": reads state out of the URL it is given and calls back like Discord would.
        let browser = move |url: &str| {
            let state = url.split("state=").nth(1).unwrap().split('&').next().unwrap().to_string();
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_millis(200));
                let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
                write!(s, "GET /callback?code=CODE42&state={state} HTTP/1.1\r\nHost: x\r\n\r\n").unwrap();
                let mut r = String::new();
                let _ = s.read_to_string(&mut r);
                assert!(r.contains("200 OK"));
            });
        };
        let u = login_on(&listener, &ep, "999", &browser, &cancel, Duration::from_secs(10)).unwrap();
        assert_eq!(u.display_name, "FRAXZ");
        assert_eq!(u.username, "fraxz");
        assert_eq!(u.avatar_url, "https://cdn.discordapp.com/avatars/80351110224678912/abc123.png?size=128");
        let req = seen.lock().unwrap().clone();
        assert!(req.contains("grant_type=authorization_code") && req.contains("code=CODE42") && req.contains("code_verifier="));
        assert!(req.contains("client_id=999"));
        assert!(!req.contains("client_secret"));
    }

    #[test]
    fn wrong_state_is_rejected() {
        let ep = Endpoints::default();
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let browser = move |_: &str| {
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_millis(150));
                let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
                write!(s, "GET /callback?code=C&state=forged HTTP/1.1\r\n\r\n").unwrap();
                let mut r = String::new();
                let _ = s.read_to_string(&mut r);
            });
        };
        let err = login_on(&listener, &ep, "1", &browser, &AtomicBool::new(false), Duration::from_secs(5)).unwrap_err();
        assert!(err.to_string().contains("security check"), "{err}");
    }

    #[test]
    fn cancel_stops_waiting() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let cancel = AtomicBool::new(true);
        let err = wait_for_callback(&listener, &cancel, Duration::from_secs(5)).unwrap_err();
        assert!(err.to_string().contains("cancelled"));
    }
}
