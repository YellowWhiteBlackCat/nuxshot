//! NSH runs the TSX application. GTK owns the window and the desktop event loop.
use crate::{
    native,
    platform::shortcut_supervisor::ShortcutSupervisor,
    shortcuts::{self, Settings},
    tray, window,
};
use anyhow::{Result, ensure};
use futures_channel::mpsc;
use futures_util::StreamExt;
use nsh_engine::{HostCall, HostChannel};
use nsh_platform_linux::gtk4::{self as gtk, gio, glib, prelude::*};
use serde_json::{Value, json};
use std::{process::Command, sync::Arc};

use crate::frontend::{UI, controls, parameters};

fn connect() -> Result<crate::platform::linux_shortcuts::LinuxShortcuts> {
    let connection = zbus::block_on(zbus::connection::Builder::session().build())?;
    Ok(crate::platform::linux_shortcuts::LinuxShortcuts::new(
        connection,
    ))
}

fn start_worker(host: &HostChannel, initial: Settings) {
    let (sender, requests) = std::sync::mpsc::channel::<HostCall>();
    host.handle("save", move |call| {
        let _ = sender.send(call);
    });
    let host = host.clone();
    std::thread::spawn(move || {
        let mut provider: Option<Arc<crate::platform::linux_shortcuts::LinuxShortcuts>> = None;
        let mut listener_started = false;
        let mut supervisor = None;
        let active_bindings = Arc::new(std::sync::Mutex::new(Vec::new()));
        let mut apply = |settings: &Settings| -> Result<()> {
            if provider.is_none() {
                provider = Some(Arc::new(connect()?));
            }
            let Some(provider) = provider.as_ref() else {
                return Err(anyhow::anyhow!("快捷键 provider 未建立"));
            };
            let bindings = shortcuts::bindings(settings)?;
            use crate::platform::sdk::ShortcutProvider;
            let registration = provider
                .register_with_status(&bindings)
                .map_err(|error| anyhow::anyhow!(error.to_string()))?;
            *active_bindings
                .lock()
                .map_err(|_| anyhow::anyhow!("快捷键绑定状态锁已损坏"))? = bindings.clone();
            if !listener_started {
                let handle = provider
                    .start_listener(|action| tray::launch(action.command()))
                    .map_err(|error| anyhow::anyhow!(error.to_string()))?;
                let backend = registration.registered_backend.clone();
                let health_host = host.clone();
                let reconnect_provider = Arc::clone(provider);
                let health_provider = Arc::clone(provider);
                let reconnect_bindings = Arc::clone(&active_bindings);
                supervisor = Some(ShortcutSupervisor::start_with_reconnect(
                    handle,
                    backend,
                    move |_retry| {
                        let bindings = reconnect_bindings
                            .lock()
                            .map_err(|_| "快捷键绑定状态锁已损坏".to_owned())?
                            .clone();
                        let registration = reconnect_provider
                            .register_with_status(&bindings)
                            .map_err(|error| error.to_string())?;
                        let listener = reconnect_provider
                            .start_listener(|action| tray::launch(action.command()))
                            .map_err(|error| error.to_string())?;
                        Ok((listener, registration.registered_backend))
                    },
                    move |health| {
                        let warning = if matches!(
                            health.state,
                            crate::platform::core::ShortcutState::Registered
                        ) {
                            String::new()
                        } else {
                            format!("全局快捷键：{}", health.detail)
                        };
                        let _ = health_host.send(
                            "shortcutHealth",
                            json!({
                                "backend": health.backend,
                                "detected_backend": health_provider.detected_backend(),
                                "registered_backend": health.backend,
                                "state": format!("{:?}", health.state),
                                "detail": health.detail,
                                "retry_count": health.retry_count,
                                "warning": warning,
                            }),
                        );
                    },
                ));
                listener_started = true;
                if let Some(health) = supervisor.as_ref().map(ShortcutSupervisor::health) {
                    let _ = host.send(
                        "shortcutHealth",
                        json!({
                            "backend": health.backend,
                            "detected_backend": registration.detected_backend,
                            "registered_backend": health.backend,
                            "state": format!("{:?}", health.state),
                            "detail": health.detail,
                            "retry_count": health.retry_count,
                            "warning": "",
                        }),
                    );
                }
            }
            Ok(())
        };
        let mut report = |settings: &Settings| match apply(settings) {
            Ok(()) => String::new(),
            Err(error) => {
                eprintln!("NuxShot: {error:#}");
                format!("全局快捷键：{error}")
            }
        };

        let _ = host.send("shortcuts", json!(report(&initial)));
        for call in requests {
            let save = || -> Result<Settings> {
                let mut next: Settings = serde_json::from_value(call.data().clone())?;
                next.normalize()?;
                next.save()?;
                crate::preferences::update(next.preferences.clone());
                Ok(next)
            };
            match save() {
                Ok(next) => call.resolve(json!({"warning":report(&next),"settings":next})),
                Err(error) => call.reject(error.to_string()),
            }
        }
    });
}

fn launch(command: &str) -> Result<()> {
    if command == "kde" {
        Command::new("systemsettings")
            .arg("kcm_keys")
            .status()
            .or_else(|_| Command::new("kcmshell6").arg("kcm_keys").status())?;
    } else {
        ensure!(
            matches!(
                command,
                "capture" | "delay" | "window" | "full" | "pin" | "pictures"
            ),
            "未知操作"
        );
        ensure!(
            Command::new(std::env::current_exe()?)
                .arg(command)
                .status()?
                .success(),
            "操作失败"
        );
    }
    Ok(())
}

fn actions(host: &HostChannel, window: gtk::Window) {
    let (sender, mut receiver) = mpsc::unbounded();
    for name in ["launch", "directory", "ocrModels", "downloadOcrModel"] {
        let sender = sender.clone();
        host.handle(name, move |call| {
            let _ = sender.unbounded_send(call);
        });
    }
    // `spawn_future_local` owns its future for the lifetime of the GTK main
    // loop. Clone the host handle instead of capturing the borrowed function
    // argument, which keeps the Linux build valid under the `'static` bound.
    let host = host.clone();
    glib::spawn_future_local(async move {
        while let Some(call) = receiver.next().await {
            if call.name() == "directory" {
                let dialog = gtk::FileDialog::builder().title("截图保存目录").build();
                let path = dialog
                    .select_folder_future(Some(&window))
                    .await
                    .ok()
                    .and_then(|file| file.path());
                call.resolve(json!(path));
                continue;
            }
            if call.name() == "ocrModels" {
                match crate::ocr::models() {
                    Ok(value) => call.resolve(value),
                    Err(error) => call.reject(error.to_string()),
                }
                continue;
            }
            if call.name() == "downloadOcrModel" {
                let name = call.data().as_str().unwrap_or_default().to_owned();
                let progress_host = host.clone();
                let result = gio::spawn_blocking(move || {
                    crate::ocr::download_serialized_with_progress(&name, |progress| {
                        let _ = progress_host.send(
                            "ocrDownload",
                            json!({"id": name.clone(), "progress": progress}),
                        );
                    })
                })
                .await;
                match result {
                    Ok(Ok(())) => call.resolve(crate::ocr::models().unwrap_or_else(|_| json!([]))),
                    Ok(Err(error)) => call.reject(error.to_string()),
                    Err(_) => call.reject("OCR 模型下载任务失败"),
                }
                continue;
            }
            let command = call.data().as_str().unwrap_or_default().to_owned();
            let capture = matches!(command.as_str(), "capture" | "delay" | "window" | "full");
            if capture {
                window.set_visible(false);
            }
            let parent = window.clone();
            glib::spawn_future_local(async move {
                let result = gio::spawn_blocking(move || launch(&command)).await;
                if capture {
                    parent.present();
                }
                match result {
                    Ok(Ok(())) => call.resolve(Value::Null),
                    Ok(Err(error)) => call.reject(error.to_string()),
                    Err(_) => call.reject("启动操作失败"),
                }
            });
        }
    });
}

pub fn run(background: bool) -> Result<()> {
    window::init()?;
    let app = gio::Application::new(
        Some("io.github.sun2ot.nuxshot"),
        gio::ApplicationFlags::empty(),
    );
    app.register(gio::Cancellable::NONE)?;
    if app.is_remote() {
        if !background {
            app.activate();
        }
        return Ok(());
    }
    let _hold = app.hold();
    use crate::platform::sdk::TrayProvider;
    let tray = crate::platform::linux_tray::StatusNotifierTray
        .start()
        .map_err(|error| eprintln!("{error}"))
        .ok();
    let window = gtk::Window::builder()
        .title("NuxShot 控制中心")
        .icon_name("nuxshot")
        .default_width(900)
        .default_height(660)
        .hide_on_close(tray.is_some())
        .build();
    crate::icons::attach(&window);
    window.set_size_request(740, 510);
    let app_exit = app.clone();
    if tray.is_none() {
        window.connect_close_request(move |_| {
            app_exit.quit();
            glib::Propagation::Proceed
        });
    }
    nsh_platform_linux::set_ui_sets(vec![controls()]);
    let view = native::app_view();
    let host = view.host();
    let settings = Settings::load().unwrap_or_else(|error| {
        eprintln!("{error:#}");
        Settings::default()
    });
    host.set_params(parameters(&settings, tray.is_some(), crate::icons::logo()));
    actions(&host, window.clone());
    start_worker(&host, settings);
    window.set_child(Some(&view.widget()));
    view.load(native::frontend(UI));
    let silent = std::cell::Cell::new(background && tray.is_some());
    app.connect_activate(move |_| {
        if !silent.replace(false) {
            window.present();
        }
    });
    app.run_with_args(&["nuxshot"]);
    view.stop();
    Ok(())
}
