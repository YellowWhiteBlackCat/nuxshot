//! Platform-neutral lifecycle supervision for shortcut listeners.

use super::core::ShortcutHealth;
use std::{
    sync::{Arc, Mutex},
    thread::JoinHandle,
};

pub struct ShortcutSupervisor {
    health: Arc<Mutex<ShortcutHealth>>,
    watcher: Option<JoinHandle<()>>,
}

impl ShortcutSupervisor {
    #[allow(dead_code)]
    pub fn start(
        listener: JoinHandle<()>,
        backend: impl Into<String>,
        report: impl FnMut(ShortcutHealth) + Send + 'static,
    ) -> Self {
        Self::start_with_reconnect(
            listener,
            backend,
            |_retry| Err("自动重连未配置".to_owned()),
            report,
        )
    }

    pub fn start_with_reconnect(
        listener: JoinHandle<()>,
        backend: impl Into<String>,
        mut reconnect: impl FnMut(u32) -> Result<(JoinHandle<()>, String), String> + Send + 'static,
        mut report: impl FnMut(ShortcutHealth) + Send + 'static,
    ) -> Self {
        let health = Arc::new(Mutex::new(ShortcutHealth::registered(backend)));
        let state = Arc::clone(&health);
        let watcher = std::thread::Builder::new()
            .name("nuxshot-shortcut-supervisor".into())
            .spawn(move || {
                let mut listener = listener;
                let mut retry_count = 0;
                loop {
                    let listener_failed = listener.join().is_err();
                    let detail = if listener_failed {
                        "快捷键监听线程异常退出，正在尝试重新注册".to_owned()
                    } else {
                        "快捷键监听连接已断开，正在尝试重新注册".to_owned()
                    };
                    let mut reconnected = None;
                    let mut last_error = String::new();
                    for _ in 0..3 {
                        retry_count += 1;
                        let backend = state
                            .lock()
                            .map(|current| current.backend.clone())
                            .unwrap_or_else(|_| "unknown".into());
                        let degraded_detail = if retry_count == 1 {
                            detail.clone()
                        } else {
                            format!("{detail}（第 {retry_count} 次）")
                        };
                        let degraded =
                            ShortcutHealth::degraded(backend, degraded_detail, retry_count);
                        if let Ok(mut current) = state.lock() {
                            *current = degraded.clone();
                        }
                        report(degraded);
                        std::thread::sleep(std::time::Duration::from_millis(
                            200_u64.saturating_mul(1_u64 << retry_count.min(5)),
                        ));
                        match reconnect(retry_count) {
                            Ok(next) => {
                                reconnected = Some(next);
                                break;
                            }
                            Err(error) => last_error = error,
                        }
                    }
                    if let Some((next_listener, next_backend)) = reconnected {
                        let registered = ShortcutHealth {
                            backend: next_backend,
                            state: super::core::ShortcutState::Registered,
                            detail: "快捷键已重新注册，监听器正在运行".to_owned(),
                            retry_count,
                        };
                        if let Ok(mut current) = state.lock() {
                            *current = registered.clone();
                        }
                        report(registered);
                        listener = next_listener;
                        continue;
                    }
                    let backend = state
                        .lock()
                        .map(|current| current.backend.clone())
                        .unwrap_or_else(|_| "unknown".into());
                    let disconnected = ShortcutHealth {
                        backend,
                        state: super::core::ShortcutState::Disconnected,
                        detail: format!(
                            "快捷键自动重连失败（尝试 {retry_count} 次）：{last_error}"
                        ),
                        retry_count,
                    };
                    if let Ok(mut current) = state.lock() {
                        *current = disconnected.clone();
                    }
                    report(disconnected);
                    break;
                }
            })
            .ok();
        Self { health, watcher }
    }

    pub fn health(&self) -> ShortcutHealth {
        self.health
            .lock()
            .map(|value| value.clone())
            .unwrap_or_else(|_| ShortcutHealth::disconnected("unknown", "快捷键健康状态锁已损坏"))
    }
}

impl Drop for ShortcutSupervisor {
    fn drop(&mut self) {
        let _ = self.watcher.take();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{sync::mpsc, time::Duration};

    #[test]
    fn listener_exit_becomes_disconnected_health() {
        let (sender, receiver) = mpsc::channel();
        let listener = std::thread::spawn(|| {});
        let supervisor = ShortcutSupervisor::start(listener, "test", move |health| {
            sender.send(health).unwrap();
        });
        let degraded = receiver.recv_timeout(Duration::from_secs(1)).unwrap();
        assert_eq!(degraded.backend, "test");
        assert_eq!(degraded.state, super::super::core::ShortcutState::Degraded);
        let mut health = degraded;
        for _ in 0..3 {
            health = receiver.recv_timeout(Duration::from_secs(5)).unwrap();
            if health.state == super::super::core::ShortcutState::Disconnected {
                break;
            }
        }
        assert_eq!(
            health.state,
            super::super::core::ShortcutState::Disconnected
        );
        assert_eq!(supervisor.health(), health);
    }

    #[test]
    fn reconnect_failure_reports_degraded_then_disconnected() {
        let (sender, receiver) = mpsc::channel();
        let listener = std::thread::spawn(|| {});
        let supervisor = ShortcutSupervisor::start_with_reconnect(
            listener,
            "test",
            |_retry| Err("test reconnect failure".to_owned()),
            move |health| {
                sender.send(health).unwrap();
            },
        );
        let degraded = receiver.recv_timeout(Duration::from_secs(2)).unwrap();
        assert_eq!(degraded.state, super::super::core::ShortcutState::Degraded);
        let mut disconnected = degraded;
        for _ in 0..3 {
            disconnected = receiver.recv_timeout(Duration::from_secs(5)).unwrap();
            if disconnected.state == super::super::core::ShortcutState::Disconnected {
                break;
            }
        }
        assert_eq!(
            disconnected.state,
            super::super::core::ShortcutState::Disconnected
        );
        assert_eq!(supervisor.health(), disconnected);
    }
}
