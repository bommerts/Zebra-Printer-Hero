#[cfg(windows)]
use std::ffi::c_void;
#[cfg(windows)]
use std::mem;
#[cfg(windows)]
use std::ptr;

#[cfg(windows)]
use crate::win32::{
    from_wide_slice, to_wide, CancelIo, CreateEventW, CreateFileW, GetLastError,
    GetOverlappedResult, OwnedHandle, ReadFile, ResetEvent, SetupDiDestroyDeviceInfoList,
    SetupDiEnumDeviceInterfaces, SetupDiGetClassDevsW, SetupDiGetDeviceInterfaceDetailW,
    WaitForSingleObject, WriteFile, DIGCF_DEVICEINTERFACE, DIGCF_PRESENT,
    ERROR_INSUFFICIENT_BUFFER, ERROR_IO_PENDING, ERROR_NO_MORE_ITEMS, FILE_FLAG_OVERLAPPED,
    FILE_SHARE_READ, FILE_SHARE_WRITE, GENERIC_READ, GENERIC_WRITE, GUID, INVALID_HANDLE_VALUE,
    OPEN_EXISTING, OVERLAPPED, SP_DEVICE_INTERFACE_DATA, WAIT_OBJECT_0,
};

/// GUID_DEVINTERFACE_USBPRINT: {28d78fad-5a12-11d1-ae5b-0000f803a8c2}
#[cfg(windows)]
const GUID_DEVINTERFACE_USBPRINT: GUID = GUID {
    data1: 0x28d7_8fad,
    data2: 0x5a12,
    data3: 0x11d1,
    data4: [0xae, 0x5b, 0x00, 0x00, 0xf8, 0x03, 0xa8, 0xc2],
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[allow(dead_code)]
pub enum PrinterKind {
    ZebraZpl,
    OrgbroX3,
    OrgbroX3Bluetooth,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PrinterDevice {
    pub path: String,
    pub is_zebra: bool,
    pub serial: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PrinterStatus {
    pub kind: PrinterKind,
    pub path: String,
    pub model: String,
    pub firmware: String,
    pub dpmm: u32,
    pub dpi: u32,
    pub print_width_dots: u32,
    pub label_length_dots: u32,
    pub darkness: String,
    pub paper_out: bool,
    pub paused: bool,
    pub head_open: bool,
    pub ribbon_out: bool,
}

impl PrinterStatus {
    #[allow(dead_code)]
    pub fn is_ready(&self) -> bool {
        !self.paper_out && !self.paused && !self.head_open && !self.ribbon_out
    }

    pub fn state_summary(&self) -> &'static str {
        if self.head_open {
            "Head Open"
        } else if self.paper_out {
            "Paper Out"
        } else if self.ribbon_out {
            "Ribbon Out"
        } else if self.paused {
            "Paused"
        } else {
            "Ready"
        }
    }

    pub fn dropdown_label(&self) -> String {
        match self.kind {
            PrinterKind::ZebraZpl => format!(
                "Zebra {}  |  {}  ({:.1}\" x {:.1}\", {} dpi)",
                self.model,
                self.state_summary(),
                self.media_width_in(),
                self.media_length_in(),
                self.dpi
            ),
            PrinterKind::OrgbroX3 => format!(
                "{} [USB]  |  {}  (max {:.1}\" wide, {} dpi)",
                self.model,
                self.state_summary(),
                self.media_width_in(),
                self.dpi
            ),
            PrinterKind::OrgbroX3Bluetooth => format!(
                "{} [Bluetooth]  |  {}  (max {:.1}\" wide, {} dpi)",
                self.model,
                self.state_summary(),
                self.media_width_in(),
                self.dpi
            ),
        }
    }

    /// Approximate physical media width in inches from detected width dots.
    pub fn media_width_in(&self) -> f32 {
        self.print_width_dots as f32 / self.dpi.max(1) as f32
    }

    /// Approximate physical media length in inches from detected length dots.
    pub fn media_length_in(&self) -> f32 {
        self.label_length_dots as f32 / self.dpi.max(1) as f32
    }
}

#[cfg(windows)]
pub fn discover_printers() -> Vec<PrinterDevice> {
    let mut devices = Vec::new();
    unsafe {
        let dev_info = SetupDiGetClassDevsW(
            &GUID_DEVINTERFACE_USBPRINT,
            ptr::null(),
            ptr::null_mut(),
            DIGCF_PRESENT | DIGCF_DEVICEINTERFACE,
        );
        if dev_info.is_null() || dev_info == INVALID_HANDLE_VALUE {
            return devices;
        }

        let mut index = 0u32;
        loop {
            let mut iface_data = SP_DEVICE_INTERFACE_DATA {
                cbSize: mem::size_of::<SP_DEVICE_INTERFACE_DATA>() as u32,
                InterfaceClassGuid: GUID_DEVINTERFACE_USBPRINT,
                Flags: 0,
                Reserved: 0,
            };
            if SetupDiEnumDeviceInterfaces(
                dev_info,
                ptr::null_mut(),
                &GUID_DEVINTERFACE_USBPRINT,
                index,
                &mut iface_data,
            ) == 0
            {
                if GetLastError() == ERROR_NO_MORE_ITEMS {
                    break;
                }
                break;
            }
            index += 1;

            let mut required_size = 0u32;
            SetupDiGetDeviceInterfaceDetailW(
                dev_info,
                &mut iface_data,
                ptr::null_mut(),
                0,
                &mut required_size,
                ptr::null_mut(),
            );
            if GetLastError() != ERROR_INSUFFICIENT_BUFFER || required_size < 8 {
                continue;
            }

            let mut buf = vec![0u8; required_size as usize];
            // cbSize on x64 is 8 bytes (DWORD cbSize + WCHAR[1] + 2 bytes padding)
            let cb_size: u32 = if mem::size_of::<usize>() == 8 { 8 } else { 6 };
            ptr::copy_nonoverlapping(cb_size.to_ne_bytes().as_ptr(), buf.as_mut_ptr(), 4);

            if SetupDiGetDeviceInterfaceDetailW(
                dev_info,
                &mut iface_data,
                buf.as_mut_ptr() as *mut c_void,
                required_size,
                ptr::null_mut(),
                ptr::null_mut(),
            ) == 0
            {
                continue;
            }

            let wide_bytes = &buf[4..];
            let wide_len = wide_bytes.len() / 2;
            let mut wide = Vec::with_capacity(wide_len);
            for chunk in wide_bytes.chunks_exact(2) {
                wide.push(u16::from_ne_bytes([chunk[0], chunk[1]]));
            }
            let path = from_wide_slice(&wide);
            let lower = path.to_ascii_lowercase();
            // Ignore virtual RDP printer bus redirector
            if lower.contains("root#rdpbus") {
                continue;
            }
            let is_zebra = lower.contains("vid_0a5f");
            let serial = extract_serial(&path);
            devices.push(PrinterDevice {
                path,
                is_zebra,
                serial,
            });
        }

        SetupDiDestroyDeviceInfoList(dev_info);
    }

    devices.sort_by(|a, b| b.is_zebra.cmp(&a.is_zebra).then(a.path.cmp(&b.path)));
    devices
}

#[cfg(windows)]
fn extract_serial(path: &str) -> String {
    let parts: Vec<&str> = path.split('#').collect();
    if parts.len() >= 3 {
        parts[2].to_string()
    } else {
        String::new()
    }
}

#[cfg(windows)]
fn open_usb_device(path: &str) -> Result<OwnedHandle, String> {
    let wide = to_wide(path);
    let handle = unsafe {
        CreateFileW(
            wide.as_ptr(),
            GENERIC_READ | GENERIC_WRITE,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            ptr::null_mut(),
            OPEN_EXISTING,
            FILE_FLAG_OVERLAPPED,
            ptr::null_mut(),
        )
    };
    if handle.is_null() || handle == INVALID_HANDLE_VALUE {
        let err = unsafe { GetLastError() };
        return Err(format!("Could not open USB printer (Win32 error {err})"));
    }
    Ok(OwnedHandle(handle))
}

#[cfg(windows)]
fn overlapped_write(handle: &OwnedHandle, data: &[u8], timeout_ms: u32) -> Result<usize, String> {
    let evt = unsafe { CreateEventW(ptr::null_mut(), 1, 0, ptr::null()) };
    if evt.is_null() {
        return Err("Failed to create I/O event".to_string());
    }
    let evt_guard = OwnedHandle(evt);

    let mut ov = OVERLAPPED {
        Internal: 0,
        InternalHigh: 0,
        Offset: 0,
        OffsetHigh: 0,
        hEvent: evt_guard.0,
    };
    let mut written = 0u32;
    let ok = unsafe {
        WriteFile(
            handle.0,
            data.as_ptr() as *const c_void,
            data.len() as u32,
            &mut written,
            &mut ov,
        )
    };
    if ok != 0 {
        return Ok(written as usize);
    }
    let err = unsafe { GetLastError() };
    if err != ERROR_IO_PENDING {
        return Err(format!("USB write failed (Win32 error {err})"));
    }

    let wait = unsafe { WaitForSingleObject(evt_guard.0, timeout_ms) };
    if wait != WAIT_OBJECT_0 {
        unsafe {
            CancelIo(handle.0);
        }
        return Err("Timed out writing to USB printer".to_string());
    }
    if unsafe { GetOverlappedResult(handle.0, &mut ov, &mut written, 0) } == 0 {
        let err = unsafe { GetLastError() };
        return Err(format!("USB write completion error ({err})"));
    }
    Ok(written as usize)
}

#[cfg(windows)]
fn overlapped_read_all(
    handle: &OwnedHandle,
    first_timeout_ms: u32,
    idle_timeout_ms: u32,
) -> String {
    let evt = unsafe { CreateEventW(ptr::null_mut(), 1, 0, ptr::null()) };
    if evt.is_null() {
        return String::new();
    }
    let evt_guard = OwnedHandle(evt);

    let mut out = Vec::new();
    let mut buf = [0u8; 4096];

    loop {
        unsafe {
            ResetEvent(evt_guard.0);
        }
        let mut ov = OVERLAPPED {
            Internal: 0,
            InternalHigh: 0,
            Offset: 0,
            OffsetHigh: 0,
            hEvent: evt_guard.0,
        };
        let mut read_bytes = 0u32;
        let ok = unsafe {
            ReadFile(
                handle.0,
                buf.as_mut_ptr() as *mut c_void,
                buf.len() as u32,
                &mut read_bytes,
                &mut ov,
            )
        };
        if ok != 0 {
            if read_bytes == 0 {
                break;
            }
            out.extend_from_slice(&buf[..read_bytes as usize]);
            continue;
        }
        let err = unsafe { GetLastError() };
        if err != ERROR_IO_PENDING {
            break;
        }
        let wait_ms = if out.is_empty() {
            first_timeout_ms
        } else {
            idle_timeout_ms
        };
        let wait = unsafe { WaitForSingleObject(evt_guard.0, wait_ms) };
        if wait != WAIT_OBJECT_0 {
            unsafe {
                CancelIo(handle.0);
            }
            break;
        }
        if unsafe { GetOverlappedResult(handle.0, &mut ov, &mut read_bytes, 0) } == 0
            || read_bytes == 0
        {
            break;
        }
        out.extend_from_slice(&buf[..read_bytes as usize]);
        if out.len() >= 16384 {
            break;
        }
    }

    String::from_utf8_lossy(&out).into_owned()
}

#[cfg(windows)]
pub fn send_zpl(path: &str, zpl: &str) -> Result<usize, String> {
    let handle = open_usb_device(path)?;
    overlapped_write(&handle, zpl.as_bytes(), 3000)
}

#[cfg(windows)]
pub fn query_printer(path: &str) -> Result<PrinterStatus, String> {
    let handle = open_usb_device(path)?;

    overlapped_write(&handle, b"~HI", 1500)?;
    let hi = overlapped_read_all(&handle, 800, 150);

    overlapped_write(&handle, b"~HS", 1500)?;
    let hs = overlapped_read_all(&handle, 800, 150);

    overlapped_write(&handle, b"^XA^HH^XZ", 1500)?;
    let hh = overlapped_read_all(&handle, 1000, 200);

    Ok(parse_printer_responses(path, &hi, &hs, &hh))
}

#[cfg(target_os = "linux")]
pub fn discover_printers() -> Vec<PrinterDevice> {
    let mut devices = Vec::new();
    let Ok(entries) = std::fs::read_dir("/dev/usb") else {
        return devices;
    };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if !name.starts_with("lp") {
            continue;
        }
        let dev_path = format!("/dev/usb/{name}");
        let sys_base = format!("/sys/class/usbmisc/{name}/device/..");
        let vendor = std::fs::read_to_string(format!("{sys_base}/idVendor"))
            .unwrap_or_default()
            .trim()
            .to_ascii_lowercase();
        let serial = std::fs::read_to_string(format!("{sys_base}/serial"))
            .unwrap_or_default()
            .trim()
            .to_string();
        let is_zebra = vendor == "0a5f";
        devices.push(PrinterDevice {
            path: dev_path,
            is_zebra,
            serial,
        });
    }
    devices.sort_by(|a, b| b.is_zebra.cmp(&a.is_zebra).then(a.path.cmp(&b.path)));
    devices
}

#[cfg(target_os = "linux")]
mod linux_usblp {
    use std::ffi::{c_int, c_short, c_void, CString};
    use std::time::{Duration, Instant};

    const O_RDWR: c_int = 2;
    const O_NONBLOCK: c_int = 0x800;
    const POLLIN: c_short = 0x001;
    const POLLOUT: c_short = 0x004;

    #[repr(C)]
    struct PollFd {
        fd: c_int,
        events: c_short,
        revents: c_short,
    }

    extern "C" {
        fn open(path: *const std::ffi::c_char, flags: c_int, ...) -> c_int;
        fn close(fd: c_int) -> c_int;
        fn read(fd: c_int, buf: *mut c_void, count: usize) -> isize;
        fn write(fd: c_int, buf: *const c_void, count: usize) -> isize;
        fn poll(fds: *mut PollFd, nfds: usize, timeout: c_int) -> c_int;
    }

    pub struct Fd(pub c_int);
    impl Drop for Fd {
        fn drop(&mut self) {
            if self.0 >= 0 {
                unsafe {
                    close(self.0);
                }
            }
        }
    }

    pub fn open_lp(path: &str) -> Result<Fd, String> {
        let cpath = CString::new(path).map_err(|_| "Invalid device path".to_string())?;
        let fd = unsafe { open(cpath.as_ptr(), O_RDWR | O_NONBLOCK) };
        if fd < 0 {
            return Err(format!(
                "Could not open {path}: {}",
                std::io::Error::last_os_error()
            ));
        }
        Ok(Fd(fd))
    }

    pub fn write_all(fd: &Fd, data: &[u8], timeout_ms: u64) -> Result<usize, String> {
        let deadline = Instant::now() + Duration::from_millis(timeout_ms);
        let mut off = 0;
        while off < data.len() {
            let rem = deadline.saturating_duration_since(Instant::now());
            if rem.is_zero() {
                return Err("Timed out writing to USB printer".to_string());
            }
            let mut pfd = PollFd {
                fd: fd.0,
                events: POLLOUT,
                revents: 0,
            };
            let pr = unsafe { poll(&mut pfd, 1, rem.as_millis().min(500) as c_int) };
            if pr <= 0 {
                continue;
            }
            let n = unsafe {
                write(
                    fd.0,
                    data[off..].as_ptr() as *const c_void,
                    data.len() - off,
                )
            };
            if n > 0 {
                off += n as usize;
            } else if n < 0 {
                let err = std::io::Error::last_os_error();
                if err.kind() != std::io::ErrorKind::WouldBlock
                    && err.kind() != std::io::ErrorKind::Interrupted
                {
                    return Err(format!("USB write failed: {err}"));
                }
            }
        }
        Ok(off)
    }

    pub fn read_all(fd: &Fd, first_ms: i32, idle_ms: i32) -> String {
        let mut out = Vec::new();
        let mut buf = [0u8; 4096];
        loop {
            let wait = if out.is_empty() { first_ms } else { idle_ms };
            let mut pfd = PollFd {
                fd: fd.0,
                events: POLLIN,
                revents: 0,
            };
            let pr = unsafe { poll(&mut pfd, 1, wait) };
            if pr <= 0 {
                break;
            }
            let n = unsafe { read(fd.0, buf.as_mut_ptr() as *mut c_void, buf.len()) };
            if n <= 0 {
                break;
            }
            out.extend_from_slice(&buf[..n as usize]);
            if out.len() >= 16384 {
                break;
            }
        }
        String::from_utf8_lossy(&out).into_owned()
    }
}

#[cfg(target_os = "linux")]
pub fn send_zpl(path: &str, zpl: &str) -> Result<usize, String> {
    let fd = linux_usblp::open_lp(path)?;
    linux_usblp::write_all(&fd, zpl.as_bytes(), 3000)
}

#[cfg(target_os = "linux")]
pub fn query_printer(path: &str) -> Result<PrinterStatus, String> {
    let fd = linux_usblp::open_lp(path)?;
    linux_usblp::write_all(&fd, b"~HI", 1500)?;
    let hi = linux_usblp::read_all(&fd, 800, 150);
    linux_usblp::write_all(&fd, b"~HS", 1500)?;
    let hs = linux_usblp::read_all(&fd, 800, 150);
    linux_usblp::write_all(&fd, b"^XA^HH^XZ", 1500)?;
    let hh = linux_usblp::read_all(&fd, 1000, 200);
    Ok(parse_printer_responses(path, &hi, &hs, &hh))
}

/// Discovers and queries all attached Zebra USBPRINT, ORGBRO USB Serial, and ORGBRO Bluetooth printers.
/// When `cached_bt_orgbro` answers directly and `force_bt_scan` is false, skips the slower radio inquiry.
pub fn discover_all_printers(
    cached_bt_orgbro: Option<&str>,
    force_bt_scan: bool,
) -> Vec<PrinterStatus> {
    let mut found = Vec::new();
    for dev in discover_printers() {
        if let Ok(status) = query_printer(&dev.path) {
            found.push(status);
        }
    }
    for dev in crate::orgbro::discover_orgbro_printers() {
        if let Ok(status) = crate::orgbro::query_orgbro_printer(&dev.path) {
            found.push(status);
        }
    }

    let mut bt_found_cached = false;
    let cached_addr = cached_bt_orgbro.and_then(crate::orgbro::parse_bt_addr);
    if let Some(addr) = cached_addr {
        if let Ok(status) = crate::orgbro::query_orgbro_bluetooth(addr) {
            found.push(status);
            bt_found_cached = true;
        }
    }

    if !bt_found_cached || force_bt_scan {
        for addr in crate::orgbro::discover_orgbro_bluetooth(None) {
            if cached_addr == Some(addr) && bt_found_cached {
                continue;
            }
            if let Ok(status) = crate::orgbro::query_orgbro_bluetooth(addr) {
                found.push(status);
            }
        }
    }
    found
}

pub fn parse_printer_responses(path: &str, hi: &str, hs: &str, hh: &str) -> PrinterStatus {
    let mut status = PrinterStatus {
        kind: PrinterKind::ZebraZpl,
        path: path.to_string(),
        model: "Zebra ZPL Printer".to_string(),
        firmware: String::new(),
        dpmm: 8,
        dpi: 203,
        print_width_dots: 832,
        label_length_dots: 1218,
        darkness: "+15".to_string(),
        paper_out: false,
        paused: false,
        head_open: false,
        ribbon_out: false,
    };

    // Parse ~HI: STX LP2844-Z,V45.11.7Z   ,8,8192KB ETX
    let hi_clean: String = hi
        .chars()
        .filter(|&c| !c.is_control() || c == '\n')
        .collect();
    if let Some(first_line) = hi_clean.lines().find(|l| l.contains(',')) {
        let parts: Vec<&str> = first_line.split(',').map(|s| s.trim()).collect();
        if !parts.is_empty() && !parts[0].is_empty() {
            status.model = parts[0].to_string();
        }
        if parts.len() >= 2 && !parts[1].is_empty() {
            status.firmware = parts[1].to_string();
        }
        if parts.len() >= 3 {
            if let Ok(dpmm) = parts[2].parse::<u32>() {
                status.dpmm = dpmm;
                status.dpi = match dpmm {
                    6 => 152,
                    8 => 203,
                    12 => 300,
                    24 => 600,
                    other => (other as f32 * 25.4).round() as u32,
                };
            }
        }
    }

    // Parse ~HS:
    // Line 1: aaa,b,c,dddd,eee,f,g,h,iii,j,k,l
    //   b = paper out (1), c = pause (1), dddd = label length in dots
    // Line 2: mmm,n,o,p,q,r,s,t,uuuuuuuu,v,www
    //   o = head up (1), p = ribbon out (1)
    let hs_lines: Vec<String> = hs
        .lines()
        .map(|l| {
            l.chars()
                .filter(|&c| !c.is_control())
                .collect::<String>()
                .trim()
                .to_string()
        })
        .filter(|l| l.contains(','))
        .collect();

    if let Some(line1) = hs_lines.first() {
        let f: Vec<&str> = line1.split(',').map(|s| s.trim()).collect();
        if f.len() >= 4 {
            status.paper_out = f[1] == "1";
            status.paused = f[2] == "1";
            if let Ok(len) = f[3].parse::<u32>() {
                if len >= 100 {
                    status.label_length_dots = len;
                }
            }
        }
    }
    if let Some(line2) = hs_lines.get(1) {
        let f: Vec<&str> = line2.split(',').map(|s| s.trim()).collect();
        if f.len() >= 4 {
            status.head_open = f[2] == "1";
            status.ribbon_out = f[3] == "1";
        }
    }

    // Parse ^HH lines for resolution / print width / darkness / label length
    for raw_line in hh.lines() {
        let line: String = raw_line.chars().filter(|&c| !c.is_control()).collect();
        let trimmed = line.trim();
        if trimmed.ends_with("DARKNESS") {
            if let Some(val) = trimmed.split_whitespace().next() {
                status.darkness = val.to_string();
            }
        } else if trimmed.ends_with("RESOLUTION") {
            if let Some(val) = trimmed.split_whitespace().next() {
                if let Ok(dots) = val.parse::<u32>() {
                    if (200..=4000).contains(&dots) {
                        status.print_width_dots = dots;
                    }
                }
            }
        } else if trimmed.ends_with("LABEL LENGTH") {
            if let Some(val) = trimmed.split_whitespace().next() {
                if let Ok(len) = val.parse::<u32>() {
                    if len >= 100 {
                        status.label_length_dots = len;
                    }
                }
            }
        }
    }

    status
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_real_lp2844z_responses() {
        let hi = "\x02LP2844-Z,V45.11.7Z   ,8,8192KB\x03\r\n";
        let hs = "\x02014,0,0,1252,000,0,0,0,000,0,0,0\x03\r\n\x02000,0,0,0,0,2,6,0,00000000,1,000\x03\r\n\x021234,0\x03\r\n";
        let hh = "  +15                 DARKNESS\r\n  1252                LABEL LENGTH\r\n  832 8/MM FULL       RESOLUTION\r\n";

        let s = parse_printer_responses("\\\\?\\usb#vid_0a5f", hi, hs, hh);
        assert_eq!(s.model, "LP2844-Z");
        assert_eq!(s.firmware, "V45.11.7Z");
        assert_eq!(s.dpmm, 8);
        assert_eq!(s.dpi, 203);
        assert_eq!(s.print_width_dots, 832);
        assert_eq!(s.label_length_dots, 1252);
        assert_eq!(s.darkness, "+15");
        assert!(s.is_ready());
        assert_eq!(s.state_summary(), "Ready");
    }

    #[test]
    fn parses_paper_out_and_head_open() {
        let hs = "014,1,0,1252,000,0,0,0,000,0,0,0\r\n000,0,1,0,0,2,6,0,00000000,1,000\r\n";
        let s = parse_printer_responses("p", "", hs, "");
        assert!(s.paper_out);
        assert!(s.head_open);
        assert!(!s.is_ready());
        assert_eq!(s.state_summary(), "Head Open");
    }

    #[test]
    #[ignore]
    fn live_usb_probe_real_zebra() {
        let devices = discover_printers();
        assert!(!devices.is_empty(), "expected at least one USBPRINT device");
        assert!(devices[0].is_zebra, "expected Zebra VID_0A5F first: {:?}", devices);
        let status = query_printer(&devices[0].path).expect("query_printer failed");
        assert!(status.model.contains("2844"), "unexpected model: {:?}", status);
        assert_eq!(status.dpi, 203);
        assert!(status.label_length_dots > 400);
    }
}
