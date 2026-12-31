//! What only macOS needs: files that Finder hands over, Cmd+Q that asks first, the person's language, the folders of the services.
use objc2::runtime::{AnyClass, AnyObject, Bool, Imp, Sel};
use objc2::{ffi, sel, MainThreadMarker};
use objc2_app_kit::{NSApplication, NSApplicationTerminateReply};
use objc2_foundation::{NSArray, NSLocale, NSURL};
use std::cell::OnceCell;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::mpsc::Sender;

static QUIT: AtomicBool = AtomicBool::new(false);
/// The person wants to quit (Cmd+Q, the menu, the Dock).
pub fn quit() -> bool { QUIT.swap(false, Relaxed) }

struct Way { give: Sender<crate::one::Given>, wake: Box<dyn Fn()> }
// all of this is on the main thread
thread_local! { static WAY: OnceCell<Way> = const { OnceCell::new() }; }
fn wake() { WAY.with(|w| if let Some(w) = w.get() { (w.wake)(); }); }

extern "C" fn open(_: &AnyObject, _: Sel, _: &NSApplication, l: &NSArray<NSURL>) {
    WAY.with(|w| if let Some(w) = w.get() { for u in l { if let Some(p) = u.path().filter(|_| u.isFileURL()) { let _ = w.give.send((PathBuf::from(p.to_string()), None)); } } });
    wake();
}
/// The window is asked, which has to save perhaps; it ends the program itself.
extern "C" fn ends(_: &AnyObject, _: Sel, _: &NSApplication) -> NSApplicationTerminateReply { QUIT.store(true, Relaxed); wake(); NSApplicationTerminateReply::TerminateCancel }
extern "C" fn secure(_: &AnyObject, _: Sel, _: &NSApplication) -> Bool { Bool::YES }

/// After the event loop is made, before it runs: the file the program was started with comes at its beginning.
/// The application's delegate must stay the one of the window library: it looks for its own at every event and falls when it finds
/// another (winit 0.30.13, app_state.rs; its documentation says otherwise. The first build fell at the start, 2026-12-30).
/// So its class is taught what is missing.
pub fn begin(give: Sender<crate::one::Given>, wake: impl Fn() + 'static) {
    let Some(main) = MainThreadMarker::new() else { return };
    WAY.with(|w| { let _ = w.set(Way { give, wake: Box::new(wake) }); });
    let app = NSApplication::sharedApplication(main);
    let (Some(c), Some(d)) = (AnyClass::get(c"WinitApplicationDelegate"), app.delegate()) else { return };
    let c = std::ptr::from_ref(c).cast_mut();
    // SAFETY: the functions take and give what the texts say (v nothing, @ an object, : a selector, Q a whole number, B yes or no),
    // as AppKit calls these three; a class may get methods at any time, and one it has already is left alone
    unsafe {
        ffi::class_addMethod(c, sel!(application:openURLs:), std::mem::transmute::<extern "C" fn(&AnyObject, Sel, &NSApplication, &NSArray<NSURL>), Imp>(open), c"v@:@@".as_ptr());
        ffi::class_addMethod(c, sel!(applicationShouldTerminate:), std::mem::transmute::<extern "C" fn(&AnyObject, Sel, &NSApplication) -> NSApplicationTerminateReply, Imp>(ends), c"Q@:@".as_ptr());
        ffi::class_addMethod(c, sel!(applicationSupportsSecureRestorableState:), std::mem::transmute::<extern "C" fn(&AnyObject, Sel, &NSApplication) -> Bool, Imp>(secure), c"B@:@".as_ptr());
    }
    // the application looks at what its delegate can do when it is given one: the same once more
    app.setDelegate(None);
    app.setDelegate(Some(&d));
}
/// Programs that Finder starts have no LANG.
pub fn language() -> String { NSLocale::preferredLanguages().firstObject().map(|l| l.to_string()).unwrap_or_default() }
/// The folders of OneDrive, Google Drive, Dropbox and others, all in one place since macOS 12, and iCloud Drive.
pub fn clouds(home: &std::path::Path) -> Vec<(&'static str, PathBuf)> {
    let mut out = vec![];
    for d in std::fs::read_dir(home.join("Library/CloudStorage")).into_iter().flatten().flatten() {
        let n = d.file_name().to_string_lossy().into_owned();
        let Some(name) = [("OneDrive", "OneDrive"), ("GoogleDrive", "Google Drive"), ("Dropbox", "Dropbox"), ("Box", "Box"), ("Nextcloud", "Nextcloud")].iter().find(|x| n.starts_with(x.0)).map(|x| x.1) else { continue };
        // Google's has the person's own files one folder further in
        let own = ["\u{30de}\u{30a4}\u{30c9}\u{30e9}\u{30a4}\u{30d6}", "My Drive"].iter().map(|m| d.path().join(m)).find(|p| name == "Google Drive" && p.is_dir());
        out.push((name, own.unwrap_or(d.path())));
    }
    out.push(("iCloud Drive", home.join("Library/Mobile Documents/com~apple~CloudDocs")));
    out
}
