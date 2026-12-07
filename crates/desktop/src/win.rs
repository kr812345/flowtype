use crate::logic::{load, save, Settings};
use flowtype_asr::{download_pinned, Recognizer, MULTILINGUAL_BASE_BYTES};
use flowtype_audio::Microphone;
use flowtype_core::{Delivery, Session};
use flowtype_style::{format_local, format_with_model, safe_rewrite, ModelConfig, Style};
use flowtype_windows_host::{Delivery as HostDelivery, HotkeyEvent, Shortcut, WindowsHost};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::Arc;
use std::time::Duration;
use windows::core::w;
use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::Graphics::Gdi::{GetStockObject, DEFAULT_GUI_FONT};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::SetFocus;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DispatchMessageW, GetMessageW, GetWindowLongPtrW, GetWindowTextLengthW,
    GetWindowTextW, PeekMessageW, PostQuitMessage, RegisterClassW, SendMessageW, SetForegroundWindow, SetTimer, SetWindowLongPtrW, SetWindowTextW,
    TranslateMessage, BS_AUTOCHECKBOX, CBS_DROPDOWNLIST, CREATESTRUCTW, CW_USEDEFAULT, ES_AUTOHSCROLL, ES_PASSWORD,
    ES_MULTILINE, ES_READONLY, ES_WANTRETURN, GWLP_USERDATA, HMENU, MSG, SW_SHOW, ShowWindow, WM_COMMAND,
    WM_CREATE, WM_DESTROY, WM_SETFONT, WM_TIMER, WNDCLASSW, WINDOW_STYLE, WS_CHILD, WS_OVERLAPPEDWINDOW, WS_TABSTOP, WS_VISIBLE, WS_VSCROLL, PM_REMOVE,
};

fn bits(style: WINDOW_STYLE, extra: i32) -> WINDOW_STYLE {
    WINDOW_STYLE(style.0 | extra as u32)
}

unsafe fn send(hwnd: HWND, message: u32, wparam: usize, lparam: isize) -> LRESULT {
    SendMessageW(hwnd, message, Some(WPARAM(wparam)), Some(LPARAM(lparam)))
}

const MODEL: isize = 101;
const DOWNLOAD: isize = 102;
const MIC: isize = 103;
const STYLE: isize = 104;
const HINGLISH: isize = 105;
const HOLD: isize = 106;
const GPU: isize = 107;
const CLOUD: isize = 108;
const STATUS: isize = 109;
const DRAFT: isize = 110;
const COPY: isize = 111;
const ORIGINAL: isize = 112;
const DISCARD: isize = 113;
const KEY: isize = 114;
const SAVE_KEY: isize = 115;
const DELETE_KEY: isize = 116;

enum WorkerCmd {
    Download(PathBuf),
    Load { model: PathBuf, gpu: bool },
    Start(Option<String>),
    Stop { id: u64, hinglish: bool, style: String, app: String, field: String, cloud: bool, formatter_exe: String, formatter_model: String },
    Cancel,
}
enum WorkerEvt {
    Downloaded(Result<(), String>),
    Loaded(Result<(), String>),
    Stopped { id: u64, raw: String, text: String },
    Failed { id: u64, message: String },
}

struct App {
    host: WindowsHost,
    session: Session,
    settings: Settings,
    settings_path: PathBuf,
    tx: Sender<WorkerCmd>,
    rx: Receiver<WorkerEvt>,
    active: Option<u64>,
    target: Option<flowtype_windows_host::FocusSnapshot>,
    model: HWND,
    mic: HWND,
    style: HWND,
    hinglish: HWND,
    hold: HWND,
    gpu: HWND,
    cloud: HWND,
    status: HWND,
    draft: HWND,
    key: HWND,
}

pub fn run() -> Result<(), String> {
    if std::env::args().any(|arg| arg == "--self-test") {
        return self_test();
    }
    let settings_path = settings_file();
    let settings = load(&settings_path);
    let (tx, worker_rx) = mpsc::channel();
    let (worker_tx, rx) = mpsc::channel();
    std::thread::spawn(move || worker(worker_rx, worker_tx));
    let mut shortcut = Shortcut::default();
    shortcut.hold = settings.hold;
    let host = WindowsHost::new(shortcut)?;
    let app = Box::new(App {
        host, session: Session::default(), settings, settings_path, tx, rx, active: None, target: None,
        model: HWND::default(), mic: HWND::default(), style: HWND::default(), hinglish: HWND::default(),
        hold: HWND::default(), gpu: HWND::default(), cloud: HWND::default(), status: HWND::default(),
        draft: HWND::default(), key: HWND::default(),
    });
    if !app.settings.model_path.is_empty() {
        let _ = app.tx.send(WorkerCmd::Load { model: PathBuf::from(&app.settings.model_path), gpu: app.settings.gpu });
    }
    let pointer = Box::into_raw(app);
    unsafe {
        let instance = GetModuleHandleW(None).map_err(|_| "Windows module handle is unavailable.".to_owned())?;
        let class = w!("FlowtypeWindow");
        let window_class = WNDCLASSW { lpfnWndProc: Some(wndproc), hInstance: HINSTANCE(instance.0), lpszClassName: class, ..Default::default() };
        let _ = RegisterClassW(&window_class);
        let hwnd = CreateWindowExW(
            Default::default(), class, w!("Flowtype"), windows::Win32::UI::WindowsAndMessaging::WS_OVERLAPPEDWINDOW,
            CW_USEDEFAULT, CW_USEDEFAULT, 760, 560, None, None, Some(HINSTANCE(instance.0)), Some(pointer.cast::<core::ffi::c_void>() as *const _),
        ).map_err(|_| "Couldn't open the Flowtype window.".to_owned())?;
        let _ = ShowWindow(hwnd, SW_SHOW);
        let _ = SetTimer(Some(hwnd), 1, 40, None);
        let mut message = MSG::default();
        while GetMessageW(std::ptr::addr_of_mut!(message), None, 0, 0).0 != 0 {
            let _ = TranslateMessage(&message);
            DispatchMessageW(&message);
        }
    }
    Ok(())
}

fn worker(rx: Receiver<WorkerCmd>, tx: Sender<WorkerEvt>) {
    let cancel = Arc::new(AtomicBool::new(false));
    let mut recognizer: Option<Recognizer> = None;
    let mut microphone: Option<Microphone> = None;
    while let Ok(command) = rx.recv() {
        match command {
            WorkerCmd::Cancel => {
                cancel.store(true, Ordering::Relaxed);
                microphone.take();
            }
            WorkerCmd::Download(path) => { let _ = tx.send(WorkerEvt::Downloaded(download_pinned(&path))); }
            WorkerCmd::Load { model, gpu } => {
                cancel.store(false, Ordering::Relaxed);
                let loaded = Recognizer::load(&model, gpu).map(|value| { recognizer = Some(value); });
                let _ = tx.send(WorkerEvt::Loaded(loaded.map_err(|e| e)));
            }
            WorkerCmd::Start(device) => {
                cancel.store(false, Ordering::Relaxed);
                match Microphone::start(device.as_deref()) {
                    Ok(started) => microphone = Some(started),
                    Err(message) => { let _ = tx.send(WorkerEvt::Failed { id: 0, message }); }
                }
            }
            WorkerCmd::Stop { id, hinglish, style, app, field, cloud, formatter_exe, formatter_model } => {
                let audio = microphone.take().and_then(|mic| mic.finish().ok()).unwrap_or_default();
                if cancel.swap(false, Ordering::Relaxed) { continue; }
                if audio.is_empty() {
                    let _ = tx.send(WorkerEvt::Failed { id, message: "The microphone captured no audio.".into() });
                    continue;
                }
                let Some(recognizer) = recognizer.as_mut() else {
                    let _ = tx.send(WorkerEvt::Failed { id, message: "Download or choose the speech model first.".into() });
                    continue;
                };
                match recognizer.transcribe(&audio, hinglish) {
                    Ok(raw) if !raw.trim().is_empty() && !cancel.load(Ordering::Relaxed) => {
                        let chosen = style_from(&style);
                        let (resolved, mut text) = format_local(&raw, chosen, &app, &field);
                        if !formatter_exe.is_empty() && !formatter_model.is_empty() {
                            let config = ModelConfig { executable: Path::new(&formatter_exe), model: Path::new(&formatter_model), timeout: Duration::from_secs(8) };
                            let (_, candidate, _) = format_with_model(&raw, chosen, &app, &field, &config);
                            if safe_rewrite(&raw, &candidate) { text = candidate; }
                        }
                        text = cloud_polish(cloud, &raw, text, &style_name(resolved));
                        if !cancel.load(Ordering::Relaxed) { let _ = tx.send(WorkerEvt::Stopped { id, raw, text }); }
                    }
                    Ok(_) => { let _ = tx.send(WorkerEvt::Failed { id, message: "No speech was recognized.".into() }); }
                    Err(message) => { let _ = tx.send(WorkerEvt::Failed { id, message }); }
                }
            }
        }
    }
}

fn cloud_polish(enabled: bool, raw: &str, local: String, style: &str) -> String {
    #[cfg(feature = "cloud")]
    {
        if !enabled { return local; }
        return match flowtype_cloud::polish(true, raw, style) {
            Ok(text) if safe_rewrite(raw, &text) => text,
            _ => local,
        };
    }
    #[cfg(not(feature = "cloud"))]
    { let _ = (enabled, raw, style); local }
}

fn style_from(value: &str) -> Style {
    match value { "Neutral" => Style::Neutral, "Prompt" => Style::Prompt, "Casual" => Style::Casual, "Professional" => Style::Professional, _ => Style::Auto }
}
fn style_name(style: Style) -> &'static str {
    match style { Style::Prompt => "prompt", Style::Casual => "casual", Style::Professional => "professional", Style::Neutral | Style::Auto => "neutral" }
}

unsafe extern "system" fn wndproc(hwnd: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if message == WM_CREATE {
        let created = &*(lparam.0 as *const CREATESTRUCTW);
        let app = created.lpCreateParams as *mut App;
        let _ = SetWindowLongPtrW(hwnd, GWLP_USERDATA, app as isize);
        build(hwnd, &mut *app);
        set_text((*app).status, &format!("Model download is {} MB. Ctrl+Shift+Space dictates. Nothing is sent automatically.", MULTILINGUAL_BASE_BYTES / 1_000_000));
        return LRESULT(0);
    }
    let pointer = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut App;
    if pointer.is_null() { return DefWindowProcW(hwnd, message, wparam, lparam); }
    let app = &mut *pointer;
    match message {
        WM_COMMAND => { on_command(app, (wparam.0 & 0xffff) as isize); LRESULT(0) }
        WM_TIMER => { on_timer(app); LRESULT(0) }
        WM_DESTROY => { PostQuitMessage(0); drop(Box::from_raw(pointer)); let _ = SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0); LRESULT(0) }
        _ => DefWindowProcW(hwnd, message, wparam, lparam),
    }
}

unsafe fn build(parent: HWND, app: &mut App) {
    let instance = GetModuleHandleW(None).ok().map(|module| HINSTANCE(module.0));
    let font = send(parent, WM_SETFONT, GetStockObject(DEFAULT_GUI_FONT).0 as usize, 1);
    let _ = font;
    let row = WS_CHILD | WS_VISIBLE | WS_TABSTOP;
    app.model = control(parent, instance, "EDIT", &app.settings.model_path, bits(row, ES_AUTOHSCROLL), 16, 16, 520, 24, MODEL);
    let _ = control(parent, instance, "BUTTON", "Download model", row, 544, 16, 180, 24, DOWNLOAD);
    app.mic = control(parent, instance, "COMBOBOX", "", bits(row, CBS_DROPDOWNLIST), 16, 52, 250, 200, MIC);
    app.style = control(parent, instance, "COMBOBOX", "", bits(row, CBS_DROPDOWNLIST), 276, 52, 180, 200, STYLE);
    app.hinglish = check(parent, instance, "Hinglish", 16, 88, HINGLISH, app.settings.hinglish);
    app.hold = check(parent, instance, "Hold to talk", 140, 88, HOLD, app.settings.hold);
    app.gpu = check(parent, instance, "Use GPU if available", 280, 88, GPU, app.settings.gpu);
    app.cloud = check(parent, instance, "Cloud text polish", 480, 88, CLOUD, app.settings.cloud);
    app.key = control(parent, instance, "EDIT", "", bits(row, ES_AUTOHSCROLL | windows::Win32::UI::WindowsAndMessaging::ES_PASSWORD), 16, 124, 360, 24, KEY);
    let _ = control(parent, instance, "BUTTON", "Save key", row, 384, 124, 100, 24, SAVE_KEY);
    let _ = control(parent, instance, "BUTTON", "Delete key", row, 492, 124, 110, 24, DELETE_KEY);
    app.status = control(parent, instance, "STATIC", "", WS_CHILD | WS_VISIBLE, 16, 160, 700, 40, STATUS);
    app.draft = control(parent, instance, "EDIT", "", bits(row | WS_VSCROLL, ES_MULTILINE | ES_READONLY | ES_WANTRETURN), 16, 208, 708, 220, DRAFT);
    let _ = control(parent, instance, "BUTTON", "Copy draft", row, 16, 444, 120, 28, COPY);
    let _ = control(parent, instance, "BUTTON", "Copy original", row, 148, 444, 130, 28, ORIGINAL);
    let _ = control(parent, instance, "BUTTON", "Discard", row, 290, 444, 100, 28, DISCARD);
    for style in ["Auto", "Neutral", "Prompt", "Casual", "Professional"] { add_string(app.style, style); }
    if let Ok(devices) = flowtype_audio::devices() { for name in devices { add_string(app.mic, &name); } }
    let _ = font;
}

unsafe fn on_command(app: &mut App, id: isize) {
    match id {
        DOWNLOAD => {
            let path = model_destination(app);
            set_text(app.status, "Downloading the verified English and Hinglish model.");
            let _ = app.tx.send(WorkerCmd::Download(path));
        }
        SAVE_KEY => {
            #[cfg(feature = "cloud")]
            {
                let key = window_text(app.key);
                match flowtype_cloud::save_key(&key) {
                    Ok(()) => set_text(app.status, "The key is stored in Windows Credential Manager."),
                    Err(error) => set_text(app.status, &error),
                }
                set_text(app.key, "");
            }
        }
        DELETE_KEY => {
            #[cfg(feature = "cloud")]
            match flowtype_cloud::delete_key() {
                Ok(()) => set_text(app.status, "The saved key was removed."),
                Err(error) => set_text(app.status, &error),
            }
        }
        COPY => copy(app, false),
        ORIGINAL => copy(app, true),
        DISCARD => { app.session.discard(); app.active = None; app.target = None; set_text(app.draft, ""); set_text(app.status, "Draft discarded."); app.host.indicator(""); }
        HOLD | HINGLISH | GPU | CLOUD => persist(app),
        _ => {}
    }
}

fn on_timer(app: &mut App) {
    while let Some(event) = app.host.poll_event() { on_hotkey(app, event); }
    if app.active.is_some() && app.host.escape_pressed() { cancel(app); }
    while let Ok(event) = app.rx.try_recv() { on_worker(app, event); }
}

fn on_hotkey(app: &mut App, event: HotkeyEvent) {
    match event {
        HotkeyEvent::Toggle | HotkeyEvent::HoldStart if app.active.is_none() => begin(app),
        HotkeyEvent::Toggle | HotkeyEvent::HoldStop => finish_capture(app),
        HotkeyEvent::HoldStart => {}
    }
}

fn begin(app: &mut App) {
    let snapshot = match app.host.snapshot() {
        Ok(snapshot) if snapshot.target.safe => snapshot,
        Ok(_) => { set_text(app.status, "This field is protected or not editable."); return; }
        Err(error) => { set_text(app.status, &error); return; }
    };
    let Some(id) = app.session.begin(snapshot.target.clone()) else { return; };
    app.active = Some(id);
    app.target = Some(snapshot);
    let device = selected(&app.mic);
    let _ = app.tx.send(WorkerCmd::Start(device.filter(|value| !value.is_empty())));
    app.host.indicator("Listening");
    set_text(app.status, "Listening. Escape cancels.");
}

fn finish_capture(app: &mut App) {
    let Some(id) = app.active else { return; };
    if !app.session.stop(id) { return; }
    let target = app.target.as_ref().map(|snapshot| snapshot.target.clone());
    let (app_name, field) = target.map(|target| (target.app, target.role)).unwrap_or_default();
    persist(app);
    let _ = app.tx.send(WorkerCmd::Stop {
        id, hinglish: checked(app.hinglish), style: selected(&app.style).unwrap_or_else(|| "Auto".into()),
        app: app_name, field, cloud: checked(app.cloud), formatter_exe: app.settings.formatter_exe.clone(), formatter_model: app.settings.formatter_model.clone(),
    });
    app.host.indicator("Formatting");
    set_text(app.status, "Formatting.");
}

fn cancel(app: &mut App) {
    let _ = app.tx.send(WorkerCmd::Cancel);
    app.session.cancel();
    app.active = None;
    app.target = None;
    app.host.indicator("");
    set_text(app.status, "Cancelled.");
}

fn on_worker(app: &mut App, event: WorkerEvt) {
    match event {
        WorkerEvt::Downloaded(Ok(())) => {
            app.settings.model_path = model_destination(app).display().to_string();
            set_text(app.model, &app.settings.model_path);
            let _ = save(&app.settings_path, &app.settings);
            let _ = app.tx.send(WorkerCmd::Load { model: PathBuf::from(&app.settings.model_path), gpu: checked(app.gpu) });
            set_text(app.status, "Model verified. Loading it.");
        }
        WorkerEvt::Downloaded(Err(error)) | WorkerEvt::Loaded(Err(error)) => set_text(app.status, &error),
        WorkerEvt::Loaded(Ok(())) => set_text(app.status, "Speech model loaded. Put the caret in a chat box and press Ctrl+Shift+Space."),
        WorkerEvt::Failed { id, message } => {
            if app.active == Some(id) || id == 0 { app.session.cancel(); app.active = None; app.target = None; app.host.indicator(""); set_text(app.status, &message); }
        }
        WorkerEvt::Stopped { id, raw, text } => deliver(app, id, raw, text),
    }
}

fn deliver(app: &mut App, id: u64, raw: String, text: String) {
    if !app.session.complete(id, flowtype_core::Draft { raw: raw.clone(), text: text.clone() }) { return; }
    set_text(app.draft, &text);
    let current = app.host.snapshot().ok();
    let insert = app.session.take_delivery(id, current.as_ref().map(|snapshot| &snapshot.target));
    let Some(insert) = insert else { app.host.indicator("Copy draft"); set_text(app.status, "The field changed. Copy the draft; it was not typed anywhere else."); app.active = None; return; };
    let Some(snapshot) = current else { app.session.report(id, Delivery::Uncertain); app.host.indicator("Copy draft"); set_text(app.status, "The destination could not be confirmed. Copy the draft."); app.active = None; return; };
    match app.host.deliver(&snapshot, &insert) {
        HostDelivery::Inserted => { app.session.report(id, Delivery::Submitted); app.host.indicator(""); set_text(app.status, "Inserted. It was not submitted."); }
        HostDelivery::NotInserted(message) | HostDelivery::Uncertain(message) => { app.session.report(id, Delivery::Uncertain); app.host.indicator("Copy draft"); set_text(app.status, &message); }
    }
    app.active = None;
}

fn copy(app: &mut App, original: bool) {
    let Some(draft) = app.session.last.clone() else { set_text(app.status, "There is no draft to copy."); return; };
    let text = if original { draft.raw } else { draft.text };
    match app.host.copy_recovery(&text) {
        Ok(()) => set_text(app.status, "Copied. The clipboard is only changed when you press Copy."),
        Err(error) => set_text(app.status, &error),
    }
}

fn persist(app: &mut App) {
    app.settings.model_path = window_text(app.model);
    app.settings.microphone = selected(&app.mic).unwrap_or_default();
    app.settings.style = selected(&app.style).unwrap_or_else(|| "Auto".into());
    app.settings.hinglish = checked(app.hinglish);
    app.settings.hold = checked(app.hold);
    app.settings.gpu = checked(app.gpu);
    app.settings.cloud = checked(app.cloud);
    let _ = save(&app.settings_path, &app.settings);
}

fn model_destination(app: &App) -> PathBuf {
    let entered = window_text(app.model);
    if !entered.is_empty() { return PathBuf::from(entered); }
    settings_file().parent().unwrap_or(Path::new(".")).join("ggml-base.bin")
}

fn settings_file() -> PathBuf {
    std::env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or_else(std::env::temp_dir).join("Flowtype").join("settings.json")
}

unsafe fn control(parent: HWND, instance: Option<HINSTANCE>, class: &str, title: &str, style: windows::Win32::UI::WindowsAndMessaging::WINDOW_STYLE, x: i32, y: i32, width: i32, height: i32, id: isize) -> HWND {
    let class_wide = encode(class);
    let title_wide = encode(title);
    let hwnd = CreateWindowExW(Default::default(), windows::core::PCWSTR(class_wide.as_ptr()), windows::core::PCWSTR(title_wide.as_ptr()), style, x, y, width, height, Some(parent), Some(HMENU(id as *mut core::ffi::c_void)), instance, None).unwrap_or_default();
    let _ = send(hwnd, WM_SETFONT, GetStockObject(DEFAULT_GUI_FONT).0 as usize, 1);
    hwnd
}

unsafe fn check(parent: HWND, instance: Option<HINSTANCE>, title: &str, x: i32, y: i32, id: isize, on: bool) -> HWND {
    let hwnd = control(parent, instance, "BUTTON", title, bits(WS_CHILD | WS_VISIBLE | WS_TABSTOP, BS_AUTOCHECKBOX), x, y, 160, 24, id);
    if on { let _ = send(hwnd, windows::Win32::UI::WindowsAndMessaging::BM_SETCHECK, 1, 0); }
    hwnd
}

fn encode(text: &str) -> Vec<u16> { text.encode_utf16().chain(std::iter::once(0)).collect() }

fn set_text(hwnd: HWND, text: &str) {
    let wide = encode(text);
    unsafe { let _ = SetWindowTextW(hwnd, windows::core::PCWSTR(wide.as_ptr())); }
}

fn window_text(hwnd: HWND) -> String {
    unsafe {
        let length = GetWindowTextLengthW(hwnd).max(0) as usize;
        let mut buffer = vec![0u16; length + 1];
        let count = GetWindowTextW(hwnd, &mut buffer[..]);
        String::from_utf16_lossy(&buffer[..count as usize])
    }
}

fn selected(hwnd: &HWND) -> Option<String> {
    unsafe {
        let index = send(*hwnd, windows::Win32::UI::WindowsAndMessaging::CB_GETCURSEL, 0, 0).0;
        if index < 0 { return None; }
        let length = send(*hwnd, windows::Win32::UI::WindowsAndMessaging::CB_GETLBTEXTLEN, index as usize, 0).0;
        if length <= 0 { return None; }
        let mut buffer = vec![0u16; length as usize + 1];
        let _ = send(*hwnd, windows::Win32::UI::WindowsAndMessaging::CB_GETLBTEXT, index as usize, buffer.as_mut_ptr() as isize);
        Some(String::from_utf16_lossy(&buffer[..length as usize]))
    }
}

fn checked(hwnd: HWND) -> bool {
    unsafe { send(hwnd, windows::Win32::UI::WindowsAndMessaging::BM_GETCHECK, 0, 0).0 == 1 }
}

unsafe fn add_string(hwnd: HWND, text: &str) {
    let wide = encode(text);
    let _ = send(hwnd, windows::Win32::UI::WindowsAndMessaging::CB_ADDSTRING, 0, wide.as_ptr() as isize);
}

fn self_test() -> Result<(), String> {
    unsafe { probe_insertion() }
}

unsafe extern "system" fn probe_wndproc(hwnd: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    DefWindowProcW(hwnd, message, wparam, lparam)
}

fn pump() {
    unsafe {
        let mut message = MSG::default();
        for _ in 0..40 {
            while PeekMessageW(std::ptr::addr_of_mut!(message), None, 0, 0, PM_REMOVE).0 != 0 {
                let _ = TranslateMessage(&message);
                DispatchMessageW(&message);
            }
            std::thread::sleep(Duration::from_millis(15));
        }
    }
}

unsafe fn probe_insertion() -> Result<(), String> {
    let host = WindowsHost::without_hotkey(Shortcut::default())?;
    let module = GetModuleHandleW(None).map_err(|_| "Windows module handle is unavailable.".to_owned())?;
    let class = w!("FlowtypeProbe");
    let window_class = WNDCLASSW { lpfnWndProc: Some(probe_wndproc), hInstance: HINSTANCE(module.0), lpszClassName: class, ..Default::default() };
    let _ = RegisterClassW(&window_class);
    let instance = Some(HINSTANCE(module.0));
    let parent = CreateWindowExW(Default::default(), class, w!("Flowtype probe"), WS_OVERLAPPEDWINDOW, 80, 80, 520, 240, None, None, instance, None).map_err(|_| "Couldn't open the probe window.".to_owned())?;
    let row = WS_CHILD | WS_VISIBLE | WS_TABSTOP;
    let edit = control(parent, instance, "EDIT", "", bits(row | WS_VSCROLL, ES_MULTILINE | ES_WANTRETURN), 16, 16, 470, 90, 1);
    let password = control(parent, instance, "EDIT", "", bits(row, ES_PASSWORD), 16, 120, 470, 24, 2);
    let _ = ShowWindow(parent, SW_SHOW);
    let _ = SetForegroundWindow(parent);
    let _ = SetFocus(Some(edit));
    pump();
    let snap = host.snapshot().map_err(|error| format!("Couldn't read the probe field: {error}"))?;
    if snap.target.window != parent.0 as isize {
        return Err("The probe window was not the foreground window.".into());
    }
    if !snap.target.safe {
        return Err("The owned edit was treated as protected.".into());
    }
    match host.deliver(&snap, "line one\nअ") {
        HostDelivery::Inserted => {}
        HostDelivery::NotInserted(message) | HostDelivery::Uncertain(message) => return Err(format!("Insertion did not land: {message}")),
    }
    pump();
    let got = window_text(edit);
    if !got.contains("line one") || !got.contains('अ') {
        return Err(format!("The edit contained {got:?}."));
    }
    let _ = SetFocus(Some(password));
    pump();
    let locked = host.snapshot().map_err(|error| format!("Couldn't read the password field: {error}"))?;
    if locked.target.safe {
        return Err("A password field was treated as safe.".into());
    }
    match host.deliver(&snap, "again") {
        HostDelivery::NotInserted(_) => {}
        HostDelivery::Inserted => return Err("Text was inserted after the field changed.".into()),
        HostDelivery::Uncertain(message) => return Err(format!("A changed field was not a clean refusal: {message}")),
    }
    if window_text(edit).contains("again") || window_text(password).contains("again") {
        return Err("Text landed after focus moved.".into());
    }
    println!("self-test ok");
    Ok(())
}
