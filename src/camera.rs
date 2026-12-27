//! Live macOS camera preview/snapshot sessions using a bundled AVFoundation
//! helper app (`CameraCapture.app`).
//!
//! The helper is a tiny Swift `.app` with its own `NSCameraUsageDescription`
//! so TCC attributes camera access correctly.  It streams mirrored JPEG
//! preview frames over stdout and accepts `snap`, `flip` and `quit` commands
//! on stdin.  When not bundled (e.g. `cargo run`), it is compiled once from
//! the embedded Swift source into the user cache directory.

use std::io::{BufRead, BufReader, Read, Write};
use std::path::PathBuf;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

const SWIFT_SOURCE: &str = include_str!("../native/camera_capture.swift");

fn helper_executable() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let exe_dir = exe.parent()?;
    let candidates = vec![
        // Inside a macOS .app bundle: Contents/MacOS/scratchjr-rust ->
        // Contents/Resources/CameraCapture.app/Contents/MacOS/camera_capture
        exe_dir.join("../Resources/CameraCapture.app/Contents/MacOS/camera_capture"),
        exe_dir.join("CameraCapture.app/Contents/MacOS/camera_capture"),
        exe_dir.join("../../native/CameraCapture.app/Contents/MacOS/camera_capture"),
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("native/CameraCapture.app/Contents/MacOS/camera_capture"),
    ];
    candidates.into_iter().find(|p| p.is_file())
}

fn compile_helper() -> Result<PathBuf, String> {
    let cache = std::env::var_os("HOME")
        .map(PathBuf::from)
        .ok_or_else(|| "HOME is not set".to_string())?
        .join("Library/Caches/ScratchJrRust");
    let macos = cache.join("CameraCapture.app/Contents/MacOS");
    std::fs::create_dir_all(&macos).map_err(|e| format!("cannot create camera cache: {e}"))?;
    let exe = macos.join("camera_capture");
    let plist = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
<!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n\
<plist version=\"1.0\"><dict>\n\
<key>CFBundleName</key><string>CameraCapture</string>\n\
<key>CFBundleIdentifier</key><string>com.scratchjr.camera-capture</string>\n\
<key>CFBundleVersion</key><string>1</string>\n\
<key>CFBundleShortVersionString</key><string>1.0</string>\n\
<key>CFBundleExecutable</key><string>camera_capture</string>\n\
<key>CFBundlePackageType</key><string>APPL</string>\n\
<key>LSUIElement</key><true/>\n\
<key>NSCameraUsageDescription</key><string>ScratchJr uses the camera to take photos for the paint editor.</string>\n\
</dict></plist>\n";
    std::fs::write(cache.join("CameraCapture.app/Contents/Info.plist"), plist)
        .map_err(|e| format!("cannot write camera plist: {e}"))?;
    let src = cache.join("camera_capture.swift");
    std::fs::write(&src, SWIFT_SOURCE).map_err(|e| format!("cannot write camera source: {e}"))?;
    let out = Command::new("/usr/bin/swiftc")
        .args([
            "-O",
            src.to_string_lossy().as_ref(),
            "-o",
            exe.to_string_lossy().as_ref(),
            "-framework",
            "AVFoundation",
            "-framework",
            "CoreMedia",
            "-framework",
            "CoreVideo",
            "-framework",
            "CoreImage",
            "-framework",
            "CoreGraphics",
            "-framework",
            "ImageIO",
            "-framework",
            "Foundation",
        ])
        .output()
        .map_err(|e| format!("cannot run swiftc: {e}"))?;
    if !out.status.success() {
        return Err(format!(
            "swiftc failed: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    Ok(exe)
}

fn ensure_helper() -> Result<PathBuf, String> {
    if let Some(p) = helper_executable() {
        return Ok(p);
    }
    compile_helper()
}

#[derive(Default)]
struct Shared {
    seq: u64,
    frame: Option<Vec<u8>>,
    cameras: usize,
    current: usize,
    ready: bool,
    ended: bool,
    error: Option<String>,
    snap: Option<Result<(), String>>,
}

/// A running camera-helper process with a mirrored live preview and snapshot
/// support.  Dropping the session stops the helper.
pub struct CameraSession {
    child: Child,
    stdin: ChildStdin,
    shared: Arc<(Mutex<Shared>, Condvar)>,
    seen_seq: u64,
}

impl CameraSession {
    /// Start the bundled helper in preview mode.  The camera permission prompt
    /// (if needed) is handled by the helper; startup errors are reported via
    /// [`CameraSession::error`] or [`CameraSession::ended`].
    pub fn start() -> Result<Self, String> {
        let helper = ensure_helper()?;
        let mut child = Command::new(&helper)
            .arg("--preview")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| format!("cannot start camera helper {}: {e}", helper.display()))?;
        let stdin = child
            .stdin
            .take()
            .ok_or_else(|| "camera helper has no stdin".to_string())?;
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| "camera helper has no stdout".to_string())?;
        let shared = Arc::new((Mutex::new(Shared::default()), Condvar::new()));
        let thread_shared = Arc::clone(&shared);
        std::thread::spawn(move || {
            let mut reader = BufReader::new(stdout);
            let mut line = String::new();
            loop {
                line.clear();
                match reader.read_line(&mut line) {
                    Ok(0) | Err(_) => break,
                    Ok(_) => {}
                }
                let trimmed = line.trim_end_matches(['\r', '\n']);
                if let Some(rest) = trimmed.strip_prefix("FRAME ") {
                    if let Ok(len) = rest.trim().parse::<usize>() {
                        let mut buf = vec![0u8; len];
                        if reader.read_exact(&mut buf).is_err() {
                            break;
                        }
                        let (lock, cv) = &*thread_shared;
                        let mut st = lock.lock().unwrap();
                        st.seq = st.seq.wrapping_add(1);
                        st.frame = Some(buf);
                        cv.notify_all();
                    }
                } else if let Some(rest) = trimmed.strip_prefix("INFO ") {
                    let mut nums = rest.split_whitespace();
                    let count = nums.next().and_then(|s| s.parse().ok());
                    let current = nums.next().and_then(|s| s.parse().ok());
                    let (lock, cv) = &*thread_shared;
                    let mut st = lock.lock().unwrap();
                    if let Some(c) = count {
                        st.cameras = c;
                    }
                    if let Some(cur) = current {
                        st.current = cur;
                    }
                    cv.notify_all();
                } else if trimmed == "READY" {
                    let (lock, cv) = &*thread_shared;
                    lock.lock().unwrap().ready = true;
                    cv.notify_all();
                } else if trimmed == "SNAP ok" {
                    let (lock, cv) = &*thread_shared;
                    lock.lock().unwrap().snap = Some(Ok(()));
                    cv.notify_all();
                } else if let Some(msg) = trimmed.strip_prefix("SNAP err") {
                    let (lock, cv) = &*thread_shared;
                    lock.lock().unwrap().snap = Some(Err(msg.trim().to_string()));
                    cv.notify_all();
                } else if let Some(msg) = trimmed.strip_prefix("ERR ") {
                    let (lock, cv) = &*thread_shared;
                    lock.lock().unwrap().error = Some(msg.trim().to_string());
                    cv.notify_all();
                }
            }
            let (lock, cv) = &*thread_shared;
            lock.lock().unwrap().ended = true;
            cv.notify_all();
        });
        Ok(Self {
            child,
            stdin,
            shared,
            seen_seq: 0,
        })
    }

    /// Return the newest undecoded JPEG preview frame, if a new one arrived.
    pub fn take_new_frame(&mut self) -> Option<Vec<u8>> {
        let (lock, _) = &*self.shared;
        let st = lock.lock().unwrap();
        if st.seq != self.seen_seq {
            self.seen_seq = st.seq;
            st.frame.clone()
        } else {
            None
        }
    }

    pub fn camera_count(&self) -> usize {
        self.shared.0.lock().unwrap().cameras
    }

    pub fn current_camera(&self) -> usize {
        self.shared.0.lock().unwrap().current
    }

    pub fn error(&self) -> Option<String> {
        let st = self.shared.0.lock().unwrap();
        if let Some(e) = &st.error {
            return Some(e.clone());
        }
        if st.ended && !st.ready {
            return Some("camera helper exited before starting".to_string());
        }
        None
    }

    pub fn ended(&self) -> bool {
        self.shared.0.lock().unwrap().ended
    }

    pub fn flip(&mut self) {
        let _ = writeln!(self.stdin, "flip");
        let _ = self.stdin.flush();
    }

    /// Ask the helper for a full-resolution still of the current view.  The
    /// helper mirrors the frame exactly like the preview.
    pub fn snapshot(&mut self) -> Result<PathBuf, String> {
        let path = std::env::temp_dir().join(format!(
            "scratchjr_camera_{}.jpg",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_millis())
                .unwrap_or(0)
        ));
        {
            let (lock, _) = &*self.shared;
            lock.lock().unwrap().snap = None;
        }
        writeln!(self.stdin, "snap {}", path.display())
            .map_err(|e| format!("cannot send camera snapshot request: {e}"))?;
        self.stdin
            .flush()
            .map_err(|e| format!("cannot flush camera command: {e}"))?;
        let deadline = Instant::now() + Duration::from_secs(8);
        let (lock, cv) = &*self.shared;
        let mut st = lock.lock().unwrap();
        loop {
            if let Some(res) = st.snap.take() {
                drop(st);
                return match res {
                    Ok(()) => Ok(path),
                    Err(e) => Err(e),
                };
            }
            if let Some(e) = st.error.clone() {
                return Err(e);
            }
            if st.ended {
                return Err("camera helper stopped".to_string());
            }
            let now = Instant::now();
            if now >= deadline {
                return Err("camera snapshot timed out".to_string());
            }
            let (guard, _) = cv.wait_timeout(st, deadline - now).unwrap();
            st = guard;
        }
    }
}

impl Drop for CameraSession {
    fn drop(&mut self) {
        let _ = writeln!(self.stdin, "quit");
        let _ = self.stdin.flush();
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// True when a camera helper can be located or compiled (used by tests/diag).
pub fn camera_available() -> bool {
    helper_executable().is_some()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bundled_camera_helper_is_present() {
        assert!(
            camera_available(),
            "CameraCapture.app helper must be bundled or compiled from native source"
        );
    }
}
