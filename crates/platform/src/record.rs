//! A film of a part of the screen: H.264 with sound in an MP4, or a GIF. It is made by a process of its own that ends
//! with the film: what Windows and the graphics driver load for it, some 25 MB, would otherwise stay for good.
use crate::grab::{self, Sheet};
use crate::image::Pixels;
use crate::util::thread;
use crate::Post;
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::Media::Audio::*;
use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::System::Com::StructuredStorage::{PropVariantClear, PROPVARIANT};
use windows::Win32::System::Com::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Shell::{FOLDERID_Videos, SHGetKnownFolderPath, KF_FLAG_CREATE};
use windows::Win32::UI::WindowsAndMessaging::*;

#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    /// The box is drawn and it runs.
    Began,
    /// Where it is, how large, and a picture of it.
    Done(PathBuf, u32, u32, Option<Pixels>),
    /// Thought better of before it began.
    Dropped,
    Failed(String),
}
#[derive(Clone, Debug)]
pub struct Wish {
    pub gif: bool,
    /// What the computer plays, in a film. A GIF has no sound.
    pub sound: bool,
    /// What the file is called, without the end.
    pub name: String,
}

static ON: AtomicBool = AtomicBool::new(false);
/// The line to the process that records. It stops when this is closed, so also when we are gone.
static LINE: Mutex<Option<ChildStdin>> = Mutex::new(None);
/// In that process: time to stop.
static STOP: AtomicBool = AtomicBool::new(false);
/// The option of this program that makes it one.
pub const CHILD: &str = "--record";

const FILM: u32 = 30;
const GIF: u32 = 12;
/// A longer GIF is of no use to anybody: they grow quickly.
const GIF_LONGEST: Duration = Duration::from_secs(60);
const GIF_WIDEST: u32 = 800;
/// Encoders refuse what is smaller.
const SMALLEST: i32 = 64;
const RATE: u32 = 48_000;

pub fn stop() {
    drop(LINE.lock().unwrap_or_else(|e| e.into_inner()).take());
}
/// Stop, and wait until the file is whole, but not for longer than that.
pub fn finish(time: Duration) {
    stop();
    let since = Instant::now();
    while ON.load(SeqCst) && since.elapsed() < time {
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// Lets the user draw a box, or click for a whole screen, and records what happens in it until `stop`.
pub fn start(wait: Duration, wish: Wish, post: Post<Event>) {
    if ON.load(SeqCst) || !grab::begin() {
        return;
    }
    ON.store(true, SeqCst);
    thread("record", move || {
        std::thread::sleep(wait);
        let end = lead(&wish, &post);
        ON.store(false, SeqCst);
        post(end.unwrap_or_else(|e| Event::Failed(e.to_string())));
    });
}
/// Start the other process and pass on what it says.
fn lead(wish: &Wish, post: &Post<Event>) -> std::io::Result<Event> {
    let mut drawing = Some(Drawing);
    let kind = if wish.gif { "gif" } else { "mp4" };
    let sound = if wish.sound { "sound" } else { "mute" };
    let mut child = Command::new(std::env::current_exe()?).args([CHILD, kind, sound, &wish.name]).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn()?;
    // The box is drawn on a window of its own, and Esc should reach it.
    let _ = unsafe { AllowSetForegroundWindow(child.id()) };
    *LINE.lock().unwrap_or_else(|e| e.into_inner()) = child.stdin.take();
    let mut from = BufReader::new(child.stdout.take().ok_or(std::io::ErrorKind::BrokenPipe)?);
    let end = loop {
        match hear(&mut from) {
            Ok(Event::Began) => {
                drawing = None;
                post(Event::Began);
            }
            end => break end,
        }
    };
    drop(drawing);
    stop();
    let _ = child.wait();
    end
}
/// Nobody else may draw a box as long as this one is drawn.
struct Drawing;
impl Drop for Drawing {
    fn drop(&mut self) {
        grab::end();
    }
}

// What the two say to each other: a line for each event, and the bytes of the picture after the last one.

fn tell(to: &mut impl Write, e: &Event) -> std::io::Result<()> {
    match e {
        Event::Began => writeln!(to, "began")?,
        Event::Dropped => writeln!(to, "dropped")?,
        Event::Failed(e) => writeln!(to, "failed\t{}", e.replace(['\r', '\n'], " "))?,
        Event::Done(p, w, h, small) => {
            let (sw, sh, bytes) = small.as_ref().map_or((0, 0, &[][..]), |p| (p.w, p.h, &p.bgra[..]));
            writeln!(to, "done\t{w}\t{h}\t{sw}\t{sh}\t{}\t{}", bytes.len(), p.to_string_lossy())?;
            to.write_all(bytes)?;
        }
    }
    to.flush()
}
fn hear(from: &mut impl BufRead) -> std::io::Result<Event> {
    let mut line = String::new();
    from.read_line(&mut line)?;
    let line = line.trim_end_matches(['\r', '\n']);
    let (what, rest) = line.split_once('\t').unwrap_or((line, ""));
    let bad = || std::io::Error::other("It ended too early.");
    Ok(match what {
        "began" => Event::Began,
        "dropped" => Event::Dropped,
        "failed" => Event::Failed(rest.into()),
        "done" => {
            let mut parts = rest.splitn(6, '\t');
            let mut number = || parts.next().and_then(|n| n.parse::<u32>().ok()).ok_or_else(bad);
            let [w, h, sw, sh, long] = [number()?, number()?, number()?, number()?, number()?];
            let path = PathBuf::from(parts.next().ok_or_else(bad)?);
            let mut bgra = Vec::new();
            from.take(long as u64).read_to_end(&mut bgra)?;
            let whole = long > 0 && bgra.len() == long as usize;
            Event::Done(path, w, h, whole.then_some(Pixels { w: sw, h: sh, bgra }))
        }
        _ => return Err(bad()),
    })
}

/// The other process: lets the user draw the box and records until its line is closed.
pub fn child(args: &[String]) {
    let is = |i: usize, what: &str| args.get(i).is_some_and(|a| a == what);
    let wish = Wish { gif: is(0, "gif"), sound: is(1, "sound"), name: args.get(2).cloned().unwrap_or_else(|| "Recording".into()) };
    static FILMING: AtomicBool = AtomicBool::new(false);
    thread("line", || {
        let _ = std::io::stdin().read_to_end(&mut Vec::new());
        STOP.store(true, SeqCst);
        // There is nothing to save before the box is drawn.
        if !FILMING.load(SeqCst) {
            std::process::exit(0);
        }
    });
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
    let say = |e: Event| {
        let _ = tell(&mut std::io::stdout().lock(), &e);
    };
    say(match grab::choose("Record the screen", true) {
        Ok(Some((r, _))) => {
            FILMING.store(true, SeqCst);
            let r = fitting(r);
            match run(r, &wish, &|e| say(e)) {
                Ok(p) => {
                    let small = crate::apps::preview(&p.to_string_lossy(), 720);
                    Event::Done(p, (r.right - r.left) as u32, (r.bottom - r.top) as u32, small)
                }
                Err(e) => Event::Failed(e.message()),
            }
        }
        Ok(None) => Event::Dropped,
        Err(e) => Event::Failed(e.message()),
    });
}

/// Encoders want even numbers, and not too small ones.
fn fitting(r: RECT) -> RECT {
    let even = |n: i32| n.max(SMALLEST) & !1;
    RECT { right: r.left + even(r.right - r.left), bottom: r.top + even(r.bottom - r.top), ..r }
}
/// A name that is not taken yet.
fn place(dir: &Path, name: &str, end: &str) -> PathBuf {
    (1..).map(|n| dir.join(if n == 1 { format!("{name}.{end}") } else { format!("{name} ({n}).{end}") })).find(|p| !p.exists()).unwrap_or_default()
}

fn run(r: RECT, wish: &Wish, post: &dyn Fn(Event)) -> Result<PathBuf> {
    let dir = PathBuf::from(unsafe { SHGetKnownFolderPath(&FOLDERID_Videos, KF_FLAG_CREATE, None) }.map(crate::util::take)?).join("Recordings");
    std::fs::create_dir_all(&dir).map_err(|e| Error::new(E_FAIL, e.to_string()))?;
    let path = place(&dir, &wish.name, if wish.gif { "gif" } else { "mp4" });
    let made = film(r, wish, &path, || post(Event::Began));
    if made.is_err() {
        // Half a file helps nobody.
        let _ = std::fs::remove_file(&path);
    }
    made.map(|()| path)
}

fn film(r: RECT, wish: &Wish, path: &Path, began: impl FnOnce()) -> Result<()> {
    let (w, h) = (r.right - r.left, r.bottom - r.top);
    let (mut sheet, screen) = unsafe {
        let dc = GetDC(None);
        match Sheet::new(dc, w, h) {
            Ok(s) => (s, Screen(dc)),
            Err(e) => {
                ReleaseDC(None, dc);
                return Err(e);
            }
        }
    };
    let mut out = if wish.gif { Out::Gif(Gif::new(path)?) } else { Out::Film(Box::new(Film::new(path, w as u32, h as u32, wish.sound)?)) };
    let _frame = Frame::new(r);
    began();
    let every = Duration::from_secs(1) / if wish.gif { GIF } else { FILM };
    let since = Instant::now();
    let mut next = since;
    while !STOP.load(SeqCst) && !(wish.gif && since.elapsed() > GIF_LONGEST) {
        unsafe {
            BitBlt(sheet.dc, 0, 0, w, h, Some(screen.0), r.left, r.top, SRCCOPY)?;
            pointer(sheet.dc, r);
            let _ = GdiFlush();
            // The frame around it is a window and wants to be answered.
            let mut m = MSG::default();
            while PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() {
                DispatchMessageW(&m);
            }
        }
        let at = since.elapsed();
        match &mut out {
            Out::Film(f) => f.add(sheet.bytes(), at)?,
            Out::Gif(g) => g.add(sheet.bytes(), w as u32, h as u32, at)?,
        }
        next += every;
        match next.checked_duration_since(Instant::now()) {
            Some(d) => std::thread::sleep(d),
            // Too slow for this many: leave some out, and do not try to catch up.
            None => next = Instant::now(),
        }
    }
    match out {
        Out::Film(f) => f.end(since.elapsed()),
        Out::Gif(g) => g.end(since.elapsed()),
    }
}

struct Screen(HDC);
impl Drop for Screen {
    fn drop(&mut self) {
        unsafe { ReleaseDC(None, self.0) };
    }
}

/// The pointer is not part of the picture of the screen.
unsafe fn pointer(dc: HDC, r: RECT) {
    unsafe {
        let mut c = CURSORINFO { cbSize: size_of::<CURSORINFO>() as u32, ..Default::default() };
        if GetCursorInfo(&mut c).is_err() || c.flags != CURSOR_SHOWING {
            return;
        }
        let mut i = ICONINFO::default();
        if GetIconInfo(c.hCursor.into(), &mut i).is_err() {
            return;
        }
        let _ = DrawIconEx(dc, c.ptScreenPos.x - r.left - i.xHotspot as i32, c.ptScreenPos.y - r.top - i.yHotspot as i32, c.hCursor.into(), 0, 0, 0, None, DI_NORMAL);
        for b in [i.hbmColor, i.hbmMask] {
            if !b.is_invalid() {
                let _ = DeleteObject(b.into());
            }
        }
    }
}

/// A line around what is recorded. It is not in the film itself.
struct Frame(HWND);
impl Frame {
    fn new(r: RECT) -> Option<Frame> {
        const LINE: i32 = 3;
        unsafe extern "system" fn proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
            unsafe { DefWindowProcW(h, m, w, l) }
        }
        unsafe {
            let me: HINSTANCE = GetModuleHandleW(None).ok()?.into();
            let class = w!("BarDeckRecording");
            // Registering it again fails, and that is fine. The brush stays with the class.
            RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(proc), hInstance: me, hbrBackground: CreateSolidBrush(COLORREF(0x005e_50f0)), lpszClassName: class, ..Default::default() });
            let (w, h) = (r.right - r.left + 2 * LINE, r.bottom - r.top + 2 * LINE);
            let style = WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT | WS_EX_LAYERED;
            let win = CreateWindowExW(style, class, None, WS_POPUP, r.left - LINE, r.top - LINE, w, h, None, None, Some(me), None).ok()?;
            let ring = CreateRectRgn(0, 0, w, h);
            let hole = CreateRectRgn(LINE, LINE, w - LINE, h - LINE);
            CombineRgn(Some(ring), Some(ring), Some(hole), RGN_DIFF);
            let _ = DeleteObject(hole.into());
            // The window owns it from now on.
            SetWindowRgn(win, Some(ring), false);
            let _ = SetLayeredWindowAttributes(win, COLORREF(0), 255, LWA_ALPHA);
            let _ = SetWindowDisplayAffinity(win, WDA_EXCLUDEFROMCAPTURE);
            let _ = ShowWindow(win, SW_SHOWNOACTIVATE);
            Some(Frame(win))
        }
    }
}
impl Drop for Frame {
    fn drop(&mut self) {
        unsafe {
            let _ = DestroyWindow(self.0);
        }
    }
}

enum Out {
    Film(Box<Film>),
    Gif(Gif),
}

// The film.

struct Film {
    writer: IMFSinkWriter,
    video: u32,
    /// When the last picture was, in units of 100 ns.
    last: i64,
    sound: Option<(u32, Sound)>,
    _media: Media,
}
/// Media Foundation, as long as it is needed.
struct Media;
impl Drop for Media {
    fn drop(&mut self) {
        unsafe {
            let _ = MFShutdown();
        }
    }
}
fn pair(a: u32, b: u32) -> u64 {
    (a as u64) << 32 | b as u64
}
fn ticks(d: Duration) -> i64 {
    (d.as_nanos() / 100) as i64
}
/// Bits a second for this many pixels: enough for text to stay sharp.
fn bitrate(w: u32, h: u32) -> u32 {
    (w as u64 * h as u64 * FILM as u64 * 14 / 100).clamp(2_000_000, 24_000_000) as u32
}
unsafe fn sample(data: &[u8], at: i64, long: i64) -> Result<IMFSample> {
    unsafe {
        let b = MFCreateMemoryBuffer(data.len() as u32)?;
        let mut p = std::ptr::null_mut();
        b.Lock(&mut p, None, None)?;
        std::ptr::copy_nonoverlapping(data.as_ptr(), p, data.len());
        b.Unlock()?;
        b.SetCurrentLength(data.len() as u32)?;
        let s = MFCreateSample()?;
        s.AddBuffer(&b)?;
        s.SetSampleTime(at)?;
        s.SetSampleDuration(long)?;
        Ok(s)
    }
}
impl Film {
    fn new(path: &Path, w: u32, h: u32, sound: bool) -> Result<Film> {
        unsafe {
            MFStartup(MF_VERSION, MFSTARTUP_FULL)?;
            let media = Media;
            let mut set = None;
            MFCreateAttributes(&mut set, 1)?;
            let set = set.ok_or(E_FAIL)?;
            set.SetUINT32(&MF_READWRITE_ENABLE_HARDWARE_TRANSFORMS, 1)?;
            let writer = MFCreateSinkWriterFromURL(&HSTRING::from(path.as_os_str()), None, &set)?;
            let kind = |sub: &GUID| -> Result<IMFMediaType> {
                let t = MFCreateMediaType()?;
                t.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
                t.SetGUID(&MF_MT_SUBTYPE, sub)?;
                t.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)?;
                t.SetUINT64(&MF_MT_FRAME_SIZE, pair(w, h))?;
                t.SetUINT64(&MF_MT_FRAME_RATE, pair(FILM, 1))?;
                t.SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, pair(1, 1))?;
                Ok(t)
            };
            let to = kind(&MFVideoFormat_H264)?;
            to.SetUINT32(&MF_MT_AVG_BITRATE, bitrate(w, h))?;
            to.SetUINT32(&MF_MT_MPEG2_PROFILE, eAVEncH264VProfile_High.0 as u32)?;
            // Without these every player guesses, and some guess the colours wrong.
            to.SetUINT32(&MF_MT_YUV_MATRIX, MFVideoTransferMatrix_BT709.0 as u32)?;
            to.SetUINT32(&MF_MT_VIDEO_PRIMARIES, MFVideoPrimaries_BT709.0 as u32)?;
            to.SetUINT32(&MF_MT_TRANSFER_FUNCTION, MFVideoTransFunc_709.0 as u32)?;
            to.SetUINT32(&MF_MT_VIDEO_NOMINAL_RANGE, MFNominalRange_16_235.0 as u32)?;
            let video = writer.AddStream(&to)?;
            let from = kind(&MFVideoFormat_RGB32)?;
            // From top to bottom.
            from.SetUINT32(&MF_MT_DEFAULT_STRIDE, w * 4)?;
            writer.SetInputMediaType(video, &from, None)?;
            // Without a loudspeaker there is a film all the same.
            let sound = if sound { Sound::new().ok().and_then(|s| Some((Sound::join(&writer).ok()?, s))) } else { None };
            writer.BeginWriting()?;
            Ok(Film { writer, video, last: -1, sound, _media: media })
        }
    }
    fn add(&mut self, bgra: &[u8], at: Duration) -> Result<()> {
        let t = ticks(at).max(self.last + 1);
        self.last = t;
        unsafe { self.writer.WriteSample(self.video, &sample(bgra, t, 10_000_000 / FILM as i64)?)? };
        self.listen(at)
    }
    fn listen(&mut self, at: Duration) -> Result<()> {
        let Some((stream, s)) = &mut self.sound else { return Ok(()) };
        for (from, data) in s.take(at) {
            let long = data.len() as i64 / 4 * 10_000_000 / RATE as i64;
            unsafe { self.writer.WriteSample(*stream, &sample(&data, from as i64 * 10_000_000 / RATE as i64, long)?)? };
        }
        Ok(())
    }
    fn end(mut self, at: Duration) -> Result<()> {
        self.listen(at)?;
        unsafe { self.writer.Finalize() }
    }
}

/// What the computer plays, two channels of 16 bits.
struct Sound {
    client: IAudioClient,
    capture: IAudioCaptureClient,
    /// How many moments (one for both channels) there are so far.
    told: u64,
}
impl Sound {
    fn format() -> WAVEFORMATEX {
        WAVEFORMATEX { wFormatTag: WAVE_FORMAT_PCM as u16, nChannels: 2, nSamplesPerSec: RATE, nAvgBytesPerSec: RATE * 4, nBlockAlign: 4, wBitsPerSample: 16, cbSize: 0 }
    }
    fn new() -> Result<Sound> {
        unsafe {
            let all: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
            let client: IAudioClient = all.GetDefaultAudioEndpoint(eRender, eMultimedia)?.Activate(CLSCTX_ALL, None)?;
            let how = AUDCLNT_STREAMFLAGS_LOOPBACK | AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY;
            client.Initialize(AUDCLNT_SHAREMODE_SHARED, how, 10_000_000, 0, &Sound::format(), None)?;
            let capture = client.GetService()?;
            client.Start()?;
            Ok(Sound { client, capture, told: 0 })
        }
    }
    fn join(writer: &IMFSinkWriter) -> Result<u32> {
        unsafe {
            let kind = |sub: &GUID, second: u32| -> Result<IMFMediaType> {
                let t = MFCreateMediaType()?;
                t.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio)?;
                t.SetGUID(&MF_MT_SUBTYPE, sub)?;
                t.SetUINT32(&MF_MT_AUDIO_BITS_PER_SAMPLE, 16)?;
                t.SetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND, RATE)?;
                t.SetUINT32(&MF_MT_AUDIO_NUM_CHANNELS, 2)?;
                t.SetUINT32(&MF_MT_AUDIO_AVG_BYTES_PER_SECOND, second)?;
                Ok(t)
            };
            let stream = writer.AddStream(&kind(&MFAudioFormat_AAC, 24_000)?)?;
            let from = kind(&MFAudioFormat_PCM, RATE * 4)?;
            from.SetUINT32(&MF_MT_AUDIO_BLOCK_ALIGNMENT, 4)?;
            writer.SetInputMediaType(stream, &from, None)?;
            Ok(stream)
        }
    }
    /// What came since the last time, and from which moment it is.
    fn take(&mut self, at: Duration) -> Vec<(u64, Vec<u8>)> {
        let mut heard: Vec<u8> = vec![];
        unsafe {
            // When the loudspeaker is unplugged the rest of the film is silent.
            while self.capture.GetNextPacketSize().is_ok_and(|n| n > 0) {
                let (mut p, mut n, mut flags) = (std::ptr::null_mut(), 0u32, 0u32);
                if self.capture.GetBuffer(&mut p, &mut n, &mut flags, None, None).is_err() {
                    break;
                }
                let bytes = n as usize * 4;
                if flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 != 0 || p.is_null() {
                    heard.resize(heard.len() + bytes, 0);
                } else {
                    heard.extend_from_slice(std::slice::from_raw_parts(p, bytes));
                }
                let _ = self.capture.ReleaseBuffer(n);
            }
        }
        let now = (at.as_secs_f64() * RATE as f64) as u64;
        let gap = silence(self.told, heard.len() as u64 / 4, now);
        let mut out = vec![];
        for data in [vec![0; gap as usize * 4], heard] {
            if !data.is_empty() {
                let n = data.len() as u64 / 4;
                out.push((self.told, data));
                self.told += n;
            }
        }
        out
    }
}
impl Drop for Sound {
    fn drop(&mut self) {
        unsafe {
            let _ = self.client.Stop();
        }
    }
}
/// While nothing plays Windows tells nothing at all. That much silence is missing before what came now, or the rest would
/// be too early. A tenth of a second is just the way it arrives.
fn silence(told: u64, came: u64, now: u64) -> u64 {
    let missing = now.saturating_sub(told + came);
    if missing > RATE as u64 / 10 {
        missing
    } else {
        0
    }
}

// The GIF.

struct Gif {
    make: IWICImagingFactory,
    to: IWICBitmapEncoder,
    /// The last picture, and what of it is new: that is written once it is known how long it stays.
    last: Option<(Pixels, Part, Duration)>,
}
/// Left, top, width, height.
type Part = (u32, u32, u32, u32);
/// The part that differs.
fn changed(a: &Pixels, b: &Pixels) -> Option<Part> {
    let row = a.w as usize * 4;
    let lines = || a.bgra.chunks_exact(row).zip(b.bgra.chunks_exact(row));
    let top = lines().position(|(x, y)| x != y)?;
    let bottom = lines().rposition(|(x, y)| x != y)?;
    let (mut left, mut right) = (a.w as usize, 0);
    for (x, y) in lines().take(bottom + 1).skip(top) {
        let mut each = x.as_chunks::<4>().0.iter().zip(y.as_chunks::<4>().0);
        left = left.min(each.clone().position(|(p, q)| p != q).unwrap_or(left));
        right = right.max(each.rposition(|(p, q)| p != q).unwrap_or(0));
    }
    Some((left as u32, top as u32, (right - left + 1) as u32, (bottom - top + 1) as u32))
}
impl Gif {
    fn new(path: &Path) -> Result<Gif> {
        unsafe {
            let make: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
            let file = make.CreateStream()?;
            file.InitializeFromFilename(&HSTRING::from(path.as_os_str()), GENERIC_WRITE.0)?;
            let to = make.CreateEncoder(&GUID_ContainerFormatGif, std::ptr::null())?;
            to.Initialize(&file, WICBitmapEncoderNoCache)?;
            // Over and over.
            let about = to.GetMetadataQueryWriter()?;
            for (name, value) in [(w!("/appext/application"), &b"NETSCAPE2.0"[..]), (w!("/appext/data"), &[3, 1, 0, 0, 0])] {
                let mut v = bytes(value)?;
                let set = about.SetMetadataByName(name, &v);
                let _ = PropVariantClear(&mut v);
                set?;
            }
            Ok(Gif { make, to, last: None })
        }
    }
    fn add(&mut self, bgra: &[u8], w: u32, h: u32, at: Duration) -> Result<()> {
        let mut p = Pixels { w, h, bgra: bgra.to_vec() };
        if w > GIF_WIDEST {
            p = p.shrink(GIF_WIDEST, (h as u64 * GIF_WIDEST as u64 / w as u64) as u32);
        }
        let part = match &self.last {
            Some((old, ..)) => match changed(old, &p) {
                Some(part) => part,
                // The one before simply stays longer.
                None => return Ok(()),
            },
            None => (0, 0, p.w, p.h),
        };
        self.write(at)?;
        self.last = Some((p, part, at));
        Ok(())
    }
    fn write(&mut self, until: Duration) -> Result<()> {
        let Some((p, (x, y, w, h), at)) = &self.last else { return Ok(()) };
        unsafe {
            let all = self.make.CreateBitmapFromMemory(p.w, p.h, &GUID_WICPixelFormat32bppBGR, p.w * 4, &p.bgra)?;
            let part = self.make.CreateBitmapClipper()?;
            part.Initialize(&all, &WICRect { X: *x as i32, Y: *y as i32, Width: *w as i32, Height: *h as i32 })?;
            let colours = self.make.CreatePalette()?;
            colours.InitializeFromBitmap(&part, 256, false)?;
            let few = self.make.CreateFormatConverter()?;
            few.Initialize(&part, &GUID_WICPixelFormat8bppIndexed, WICBitmapDitherTypeNone, &colours, 0.0, WICBitmapPaletteTypeCustom)?;
            let mut frame = None;
            self.to.CreateNewFrame(&mut frame, std::ptr::null_mut())?;
            let frame = frame.ok_or(E_FAIL)?;
            frame.Initialize(None)?;
            frame.SetSize(*w, *h)?;
            frame.SetPixelFormat(&mut GUID_WICPixelFormat8bppIndexed.clone())?;
            frame.SetPalette(&colours)?;
            let about = frame.GetMetadataQueryWriter()?;
            // In hundredths of a second. Browsers do not believe less than two.
            let long = ((until - *at).as_millis() / 10).clamp(2, 6000) as u16;
            about.SetMetadataByName(w!("/grctlext/Delay"), &PROPVARIANT::from(long))?;
            about.SetMetadataByName(w!("/imgdesc/Left"), &PROPVARIANT::from(*x as u16))?;
            about.SetMetadataByName(w!("/imgdesc/Top"), &PROPVARIANT::from(*y as u16))?;
            frame.WriteSource(&few, std::ptr::null())?;
            frame.Commit()
        }
    }
    fn end(mut self, at: Duration) -> Result<()> {
        self.write(at)?;
        unsafe { self.to.Commit() }
    }
}
fn bytes(b: &[u8]) -> Result<PROPVARIANT> {
    unsafe { windows::Win32::System::Com::StructuredStorage::InitPropVariantFromBuffer(b.as_ptr() as _, b.len() as u32) }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn the_two_processes_understand_each_other() {
        let small = Pixels { w: 2, h: 1, bgra: vec![10, 13, 0, 255, 9, 10, 10, 0] };
        let path = PathBuf::from("C:\\Some where\\a (2).mp4");
        let all = [Event::Began, Event::Done(path.clone(), 640, 480, Some(small)), Event::Done(path, 64, 64, None), Event::Dropped];
        let mut line = vec![];
        all.iter().for_each(|e| tell(&mut line, e).unwrap());
        tell(&mut line, &Event::Failed("No\r\nroom".into())).unwrap();
        let mut from = &line[..];
        for e in all {
            assert_eq!(hear(&mut from).unwrap(), e);
        }
        assert_eq!(hear(&mut from).unwrap(), Event::Failed("No  room".into()));
        // It is gone without a word.
        assert!(hear(&mut from).is_err());
    }
    #[test]
    fn a_box_fits_the_encoder() {
        let r = fitting(RECT { left: 10, top: 20, right: 211, bottom: 40 });
        assert_eq!((r.left, r.top, r.right - r.left, r.bottom - r.top), (10, 20, 200, 64));
    }
    #[test]
    fn silence_is_filled_in_only_where_something_is_missing() {
        assert_eq!(silence(48_000, 1_600, 50_000), 0, "it arrives a little late");
        assert_eq!(silence(48_000, 0, 96_000), 48_000);
        assert_eq!(silence(48_000, 1_600, 96_000), 46_400);
        assert_eq!(silence(48_000, 4_800, 40_000), 0, "it is ahead");
    }
    #[test]
    fn only_what_changed_is_in_the_next_picture() {
        let a = Pixels { w: 5, h: 4, bgra: vec![7; 80] };
        assert_eq!(changed(&a, &a.clone()), None);
        let mut b = a.clone();
        b.bgra[(5 + 1) * 4] = 9;
        b.bgra[(2 * 5 + 3) * 4 + 2] = 9;
        assert_eq!(changed(&a, &b), Some((1, 1, 3, 2)));
    }
    /// Makes real files: `cargo test -p bardeck-platform films -- --ignored`
    #[test]
    #[ignore]
    fn films() {
        let dir = std::env::temp_dir().join("bardeck-films");
        std::fs::create_dir_all(&dir).unwrap();
        for (gif, end) in [(false, "mp4"), (true, "gif")] {
            let path = place(&dir, "film", end);
            let wish = Wish { gif, sound: true, name: String::new() };
            STOP.store(false, SeqCst);
            thread("test", {
                let path = path.clone();
                move || {
                    film(RECT { left: 0, top: 0, right: 1920, bottom: 1080 }, &wish, &path, || {}).unwrap();
                    let p = crate::apps::preview(&path.to_string_lossy(), 720).unwrap();
                    crate::image::save_png(&path.with_extension(format!("{end}.png")), &p).unwrap();
                    ON.store(false, SeqCst);
                }
            });
            ON.store(true, SeqCst);
            std::thread::sleep(Duration::from_secs(5));
            finish(Duration::from_secs(20));
            println!("{} {}", path.display(), std::fs::metadata(&path).unwrap().len());
        }
    }
}
