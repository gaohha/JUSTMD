//! Images for the preview: read and decode off the window thread, keep a
//! bounded cache, draw at display size. Only files on local drives are read; links,
//! junctions, network drives, shares, devices and online-only cloud files are
//! refused before any byte is read. Only explicit per-image clicks may fetch HTTP(S).
mod web;
use super::*;
use crate::layout::Picture;
use feathermd::image::{self as rules, Source};
use std::{
    collections::HashMap,
    io::Read,
    path::Path,
    rc::Rc,
    sync::{
        atomic::{AtomicBool, AtomicUsize},
        mpsc::{self, Receiver, SyncSender},
    },
    thread::JoinHandle,
};
use windows_sys::Win32::{
    Graphics::GdiPlus as gp, Storage::FileSystem::*, System::Com::COINIT_MULTITHREADED,
};

/// GDI+ 32-bit premultiplied BGRA (PixelFormat32bppPARGB).
const PARGB: i32 = 0x000E_200B;
const ORIENTATION: u32 = 0x0112;
/// Decoded copies keep at most this side length; display copies are made from them.
const KEEP_SIDE: u32 = 2048;
/// Pixels (decoded images plus their display copies) kept resident. Past this the
/// images that are not on screen give up their pixels, least recently drawn first;
/// their size stays known so the layout does not move, and they are read again when
/// drawn. Images on screen are never given up, so a screen of big images may pass it.
const RESIDENT_BYTES: usize = 20 * 1024 * 1024;
/// The most pixels held at all, on-screen images included; a further image is refused.
const CACHE_BYTES: usize = 160 * 1024 * 1024;
/// Images one page may show. Their pixels are bounded by `RESIDENT_BYTES`, so this
/// only bounds the reading queue and the entries; a contact sheet of a hundred fits.
const PAGE_IMAGES: usize = 128;
/// Reads of images on screen that may wait for the decoder.
const URGENT_QUEUED: usize = 16;
/// Finished decodes waiting for the window thread; the decoder waits when it is full,
/// so a slow window cannot pile up a page of decoded images.
const RESULTS_QUEUED: usize = 4;
/// Cloud-file (OneDrive) and deduplicated files are ordinary files behind a
/// reparse point; every other reparse point is a link and is refused.
const TAG_CLOUD: u32 = 0x9000_001A;
const TAG_CLOUD_MASK: u32 = 0x0000_F000;
const TAG_ONEDRIVE: u32 = 0x8000_0021;
const TAG_DEDUP: u32 = 0x8000_0013;
const DRIVE_REMOVABLE: u32 = 2;
const DRIVE_FIXED: u32 = 3;
const DRIVE_CDROM: u32 = 5;
const DRIVE_RAMDISK: u32 = 6;
/// Live decoder threads. GDI+ is shut down only at zero, so a read that outlives
/// the window cannot use a dead GDI+.
pub(super) static DECODERS_ALIVE: AtomicUsize = AtomicUsize::new(0);
const WEB_DEADLINE: Duration = Duration::from_secs(15);

/// Why an image is not shown.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Failure {
    Missing,
    /// A link, junction, network drive, device or similar path.
    Refused,
    /// An online-only cloud file: reading it would download it.
    Online,
    TooLarge,
    Unreadable,
    /// Past the page's image count; retried when a later page has room.
    Limit,
    /// The page's images already fill the decoded-image budget; not retried.
    Memory,
    Network,
    Timeout,
    Redirect,
    Busy,
}
impl Failure {
    pub(super) fn note(self) -> &'static str {
        match self {
            Self::Missing => tr("找不到文件"),
            Self::Refused => tr("不读取链接、网络或设备路径"),
            Self::Online => tr("仅在云端，未下载"),
            Self::TooLarge => tr("文件过大"),
            Self::Unreadable => tr("无法读取"),
            Self::Limit | Self::Memory => tr("已达图片数量上限"),
            Self::Network => tr("下载失败，点击重试"),
            Self::Timeout => tr("下载超时，点击重试"),
            Self::Redirect => tr("地址已跳转，请使用图片直链"),
            Self::Busy => tr("下载队列已满，点击重试"),
        }
    }
}

/// Premultiplied BGRA rows, top-down, `width * 4` bytes each, orientation applied.
pub(super) struct Decoded {
    pub(super) width: u32,
    pub(super) height: u32,
    pub(super) pixels: Vec<u8>,
}

/// A display-size copy of a decoded image (a 32-bit top-down DIB section).
struct Scaled {
    bitmap: HBITMAP,
    width: i32,
    height: i32,
}
impl Drop for Scaled {
    fn drop(&mut self) {
        unsafe {
            DeleteObject(self.bitmap);
        }
    }
}

enum State {
    Pending(Job),
    Ready(Arc<Decoded>),
    /// Decoded once and given up to save memory (a local image off screen): the
    /// size is kept in `Entry::dims`, and drawing it reads it again.
    Dropped,
    Failed(Failure),
}
#[derive(Clone)]
struct Job {
    id: u64,
    key: String,
    cancel: Arc<AtomicBool>,
    deadline: Option<Instant>,
}
impl Job {
    fn expired(&self) -> bool {
        self.cancel.load(Ordering::SeqCst) || self.deadline.is_some_and(|d| Instant::now() >= d)
    }
}
struct Entry {
    state: State,
    scaled: Option<Scaled>,
    /// The last layout pass that referenced this image.
    used: u64,
    /// Decoded size, kept while the pixels are given up or read again.
    dims: Option<(u32, u32)>,
    /// A web image: never read again without a click, so it is forgotten instead.
    remote: bool,
    /// The paint that last drew it (0: never).
    shown: u64,
    /// When its pixels arrived; of equal `shown`, the latest goes first.
    order: u64,
}
impl Entry {
    fn new(state: State, used: u64, remote: bool) -> Self {
        Self {
            state,
            scaled: None,
            used,
            dims: None,
            remote,
            shown: 0,
            order: 0,
        }
    }
    /// Bytes of its display copy.
    fn scaled_bytes(&self) -> usize {
        self.scaled
            .as_ref()
            .map_or(0, |s| s.width as usize * s.height as usize * 4)
    }
}

/// What a batch of finished decodes changed.
#[derive(Default, Clone, Copy, PartialEq, Eq, Debug)]
pub(super) struct Arrived {
    /// A size or an outcome on the page changed: lay it out again.
    pub(super) layout: bool,
    /// Pixels came back for an image the layout already has the size of: draw again.
    pub(super) repaint: bool,
}

struct Worker {
    requests: Option<SyncSender<Job>>,
    /// Reads of images that are on screen, taken before the page's queued ones.
    urgent: Option<SyncSender<Job>>,
    results: Receiver<(Job, Result<Decoded, Failure>)>,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}
impl Worker {
    fn start(remote: bool) -> Self {
        let (requests, inbox) = mpsc::sync_channel::<Job>(if remote { 4 } else { PAGE_IMAGES });
        let (urgent, urgent_inbox) = mpsc::sync_channel::<Job>(URGENT_QUEUED);
        let (outbox, results) = mpsc::sync_channel(RESULTS_QUEUED);
        let stop = Arc::new(AtomicBool::new(false));
        let quit = stop.clone();
        // Before the thread exists, so shutdown never misses it.
        DECODERS_ALIVE.fetch_add(1, Ordering::SeqCst);
        let thread = std::thread::spawn(move || unsafe {
            // GDI+ codecs may use COM; this thread never shows UI.
            let com = CoInitializeEx(null(), COINIT_MULTITHREADED as u32);
            'jobs: loop {
                if quit.load(Ordering::SeqCst) {
                    break;
                }
                // What is on screen first, then the page's queue in order.
                let job = match urgent_inbox.try_recv() {
                    Ok(job) => job,
                    Err(mpsc::TryRecvError::Disconnected) => break,
                    Err(mpsc::TryRecvError::Empty) => {
                        match inbox.recv_timeout(Duration::from_millis(15)) {
                            Ok(job) => job,
                            Err(mpsc::RecvTimeoutError::Timeout) => continue,
                            Err(mpsc::RecvTimeoutError::Disconnected) => break,
                        }
                    }
                };
                if job.expired() {
                    continue;
                }
                let result = if let Some(deadline) = job.deadline {
                    web::get(&job.key, &job.cancel, deadline).and_then(|bytes| {
                        if job.expired() {
                            Err(Failure::Timeout)
                        } else {
                            decode(&bytes, KEEP_SIDE)
                        }
                    })
                } else {
                    load(Path::new(&job.key))
                };
                // Wait while the window thread has not taken the earlier results, but
                // never past shutdown.
                let mut item = (job, result);
                loop {
                    if quit.load(Ordering::SeqCst) {
                        break 'jobs;
                    }
                    match outbox.try_send(item) {
                        Ok(()) => break,
                        Err(mpsc::TrySendError::Full(back)) => {
                            item = back;
                            std::thread::sleep(Duration::from_millis(5));
                        }
                        Err(mpsc::TrySendError::Disconnected(_)) => break 'jobs,
                    }
                }
            }
            if com >= 0 {
                CoUninitialize();
            }
            DECODERS_ALIVE.fetch_sub(1, Ordering::SeqCst);
        });
        Self {
            requests: Some(requests),
            urgent: Some(urgent),
            results,
            stop,
            thread: Some(thread),
        }
    }
}
impl Drop for Worker {
    fn drop(&mut self) {
        // The thread stops after its current file. GDI+ shuts down after the window,
        // so wait briefly; a read that is still stuck leaves GDI+ running.
        self.stop.store(true, Ordering::SeqCst);
        self.requests = None;
        self.urgent = None;
        if let Some(thread) = self.thread.take() {
            let deadline = Instant::now() + Duration::from_secs(2);
            while !thread.is_finished() && Instant::now() < deadline {
                std::thread::sleep(Duration::from_millis(10));
            }
            if thread.is_finished() {
                let _ = thread.join();
            }
        }
    }
}
/// Decoded images of the open document, keyed by local path or validated URL.
#[derive(Default)]
pub(super) struct Pictures {
    entries: HashMap<Rc<str>, Entry>,
    /// Current layout pass; a web image used by an older pass may be forgotten.
    pass: u64,
    /// Images requested by the current pass.
    wanted: usize,
    /// Decoded bytes held by Ready entries.
    bytes: usize,
    /// The reading area has been painted this many times; an image drawn by the
    /// latest one is on screen and keeps its pixels.
    paint: u64,
    /// Decodes that have arrived, to order them.
    arrivals: u64,
    worker: Option<Worker>,
    web_worker: Option<Worker>,
    ticket: u64,
}
impl Drop for Pictures {
    fn drop(&mut self) {
        self.clear();
    }
}
impl Pictures {
    /// Starts a layout pass. Display copies of images the previous page used are
    /// released; decoded images stay until the cache needs room.
    pub(super) fn begin(&mut self) {
        self.pass += 1;
        self.wanted = 0;
        let previous = self.pass - 1;
        for entry in self.entries.values_mut() {
            if entry.used < previous {
                entry.scaled = None;
            }
        }
    }
    /// Notes an image the page shows, queueing it for decoding when new (or when an
    /// earlier page had no room for it).
    pub(super) fn want(&mut self, path: &Path) {
        let key = path.to_string_lossy();
        let retry = match self.entries.get_mut(key.as_ref()) {
            Some(entry) if entry.used == self.pass => return,
            Some(entry) => {
                entry.used = self.pass;
                matches!(entry.state, State::Failed(Failure::Limit))
            }
            None => true,
        };
        self.wanted += 1;
        if !retry {
            return;
        }
        let state = if self.wanted > PAGE_IMAGES {
            State::Failed(Failure::Limit)
        } else {
            self.queue(&key, false, false)
        };
        self.entries
            .insert(Rc::from(key.as_ref()), Entry::new(state, self.pass, false));
    }
    fn queue(&mut self, key: &str, remote: bool, urgent: bool) -> State {
        self.ticket += 1;
        let job = Job {
            id: self.ticket,
            key: key.into(),
            cancel: Arc::new(AtomicBool::new(false)),
            deadline: remote.then(|| Instant::now() + WEB_DEADLINE),
        };
        let slot = if remote {
            &mut self.web_worker
        } else {
            &mut self.worker
        };
        let worker = slot.get_or_insert_with(|| Worker::start(remote));
        let inbox = if urgent {
            &worker.urgent
        } else {
            &worker.requests
        };
        match inbox {
            Some(tx) if tx.try_send(job.clone()).is_ok() => State::Pending(job),
            _ => State::Failed(if remote {
                Failure::Busy
            } else {
                Failure::Limit
            }),
        }
    }
    /// Called only after the user confirms a single URL. Never remembered as an
    /// automatic-download permission, even after eviction or a document reload.
    pub(super) fn request_web(&mut self, src: &str) {
        let Some(url) = rules::WebImage::parse(src).map(|u| u.url) else {
            return;
        };
        if self
            .entries
            .get(url.as_str())
            .is_some_and(|e| matches!(e.state, State::Pending(_) | State::Ready(_)))
        {
            return;
        }
        let count = self
            .entries
            .values()
            .filter(|e| {
                e.used == self.pass && matches!(e.state, State::Pending(_) | State::Ready(_))
            })
            .count();
        let state = if count >= PAGE_IMAGES {
            State::Failed(Failure::Limit)
        } else {
            self.queue(&url, true, false)
        };
        self.entries
            .insert(Rc::from(url), Entry::new(state, self.pass, true));
    }
    /// Mark previously requested remote images as visible without scheduling I/O.
    pub(super) fn touch_web(&mut self, src: &str) {
        if let Some(url) = rules::WebImage::parse(src)
            && let Some(entry) = self.entries.get_mut(url.url.as_str())
        {
            entry.used = self.pass;
        }
    }
    /// What layout shows for `src` of a document in `folder`.
    pub(super) fn lookup(&self, src: &str, folder: &Path, local: bool) -> Picture {
        if let Some(url) = rules::WebImage::parse(src) {
            return self.cached(&url.url).unwrap_or(Picture::Load {
                url: url.url,
                note: tr("点击加载网络图片"),
            });
        }
        if !local {
            return Picture::Off;
        }
        match rules::resolve(src, folder) {
            Source::Remote => Picture::Note(tr("网络图片不下载")),
            Source::Refused => Picture::Note(Failure::Refused.note()),
            Source::Unsupported => Picture::Note(tr("不支持的格式")),
            Source::Local(path) => self
                .cached(&path.to_string_lossy())
                .unwrap_or(Picture::Note(tr("正在载入"))),
        }
    }
    fn cached(&self, src: &str) -> Option<Picture> {
        let remote = rules::WebImage::parse(src).is_some();
        match self.entries.get_key_value(src) {
            Some((key, entry)) => match &entry.state {
                State::Ready(image) => Some(Picture::Ready {
                    width: image.width,
                    height: image.height,
                    key: key.clone(),
                }),
                // Pixels given up or being read again: the layout keeps the size it
                // had, so nothing on the page moves.
                State::Pending(_) | State::Dropped => Some(match entry.dims {
                    Some((width, height)) => Picture::Ready {
                        width,
                        height,
                        key: key.clone(),
                    },
                    None => Picture::Note(tr("正在载入")),
                }),
                State::Failed(failure) => Some(if remote {
                    Picture::Load {
                        url: src.into(),
                        note: match failure {
                            Failure::Network
                            | Failure::Timeout
                            | Failure::Busy
                            | Failure::Redirect => failure.note(),
                            Failure::TooLarge => tr("图片过大，点击重试"),
                            Failure::Limit | Failure::Memory => tr("已达图片上限，点击重试"),
                            _ => tr("格式无效或不支持，点击重试"),
                        },
                    }
                } else {
                    Picture::Note(failure.note())
                }),
            },
            None => None,
        }
    }
    /// Takes finished decodes. `layout` is set when one changed something on the page
    /// on screen that the layout depends on; `repaint` when only pixels came back.
    pub(super) fn receive(&mut self) -> Arrived {
        let finished: Vec<_> = [&self.worker, &self.web_worker]
            .into_iter()
            .flatten()
            .flat_map(|worker| worker.results.try_iter())
            .collect();
        let mut arrived = Arrived::default();
        // A stuck WinHTTP call never blocks the GUI or the local decoder. The
        // single network worker and bounded queue also cap abandoned work.
        for entry in self.entries.values_mut() {
            if let State::Pending(job) = &entry.state
                && job.expired()
            {
                job.cancel.store(true, Ordering::SeqCst);
                entry.state = State::Failed(Failure::Timeout);
                arrived.layout |= entry.used == self.pass;
            }
        }
        for (job, result) in finished {
            let (used, known) = match self.entries.get(job.key.as_str()) {
                Some(Entry {
                    state: State::Pending(pending),
                    used,
                    dims,
                    ..
                }) if pending.id == job.id => (*used, *dims),
                _ => continue,
            };
            let mut dims = known;
            let state = match result {
                Ok(image) => {
                    let cost = image.pixels.len();
                    if self.make_room(cost) {
                        self.bytes += cost;
                        dims = Some((image.width, image.height));
                        State::Ready(Arc::new(image))
                    } else {
                        State::Failed(Failure::Memory)
                    }
                }
                Err(failure) => State::Failed(failure),
            };
            self.arrivals += 1;
            let ready = matches!(state, State::Ready(_));
            if let Some(entry) = self.entries.get_mut(job.key.as_str()) {
                entry.state = state;
                entry.scaled = None;
                entry.dims = dims;
                entry.order = self.arrivals;
            }
            // Pixels read again for an image the layout already has the size of
            // change nothing on the page: only draw them.
            if ready && known == dims {
                arrived.repaint |= used == self.pass;
            } else {
                arrived.layout |= used == self.pass;
            }
        }
        self.trim();
        arrived
    }
    /// Pixels held: decoded images and display copies.
    fn resident(&self) -> usize {
        self.bytes
            + self
                .entries
                .values()
                .map(Entry::scaled_bytes)
                .sum::<usize>()
    }
    /// Whether the latest paint drew this image: it is on screen.
    fn on_screen(&self, entry: &Entry) -> bool {
        self.paint > 0 && entry.shown == self.paint
    }
    /// Brings the pixels held down to `RESIDENT_BYTES` where it can: display copies
    /// of images off screen go first (drawing makes them again), then the decoded
    /// pixels of images off screen.
    fn trim(&mut self) {
        let screen = self.paint;
        if screen > 0 {
            for entry in self.entries.values_mut() {
                if entry.shown == screen {
                    continue;
                }
                entry.scaled = None;
                // A read again that nobody waits for any more (it scrolled out of
                // view first) is called off instead of delaying the images on screen.
                if let State::Pending(job) = &entry.state
                    && entry.dims.is_some()
                    && !entry.remote
                {
                    job.cancel.store(true, Ordering::SeqCst);
                    entry.state = State::Dropped;
                }
            }
        }
        while self.resident() > RESIDENT_BYTES && self.give_up() {}
    }
    /// Gives up the pixels of one image that is off screen: a local one keeps its
    /// size and is read again when drawn, a web one is forgotten (it is never read
    /// again without a click). The one drawn longest ago goes first; of those never
    /// drawn, the latest to arrive, so the start of the page stays.
    fn give_up(&mut self) -> bool {
        let victim = self
            .entries
            .iter()
            .filter(|(_, e)| {
                matches!(e.state, State::Ready(_))
                    && !self.on_screen(e)
                    && (!e.remote || e.used < self.pass)
            })
            .min_by_key(|(_, e)| (e.shown, std::cmp::Reverse(e.order)))
            .map(|(key, _)| key.clone());
        let Some(key) = victim else {
            return false;
        };
        if self.entries.get(&key).is_some_and(|e| e.remote) {
            if let Some(Entry {
                state: State::Ready(image),
                ..
            }) = self.entries.remove(&key)
            {
                self.bytes -= image.pixels.len();
            }
        } else if let Some(entry) = self.entries.get_mut(&key) {
            entry.scaled = None;
            if let State::Ready(image) = std::mem::replace(&mut entry.state, State::Dropped) {
                self.bytes -= image.pixels.len();
            }
        }
        true
    }
    /// Frees pixels of images off screen until `cost` more bytes fit the resident
    /// budget; false only when what is on screen leaves no room under `CACHE_BYTES`.
    fn make_room(&mut self, cost: usize) -> bool {
        while self.resident() + cost > RESIDENT_BYTES && self.give_up() {}
        self.resident() + cost <= CACHE_BYTES
    }
    /// Reads a given-up local image again, because it is being drawn.
    fn reload(&mut self, key: &str) {
        let state = self.queue(key, false, true);
        if let Some(entry) = self.entries.get_mut(key)
            && matches!(state, State::Pending(_))
        {
            entry.state = state;
        }
        // A full queue leaves it given up; the next paint asks again.
    }
    /// The reading area is about to be painted: images it draws are on screen.
    pub(super) fn begin_paint(&mut self) {
        self.paint += 1;
    }
    /// Forgets every image (another document, F5, or images turned off). Decodes in
    /// flight are dropped when they arrive.
    pub(super) fn clear(&mut self) {
        for entry in self.entries.values() {
            if let State::Pending(job) = &entry.state {
                job.cancel.store(true, Ordering::SeqCst);
            }
        }
        self.entries.clear();
        self.bytes = 0;
    }
    /// Images of the current page still being read (diagnostics).
    pub(super) fn pending(&self) -> usize {
        self.entries
            .values()
            .filter(|e| e.used == self.pass && matches!(e.state, State::Pending(_)))
            .count()
    }
    /// Decoded bytes held (diagnostics).
    pub(super) fn bytes(&self) -> usize {
        self.bytes
    }
    /// Images by state: ready, given up, being read, refused for the page's count,
    /// refused for memory, failed otherwise (diagnostics).
    pub(super) fn census(&self) -> [usize; 6] {
        let mut count = [0; 6];
        for entry in self.entries.values() {
            let slot = match &entry.state {
                State::Ready(_) => 0,
                State::Dropped => 1,
                State::Pending(_) => 2,
                State::Failed(Failure::Limit) => 3,
                State::Failed(Failure::Memory) => 4,
                State::Failed(_) => 5,
            };
            count[slot] += 1;
        }
        count
    }
    /// Display copies (one GDI bitmap each) held (diagnostics).
    pub(super) fn bitmaps(&self) -> usize {
        self.entries.values().filter(|e| e.scaled.is_some()).count()
    }
    /// Draws image `key` into `target`, making its display copy when the size
    /// changed; false when there was nothing to draw.
    /// Natural size of a decoded image, for the enlarged view.
    pub(super) fn size(&self, key: &str) -> Option<(u32, u32)> {
        match self.entries.get(key) {
            Some(Entry {
                state: State::Ready(image),
                ..
            }) => Some((image.width, image.height)),
            // Given up and being read again: the enlarged view waits for the pixels.
            Some(Entry {
                state: State::Dropped | State::Pending(_),
                dims,
                ..
            }) => *dims,
            _ => None,
        }
    }
    pub(super) unsafe fn draw(&mut self, dc: HDC, key: &str, target: RECT) -> bool {
        let (width, height) = (target.right - target.left, target.bottom - target.top);
        let screen = self.paint;
        let Some(entry) = self.entries.get_mut(key) else {
            return false;
        };
        // Drawn means on screen, whether or not its pixels are here yet.
        entry.shown = screen;
        if matches!(entry.state, State::Dropped) {
            self.reload(key);
            return false;
        }
        let State::Ready(image) = &entry.state else {
            return false;
        };
        if entry
            .scaled
            .as_ref()
            .is_none_or(|s| (s.width, s.height) != (width, height))
        {
            entry.scaled = None;
            entry.scaled = scale(dc, image, width, height);
        }
        let Some(scaled) = &entry.scaled else {
            return false;
        };
        let source = CreateCompatibleDC(dc);
        let old = SelectObject(source, scaled.bitmap);
        let drawn = GdiAlphaBlend(
            dc,
            target.left,
            target.top,
            width,
            height,
            source,
            0,
            0,
            width,
            height,
            BLENDFUNCTION {
                BlendOp: AC_SRC_OVER as u8,
                BlendFlags: 0,
                SourceConstantAlpha: 255,
                AlphaFormat: AC_SRC_ALPHA as u8,
            },
        ) != 0;
        SelectObject(source, old);
        DeleteDC(source);
        drawn
    }
}
/// The folder relative image references of `document` start from, as a
/// drive-absolute path (a relative command-line path is made absolute, and a
/// `\\?\C:\` prefix is dropped). None for documents on shares.
pub(super) fn folder(document: &Path) -> Option<PathBuf> {
    let absolute = std::path::absolute(document).ok()?;
    let parent = absolute.parent()?.to_string_lossy().into_owned();
    let parent = parent.strip_prefix(r"\\?\").unwrap_or(&parent);
    let b = parent.as_bytes();
    (b.len() >= 2 && b[0].is_ascii_alphabetic() && b[1] == b':').then(|| PathBuf::from(parent))
}

/// Whether `path` (drive-absolute, normalised by `image::resolve`) may be read
/// without leaving this computer: a local drive, no links on the way, not an
/// online-only cloud file. Only directory entries are queried; nothing is opened.
unsafe fn check(path: &Path) -> Result<(), Failure> {
    let text = path.to_string_lossy();
    let Some(root) = text.get(..3).filter(|r| r.ends_with(":\\")) else {
        return Err(Failure::Refused);
    };
    if !matches!(
        GetDriveTypeW(w(root).as_ptr()),
        DRIVE_FIXED | DRIVE_REMOVABLE | DRIVE_CDROM | DRIVE_RAMDISK
    ) {
        return Err(Failure::Refused);
    }
    // Every folder from the drive root down, then the file itself.
    let mut parts: Vec<&Path> = path.ancestors().filter(|p| p.parent().is_some()).collect();
    parts.reverse();
    for (index, part) in parts.iter().enumerate() {
        let mut data: WIN32_FIND_DATAW = zeroed();
        let find = FindFirstFileW(w(&part.to_string_lossy()).as_ptr(), &mut data);
        if find == INVALID_HANDLE_VALUE {
            return Err(Failure::Missing);
        }
        FindClose(find);
        let attributes = data.dwFileAttributes;
        let last = index + 1 == parts.len();
        if attributes & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
            let tag = data.dwReserved0;
            let cloud = (tag & !TAG_CLOUD_MASK) == TAG_CLOUD || tag == TAG_ONEDRIVE;
            if !cloud && tag != TAG_DEDUP {
                return Err(Failure::Refused);
            }
        }
        if last {
            if attributes & FILE_ATTRIBUTE_DIRECTORY != 0 {
                return Err(Failure::Missing);
            }
            if attributes & FILE_ATTRIBUTE_DEVICE != 0 {
                return Err(Failure::Refused);
            }
            if attributes
                & (FILE_ATTRIBUTE_OFFLINE
                    | FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS
                    | FILE_ATTRIBUTE_RECALL_ON_OPEN)
                != 0
            {
                return Err(Failure::Online);
            }
        } else if attributes & FILE_ATTRIBUTE_DIRECTORY == 0 {
            return Err(Failure::Missing);
        }
    }
    Ok(())
}

/// Reads at most `limit` bytes of a checked file; a longer file is refused.
fn read(path: &Path, limit: u64) -> Result<Vec<u8>, Failure> {
    let file = std::fs::File::open(path).map_err(|e| match e.kind() {
        std::io::ErrorKind::NotFound => Failure::Missing,
        _ => Failure::Unreadable,
    })?;
    let mut bytes = Vec::new();
    file.take(limit + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| Failure::Unreadable)?;
    if bytes.len() as u64 > limit {
        return Err(Failure::TooLarge);
    }
    Ok(bytes)
}

/// Worker: a resolved local path to display-ready pixels.
unsafe fn load(path: &Path) -> Result<Decoded, Failure> {
    check(path)?;
    let bytes = read(path, rules::MAX_BYTES)?;
    decode(&bytes, KEEP_SIDE)
}

/// GDI+ rotate/flip for an EXIF orientation (1 = as stored).
fn rotate_flip(orientation: u16) -> Option<gp::RotateFlipType> {
    Some(match orientation {
        2 => gp::RotateNoneFlipX,
        3 => gp::Rotate180FlipNone,
        4 => gp::Rotate180FlipX,
        5 => gp::Rotate90FlipX,
        6 => gp::Rotate90FlipNone,
        7 => gp::Rotate270FlipX,
        8 => gp::Rotate270FlipNone,
        _ => return None,
    })
}

unsafe fn orientation(image: *mut gp::GpImage) -> u16 {
    let mut size = 0u32;
    if gp::GdipGetPropertyItemSize(image, ORIENTATION, &mut size) != gp::Ok
        || (size as usize) < size_of::<gp::PropertyItem>() + 2
        || size > 4096
    {
        return 1;
    }
    // u64 storage keeps the PropertyItem header aligned.
    let mut buffer = vec![0u64; (size as usize).div_ceil(8)];
    let item = buffer.as_mut_ptr().cast::<gp::PropertyItem>();
    if gp::GdipGetPropertyItem(image, ORIENTATION, size, item) != gp::Ok
        || (*item).value.is_null()
        || (*item).length < 2
    {
        return 1;
    }
    (*item).value.cast::<u16>().read_unaligned()
}

/// Releases a COM object through its IUnknown vtable.
unsafe fn release(object: *mut core::ffi::c_void) {
    if !object.is_null() {
        let vtable = *(object as *const *const usize);
        let release: unsafe extern "system" fn(*mut core::ffi::c_void) -> u32 =
            std::mem::transmute(*vtable.add(2));
        release(object);
    }
}

/// Decodes encoded image `bytes` (any GDI+ raster type), applies the EXIF
/// orientation and shrinks the result to at most `max_side` pixels per side.
pub(super) unsafe fn decode(bytes: &[u8], max_side: u32) -> Result<Decoded, Failure> {
    if !rules::raster(bytes) {
        return Err(Failure::Unreadable);
    }
    let Ok(length) = u32::try_from(bytes.len()) else {
        return Err(Failure::TooLarge);
    };
    let stream = SHCreateMemStream(bytes.as_ptr(), length);
    if stream.is_null() {
        return Err(Failure::Unreadable);
    }
    let mut bitmap: *mut gp::GpBitmap = null_mut();
    let status = gp::GdipCreateBitmapFromStream(stream, &mut bitmap);
    let result = if status == gp::Ok && !bitmap.is_null() {
        let image = bitmap.cast::<gp::GpImage>();
        let result = convert(image, max_side);
        gp::GdipDisposeImage(image);
        result
    } else {
        Err(Failure::Unreadable)
    };
    release(stream);
    result
}

unsafe fn convert(image: *mut gp::GpImage, max_side: u32) -> Result<Decoded, Failure> {
    let (mut width, mut height) = (0u32, 0u32);
    gp::GdipGetImageWidth(image, &mut width);
    gp::GdipGetImageHeight(image, &mut height);
    // Decompression bombs: a small file may claim an enormous canvas.
    if width == 0
        || height == 0
        || width > rules::MAX_SIDE
        || height > rules::MAX_SIDE
        || u64::from(width) * u64::from(height) > rules::MAX_PIXELS
    {
        return Err(if width == 0 || height == 0 {
            Failure::Unreadable
        } else {
            Failure::TooLarge
        });
    }
    if let Some(turn) = rotate_flip(orientation(image)) {
        gp::GdipImageRotateFlip(image, turn);
        gp::GdipGetImageWidth(image, &mut width);
        gp::GdipGetImageHeight(image, &mut height);
    }
    let fit = (max_side as f32 / width.max(height) as f32).min(1.0);
    let w = ((width as f32 * fit).round() as u32).max(1);
    let h = ((height as f32 * fit).round() as u32).max(1);
    let mut pixels = vec![0u8; w as usize * h as usize * 4];
    if !draw_into(image, (width, height), &mut pixels, w, h) {
        return Err(Failure::Unreadable);
    }
    Ok(Decoded {
        width: w,
        height: h,
        pixels,
    })
}

/// Draws all of `image` (`size` pixels) into premultiplied BGRA `pixels` of
/// `width` × `height`, filtering when it shrinks.
unsafe fn draw_into(
    image: *mut gp::GpImage,
    size: (u32, u32),
    pixels: &mut [u8],
    width: u32,
    height: u32,
) -> bool {
    let mut target: *mut gp::GpBitmap = null_mut();
    if gp::GdipCreateBitmapFromScan0(
        width as i32,
        height as i32,
        width as i32 * 4,
        PARGB,
        pixels.as_mut_ptr(),
        &mut target,
    ) != gp::Ok
    {
        return false;
    }
    let mut graphics: *mut gp::GpGraphics = null_mut();
    let mut attributes: *mut gp::GpImageAttributes = null_mut();
    let drawn = gp::GdipGetImageGraphicsContext(target.cast(), &mut graphics) == gp::Ok && {
        gp::GdipSetCompositingMode(graphics, gp::CompositingModeSourceCopy);
        gp::GdipSetInterpolationMode(graphics, gp::InterpolationModeHighQualityBicubic);
        gp::GdipSetPixelOffsetMode(graphics, gp::PixelOffsetModeHighQuality);
        // Mirrored edges keep the filter from fading the border.
        if gp::GdipCreateImageAttributes(&mut attributes) == gp::Ok {
            gp::GdipSetImageAttributesWrapMode(attributes, gp::WrapModeTileFlipXY, 0, 0);
        }
        gp::GdipDrawImageRectRectI(
            graphics,
            image,
            0,
            0,
            width as i32,
            height as i32,
            0,
            0,
            size.0 as i32,
            size.1 as i32,
            gp::UnitPixel,
            attributes,
            0,
            null_mut(),
        ) == gp::Ok
    };
    if !attributes.is_null() {
        gp::GdipDisposeImageAttributes(attributes);
    }
    if !graphics.is_null() {
        gp::GdipDeleteGraphics(graphics);
    }
    gp::GdipDisposeImage(target.cast());
    drawn
}

/// A `width` × `height` display copy of `image` as a premultiplied DIB section.
unsafe fn scale(dc: HDC, image: &Decoded, width: i32, height: i32) -> Option<Scaled> {
    if width <= 0 || height <= 0 || width > 16_384 || height > 16_384 {
        return None;
    }
    let mut info: BITMAPINFO = zeroed();
    info.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
    info.bmiHeader.biWidth = width;
    info.bmiHeader.biHeight = -height;
    info.bmiHeader.biPlanes = 1;
    info.bmiHeader.biBitCount = 32;
    info.bmiHeader.biCompression = BI_RGB;
    let mut bits: *mut core::ffi::c_void = null_mut();
    let bitmap = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
    if bitmap.is_null() || bits.is_null() {
        if !bitmap.is_null() {
            DeleteObject(bitmap);
        }
        return None;
    }
    let scaled = Scaled {
        bitmap,
        width,
        height,
    };
    let pixels =
        std::slice::from_raw_parts_mut(bits.cast::<u8>(), width as usize * height as usize * 4);
    let mut source: *mut gp::GpBitmap = null_mut();
    if gp::GdipCreateBitmapFromScan0(
        image.width as i32,
        image.height as i32,
        image.width as i32 * 4,
        PARGB,
        image.pixels.as_ptr().cast_mut(),
        &mut source,
    ) != gp::Ok
    {
        return None;
    }
    let drawn = draw_into(
        source.cast(),
        (image.width, image.height),
        pixels,
        width as u32,
        height as u32,
    );
    gp::GdipDisposeImage(source.cast());
    GdiFlush();
    drawn.then_some(scaled)
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows_sys::core::GUID;

    #[test]
    fn web_lookup_never_starts_io_and_stale_or_timed_out_results_are_ignored() {
        let url = "https://example.com/image.png?raw=1";
        let mut cache = Pictures::default();
        cache.begin();
        for enabled in [false, true] {
            assert!(matches!(
                cache.lookup(url, Path::new(r"C:\docs"), enabled),
                Picture::Load { .. }
            ));
            cache.touch_web(url);
        }
        assert!(cache.worker.is_none() && cache.web_worker.is_none());
        assert_eq!(cache.pending(), 0);
        let (tx, rx) = mpsc::channel();
        cache.web_worker = Some(Worker {
            requests: None,
            urgent: None,
            results: rx,
            stop: Arc::new(AtomicBool::new(false)),
            thread: None,
        });
        let job = Job {
            id: 1,
            key: url.into(),
            cancel: Arc::new(AtomicBool::new(false)),
            deadline: Some(Instant::now() + WEB_DEADLINE),
        };
        cache.entries.insert(
            Rc::from(url),
            Entry::new(State::Pending(job.clone()), cache.pass, true),
        );
        cache.clear();
        assert!(job.cancel.load(Ordering::SeqCst));
        let next = Job {
            id: 2,
            cancel: Arc::new(AtomicBool::new(false)),
            ..job.clone()
        };
        cache.entries.insert(
            Rc::from(url),
            Entry::new(State::Pending(next.clone()), cache.pass, true),
        );
        tx.send((
            job,
            Ok(Decoded {
                width: 1,
                height: 1,
                pixels: vec![255; 4],
            }),
        ))
        .ok()
        .unwrap();
        assert_eq!(cache.receive(), Arrived::default());
        assert_eq!(cache.pending(), 1);
        assert_eq!(cache.bytes(), 0);
        if let State::Pending(job) = &mut cache.entries.get_mut(url).unwrap().state {
            job.deadline = Some(Instant::now());
        }
        assert!(cache.receive().layout);
        assert!(next.cancel.load(Ordering::SeqCst));
        assert_eq!(cache.pending(), 0);
        tx.send((
            next,
            Ok(Decoded {
                width: 1,
                height: 1,
                pixels: vec![255; 4],
            }),
        ))
        .ok()
        .unwrap();
        assert_eq!(cache.receive(), Arrived::default());
        assert_eq!(cache.bytes(), 0);
        assert!(matches!(
            cache.lookup(url, Path::new(""), false),
            Picture::Load { .. }
        ));
    }

    const MIB: usize = 1024 * 1024;

    /// A 4 MiB decoded image (1024 x 1024) in the cache.
    fn ready(cache: &mut Pictures, key: &str, remote: bool, used: u64, shown: u64, order: u64) {
        let image = Decoded {
            width: 1024,
            height: 1024,
            pixels: vec![0; 4 * MIB],
        };
        cache.bytes += image.pixels.len();
        let mut entry = Entry::new(State::Ready(Arc::new(image)), used, remote);
        entry.dims = Some((1024, 1024));
        entry.shown = shown;
        entry.order = order;
        cache.entries.insert(Rc::from(key), entry);
    }
    fn is_ready(cache: &Pictures, key: &str) -> bool {
        matches!(
            cache.entries.get(key).map(|e| &e.state),
            Some(State::Ready(_))
        )
    }
    fn is_dropped(cache: &Pictures, key: &str) -> bool {
        matches!(
            cache.entries.get(key).map(|e| &e.state),
            Some(State::Dropped)
        )
    }

    #[test]
    fn images_off_screen_give_up_pixels_over_budget_but_keep_their_size() {
        let mut cache = Pictures::default();
        cache.paint = 5;
        // Twelve 4 MiB images (48 MiB): three drawn by the latest paint, nine not.
        for n in 0..12u64 {
            let shown = if n < 3 { 5 } else { n };
            ready(&mut cache, &format!("c:\\p{n}.png"), false, 1, shown, n);
        }
        cache.trim();
        assert!(cache.resident() <= RESIDENT_BYTES);
        assert_eq!(cache.bytes, cache.resident());
        for n in 0..3 {
            assert!(is_ready(&cache, &format!("c:\\p{n}.png")), "on screen: {n}");
        }
        // The least recently drawn went; its size is still known to the layout.
        assert!(is_dropped(&cache, "c:\\p3.png"));
        assert!(matches!(
            cache.cached("c:\\p3.png"),
            Some(Picture::Ready {
                width: 1024,
                height: 1024,
                ..
            })
        ));
        assert_eq!(cache.size("c:\\p3.png"), Some((1024, 1024)));
        // The most recently drawn of those off screen stayed.
        assert!(is_ready(&cache, "c:\\p11.png"));
    }

    #[test]
    fn images_on_screen_are_never_given_up_and_a_hard_cap_refuses_more() {
        let mut cache = Pictures::default();
        cache.paint = 3;
        for n in 0..10 {
            ready(&mut cache, &format!("c:\\s{n}.png"), false, 1, 3, n);
        }
        // 40 MiB on screen is over the budget and stays whole.
        cache.trim();
        assert_eq!(cache.bytes, 40 * MIB);
        assert!((0..10).all(|n| is_ready(&cache, &format!("c:\\s{n}.png"))));
        assert!(cache.make_room(4 * MIB));
        // At the hard cap nothing can be freed for one more.
        for n in 10..40 {
            ready(&mut cache, &format!("c:\\s{n}.png"), false, 1, 3, n);
        }
        assert_eq!(cache.bytes, CACHE_BYTES);
        assert!(!cache.make_room(4 * MIB));
    }

    #[test]
    fn before_any_paint_the_start_of_the_page_stays() {
        let mut cache = Pictures::default();
        // Ten images arrived in order, none drawn yet: the latest arrivals go first.
        for n in 0..10u64 {
            ready(&mut cache, &format!("c:\\a{n}.png"), false, 1, 0, n);
        }
        cache.trim();
        // As many as the budget holds, from the start of the page.
        let fit = RESIDENT_BYTES / (4 * MIB);
        assert!((1..10).contains(&fit));
        assert!((0..fit).all(|n| is_ready(&cache, &format!("c:\\a{n}.png"))));
        assert!((fit..10).all(|n| is_dropped(&cache, &format!("c:\\a{n}.png"))));
    }

    #[test]
    fn web_images_are_forgotten_never_read_again_and_the_page_keeps_its_own() {
        let mut cache = Pictures::default();
        cache.pass = 2;
        cache.paint = 1;
        // Nine 4 MiB web images (36 MiB): one of an earlier page, eight of this one.
        ready(&mut cache, "https://example.com/old.png", true, 1, 0, 0);
        for n in 1..9 {
            ready(
                &mut cache,
                &format!("https://example.com/{n}.png"),
                true,
                2,
                0,
                n,
            );
        }
        cache.trim();
        // The earlier page's one is forgotten (a click loads it again); this page's
        // stay, and none of them is ever "dropped" to be read again by itself.
        assert!(!cache.entries.contains_key("https://example.com/old.png"));
        assert!((1..9).all(|n| is_ready(&cache, &format!("https://example.com/{n}.png"))));
        assert!(
            cache
                .entries
                .values()
                .all(|e| !matches!(e.state, State::Dropped))
        );
    }

    #[test]
    fn pixels_read_again_only_repaint_but_a_new_size_lays_out() {
        let mut cache = Pictures::default();
        cache.pass = 1;
        let (tx, rx) = mpsc::channel();
        cache.worker = Some(Worker {
            requests: None,
            urgent: None,
            results: rx,
            stop: Arc::new(AtomicBool::new(false)),
            thread: None,
        });
        let job = |id: u64, key: &str| Job {
            id,
            key: key.into(),
            cancel: Arc::new(AtomicBool::new(false)),
            deadline: None,
        };
        let pixels = |side: u32| Decoded {
            width: side,
            height: side,
            pixels: vec![0; (side * side * 4) as usize],
        };
        for (key, dims) in [("c:\\known.png", Some((2, 2))), ("c:\\new.png", None)] {
            let mut entry = Entry::new(State::Pending(job(7, key)), 1, false);
            entry.dims = dims;
            cache.entries.insert(Rc::from(key), entry);
        }
        tx.send((job(7, "c:\\known.png"), Ok(pixels(2))))
            .ok()
            .unwrap();
        assert_eq!(
            cache.receive(),
            Arrived {
                layout: false,
                repaint: true
            }
        );
        // First time its size is known, or a changed file: the layout must follow.
        tx.send((job(7, "c:\\new.png"), Ok(pixels(2))))
            .ok()
            .unwrap();
        assert!(cache.receive().layout);
        let mut entry = Entry::new(State::Pending(job(8, "c:\\known.png")), 1, false);
        entry.dims = Some((2, 2));
        cache.entries.insert(Rc::from("c:\\known.png"), entry);
        tx.send((job(8, "c:\\known.png"), Ok(pixels(3))))
            .ok()
            .unwrap();
        assert!(cache.receive().layout);
        assert_eq!(cache.size("c:\\known.png"), Some((3, 3)));
    }

    #[test]
    fn a_given_up_local_image_is_read_again_and_keeps_its_size_meanwhile() {
        let key = r"C:\feathermd-no-such-folder\gone.png";
        let mut cache = Pictures::default();
        cache.pass = 1;
        let mut entry = Entry::new(State::Dropped, 1, false);
        entry.dims = Some((640, 480));
        cache.entries.insert(Rc::from(key), entry);
        cache.reload(key);
        assert!(matches!(
            cache.entries.get(key).map(|e| &e.state),
            Some(State::Pending(_))
        ));
        // While it is read, the layout still gets its old size.
        assert!(matches!(
            cache.cached(key),
            Some(Picture::Ready {
                width: 640,
                height: 480,
                ..
            })
        ));
        // The file is not there: the outcome is a failure the page then shows.
        let start = Instant::now();
        let mut layout = false;
        while cache.pending() > 0 && start.elapsed() < Duration::from_secs(10) {
            layout |= cache.receive().layout;
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(layout);
        assert!(matches!(
            cache.entries.get(key).map(|e| &e.state),
            Some(State::Failed(Failure::Missing))
        ));
    }

    #[test]
    fn a_read_again_that_scrolled_out_of_view_is_called_off() {
        let mut cache = Pictures::default();
        cache.paint = 4;
        let job = |id: u64, key: &str| Job {
            id,
            key: key.into(),
            cancel: Arc::new(AtomicBool::new(false)),
            deadline: None,
        };
        let (off, on, first) = (
            job(1, r"c:\off.png"),
            job(2, r"c:\on.png"),
            job(3, r"c:\first.png"),
        );
        // A re-read of an image drawn by an earlier paint, one drawn by the latest,
        // and a first read (its size is not known yet).
        for (job, dims, shown) in [
            (&off, Some((10, 10)), 3),
            (&on, Some((10, 10)), 4),
            (&first, None, 0),
        ] {
            let mut entry = Entry::new(State::Pending(job.clone()), 1, false);
            entry.dims = dims;
            entry.shown = shown;
            cache.entries.insert(Rc::from(job.key.as_str()), entry);
        }
        cache.trim();
        assert!(off.cancel.load(Ordering::SeqCst) && is_dropped(&cache, r"c:\off.png"));
        for (job, key) in [(&on, r"c:\on.png"), (&first, r"c:\first.png")] {
            assert!(!job.cancel.load(Ordering::SeqCst), "{key}");
            assert!(matches!(
                cache.entries.get(key).map(|e| &e.state),
                Some(State::Pending(_))
            ));
        }
    }

    // GDI+ built-in encoders.
    const PNG: GUID = GUID {
        data1: 0x557c_f406,
        data2: 0x1a04,
        data3: 0x11d3,
        data4: [0x9a, 0x73, 0x00, 0x00, 0xf8, 0x1e, 0xf3, 0x2e],
    };
    const JPEG: GUID = GUID {
        data1: 0x557c_f401,
        data2: 0x1a04,
        data3: 0x11d3,
        data4: [0x9a, 0x73, 0x00, 0x00, 0xf8, 0x1e, 0xf3, 0x2e],
    };

    /// A file in a scratch folder of its own for each test (tests run in parallel).
    fn scratch(test: &str, name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("feathermd-pictures-{}-{test}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        dir.join(name)
    }

    /// Encodes premultiplied BGRA `pixels` with a GDI+ encoder and returns the file.
    unsafe fn encode(pixels: &[u8], width: i32, height: i32, encoder: &GUID) -> Vec<u8> {
        let mut bitmap: *mut gp::GpBitmap = null_mut();
        assert_eq!(
            gp::GdipCreateBitmapFromScan0(
                width,
                height,
                width * 4,
                PARGB,
                pixels.as_ptr(),
                &mut bitmap
            ),
            gp::Ok
        );
        let name = if encoder.data1 == PNG.data1 {
            "encoded.png"
        } else {
            "encoded.jpg"
        };
        let path = scratch("decode", name);
        let status = gp::GdipSaveImageToFile(
            bitmap.cast(),
            w(&path.to_string_lossy()).as_ptr(),
            encoder,
            null(),
        );
        gp::GdipDisposeImage(bitmap.cast());
        assert_eq!(status, gp::Ok);
        std::fs::read(&path).unwrap()
    }

    /// `jpeg` with an EXIF block saying "rotate 90° clockwise to view" (orientation 6).
    fn with_orientation_6(jpeg: &[u8]) -> Vec<u8> {
        let mut app1 = vec![0xff, 0xe1, 0x00, 0x22];
        app1.extend_from_slice(b"Exif\0\0II*\0\x08\0\0\0");
        // One IFD0 entry: tag 0x0112, SHORT, count 1, value 6; no next IFD.
        app1.extend_from_slice(&[1, 0, 0x12, 0x01, 3, 0, 1, 0, 0, 0, 6, 0, 0, 0, 0, 0, 0, 0]);
        assert_eq!(app1.len(), 0x22 + 2);
        let mut out = jpeg[..2].to_vec();
        out.extend_from_slice(&app1);
        out.extend_from_slice(&jpeg[2..]);
        out
    }

    fn pixel(image: &Decoded, x: u32, y: u32) -> [u8; 4] {
        let i = ((y * image.width + x) * 4) as usize;
        image.pixels[i..i + 4].try_into().unwrap()
    }

    #[test]
    fn decodes_premultiplied_applies_exif_orientation_and_refuses_bad_input() {
        unsafe {
            let _gdi = smooth::Session::start().unwrap();
            // 4x2 PNG: opaque red, half-transparent blue, transparent; premultiplied BGRA in.
            let mut source = Vec::new();
            for _ in 0..2 {
                source.extend_from_slice(&[0, 0, 255, 255, 128, 0, 0, 128]);
                source.extend_from_slice(&[0, 0, 0, 0, 0, 0, 255, 255]);
            }
            let png = encode(&source, 4, 2, &PNG);
            assert!(rules::raster(&png));
            let image = decode(&png, KEEP_SIDE).unwrap();
            assert_eq!((image.width, image.height), (4, 2));
            assert_eq!(pixel(&image, 0, 0), [0, 0, 255, 255]);
            let half = pixel(&image, 1, 0);
            assert!(
                half[3].abs_diff(128) <= 1 && half[0].abs_diff(128) <= 2,
                "{half:?}"
            );
            assert_eq!(pixel(&image, 2, 1)[3], 0);

            // 40x20 JPEG, green left half, white right half, EXIF orientation 6:
            // shown 20x40 with the green half on top.
            let mut stored = Vec::new();
            for _ in 0..20 {
                for x in 0..40 {
                    stored.extend_from_slice(if x < 20 {
                        &[40, 160, 20, 255]
                    } else {
                        &[255, 255, 255, 255]
                    });
                }
            }
            let jpeg = with_orientation_6(&encode(&stored, 40, 20, &JPEG));
            let image = decode(&jpeg, KEEP_SIDE).unwrap();
            assert_eq!((image.width, image.height), (20, 40));
            let [b, g, r, _] = pixel(&image, 10, 5);
            assert!(
                g > 120 && r < 90 && b < 90,
                "top should be green: {r},{g},{b}"
            );
            let [b, g, r, _] = pixel(&image, 10, 35);
            assert!(
                r > 220 && g > 220 && b > 220,
                "bottom should be white: {r},{g},{b}"
            );

            // Large images shrink to the kept side; giant canvases are refused.
            let wide = vec![255u8; 3000 * 4 * 6];
            let image = decode(&encode(&wide, 3000, 6, &PNG), KEEP_SIDE).unwrap();
            assert_eq!((image.width, image.height), (2048, 4));
            let line = vec![255u8; 16_385 * 4];
            assert_eq!(
                decode(&encode(&line, 16_385, 1, &PNG), KEEP_SIDE).err(),
                Some(Failure::TooLarge)
            );
            // Not raster data, whatever the file is called: never handed to a decoder.
            for bytes in [
                &b"this is not a png"[..],
                b"<svg xmlns=\"http://www.w3.org/2000/svg\"/>",
                b"\xd7\xcd\xc6\x9a\0\0placeable metafile",
                b"\x01\0\0\0 enhanced metafile",
                b"",
            ] {
                assert_eq!(decode(bytes, KEEP_SIDE).err(), Some(Failure::Unreadable));
            }
            // A PNG signature on a truncated file fails cleanly.
            assert_eq!(
                decode(&png[..20], KEEP_SIDE).err(),
                Some(Failure::Unreadable)
            );
            let _ = std::fs::remove_dir_all(scratch("decode", "x").parent().unwrap());
        }
    }

    #[test]
    fn reads_only_plain_local_files_within_the_limit() {
        unsafe {
            let file = scratch("paths", "plain.png");
            std::fs::write(&file, vec![7u8; 1000]).unwrap();
            assert_eq!(check(&file), Ok(()));
            assert_eq!(read(&file, 1000).map(|b| b.len()), Ok(1000));
            assert_eq!(read(&file, 999).err(), Some(Failure::TooLarge));
            assert_eq!(
                check(&scratch("paths", "absent.png")),
                Err(Failure::Missing)
            );
            assert_eq!(check(file.parent().unwrap()), Err(Failure::Missing));
            // A junction could point anywhere, including a share: refused, as is
            // everything behind it.
            let target = scratch("paths", "target");
            std::fs::create_dir_all(&target).unwrap();
            std::fs::write(target.join("a.png"), [1u8]).unwrap();
            let link = scratch("paths", "link");
            let _ = std::fs::remove_dir(&link);
            let made = std::process::Command::new("cmd")
                .args(["/c", "mklink", "/J"])
                .arg(&link)
                .arg(&target)
                .output()
                .is_ok_and(|o| o.status.success());
            if made {
                assert_eq!(check(&link.join("a.png")), Err(Failure::Refused));
                assert_eq!(check(&target.join("a.png")), Ok(()));
                std::fs::remove_dir(&link).unwrap();
            }
            // Relative command-line paths and \\?\ prefixes still give a drive folder.
            assert_eq!(
                folder(Path::new(r"\\?\C:\docs\a.md")),
                Some(PathBuf::from(r"C:\docs"))
            );
            assert_eq!(folder(Path::new(r"\\server\share\a.md")), None);
            assert!(folder(Path::new("relative.md")).is_some_and(|f| f.is_absolute()));
            let _ = std::fs::remove_dir_all(file.parent().unwrap());
        }
    }
}
