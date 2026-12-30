//! Processor, memory, disks, network traffic. Read only while something shows them.
use crate::gpu::{Gpu, Meter};
use std::time::{Duration, Instant};
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::NetworkManagement::IpHelper::*;
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::Diagnostics::ToolHelp::*;
use windows::Win32::System::ProcessStatus::*;
use windows::Win32::System::SystemInformation::*;
use windows::Win32::System::Threading::*;

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Disk {
    /// Plugged in, and can be taken out.
    pub outside: bool,
    pub letter: char,
    pub label: String,
    pub free: u64,
    pub total: u64,
}
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Stats {
    /// 0–1.
    pub cpu: f32,
    pub mem_used: u64,
    pub mem_total: u64,
    /// How much of what programs may ask for at most, the page file included, they have asked for. 0–1.
    pub swap: f32,
    /// Things in the Recycle Bin, and their bytes.
    pub bin: Option<(u64, u64)>,
    pub disks: Vec<Disk>,
    /// Only while somebody looks at them.
    pub sticks: Vec<Disk>,
    pub gpus: Vec<Gpu>,
    /// Bytes per second.
    pub down: f64,
    pub up: f64,
}
impl Stats {
    /// The load of the graphics card that works the most.
    pub fn gpu(&self) -> f32 {
        self.gpus.iter().map(|g| g.load).fold(0.0, f32::max)
    }
}
/// What programs are compared by.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum By {
    Memory,
    Cpu,
    Gpu,
}
/// What to measure besides the processor and the memory: only what somebody looks at.
#[derive(Clone, Copy, Debug, Default)]
pub struct Wanted {
    pub disks: bool,
    pub sticks: bool,
    pub net: bool,
    pub bin: bool,
    pub gpu: bool,
}
#[derive(Clone, Debug, PartialEq)]
pub struct Process {
    pub exe: String,
    /// The share of the processor, or of the graphics card when compared by that.
    pub cpu: f32,
    pub memory: u64,
}

/// Free space changes slowly, and asking for it takes longer than everything else together.
const DISKS: Duration = Duration::from_secs(10);
const BIN: Duration = Duration::from_secs(4);

#[derive(Default)]
pub struct Sampler {
    disks: Option<(Vec<Disk>, Instant)>,
    bin: Option<(Option<(u64, u64)>, Instant)>,
    gpu: Option<Meter>,
    cpu: (u64, u64),
    net: Option<(u64, u64, Instant)>,
    per_process: std::collections::HashMap<u32, u64>,
    process_total: u64,
}

fn ft(t: FILETIME) -> u64 {
    (t.dwHighDateTime as u64) << 32 | t.dwLowDateTime as u64
}
fn cpu_times() -> (u64, u64) {
    let (mut i, mut k, mut u) = Default::default();
    unsafe {
        let _ = GetSystemTimes(Some(&mut i), Some(&mut k), Some(&mut u));
    }
    // Kernel time includes idle time.
    (ft(i), ft(k) + ft(u))
}

impl Sampler {
    pub fn sample(&mut self, w: Wanted) -> Stats {
        let (idle, total) = cpu_times();
        let (di, dt) = (idle.saturating_sub(self.cpu.0), total.saturating_sub(self.cpu.1));
        let first = self.cpu.1 == 0;
        self.cpu = (idle, total);
        let mut m = MEMORYSTATUSEX { dwLength: size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
        unsafe {
            let _ = GlobalMemoryStatusEx(&mut m);
        }
        let now = Instant::now();
        let (mut down, mut up) = (0.0, 0.0);
        let bytes = w.net.then(traffic);
        if let (Some((r0, t0, at)), Some((rx, tx))) = (self.net, bytes) {
            let s = (now - at).as_secs_f64().max(0.001);
            (down, up) = (rx.saturating_sub(r0) as f64 / s, tx.saturating_sub(t0) as f64 / s);
        }
        self.net = bytes.map(|(rx, tx)| (rx, tx, now));
        let disks = match &self.disks {
            _ if !w.disks => vec![],
            // One that was taken out is gone at once.
            Some((d, at)) if now - *at < DISKS => {
                let there = unsafe { GetLogicalDrives() };
                d.iter().filter(|d| there >> (d.letter as u32 - 'A' as u32) & 1 == 1).cloned().collect()
            }
            _ => self.disks.insert((disks(), now)).0.clone(),
        };
        let sticks = if w.sticks { sticks() } else { vec![] };
        let bin = match self.bin {
            _ if !w.bin => None,
            Some((b, at)) if now - at < BIN => b,
            _ => self.bin.insert((crate::bin::look(), now)).0,
        };
        self.gpu = if w.gpu { self.gpu.take().or_else(Meter::new) } else { None };
        let gpus = self.gpu.as_mut().map(Meter::look).unwrap_or_default();
        let swap = m.ullTotalPageFile.saturating_sub(m.ullAvailPageFile) as f32 / m.ullTotalPageFile.max(1) as f32;
        Stats { swap, bin, cpu: if first || dt == 0 { 0.0 } else { 1.0 - di as f32 / dt as f32 }, mem_used: m.ullTotalPhys - m.ullAvailPhys, mem_total: m.ullTotalPhys, disks, sticks, gpus, down, up }
    }

    /// The hungriest programs, processes of one program added together.
    pub fn top(&mut self, n: usize, by: By) -> Vec<Process> {
        let mut out: Vec<Process> = vec![];
        if by == By::Gpu {
            for (pid, load) in self.gpu.iter().flat_map(|g| &g.programs).filter(|p| *p.0 > 4 && *p.1 >= 0.0005) {
                let Some(exe) = crate::util::process_path(*pid).or_else(|| draws_windows(*pid)) else { continue };
                match out.iter_mut().find(|o| o.exe == exe) {
                    Some(o) => o.cpu = (o.cpu + load).min(1.0),
                    None => out.push(Process { exe, cpu: *load, memory: 0 }),
                }
            }
            out.sort_by(|a, b| b.cpu.total_cmp(&a.cpu).then(a.exe.cmp(&b.exe)));
            out.truncate(n);
            return out;
        }
        let mut seen = std::collections::HashMap::new();
        let (_, total) = cpu_times();
        let dt = total.saturating_sub(self.process_total).max(1);
        unsafe {
            let Ok(s) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return out };
            let mut e = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
            let mut more = Process32FirstW(s, &mut e).is_ok();
            while more {
                let pid = e.th32ProcessID;
                if let Some(p) = (pid > 4).then(|| OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()).flatten() {
                    // The number Task Manager shows. Older builds do not know it and refuse the larger structure.
                    let mut c = PROCESS_MEMORY_COUNTERS_EX2::default();
                    if GetProcessMemoryInfo(p, &mut c as *mut _ as _, size_of::<PROCESS_MEMORY_COUNTERS_EX2>() as u32).is_err() {
                        let _ = GetProcessMemoryInfo(p, &mut c as *mut _ as _, size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32);
                        c.PrivateWorkingSetSize = c.PrivateUsage;
                    }
                    let (mut a, mut b, mut k, mut u) = Default::default();
                    let _ = GetProcessTimes(p, &mut a, &mut b, &mut k, &mut u);
                    let (mut buf, mut len) = ([0u16; 1024], 1024u32);
                    let exe = QueryFullProcessImageNameW(p, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut len).map(|_| String::from_utf16_lossy(&buf[..len as usize])).unwrap_or_default();
                    let _ = CloseHandle(p);
                    let used = ft(k) + ft(u);
                    let cpu = self.per_process.get(&pid).map_or(0.0, |old| used.saturating_sub(*old) as f32 / dt as f32);
                    seen.insert(pid, used);
                    if !exe.is_empty() {
                        match out.iter_mut().find(|o| o.exe == exe) {
                            Some(o) => {
                                o.cpu += cpu;
                                o.memory += c.PrivateWorkingSetSize as u64;
                            }
                            None => out.push(Process { exe, cpu, memory: c.PrivateWorkingSetSize as u64 }),
                        }
                    }
                }
                more = Process32NextW(s, &mut e).is_ok();
            }
            let _ = CloseHandle(s);
        }
        self.per_process = seen;
        self.process_total = total;
        if by == By::Memory {
            out.sort_by_key(|p| std::cmp::Reverse(p.memory));
        } else {
            out.sort_by(|a, b| b.cpu.total_cmp(&a.cpu).then(b.memory.cmp(&a.memory)));
        }
        out.truncate(n);
        out
    }
}

/// The part of Windows that puts all windows on the screen tells nobody where it is, although it is often what keeps the
/// graphics card busy.
fn draws_windows(pid: u32) -> Option<String> {
    unsafe {
        let s = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0).ok()?;
        let mut e = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut more = Process32FirstW(s, &mut e).is_ok();
        while more && e.th32ProcessID != pid {
            more = Process32NextW(s, &mut e).is_ok();
        }
        let _ = CloseHandle(s);
        (more && crate::util::text(&e.szExeFile).eq_ignore_ascii_case("dwm.exe")).then(|| format!(r"{}\System32\dwm.exe", std::env::var("SystemRoot").unwrap_or_default()))
    }
}
fn traffic() -> (u64, u64) {
    unsafe {
        // Only the interface that leads to the internet; virtual ones would count twice.
        let mut i = 0u32;
        if GetBestInterface(u32::from_le_bytes([1, 1, 1, 1]), &mut i) != 0 {
            return (0, 0);
        }
        let mut row = MIB_IF_ROW2 { InterfaceIndex: i, ..Default::default() };
        if GetIfEntry2(&mut row).is_err() {
            return (0, 0);
        }
        (row.InOctets, row.OutOctets)
    }
}

/// The letters of the disks that are built in, or behave like it.
pub(crate) fn fixed() -> Vec<char> {
    drives(3)
}
fn drives(kind: u32) -> Vec<char> {
    let mask = unsafe { GetLogicalDrives() };
    let letters = (0..26u32).filter(|i| mask & (1 << i) != 0).map(|i| (b'A' + i as u8) as char);
    letters.filter(|l| unsafe { GetDriveTypeW(&HSTRING::from(format!("{l}:\\"))) == kind }).collect()
}
pub fn disks() -> Vec<Disk> {
    measure(fixed())
}
/// Sticks and cards.
pub fn sticks() -> Vec<Disk> {
    const REMOVABLE: u32 = 2;
    measure(drives(REMOVABLE)).into_iter().filter(|d| d.outside).collect()
}
fn measure(letters: Vec<char>) -> Vec<Disk> {
    letters
        .into_iter()
        .filter_map(|letter| unsafe {
            let root = HSTRING::from(format!("{letter}:\\"));
            let (mut free, mut total) = (0u64, 0u64);
            GetDiskFreeSpaceExW(&root, Some(&mut free), Some(&mut total), None).ok()?;
            let mut b = [0u16; 64];
            let _ = GetVolumeInformationW(&root, Some(&mut b), None, None, None, None);
            (total > 0).then(|| Disk { outside: crate::usb::outside(letter), letter, label: crate::util::text(&b), free, total })
        })
        .collect()
}
