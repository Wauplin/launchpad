//! Recall in Home's backups: each workspace's memory and ledger, so a restored Home (a restart on a Space, an
//! update, a restore) indexes only what is new instead of every session again.
//!
//! - Taken (`backup_files`, from `home_backup::backup` through `Extensions::backup_files`) under the indexer's writer
//!   lock (`index::Service::writer`), so no Funes writer and no ledger commit runs meanwhile: the ledger (copied by
//!   SQLite, `Ledger::copy_to`) and the Funes files agree. Files the destination lacks are copied under the lock too
//!   (Funes compaction deletes old files), then uploaded by the backup. Each file is a content-addressed object, so a
//!   backup uploads only the Funes files that are new since the last one (Lance data files never change).
//! - Only with a new copy of `state.db`, and taken before it, so a restored index never runs ahead of the database
//!   restored with it; on the minute timer at most every `EVERY_MS`, and only when the ledger moved (`Ledger::mark`).
//!   Other backups list the last snapshot again.
//! - One set per workspace, restored whole or not at all: `<data>/recall/snapshot/<workspace>/` with `snapshot.json`
//!   (written last), then `import` at Home's start checks it (format, workspace, every file with its size, the
//!   converter, embedder and Funes versions, `Compat`) and moves it to `<data>/recall/ws/<workspace>`. Anything else
//!   is logged and dropped: the worker builds the memory again, as before.
//!
//! Nothing here fails a backup or Home's start.
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use anyhow::{Context, Result, bail, ensure};
use launchpad_core::App;
use launchpad_core::home_backup::{ExtraFile, When};
use launchpad_core::util::now_ms;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::convert::CONVERTER_VERSION;
use crate::funes;
use crate::index::{self, service};
use crate::ledger::Ledger;

/// The layout of `snapshot.json`; another one is not imported.
const FORMAT: u32 = 1;
/// On the minute timer, a workspace's snapshot is taken again at most this often (a planned stop, Back up now and
/// Update Home take it whenever the ledger moved).
const EVERY_MS: i64 = 30 * 60 * 1000;
/// How long a snapshot waits for a running `funes index` before the backup lists the last snapshot again.
const LOCK_WAIT: Duration = Duration::from_secs(60);

/// What a memory was built with. A memory from another converter, embedder or Funes is not reused.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct Compat {
    pub converter: u32,
    /// The embedder's revision (None: its weights are missing).
    pub embedder: Option<String>,
    /// `funes --version` (None: the program is missing).
    pub funes: Option<String>,
}

impl Compat {
    pub fn current(app: &App) -> Compat {
        Compat { converter: CONVERTER_VERSION, embedder: funes::model_revision(app, funes::EMBEDDER), funes: funes::version(app) }
    }

    /// Why a memory built with `self` cannot be reused with `now` (None: it can). An unknown value on either side
    /// is no reason.
    pub fn mismatch(&self, now: &Compat) -> Option<String> {
        let differs = |a: &Option<String>, b: &Option<String>| matches!((a, b), (Some(a), Some(b)) if a != b);
        if self.converter != now.converter {
            Some(format!("converter {} instead of {}", self.converter, now.converter))
        } else if differs(&self.embedder, &now.embedder) {
            Some(format!("embedder revision {} instead of {}", self.embedder.as_deref().unwrap_or("?"), now.embedder.as_deref().unwrap_or("?")))
        } else if differs(&self.funes, &now.funes) {
            Some(format!("{} instead of {}", self.funes.as_deref().unwrap_or("?"), now.funes.as_deref().unwrap_or("?")))
        } else {
            None
        }
    }

    /// What a ledger records (`converter`, `embedder`, `funes` meta).
    pub fn of_ledger(ledger: &Ledger) -> Result<Compat> {
        Ok(Compat {
            converter: ledger.meta("converter")?.and_then(|v| v.parse().ok()).unwrap_or(CONVERTER_VERSION),
            embedder: ledger.meta("embedder")?,
            funes: ledger.meta("funes")?,
        })
    }

    /// Records the known values in a ledger.
    pub fn record(&self, ledger: &Ledger) -> Result<()> {
        ledger.set_meta("converter", &self.converter.to_string())?;
        for (key, value) in [("embedder", &self.embedder), ("funes", &self.funes)] {
            if let Some(v) = value {
                ledger.set_meta(key, v)?;
            }
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct SnapFile {
    /// Relative to the workspace's folder: `ledger.db`, `funes/…`.
    pub path: String,
    pub sha256: String,
    pub size: u64,
}

/// `snapshot.json`: the last file of a snapshot.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Info {
    pub format: u32,
    pub workspace: String,
    pub taken_at: i64,
    pub compat: Compat,
    pub files: Vec<SnapFile>,
}

/// The last snapshot of a workspace this Home took.
#[derive(Clone)]
struct Taken {
    at: i64,
    mark: String,
    files: Vec<ExtraFile>,
}

/// Per daemon: the last snapshot of each workspace, and the hashes of the Funes files already read.
#[derive(Default)]
pub struct State {
    taken: Mutex<HashMap<String, Taken>>,
    /// By path: size, modification time (ns) and SHA-256.
    hashes: Mutex<HashMap<PathBuf, (u64, i128, String)>>,
}

fn state(app: &App) -> Arc<State> {
    app.extras.get::<State>()
}

/// Where snapshots wait to be uploaded (each file deleted once read by the backup).
fn outgoing(root: &Path) -> PathBuf {
    root.join("outgoing")
}

/// Where a restore puts each workspace's snapshot: `<data>/recall/snapshot/<workspace>/`.
fn incoming(root: &Path) -> PathBuf {
    root.join("snapshot")
}

fn valid_ws(ws: &str) -> bool {
    !ws.is_empty() && ws.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

/// A rebuild deleted the memory: the next backup takes it again.
pub fn forget(app: &App, ws: &str) {
    state(app).taken.lock().unwrap().remove(ws);
}

/// `Extensions::backup_files`: one set per workspace with a ledger, taken now when due (see the module), else the
/// last one again. A failure is logged; that workspace's last snapshot, if any, is listed again.
pub async fn backup_files(app: &App, when: When, fresh: bool, in_destination: &HashSet<String>) -> Vec<Vec<ExtraFile>> {
    if !index::on_home(app) {
        return vec![];
    }
    let root = funes::root(app);
    let mut workspaces: Vec<String> = std::fs::read_dir(root.join("ws")).map(|rd| rd.flatten().filter_map(|e| e.file_name().to_str().map(str::to_string)).filter(|n| valid_ws(n)).collect()).unwrap_or_default();
    workspaces.sort();
    let st = state(app);
    if fresh {
        // Copies a failed backup left behind.
        let _ = tokio::fs::remove_dir_all(outgoing(&root)).await;
    }
    let compat = if fresh { Some(Compat::current(app)) } else { None };
    let in_destination = Arc::new(in_destination.clone());
    let mut sets = vec![];
    for ws in workspaces {
        // A snapshot listed again must still be whole in the destination (its upload may have failed, or pruning
        // removed files of a set a backup left out): else it is taken again in full, never left out each time.
        let last = st.taken.lock().unwrap().get(&ws).cloned().filter(|t| t.files.iter().all(|f| in_destination.contains(&f.sha256)));
        let due = fresh && (when != When::Due || last.as_ref().is_none_or(|t| now_ms() - t.at >= EVERY_MS));
        if due && let Some(compat) = &compat {
            match take_locked(app, &ws, compat.clone(), in_destination.clone(), last.as_ref().map(|t| t.mark.clone())).await {
                Ok(Some((mark, files))) => {
                    let kept = files.iter().map(|f| ExtraFile { upload: None, ..f.clone() }).collect();
                    st.taken.lock().unwrap().insert(ws.clone(), Taken { at: now_ms(), mark, files: kept });
                    sets.push(files);
                    continue;
                }
                Ok(None) => {}
                Err(e) => tracing::info!("recall: the index of workspace {ws} is not in this backup: {e:#}"),
            }
        }
        if let Some(t) = last {
            sets.push(t.files);
        }
    }
    sets
}

/// `take` under the writer lock. None: nothing changed since `last_mark` (or no ledger).
async fn take_locked(app: &App, ws: &str, compat: Compat, in_destination: Arc<HashSet<String>>, last_mark: Option<String>) -> Result<Option<(String, Vec<ExtraFile>)>> {
    let svc = service(app);
    let Ok(_writer) = tokio::time::timeout(LOCK_WAIT, svc.writer.lock()).await else { bail!("the indexer kept the memory busy") };
    let dir = index::workspace_dir(app, ws)?;
    if !dir.join("ledger.db").exists() {
        return Ok(None);
    }
    let root = funes::root(app);
    let st = state(app);
    let ws = ws.to_string();
    tokio::task::spawn_blocking(move || {
        let mut hashes = std::mem::take(&mut *st.hashes.lock().unwrap());
        let out = take(&dir, &ws, &outgoing(&root).join(&ws), &compat, &|h| in_destination.contains(h), &mut hashes, last_mark.as_deref());
        *st.hashes.lock().unwrap() = hashes;
        out
    })
    .await?
}

fn sha256(data: &[u8]) -> String {
    hex::encode(Sha256::digest(data))
}

fn files_under(dir: &Path, out: &mut Vec<PathBuf>) -> std::io::Result<()> {
    let mut entries: Vec<_> = std::fs::read_dir(dir)?.flatten().collect();
    entries.sort_by_key(|e| e.file_name());
    for e in entries {
        let ft = e.file_type()?;
        if ft.is_dir() {
            files_under(&e.path(), out)?;
        } else if ft.is_file() {
            out.push(e.path());
        }
    }
    Ok(())
}

/// One snapshot of a workspace's folder `dir` (the caller holds the writer lock): the ledger's copy, every Funes
/// file, then `snapshot.json`, as backup files named `recall/snapshot/<ws>/<path>`. Files the destination lacks are
/// copied into `out` for the upload. None when the ledger did not move since `last_mark`.
pub fn take(dir: &Path, ws: &str, out: &Path, compat: &Compat, in_destination: &dyn Fn(&str) -> bool, hashes: &mut HashMap<PathBuf, (u64, i128, String)>, last_mark: Option<&str>) -> Result<Option<(String, Vec<ExtraFile>)>> {
    ensure!(valid_ws(ws), "not a workspace ID: {ws}");
    let ledger = Ledger::open(dir)?;
    let mark = ledger.mark()?;
    if last_mark == Some(mark.as_str()) {
        return Ok(None);
    }
    // The memory as the ledger describes it (`open_for_writing` records what it was built with).
    let compat = Compat { converter: compat.converter, ..Compat::of_ledger(&ledger)? };
    let _ = std::fs::remove_dir_all(out);
    std::fs::create_dir_all(out).with_context(|| format!("creating {}", out.display()))?;
    let name = |path: &str| format!("recall/snapshot/{ws}/{path}");
    let mut files: Vec<ExtraFile> = vec![];
    let mut listed: Vec<SnapFile> = vec![];
    let mut staged: HashSet<String> = HashSet::new();
    let mut add = |path: String, data: Option<Vec<u8>>, source: &Path, sha: String, size: u64, files: &mut Vec<ExtraFile>| -> Result<()> {
        let mut upload = None;
        if !in_destination(&sha) && staged.insert(sha.clone()) {
            let target = out.join(&sha);
            match data {
                Some(d) => std::fs::write(&target, d),
                None => std::fs::copy(source, &target).map(|_| ()),
            }
            .with_context(|| format!("copying {}", source.display()))?;
            upload = Some(target);
        }
        files.push(ExtraFile { name: name(&path), sha256: sha.clone(), size, upload });
        listed.push(SnapFile { path, sha256: sha, size });
        Ok(())
    };
    // The ledger: a copy SQLite makes consistent, then hashed.
    let copy = out.join("ledger.copy");
    ledger.copy_to(&copy)?;
    let data = std::fs::read(&copy)?;
    let _ = std::fs::remove_file(&copy);
    add("ledger.db".into(), Some(data.clone()), &copy, sha256(&data), data.len() as u64, &mut files)?;
    // The Funes files, hashed once each (by size and modification time).
    let mut paths = vec![];
    if dir.join("funes").exists() {
        files_under(&dir.join("funes"), &mut paths)?;
    }
    let mut seen = HashSet::new();
    for p in paths {
        let rel = p.strip_prefix(dir)?.to_string_lossy().into_owned();
        let meta = std::fs::metadata(&p)?;
        let mtime = meta.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_nanos() as i128);
        let key = (meta.len(), mtime);
        let (sha, data) = match hashes.get(&p) {
            Some((len, m, sha)) if (*len, *m) == key => (sha.clone(), None),
            _ => {
                let data = std::fs::read(&p).with_context(|| format!("reading {}", p.display()))?;
                let sha = sha256(&data);
                hashes.insert(p.clone(), (data.len() as u64, mtime, sha.clone()));
                (sha, Some(data))
            }
        };
        let size = data.as_ref().map_or(meta.len(), |d| d.len() as u64);
        seen.insert(p.clone());
        add(rel, data, &p, sha, size, &mut files)?;
    }
    // Files gone from this memory leave the cache.
    hashes.retain(|p, _| !p.starts_with(dir) || seen.contains(p));
    let info = Info { format: FORMAT, workspace: ws.to_string(), taken_at: now_ms(), compat, files: listed };
    let json = serde_json::to_vec_pretty(&info)?;
    let sha = sha256(&json);
    let target = out.join(&sha);
    std::fs::write(&target, &json)?;
    files.push(ExtraFile { name: name("snapshot.json"), sha256: sha, size: json.len() as u64, upload: Some(target) });
    Ok(Some((mark, files)))
}

/// Home's start, before the worker: brings back the snapshots a restore wrote, then removes them. Each is logged.
pub fn import_all(app: &App) {
    let root = funes::root(app);
    let _ = std::fs::remove_dir_all(outgoing(&root));
    let Ok(rd) = std::fs::read_dir(incoming(&root)) else { return };
    let compat = Compat::current(app);
    for e in rd.flatten() {
        let ws = e.file_name().to_string_lossy().into_owned();
        match import(&root, &ws, &compat, now_ms()) {
            Ok(info) => tracing::info!("recall: the index of workspace {ws} is back from the backup (taken {}, {} files): only new turns are indexed", info.taken_at, info.files.len()),
            Err(e) => tracing::info!("recall: the index of workspace {ws} in the backup is not used, Home indexes it again: {e:#}"),
        }
        let _ = std::fs::remove_dir_all(e.path());
    }
    let _ = std::fs::remove_dir(incoming(&root));
}

/// Checks the snapshot at `<root>/snapshot/<ws>` and moves it to `<root>/ws/<ws>`. An error leaves the workspace's
/// memory as it was (none after a restore), so the worker builds it again.
pub fn import(root: &Path, ws: &str, now: &Compat, at: i64) -> Result<Info> {
    ensure!(valid_ws(ws), "not a workspace ID");
    let snap = incoming(root).join(ws);
    let info: Info = serde_json::from_slice(&std::fs::read(snap.join("snapshot.json")).context("snapshot.json is missing: the restore stopped before the end")?).context("snapshot.json does not read")?;
    ensure!(info.format == FORMAT, "snapshot format {} instead of {FORMAT}", info.format);
    ensure!(info.workspace == ws, "the snapshot is of workspace {}", info.workspace);
    if let Some(why) = info.compat.mismatch(now) {
        bail!("built with {why}");
    }
    for f in &info.files {
        let rel = Path::new(&f.path);
        ensure!(rel.components().all(|c| matches!(c, std::path::Component::Normal(_))), "a file outside the snapshot: {}", f.path);
        let len = std::fs::metadata(snap.join(rel)).with_context(|| format!("{} is missing", f.path))?.len();
        ensure!(len == f.size, "{} has {len} bytes instead of {}", f.path, f.size);
    }
    ensure!(info.files.iter().any(|f| f.path == "ledger.db"), "the ledger is missing");
    let ledger = Ledger::open(&snap)?;
    if let Some(why) = Compat::of_ledger(&ledger)?.mismatch(now) {
        bail!("its ledger was built with {why}");
    }
    let totals = ledger.totals()?;
    ensure!(totals.turns == 0 || snap.join("funes").join("memory").exists(), "the ledger lists turns but the Funes memory is missing");
    let target = root.join("ws").join(ws);
    ensure!(!target.exists(), "Home already has an index for it");
    ledger.set_meta("restored_at", &at.to_string())?;
    drop(ledger);
    std::fs::remove_file(snap.join("snapshot.json"))?;
    std::fs::create_dir_all(root.join("ws"))?;
    std::fs::rename(&snap, &target).with_context(|| format!("moving {} to {}", snap.display(), target.display()))?;
    Ok(info)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ledger::TurnRow;

    fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("lp-recall-snapshot-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    /// What a restore does with a backup's files: each `recall/snapshot/…` object at `<data>/recall/snapshot/…`.
    fn restore(files: &[ExtraFile], objects: &HashMap<String, Vec<u8>>, data: &Path) {
        for f in files {
            let path = data.join(&f.name);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, &objects[&f.sha256]).unwrap();
        }
    }

    #[test]
    fn a_snapshot_comes_back_with_its_cursors_and_uploads_only_new_files() {
        let base = temp("roundtrip");
        let (data, out) = (base.join("home"), base.join("out"));
        let root = data.join("recall");
        let dir = root.join("ws").join("ws1");
        let compat = Compat { converter: CONVERTER_VERSION, embedder: Some("rev1".into()), funes: Some("funes 1.0".into()) };
        let ledger = Ledger::open(&dir).unwrap();
        compat.record(&ledger).unwrap();
        ledger.commit("s1", 7, &[TurnRow { fseq: 0, lp_seq: 1, lp_end: 6, ts: 10 }], 2, 0, 100).unwrap();
        std::fs::create_dir_all(dir.join("funes/memory/chunks.lance/data")).unwrap();
        std::fs::write(dir.join("funes/memory/chunks.lance/data/a.lance"), b"vectors of turn 0").unwrap();
        std::fs::write(dir.join("funes/index-coverage.json"), b"{}").unwrap();

        // The destination: objects by hash, filled from each snapshot's uploads.
        let mut objects: HashMap<String, Vec<u8>> = HashMap::new();
        let mut hashes = HashMap::new();
        let upload = |files: &[ExtraFile], objects: &mut HashMap<String, Vec<u8>>| -> usize {
            let mut n = 0;
            for f in files {
                if let Some(p) = &f.upload {
                    objects.insert(f.sha256.clone(), std::fs::read(p).unwrap());
                    n += 1;
                }
            }
            n
        };
        let (mark, first) = take(&dir, "ws1", &out, &compat, &|_| false, &mut hashes, None).unwrap().unwrap();
        assert_eq!(first.last().unwrap().name, "recall/snapshot/ws1/snapshot.json");
        assert_eq!(upload(&first, &mut objects), 4);
        // Nothing moved: no new snapshot.
        assert!(take(&dir, "ws1", &out, &compat, &|h| objects.contains_key(h), &mut hashes, Some(&mark)).unwrap().is_none());
        // A new turn: only the new Funes file, the ledger and snapshot.json are uploaded.
        ledger.commit("s1", 9, &[TurnRow { fseq: 1, lp_seq: 8, lp_end: 9, ts: 20 }], 1, 0, 101).unwrap();
        std::fs::write(dir.join("funes/memory/chunks.lance/data/b.lance"), b"vectors of turn 1").unwrap();
        let known = objects.clone();
        let (_, second) = take(&dir, "ws1", &out, &compat, &|h| known.contains_key(h), &mut hashes, Some(&mark)).unwrap().unwrap();
        assert_eq!(upload(&second, &mut objects), 3);

        // Restored on an empty Home: the cursors and turns are back, so only events after seq 9 are indexed.
        let fresh = base.join("restored");
        restore(&second, &objects, &fresh);
        let froot = fresh.join("recall");
        let info = import(&froot, "ws1", &compat, 5).unwrap();
        assert_eq!(info.files.len(), 4);
        let back = Ledger::open(&froot.join("ws/ws1")).unwrap();
        let row = back.session("s1").unwrap();
        assert_eq!((row.cursor, row.next_fseq, row.turns), (9, 2, 2));
        assert_eq!(back.meta("restored_at").unwrap().as_deref(), Some("5"));
        assert_eq!(std::fs::read(froot.join("ws/ws1/funes/memory/chunks.lance/data/b.lance")).unwrap(), b"vectors of turn 1");
        assert!(!froot.join("snapshot/ws1").exists() && !froot.join("ws/ws1/snapshot.json").exists());

        // Another embedder, Funes or converter: not imported (the worker indexes again).
        let other = base.join("other");
        restore(&second, &objects, &other);
        let oroot = other.join("recall");
        let newer = Compat { embedder: Some("rev2".into()), ..compat.clone() };
        assert!(format!("{:#}", import(&oroot, "ws1", &newer, 5).unwrap_err()).contains("embedder revision rev1 instead of rev2"));
        assert!(!oroot.join("ws/ws1").exists());
        // Unknown values (no program or weights now) are no reason.
        assert!(Compat { embedder: None, funes: None, ..compat.clone() }.mismatch(&compat).is_none());
        assert!(Compat { converter: CONVERTER_VERSION + 1, ..compat.clone() }.mismatch(&compat).is_some());

        // A restore that stopped early (snapshot.json is written last), a truncated file, another workspace's set.
        let partial = base.join("partial");
        restore(&second[..second.len() - 1], &objects, &partial);
        assert!(format!("{:#}", import(&partial.join("recall"), "ws1", &compat, 5).unwrap_err()).contains("snapshot.json is missing"));
        let cut = base.join("cut");
        restore(&second, &objects, &cut);
        std::fs::write(cut.join("recall/snapshot/ws1/funes/memory/chunks.lance/data/b.lance"), b"vec").unwrap();
        assert!(format!("{:#}", import(&cut.join("recall"), "ws1", &compat, 5).unwrap_err()).contains("has 3 bytes"));
        std::fs::rename(cut.join("recall/snapshot/ws1"), cut.join("recall/snapshot/ws2")).unwrap();
        assert!(format!("{:#}", import(&cut.join("recall"), "ws2", &compat, 5).unwrap_err()).contains("of workspace ws1"));
        let _ = std::fs::remove_dir_all(&base);
    }
}
