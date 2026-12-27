use anyhow::Result;
use nsh_engine::HostCall;
use serde_json::{Value, json};
use std::sync::mpsc;

enum Request {
    Copy(HostCall, String),
    Close(HostCall),
    #[cfg(target_os = "linux")]
    Quit,
}

#[cfg(windows)]
pub fn edit(value: &str) -> Result<Option<String>> {
    use nsh_platform_windows::{AppOptions, AppView, set_ui_sets};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        DispatchMessageW, GetMessageW, MSG, PostMessageW, TranslateMessage, WM_APP, WM_CLOSE,
    };

    set_ui_sets(vec![crate::frontend::controls()]);
    let view = AppView::new(
        None,
        AppOptions {
            app_id: format!("{}.ocr", crate::win::APP_ID),
            title: "NuxShot · 识别结果".into(),
            size: (720, 520),
            notifications: false,
            ..Default::default()
        },
    )?;
    let host = view.host();
    host.set_params(json!({"text": value}).as_object().cloned().unwrap());
    let hwnd = view.hwnd().0 as usize;
    let event = WM_APP + 170;
    let (sender, receiver) = mpsc::channel::<Request>();
    let copy_sender = sender.clone();
    host.handle("copy", move |call| {
        let text = call.data().as_str().unwrap_or_default().to_owned();
        let _ = copy_sender.send(Request::Copy(call, text));
        unsafe { PostMessageW(hwnd as _, event, 0, 0) };
    });
    let close_sender = sender.clone();
    host.handle("close", move |call| {
        let _ = close_sender.send(Request::Close(call));
        unsafe { PostMessageW(hwnd as _, event, 0, 0) };
    });
    view.load(crate::frontend::frontend(crate::frontend::OCR_UI));
    view.show();

    let mut message = MSG::default();
    let result = loop {
        if let Ok(request) = receiver.try_recv() {
            match request {
                Request::Copy(call, text) => {
                    call.resolve(Value::Null);
                    break Some(text);
                }
                Request::Close(call) => {
                    call.resolve(Value::Null);
                    break None;
                }
                #[cfg(target_os = "linux")]
                Request::Quit => break None,
            }
        }
        let status = unsafe { GetMessageW(&mut message, std::ptr::null_mut(), 0, 0) };
        if status <= 0 {
            break None;
        }
        if message.message == WM_CLOSE && message.hwnd == hwnd as _ {
            break None;
        }
        if message.message != event {
            unsafe {
                TranslateMessage(&message);
                DispatchMessageW(&message);
            }
        }
    };
    view.stop();
    Ok(result)
}

#[cfg(target_os = "linux")]
pub fn edit(value: &str) -> Result<Option<String>> {
    use gtk::prelude::*;
    use nsh_platform_linux::{AppOptions, AppView, gtk4 as gtk, set_ui_sets};

    set_ui_sets(vec![crate::frontend::controls()]);
    let window = gtk::Window::builder()
        .title("NuxShot · 识别结果")
        .default_width(720)
        .default_height(520)
        .build();
    let view = AppView::new(AppOptions {
        app_id: "io.github.sun2ot.nuxshot.ocr".into(),
        title: "NuxShot · 识别结果".into(),
        size: (720, 520),
        notifications: false,
        ..Default::default()
    });
    let host = view.host();
    host.set_params(json!({"text": value}).as_object().cloned().unwrap());
    let (sender, receiver) = mpsc::channel::<Request>();
    let copy_sender = sender.clone();
    host.handle("copy", move |call| {
        let text = call.data().as_str().unwrap_or_default().to_owned();
        let _ = copy_sender.send(Request::Copy(call, text));
        gtk::glib::MainContext::default().wakeup();
    });
    let close_sender = sender.clone();
    host.handle("close", move |call| {
        let _ = close_sender.send(Request::Close(call));
        gtk::glib::MainContext::default().wakeup();
    });
    let quit_sender = sender;
    window.connect_close_request(move |_| {
        let _ = quit_sender.send(Request::Quit);
        gtk::glib::MainContext::default().wakeup();
        gtk::glib::Propagation::Proceed
    });
    window.set_child(Some(&view.widget()));
    view.load(crate::frontend::frontend(crate::frontend::OCR_UI));
    window.present();

    let result = loop {
        if let Ok(request) = receiver.try_recv() {
            match request {
                Request::Copy(call, text) => {
                    call.resolve(Value::Null);
                    break Some(text);
                }
                Request::Close(call) => {
                    call.resolve(Value::Null);
                    break None;
                }
                Request::Quit => break None,
            }
        }
        crate::window::step(true);
    };
    view.stop();
    window.close();
    Ok(result)
}

#[cfg(not(any(windows, target_os = "linux")))]
pub fn edit(_: &str) -> Result<Option<String>> {
    Err(anyhow::anyhow!("当前平台不支持 OCR 编辑窗口"))
}
