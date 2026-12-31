//! What is asked of Android's Java side (java/.../Main.java), and what it hands over: files.
use jni::objects::{GlobalRef, JClass, JObject, JString, JValue};
use jni::{JNIEnv, JavaVM};
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};

static COME: Mutex<Vec<PathBuf>> = Mutex::new(vec![]);
static WAKE: OnceLock<Box<dyn Fn() + Send + Sync>> = OnceLock::new();

/// What the keyboard on the screen wrote.
pub enum Typed { /* files that were asked for: pages to add, a picture for a seal */ Page(PathBuf), Seal(PathBuf), Words(String), Open(String), Gone(usize), Enter, Covered(u32), /* a file saved by itself that was not taken where it came from */ Refused(PathBuf) }
static TYPED: Mutex<Vec<Typed>> = Mutex::new(vec![]);
pub fn typed() -> Vec<Typed> { std::mem::take(&mut TYPED.lock().unwrap()) }
#[no_mangle]
extern "system" fn Java_io_github_yoshida_1kd_datspin_Main_typed(mut e: JNIEnv, _: JClass, kind: i32, s: JString) {
    let s: String = e.get_string(&s).map(Into::into).unwrap_or_default();
    TYPED.lock().unwrap().push(match kind { 1 => Typed::Open(s), 2 => Typed::Gone(s.parse().unwrap_or(1)), 3 => Typed::Enter, 5 => Typed::Page(s.into()), 6 => Typed::Seal(s.into()), 7 => Typed::Refused(s.into()), 4 => Typed::Covered(s.parse().unwrap_or(0)), _ => Typed::Words(s) });
    if let Some(f) = WAKE.get() { f(); }
}
/// The keyboard comes or goes; asked often, told once.
pub fn keyboard(on: bool) {
    static NOW: Mutex<bool> = Mutex::new(false);
    if std::mem::replace(&mut *NOW.lock().unwrap(), on) != on { call("keyboard", if on { "on" } else { "" }); }
}

/// Files that were handed over since the last time.
pub fn come() -> Vec<PathBuf> { std::mem::take(&mut COME.lock().unwrap()) }
/// Called when one comes.
pub fn on_come(f: impl Fn() + Send + Sync + 'static) { let _ = WAKE.set(Box::new(f)); }

#[no_mangle]
extern "system" fn Java_io_github_yoshida_1kd_datspin_Main_come(mut e: JNIEnv, _: JClass, path: JString) {
    if let Ok(p) = e.get_string(&path) { COME.lock().unwrap().push(PathBuf::from(String::from(p))); }
    if let Some(f) = WAKE.get() { f(); }
}
/// The activity in front. (The context the crates know is the application, which has none of these methods.)
static HERE: Mutex<Option<(JavaVM, GlobalRef)>> = Mutex::new(None);
#[no_mangle]
extern "system" fn Java_io_github_yoshida_1kd_datspin_Main_here(e: JNIEnv, _: JClass, me: JObject) {
    if let (Ok(vm), Ok(me)) = (e.get_java_vm(), e.new_global_ref(me)) { *HERE.lock().unwrap() = Some((vm, me)); }
}
/// A method of the activity with one text. None: it did not work.
fn call(name: &str, s: &str) -> Option<()> {
    let l = HERE.lock().unwrap();
    let (vm, me) = l.as_ref()?;
    let mut e = vm.attach_current_thread().ok()?;
    let s = e.new_string(s).ok()?;
    let r = e.call_method(me, name, "(Ljava/lang/String;)V", &[JValue::Object(&s)]);
    if r.is_err() { let _ = e.exception_describe(); let _ = e.exception_clear(); return None; }
    Some(())
}
fn told(name: &str) -> Option<String> {
    let l = HERE.lock().unwrap();
    let (vm, me) = l.as_ref()?;
    let mut e = vm.attach_current_thread().ok()?;
    let r = e.call_method(me, name, "()Ljava/lang/String;", &[]).and_then(|v| v.l());
    let Ok(o) = r else { let _ = e.exception_clear(); return None };
    if o.is_null() { return None; }
    let s: JString = o.into();
    let s = e.get_string(&s).ok()?;
    Some(s.into())
}
/// Lets the person choose a PDF; it comes later.
pub fn pick() { call("pick", ""); }
/// PDFs and pictures to be pages, or a picture for a seal; they come later (Typed).
pub fn add(pages: bool) { call("add", if pages { "pages" } else { "" }); }
/// The system's print screen. ours: the file is taken away afterwards.
pub fn print(name: &str, p: &std::path::Path, ours: bool) -> bool { call("print", &format!("{}\n{}{}", name.replace('\n', " "), if ours { "-" } else { "+" }, p.to_string_lossy())).is_some() }
/// A file was written: it goes back to where it came from, or the person is asked where to.
pub fn saved(p: &std::path::Path) { call("saved", &p.to_string_lossy()); }
/// The same for what saves itself: nobody is asked, `Refused` comes when it is not taken.
pub fn kept(p: &std::path::Path) { call("kept", &p.to_string_lossy()); }
/// The program goes to the back, as it is.
pub fn away() { call("away", ""); }
pub fn view(url: &str) -> bool { call("view", url).is_some() }
pub fn copy(s: &str) -> bool { call("copy", s).is_some() }
pub fn paste() -> Option<String> { told("paste") }
/// Where a new file is written before it is given away.
pub fn new_file(name: &str) -> Option<PathBuf> { let d = PathBuf::from(told("outbox")?); std::fs::create_dir_all(&d).ok()?; Some(d.join(name)) }
