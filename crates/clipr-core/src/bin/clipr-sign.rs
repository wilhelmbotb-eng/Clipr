//! Release tooling. Not shipped to users.
//!   clipr-sign genkey              print a new keypair (private seed + public key, base64)
//!   clipr-sign sign <file>         sign a file's SHA-256 with the seed in $CLIPR_SIGNING_KEY, print the signature
//!   clipr-sign verify <file> <sig-file> [public-key]   check a signature (defaults to the key compiled into Clipr)

use base64::Engine;
use clipr_core::updater;

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let r: anyhow::Result<()> = (|| match a.first().map(String::as_str) {
        Some("genkey") => {
            let mut seed = [0u8; 32];
            getrandom::getrandom(&mut seed).map_err(|e| anyhow::anyhow!("{e}"))?;
            let b = base64::engine::general_purpose::STANDARD.encode(seed);
            println!("PRIVATE={b}\nPUBLIC={}", updater::public_key_of(&b)?);
            Ok(())
        }
        Some("sign") => {
            let key = std::env::var("CLIPR_SIGNING_KEY")?;
            let digest = updater::sha256_file(std::path::Path::new(a.get(1).ok_or_else(|| anyhow::anyhow!("file?"))?))?;
            print!("{}", updater::sign_digest(&key, &digest)?);
            Ok(())
        }
        Some("verify") => {
            let digest = updater::sha256_file(std::path::Path::new(a.get(1).ok_or_else(|| anyhow::anyhow!("file?"))?))?;
            let sig = std::fs::read_to_string(a.get(2).ok_or_else(|| anyhow::anyhow!("sig file?"))?)?;
            let pk = a.get(3).map(String::as_str).unwrap_or(updater::PUBLIC_KEY);
            updater::verify(&digest, &sig, pk)?;
            println!("signature OK");
            Ok(())
        }
        _ => anyhow::bail!("usage: clipr-sign genkey | sign <file> | verify <file> <sig-file> [public-key]"),
    })();
    if let Err(e) = r {
        eprintln!("error: {e}");
        std::process::exit(1);
    }
}
