//! Wireless screens. Windows tells every program which ones there are, but has no way for a program to use one for the whole
//! desktop. So the last step is taken in the panel of Windows itself, where the one that was chosen is pressed.
use crate::{util, Post};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use windows::core::*;
use windows::Devices::Enumeration::*;
use windows::Foundation::{IReference, TypedEventHandler};
use windows::Win32::Devices::Display::*;
use windows::Win32::Foundation::HWND;
use windows::Win32::System::Com::*;
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::Accessibility::*;
use windows::Win32::UI::WindowsAndMessaging::*;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Display {
    pub name: String,
    pub connected: bool,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Cast {
    pub displays: Vec<Display>,
    /// Still on the first round.
    pub looking: bool,
}

const CONNECTED: &HSTRING = h!("System.Devices.Aep.IsConnected");
/// Miracast over Wi-Fi Direct, as in `ProjectionManager.GetDeviceSelector`, without the screens on a cable.
const NEARBY: &HSTRING = h!("System.Devices.Aep.ProtocolId:=\"{0407d24e-53de-4c9a-9ba1-9ced54641188}\" AND System.Devices.WiFiDirect.Services:~=\"Miracast\"");

#[derive(Default)]
struct Seen {
    devices: Vec<DeviceInformation>,
    done: bool,
}
impl Seen {
    fn tell(&self) -> Cast {
        let found = self.devices.iter().filter_map(|d| {
            let on = d.Properties().ok()?.Lookup(CONNECTED).ok().and_then(|v| v.cast::<IReference<bool>>().ok()?.Value().ok());
            Some((d.Name().ok()?.to_string(), on.unwrap_or(false)))
        });
        Cast { displays: list(found, in_use()), looking: !self.done }
    }
}
/// Those that are connected first. One in use is there even if it no longer answers when others look for it.
fn list(found: impl Iterator<Item = (String, bool)>, in_use: Vec<String>) -> Vec<Display> {
    let mut out: Vec<Display> = vec![];
    for (name, connected) in in_use.into_iter().map(|n| (n, true)).chain(found) {
        match out.iter_mut().find(|d| d.name == name) {
            Some(d) => d.connected |= connected,
            None if name.is_empty() => {}
            None => out.push(Display { name, connected }),
        }
    }
    out.sort_by_key(|d| (!d.connected, d.name.to_lowercase()));
    out
}

/// Looks for screens as long as it lives.
pub struct Watch {
    watcher: DeviceWatcher,
    again: Box<dyn Fn()>,
}
impl Watch {
    pub fn new(post: Post<Cast>) -> Result<Watch> {
        let seen = Arc::new(Mutex::new(Seen::default()));
        let change = move |f: &dyn Fn(&mut Seen)| {
            let mut s = seen.lock().unwrap_or_else(|e| e.into_inner());
            f(&mut s);
            post(s.tell());
        };
        let change = Arc::new(change);
        let props: windows_collections::IIterable<HSTRING> = vec![CONNECTED.clone()].into();
        let watcher = DeviceInformation::CreateWatcherWithKindAqsFilterAndAdditionalProperties(NEARBY, &props, DeviceInformationKind::AssociationEndpoint)?;
        let c = change.clone();
        watcher.Added(&TypedEventHandler::new(move |_, d: Ref<DeviceInformation>| {
            let d = d.ok()?;
            c(&|s| s.devices.push(d.clone()));
            Ok(())
        }))?;
        let c = change.clone();
        watcher.Updated(&TypedEventHandler::new(move |_, u: Ref<DeviceInformationUpdate>| {
            let u = u.ok()?;
            let id = u.Id()?;
            c(&|s| s.devices.iter().filter(|d| d.Id().is_ok_and(|i| i == id)).for_each(|d| drop(d.Update(u))));
            Ok(())
        }))?;
        let c = change.clone();
        watcher.Removed(&TypedEventHandler::new(move |_, u: Ref<DeviceInformationUpdate>| {
            let id = u.ok()?.Id()?;
            c(&|s| s.devices.retain(|d| d.Id().is_ok_and(|i| i != id)));
            Ok(())
        }))?;
        let c = change.clone();
        watcher.EnumerationCompleted(&TypedEventHandler::new(move |_, _| {
            c(&|s| s.done = true);
            Ok(())
        }))?;
        watcher.Start()?;
        Ok(Watch { watcher, again: Box::new(move || change(&|_| {})) })
    }
    /// A screen came or went.
    pub fn again(&self) {
        (self.again)();
    }
}
impl Drop for Watch {
    fn drop(&mut self) {
        let _ = self.watcher.Stop();
    }
}

/// The names of the wireless screens that show something.
fn in_use() -> Vec<String> {
    unsafe {
        let (mut n, mut k) = (0, 0);
        if GetDisplayConfigBufferSizes(QDC_ONLY_ACTIVE_PATHS, &mut n, &mut k).is_err() {
            return vec![];
        }
        let mut paths = vec![DISPLAYCONFIG_PATH_INFO::default(); n as usize];
        let mut modes = vec![DISPLAYCONFIG_MODE_INFO::default(); k as usize];
        if QueryDisplayConfig(QDC_ONLY_ACTIVE_PATHS, &mut n, paths.as_mut_ptr(), &mut k, modes.as_mut_ptr(), None).is_err() {
            return vec![];
        }
        paths.truncate(n as usize);
        let wireless = paths.iter().map(|p| p.targetInfo).filter(|t| t.outputTechnology == DISPLAYCONFIG_OUTPUT_TECHNOLOGY_MIRACAST);
        wireless
            .filter_map(|t| {
                let header = DISPLAYCONFIG_DEVICE_INFO_HEADER {
                    r#type: DISPLAYCONFIG_DEVICE_INFO_GET_TARGET_NAME,
                    size: size_of::<DISPLAYCONFIG_TARGET_DEVICE_NAME>() as u32,
                    adapterId: t.adapterId,
                    id: t.id,
                };
                let mut d = DISPLAYCONFIG_TARGET_DEVICE_NAME { header, ..Default::default() };
                (DisplayConfigGetDeviceInfo(&mut d.header) == 0).then(|| util::text(&d.monitorFriendlyDeviceName))
            })
            .collect()
    }
}

/// Open the page of Windows for this, and press the screen with that name. Without one, or if it is not to be found there, the
/// page stays open for the user. Takes a while, so not for the interface.
pub fn choose(name: Option<&str>) {
    let page = || -> Option<()> {
        let ui: IUIAutomation = unsafe { CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER) }.ok()?;
        // A second request would close it again.
        if panel().is_none() {
            util::run("ms-actioncenter:controlcenter/cast&showFooter=true", "", false);
        }
        wait(4, || press(&ui, "Microsoft.QuickAction.Cast"))?;
        if let Some(name) = name {
            wait(20, || pick(&ui, name));
        }
        Some(())
    };
    if page().is_none() {
        util::run(SETTINGS, "", false);
    }
}
/// The same as a page of the settings.
pub const SETTINGS: &str = "ms-settings-connectabledevices:devicediscovery";

fn wait(seconds: u32, f: impl Fn() -> Option<()>) -> Option<()> {
    (0..seconds * 5).find_map(|_| {
        std::thread::sleep(Duration::from_millis(200));
        f()
    })
}
/// The quick settings of Windows, if they are open.
fn panel() -> Option<HWND> {
    unsafe { FindWindowW(w!("ControlCenterWindow"), None).ok().filter(|h| IsWindowVisible(*h).as_bool()) }
}
/// The part of the panel that Windows calls so.
fn part(ui: &IUIAutomation, id: &str) -> Option<IUIAutomationElement> {
    unsafe {
        let by_id = ui.CreatePropertyCondition(UIA_AutomationIdPropertyId, &VARIANT::from(BSTR::from(id))).ok()?;
        ui.ElementFromHandle(panel()?).ok()?.FindFirst(TreeScope_Descendants, &by_id).ok()
    }
}
fn invoke(e: &IUIAutomationElement) -> Option<()> {
    unsafe { e.GetCurrentPatternAs::<IUIAutomationInvokePattern>(UIA_InvokePatternId).ok()?.Invoke().ok() }
}
fn press(ui: &IUIAutomation, id: &str) -> Option<()> {
    invoke(&part(ui, id)?)
}
fn pick(ui: &IUIAutomation, name: &str) -> Option<()> {
    unsafe {
        let item = ui.CreatePropertyCondition(UIA_ControlTypePropertyId, &VARIANT::from(UIA_ListItemControlTypeId.0)).ok()?;
        let all = part(ui, "ListViewDevices")?.FindAll(TreeScope_Descendants, &item).ok()?;
        let items: Vec<_> = (0..all.Length().ok()?).filter_map(|i| all.GetElement(i).ok()).collect();
        let names: Vec<String> = items.iter().map(|e| e.CurrentName().map(|n| n.to_string()).unwrap_or_default()).collect();
        invoke(&items[which(&names, name)?])
    }
}
/// Windows may add what kind of screen it is to its name. With two that fit, it is not for us to guess.
fn which(names: &[String], name: &str) -> Option<usize> {
    let only = |fits: &dyn Fn(&str) -> bool| {
        let mut at = names.iter().enumerate().filter(|n| fits(n.1)).map(|n| n.0);
        at.next().filter(|_| at.next().is_none())
    };
    only(&|n| n == name).or_else(|| only(&|n| n.strip_prefix(name).is_some_and(|rest| !rest.starts_with(char::is_alphanumeric))))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn one_in_use_comes_first_and_only_once() {
        let found = [("Beamer", false), ("", false), ("TV", false), ("TV", true)].map(|(n, c)| (n.to_string(), c));
        let names = |v: Vec<Display>| v.into_iter().map(|d| (d.name, d.connected)).collect::<Vec<_>>();
        assert_eq!(names(list(found.into_iter(), vec!["Xbox".into()])), [("TV".into(), true), ("Xbox".into(), true), ("Beamer".into(), false)]);
    }
    #[test]
    fn never_presses_another_screen() {
        let v = |n: &[&str]| n.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(which(&v(&["Beamer", "TV"]), "TV"), Some(1));
        assert_eq!(which(&v(&["TV 2", "TV, Display"]), "TV 2"), Some(0));
        assert_eq!(which(&v(&["TV2", "TV, Display"]), "TV"), Some(1));
        assert_eq!(which(&v(&["TV", "TV"]), "TV"), None);
        assert_eq!(which(&v(&["TV2"]), "TV"), None);
        assert_eq!(which(&[], "TV"), None);
    }
}
