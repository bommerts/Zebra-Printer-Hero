use std::collections::HashSet;
use std::ffi::c_void;
use std::ptr;

use crate::win32::*;

const OL_FOLDER_CONTACTS: i32 = 10;
const OL_CONTACT_CLASS: i32 = 40;
/// Hard safety cap when importing contacts from Outlook.
const MAX_OUTLOOK_CONTACTS: usize = 2000;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OutlookContact {
    pub display_name: String,
    pub company: String,
    pub address: String,
    pub source_folder: String,
}

impl OutlookContact {
    pub fn formatted_label_text(&self) -> String {
        let mut lines = Vec::new();
        let name = self.display_name.trim();
        if !name.is_empty() {
            lines.push(name.to_string());
        }
        let company = self.company.trim();
        if !company.is_empty() && !company.eq_ignore_ascii_case(name) {
            // Only prepend company if not already inside the address block
            let addr_lower = self.address.to_ascii_lowercase();
            if !addr_lower.contains(&company.to_ascii_lowercase()) {
                lines.push(company.to_string());
            }
        }
        for line in self.address.lines() {
            let t = line.trim();
            if !t.is_empty() {
                lines.push(t.to_string());
            }
        }
        lines.join("\n")
    }
}

struct ComGuard {
    active: bool,
}

impl ComGuard {
    fn init_sta() -> Self {
        let hr = unsafe { CoInitializeEx(ptr::null_mut(), COINIT_APARTMENTTHREADED) };
        // S_OK (0) or S_FALSE (1) both require a matching CoUninitialize
        Self {
            active: hr == 0 || hr == 1,
        }
    }
}

impl Drop for ComGuard {
    fn drop(&mut self) {
        if self.active {
            unsafe {
                CoUninitialize();
            }
        }
    }
}

struct DispatchObj(*mut IDispatch);

impl Drop for DispatchObj {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                let vtbl = (*self.0).vtbl;
                ((*vtbl).base.Release)(self.0 as *mut c_void);
            }
        }
    }
}

struct VariantGuard(VARIANT);

impl VariantGuard {
    fn new() -> Self {
        let mut v = VARIANT::default();
        unsafe {
            VariantInit(&mut v);
        }
        Self(v)
    }

    fn as_i32(&self) -> Option<i32> {
        if self.0.vt == VT_I4 {
            Some(self.0.data[0] as i32)
        } else {
            None
        }
    }

    fn as_string(&self) -> Option<String> {
        if self.0.vt == VT_BSTR {
            let bstr = self.0.data[0] as BSTR;
            if bstr.is_null() {
                return Some(String::new());
            }
            unsafe {
                let len = SysStringLen(bstr) as usize;
                let slice = std::slice::from_raw_parts(bstr, len);
                Some(String::from_utf16_lossy(slice))
            }
        } else {
            None
        }
    }

    fn into_dispatch(mut self) -> Option<DispatchObj> {
        if self.0.vt == VT_DISPATCH {
            let ptr = self.0.data[0] as *mut IDispatch;
            if !ptr.is_null() {
                // Transfer ownership out of VARIANT so Drop does not release it
                self.0.vt = VT_EMPTY;
                self.0.data = [0, 0];
                return Some(DispatchObj(ptr));
            }
        }
        None
    }
}

impl Drop for VariantGuard {
    fn drop(&mut self) {
        unsafe {
            VariantClear(&mut self.0);
        }
    }
}

impl DispatchObj {
    fn get_dispid(&self, name: &str) -> Result<DISPID, HRESULT> {
        let wide = to_wide(name);
        let mut name_ptr = wide.as_ptr();
        let mut dispid: DISPID = 0;
        let hr = unsafe {
            let vtbl = (*self.0).vtbl;
            ((*vtbl).GetIDsOfNames)(
                self.0 as *mut c_void,
                &IID_NULL,
                &mut name_ptr,
                1,
                LOCALE_USER_DEFAULT,
                &mut dispid,
            )
        };
        if hr < 0 {
            Err(hr)
        } else {
            Ok(dispid)
        }
    }

    fn invoke(&self, name: &str, flags: WORD, args: &mut [VARIANT]) -> Result<VariantGuard, HRESULT> {
        let dispid = self.get_dispid(name)?;
        let mut dp = DISPPARAMS {
            rgvarg: if args.is_empty() {
                ptr::null_mut()
            } else {
                args.as_mut_ptr()
            },
            rgdispidNamedArgs: ptr::null_mut(),
            cArgs: args.len() as UINT,
            cNamedArgs: 0,
        };
        let mut result = VariantGuard::new();
        let hr = unsafe {
            let vtbl = (*self.0).vtbl;
            ((*vtbl).Invoke)(
                self.0 as *mut c_void,
                dispid,
                &IID_NULL,
                LOCALE_USER_DEFAULT,
                flags,
                &mut dp,
                &mut result.0,
                ptr::null_mut(),
                ptr::null_mut(),
            )
        };
        if hr < 0 {
            Err(hr)
        } else {
            Ok(result)
        }
    }

    fn get_prop(&self, name: &str) -> Result<VariantGuard, HRESULT> {
        self.invoke(name, DISPATCH_PROPERTYGET, &mut [])
    }

    fn get_string(&self, name: &str) -> String {
        self.get_prop(name)
            .ok()
            .and_then(|v| v.as_string())
            .unwrap_or_default()
    }

    fn get_i32(&self, name: &str) -> Option<i32> {
        self.get_prop(name).ok().and_then(|v| v.as_i32())
    }

    fn call_str(&self, name: &str, arg: &str) -> Result<VariantGuard, HRESULT> {
        let w = to_wide(arg);
        let bstr = unsafe { SysAllocString(w.as_ptr()) };
        let mut v = VARIANT {
            vt: VT_BSTR,
            reserved1: 0,
            reserved2: 0,
            reserved3: 0,
            data: [bstr as usize, 0],
        };
        let res = self.invoke(name, DISPATCH_METHOD | DISPATCH_PROPERTYGET, std::slice::from_mut(&mut v));
        unsafe {
            SysFreeString(bstr);
        }
        res
    }

    fn call_i32(&self, name: &str, arg: i32) -> Result<VariantGuard, HRESULT> {
        let mut v = VARIANT {
            vt: VT_I4,
            reserved1: 0,
            reserved2: 0,
            reserved3: 0,
            data: [arg as u32 as usize, 0],
        };
        self.invoke(
            name,
            DISPATCH_METHOD | DISPATCH_PROPERTYGET,
            std::slice::from_mut(&mut v),
        )
    }
}

fn connect_outlook() -> Result<DispatchObj, String> {
    let prog_id = to_wide("Outlook.Application");
    let mut clsid = IID_NULL;
    let hr = unsafe { CLSIDFromProgID(prog_id.as_ptr(), &mut clsid) };
    if hr < 0 {
        return Err(
            "Classic Outlook was not found on this PC (New Outlook does not expose local COM contacts)."
                .to_string(),
        );
    }

    // Prefer already-running Outlook instance first
    let mut unk: *mut c_void = ptr::null_mut();
    let hr_active = unsafe { GetActiveObject(&clsid, ptr::null_mut(), &mut unk) };
    if hr_active >= 0 && !unk.is_null() {
        let mut disp: *mut c_void = ptr::null_mut();
        let hr_qi = unsafe {
            let vtbl = *(unk as *const *const IUnknownVtbl);
            let q = ((*vtbl).QueryInterface)(unk, &IID_IDISPATCH, &mut disp);
            ((*vtbl).Release)(unk);
            q
        };
        if hr_qi >= 0 && !disp.is_null() {
            return Ok(DispatchObj(disp as *mut IDispatch));
        }
    }

    // Fallback: start/attach via CoCreateInstance
    let mut disp: *mut c_void = ptr::null_mut();
    let hr_create = unsafe {
        CoCreateInstance(
            &clsid,
            ptr::null_mut(),
            CLSCTX_LOCAL_SERVER,
            &IID_IDISPATCH,
            &mut disp,
        )
    };
    if hr_create < 0 || disp.is_null() {
        return Err(
            "Could not connect to Classic Outlook. Open Classic Outlook and click Refresh."
                .to_string(),
        );
    }
    Ok(DispatchObj(disp as *mut IDispatch))
}

fn collect_contacts_from_folder(
    folder: &DispatchObj,
    source_label: &str,
    out: &mut Vec<OutlookContact>,
    seen: &mut HashSet<String>,
    depth: u32,
) {
    if out.len() >= MAX_OUTLOOK_CONTACTS || depth > 2 {
        return;
    }

    if let Ok(items_v) = folder.get_prop("Items") {
        if let Some(items) = items_v.into_dispatch() {
            let count = items.get_i32("Count").unwrap_or(0);
            for i in 1..=count {
                if out.len() >= MAX_OUTLOOK_CONTACTS {
                    break;
                }
                let Ok(item_v) = items.call_i32("Item", i) else {
                    continue;
                };
                let Some(item) = item_v.into_dispatch() else {
                    continue;
                };
                if item.get_i32("Class") != Some(OL_CONTACT_CLASS) {
                    continue;
                }

                // Read postal and name fields only (never triggers Outlook email guard prompts)
                let mailing = clean_multiline(&item.get_string("MailingAddress"));
                let home = clean_multiline(&item.get_string("HomeAddress"));
                let business = clean_multiline(&item.get_string("BusinessAddress"));
                let other = clean_multiline(&item.get_string("OtherAddress"));

                let address = if !mailing.is_empty() {
                    mailing
                } else if !home.is_empty() {
                    home
                } else if !business.is_empty() {
                    business
                } else if !other.is_empty() {
                    other
                } else {
                    continue;
                };

                let full_name = item.get_string("FullName").trim().to_string();
                let company = item.get_string("CompanyName").trim().to_string();
                let file_as = item.get_string("FileAs").trim().to_string();

                let display_name = if !full_name.is_empty() {
                    full_name
                } else if !company.is_empty() {
                    company.clone()
                } else if !file_as.is_empty() {
                    file_as
                } else {
                    address
                        .lines()
                        .next()
                        .unwrap_or("Contact")
                        .trim()
                        .to_string()
                };

                let key = format!(
                    "{}|{}",
                    display_name.to_ascii_lowercase(),
                    address.to_ascii_lowercase()
                );
                if seen.insert(key) {
                    out.push(OutlookContact {
                        display_name,
                        company,
                        address,
                        source_folder: source_label.to_string(),
                    });
                }
            }
        }
    }

    // Also inspect immediate contact subfolders (e.g., personal / business groups)
    if let Ok(subs_v) = folder.get_prop("Folders") {
        if let Some(subs) = subs_v.into_dispatch() {
            let sub_count = subs.get_i32("Count").unwrap_or(0);
            for i in 1..=sub_count {
                if out.len() >= MAX_OUTLOOK_CONTACTS {
                    break;
                }
                if let Ok(sub_v) = subs.call_i32("Item", i) {
                    if let Some(sub) = sub_v.into_dispatch() {
                        let sub_name = sub.get_string("Name");
                        let label = format!("{source_label} / {sub_name}");
                        collect_contacts_from_folder(&sub, &label, out, seen, depth + 1);
                    }
                }
            }
        }
    }
}

fn clean_multiline(raw: &str) -> String {
    raw.replace("\r\n", "\n")
        .replace('\r', "\n")
        .lines()
        .map(|l| l.trim())
        .filter(|l| !l.is_empty())
        .collect::<Vec<_>>()
        .join("\n")
}

/// Fetches contacts with postal addresses from Classic Outlook via COM Automation.
pub fn fetch_outlook_contacts() -> Result<Vec<OutlookContact>, String> {
    let _com = ComGuard::init_sta();
    let app = connect_outlook()?;
    let ns = app
        .call_str("GetNamespace", "MAPI")
        .ok()
        .and_then(|v| v.into_dispatch())
        .ok_or_else(|| "Could not access Outlook MAPI namespace.".to_string())?;

    let mut contacts = Vec::new();
    let mut seen = HashSet::new();

    let mut found_store_folder = false;
    if let Ok(stores_v) = ns.get_prop("Stores") {
        if let Some(stores) = stores_v.into_dispatch() {
            let count = stores.get_i32("Count").unwrap_or(0);
            for i in 1..=count {
                if let Ok(store_v) = stores.call_i32("Item", i) {
                    if let Some(store) = store_v.into_dispatch() {
                        let store_name = store.get_string("DisplayName");
                        if let Ok(folder_v) = store.call_i32("GetDefaultFolder", OL_FOLDER_CONTACTS)
                        {
                            if let Some(folder) = folder_v.into_dispatch() {
                                found_store_folder = true;
                                collect_contacts_from_folder(
                                    &folder,
                                    &store_name,
                                    &mut contacts,
                                    &mut seen,
                                    0,
                                );
                            }
                        }
                    }
                }
            }
        }
    }

    if !found_store_folder {
        if let Ok(folder_v) = ns.call_i32("GetDefaultFolder", OL_FOLDER_CONTACTS) {
            if let Some(folder) = folder_v.into_dispatch() {
                collect_contacts_from_folder(&folder, "Contacts", &mut contacts, &mut seen, 0);
            }
        }
    }

    contacts.sort_by(|a, b| {
        a.display_name
            .to_ascii_lowercase()
            .cmp(&b.display_name.to_ascii_lowercase())
    });
    Ok(contacts)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_contact_label_text_cleanly() {
        let c = OutlookContact {
            display_name: "Eric Guckian".to_string(),
            company: String::new(),
            address: "6412 Bolton Rd\nAlpena, MI 49707".to_string(),
            source_folder: "Contacts".to_string(),
        };
        assert_eq!(
            c.formatted_label_text(),
            "Eric Guckian\n6412 Bolton Rd\nAlpena, MI 49707"
        );
    }

    #[test]
    #[ignore]
    fn live_outlook_contacts_fetch() {
        let contacts = fetch_outlook_contacts().expect("fetch_outlook_contacts failed");
        assert!(
            !contacts.is_empty(),
            "expected at least one Outlook contact with a mailing address"
        );
    }
}
