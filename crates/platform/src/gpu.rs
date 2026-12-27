//! How busy the graphics cards are, from the counters Task Manager reads too.
use std::collections::HashMap;
use windows::core::*;
use windows::Win32::Graphics::Dxgi::*;
use windows::Win32::System::Performance::*;

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Gpu {
    pub name: String,
    /// 0–1: its busiest part, as in Task Manager.
    pub load: f32,
    /// Its own memory; a card inside the processor uses that of the computer.
    pub used: u64,
    pub total: u64,
}

struct Card {
    /// How the counters call it.
    luid: String,
    name: String,
    own: bool,
    total: u64,
}
/// What there is, without the one Windows draws by itself.
fn cards() -> Vec<Card> {
    let mut out: Vec<Card> = vec![];
    unsafe {
        let Ok(f) = CreateDXGIFactory1::<IDXGIFactory1>() else { return out };
        for i in 0.. {
            let Ok(d) = f.EnumAdapters1(i).and_then(|a| a.GetDesc1()) else { break };
            let luid = luid(d.AdapterLuid.HighPart as u32, d.AdapterLuid.LowPart);
            if d.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32 != 0 || out.iter().any(|c| c.luid == luid) {
                continue;
            }
            // What is built into the processor has a token amount of its own.
            let own = d.DedicatedVideoMemory > 512 << 20;
            let total = if own { d.DedicatedVideoMemory } else { d.SharedSystemMemory } as u64;
            out.push(Card { luid, name: plain(&crate::util::text(&d.Description)), own, total });
        }
    }
    out
}
fn luid(high: u32, low: u32) -> String {
    format!("0x{high:08x}_0x{low:08x}")
}
/// "Intel(R) Iris(R) Xe Graphics" without the legal part.
fn plain(name: &str) -> String {
    ["(R)", "(TM)", "®", "™"].iter().fold(name.to_string(), |n, x| n.replace(x, "")).split_whitespace().collect::<Vec<_>>().join(" ")
}

/// `pid_2464_luid_0x00000000_0x000126F7_phys_0_eng_0_engtype_3D`, or without the ends: process, card, part of the card.
fn instance(name: &str) -> Option<(u32, String, &str)> {
    let (front, rest) = name.split_once("luid_")?;
    let pid = front.strip_prefix("pid_").and_then(|p| p.trim_end_matches('_').parse().ok()).unwrap_or(0);
    let luid = rest.get(..21)?.to_lowercase();
    let part = rest.split_once("_eng_").map_or("", |e| e.1.split('_').next().unwrap_or(""));
    Some((pid, luid, part))
}
/// The load of every card and of every process. A part serves many processes, and a card is as busy as its busiest part.
fn loads<'a>(v: impl Iterator<Item = (&'a str, f64)>) -> (HashMap<String, f32>, HashMap<u32, f32>) {
    let mut parts: HashMap<(String, &str), f64> = HashMap::new();
    let mut programs: HashMap<u32, f32> = HashMap::new();
    for (name, x) in v {
        let Some((pid, luid, part)) = instance(name).filter(|_| x > 0.0) else { continue };
        let p = programs.entry(pid).or_default();
        *p = p.max((x / 100.0).min(1.0) as f32);
        *parts.entry((luid, part)).or_default() += x / 100.0;
    }
    let mut all: HashMap<String, f32> = HashMap::new();
    for ((luid, _), x) in parts {
        let c = all.entry(luid).or_default();
        *c = c.max(x.min(1.0) as f32);
    }
    (all, programs)
}

/// Open while somebody looks, and closed when dropped.
pub struct Meter {
    query: PDH_HQUERY,
    engines: PDH_HCOUNTER,
    own: PDH_HCOUNTER,
    shared: PDH_HCOUNTER,
    cards: Vec<Card>,
    /// What the processes ask of the cards, 0–1.
    pub programs: HashMap<u32, f32>,
    buffer: Vec<PDH_FMT_COUNTERVALUE_ITEM_W>,
}
impl Meter {
    pub fn new() -> Option<Meter> {
        let mut query = PDH_HQUERY::default();
        if unsafe { PdhOpenQueryW(PCWSTR::null(), 0, &mut query) } != 0 {
            return None;
        }
        let mut m = Meter { query, engines: Default::default(), own: Default::default(), shared: Default::default(), cards: cards(), programs: HashMap::new(), buffer: vec![] };
        unsafe {
            for (path, c) in [
                (w!(r"\GPU Engine(*)\Utilization Percentage"), &mut m.engines),
                (w!(r"\GPU Adapter Memory(*)\Dedicated Usage"), &mut m.own),
                (w!(r"\GPU Adapter Memory(*)\Shared Usage"), &mut m.shared),
            ] {
                if PdhAddEnglishCounterW(query, path, 0, c) != 0 {
                    return None;
                }
            }
            // A load is what has happened since the last look.
            PdhCollectQueryData(query);
        }
        Some(m)
    }
    fn read<T>(&mut self, c: PDH_HCOUNTER, f: impl FnOnce(&mut dyn Iterator<Item = (&str, f64)>) -> T) -> T {
        /// `PDH_FMT_DOUBLE` with `PDH_FMT_NOCAP100`, which the bindings lack.
        const FORMAT: PDH_FMT = PDH_FMT(PDH_FMT_DOUBLE.0 | 0x8000);
        const ITEM: usize = size_of::<PDH_FMT_COUNTERVALUE_ITEM_W>();
        let mut n = 0;
        unsafe {
            // Programs come and go between the two questions.
            for _ in 0..3 {
                let mut bytes = (self.buffer.len() * ITEM) as u32;
                let at = (bytes > 0).then_some(self.buffer.as_mut_ptr());
                let r = PdhGetFormattedCounterArrayW(c, FORMAT, &mut bytes, &mut n, at);
                if r != PDH_MORE_DATA {
                    n = if r == 0 { n } else { 0 };
                    break;
                }
                n = 0;
                self.buffer.resize(bytes as usize / ITEM + 64, Default::default());
            }
            let v: Vec<(String, f64)> = self
                .buffer
                .iter()
                .take(n as usize)
                .filter(|i| i.FmtValue.CStatus == PDH_CSTATUS_VALID_DATA || i.FmtValue.CStatus == PDH_CSTATUS_NEW_DATA)
                .map(|i| (i.szName.to_string().unwrap_or_default(), i.FmtValue.Anonymous.doubleValue))
                .collect();
            f(&mut v.iter().map(|(n, x)| (n.as_str(), *x)))
        }
    }
    pub fn look(&mut self) -> Vec<Gpu> {
        if unsafe { PdhCollectQueryData(self.query) } != 0 {
            return vec![];
        }
        let (load, programs) = self.read(self.engines, |v| loads(v));
        self.programs = programs;
        let sum = |v: &mut dyn Iterator<Item = (&str, f64)>| {
            let mut all: HashMap<String, u64> = HashMap::new();
            for (name, x) in v {
                if let Some((_, luid, _)) = instance(name) {
                    *all.entry(luid).or_default() += x as u64;
                }
            }
            all
        };
        let (own, shared) = (self.read(self.own, sum), self.read(self.shared, sum));
        self.cards
            .iter()
            .map(|c| Gpu { name: c.name.clone(), load: load.get(&c.luid).copied().unwrap_or(0.0), used: if c.own { &own } else { &shared }.get(&c.luid).copied().unwrap_or(0), total: c.total })
            .collect()
    }
}
impl Drop for Meter {
    fn drop(&mut self) {
        unsafe { PdhCloseQuery(self.query) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn names_of_counters() {
        let e = instance("pid_2464_luid_0x00000000_0x000126F7_phys_0_eng_3_engtype_VideoDecode").unwrap();
        assert_eq!(e, (2464, luid(0, 0x126f7), "3"));
        assert_eq!(instance("luid_0x00000000_0x000126F7_phys_0").unwrap(), (0, luid(0, 0x126f7), ""));
        assert_eq!(instance("_Total"), None);
        assert_eq!(plain("Intel(R) Iris(R) Xe Graphics"), "Intel Iris Xe Graphics");
    }
    #[test]
    fn a_card_is_as_busy_as_its_busiest_part() {
        let n = |pid: u32, card: u32, part: u32| format!("pid_{pid}_luid_0x00000000_0x{card:08X}_phys_0_eng_{part}_engtype_3D");
        let v = [(n(1, 5, 0), 30.0), (n(2, 5, 0), 40.0), (n(1, 5, 1), 60.0), (n(3, 6, 0), 80.0), (n(4, 6, 0), 50.0), (n(9, 6, 0), 0.0)];
        let (cards, programs) = loads(v.iter().map(|x| (x.0.as_str(), x.1)));
        assert!((cards[&luid(0, 5)] - 0.7).abs() < 1e-5 && cards[&luid(0, 6)] == 1.0);
        assert!((programs[&1] - 0.6).abs() < 1e-5 && !programs.contains_key(&9));
    }
}
