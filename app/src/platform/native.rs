//! A native program (native/): `platform`. What the page keeps in its
//! document, the `<body>`'s attributes and classes, the text of its
//! panels, is kept here in maps, and read by the program that drives
//! the simulator (`crate::native`). Files come from the site on disk,
//! as the server would serve them (`site`), with no server between.

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::rc::Rc;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

#[path = "worker.rs"]
pub mod worker;

use futures_executor::{LocalPool, LocalSpawner};
use futures_util::task::LocalSpawnExt;

/// The program's stand-in for the page's window: what the page would
/// show and say, and what it is given.
pub type Window = Rc<Page>;

/// What the picture is drawn on: the window's size is the page's.
pub type Canvas = ();

/// What loading fails with: a message.
pub type Error = String;

pub fn error(e: impl ToString) -> Error {
    e.to_string()
}

#[derive(Default)]
pub struct Page {
    /// The `<body>`'s attributes and classes.
    pub body: RefCell<BTreeMap<String, String>>,
    pub classes: RefCell<BTreeSet<String>>,
    /// The text of each panel and readout, by its element's id.
    pub texts: RefCell<BTreeMap<String, String>>,
    /// The marks of the start, ms on the clock.
    pub marks: RefCell<Vec<(String, f64)>>,
    /// The size of what is drawn on, pixels.
    pub size: Cell<(u32, u32)>,
    /// The gamepads as last read (`crate::native::Sim::set_pads`).
    pub pads: RefCell<Vec<input::Pad>>,
    /// The pads' layouts set up, by id, as JSON, with the tunings
    /// (`crate::gamepad`).
    pub layouts: RefCell<HashMap<String, String>>,
    /// The address a page would have: the query the program started
    /// with, then the session's settings as they change (`remember`).
    pub address: RefCell<String>,
    /// The links followed and not yet opened by the program that drives
    /// the simulator (`crate::native::Sim::take_links`).
    pub links: RefCell<Vec<String>>,
    /// The pilot has chosen Exit (`crate::native::Sim::ended`).
    pub ended: Cell<bool>,
    /// What the renderer draws into, given once to the renderer's start,
    /// and how it presents (`crate::native::Options`).
    pub target: RefCell<Option<render::NativeTarget>>,
    pub present: Cell<Option<wgpu::PresentMode>>,
}

thread_local! {
    /// The work that waits for data: run by `run_until_stalled`, each
    /// frame, and `block_on` for the start.
    static POOL: RefCell<LocalPool> = RefCell::new(LocalPool::new());
    static SPAWNER: RefCell<LocalSpawner> = POOL.with(|pool| RefCell::new(pool.borrow().spawner()));
    /// The site the files come from.
    static SITE: RefCell<Option<Arc<site::Site>>> = const { RefCell::new(None) };
    /// The commit the site is built of (`commit`).
    static COMMIT: RefCell<String> = const { RefCell::new(String::new()) };
}

/// Ends when the work is next given its turn: the other work that
/// waits has had one.
pub async fn later() {
    let mut waited = false;
    std::future::poll_fn(|context| {
        if std::mem::replace(&mut waited, true) {
            return std::task::Poll::Ready(());
        }
        context.waker().wake_by_ref();
        std::task::Poll::Pending
    })
    .await
}

/// Ends `ms` after it is first waited for. Only a request that failed waits
/// so, and the site is on disk: a thread of its own is no cost.
pub async fn sleep(ms: u32) {
    let done = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let mut started = false;
    std::future::poll_fn(|context| {
        if done.load(std::sync::atomic::Ordering::Acquire) {
            return std::task::Poll::Ready(());
        }
        if !std::mem::replace(&mut started, true) {
            let (done, waker) = (done.clone(), context.waker().clone());
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_millis(ms as u64));
                done.store(true, std::sync::atomic::Ordering::Release);
                waker.wake();
            });
        }
        std::task::Poll::Pending
    })
    .await
}

thread_local! {
    /// The lines of the log on this thread since `logged` was last asked.
    static LOGGED: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
    /// What stands between this thread and its site (`cut`).
    static CUT: RefCell<Option<Cut>> = const { RefCell::new(None) };
}

/// A line on standard error.
pub fn log(text: &str) {
    eprintln!("ezfs: {text}");
    LOGGED.with_borrow_mut(|logged| logged.push(text.to_string()));
}

/// Takes the log's lines so far: for tests.
pub fn logged() -> Vec<String> {
    LOGGED.take()
}

/// How a request for a path fails, if it does.
type Cut = Box<dyn Fn(&str) -> Option<Fault>>;

/// How a network that a test puts between the program and its site fails.
#[derive(Clone, Copy, Debug)]
pub enum Fault {
    /// No answer.
    Dropped,
    /// An answer of this status.
    Status(u16),
}

/// Has each request on this thread fail as `cut` says, from now on; None
/// ends it. A disk drops nothing: this is for tests of the page's rule
/// (`connection`).
pub fn cut(cut: Option<Cut>) {
    CUT.set(cut);
}

/// The way to the file at `path`, as `connection::ask` has it.
pub async fn reach(path: &str) -> Result<(), Error> {
    use super::connection::{Failed, ask};
    let reached = ask(path, async || match CUT.with_borrow(|cut| cut.as_ref().and_then(|cut| cut(path))) {
        None => Ok(()),
        Some(Fault::Dropped) => Err(Failed::Dropped("cut".into())),
        Some(Fault::Status(status)) => Err(Failed::status(path, status)),
    });
    noted(path, reached.await)
}

/// Runs work that waits, on this thread, when the program next lets it.
pub fn spawn(work: impl std::future::Future<Output = ()> + 'static) {
    SPAWNER.with(|spawner| spawner.borrow().spawn_local(work).expect("the pool runs as long as the thread"));
}

/// Ends the work that waits, when the simulator ends. Work that is
/// dropped reads this thread's own state (`gate::Slot`), which is gone
/// by the time the thread's pool would drop it.
pub fn end() {
    let pool = LocalPool::new();
    SPAWNER.with(|spawner| *spawner.borrow_mut() = pool.spawner());
    let ended = POOL.with(|old| old.replace(pool));
    drop(ended);
}

/// Runs every piece of work until none can go on.
pub fn run_until_stalled() {
    POOL.with(|pool| pool.borrow_mut().run_until_stalled());
}

/// During flight, leave ready scenery tasks for the next redraw once their
/// share of this frame is spent. An individual decode runs to completion.
pub fn tend_flight() {
    let start = Instant::now();
    POOL.with(|pool| {
        let mut pool = pool.borrow_mut();
        while pool.try_run_one() && start.elapsed() < Duration::from_millis(2) {}
    });
}

/// Runs `work` to its end, and other work meanwhile.
pub fn block_on<T>(work: impl std::future::Future<Output = T>) -> T {
    POOL.with(|pool| pool.borrow_mut().run_until(work))
}

/// The site the files are read from.
pub fn set_site(site: site::Site) {
    let commit = site.read(site::COMMIT).ok().and_then(|bytes| String::from_utf8(bytes).ok()).unwrap_or_default();
    COMMIT.with(|c| *c.borrow_mut() = commit.trim().to_string());
    SITE.with(|s| *s.borrow_mut() = Some(Arc::new(site)));
}

/// The commit the build is of; empty where the site has none. Not among
/// the files asked for (`note_asked`): the page has it in its own text.
pub fn commit() -> String {
    COMMIT.with(|c| c.borrow().clone())
}

/// What `make` makes of a file's bytes, made once in this program: the
/// same file with the same bytes gives a copy of what was made of it
/// before. A program starts once and gains nothing; the cases of a test
/// start many times in one, each of the same files.
pub fn kept<T: Clone + Send + 'static, E>(path: &str, bytes: &[u8], make: impl FnOnce() -> Result<T, E>) -> Result<T, E> {
    type Kept = std::collections::HashMap<(String, std::any::TypeId), (Vec<u8>, Box<dyn std::any::Any + Send>)>;
    static KEPT: std::sync::OnceLock<std::sync::Mutex<Kept>> = std::sync::OnceLock::new();
    let kept = KEPT.get_or_init(Default::default);
    let key = (path.to_string(), std::any::TypeId::of::<T>());
    if let Some((of, made)) = kept.lock().unwrap().get(&key)
        && of == bytes
        && let Some(made) = made.downcast_ref::<T>()
    {
        return Ok(made.clone());
    }
    let made = make()?;
    kept.lock().unwrap().insert(key, (bytes.to_vec(), Box::new(made.clone())));
    Ok(made)
}

/// The addresses asked of the site since `record_asked`, where a
/// program keeps them: each as the page would fetch it, with its `?v=`.
static ASKED: std::sync::Mutex<Option<std::collections::BTreeSet<String>>> = std::sync::Mutex::new(None);

/// Keeps every address asked of the site from now on (`asked`).
pub fn record_asked() {
    ASKED.lock().unwrap().get_or_insert_with(Default::default);
}

/// The addresses asked of the site since `record_asked`, in order of
/// address.
pub fn asked() -> Vec<String> {
    ASKED.lock().unwrap().iter().flatten().cloned().collect()
}

fn note_asked(path: &str) {
    if let Some(asked) = ASKED.lock().unwrap().as_mut() {
        asked.insert(path.to_string());
    }
}

/// The files that could not be read or prepared since `failures` was last asked, each with why. A picture leaves out
/// what it cannot have, or waits for it: the program that draws it must hear of it.
static FAILURES: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());

/// Takes the failures so far.
pub fn failures() -> Vec<String> {
    std::mem::take(&mut FAILURES.lock().unwrap())
}

/// Takes back that a file is not in the site: it was asked for ahead of the
/// one that says whether it is (`terrain::index::Fetch::certain`). Any other
/// failure to read it stays.
pub fn may_be_absent(path: &str) {
    FAILURES.lock().unwrap().retain(|failure| !(failure.starts_with(&format!("{path}: ")) && failure.ends_with("not in the site")));
}

/// Notes a file that could not be read or prepared, with why.
pub fn unread(why: &str) {
    FAILURES.lock().unwrap().push(why.to_owned());
}

fn noted<T>(path: &str, result: Result<T, Error>) -> Result<T, Error> {
    if let Err(e) = &result {
        unread(&format!("{path}: {e}"));
    }
    result
}

/// A file of the site, as the page would fetch it.
pub fn read(path: &str) -> Result<Vec<u8>, Error> {
    note_asked(path);
    let site = SITE.with(|s| s.borrow().clone()).ok_or_else(|| format!("{path}: no site to read from"))?;
    noted(path, site.read(path).map_err(|e| e.to_string()))
}

/// A file that a site may be without, as the scene page's is without the shipped page.
pub fn read_optional(path: &str) -> Option<Vec<u8>> {
    note_asked(path);
    SITE.with(|s| s.borrow().clone())?.read(path).ok()
}

/// Read and prepare an owned CPU asset, keeping Rc caches and all GPU work on
/// the frame thread. The caller holds a fetch-gate slot through completion, so
/// at most as many jobs as the gate has slots (including completed results) can be retained at once.
pub async fn read_decoded<T: Send + 'static>(
    path: &str,
    decode: impl FnOnce(Vec<u8>) -> Result<T, String> + Send + 'static,
) -> Result<(usize, T), Error> {
    note_asked(path);
    let site = SITE.with(|s| s.borrow().clone()).ok_or_else(|| format!("{path}: no site to read from"))?;
    let (path, asked) = (path.to_owned(), path);
    if std::env::var_os("EZFS_STREAM_TRACE").is_some() {
        eprintln!("stream-request,{:.3},{path}", now());
    }
    let result = worker::run(move || {
        let start = Instant::now();
        let bytes = site.read(&path).map_err(|e| e.to_string())?;
        let size = bytes.len();
        let read = start.elapsed();
        let result = decode(bytes);
        if std::env::var_os("EZFS_STREAM_TRACE").is_some() {
            eprintln!("stream,{:.3},{path},{size},{:.3},{:.3}", now(), read.as_secs_f64() * 1000.0, (start.elapsed() - read).as_secs_f64() * 1000.0);
        }
        result.map(|value| (size, value))
    }).await;
    noted(asked, result)
}

pub fn set_body(window: &Window, name: &str, value: Option<&str>) {
    let mut body = window.body.borrow_mut();
    match value {
        Some(value) => body.insert(name.to_string(), value.to_string()),
        None => body.remove(name),
    };
}

pub fn body(window: &Window, name: &str) -> Option<String> {
    window.body.borrow().get(name).cloned()
}

pub fn set_body_class(window: &Window, class: &str, on: bool) {
    let mut classes = window.classes.borrow_mut();
    if on {
        classes.insert(class.to_string());
    } else {
        classes.remove(class);
    }
}

pub fn set_text(window: &Window, id: &str, text: &str) {
    window.texts.borrow_mut().insert(id.to_string(), text.to_string());
}

/// What a test has done to a thread's clock.
#[derive(Clone, Copy, Default)]
struct Moved {
    /// How far it has moved it on (`skip_clock`), ms.
    skipped: f64,
    /// Where it has held it (`hold_clock`): the real time then, ms.
    held: Option<f64>,
}

impl Moved {
    fn now(self) -> f64 {
        self.held.unwrap_or_else(real) + self.skipped
    }
}

thread_local! {
    static MOVED: Arc<Mutex<Moved>> = Arc::default();
}

/// Changes this thread's clock.
fn moved<T>(change: impl FnOnce(&mut Moved) -> T) -> T {
    MOVED.with(|moved| change(&mut moved.lock().expect("nothing panics with it")))
}

/// The real time, ms since the program first looked.
fn real() -> f64 {
    static START: OnceLock<Instant> = OnceLock::new();
    START.get_or_init(Instant::now).elapsed().as_secs_f64() * 1000.0
}

/// The program's clock, ms since it first looked.
pub fn now() -> f64 {
    moved(|moved| moved.now())
}

/// This thread's clock, for another to read.
pub fn shared_clock() -> impl Fn() -> f64 + Clone + Send + 'static {
    let moved = MOVED.with(Arc::clone);
    move || moved.lock().expect("nothing panics with it").now()
}

/// Whether this thread's clock is held (`hold_clock`).
pub fn clock_held() -> bool {
    moved(|moved| moved.held.is_some())
}

/// Holds the clock of this thread, and of the simulator on it: from now on only `skip_clock` moves it.
/// The time a call takes is then the test's to set, independent of the machine's load: for tests.
pub fn hold_clock() {
    moved(|moved| moved.held = Some(moved.held.unwrap_or_else(real)));
}

/// Sets the clock of this thread, and of the simulator on it, to `ms`, and holds it there: a replay's frames are
/// flown at the times recorded (`native::Sim::replay`).
pub fn set_clock(ms: f64) {
    moved(|moved| *moved = Moved { skipped: 0.0, held: Some(ms) });
}

/// Moves the clock of this thread, and of the simulator on it, on by `ms`, as a process that was stopped or a
/// machine that slept sees it: for tests.
pub fn skip_clock(ms: f64) {
    moved(|moved| moved.skipped += ms);
}

pub fn clock(_: &Window) -> f64 {
    now()
}

/// The time, POSIX ms, UTC.
pub fn utc_ms() -> f64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0.0, |d| d.as_secs_f64() * 1000.0)
}

pub fn mark(window: &Window, name: &str) {
    window.marks.borrow_mut().push((name.to_string(), now()));
    crate::loading::marked(window, name);
}

pub fn clear_marks(window: &Window) {
    window.marks.borrow_mut().clear();
}

/// A window's pixels are the picture's: one to a point.
pub fn pixel_ratio(_: &Window) -> f64 {
    1.0
}

/// A native window's pixels are its own: no budget makes them fewer.
pub fn cap_ratio(_: f64) {}

pub fn pixel_size(window: &Window, _: &Canvas) -> (u32, u32) {
    let (width, height) = window.size.get();
    (width.max(1), height.max(1))
}

pub fn size_canvas(_: &Canvas, _: (u32, u32)) {}

/// The About page, from the pause menu's About row: the public site's,
/// in the desktop's browser, as the credits' links are opened.
pub const ABOUT: &str = "https://ezfs.fly/about/";

/// Follows a link: the program that drives the simulator opens it
/// (`crate::native::Sim::take_links`).
pub fn open_url(window: &Window, url: &str) -> Result<(), Error> {
    window.links.borrow_mut().push(url.to_string());
    Ok(())
}

/// The program can always end itself.
pub fn can_exit(_: &Window) -> bool {
    true
}

/// Ends the program: the one that drives the simulator does so
/// (`crate::native::Sim::ended`).
pub fn exit(window: &Window) {
    window.ended.set(true);
}
