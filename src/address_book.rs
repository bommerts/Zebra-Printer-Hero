use std::collections::VecDeque;
use std::mem;
use std::ptr;
use std::sync::{Arc, Mutex};
use std::thread;

use crate::outlook::{fetch_outlook_contacts, OutlookContact};
use crate::settings::{save_settings, AppSettings};
use crate::theme::*;
use crate::win32::*;

const WM_APP_OUTLOOK_DONE: UINT = WM_APP + 20;

const ID_TAB_RECIPIENTS: usize = 301;
const ID_TAB_RETURNS: usize = 302;
const ID_TAB_OUTLOOK: usize = 303;
const ID_EDIT_SEARCH: usize = 304;
const ID_BTN_REFRESH_OUTLOOK: usize = 305;
const ID_LIST_ENTRIES: usize = 306;
const ID_EDIT_NAME: usize = 307;
const ID_EDIT_ADDR: usize = 308;
const ID_BTN_NEW: usize = 309;
const ID_BTN_SAVE: usize = 310;
const ID_BTN_DELETE: usize = 311;
const ID_BTN_GRAB_CURRENT: usize = 312;
const ID_BTN_USE_PRIMARY: usize = 313;
const ID_BTN_USE_SECONDARY: usize = 314;
const ID_BTN_CLOSE: usize = 315;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum BookTab {
    Recipients,
    Returns,
    Outlook,
}

#[derive(Clone, Debug)]
pub enum BookSelection {
    None,
    UseRecipient(String),
    UseReturn(String),
}

struct OutlookResult {
    contacts: Result<Vec<OutlookContact>, String>,
}

struct DialogState {
    hwnd: HWND,
    dpi: u32,
    palette: ThemePalette,
    tab: BookTab,
    settings: AppSettings,
    current_recipient: String,
    current_return: String,
    outlook_contacts: Vec<OutlookContact>,
    outlook_loaded: bool,
    outlook_loading: bool,
    status_text: String,
    status_is_error: bool,
    filtered_indices: Vec<usize>,
    selected_entry_idx: Option<usize>,
    selection: BookSelection,
    closed: bool,
    bg_queue: Arc<Mutex<VecDeque<OutlookResult>>>,

    // Controls
    btn_tab_recip: HWND,
    btn_tab_ret: HWND,
    btn_tab_outlook: HWND,
    edit_search: HWND,
    btn_refresh_outlook: HWND,
    list_entries: HWND,
    lbl_name: HWND,
    edit_name: HWND,
    lbl_addr: HWND,
    edit_addr: HWND,
    btn_new: HWND,
    btn_save: HWND,
    btn_delete: HWND,
    btn_grab: HWND,
    btn_use_primary: HWND,
    btn_use_secondary: HWND,
    btn_close: HWND,

    header_rect: RECT,
    status_rect: RECT,

    font_ui: HFONT,
    font_bold: HFONT,
    font_small: HFONT,
    brush_bg: HBRUSH,
    brush_surface: HBRUSH,
}

impl DialogState {
    fn scale(&self, px: i32) -> i32 {
        scale_dpi(px, self.dpi)
    }

    fn update_tab_labels(&self) {
        set_window_text(
            self.btn_tab_recip,
            &format!("Recipients ({})", self.settings.saved_recipients.len()),
        );
        set_window_text(
            self.btn_tab_ret,
            &format!("Return Addresses ({})", self.settings.saved_returns.len()),
        );
        let ol_label = if self.outlook_loaded {
            format!("Outlook Contacts ({})", self.outlook_contacts.len())
        } else {
            "Outlook Contacts".to_string()
        };
        set_window_text(self.btn_tab_outlook, &ol_label);
        unsafe {
            InvalidateRect(self.btn_tab_recip, ptr::null(), 0);
            InvalidateRect(self.btn_tab_ret, ptr::null(), 0);
            InvalidateRect(self.btn_tab_outlook, ptr::null(), 0);
        }
    }

    fn set_status(&mut self, msg: &str, is_error: bool) {
        self.status_text = msg.to_string();
        self.status_is_error = is_error;
        unsafe {
            InvalidateRect(self.hwnd, &self.status_rect, 0);
        }
    }

    fn switch_tab(&mut self, tab: BookTab) {
        self.tab = tab;
        self.selected_entry_idx = None;
        set_window_text(self.edit_name, "");
        set_window_text(self.edit_addr, "");

        match tab {
            BookTab::Recipients => {
                set_window_text(self.btn_use_primary, "Use as Recipient");
                set_window_text(self.btn_use_secondary, "Use as Return");
                set_window_text(self.btn_new, "New");
                set_window_text(self.btn_save, "Save");
                set_window_text(self.btn_delete, "Delete");
                set_window_text(self.btn_grab, "Grab Current");
                self.set_status("Select an address or enter one on the right and click Save.", false);
            }
            BookTab::Returns => {
                set_window_text(self.btn_use_primary, "Use as Return");
                set_window_text(self.btn_use_secondary, "Use as Recipient");
                set_window_text(self.btn_new, "New");
                set_window_text(self.btn_save, "Save");
                set_window_text(self.btn_delete, "Delete");
                set_window_text(self.btn_grab, "Grab Current");
                self.set_status("Manage saved return addresses for one-click reuse.", false);
            }
            BookTab::Outlook => {
                set_window_text(self.btn_use_primary, "Use as Recipient");
                set_window_text(self.btn_use_secondary, "Use as Return");
                set_window_text(self.btn_new, "Save to Recipients");
                set_window_text(self.btn_save, "Save to Returns");
                set_window_text(self.btn_delete, "Delete");
                set_window_text(self.btn_grab, "Grab Current");
                if !self.outlook_loaded && !self.outlook_loading {
                    self.start_outlook_load();
                } else if self.outlook_loaded {
                    self.set_status(
                        &format!(
                            "Showing {} Outlook contacts with mailing addresses. Double-click to use.",
                            self.outlook_contacts.len()
                        ),
                        false,
                    );
                }
            }
        }

        self.update_tab_labels();
        self.layout_controls();
        self.rebuild_list();
    }

    fn start_outlook_load(&mut self) {
        if self.outlook_loading {
            return;
        }
        self.outlook_loading = true;
        self.set_status("Connecting to Classic Outlook to load contacts...", false);
        unsafe {
            EnableWindow(self.btn_refresh_outlook, 0);
            InvalidateRect(self.btn_refresh_outlook, ptr::null(), 0);
        }

        let hwnd_raw = self.hwnd as usize;
        let q = Arc::clone(&self.bg_queue);
        thread::spawn(move || {
            let res = fetch_outlook_contacts();
            if let Ok(mut guard) = q.lock() {
                guard.push_back(OutlookResult { contacts: res });
            }
            unsafe {
                PostMessageW(hwnd_raw as HWND, WM_APP_OUTLOOK_DONE, 0, 0);
            }
        });
    }

    fn rebuild_list(&mut self) {
        let query = get_window_text(self.edit_search).trim().to_ascii_lowercase();
        self.filtered_indices.clear();

        unsafe {
            SendMessageW(self.list_entries, LB_RESETCONTENT, 0, 0);
            match self.tab {
                BookTab::Recipients => {
                    for (i, e) in self.settings.saved_recipients.iter().enumerate() {
                        if matches_query(&query, &e.name, "", &e.address) {
                            self.filtered_indices.push(i);
                            let w = to_wide(&e.summary_line());
                            SendMessageW(self.list_entries, LB_ADDSTRING, 0, w.as_ptr() as LPARAM);
                        }
                    }
                }
                BookTab::Returns => {
                    for (i, e) in self.settings.saved_returns.iter().enumerate() {
                        if matches_query(&query, &e.name, "", &e.address) {
                            self.filtered_indices.push(i);
                            let w = to_wide(&e.summary_line());
                            SendMessageW(self.list_entries, LB_ADDSTRING, 0, w.as_ptr() as LPARAM);
                        }
                    }
                }
                BookTab::Outlook => {
                    for (i, c) in self.outlook_contacts.iter().enumerate() {
                        if matches_query(&query, &c.display_name, &c.company, &c.address) {
                            self.filtered_indices.push(i);
                            let city_hint = c
                                .address
                                .lines()
                                .last()
                                .unwrap_or("")
                                .trim();
                            let label = if city_hint.is_empty() {
                                c.display_name.clone()
                            } else {
                                format!("{}  -  {}", c.display_name, city_hint)
                            };
                            let w = to_wide(&label);
                            SendMessageW(self.list_entries, LB_ADDSTRING, 0, w.as_ptr() as LPARAM);
                        }
                    }
                }
            }
        }

        if !self.filtered_indices.is_empty() {
            unsafe {
                SendMessageW(self.list_entries, LB_SETCURSEL, 0, 0);
            }
            self.on_list_select();
        } else {
            self.selected_entry_idx = None;
            self.update_buttons();
        }
    }

    fn on_list_select(&mut self) {
        let sel = unsafe { SendMessageW(self.list_entries, LB_GETCURSEL, 0, 0) };
        if sel < 0 {
            self.selected_entry_idx = None;
            self.update_buttons();
            return;
        }
        let Some(&real_idx) = self.filtered_indices.get(sel as usize) else {
            return;
        };
        self.selected_entry_idx = Some(real_idx);

        match self.tab {
            BookTab::Recipients => {
                if let Some(e) = self.settings.saved_recipients.get(real_idx) {
                    set_window_text(self.edit_name, &e.name);
                    set_window_text(self.edit_addr, &e.address);
                }
            }
            BookTab::Returns => {
                if let Some(e) = self.settings.saved_returns.get(real_idx) {
                    set_window_text(self.edit_name, &e.name);
                    set_window_text(self.edit_addr, &e.address);
                }
            }
            BookTab::Outlook => {
                if let Some(c) = self.outlook_contacts.get(real_idx) {
                    set_window_text(self.edit_name, &c.display_name);
                    set_window_text(self.edit_addr, &c.formatted_label_text());
                }
            }
        }
        self.update_buttons();
    }

    fn update_buttons(&self) {
        let has_addr = !get_window_text(self.edit_addr).trim().is_empty();
        let has_sel = self.selected_entry_idx.is_some();
        let is_outlook = self.tab == BookTab::Outlook;

        unsafe {
            EnableWindow(self.btn_use_primary, if has_addr { 1 } else { 0 });
            EnableWindow(self.btn_use_secondary, if has_addr { 1 } else { 0 });
            if is_outlook {
                EnableWindow(self.btn_new, if has_addr { 1 } else { 0 });
                EnableWindow(self.btn_save, if has_addr { 1 } else { 0 });
                EnableWindow(self.btn_refresh_outlook, if self.outlook_loading { 0 } else { 1 });
            } else {
                EnableWindow(self.btn_new, 1);
                EnableWindow(self.btn_save, if has_addr { 1 } else { 0 });
                EnableWindow(self.btn_delete, if has_sel { 1 } else { 0 });
                let cur_src = if self.tab == BookTab::Recipients {
                    &self.current_recipient
                } else {
                    &self.current_return
                };
                EnableWindow(self.btn_grab, if !cur_src.trim().is_empty() { 1 } else { 0 });
            }
            for b in [
                self.btn_use_primary,
                self.btn_use_secondary,
                self.btn_new,
                self.btn_save,
                self.btn_delete,
                self.btn_grab,
                self.btn_refresh_outlook,
            ] {
                InvalidateRect(b, ptr::null(), 0);
            }
        }
    }

    fn layout_controls(&mut self) {
        let mut rc = RECT::default();
        unsafe {
            GetClientRect(self.hwnd, &mut rc);
        }
        let w = rc.right - rc.left;
        let h = rc.bottom - rc.top;
        if w <= 0 || h <= 0 {
            return;
        }

        let pad = self.scale(14);
        let gap = self.scale(8);
        let header_h = self.scale(48);
        self.header_rect = RECT {
            left: 0,
            top: 0,
            right: w,
            bottom: header_h,
        };

        let tab_h = self.scale(30);
        let tab_y = (header_h - tab_h) / 2;
        let tab1_w = self.scale(145);
        let tab2_w = self.scale(175);
        let tab3_w = self.scale(185);
        unsafe {
            MoveWindow(self.btn_tab_recip, pad, tab_y, tab1_w, tab_h, 1);
            MoveWindow(self.btn_tab_ret, pad + tab1_w + gap, tab_y, tab2_w, tab_h, 1);
            MoveWindow(
                self.btn_tab_outlook,
                pad + tab1_w + tab2_w + gap * 2,
                tab_y,
                tab3_w,
                tab_h,
                1,
            );
        }

        let is_outlook = self.tab == BookTab::Outlook;
        let search_y = header_h + pad;
        let search_h = self.scale(28);
        let ref_w = self.scale(128);
        unsafe {
            if is_outlook {
                ShowWindow(self.btn_refresh_outlook, SW_SHOW);
                MoveWindow(
                    self.edit_search,
                    pad,
                    search_y,
                    w - pad * 2 - ref_w - gap,
                    search_h,
                    1,
                );
                MoveWindow(
                    self.btn_refresh_outlook,
                    w - pad - ref_w,
                    search_y,
                    ref_w,
                    search_h,
                    1,
                );
            } else {
                ShowWindow(self.btn_refresh_outlook, 0);
                MoveWindow(self.edit_search, pad, search_y, w - pad * 2, search_h, 1);
            }
        }

        let content_y = search_y + search_h + self.scale(10);
        let status_h = self.scale(24);
        let bottom_btn_h = self.scale(34);
        let bottom_y = h - pad - bottom_btn_h;
        self.status_rect = RECT {
            left: pad,
            top: bottom_y - status_h - self.scale(4),
            right: w - pad,
            bottom: bottom_y - self.scale(4),
        };
        let list_bottom = self.status_rect.top - gap;
        let content_h = (list_bottom - content_y).max(120);

        let left_w = ((w - pad * 3) * 46 / 100).clamp(self.scale(240), self.scale(360));
        let right_x = pad + left_w + pad;
        let right_w = (w - right_x - pad).max(self.scale(240));

        unsafe {
            MoveWindow(self.list_entries, pad, content_y, left_w, content_h, 1);

            let lbl_h = self.scale(20);
            let name_h = self.scale(28);
            let mut ry = content_y;
            MoveWindow(self.lbl_name, right_x, ry, right_w, lbl_h, 1);
            ry += lbl_h + self.scale(2);
            MoveWindow(self.edit_name, right_x, ry, right_w, name_h, 1);
            ry += name_h + self.scale(10);

            MoveWindow(self.lbl_addr, right_x, ry, right_w, lbl_h, 1);
            ry += lbl_h + self.scale(2);

            let mgmt_h = self.scale(30);
            let addr_h = (list_bottom - ry - mgmt_h - self.scale(10)).max(self.scale(90));
            MoveWindow(self.edit_addr, right_x, ry, right_w, addr_h, 1);

            let mgmt_y = list_bottom - mgmt_h;
            if is_outlook {
                ShowWindow(self.btn_delete, 0);
                ShowWindow(self.btn_grab, 0);
                let half = (right_w - gap) / 2;
                MoveWindow(self.btn_new, right_x, mgmt_y, half, mgmt_h, 1);
                MoveWindow(self.btn_save, right_x + half + gap, mgmt_y, right_w - half - gap, mgmt_h, 1);
            } else {
                ShowWindow(self.btn_delete, SW_SHOW);
                ShowWindow(self.btn_grab, SW_SHOW);
                let b_new = self.scale(58);
                let b_save = self.scale(66);
                let b_del = self.scale(68);
                let b_grab = (right_w - b_new - b_save - b_del - gap * 3).max(self.scale(84));
                let mut bx = right_x;
                MoveWindow(self.btn_new, bx, mgmt_y, b_new, mgmt_h, 1);
                bx += b_new + gap;
                MoveWindow(self.btn_save, bx, mgmt_y, b_save, mgmt_h, 1);
                bx += b_save + gap;
                MoveWindow(self.btn_delete, bx, mgmt_y, b_del, mgmt_h, 1);
                bx += b_del + gap;
                MoveWindow(self.btn_grab, bx, mgmt_y, b_grab, mgmt_h, 1);
            }

            // Bottom action buttons
            let close_w = self.scale(86);
            let sec_w = self.scale(136);
            let pri_w = self.scale(152);
            let close_x = w - pad - close_w;
            let sec_x = close_x - gap - sec_w;
            let pri_x = sec_x - gap - pri_w;
            MoveWindow(self.btn_use_primary, pri_x, bottom_y, pri_w, bottom_btn_h, 1);
            MoveWindow(self.btn_use_secondary, sec_x, bottom_y, sec_w, bottom_btn_h, 1);
            MoveWindow(self.btn_close, close_x, bottom_y, close_w, bottom_btn_h, 1);

            InvalidateRect(self.hwnd, ptr::null(), 1);
        }
    }

    fn paint(&self, hdc: HDC) {
        let mut client = RECT::default();
        unsafe {
            GetClientRect(self.hwnd, &mut client);
            FillRect(hdc, &client, self.brush_bg);

            // Top tab header bar
            let hbr = CreateSolidBrush(self.palette.header_bg);
            FillRect(hdc, &self.header_rect, hbr);
            DeleteObject(hbr);
            let pen = CreatePen(PS_SOLID, 1, self.palette.border);
            let old_p = SelectObject(hdc, pen);
            MoveToEx(hdc, self.header_rect.left, self.header_rect.bottom - 1, ptr::null_mut());
            LineTo(hdc, self.header_rect.right, self.header_rect.bottom - 1);
            SelectObject(hdc, old_p);
            DeleteObject(pen);

            // Status strip
            SetBkMode(hdc, TRANSPARENT);
            SetTextColor(
                hdc,
                if self.status_is_error {
                    self.palette.red
                } else {
                    self.palette.muted
                },
            );
            let old_f = SelectObject(hdc, self.font_small);
            let mut src = self.status_rect;
            let w = to_wide(&self.status_text);
            DrawTextW(
                hdc,
                w.as_ptr(),
                -1,
                &mut src,
                DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX | DT_END_ELLIPSIS,
            );
            SelectObject(hdc, old_f);
        }
    }
}

impl Drop for DialogState {
    fn drop(&mut self) {
        unsafe {
            if !self.font_ui.is_null() {
                DeleteObject(self.font_ui);
            }
            if !self.font_bold.is_null() {
                DeleteObject(self.font_bold);
            }
            if !self.font_small.is_null() {
                DeleteObject(self.font_small);
            }
            if !self.brush_bg.is_null() {
                DeleteObject(self.brush_bg);
            }
            if !self.brush_surface.is_null() {
                DeleteObject(self.brush_surface);
            }
        }
    }
}

fn matches_query(query: &str, name: &str, company: &str, addr: &str) -> bool {
    if query.is_empty() {
        return true;
    }
    name.to_ascii_lowercase().contains(query)
        || company.to_ascii_lowercase().contains(query)
        || addr.to_ascii_lowercase().contains(query)
}

unsafe fn get_dlg_state<'a>(hwnd: HWND) -> Option<&'a mut DialogState> {
    let p = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut DialogState;
    if p.is_null() { None } else { Some(&mut *p) }
}

unsafe extern "system" fn dlg_proc(
    hwnd: HWND,
    msg: UINT,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_GETMINMAXINFO => {
            if let Some(st) = get_dlg_state(hwnd) {
                let mmi = &mut *(lparam as *mut MINMAXINFO);
                mmi.ptMinTrackSize.x = st.scale(680);
                mmi.ptMinTrackSize.y = st.scale(480);
                return 0;
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_SIZE => {
            if let Some(st) = get_dlg_state(hwnd) {
                st.layout_controls();
            }
            0
        }
        WM_PAINT => {
            let mut ps = mem::zeroed::<PAINTSTRUCT>();
            let hdc = BeginPaint(hwnd, &mut ps);
            if let Some(st) = get_dlg_state(hwnd) {
                st.paint(hdc);
            }
            EndPaint(hwnd, &ps);
            0
        }
        WM_CTLCOLORSTATIC | WM_CTLCOLORBTN => {
            if let Some(st) = get_dlg_state(hwnd) {
                let hdc = wparam as HDC;
                SetBkMode(hdc, TRANSPARENT);
                SetTextColor(hdc, st.palette.text);
                return st.brush_bg as LRESULT;
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_CTLCOLOREDIT | WM_CTLCOLORLISTBOX => {
            if let Some(st) = get_dlg_state(hwnd) {
                let hdc = wparam as HDC;
                SetBkColor(hdc, st.palette.surface);
                SetTextColor(hdc, st.palette.text);
                return st.brush_surface as LRESULT;
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_DRAWITEM => {
            if let Some(st) = get_dlg_state(hwnd) {
                let dis = &*(lparam as *const DRAWITEMSTRUCT);
                let variant = match dis.CtlID as usize {
                    ID_BTN_USE_PRIMARY => ButtonVariant::Primary,
                    ID_TAB_RECIPIENTS => {
                        if st.tab == BookTab::Recipients {
                            ButtonVariant::TabActive
                        } else {
                            ButtonVariant::TabInactive
                        }
                    }
                    ID_TAB_RETURNS => {
                        if st.tab == BookTab::Returns {
                            ButtonVariant::TabActive
                        } else {
                            ButtonVariant::TabInactive
                        }
                    }
                    ID_TAB_OUTLOOK => {
                        if st.tab == BookTab::Outlook {
                            ButtonVariant::TabActive
                        } else {
                            ButtonVariant::TabInactive
                        }
                    }
                    _ => ButtonVariant::Secondary,
                };
                draw_styled_button(dis, variant, &st.palette, st.dpi, st.font_ui, st.font_bold);
                return 1;
            }
            0
        }
        WM_APP_OUTLOOK_DONE => {
            if let Some(st) = get_dlg_state(hwnd) {
                let items: Vec<OutlookResult> = match st.bg_queue.lock() {
                    Ok(mut q) => q.drain(..).collect(),
                    Err(_) => Vec::new(),
                };
                for res in items {
                    st.outlook_loading = false;
                    match res.contacts {
                        Ok(list) => {
                            let count = list.len();
                            st.outlook_contacts = list;
                            st.outlook_loaded = true;
                            st.update_tab_labels();
                            if st.tab == BookTab::Outlook {
                                st.rebuild_list();
                                st.set_status(
                                    &format!(
                                        "Loaded {count} Outlook contacts with mailing addresses. Double-click to use."
                                    ),
                                    false,
                                );
                            }
                        }
                        Err(err) => {
                            st.set_status(&err, true);
                        }
                    }
                    st.update_buttons();
                }
            }
            0
        }
        WM_COMMAND => {
            let id = loword(wparam) as usize;
            let code = hiword(wparam);
            if let Some(st) = get_dlg_state(hwnd) {
                match (id, code) {
                    (ID_TAB_RECIPIENTS, BN_CLICKED) => st.switch_tab(BookTab::Recipients),
                    (ID_TAB_RETURNS, BN_CLICKED) => st.switch_tab(BookTab::Returns),
                    (ID_TAB_OUTLOOK, BN_CLICKED) => st.switch_tab(BookTab::Outlook),
                    (ID_EDIT_SEARCH, EN_CHANGE) => st.rebuild_list(),
                    (ID_EDIT_NAME, EN_CHANGE) | (ID_EDIT_ADDR, EN_CHANGE) => st.update_buttons(),
                    (ID_LIST_ENTRIES, LBN_SELCHANGE) => st.on_list_select(),
                    (ID_LIST_ENTRIES, LBN_DBLCLK) => {
                        st.on_list_select();
                        let text = get_window_text(st.edit_addr).replace("\r\n", "\n");
                        if !text.trim().is_empty() {
                            st.selection = if st.tab == BookTab::Returns {
                                BookSelection::UseReturn(text)
                            } else {
                                BookSelection::UseRecipient(text)
                            };
                            st.closed = true;
                        }
                    }
                    (ID_BTN_REFRESH_OUTLOOK, BN_CLICKED) => {
                        st.start_outlook_load();
                    }
                    (ID_BTN_NEW, BN_CLICKED) => {
                        if st.tab == BookTab::Outlook {
                            // "Save to Recipients"
                            let name = get_window_text(st.edit_name);
                            let addr = get_window_text(st.edit_addr);
                            if st.settings.upsert_recipient(&name, &addr) {
                                save_settings(&st.settings);
                                st.update_tab_labels();
                                st.set_status("Saved contact to Recipients address book.", false);
                            }
                        } else {
                            st.selected_entry_idx = None;
                            SendMessageW(st.list_entries, LB_SETCURSEL, usize::MAX, 0);
                            set_window_text(st.edit_name, "");
                            set_window_text(st.edit_addr, "");
                            SetFocus(st.edit_name);
                            st.update_buttons();
                        }
                    }
                    (ID_BTN_SAVE, BN_CLICKED) => {
                        let name = get_window_text(st.edit_name);
                        let addr = get_window_text(st.edit_addr);
                        match st.tab {
                            BookTab::Recipients => {
                                if st.settings.upsert_recipient(&name, &addr) {
                                    save_settings(&st.settings);
                                    st.update_tab_labels();
                                    st.rebuild_list();
                                    st.set_status("Saved recipient address.", false);
                                }
                            }
                            BookTab::Returns => {
                                if st.settings.upsert_return(&name, &addr) {
                                    save_settings(&st.settings);
                                    st.update_tab_labels();
                                    st.rebuild_list();
                                    st.set_status("Saved return address.", false);
                                }
                            }
                            BookTab::Outlook => {
                                // "Save to Returns"
                                if st.settings.upsert_return(&name, &addr) {
                                    save_settings(&st.settings);
                                    st.update_tab_labels();
                                    st.set_status("Saved contact to Return Addresses.", false);
                                }
                            }
                        }
                    }
                    (ID_BTN_DELETE, BN_CLICKED) => {
                        if let Some(idx) = st.selected_entry_idx {
                            match st.tab {
                                BookTab::Recipients if idx < st.settings.saved_recipients.len() => {
                                    st.settings.saved_recipients.remove(idx);
                                    save_settings(&st.settings);
                                    st.selected_entry_idx = None;
                                    set_window_text(st.edit_name, "");
                                    set_window_text(st.edit_addr, "");
                                    st.update_tab_labels();
                                    st.rebuild_list();
                                    st.set_status("Deleted saved recipient.", false);
                                }
                                BookTab::Returns if idx < st.settings.saved_returns.len() => {
                                    st.settings.saved_returns.remove(idx);
                                    save_settings(&st.settings);
                                    st.selected_entry_idx = None;
                                    set_window_text(st.edit_name, "");
                                    set_window_text(st.edit_addr, "");
                                    st.update_tab_labels();
                                    st.rebuild_list();
                                    st.set_status("Deleted saved return address.", false);
                                }
                                _ => {}
                            }
                        }
                    }
                    (ID_BTN_GRAB_CURRENT, BN_CLICKED) => {
                        let src = if st.tab == BookTab::Recipients {
                            st.current_recipient.clone()
                        } else {
                            st.current_return.clone()
                        };
                        let first_line = src.lines().next().unwrap_or("").trim().to_string();
                        set_window_text(st.edit_name, &first_line);
                        set_window_text(st.edit_addr, &src);
                        st.update_buttons();
                        st.set_status("Loaded current address. Edit name if needed and click Save.", false);
                    }
                    (ID_BTN_USE_PRIMARY, BN_CLICKED) => {
                        let text = get_window_text(st.edit_addr).replace("\r\n", "\n");
                        if !text.trim().is_empty() {
                            st.selection = if st.tab == BookTab::Returns {
                                BookSelection::UseReturn(text)
                            } else {
                                BookSelection::UseRecipient(text)
                            };
                            st.closed = true;
                        }
                    }
                    (ID_BTN_USE_SECONDARY, BN_CLICKED) => {
                        let text = get_window_text(st.edit_addr).replace("\r\n", "\n");
                        if !text.trim().is_empty() {
                            st.selection = if st.tab == BookTab::Returns {
                                BookSelection::UseRecipient(text)
                            } else {
                                BookSelection::UseReturn(text)
                            };
                            st.closed = true;
                        }
                    }
                    (ID_BTN_CLOSE, BN_CLICKED) => {
                        st.closed = true;
                    }
                    _ => {}
                }
            }
            0
        }
        WM_CLOSE => {
            if let Some(st) = get_dlg_state(hwnd) {
                st.closed = true;
            }
            0
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

pub fn show_address_book(
    parent: HWND,
    initial_tab: BookTab,
    settings: &mut AppSettings,
    current_recipient: &str,
    current_return: &str,
    outlook_cache: &mut Vec<OutlookContact>,
    outlook_loaded: &mut bool,
) -> BookSelection {
    unsafe {
        let hinst = GetModuleHandleW(ptr::null());
        let cls = to_wide("BommertsZebraAddressBookDlg");
        let wc = WNDCLASSEXW {
            cbSize: mem::size_of::<WNDCLASSEXW>() as UINT,
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(dlg_proc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: hinst,
            hIcon: ptr::null_mut(),
            hCursor: LoadCursorW(ptr::null_mut(), IDC_ARROW),
            hbrBackground: ptr::null_mut(),
            lpszMenuName: ptr::null(),
            lpszClassName: cls.as_ptr(),
            hIconSm: ptr::null_mut(),
        };
        RegisterClassExW(&wc);

        let dpi = GetDpiForWindow(parent).max(96);
        let dlg_w = scale_dpi(760, dpi);
        let dlg_h = scale_dpi(540, dpi);
        let mut prc = RECT::default();
        GetWindowRect(parent, &mut prc);
        let x = prc.left + ((prc.right - prc.left) - dlg_w) / 2;
        let y = prc.top + ((prc.bottom - prc.top) - dlg_h) / 2;

        let title = to_wide("Address Book - Zebra Printer Hero");
        let hwnd = CreateWindowExW(
            WS_EX_DLGMODALFRAME,
            cls.as_ptr(),
            title.as_ptr(),
            WS_POPUP | WS_CAPTION | WS_SYSMENU | WS_THICKFRAME | WS_CLIPCHILDREN,
            x,
            y,
            dlg_w,
            dlg_h,
            parent,
            ptr::null_mut(),
            hinst,
            ptr::null_mut(),
        );
        if hwnd.is_null() {
            return BookSelection::None;
        }

        let dark = settings.dark_mode;
        let palette = ThemePalette::for_mode(dark);
        apply_window_dark_mode(hwnd, dark);

        let pref: DWORD = 2;
        DwmSetWindowAttribute(
            hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE,
            &pref as *const DWORD as *const std::ffi::c_void,
            mem::size_of::<DWORD>() as DWORD,
        );

        let font_ui = create_segoe_font(dpi, 14, FW_NORMAL);
        let font_bold = create_segoe_font(dpi, 14, FW_SEMIBOLD);
        let font_small = create_segoe_font(dpi, 13, FW_NORMAL);

        let state = Box::new(DialogState {
            hwnd,
            dpi,
            palette,
            tab: initial_tab,
            settings: settings.clone(),
            current_recipient: current_recipient.to_string(),
            current_return: current_return.to_string(),
            outlook_contacts: outlook_cache.clone(),
            outlook_loaded: *outlook_loaded,
            outlook_loading: false,
            status_text: String::new(),
            status_is_error: false,
            filtered_indices: Vec::new(),
            selected_entry_idx: None,
            selection: BookSelection::None,
            closed: false,
            bg_queue: Arc::new(Mutex::new(VecDeque::new())),
            btn_tab_recip: create_child(0, "BUTTON", "Recipients", WS_CHILD | WS_VISIBLE | WS_TABSTOP | BS_OWNERDRAW, hwnd, ID_TAB_RECIPIENTS, hinst),
            btn_tab_ret: create_child(0, "BUTTON", "Return Addresses", WS_CHILD | WS_VISIBLE | WS_TABSTOP | BS_OWNERDRAW, hwnd, ID_TAB_RETURNS, hinst),
            btn_tab_outlook: create_child(0, "BUTTON", "Outlook Contacts", WS_CHILD | WS_VISIBLE | WS_TABSTOP | BS_OWNERDRAW, hwnd, ID_TAB_OUTLOOK, hinst),
            edit_search: create_child(WS_EX_CLIENTEDGE, "EDIT", "", WS_CHILD | WS_VISIBLE | WS_TABSTOP | ES_LEFT | ES_AUTOHSCROLL, hwnd, ID_EDIT_SEARCH, hinst),
            btn_refresh_outlook: create_child(0, "BUTTON", "Refresh Outlook", WS_CHILD | WS_TABSTOP | BS_OWNERDRAW, hwnd, ID_BTN_REFRESH_OUTLOOK, hinst),
            list_entries: create_child(WS_EX_CLIENTEDGE, "LISTBOX", "", WS_CHILD | WS_VISIBLE | WS_TABSTOP | WS_VSCROLL | LBS_NOTIFY | LBS_NOINTEGRALHEIGHT, hwnd, ID_LIST_ENTRIES, hinst),
            lbl_name: create_child(0, "STATIC", "Name / Label", WS_CHILD | WS_VISIBLE | SS_LEFT | SS_NOPREFIX, hwnd, 0, hinst),
            edit_name: create_child(WS_EX_CLIENTEDGE, "EDIT", "", WS_CHILD | WS_VISIBLE | WS_TABSTOP | ES_LEFT | ES_AUTOHSCROLL, hwnd, ID_EDIT_NAME, hinst),
            lbl_addr: create_child(0, "STATIC", "Address", WS_CHILD | WS_VISIBLE | SS_LEFT | SS_NOPREFIX, hwnd, 0, hinst),
            edit_addr: create_child(WS_EX_CLIENTEDGE, "EDIT", "", WS_CHILD | WS_VISIBLE | WS_TABSTOP | WS_VSCROLL | ES_LEFT | ES_MULTILINE | ES_AUTOVSCROLL | ES_WANTRETURN, hwnd, ID_EDIT_ADDR, hinst),
            btn_new: create_child(0, "BUTTON", "New", WS_CHILD | WS_VISIBLE | WS_TABSTOP | BS_OWNERDRAW, hwnd, ID_BTN_NEW, hinst),
            btn_save: create_child(0, "BUTTON", "Save", WS_CHILD | WS_VISIBLE | WS_TABSTOP | BS_OWNERDRAW, hwnd, ID_BTN_SAVE, hinst),
            btn_delete: create_child(0, "BUTTON", "Delete", WS_CHILD | WS_VISIBLE | WS_TABSTOP | BS_OWNERDRAW, hwnd, ID_BTN_DELETE, hinst),
            btn_grab: create_child(0, "BUTTON", "Grab Current", WS_CHILD | WS_VISIBLE | WS_TABSTOP | BS_OWNERDRAW, hwnd, ID_BTN_GRAB_CURRENT, hinst),
            btn_use_primary: create_child(0, "BUTTON", "Use as Recipient", WS_CHILD | WS_VISIBLE | WS_TABSTOP | BS_OWNERDRAW, hwnd, ID_BTN_USE_PRIMARY, hinst),
            btn_use_secondary: create_child(0, "BUTTON", "Use as Return", WS_CHILD | WS_VISIBLE | WS_TABSTOP | BS_OWNERDRAW, hwnd, ID_BTN_USE_SECONDARY, hinst),
            btn_close: create_child(0, "BUTTON", "Close", WS_CHILD | WS_VISIBLE | WS_TABSTOP | BS_OWNERDRAW, hwnd, ID_BTN_CLOSE, hinst),
            header_rect: RECT::default(),
            status_rect: RECT::default(),
            font_ui,
            font_bold,
            font_small,
            brush_bg: CreateSolidBrush(palette.bg),
            brush_surface: CreateSolidBrush(palette.surface),
        });

        for ctrl in [
            state.edit_search,
            state.list_entries,
            state.edit_name,
            state.edit_addr,
        ] {
            apply_control_theme(ctrl, ControlKind::EditOrList, dark);
        }

        let cue = to_wide("Search by name, company, or address...");
        SendMessageW(state.edit_search, EM_SETCUEBANNER, 1, cue.as_ptr() as LPARAM);

        let m = ((6u32) << 16) | 6u32;
        for ed in [state.edit_search, state.edit_name, state.edit_addr] {
            SendMessageW(ed, EM_SETMARGINS, EC_LEFTMARGIN | EC_RIGHTMARGIN, m as LPARAM);
        }
        for c in [
            state.btn_tab_recip,
            state.btn_tab_ret,
            state.btn_tab_outlook,
            state.edit_search,
            state.btn_refresh_outlook,
            state.list_entries,
            state.edit_name,
            state.edit_addr,
            state.btn_new,
            state.btn_save,
            state.btn_delete,
            state.btn_grab,
            state.btn_use_secondary,
            state.btn_close,
        ] {
            SendMessageW(c, WM_SETFONT, font_ui as WPARAM, 1);
        }
        for c in [state.lbl_name, state.lbl_addr, state.btn_use_primary] {
            SendMessageW(c, WM_SETFONT, font_bold as WPARAM, 1);
        }

        let raw = Box::into_raw(state);
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, raw as isize);
        (*raw).switch_tab(initial_tab);

        EnableWindow(parent, 0);
        ShowWindow(hwnd, SW_SHOW);
        UpdateWindow(hwnd);
        SetFocus((*raw).edit_search);

        // Local modal message loop
        let mut msg = mem::zeroed::<MSG>();
        while !(*raw).closed && IsWindow(hwnd) != 0 {
            let r = GetMessageW(&mut msg, ptr::null_mut(), 0, 0);
            if r <= 0 {
                if r == 0 {
                    PostQuitMessage(msg.wParam as i32);
                }
                break;
            }
            if msg.message == WM_KEYDOWN {
                if msg.wParam == VK_ESCAPE {
                    (*raw).closed = true;
                    continue;
                }
                let ctrl = (GetKeyState(VK_CONTROL) as u16 & 0x8000) != 0;
                if ctrl && msg.wParam == b'A' as usize && is_edit_control(msg.hwnd) {
                    SendMessageW(msg.hwnd, EM_SETSEL, 0, -1);
                    continue;
                }
            }
            if IsDialogMessageW(hwnd, &mut msg) == 0 {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }

        SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
        let final_state = Box::from_raw(raw);
        *settings = final_state.settings.clone();
        if final_state.outlook_loaded {
            *outlook_cache = final_state.outlook_contacts.clone();
            *outlook_loaded = true;
        }
        let result = final_state.selection.clone();

        EnableWindow(parent, 1);
        DestroyWindow(hwnd);
        SetForegroundWindow(parent);

        result
    }
}
