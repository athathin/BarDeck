//! What a second screen shows, as with Win+P.
use windows::Win32::Devices::Display::*;
use windows::Win32::Foundation::ERROR_SUCCESS;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Way {
    First,
    Duplicate,
    Extend,
    Second,
}
impl Way {
    pub const ALL: [Way; 4] = [Way::First, Way::Duplicate, Way::Extend, Way::Second];
}
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Project {
    pub now: Option<Way>,
    /// Is there more than one screen?
    pub second: bool,
}

pub fn look() -> Project {
    let mut topology = DISPLAYCONFIG_TOPOLOGY_ID::default();
    // Without an answer it stays what it is above, and that is none of these.
    paths(QDC_DATABASE_CURRENT, Some(&mut topology));
    let now = match topology {
        DISPLAYCONFIG_TOPOLOGY_INTERNAL => Some(Way::First),
        DISPLAYCONFIG_TOPOLOGY_CLONE => Some(Way::Duplicate),
        DISPLAYCONFIG_TOPOLOGY_EXTEND => Some(Way::Extend),
        DISPLAYCONFIG_TOPOLOGY_EXTERNAL => Some(Way::Second),
        _ => None,
    };
    let mut there: Vec<_> =
        paths(QDC_ALL_PATHS, None).unwrap_or_default().iter().map(|p| p.targetInfo).filter(|t| t.targetAvailable.as_bool()).map(|t| (t.adapterId.LowPart, t.adapterId.HighPart, t.id)).collect();
    there.sort();
    there.dedup();
    Project { now, second: there.len() > 1 }
}
fn paths(which: QUERY_DISPLAY_CONFIG_FLAGS, topology: Option<*mut DISPLAYCONFIG_TOPOLOGY_ID>) -> Option<Vec<DISPLAYCONFIG_PATH_INFO>> {
    unsafe {
        let (mut n, mut k) = (0, 0);
        if GetDisplayConfigBufferSizes(which, &mut n, &mut k) != ERROR_SUCCESS {
            return None;
        }
        let (mut paths, mut modes) = (vec![DISPLAYCONFIG_PATH_INFO::default(); n as usize], vec![DISPLAYCONFIG_MODE_INFO::default(); k as usize]);
        if QueryDisplayConfig(which, &mut n, paths.as_mut_ptr(), &mut k, modes.as_mut_ptr(), topology) != ERROR_SUCCESS {
            return None;
        }
        paths.truncate(n as usize);
        Some(paths)
    }
}
/// Do two screens show the same picture, as a laptop and a projector do?
pub fn duplicated() -> bool {
    let paths = paths(QDC_ONLY_ACTIVE_PATHS, None).unwrap_or_default();
    let source = |p: &DISPLAYCONFIG_PATH_INFO| (p.sourceInfo.adapterId.HighPart, p.sourceInfo.adapterId.LowPart, p.sourceInfo.id);
    paths.iter().enumerate().any(|(i, p)| paths[..i].iter().any(|q| source(q) == source(p)))
}
/// Takes as long as the screens need, so not for the interface. `false` if they do not go along.
pub fn set(w: Way) -> bool {
    let to = match w {
        Way::First => SDC_TOPOLOGY_INTERNAL,
        Way::Duplicate => SDC_TOPOLOGY_CLONE,
        Way::Extend => SDC_TOPOLOGY_EXTEND,
        Way::Second => SDC_TOPOLOGY_EXTERNAL,
    };
    unsafe { SetDisplayConfig(None, None, SDC_APPLY | to) == 0 }
}
