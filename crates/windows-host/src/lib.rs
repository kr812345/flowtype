//! Foreground dictation host. The Windows implementation may see whether a
//! field is editable and protected. It does not read names, values, selected
//! text, titles, or URLs.

use flowtype_core::TargetSnapshot;
use std::collections::VecDeque;
use std::sync::Mutex;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Shortcut {
    pub modifiers: u32,
    pub virtual_key: u16,
    pub hold: bool,
}

impl Default for Shortcut {
    fn default() -> Self {
        Self { modifiers: 0x0002 | 0x0004 | 0x4000, virtual_key: 0x20, hold: false }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HotkeyEvent { Toggle, HoldStart, HoldStop }

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Delivery { Inserted, NotInserted(String), Uncertain(String) }

#[derive(Clone, PartialEq, Eq)]
pub struct FocusSnapshot { pub target: TargetSnapshot }

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlannedKey { Unicode(u16), ShiftEnter }

pub fn plan_keys(text: &str) -> Vec<PlannedKey> {
    text.encode_utf16().filter_map(|unit| match unit { 13 => None, 10 => Some(PlannedKey::ShiftEnter), other => Some(PlannedKey::Unicode(other)) }).collect()
}

static EVENTS: Mutex<VecDeque<HotkeyEvent>> = Mutex::new(VecDeque::new());

fn push(event: HotkeyEvent) {
    EVENTS.lock().unwrap_or_else(|poison| poison.into_inner()).push_back(event);
}

#[cfg(not(windows))]
pub struct WindowsHost;

#[cfg(not(windows))]
impl WindowsHost {
    pub fn new(_shortcut: Shortcut) -> Result<Self, String> { Err("Flowtype's text insertion requires Windows.".into()) }
    pub fn without_hotkey(_shortcut: Shortcut) -> Result<Self, String> { Err("Flowtype's text insertion requires Windows.".into()) }
    pub fn poll_event(&mut self) -> Option<HotkeyEvent> { None }
    pub fn snapshot(&self) -> Result<FocusSnapshot, String> { Err("Flowtype's text insertion requires Windows.".into()) }
    pub fn deliver(&self, _target: &FocusSnapshot, _text: &str) -> Delivery { Delivery::NotInserted("Flowtype's text insertion requires Windows.".into()) }
    pub fn indicator(&self, _text: &str) {}
    pub fn copy_recovery(&self, _text: &str) -> Result<(), String> { Err("Clipboard recovery requires Windows.".into()) }
    pub fn escape_pressed(&self) -> bool { false }
}

#[cfg(windows)]
mod platform {
    use super::*;
    use flowtype_core::TargetSnapshot;
    use std::sync::atomic::{AtomicBool, AtomicI16, Ordering};
    use windows::core::w;
    use windows::Win32::Foundation::{CloseHandle, COLORREF, HANDLE, HINSTANCE, HWND, LPARAM, LRESULT, RECT, WPARAM};
    use windows::Win32::Graphics::Gdi::{BeginPaint, EndPaint, FillRect, GetStockObject, InvalidateRect, SetBkMode, SetTextColor, TextOutW, BLACK_BRUSH, HBRUSH, PAINTSTRUCT, TRANSPARENT};
    use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED};
    use windows::Win32::System::DataExchange::{CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData};
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};
    use windows::Win32::System::Ole::{SafeArrayAccessData, SafeArrayDestroy, SafeArrayGetLBound, SafeArrayGetUBound, SafeArrayUnaccessData};
    use windows::Win32::System::Threading::{OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION};
    use windows::Win32::System::Variant::{VariantClear, VARIANT, VT_BOOL, VT_I4};
    use windows::Win32::UI::Accessibility::{CUIAutomation, IUIAutomation, IUIAutomationElement, UIA_ControlTypePropertyId, UIA_DocumentControlTypeId, UIA_EditControlTypeId, UIA_IsEnabledPropertyId, UIA_IsKeyboardFocusablePropertyId, UIA_IsPasswordPropertyId, UIA_ProcessIdPropertyId};
    use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, RegisterHotKey, SendInput, UnregisterHotKey, INPUT, INPUT_KEYBOARD, KEYBDINPUT, KEYBD_EVENT_FLAGS, KEYEVENTF_KEYUP, KEYEVENTF_UNICODE, VIRTUAL_KEY, VK_CONTROL, VK_ESCAPE, VK_LWIN, VK_MENU, VK_RETURN, VK_SHIFT};
    use windows::Win32::UI::WindowsAndMessaging::{CreateWindowExW, DefWindowProcW, DestroyWindow, GetClientRect, GetForegroundWindow, GetWindowThreadProcessId, RegisterClassW, SetLayeredWindowAttributes, SetWindowPos, ShowWindow, HWND_MESSAGE, HWND_TOPMOST, LWA_ALPHA, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SW_HIDE, SW_SHOWNOACTIVATE, WM_DESTROY, WM_HOTKEY, WM_PAINT, WNDCLASSW, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP};

    static LABEL: Mutex<String> = Mutex::new(String::new());
    static HOLD: AtomicBool = AtomicBool::new(false);
    static HOLD_KEY: AtomicI16 = AtomicI16::new(0x20);
    static CO_READY: AtomicBool = AtomicBool::new(false);

    pub struct WindowsHost { shortcut: Shortcut, message: HWND, indicator: HWND }

    impl WindowsHost {
        pub fn new(shortcut: Shortcut) -> Result<Self, String> {
            Self::open(shortcut, true)
        }

        pub fn without_hotkey(shortcut: Shortcut) -> Result<Self, String> {
            Self::open(shortcut, false)
        }

        fn open(shortcut: Shortcut, hotkey: bool) -> Result<Self, String> {
            unsafe {
                if !CO_READY.swap(true, Ordering::SeqCst) {
                    let initialized = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
                    if initialized.is_err() && initialized.0 != -2147417850 { return Err("Windows COM is unavailable.".into()); }
                }
                let instance = GetModuleHandleW(None).map_err(|_| "Windows module handle is unavailable.".to_owned())?;
                let class = w!("FlowtypeHost");
                let window_class = WNDCLASSW { lpfnWndProc: Some(wndproc), hInstance: HINSTANCE(instance.0), lpszClassName: class, ..Default::default() };
                let _ = RegisterClassW(&window_class);
                let instance = Some(HINSTANCE(instance.0));
                let message = CreateWindowExW(Default::default(), class, w!("Flowtype"), Default::default(), 0, 0, 0, 0, Some(HWND_MESSAGE), None, instance, None).map_err(|_| "Couldn't create the hotkey window.".to_owned())?;
                let indicator = CreateWindowExW(WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_LAYERED, class, w!("Flowtype"), WS_POPUP, 40, 40, 280, 36, None, None, instance, None).map_err(|_| "Couldn't create the status indicator.".to_owned())?;
                let _ = SetLayeredWindowAttributes(indicator, COLORREF(0), 230, LWA_ALPHA);
                if hotkey && !shortcut.hold {
                    RegisterHotKey(Some(message), 1, windows::Win32::UI::Input::KeyboardAndMouse::HOT_KEY_MODIFIERS(shortcut.modifiers), u32::from(shortcut.virtual_key)).map_err(|_| "That shortcut is already in use.".to_owned())?;
                }
                HOLD.store(shortcut.hold, Ordering::Relaxed);
                HOLD_KEY.store(shortcut.virtual_key as i16, Ordering::Relaxed);
                Ok(Self { shortcut, message, indicator })
            }
        }

        pub fn poll_event(&mut self) -> Option<HotkeyEvent> {
            self.observe_hold();
            EVENTS.lock().unwrap_or_else(|p| p.into_inner()).pop_front()
        }

        pub fn snapshot(&self) -> Result<FocusSnapshot, String> { unsafe { read_focus() } }
        pub fn escape_pressed(&self) -> bool { key_down(VK_ESCAPE) }
        pub fn indicator(&self, text: &str) {
            *LABEL.lock().unwrap_or_else(|p| p.into_inner()) = text.to_owned();
            unsafe {
                if text.is_empty() { let _ = ShowWindow(self.indicator, SW_HIDE); }
                else {
                    let _ = SetWindowPos(self.indicator, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
                    let _ = ShowWindow(self.indicator, SW_SHOWNOACTIVATE);
                    let _ = InvalidateRect(Some(self.indicator), None, true);
                }
            }
        }
        pub fn copy_recovery(&self, text: &str) -> Result<(), String> { unsafe { copy_text(text) } }

        pub fn deliver(&self, target: &FocusSnapshot, text: &str) -> Delivery {
            if text.trim().is_empty() { return Delivery::NotInserted("There is no text to insert.".into()); }
            if !target.target.safe { return Delivery::NotInserted("The destination is protected.".into()); }
            if plan_keys(text).len() > 8_000 { return Delivery::Uncertain("The draft is long enough to copy instead.".into()); }
            if modifiers_down() { std::thread::sleep(std::time::Duration::from_millis(120)); }
            if modifiers_down() { return Delivery::Uncertain("A modifier key is still held.".into()); }
            let current = match self.snapshot() { Ok(value) => value, Err(error) => return Delivery::Uncertain(error) };
            if current.target.window != target.target.window || current.target.pid != target.target.pid || current.target.field != target.target.field || !current.target.safe {
                return Delivery::NotInserted("The text field changed.".into());
            }
            let events = keystrokes(text);
            let sent = unsafe { SendInput(&events, std::mem::size_of::<INPUT>() as i32) };
            let after = self.snapshot();
            if sent != events.len() as u32 { return Delivery::Uncertain("Windows did not accept every keystroke.".into()); }
            match after {
                Ok(value) if value.target.field == target.target.field && value.target.window == target.target.window => Delivery::Inserted,
                _ => Delivery::Uncertain("Focus changed while the text was being inserted.".into()),
            }
        }

        fn observe_hold(&mut self) {
            if !self.shortcut.hold { return; }
            let down = key_down(VIRTUAL_KEY(self.shortcut.virtual_key));
            let mut state = HOLD_DOWN.lock().unwrap_or_else(|p| p.into_inner());
            if down && !*state { *state = true; push(HotkeyEvent::HoldStart); }
            if !down && *state { *state = false; push(HotkeyEvent::HoldStop); }
        }
    }

    static HOLD_DOWN: Mutex<bool> = Mutex::new(false);

    impl Drop for WindowsHost {
        fn drop(&mut self) {
            unsafe {
                let _ = UnregisterHotKey(Some(self.message), 1);
                let _ = DestroyWindow(self.indicator);
                let _ = DestroyWindow(self.message);
            }
        }
    }

    unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
        match msg {
            WM_HOTKEY => { push(HotkeyEvent::Toggle); LRESULT(0) }
            WM_PAINT => { paint(hwnd); LRESULT(0) }
            WM_DESTROY => LRESULT(0),
            _ => DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }

    unsafe fn paint(hwnd: HWND) {
        let mut paint = PAINTSTRUCT::default();
        let dc = BeginPaint(hwnd, &mut paint);
        let mut rect = RECT::default();
        let _ = GetClientRect(hwnd, &mut rect);
        FillRect(dc, &rect, HBRUSH(GetStockObject(BLACK_BRUSH).0));
        SetBkMode(dc, TRANSPARENT);
        let _ = SetTextColor(dc, COLORREF(0x00ff_ffff));
        let label = LABEL.lock().unwrap_or_else(|p| p.into_inner()).clone();
        let wide: Vec<u16> = label.encode_utf16().collect();
        let _ = TextOutW(dc, 8, 8, &wide);
        let _ = EndPaint(hwnd, &paint);
    }

    unsafe fn read_focus() -> Result<FocusSnapshot, String> {
        let window = GetForegroundWindow();
        if window.0.is_null() { return Err("No foreground window.".into()); }
        let mut pid = 0u32;
        GetWindowThreadProcessId(window, Some(&mut pid));
        if pid == 0 { return Err("The foreground process is unavailable.".into()); }
        let automation: IUIAutomation = CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER).map_err(|_| "UI Automation is unavailable.".to_owned())?;
        let element = automation.GetFocusedElement().map_err(|_| "The focused field is unavailable.".to_owned())?;
        let password = tri_state(&element, UIA_IsPasswordPropertyId)?;
        let enabled = tri_state(&element, UIA_IsEnabledPropertyId)?;
        let focusable = tri_state(&element, UIA_IsKeyboardFocusablePropertyId)?;
        let control = i32_value(&element, UIA_ControlTypePropertyId)?;
        let element_pid = i32_value(&element, UIA_ProcessIdPropertyId)?.ok_or("The focused field has no process.")?;
        let editable = matches!(control, Some(value) if value == UIA_EditControlTypeId.0 || value == UIA_DocumentControlTypeId.0);
        let safe = password == Some(false) && enabled == Some(true) && focusable != Some(false) && editable && element_pid as u32 == pid;
        let field = runtime_id(&element)?;
        let role = if control == Some(UIA_DocumentControlTypeId.0) { "document" } else { "edit" };
        Ok(FocusSnapshot { target: TargetSnapshot { window: window.0 as isize, pid, field, app: process_name(pid), role: role.into(), safe } })
    }

    unsafe fn tri_state(element: &IUIAutomationElement, property: windows::Win32::UI::Accessibility::UIA_PROPERTY_ID) -> Result<Option<bool>, String> {
        let mut value = element.GetCurrentPropertyValueEx(property, true).map_err(|_| "A required field property is unavailable.".to_owned())?;
        let state = bool_value(&value);
        let _ = VariantClear(&mut value);
        Ok(state)
    }

    unsafe fn i32_value(element: &IUIAutomationElement, property: windows::Win32::UI::Accessibility::UIA_PROPERTY_ID) -> Result<Option<i32>, String> {
        let mut value = element.GetCurrentPropertyValueEx(property, true).map_err(|_| "A required field property is unavailable.".to_owned())?;
        let number = int_value(&value);
        let _ = VariantClear(&mut value);
        Ok(number)
    }

    fn bool_value(value: &VARIANT) -> Option<bool> {
        unsafe {
            let body = &value.Anonymous.Anonymous;
            if body.vt != VT_BOOL { return None; }
            Some(body.Anonymous.boolVal.0 != 0)
        }
    }

    fn int_value(value: &VARIANT) -> Option<i32> {
        unsafe {
            let body = &value.Anonymous.Anonymous;
            if body.vt == VT_I4 { Some(body.Anonymous.lVal) } else { None }
        }
    }

    unsafe fn runtime_id(element: &IUIAutomationElement) -> Result<Vec<i32>, String> {
        let array = element.GetRuntimeId().map_err(|_| "The focused field has no identity.".to_owned())?;
        if array.is_null() { return Err("The focused field has no identity.".into()); }
        let lower = SafeArrayGetLBound(array, 1).map_err(|_| "The focused field has no identity.".to_owned())?;
        let upper = SafeArrayGetUBound(array, 1).map_err(|_| "The focused field has no identity.".to_owned())?;
        let mut data = std::ptr::null_mut();
        SafeArrayAccessData(array, &mut data).map_err(|_| "The focused field has no identity.".to_owned())?;
        let count = (upper - lower + 1).max(0) as usize;
        let values = std::slice::from_raw_parts(data as *const i32, count).to_vec();
        let _ = SafeArrayUnaccessData(array);
        let _ = SafeArrayDestroy(array);
        if values.is_empty() { Err("The focused field has no identity.".into()) } else { Ok(values) }
    }

    unsafe fn process_name(pid: u32) -> String {
        let Ok(process) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else { return String::new(); };
        let mut buffer = [0u16; 520];
        let mut length = buffer.len() as u32;
        let name = if QueryFullProcessImageNameW(process, PROCESS_NAME_WIN32, windows::core::PWSTR(buffer.as_mut_ptr()), &mut length).is_ok() {
            String::from_utf16_lossy(&buffer[..length as usize]).rsplit(['\\', '/']).next().unwrap_or("").to_owned()
        } else { String::new() };
        let _ = CloseHandle(process);
        name
    }

    unsafe fn copy_text(text: &str) -> Result<(), String> {
        let wide: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
        let memory = GlobalAlloc(GMEM_MOVEABLE, wide.len() * 2).map_err(|_| "The clipboard is unavailable.".to_owned())?;
        let pointer = GlobalLock(memory);
        if pointer.is_null() { return Err("The clipboard is unavailable.".into()); }
        std::ptr::copy_nonoverlapping(wide.as_ptr(), pointer as *mut u16, wide.len());
        let _ = GlobalUnlock(memory);
        OpenClipboard(None).map_err(|_| "The clipboard is busy.".to_owned())?;
        if EmptyClipboard().is_err() { let _ = CloseClipboard(); return Err("The clipboard is busy.".into()); }
        if SetClipboardData(13, Some(HANDLE(memory.0))).is_err() {
            let _ = CloseClipboard();
            return Err("The clipboard rejected the draft.".into());
        }
        let _ = CloseClipboard();
        Ok(())
    }

    fn keystrokes(text: &str) -> Vec<INPUT> {
        let mut events = Vec::new();
        for key in plan_keys(text) {
            match key {
                PlannedKey::Unicode(unit) => { events.push(unicode(unit, false)); events.push(unicode(unit, true)); }
                PlannedKey::ShiftEnter => {
                    events.push(virtual_key(VK_SHIFT, false));
                    events.push(virtual_key(VK_RETURN, false));
                    events.push(virtual_key(VK_RETURN, true));
                    events.push(virtual_key(VK_SHIFT, true));
                }
            }
        }
        events
    }

    fn unicode(unit: u16, up: bool) -> INPUT {
        let mut input = INPUT::default();
        input.r#type = INPUT_KEYBOARD;
        input.Anonymous.ki = KEYBDINPUT { wVk: VIRTUAL_KEY(0), wScan: unit, dwFlags: if up { KEYEVENTF_UNICODE | KEYEVENTF_KEYUP } else { KEYEVENTF_UNICODE }, time: 0, dwExtraInfo: 0 };
        input
    }

    fn virtual_key(key: VIRTUAL_KEY, up: bool) -> INPUT {
        let mut input = INPUT::default();
        input.r#type = INPUT_KEYBOARD;
        input.Anonymous.ki = KEYBDINPUT { wVk: key, wScan: 0, dwFlags: if up { KEYEVENTF_KEYUP } else { KEYBD_EVENT_FLAGS(0) }, time: 0, dwExtraInfo: 0 };
        input
    }

    fn key_down(key: VIRTUAL_KEY) -> bool {
        let state = unsafe { GetAsyncKeyState(i32::from(key.0)) };
        state < 0
    }
    fn modifiers_down() -> bool { [VK_CONTROL, VK_MENU, VK_SHIFT, VK_LWIN].into_iter().any(key_down) }
}

#[cfg(windows)]
pub use platform::WindowsHost;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn newlines_do_not_become_a_bare_submit() {
        let keys = plan_keys("line one\r\nअ");
        assert!(keys.contains(&PlannedKey::ShiftEnter));
        assert!(keys.contains(&PlannedKey::Unicode('अ' as u16)));
        assert!(!keys.iter().any(|key| matches!(key, PlannedKey::Unicode(13))));
    }
}
