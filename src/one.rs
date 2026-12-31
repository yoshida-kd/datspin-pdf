//! A PDF opened from Zotero or from a folder comes as a tab of the window that is there. The program that was just started hands
//! it over and ends; only when no window takes it (none is there, a slideshow runs, pages are being edited) it goes on itself.
//! Between programs of one person on one computer: a named pipe on Windows, a socket in the person's own folder elsewhere.
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::mpsc::Sender;
use std::sync::Arc;

pub type Given = (PathBuf, Option<usize>);
const LONG: u64 = 100_000;

/// None: in a test, unless it is what is tested.
fn name() -> Option<String> {
    if let Ok(n) = std::env::var("DATSPIN_ONE") { return Some(n); }
    if std::env::var_os("DATSPIN_TEST").is_some() { return None; }
    Some(std::env::var(if cfg!(windows) { "USERNAME" } else { "USER" }).unwrap_or_default().chars().map(|c| if c.is_alphanumeric() { c } else { '_' }).collect())
}
/// The page (0: none given), a line's end, the path; a zero at the end.
fn packed(p: &Path, page: Option<usize>) -> Option<Vec<u8>> { let s = p.to_str().filter(|s| !s.contains('\0'))?; Some(format!("{}\n{s}\0", page.unwrap_or(0)).into_bytes()) }
fn unpacked(b: &[u8]) -> Option<Given> {
    let s = std::str::from_utf8(b.strip_suffix(b"\0")?).ok()?;
    let (n, p) = s.split_once('\n')?;
    let p = PathBuf::from(p);
    p.is_absolute().then_some((p, n.parse().ok().filter(|n| *n > 0)))
}
/// Reads what was handed over and answers at once: 1 taken, 0 not now.
fn hear(s: &mut (impl Read + Write), able: &AtomicBool) -> Option<Given> {
    let (mut b, mut one) = (vec![], [0u8; 4096]);
    while b.last() != Some(&0) && (b.len() as u64) < LONG {
        match s.read(&mut one) { Ok(n) if n > 0 => b.extend(&one[..n]), _ => return None }
    }
    let got = unpacked(&b).filter(|g| able.load(Relaxed) && g.0.is_file());
    s.write_all(&[got.is_some().into()]).ok()?;
    let _ = s.flush();
    got
}
fn hand(mut s: impl Read + Write, b: &[u8]) -> bool {
    let mut yes = [0u8];
    s.write_all(b).is_ok() && s.flush().is_ok() && s.read_exact(&mut yes).is_ok() && yes[0] == 1
}

#[cfg(windows)]
mod way {
    use super::*;
    use std::os::windows::io::{AsRawHandle, FromRawHandle};
    use windows_sys::Win32::Foundation::{HANDLE, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::Storage::FileSystem::{FlushFileBuffers, FILE_FLAG_FIRST_PIPE_INSTANCE, PIPE_ACCESS_DUPLEX};
    use windows_sys::Win32::System::Pipes::{ConnectNamedPipe, CreateNamedPipeW, DisconnectNamedPipe, GetNamedPipeServerProcessId, PIPE_READMODE_BYTE, PIPE_REJECT_REMOTE_CLIENTS, PIPE_TYPE_BYTE, PIPE_WAIT};
    use windows_sys::Win32::UI::WindowsAndMessaging::AllowSetForegroundWindow;
    fn path(n: &str) -> String { format!(r"\\.\pipe\datspin-pdf-{n}") }
    pub fn give(n: &str, b: &[u8]) -> bool {
        // busy (231): it is just taking another file, as when several are opened at once
        let until = std::time::Instant::now() + std::time::Duration::from_millis(400);
        let f = loop {
            match std::fs::OpenOptions::new().read(true).write(true).open(path(n)) {
                Ok(f) => break f,
                Err(e) if e.raw_os_error() == Some(231) && std::time::Instant::now() < until => std::thread::sleep(std::time::Duration::from_millis(4)),
                Err(_) => return false,
            }
        };
        // the person started this program: only it may let the other window come to the front
        // SAFETY: the pipe is open
        unsafe { let mut id = 0; if GetNamedPipeServerProcessId(f.as_raw_handle() as HANDLE, &mut id) != 0 { AllowSetForegroundWindow(id); } }
        // a program that hangs answers nobody: not waited for long
        let (t, r) = std::sync::mpsc::channel();
        let b = b.to_vec();
        std::thread::spawn(move || { let _ = t.send(hand(f, &b)); });
        r.recv_timeout(std::time::Duration::from_millis(1500)).unwrap_or(false)
    }
    /// false: another window does it.
    pub fn serve(n: &str, able: Arc<AtomicBool>, tell: Sender<Given>, wake: impl Fn() + Send + 'static) -> bool {
        let w: Vec<u16> = path(n).encode_utf16().chain([0]).collect();
        // SAFETY: a name with its zero; the handle is ours until the program ends
        let h = unsafe { CreateNamedPipeW(w.as_ptr(), PIPE_ACCESS_DUPLEX | FILE_FLAG_FIRST_PIPE_INSTANCE, PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS, 1, 4096, 4096, 0, std::ptr::null()) };
        if h == INVALID_HANDLE_VALUE { return false; }
        let mut f = unsafe { std::fs::File::from_raw_handle(h as _) };
        std::thread::spawn(move || loop {
            let h = f.as_raw_handle() as HANDLE;
            // SAFETY: the pipe's own handle, which `f` keeps. 0 also when one has come already: then reading works, or not
            unsafe { ConnectNamedPipe(h, std::ptr::null_mut()); }
            let got = hear(&mut f, &able);
            unsafe { FlushFileBuffers(h); DisconnectNamedPipe(h); }
            match got { Some(g) => { if tell.send(g).is_err() { return; } wake(); } None => std::thread::sleep(std::time::Duration::from_millis(5)) }
        });
        true
    }
}
#[cfg(not(windows))]
mod way {
    use super::*;
    use std::os::unix::net::{UnixListener, UnixStream};
    use std::time::Duration;
    fn path(n: &str) -> PathBuf { std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from).unwrap_or_else(std::env::temp_dir).join(format!("datspin-pdf-{n}")) }
    fn patient(s: UnixStream) -> Option<UnixStream> { let t = Some(Duration::from_secs(1)); s.set_read_timeout(t).ok()?; s.set_write_timeout(t).ok()?; Some(s) }
    pub fn give(n: &str, b: &[u8]) -> bool { UnixStream::connect(path(n)).ok().and_then(patient).is_some_and(|s| hand(s, b)) }
    pub fn serve(n: &str, able: Arc<AtomicBool>, tell: Sender<Given>, wake: impl Fn() + Send + 'static) -> bool {
        let p = path(n);
        // one is there and answers: another window does it; else what a program left behind goes
        if UnixStream::connect(&p).is_ok() { return false; }
        let _ = std::fs::remove_file(&p);
        let Ok(l) = UnixListener::bind(&p) else { return false };
        std::thread::spawn(move || for s in l.incoming().flatten() { if let Some(g) = patient(s).and_then(|mut s| hear(&mut s, &able)) { if tell.send(g).is_err() { return; } wake(); } });
        true
    }
}
/// Is there a window that takes it?
pub fn give(p: &Path, page: Option<usize>) -> bool { !cfg!(target_os = "android") && name().zip(packed(p, page)).is_some_and(|(n, b)| way::give(&n, &b)) }
/// This window takes PDFs from now on, while `able`. false: another one does.
pub fn serve(able: Arc<AtomicBool>, tell: Sender<Given>, wake: impl Fn() + Send + 'static) -> bool { !cfg!(target_os = "android") && name().is_some_and(|n| way::serve(&n, able, tell, wake)) }

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn handed_over() {
        let n = format!("test-{}", std::process::id());
        let f = std::env::temp_dir().join(format!("{n} 論文.pdf"));
        std::fs::write(&f, "x").unwrap();
        let b = packed(&f, Some(12)).unwrap();
        assert!(!way::give(&n, &b));                                                // nobody there
        let (able, (tell, come)) = (Arc::new(AtomicBool::new(true)), std::sync::mpsc::channel());
        assert!(way::serve(&n, able.clone(), tell.clone(), || ()));
        assert!(!way::serve(&n, able.clone(), tell, || ()));                        // one is enough
        assert!(way::give(&n, &b));
        assert_eq!(come.recv().unwrap(), (f.clone(), Some(12)));
        able.store(false, Relaxed);
        assert!(!way::give(&n, &b));
        able.store(true, Relaxed);
        // not a file, nonsense, one that says nothing
        assert!(!way::give(&n, &packed(Path::new("/none/a.pdf"), None).unwrap()) && !way::give(&n, b"xx\0"));
        assert!(way::give(&n, &packed(&f, None).unwrap()));
        assert_eq!(come.recv().unwrap(), (f.clone(), None));
        assert!(unpacked(b"3\nrelative.pdf\0").is_none() && unpacked(b"3\n/a.pdf").is_none());
        std::fs::remove_file(f).unwrap();
    }
}
