//! The clip library: a small SQLite database of what is in the clips folder, plus thumbnails.
//! The folder stays the source of truth. `scan` adds new files, drops rows whose file vanished.

use crate::{config::Config, sys};
use anyhow::{anyhow, bail, Context, Result};
use rusqlite::{params, params_from_iter, types::Value, Connection};
use serde::{Deserialize, Serialize};
use std::{
    collections::HashMap,
    fs,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::UNIX_EPOCH,
};

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Clip {
    pub id: i64,
    pub path: String,
    pub name: String,
    pub game: Option<String>,
    /// Unix seconds.
    pub created: i64,
    pub duration: f64,
    pub size: i64,
    pub width: i64,
    pub height: i64,
    pub favorite: bool,
    pub tags: Vec<String>,
    pub thumb: Option<String>,
}

#[derive(Deserialize, Default, Clone, Debug)]
#[serde(default)]
pub struct Query {
    pub search: String,
    pub game: Option<String>,
    pub tag: Option<String>,
    pub favorites_only: bool,
    /// Only clips created at or after this unix time.
    pub since: Option<i64>,
    /// newest (default) | oldest | longest | largest | name
    pub sort: String,
}

#[derive(Serialize, Default, Debug)]
pub struct ScanReport {
    pub added: u32,
    pub removed: u32,
}

#[derive(Serialize, Default, Debug)]
pub struct Filters {
    pub games: Vec<String>,
    pub tags: Vec<String>,
}

#[derive(Serialize, Default, Debug)]
pub struct Storage {
    pub clips: i64,
    pub bytes: i64,
    pub favorites: i64,
}

pub struct Library {
    conn: Connection,
    thumbs: PathBuf,
}

/// Game name saved next to a clip when it is created: `Clip ....clipr.json`.
pub fn sidecar_path(clip: &Path) -> PathBuf {
    clip.with_extension("clipr.json")
}

pub fn write_sidecar(clip: &Path, game: Option<&str>) {
    let v = serde_json::json!({ "game": game });
    let _ = fs::write(sidecar_path(clip), v.to_string());
}

fn read_sidecar_game(clip: &Path) -> Option<String> {
    let v: serde_json::Value = serde_json::from_str(&fs::read_to_string(sidecar_path(clip)).ok()?).ok()?;
    v.get("game")?.as_str().map(str::to_string)
}

fn encode_tags(tags: &[String]) -> String {
    let clean: Vec<String> = tags
        .iter()
        .map(|t| t.trim().trim_start_matches('#').to_lowercase().replace(',', " "))
        .map(|t| t.trim().to_string())
        .filter(|t| !t.is_empty())
        .collect();
    let mut uniq: Vec<String> = Vec::new();
    for t in clean {
        if !uniq.contains(&t) {
            uniq.push(t);
        }
    }
    if uniq.is_empty() {
        String::new()
    } else {
        format!(",{},", uniq.join(","))
    }
}

fn decode_tags(s: &str) -> Vec<String> {
    s.split(',').filter(|t| !t.is_empty()).map(str::to_string).collect()
}

/// Reads duration and resolution out of `ffmpeg -i` output (the shipped build has no ffprobe).
pub fn parse_probe(text: &str) -> (f64, i64, i64) {
    let mut dur = 0.0;
    if let Some(i) = text.find("Duration: ") {
        let d = &text[i + 10..];
        if let Some(t) = d.get(..11) {
            let p: Vec<f64> = t.split(':').filter_map(|x| x.parse().ok()).collect();
            if p.len() == 3 {
                dur = p[0] * 3600.0 + p[1] * 60.0 + p[2];
            }
        }
    }
    let (mut w, mut h) = (0, 0);
    if let Some(line) = text.lines().find(|l| l.contains("Video:")) {
        for tok in line.split(|c: char| c == ' ' || c == ',') {
            if let Some((a, b)) = tok.split_once('x') {
                if let (Ok(a), Ok(b)) = (a.parse::<i64>(), b.parse::<i64>()) {
                    if a >= 16 && b >= 16 {
                        w = a;
                        h = b;
                        break;
                    }
                }
            }
        }
    }
    (dur, w, h)
}

fn probe(ffmpeg: &Path, clip: &Path) -> (f64, i64, i64) {
    let mut cmd = Command::new(ffmpeg);
    cmd.args(["-hide_banner", "-i"]).arg(clip).stdin(Stdio::null());
    match sys::hide(&mut cmd).output() {
        Ok(o) => parse_probe(&String::from_utf8_lossy(&o.stderr)),
        Err(_) => (0.0, 0, 0),
    }
}

/// Characters Windows does not allow in file names are dropped.
fn clean_name(s: &str) -> String {
    let t: String = s.chars().filter(|c| !matches!(c, '\\' | '/' | ':' | '*' | '?' | '"' | '<' | '>' | '|') && !c.is_control()).collect();
    t.trim().trim_end_matches('.').chars().take(120).collect::<String>().trim().to_string()
}

impl Library {
    pub fn open() -> Result<Self> {
        fs::create_dir_all(Config::dir())?;
        Self::open_at(&Config::dir().join("library.db"), &Config::dir().join("thumbs"))
    }

    pub fn open_at(db: &Path, thumbs: &Path) -> Result<Self> {
        fs::create_dir_all(thumbs)?;
        let conn = Connection::open(db).context("cannot open the clip database")?;
        conn.execute_batch(
            "PRAGMA journal_mode=WAL;
             CREATE TABLE IF NOT EXISTS clips(
               id INTEGER PRIMARY KEY,
               path TEXT UNIQUE NOT NULL,
               name TEXT NOT NULL,
               game TEXT,
               created INTEGER NOT NULL,
               duration REAL NOT NULL DEFAULT 0,
               size INTEGER NOT NULL DEFAULT 0,
               width INTEGER NOT NULL DEFAULT 0,
               height INTEGER NOT NULL DEFAULT 0,
               favorite INTEGER NOT NULL DEFAULT 0,
               tags TEXT NOT NULL DEFAULT '',
               thumb TEXT
             );",
        )?;
        Ok(Self { conn, thumbs: thumbs.to_path_buf() })
    }

    fn thumb_path(&self, id: i64) -> PathBuf {
        self.thumbs.join(format!("{id}.jpg"))
    }

    fn make_thumbnail(&self, ffmpeg: &Path, clip: &Path, id: i64, duration: f64) -> Option<String> {
        let out = self.thumb_path(id);
        let at = (duration / 3.0).min(5.0).max(0.0);
        for ss in [at, 0.0] {
            let mut cmd = Command::new(ffmpeg);
            cmd.args(["-hide_banner", "-loglevel", "error", "-y", "-ss", &format!("{ss:.2}"), "-i"])
                .arg(clip)
                .args(["-frames:v", "1", "-vf", "scale=480:-2", "-q:v", "5"])
                .arg(&out)
                .stdin(Stdio::null());
            if sys::hide(&mut cmd).status().map(|s| s.success()).unwrap_or(false) && out.exists() {
                return Some(out.to_string_lossy().into_owned());
            }
        }
        None
    }

    fn add_clip(&self, ffmpeg: &Path, path: &Path) -> Result<()> {
        let meta = fs::metadata(path)?;
        let created = meta.modified()?.duration_since(UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0);
        let (dur, w, h) = probe(ffmpeg, path);
        let name = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        self.conn.execute(
            "INSERT OR IGNORE INTO clips(path,name,game,created,duration,size,width,height) VALUES(?,?,?,?,?,?,?,?)",
            params![path.to_string_lossy(), name, read_sidecar_game(path), created, dur, meta.len() as i64, w, h],
        )?;
        let id = self.conn.query_row("SELECT id FROM clips WHERE path=?", [path.to_string_lossy()], |r| r.get::<_, i64>(0))?;
        if let Some(t) = self.make_thumbnail(ffmpeg, path, id, dur) {
            self.conn.execute("UPDATE clips SET thumb=? WHERE id=?", params![t, id])?;
        }
        Ok(())
    }

    /// Brings the database in line with the clips folder.
    pub fn scan(&self, dir: &Path, ffmpeg: &Path) -> Result<ScanReport> {
        let mut rep = ScanReport::default();
        let mut known: HashMap<String, i64> = HashMap::new();
        {
            let mut st = self.conn.prepare("SELECT path,id FROM clips")?;
            for r in st.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))? {
                let (p, i) = r?;
                known.insert(p, i);
            }
        }
        let mut on_disk: Vec<PathBuf> = fs::read_dir(dir)
            .map(|rd| rd.flatten().map(|e| e.path()).filter(|p| p.extension().map_or(false, |x| x.eq_ignore_ascii_case("mp4"))).collect())
            .unwrap_or_default();
        on_disk.sort();
        for p in &on_disk {
            if !known.contains_key(p.to_string_lossy().as_ref()) && self.add_clip(ffmpeg, p).is_ok() {
                rep.added += 1;
            }
        }
        for (p, id) in known {
            if !Path::new(&p).exists() {
                let _ = fs::remove_file(self.thumb_path(id));
                self.conn.execute("DELETE FROM clips WHERE id=?", [id])?;
                rep.removed += 1;
            }
        }
        Ok(rep)
    }

    pub fn list(&self, q: &Query) -> Result<Vec<Clip>> {
        let mut sql = String::from("SELECT id,path,name,game,created,duration,size,width,height,favorite,tags,thumb FROM clips WHERE 1=1");
        let mut args: Vec<Value> = Vec::new();
        let s = q.search.trim();
        if !s.is_empty() {
            sql += " AND (name LIKE ? OR IFNULL(game,'') LIKE ? OR tags LIKE ?)";
            let like = format!("%{s}%");
            for _ in 0..3 {
                args.push(Value::Text(like.clone()));
            }
        }
        if let Some(g) = q.game.as_ref().filter(|g| !g.is_empty()) {
            sql += " AND game = ?";
            args.push(Value::Text(g.clone()));
        }
        if let Some(t) = q.tag.as_ref().filter(|t| !t.is_empty()) {
            sql += " AND tags LIKE ?";
            args.push(Value::Text(format!("%,{},%", t.to_lowercase())));
        }
        if q.favorites_only {
            sql += " AND favorite = 1";
        }
        if let Some(since) = q.since {
            sql += " AND created >= ?";
            args.push(Value::Integer(since));
        }
        sql += match q.sort.as_str() {
            "oldest" => " ORDER BY created ASC",
            "longest" => " ORDER BY duration DESC",
            "largest" => " ORDER BY size DESC",
            "name" => " ORDER BY name COLLATE NOCASE ASC",
            _ => " ORDER BY created DESC",
        };
        let mut st = self.conn.prepare(&sql)?;
        let rows = st.query_map(params_from_iter(args), |r| {
            Ok(Clip {
                id: r.get(0)?,
                path: r.get(1)?,
                name: r.get(2)?,
                game: r.get(3)?,
                created: r.get(4)?,
                duration: r.get(5)?,
                size: r.get(6)?,
                width: r.get(7)?,
                height: r.get(8)?,
                favorite: r.get::<_, i64>(9)? != 0,
                tags: decode_tags(&r.get::<_, String>(10)?),
                thumb: r.get(11)?,
            })
        })?;
        Ok(rows.collect::<std::result::Result<Vec<_>, _>>()?)
    }

    pub fn filters(&self) -> Result<Filters> {
        let mut games = Vec::new();
        let mut st = self.conn.prepare("SELECT DISTINCT game FROM clips WHERE game IS NOT NULL AND game != '' ORDER BY game COLLATE NOCASE")?;
        for g in st.query_map([], |r| r.get::<_, String>(0))? {
            games.push(g?);
        }
        let mut tags: Vec<String> = Vec::new();
        let mut st = self.conn.prepare("SELECT tags FROM clips WHERE tags != ''")?;
        for t in st.query_map([], |r| r.get::<_, String>(0))? {
            for tag in decode_tags(&t?) {
                if !tags.contains(&tag) {
                    tags.push(tag);
                }
            }
        }
        tags.sort();
        Ok(Filters { games, tags })
    }

    pub fn storage(&self) -> Result<Storage> {
        Ok(self.conn.query_row(
            "SELECT COUNT(*), IFNULL(SUM(size),0), IFNULL(SUM(favorite),0) FROM clips",
            [],
            |r| Ok(Storage { clips: r.get(0)?, bytes: r.get(1)?, favorites: r.get(2)? }),
        )?)
    }

    fn path_of(&self, id: i64) -> Result<PathBuf> {
        let p: String = self
            .conn
            .query_row("SELECT path FROM clips WHERE id=?", [id], |r| r.get(0))
            .map_err(|_| anyhow!("clip not found"))?;
        Ok(PathBuf::from(p))
    }

    pub fn set_favorite(&self, id: i64, fav: bool) -> Result<()> {
        self.conn.execute("UPDATE clips SET favorite=? WHERE id=?", params![fav as i64, id])?;
        Ok(())
    }

    pub fn set_tags(&self, id: i64, tags: &[String]) -> Result<()> {
        self.conn.execute("UPDATE clips SET tags=? WHERE id=?", params![encode_tags(tags), id])?;
        Ok(())
    }

    /// Renames the file on disk and in the library. Returns the new path.
    pub fn rename(&self, id: i64, new_name: &str) -> Result<PathBuf> {
        let name = clean_name(new_name);
        if name.is_empty() {
            bail!("The name can't be empty");
        }
        let old = self.path_of(id)?;
        let new = old.with_file_name(format!("{name}.mp4"));
        if new == old {
            return Ok(old);
        }
        if new.exists() {
            bail!("A clip with that name already exists");
        }
        fs::rename(&old, &new).context("could not rename the file (is it open in another program?)")?;
        let _ = fs::rename(sidecar_path(&old), sidecar_path(&new));
        self.conn.execute("UPDATE clips SET path=?, name=? WHERE id=?", params![new.to_string_lossy(), name, id])?;
        Ok(new)
    }

    pub fn delete(&self, id: i64) -> Result<()> {
        let p = self.path_of(id)?;
        match fs::remove_file(&p) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(anyhow!("could not delete the file: {e}")),
        }
        let _ = fs::remove_file(sidecar_path(&p));
        let _ = fs::remove_file(self.thumb_path(id));
        self.conn.execute("DELETE FROM clips WHERE id=?", [id])?;
        Ok(())
    }

    pub fn path(&self, id: i64) -> Result<PathBuf> {
        self.path_of(id)
    }

    /// Copies clips into `dir`, never overwriting: a name that is taken becomes `Name (2).mp4`.
    /// Returns how many were copied.
    pub fn export(&self, ids: &[i64], dir: &Path) -> Result<usize> {
        fs::create_dir_all(dir).context("could not open the export folder")?;
        let mut n = 0;
        for id in ids {
            let src = self.path_of(*id)?;
            let stem = src.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "Clip".into());
            let mut dst = dir.join(format!("{stem}.mp4"));
            let mut k = 2;
            while dst.exists() {
                dst = dir.join(format!("{stem} ({k}).mp4"));
                k += 1;
            }
            fs::copy(&src, &dst).with_context(|| format!("could not copy {stem}"))?;
            n += 1;
        }
        Ok(n)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct TmpDir(PathBuf);
    impl TmpDir {
        fn new() -> Self {
            let n = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
            let p = std::env::temp_dir().join(format!("clipr-test-{}-{n}", std::process::id()));
            fs::create_dir_all(&p).unwrap();
            TmpDir(p)
        }
        fn path(&self) -> &Path {
            &self.0
        }
    }
    impl Drop for TmpDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn ffmpeg_ok() -> bool {
        Command::new("ffmpeg").arg("-version").output().is_ok()
    }

    #[test]
    fn export_copies_without_overwriting() {
        let d = TmpDir::new();
        let clips = d.path().join("clips");
        fs::create_dir_all(&clips).unwrap();
        let lib = Library::open_at(&d.path().join("l.db"), &d.path().join("t")).unwrap();
        fs::write(clips.join("A.mp4"), b"data").unwrap();
        lib.conn.execute("INSERT INTO clips (path,name,created,duration,size,width,height,favorite,tags) VALUES (?,?,?,?,?,?,?,?,?)",
            params![clips.join("A.mp4").to_string_lossy(), "A", 1, 1.0, 4, 1, 1, 0, ""]).unwrap();
        let id = lib.conn.last_insert_rowid();
        let out = d.path().join("out");
        assert_eq!(lib.export(&[id], &out).unwrap(), 1);
        assert_eq!(lib.export(&[id], &out).unwrap(), 1);
        assert!(out.join("A.mp4").exists() && out.join("A (2).mp4").exists());
        assert!(lib.export(&[999], &out).is_err());
    }

    #[test]
    fn probe_parsing() {
        let t = "  Duration: 00:01:02.50, start: 0.0, bitrate: 3912 kb/s\n  Stream #0:0[0x1](und): Video: h264 (High) (avc1 / 0x31637661), yuv420p(progressive), 1920x1080 [SAR 1:1 DAR 16:9], 3786 kb/s, 30 fps";
        assert_eq!(parse_probe(t), (62.5, 1920, 1080));
    }

    #[test]
    fn tags_are_normalised() {
        assert_eq!(encode_tags(&["#Clutch".into(), " ace ".into(), "clutch".into(), "".into()]), ",clutch,ace,");
        assert_eq!(decode_tags(",clutch,ace,"), vec!["clutch", "ace"]);
    }

    #[test]
    fn file_names_are_cleaned() {
        assert_eq!(clean_name(" a/b:c*d?.. "), "abcd");
    }

    #[test]
    fn full_library_flow() {
        if !ffmpeg_ok() {
            eprintln!("ffmpeg missing, skipping");
            return;
        }
        let tmp = std::env::temp_dir().join(format!("clipr-lib-{}", std::process::id()));
        let clips = tmp.join("clips");
        fs::create_dir_all(&clips).unwrap();
        for (n, f) in [("Clip one", "testsrc2"), ("Clip two", "smptebars")] {
            let ok = Command::new("ffmpeg")
                .args(["-hide_banner", "-loglevel", "error", "-y", "-f", "lavfi", "-i", &format!("{f}=size=640x360:rate=30:duration=3")])
                .args(["-pix_fmt", "yuv420p", "-c:v", "libx264"])
                .arg(clips.join(format!("{n}.mp4")))
                .status()
                .unwrap()
                .success();
            assert!(ok);
        }
        write_sidecar(&clips.join("Clip one.mp4"), Some("Fortnite"));

        let lib = Library::open_at(&tmp.join("lib.db"), &tmp.join("thumbs")).unwrap();
        let rep = lib.scan(&clips, Path::new("ffmpeg")).unwrap();
        assert_eq!(rep.added, 2);
        assert_eq!(lib.scan(&clips, Path::new("ffmpeg")).unwrap().added, 0, "rescan must not duplicate");

        let all = lib.list(&Query::default()).unwrap();
        assert_eq!(all.len(), 2);
        let one = all.iter().find(|c| c.name == "Clip one").unwrap().clone();
        assert!((one.duration - 3.0).abs() < 0.3, "duration {}", one.duration);
        assert_eq!((one.width, one.height), (640, 360));
        assert_eq!(one.game.as_deref(), Some("Fortnite"));
        assert!(Path::new(one.thumb.as_ref().expect("thumbnail")).exists());

        lib.set_favorite(one.id, true).unwrap();
        lib.set_tags(one.id, &["Clutch".into(), "#1v4".into()]).unwrap();
        let q = |f: &dyn Fn(&mut Query)| {
            let mut q = Query::default();
            f(&mut q);
            lib.list(&q).unwrap()
        };
        assert_eq!(q(&|q| q.favorites_only = true).len(), 1);
        assert_eq!(q(&|q| q.tag = Some("clutch".into())).len(), 1);
        assert_eq!(q(&|q| q.game = Some("Fortnite".into())).len(), 1);
        assert_eq!(q(&|q| q.search = "two".into()).len(), 1);
        assert_eq!(q(&|q| q.search = "1v4".into()).len(), 1);
        assert_eq!(q(&|q| q.since = Some(i64::MAX)).len(), 0);
        let f = lib.filters().unwrap();
        assert_eq!(f.games, vec!["Fortnite"]);
        assert_eq!(f.tags, vec!["1v4", "clutch"]);

        let new = lib.rename(one.id, "Insane ace?").unwrap();
        assert!(new.ends_with("Insane ace.mp4") && new.exists());
        assert!(sidecar_path(&new).exists(), "sidecar must follow the rename");
        assert!(lib.rename(one.id, "Clip two").is_err(), "name clash must be refused");

        lib.delete(one.id).unwrap();
        assert!(!new.exists());
        assert_eq!(lib.storage().unwrap().clips, 1);

        // A file removed outside Clipr disappears on the next scan.
        fs::remove_file(clips.join("Clip two.mp4")).unwrap();
        assert_eq!(lib.scan(&clips, Path::new("ffmpeg")).unwrap().removed, 1);
        assert_eq!(lib.list(&Query::default()).unwrap().len(), 0);
        let _ = fs::remove_dir_all(&tmp);
    }
}
