//! Taking drives out safely.
use windows::core::*;
use windows::Win32::Devices::DeviceAndDriverInstallation::*;
use windows::Win32::Foundation::*;
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::Ioctl::*;
use windows::Win32::System::IO::DeviceIoControl;

struct Open(HANDLE);
impl Drop for Open {
    fn drop(&mut self) {
        unsafe { _ = CloseHandle(self.0) };
    }
}
fn open(path: &HSTRING) -> Option<Open> {
    unsafe { CreateFileW(path, 0, FILE_SHARE_READ | FILE_SHARE_WRITE, None, OPEN_EXISTING, Default::default(), None) }.ok().map(Open)
}
fn ask<A, B: Default>(h: &Open, code: u32, question: Option<&A>) -> Option<B> {
    let (mut out, mut n) = (B::default(), 0);
    let q = question.map(|q| q as *const A as _);
    unsafe { DeviceIoControl(h.0, code, q, if q.is_some() { size_of::<A>() as u32 } else { 0 }, Some(&mut out as *mut B as _), size_of::<B>() as u32, Some(&mut n), None) }.ok()?;
    Some(out)
}
fn volume(letter: char) -> Option<Open> {
    open(&HSTRING::from(format!(r"\\.\{letter}:")))
}
/// Whether it is plugged in from outside. Does not wake or touch the drive.
pub fn outside(letter: char) -> bool {
    let q = STORAGE_PROPERTY_QUERY { PropertyId: StorageDeviceProperty, QueryType: PropertyStandardQuery, ..Default::default() };
    let d: Option<STORAGE_DEVICE_DESCRIPTOR> = volume(letter).and_then(|v| ask(&v, IOCTL_STORAGE_QUERY_PROPERTY, Some(&q)));
    // The buses for USB and for memory cards.
    d.is_some_and(|d| [7, 12, 13].contains(&d.BusType.0))
}
/// Takes a moment. The words are for the user, when something still uses it.
pub fn eject(letter: char) -> std::result::Result<(), String> {
    let busy = || "A program is still using it".to_string();
    let v = volume(letter).ok_or("It is not there any more")?;
    let n: STORAGE_DEVICE_NUMBER = ask::<(), _>(&v, IOCTL_STORAGE_GET_DEVICE_NUMBER, None).ok_or_else(busy)?;
    // Our own hold on it would keep it here.
    drop(v);
    let disk = disk(n.DeviceNumber).ok_or("Windows does not know this drive")?;
    unsafe {
        // The stick itself, not the disk in it.
        let mut parent = 0;
        if CM_Get_Parent(&mut parent, disk, 0) != CR_SUCCESS {
            return Err(busy());
        }
        // Asked more than once: writing out what is left takes a moment.
        for i in 0..3 {
            let (mut why, mut name) = (PNP_VETO_TYPE::default(), [0u16; 260]);
            if CM_Request_Device_EjectW(parent, Some(&mut why), Some(&mut name), 0) == CR_SUCCESS && why.0 == 0 {
                return Ok(());
            }
            if i < 2 {
                std::thread::sleep(std::time::Duration::from_millis(400));
            }
        }
    }
    Err(busy())
}
/// The device behind the disk with that number.
fn disk(number: u32) -> Option<u32> {
    unsafe {
        let kind = GUID_DEVINTERFACE_DISK;
        let set = SetupDiGetClassDevsW(Some(&kind), None, None, DIGCF_PRESENT | DIGCF_DEVICEINTERFACE).ok()?;
        let find = || {
            for i in 0.. {
                let mut face = SP_DEVICE_INTERFACE_DATA { cbSize: size_of::<SP_DEVICE_INTERFACE_DATA>() as u32, ..Default::default() };
                SetupDiEnumDeviceInterfaces(set, None, &kind, i, &mut face).ok()?;
                let mut n = 0;
                let _ = SetupDiGetDeviceInterfaceDetailW(set, &face, None, 0, Some(&mut n), None);
                let mut b = vec![0u32; (n as usize).div_ceil(4).max(2)];
                let detail = b.as_mut_ptr() as *mut SP_DEVICE_INTERFACE_DETAIL_DATA_W;
                (*detail).cbSize = size_of::<SP_DEVICE_INTERFACE_DETAIL_DATA_W>() as u32;
                let mut dev = SP_DEVINFO_DATA { cbSize: size_of::<SP_DEVINFO_DATA>() as u32, ..Default::default() };
                if SetupDiGetDeviceInterfaceDetailW(set, &face, Some(detail), n, None, Some(&mut dev)).is_err() {
                    continue;
                }
                let path = PCWSTR(&raw const (*detail).DevicePath as *const u16).to_hstring();
                let at = open(&path).and_then(|d| ask::<(), STORAGE_DEVICE_NUMBER>(&d, IOCTL_STORAGE_GET_DEVICE_NUMBER, None));
                if at.is_some_and(|d| d.DeviceNumber == number) {
                    return Some(dev.DevInst);
                }
            }
            None
        };
        let found = find();
        let _ = SetupDiDestroyDeviceInfoList(set);
        found
    }
}
#[doc(hidden)]
/// For a look by hand: the device that would go.
pub fn device(letter: char) -> Option<u32> {
    disk(ask::<(), STORAGE_DEVICE_NUMBER>(&volume(letter)?, IOCTL_STORAGE_GET_DEVICE_NUMBER, None)?.DeviceNumber)
}
