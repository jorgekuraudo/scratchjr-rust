//! Local project persistence and `.sjr` import/export.
//!
//! Projects live in a native SQLite database at
//! `<data-dir>/ScratchJr.db` using the exact original Electron/sql.js schema
//! (`PROJECTS`, `USERSHAPES`, `USERBKGS`, `PROJECTFILES`).  Project JSON and
//! thumbnail metadata are stored in `PROJECTS`, and all project media
//! (characters, backgrounds, sounds, thumbnails) is mirrored in
//! `PROJECTFILES` as base64 contents keyed by filename while also being kept
//! under `projects/<id>/media/...` for fast rendering.
//!
//! Library assets are resolved read-only from the bundled `assets/` directory.

use crate::model::{Project, PROJECT_VERSION};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::ffi::{CStr, CString};
use std::fs;
use std::io::{Cursor, Read, Write};
use std::os::raw::{c_char, c_int, c_void};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

pub const MEDIA_CATEGORIES: [&str; 4] = ["characters", "backgrounds", "sounds", "thumbnails"];

// ---- minimal safe wrapper around the system SQLite C library ---------------

mod sqlite {
    use super::*;
    #[repr(C)]
    struct Sqlite {
        _private: [u8; 0],
    }
    #[repr(C)]
    struct StmtRaw {
        _private: [u8; 0],
    }
    #[link(name = "sqlite3")]
    extern "C" {
        fn sqlite3_open(filename: *const c_char, db: *mut *mut Sqlite) -> c_int;
        fn sqlite3_close(db: *mut Sqlite) -> c_int;
        fn sqlite3_errmsg(db: *mut Sqlite) -> *const c_char;
        fn sqlite3_exec(
            db: *mut Sqlite,
            sql: *const c_char,
            cb: *const c_void,
            arg: *mut c_void,
            err: *mut *mut c_char,
        ) -> c_int;
        fn sqlite3_free(ptr: *mut c_void);
        fn sqlite3_prepare_v2(
            db: *mut Sqlite,
            sql: *const c_char,
            n: c_int,
            stmt: *mut *mut StmtRaw,
            tail: *mut *const c_char,
        ) -> c_int;
        fn sqlite3_bind_text(
            stmt: *mut StmtRaw,
            idx: c_int,
            text: *const c_char,
            n: c_int,
            destructor: *const c_void,
        ) -> c_int;
        fn sqlite3_bind_int64(stmt: *mut StmtRaw, idx: c_int, v: i64) -> c_int;
        fn sqlite3_step(stmt: *mut StmtRaw) -> c_int;
        fn sqlite3_column_text(stmt: *mut StmtRaw, col: c_int) -> *const u8;
        fn sqlite3_column_bytes(stmt: *mut StmtRaw, col: c_int) -> c_int;
        fn sqlite3_column_int64(stmt: *mut StmtRaw, col: c_int) -> i64;
        fn sqlite3_finalize(stmt: *mut StmtRaw) -> c_int;
    }
    const SQLITE_OK: c_int = 0;
    const SQLITE_ROW: c_int = 100;
    const SQLITE_DONE: c_int = 101;

    pub struct Db {
        raw: *mut Sqlite,
    }

    impl Drop for Db {
        fn drop(&mut self) {
            unsafe {
                sqlite3_close(self.raw);
            }
        }
    }

    impl Db {
        pub fn open(path: &Path) -> Result<Self, String> {
            let c = CString::new(path.to_string_lossy().as_bytes())
                .map_err(|_| "invalid database path".to_string())?;
            let mut raw = std::ptr::null_mut();
            let rc = unsafe { sqlite3_open(c.as_ptr(), &mut raw) };
            if rc != SQLITE_OK {
                let msg = if raw.is_null() {
                    "cannot open database".to_string()
                } else {
                    unsafe { CStr::from_ptr(sqlite3_errmsg(raw)) }
                        .to_string_lossy()
                        .to_string()
                };
                if !raw.is_null() {
                    unsafe {
                        sqlite3_close(raw);
                    }
                }
                return Err(format!("sqlite open failed: {msg}"));
            }
            Ok(Self { raw })
        }

        fn err(&self) -> String {
            unsafe { CStr::from_ptr(sqlite3_errmsg(self.raw)) }
                .to_string_lossy()
                .to_string()
        }

        pub fn exec(&self, sql: &str) -> Result<(), String> {
            let c = CString::new(sql).map_err(|_| "invalid SQL".to_string())?;
            let mut err: *mut c_char = std::ptr::null_mut();
            let rc = unsafe {
                sqlite3_exec(
                    self.raw,
                    c.as_ptr(),
                    std::ptr::null(),
                    std::ptr::null_mut(),
                    &mut err,
                )
            };
            if rc != SQLITE_OK {
                let msg = if err.is_null() {
                    self.err()
                } else {
                    let m = unsafe { CStr::from_ptr(err) }.to_string_lossy().to_string();
                    unsafe { sqlite3_free(err.cast()) };
                    m
                };
                return Err(format!("sqlite error: {msg}"));
            }
            Ok(())
        }

        pub fn prepare(&self, sql: &str) -> Result<Stmt<'_>, String> {
            let c = CString::new(sql).map_err(|_| "invalid SQL".to_string())?;
            let mut stmt = std::ptr::null_mut();
            let rc = unsafe {
                sqlite3_prepare_v2(self.raw, c.as_ptr(), -1, &mut stmt, std::ptr::null_mut())
            };
            if rc != SQLITE_OK {
                return Err(format!("sqlite prepare failed: {}", self.err()));
            }
            Ok(Stmt {
                raw: stmt,
                db: self,
            })
        }
    }

    pub struct Stmt<'a> {
        raw: *mut StmtRaw,
        db: &'a Db,
    }

    impl Drop for Stmt<'_> {
        fn drop(&mut self) {
            unsafe {
                sqlite3_finalize(self.raw);
            }
        }
    }

    impl Stmt<'_> {
        pub fn bind_text(&mut self, idx: c_int, value: &str) -> Result<(), String> {
            // -1 length means NUL-terminated, -1 pointer is SQLITE_TRANSIENT so
            // SQLite makes its own copy of the string.
            let c = CString::new(value).map_err(|_| "NUL in SQL value".to_string())?;
            let rc = unsafe {
                sqlite3_bind_text(self.raw, idx, c.as_ptr(), -1, (-1isize) as *const c_void)
            };
            if rc != SQLITE_OK {
                return Err(format!("sqlite bind failed: {}", self.db.err()));
            }
            Ok(())
        }

        pub fn bind_i64(&mut self, idx: c_int, value: i64) -> Result<(), String> {
            let rc = unsafe { sqlite3_bind_int64(self.raw, idx, value) };
            if rc != SQLITE_OK {
                return Err(format!("sqlite bind failed: {}", self.db.err()));
            }
            Ok(())
        }

        /// Returns true when a row is available.
        pub fn step(&mut self) -> Result<bool, String> {
            let rc = unsafe { sqlite3_step(self.raw) };
            if rc == SQLITE_ROW {
                Ok(true)
            } else if rc == SQLITE_DONE {
                Ok(false)
            } else {
                Err(format!("sqlite step failed: {}", self.db.err()))
            }
        }

        pub fn text(&self, col: c_int) -> Option<String> {
            unsafe {
                let ptr = sqlite3_column_text(self.raw, col);
                if ptr.is_null() {
                    return None;
                }
                let len = sqlite3_column_bytes(self.raw, col).max(0) as usize;
                let bytes = std::slice::from_raw_parts(ptr, len);
                Some(String::from_utf8_lossy(bytes).to_string())
            }
        }

        pub fn i64(&self, col: c_int) -> i64 {
            unsafe { sqlite3_column_int64(self.raw, col) }
        }
    }
}

fn b64_encode(data: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for chunk in data.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = *chunk.get(1).unwrap_or(&0) as u32;
        let b2 = *chunk.get(2).unwrap_or(&0) as u32;
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(T[((n >> 18) & 63) as usize] as char);
        out.push(T[((n >> 12) & 63) as usize] as char);
        out.push(if chunk.len() > 1 {
            T[((n >> 6) & 63) as usize] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            T[(n & 63) as usize] as char
        } else {
            '='
        });
    }
    out
}

fn b64_decode(s: &str) -> Option<Vec<u8>> {
    let mut lookup = [255u8; 256];
    for (i, c) in b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/"
        .iter()
        .enumerate()
    {
        lookup[*c as usize] = i as u8;
    }
    let mut acc = 0u32;
    let mut bits = 0u32;
    let mut out = Vec::new();
    for c in s.bytes() {
        if c == b'=' || c.is_ascii_whitespace() {
            continue;
        }
        let v = lookup[c as usize];
        if v == 255 {
            continue;
        }
        acc = (acc << 6) | v as u32;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push(((acc >> bits) & 255) as u8);
        }
    }
    Some(out)
}

#[derive(Clone, Debug)]
pub struct StoredProject {
    pub id: String,
    pub name: String,
    pub mtime: u64,
    pub ctime: u64,
    pub page_count: u32,
}

#[derive(Clone, Debug, Default)]
pub struct ExportReport {
    pub bytes: usize,
    pub assets: usize,
    pub missing: Vec<String>,
}

#[derive(Clone, Debug)]
pub struct AppStore {
    root: PathBuf,
    assets: PathBuf,
}

fn now_millis() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0)
}

/// Validate a media file name so imported archives cannot escape the project
/// directory through `../` or absolute paths.
pub fn safe_media_name(name: &str) -> bool {
    !name.is_empty()
        && name != "."
        && name != ".."
        && !name.contains('/')
        && !name.contains('\\')
        && !name.contains('\0')
}

impl AppStore {
    /// Open the store in an explicit root directory (used by tests and by the
    /// `SCRATCHJR_RUST_DATA` override).
    pub fn at(root: impl Into<PathBuf>, assets: impl Into<PathBuf>) -> Self {
        Self {
            root: root.into(),
            assets: assets.into(),
        }
    }

    /// Default per-user data directory on macOS, with Linux fallbacks for
    /// cross-platform experiments.
    pub fn default_store(assets: impl Into<PathBuf>) -> Result<Self, String> {
        let root = if let Ok(custom) = std::env::var("SCRATCHJR_RUST_DATA") {
            PathBuf::from(custom)
        } else {
            let home = std::env::var_os("HOME").map(PathBuf::from).ok_or_else(|| {
                "HOME is not set; cannot locate application data directory".to_string()
            })?;
            home.join("Library")
                .join("Application Support")
                .join("ScratchJrRust")
        };
        let store = Self::at(root, assets);
        store.ensure_dirs()?;
        Ok(store)
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn assets_root(&self) -> &Path {
        &self.assets
    }

    fn projects_dir(&self) -> PathBuf {
        self.root.join("projects")
    }

    fn db_path(&self) -> PathBuf {
        self.root.join("ScratchJr.db")
    }

    /// Open the native SQLite database for one operation (connections are
    /// short-lived so `AppStore` stays cheap to clone and send between threads).
    fn with_db<T>(&self, f: impl FnOnce(&sqlite::Db) -> Result<T, String>) -> Result<T, String> {
        self.ensure_dirs_only()?;
        let db = sqlite::Db::open(&self.db_path())?;
        db.exec(
            "CREATE TABLE IF NOT EXISTS PROJECTS (ID INTEGER PRIMARY KEY AUTOINCREMENT, CTIME DATETIME DEFAULT CURRENT_TIMESTAMP, MTIME DATETIME, ALTMD5 TEXT, POS INTEGER, NAME TEXT, JSON TEXT, THUMBNAIL TEXT, OWNER TEXT, GALLERY TEXT, DELETED TEXT, VERSION TEXT)",
        )?;
        db.exec(
            "CREATE TABLE IF NOT EXISTS USERSHAPES (ID INTEGER PRIMARY KEY AUTOINCREMENT, CTIME DATETIME DEFAULT CURRENT_TIMESTAMP, MD5 TEXT, ALTMD5 TEXT, WIDTH TEXT, HEIGHT TEXT, EXT TEXT, NAME TEXT, OWNER TEXT, SCALE TEXT, VERSION TEXT)",
        )?;
        db.exec(
            "CREATE TABLE IF NOT EXISTS USERBKGS (ID INTEGER PRIMARY KEY AUTOINCREMENT, CTIME DATETIME DEFAULT CURRENT_TIMESTAMP, MD5 TEXT, ALTMD5 TEXT, WIDTH TEXT, HEIGHT TEXT, EXT TEXT, OWNER TEXT, VERSION TEXT)",
        )?;
        db.exec("CREATE TABLE IF NOT EXISTS PROJECTFILES (MD5 TEXT PRIMARY KEY, CONTENTS TEXT)")?;
        // Original schema migration: ISGIFT defaults to 0 (ignore when it exists).
        let _ = db.exec("ALTER TABLE PROJECTS ADD COLUMN ISGIFT INTEGER DEFAULT 0");
        f(&db)
    }

    /// Only creates the projects folder; does not recurse into `with_db`.
    fn ensure_dirs_only(&self) -> Result<(), String> {
        fs::create_dir_all(self.projects_dir())
            .map_err(|e| format!("cannot create {}: {e}", self.projects_dir().display()))
    }

    fn ensure_dirs(&self) -> Result<(), String> {
        self.ensure_dirs_only()?;
        // Ensure the SQLite schema exists, then migrate any legacy JSON-only
        // project folders from earlier Rust builds once.
        self.with_db(|db| {
            let mut st = db.prepare("SELECT COUNT(*) FROM PROJECTS")?;
            let has_rows = st.step()? && st.i64(0) > 0;
            drop(st);
            if !has_rows {
                self.migrate_legacy_projects(db)?;
            }
            Ok(())
        })
    }

    fn migrate_legacy_projects(&self, db: &sqlite::Db) -> Result<(), String> {
        let dir = self.projects_dir();
        let Ok(entries) = fs::read_dir(&dir) else {
            return Ok(());
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if !path.is_dir() {
                continue;
            }
            let meta_path = path.join("metadata.json");
            let Ok(text) = fs::read_to_string(&meta_path) else {
                continue;
            };
            let Ok(value) = serde_json::from_str::<Value>(&text) else {
                continue;
            };
            let name = value
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or("Project")
                .to_string();
            let thumb = value
                .get("thumbnail")
                .cloned()
                .unwrap_or_else(|| json!({"pagecount": 1}));
            let mtime = value
                .get("mtime")
                .and_then(|v| {
                    v.as_str()
                        .map(str::to_string)
                        .or_else(|| v.as_u64().map(|n| n.to_string()))
                })
                .unwrap_or_else(|| now_millis().to_string());
            let version = value
                .get("version")
                .and_then(Value::as_str)
                .unwrap_or(PROJECT_VERSION);
            let mut st = db.prepare(
                "INSERT INTO PROJECTS (NAME, JSON, THUMBNAIL, MTIME, DELETED, VERSION, ISGIFT) VALUES (?,?,?,?,?,?,0)",
            )?;
            st.bind_text(1, &name)?;
            st.bind_text(2, &text)?;
            st.bind_text(3, &serde_json::to_string(&thumb).unwrap_or_default())?;
            st.bind_text(4, &mtime)?;
            st.bind_text(5, "NO")?;
            st.bind_text(6, version)?;
            let _ = st.step();
            drop(st);
            // Index legacy media into PROJECTFILES as well.
            let media = path.join("media");
            for cat in MEDIA_CATEGORIES {
                let cdir = media.join(cat);
                if let Ok(files) = fs::read_dir(&cdir) {
                    for f in files.flatten() {
                        if let Ok(bytes) = fs::read(f.path()) {
                            let fname = f.file_name().to_string_lossy().to_string();
                            let _ = self.upsert_project_file(db, &fname, &bytes);
                        }
                    }
                }
            }
        }
        Ok(())
    }

    fn upsert_project_file(
        &self,
        db: &sqlite::Db,
        filename: &str,
        bytes: &[u8],
    ) -> Result<(), String> {
        let b64 = b64_encode(bytes);
        let mut st = db.prepare(
            "INSERT INTO PROJECTFILES (MD5, CONTENTS) VALUES (?,?) ON CONFLICT(MD5) DO UPDATE SET CONTENTS=excluded.CONTENTS",
        )?;
        st.bind_text(1, filename)?;
        st.bind_text(2, &b64)?;
        st.step()?;
        Ok(())
    }

    fn read_project_file_db(&self, filename: &str) -> Option<Vec<u8>> {
        self.with_db(|db| {
            let mut st = db.prepare("SELECT CONTENTS FROM PROJECTFILES WHERE MD5 = ?")?;
            st.bind_text(1, filename)?;
            if st.step()? {
                if let Some(text) = st.text(0) {
                    if let Some(data) = b64_decode(&text) {
                        return Ok(Some(data));
                    }
                }
            }
            Ok(None)
        })
        .ok()
        .flatten()
    }

    pub fn project_dir(&self, id: &str) -> PathBuf {
        self.projects_dir().join(id)
    }

    pub fn media_dir(&self, id: &str, category: &str) -> PathBuf {
        self.project_dir(id).join("media").join(category)
    }

    // ---- project lifecycle ------------------------------------------------

    pub fn list_projects(&self) -> Result<Vec<StoredProject>, String> {
        let mut out = Vec::new();
        self.with_db(|db| {
            let mut st = db.prepare(
                "SELECT ID, NAME, JSON, THUMBNAIL, MTIME FROM PROJECTS WHERE DELETED IS NULL OR DELETED != 'YES'",
            )?;
            while st.step()? {
                let id = st.i64(0).to_string();
                let mut name = st.text(1).unwrap_or_else(|| "Project".into());
                let json_text = st.text(2);
                let thumb_text = st.text(3);
                let mtime = st
                    .text(4)
                    .and_then(|s| s.parse::<u64>().ok())
                    .unwrap_or(0);
                let mut page_count = 1u32;
                let mut ctime = 0u64;
                if let Some(j) = &json_text {
                    if let Ok(v) = serde_json::from_str::<Value>(j) {
                        ctime = v
                            .get("ctime")
                            .and_then(|c| {
                                c.as_u64().or_else(|| c.as_str().and_then(|s| s.parse::<u64>().ok()))
                            })
                            .unwrap_or(0);
                    }
                }
                if ctime == 0 {
                    ctime = mtime;
                }
                if let Some(t) = &thumb_text {
                    if let Ok(v) = serde_json::from_str::<Value>(t) {
                        if let Some(pc) = v.get("pagecount").and_then(Value::as_u64) {
                            page_count = pc as u32;
                        }
                    }
                } else if let Some(j) = &json_text {
                    if let Ok(v) = serde_json::from_str::<Value>(j) {
                        if let Some(pc) = v
                            .get("thumbnail")
                            .and_then(|t| t.get("pagecount"))
                            .and_then(Value::as_u64)
                        {
                            page_count = pc as u32;
                        }
                        if let Some(n) = v.get("name").and_then(Value::as_str) {
                            name = n.to_string();
                        }
                    }
                }
                out.push(StoredProject {
                    id,
                    name,
                    mtime,
                    ctime,
                    page_count,
                });
            }
            Ok(())
        })?;
        out.sort_by(|a, b| b.ctime.cmp(&a.ctime).then_with(|| a.name.cmp(&b.name)));
        Ok(out)
    }

    pub fn load_project(&self, id: &str) -> Result<Project, String> {
        let numeric = id
            .parse::<i64>()
            .map_err(|_| format!("invalid project id {id:?}"))?;
        let text = self.with_db(|db| {
            let mut st = db.prepare(
                "SELECT JSON FROM PROJECTS WHERE ID = ? AND (DELETED IS NULL OR DELETED != 'YES')",
            )?;
            st.bind_i64(1, numeric)?;
            if st.step()? {
                if let Some(text) = st.text(0) {
                    return Ok(text);
                }
            }
            Err(format!("project {id} was not found"))
        })?;
        let value: Value =
            serde_json::from_str(&text).map_err(|e| format!("invalid project metadata: {e}"))?;
        Project::from_wrapper(&value)
    }

    pub fn save_project(&self, id: &str, project: &mut Project) -> Result<(), String> {
        self.ensure_dirs()?;
        self.ensure_dirs_only()?;
        let dir = self.project_dir(id);
        fs::create_dir_all(&dir).map_err(|e| format!("cannot create project folder: {e}"))?;
        project.meta.version = PROJECT_VERSION.into();
        let mtime = now_millis().to_string();
        project.meta.mtime = mtime.clone();
        if project.meta.ctime.is_empty() || project.meta.ctime == "0" {
            project.meta.ctime = mtime.clone();
        }
        let page_count = project.data.pages.len() as u32;
        match &mut project.meta.thumbnail {
            Some(t) => t.pagecount = page_count,
            None => {
                project.meta.thumbnail = Some(crate::model::Thumbnail {
                    pagecount: page_count,
                    md5: None,
                })
            }
        }
        // Render a real PNG thumbnail of page 1 and point the metadata wrapper
        // at it (matching the original cached thumbnail field).
        if let Ok(png) = crate::thumbnail::render_project_thumbnail(self, id, project) {
            let thumb_name = format!("thumb_{id}.png");
            if self
                .store_media(id, "thumbnails", &thumb_name, &png)
                .is_ok()
            {
                if let Some(t) = &mut project.meta.thumbnail {
                    t.md5 = Some(thumb_name);
                }
            }
        }
        let wrapper = project.to_wrapper_json();
        let data =
            serde_json::to_string(&wrapper).map_err(|e| format!("cannot encode project: {e}"))?;
        let version = project.meta.version.clone();
        let name = project.meta.name.clone();
        let thumbnail = project
            .meta
            .thumbnail
            .as_ref()
            .map(|t| json!({"pagecount": t.pagecount, "md5": t.md5}).to_string())
            .unwrap_or_else(|| "{\"pagecount\":1}".to_string());
        let is_gift =
            project.meta.is_gift.as_deref() == Some("1") || project.meta.is_gift.is_some();
        self.with_db(|db| {
            let mut exists = db.prepare("SELECT 1 FROM PROJECTS WHERE ID = ?")?;
            let numeric = id.parse::<i64>().ok();
            let mut found = false;
            if let Some(n) = numeric {
                exists.bind_i64(1, n)?;
                found = exists.step()?;
            }
            drop(exists);
            if found {
                let mut st = db.prepare(
                    "UPDATE PROJECTS SET NAME=?, JSON=?, THUMBNAIL=?, MTIME=?, DELETED='NO', VERSION=?, ISGIFT=? WHERE ID=?",
                )?;
                st.bind_text(1, &name)?;
                st.bind_text(2, &data)?;
                st.bind_text(3, &thumbnail)?;
                st.bind_text(4, &mtime)?;
                st.bind_text(5, &version)?;
                st.bind_i64(6, i64::from(is_gift))?;
                st.bind_i64(7, numeric.unwrap_or(0))?;
                st.step()?;
            } else {
                let mut st = db.prepare(
                    "INSERT INTO PROJECTS (NAME, JSON, THUMBNAIL, MTIME, DELETED, VERSION, ISGIFT) VALUES (?,?,?,?,?,?,?)",
                )?;
                st.bind_text(1, &name)?;
                st.bind_text(2, &data)?;
                st.bind_text(3, &thumbnail)?;
                st.bind_text(4, &mtime)?;
                st.bind_text(5, "NO")?;
                st.bind_text(6, &version)?;
                st.bind_i64(7, i64::from(is_gift))?;
                st.step()?;
            }
            Ok(())
        })?;
        // Keep a human-readable legacy metadata.json alongside the DB.
        let tmp = dir.join("metadata.json.tmp");
        fs::write(&tmp, data).map_err(|e| format!("cannot write project: {e}"))?;
        fs::rename(&tmp, dir.join("metadata.json"))
            .map_err(|e| format!("cannot commit project: {e}"))?;
        Ok(())
    }

    fn new_id(&self) -> String {
        let next = self
            .with_db(|db| {
                let mut st = db.prepare("SELECT COALESCE(MAX(ID), 0) + 1 FROM PROJECTS")?;
                let id = if st.step()? { st.i64(0) } else { 1 };
                Ok(id.max(1))
            })
            .unwrap_or(1);
        let mut n = next;
        loop {
            if !self.project_dir(&n.to_string()).exists() {
                return n.to_string();
            }
            n += 1;
        }
    }

    /// Create and persist a blank project.  The name gets a `N` suffix when
    /// needed so the lobby never shows two identical project names.
    pub fn create_project(&self, requested_name: &str) -> Result<(String, Project), String> {
        self.ensure_dirs()?;
        let name = self.unique_project_name(requested_name.trim());
        let mut project = Project::new(name);
        let id = self.new_id();
        self.save_project(&id, &mut project)?;
        Ok((id, project))
    }

    /// Default name for the "new project" tile (`Project 1`, `Project 2`, ...).
    pub fn next_default_project_name(&self) -> String {
        let existing: HashSet<String> = self
            .list_projects()
            .unwrap_or_default()
            .into_iter()
            .map(|p| p.name)
            .collect();
        let mut n = 1;
        loop {
            let candidate = format!("Project {n}");
            if !existing.contains(&candidate) {
                return candidate;
            }
            n += 1;
        }
    }

    pub fn unique_project_name(&self, base: &str) -> String {
        let base = if base.trim().is_empty() {
            "Project"
        } else {
            base.trim()
        };
        let existing: HashSet<String> = self
            .list_projects()
            .unwrap_or_default()
            .into_iter()
            .map(|p| p.name)
            .collect();
        if !existing.contains(base) {
            return base.to_string();
        }
        // If base ends in " N", continue that counter; otherwise use "base 2".
        let (stem, start) = match base.rsplit_once(' ') {
            Some((stem, tail)) if !stem.is_empty() && tail.parse::<u32>().is_ok() => {
                (stem.to_string(), tail.parse::<u32>().unwrap_or(1) + 1)
            }
            _ => (base.to_string(), 2),
        };
        let mut n = start;
        loop {
            let candidate = format!("{stem} {n}");
            if !existing.contains(&candidate) {
                return candidate;
            }
            n += 1;
        }
    }

    pub fn rename_project(&self, id: &str, new_name: &str) -> Result<(), String> {
        if new_name.trim().is_empty() {
            return Err("project name cannot be empty".into());
        }
        let mut project = self.load_project(id)?;
        project.rename(new_name.trim());
        self.save_project(id, &mut project)
    }

    pub fn duplicate_project(&self, id: &str) -> Result<(String, Project), String> {
        self.ensure_dirs()?;
        let project = self.load_project(id)?;
        let new_name = self.unique_project_name(&format!("{} copy", project.meta.name));
        let mut copy = project.duplicate_as(new_name);
        copy.meta.thumbnail = match copy.meta.thumbnail {
            Some(mut t) => {
                t.md5 = None;
                Some(t)
            }
            None => None,
        };
        let new_id = self.new_id();
        self.save_project(&new_id, &mut copy)?;
        // Copy every referenced media file (from disk or from PROJECTFILES)
        // into the duplicate project and index it in the DB.
        let mut seen = HashSet::new();
        for page in &project.data.pages {
            if let Some(bg) = &page.background {
                if seen.insert(("backgrounds".to_string(), bg.clone())) {
                    if let Some((_, data)) = self.read_project_media(id, bg) {
                        let _ = self.store_media(&new_id, "backgrounds", bg, &data);
                    }
                }
            }
            for spr in &page.sprites {
                if let Some(md5) = &spr.md5 {
                    if seen.insert(("characters".to_string(), md5.clone())) {
                        if let Some((_, data)) = self.read_project_media(id, md5) {
                            let _ = self.store_media(&new_id, "characters", md5, &data);
                        }
                    }
                }
                for snd in &spr.sounds {
                    if seen.insert(("sounds".to_string(), snd.clone())) {
                        if let Some((_, data)) = self.read_project_media(id, snd) {
                            let _ = self.store_media(&new_id, "sounds", snd, &data);
                        }
                    }
                }
            }
        }
        Ok((new_id, copy))
    }

    /// Soft-delete a project row (`DELETED='YES'`, matching the original
    /// schema) and remove its local media folder.
    pub fn delete_project(&self, id: &str) -> Result<(), String> {
        if id.is_empty() || id.contains('/') || id.contains('\\') || id == "." || id == ".." {
            return Err("invalid project id".into());
        }
        let numeric = id
            .parse::<i64>()
            .map_err(|_| "invalid project id".to_string())?;
        self.with_db(|db| {
            let mut st = db.prepare("UPDATE PROJECTS SET DELETED='YES' WHERE ID=?")?;
            st.bind_i64(1, numeric)?;
            st.step()?;
            Ok(())
        })?;
        let dir = self.project_dir(id);
        if dir.exists() {
            fs::remove_dir_all(&dir).map_err(|e| format!("cannot delete project: {e}"))?;
        }
        Ok(())
    }

    // ---- media ------------------------------------------------------------

    pub fn store_media(
        &self,
        id: &str,
        category: &str,
        filename: &str,
        bytes: &[u8],
    ) -> Result<PathBuf, String> {
        if !MEDIA_CATEGORIES.contains(&category) {
            return Err(format!("unknown media category {category:?}"));
        }
        if !safe_media_name(filename) {
            return Err(format!("unsafe media file name {filename:?}"));
        }
        let dir = self.media_dir(id, category);
        fs::create_dir_all(&dir).map_err(|e| format!("cannot create media folder: {e}"))?;
        let path = dir.join(filename);
        fs::write(&path, bytes).map_err(|e| format!("cannot write {}: {e}", path.display()))?;
        // Mirror into the original PROJECTFILES table (base64 contents keyed by
        // filename) so the SQLite database is self-contained.
        let _ = self.with_db(|db| self.upsert_project_file(db, filename, bytes));
        Ok(path)
    }

    /// Locate a user media file in a project, searching the requested category
    /// first and then the other media folders.
    pub fn project_media_path(&self, id: &str, category: &str, filename: &str) -> Option<PathBuf> {
        if !safe_media_name(filename) {
            return None;
        }
        let base = self.project_dir(id).join("media");
        let first = base.join(category).join(filename);
        if first.is_file() {
            return Some(first);
        }
        for c in MEDIA_CATEGORIES {
            if c == category {
                continue;
            }
            let p = base.join(c).join(filename);
            if p.is_file() {
                return Some(p);
            }
        }
        // Recover a DB-only project file into the local media cache.
        let data = self.read_project_file_db(filename)?;
        let dir = self.media_dir(id, category);
        fs::create_dir_all(&dir).ok()?;
        let p = dir.join(filename);
        fs::write(&p, data).ok()?;
        Some(p)
    }

    /// Find a bundled library asset by file name (characters/backgrounds in
    /// `svglibrary/` or `pnglibrary/`, sounds in `sounds/`).  Sample-project
    /// assets use the original `samples/<file>` prefix.
    pub fn library_asset_path(&self, filename: &str) -> Option<PathBuf> {
        if let Some(rest) = filename.strip_prefix("samples/") {
            if !safe_media_name(rest) {
                return None;
            }
            let p = self.assets.join("samples").join(rest);
            return p.is_file().then_some(p);
        }
        if safe_media_name(filename) {
            let sample = self.assets.join("samples").join(filename);
            if sample.is_file() {
                return Some(sample);
            }
        }
        if !safe_media_name(filename) {
            return None;
        }
        let candidates = [
            self.assets.join("svglibrary").join(filename),
            self.assets.join("pnglibrary").join(filename),
            self.assets.join("sounds").join(filename),
            self.assets.join("assets").join("sounds").join(filename),
        ];
        candidates.into_iter().find(|p| p.is_file())
    }

    pub fn resolve_asset_path(&self, id: &str, category: &str, filename: &str) -> Option<PathBuf> {
        self.project_media_path(id, category, filename)
            .or_else(|| self.library_asset_path(filename))
    }

    pub fn read_project_media(&self, id: &str, filename: &str) -> Option<(String, Vec<u8>)> {
        if !safe_media_name(filename) {
            return None;
        }
        for c in MEDIA_CATEGORIES {
            if !MEDIA_CATEGORIES.contains(&c) {
                continue;
            }
            let p = self.media_dir(id, c).join(filename);
            if p.is_file() {
                if let Ok(bytes) = fs::read(&p) {
                    return Some((c.to_string(), bytes));
                }
            }
        }
        // Fallback to PROJECTFILES stored in ScratchJr.db.
        self.read_project_file_db(filename)
            .map(|data| (String::new(), data))
    }

    // ---- .sjr export / import --------------------------------------------

    /// Build an original-format `.sjr` archive (store-only zip) in memory.
    /// Returns the archive bytes and an asset report.  Missing assets are
    /// reported rather than silently dropped.
    pub fn export_sjr_bytes(&self, id: &str) -> Result<(Vec<u8>, ExportReport), String> {
        let project = self.load_project(id)?;
        let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
        let opts = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);

        zip.start_file("project/data.json", opts)
            .map_err(|e| format!("zip error: {e}"))?;
        let data = serde_json::to_vec(&project.to_wrapper_json())
            .map_err(|e| format!("cannot encode project: {e}"))?;
        zip.write_all(&data)
            .map_err(|e| format!("zip error: {e}"))?;

        let mut report = ExportReport::default();
        let add_asset = |zip: &mut ZipWriter<Cursor<Vec<u8>>>,
                         folder: &str,
                         filename: &str,
                         report: &mut ExportReport|
         -> Result<(), String> {
            let Some(path) = self.resolve_asset_path(id, folder, filename) else {
                let key = format!("{folder}/{filename}");
                if !report.missing.contains(&key) {
                    report.missing.push(key);
                }
                return Ok(());
            };
            let bytes =
                fs::read(&path).map_err(|e| format!("cannot read {}: {e}", path.display()))?;
            zip.start_file(format!("project/{folder}/{filename}"), opts)
                .map_err(|e| format!("zip error: {e}"))?;
            zip.write_all(&bytes)
                .map_err(|e| format!("zip error: {e}"))?;
            report.assets += 1;
            Ok(())
        };

        let mut used_backgrounds = HashSet::new();
        let mut used_characters = HashSet::new();
        let mut used_sounds = HashSet::new();
        for page in &project.data.pages {
            if let Some(bg) = &page.background {
                if used_backgrounds.insert(bg.clone()) {
                    add_asset(&mut zip, "backgrounds", bg, &mut report)?;
                }
            }
            for spr in &page.sprites {
                if let Some(md5) = &spr.md5 {
                    if used_characters.insert(md5.clone()) {
                        add_asset(&mut zip, "characters", md5, &mut report)?;
                    }
                }
                for snd in &spr.sounds {
                    if used_sounds.insert(snd.clone()) {
                        add_asset(&mut zip, "sounds", snd, &mut report)?;
                    }
                }
            }
        }
        if let Some(md5) = project.meta.thumbnail.as_ref().and_then(|t| t.md5.as_ref()) {
            if self.project_media_path(id, "thumbnails", md5).is_some() {
                add_asset(&mut zip, "thumbnails", md5, &mut report)?;
            }
        }

        let cursor = zip.finish().map_err(|e| format!("zip error: {e}"))?;
        report.bytes = cursor.get_ref().len();
        Ok((cursor.into_inner(), report))
    }

    /// Export and write an `.sjr` file to `dest`.
    pub fn export_sjr_file(&self, id: &str, dest: &Path) -> Result<ExportReport, String> {
        let (bytes, report) = self.export_sjr_bytes(id)?;
        fs::write(dest, bytes).map_err(|e| format!("cannot write {}: {e}", dest.display()))?;
        Ok(report)
    }

    /// Import an `.sjr` archive (or a bare metadata-wrapper JSON file such as
    /// the bundled `samples/*.txt`).  Returns the new project's storage id.
    pub fn import_bytes(&self, bytes: &[u8]) -> Result<(String, Project), String> {
        // JSON wrapper / raw project data detection vs zip.
        if bytes.first() == Some(&b'P') && bytes.get(1) == Some(&b'K') {
            self.import_sjr_bytes(bytes)
        } else {
            let value: Value = serde_json::from_slice(bytes)
                .map_err(|e| format!("import is not a valid SJR or JSON file: {e}"))?;
            // The bundled `samples/*.txt` files contain an array of gallery
            // project wrappers; importing one takes the first project.
            let wrapper = match &value {
                Value::Array(items) => items
                    .first()
                    .ok_or_else(|| "sample bundle is empty".to_string())?
                    .clone(),
                other => other.clone(),
            };
            let mut project = if wrapper.get("json").is_some() || wrapper.get("version").is_some() {
                Project::from_wrapper(&wrapper)?
            } else {
                Project::from_data_json(&wrapper)?
            };
            if project.meta.gallery.as_deref() == Some("samples") {
                self.localize_sample_project(&mut project);
            }
            self.finish_import(project_meta_name(&wrapper), &mut project)
        }
    }

    pub(crate) fn current_locale(&self) -> String {
        fs::read(self.root.join("lobby_prefs.json"))
            .ok()
            .and_then(|b| serde_json::from_slice::<Value>(&b).ok())
            .and_then(|v| {
                v.get("language")
                    .and_then(Value::as_str)
                    .map(str::to_string)
            })
            .unwrap_or_else(|| "en".to_string())
    }

    pub(crate) fn locale_strings(&self, lang: &str) -> HashMap<String, String> {
        let mut map = HashMap::new();
        for code in ["en", lang] {
            if let Ok(bytes) = fs::read(
                self.assets
                    .join("localizations")
                    .join(format!("{code}.json")),
            ) {
                if let Ok(Value::Object(obj)) = serde_json::from_slice::<Value>(&bytes) {
                    for (k, v) in obj {
                        if let Some(s) = v.as_str() {
                            map.insert(k, s.to_string());
                        }
                    }
                }
            }
        }
        map
    }

    /// Story-starter sample projects store localized marker strings
    /// (`key_farm_pig`, `key_farm_tap_them`) and use `samples/<file>` asset
    /// names.  Resolve those at import time, matching the original sample-mode
    /// behavior.
    pub(crate) fn localize_sample_project(&self, project: &mut Project) {
        let locale = self.current_locale();
        let map = self.locale_strings(&locale);
        if let Some(name) = map.get(&format!("SAMPLE_{}", project.meta.name)) {
            project.meta.name = name.clone();
        }
        let localize = |s: &str| -> String {
            if s.starts_with("key_") {
                map.get(&format!("SAMPLE_TEXT_{s}"))
                    .cloned()
                    .unwrap_or_else(|| s.to_string())
            } else {
                s.to_string()
            }
        };
        for page in &mut project.data.pages {
            for sprite in &mut page.sprites {
                sprite.name = localize(&sprite.name);
                if let Some(text) = &mut sprite.text {
                    text.text = localize(&text.text);
                }
            }
        }
    }

    fn import_sjr_bytes(&self, bytes: &[u8]) -> Result<(String, Project), String> {
        self.ensure_dirs()?;
        let mut archive = ZipArchive::new(Cursor::new(bytes))
            .map_err(|e| format!("invalid .sjr archive: {e}"))?;
        let mut wrapper: Option<Value> = None;
        struct Entry {
            category: String,
            filename: String,
            data: Vec<u8>,
        }
        let mut entries = Vec::new();
        for i in 0..archive.len() {
            let mut file = archive.by_index(i).map_err(|e| format!("zip error: {e}"))?;
            if file.is_dir() {
                continue;
            }
            let path = file.name().replace('\\', "/");
            let parts: Vec<&str> = path.split('/').filter(|s| !s.is_empty()).collect();
            if parts.is_empty() {
                continue;
            }
            let filename = parts[parts.len() - 1].to_string();
            let mut data = Vec::new();
            file.read_to_end(&mut data)
                .map_err(|e| format!("zip read error: {e}"))?;
            if filename == "data.json" {
                let v: Value = serde_json::from_slice(&data)
                    .map_err(|e| format!("invalid project/data.json: {e}"))?;
                wrapper = Some(v);
            } else if parts.len() >= 3 {
                let category = parts[parts.len() - 2].to_string();
                if MEDIA_CATEGORIES.contains(&category.as_str()) {
                    entries.push(Entry {
                        category,
                        filename,
                        data,
                    });
                }
            }
        }
        let wrapper = wrapper.ok_or_else(|| "archive has no project/data.json".to_string())?;
        let mut project = Project::from_wrapper(&wrapper)?;
        check_version(&project.meta.version)?;
        // Apply unique naming before saving.
        let id = self.new_id();
        fs::create_dir_all(self.project_dir(&id))
            .map_err(|e| format!("cannot create project: {e}"))?;
        for e in entries {
            if !safe_media_name(&e.filename) {
                continue;
            }
            // Library files are resolved from the bundle, no need to copy them.
            if self.library_asset_path(&e.filename).is_some() {
                continue;
            }
            self.store_media(&id, &e.category, &e.filename, &e.data)?;
        }
        let unique = self.unique_project_name(&project.meta.name);
        project.meta.name = unique;
        project.meta.is_gift = None;
        self.save_project(&id, &mut project)?;
        Ok((id, project))
    }

    pub fn import_file(&self, path: &Path) -> Result<(String, Project), String> {
        let bytes = fs::read(path).map_err(|e| format!("cannot read {}: {e}", path.display()))?;
        self.import_bytes(&bytes)
    }

    fn finish_import(
        &self,
        _hint: Option<String>,
        project: &mut Project,
    ) -> Result<(String, Project), String> {
        self.ensure_dirs()?;
        check_version(&project.meta.version)?;
        let unique = self.unique_project_name(&project.meta.name);
        project.meta.name = unique;
        project.meta.is_gift = None;
        let id = self.new_id();
        self.save_project(&id, project)?;
        Ok((id, project.clone()))
    }

    pub fn media_files_in_use(project: &Project) -> HashSet<(String, String)> {
        let mut set = HashSet::new();
        for page in &project.data.pages {
            if let Some(bg) = &page.background {
                set.insert(("backgrounds".into(), bg.clone()));
            }
            for s in &page.sprites {
                if let Some(md5) = &s.md5 {
                    set.insert(("characters".into(), md5.clone()));
                }
                for snd in &s.sounds {
                    set.insert(("sounds".into(), snd.clone()));
                }
            }
        }
        set
    }
}

fn project_meta_name(value: &Value) -> Option<String> {
    value
        .get("name")
        .and_then(Value::as_str)
        .map(str::to_string)
}

fn check_version(version: &str) -> Result<(), String> {
    let major = version
        .strip_prefix("iOSv")
        .and_then(|s| s.parse::<u32>().ok())
        .unwrap_or(1);
    if major > 1 {
        return Err(format!(
            "project was created in a newer ScratchJr version ({version}); refusing to downgrade"
        ));
    }
    Ok(())
}

/// Helper used by the UI when building the metadata for a freshly renamed
/// project without loading it twice.
pub fn metadata_pagecount_json(count: usize) -> Value {
    json!({ "pagecount": count })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::blocks::{Arg, Block, BlockKind};
    use std::sync::atomic::{AtomicU32, Ordering};

    static COUNTER: AtomicU32 = AtomicU32::new(0);

    fn test_store() -> AppStore {
        let n = COUNTER.fetch_add(1, Ordering::SeqCst);
        let root = std::env::temp_dir().join(format!(
            "scratchjr-rust-test-{}-{}-{}",
            std::process::id(),
            now_millis(),
            n
        ));
        let assets = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("assets");
        let store = AppStore::at(root, assets);
        store.ensure_dirs().unwrap();
        store
    }

    #[test]
    fn create_save_load_rename_duplicate_delete() {
        let store = test_store();
        let (id, mut p) = store.create_project("Project 1").unwrap();
        assert_eq!(p.meta.name, "Project 1");
        let sid = p.page().sprites[0].id.clone();
        p.page_mut().sprite_mut(&sid).unwrap().scripts.push(vec![
            Block::with_arg(BlockKind::OnFlag, Arg::Null),
            Block::with_arg(BlockKind::Forward, Arg::Num(3.0)),
        ]);
        p.page_mut().background = Some("Farm.svg".into());
        store.save_project(&id, &mut p).unwrap();

        let listed = store.list_projects().unwrap();
        assert_eq!(listed.len(), 1);
        let loaded = store.load_project(&id).unwrap();
        assert_eq!(loaded.data, p.data);
        assert_eq!(loaded.page().background.as_deref(), Some("Farm.svg"));

        store.rename_project(&id, "Renamed").unwrap();
        assert_eq!(store.load_project(&id).unwrap().meta.name, "Renamed");

        let (dup_id, dup) = store.duplicate_project(&id).unwrap();
        assert_eq!(dup.meta.name, "Renamed copy");
        assert_eq!(dup.data, p.data);
        assert_ne!(dup_id, id);
        assert_eq!(store.list_projects().unwrap().len(), 2);

        store.delete_project(&dup_id).unwrap();
        assert_eq!(store.list_projects().unwrap().len(), 1);
        assert!(store.duplicate_project("../escape").is_err());
        let _ = fs::remove_dir_all(store.root());
    }

    #[test]
    fn names_increment_when_duplicated() {
        let store = test_store();
        store.create_project("Project 1").unwrap();
        let (_, p2) = store.create_project("Project 1").unwrap();
        assert_eq!(p2.meta.name, "Project 2");
    }

    #[test]
    fn sjr_export_import_roundtrip_preserves_project_and_assets() {
        let store = test_store();
        let (id, mut p) = store.create_project("Export Me").unwrap();
        let sid = p.page().sprites[0].id.clone();
        p.page_mut().sprite_mut(&sid).unwrap().scripts.push(vec![
            Block::with_arg(BlockKind::OnFlag, Arg::Null),
            Block::with_arg(BlockKind::GotoPage, Arg::Str("2".into())),
        ]);
        p.add_page_after_current();
        p.page_mut().background = Some("Farm.svg".into());
        store.save_project(&id, &mut p).unwrap();

        // Add a recorded sound so project media is exercised too.
        store
            .store_media(&id, "sounds", "rec_test.wav", b"RIFFxxxxWAVE")
            .unwrap();
        let p2 = store.load_project(&id).unwrap();
        let mut p2 = p2;
        p2.data.pages[1].sprites[0]
            .sounds
            .push("rec_test.wav".into());
        store.save_project(&id, &mut p2).unwrap();

        let (bytes, report) = store.export_sjr_bytes(&id).unwrap();
        assert!(report.missing.is_empty(), "missing: {:?}", report.missing);
        assert!(
            report.assets >= 4,
            "expected bg, 2 mascots, pop + rec, got {}",
            report.assets
        );

        let (new_id, imported) = store.import_bytes(&bytes).unwrap();
        assert_eq!(imported.data, p2.data);
        assert_eq!(imported.meta.name, "Export Me 2");
        assert_eq!(
            store.read_project_media(&new_id, "rec_test.wav").unwrap().1,
            b"RIFFxxxxWAVE"
        );
        assert!(store
            .export_sjr_bytes(&new_id)
            .unwrap()
            .1
            .missing
            .is_empty());
        let _ = fs::remove_dir_all(store.root());
    }

    #[test]
    fn sample_project_can_be_imported() {
        let store = test_store();
        let sample = store.assets_root().join("samples").join("Bump.txt");
        if !sample.exists() {
            return;
        }
        let (_, p) = store.import_file(&sample).unwrap();
        assert!(!p.data.pages.is_empty());
        assert!(p.data.pages.iter().any(|pg| !pg.sprites.is_empty()));
        let _ = fs::remove_dir_all(store.root());
    }

    #[test]
    fn story_starter_sample_assets_and_keys_resolve() {
        let store = test_store();
        let sample = store.assets_root().join("samples").join("Farm.txt");
        let (_, p) = store.import_file(&sample).unwrap();
        let page = p.page();
        let bg = page.background.as_deref().unwrap();
        assert!(bg.starts_with("samples/"));
        assert!(
            store.library_asset_path(bg).is_some(),
            "sample background asset should resolve: {bg}"
        );
        let names: Vec<&str> = page.sprites.iter().map(|s| s.name.as_str()).collect();
        assert!(names.contains(&"Barn"), "names: {names:?}");
        assert!(names.contains(&"Pig"), "names: {names:?}");
        assert_eq!(p.meta.name, "Farm");
        assert!(page
            .sprites
            .iter()
            .filter_map(|s| s.text.as_ref())
            .any(|t| t.text == "Tap them"));
        assert!(store.library_asset_path("samples/pig.wav").is_some());

        // Locale preference localizes sample names and stage text at import.
        fs::write(
            store.root().join("lobby_prefs.json"),
            br#"{"usage_answered":true,"language":"zh-cn"}"#,
        )
        .unwrap();
        let (_, zh) = store.import_file(&sample).unwrap();
        assert_eq!(zh.meta.name, "农场");
        assert!(zh.page().sprites.iter().any(|s| s.name == "猪"));
        assert!(zh
            .page()
            .sprites
            .iter()
            .filter_map(|s| s.text.as_ref())
            .any(|t| t.text == "点击他们"));
        let _ = fs::remove_dir_all(store.root());
    }
    #[test]
    fn sqlite_database_uses_original_schema_and_projectfiles() {
        let store = test_store();
        store.ensure_dirs().unwrap();
        let (id, mut p) = store.create_project("SQLite Project").unwrap();
        store
            .store_media(&id, "characters", "draw.svg", b"<svg/>")
            .unwrap();
        p.page_mut().background = Some("Farm.svg".into());
        store.save_project(&id, &mut p).unwrap();
        let db_path = store.db_path();
        assert!(db_path.is_file(), "ScratchJr.db must exist");
        let db = sqlite::Db::open(&db_path).unwrap();
        for table in ["PROJECTS", "USERSHAPES", "USERBKGS", "PROJECTFILES"] {
            let mut st = db
                .prepare(&format!(
                    "SELECT COUNT(*) FROM sqlite_master WHERE type='table' AND name='{table}'"
                ))
                .unwrap();
            assert!(st.step().unwrap());
            assert_eq!(st.i64(0), 1, "table {table} must exist");
        }
        let mut st = db
            .prepare("SELECT NAME, JSON, THUMBNAIL, ISGIFT FROM PROJECTS WHERE ID = ?")
            .unwrap();
        st.bind_i64(1, id.parse::<i64>().unwrap()).unwrap();
        assert!(st.step().unwrap());
        assert_eq!(st.text(0).as_deref(), Some("SQLite Project"));
        assert!(st.text(1).unwrap().contains("\"pages\""));
        assert!(st.text(2).unwrap().contains("thumb_"));
        assert_eq!(st.i64(3), 0);
        drop(st);
        let mut st = db
            .prepare("SELECT COUNT(*) FROM PROJECTFILES WHERE MD5 IN (?, ?, ?)")
            .unwrap();
        let thumb = p
            .meta
            .thumbnail
            .as_ref()
            .and_then(|t| t.md5.clone())
            .unwrap();
        st.bind_text(1, "draw.svg").unwrap();
        st.bind_text(2, &thumb).unwrap();
        st.bind_text(3, "nonexistent.png").unwrap();
        assert!(st.step().unwrap());
        assert_eq!(
            st.i64(0),
            2,
            "media + thumbnail must be stored as base64 rows"
        );
        drop(st);
        // DB-only recovery: delete local media folder and ensure it comes back.
        let media = store
            .project_media_path(&id, "characters", "draw.svg")
            .unwrap();
        fs::remove_file(&media).unwrap();
        let recovered = store.project_media_path(&id, "characters", "draw.svg");
        assert!(recovered.is_some());
        assert_eq!(fs::read(recovered.unwrap()).unwrap(), b"<svg/>");
        drop(db);
        let _ = fs::remove_dir_all(store.root());
    }
}
