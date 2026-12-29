//! KDE global shortcut adapter.

use super::{
    core::{PlatformError, ShortcutBinding},
    sdk::ShortcutProvider,
};
use crate::shortcuts::ShortcutAction;
use futures_util::StreamExt;
use std::{collections::HashMap, num::NonZeroUsize, sync::Mutex};
use zbus::message::Type;
use zbus::{Connection, MatchRule, MessageStream, OwnedObjectPath, OwnedVariant, Proxy, Str};

const PORTAL: &str = "org.freedesktop.portal.Desktop";
const OBJECT: &str = "/org/freedesktop/portal/desktop";
const GLOBAL_SHORTCUTS: &str = "org.freedesktop.portal.GlobalShortcuts";
const REQUEST: &str = "org.freedesktop.portal.Request";
const SESSION: &str = "org.freedesktop.portal.Session";

pub struct KdeGlobalShortcuts {
    connection: Connection,
}

pub struct PortalGlobalShortcuts {
    connection: Connection,
    session: Mutex<Option<OwnedObjectPath>>,
}

impl PortalGlobalShortcuts {
    pub fn connect(connection: Connection) -> Result<Self, PlatformError> {
        let owned: bool = zbus::block_on(async {
            let proxy = Proxy::new(
                &connection,
                "org.freedesktop.DBus",
                "/org/freedesktop/DBus",
                "org.freedesktop.DBus",
            )
            .await?;
            proxy.call("NameHasOwner", &(PORTAL,)).await
        })
        .map_err(|error| PlatformError::Unavailable(error.to_string()))?;
        if !owned {
            return Err(PlatformError::Unavailable(
                "xdg-desktop-portal is not running".into(),
            ));
        }
        let introspection: String = zbus::block_on(async {
            let proxy = Proxy::new(
                &connection,
                PORTAL,
                OBJECT,
                "org.freedesktop.DBus.Introspectable",
            )
            .await?;
            proxy.call("Introspect", &()).await
        })
        .map_err(|error| PlatformError::Unavailable(error.to_string()))?;
        if !introspection.contains(&format!("interface name=\"{GLOBAL_SHORTCUTS}\"")) {
            return Err(PlatformError::Unavailable(
                "xdg-desktop-portal 未提供 GlobalShortcuts 接口".into(),
            ));
        }
        Ok(Self {
            connection,
            session: Mutex::new(None),
        })
    }

    fn response(
        &self,
        path: &OwnedObjectPath,
    ) -> Result<HashMap<String, OwnedVariant>, PlatformError> {
        let (code, results): (u32, HashMap<String, OwnedVariant>) = zbus::block_on(async {
            let proxy = Proxy::new(&self.connection, PORTAL, path.as_str(), REQUEST).await?;
            let mut responses = proxy.receive_signal("Response").await?;
            let message = responses
                .next()
                .await
                .ok_or_else(|| zbus::Error::Failure("portal response stream ended".into()))?;
            message.body().deserialize()
        })
        .map_err(|error| {
            PlatformError::Unavailable(format!("invalid portal shortcut response: {error}"))
        })?;
        if code != 0 {
            return Err(if code == 1 {
                PlatformError::UserCancelled
            } else {
                PlatformError::Unavailable(format!("portal shortcut response code {code}"))
            });
        }
        Ok(results)
    }

    fn session_path(
        results: &HashMap<String, OwnedVariant>,
    ) -> Result<OwnedObjectPath, PlatformError> {
        let value = results
            .get("session_handle")
            .ok_or(PlatformError::Unavailable(
                "portal response has no shortcut session".into(),
            ))?
            .try_clone()
            .map_err(|error| PlatformError::Unavailable(error.to_string()))?;
        let path = String::try_from(value)
            .map_err(|error| PlatformError::Unavailable(error.to_string()))?;
        OwnedObjectPath::try_from(path)
            .map_err(|error| PlatformError::Unavailable(error.to_string()))
    }

    fn close_path(&self, path: &OwnedObjectPath) -> Result<(), PlatformError> {
        zbus::block_on(async {
            let proxy = Proxy::new(&self.connection, PORTAL, path.as_str(), SESSION).await?;
            proxy.call::<_, _, ()>("Close", &()).await
        })
        .map_err(|error| PlatformError::Unavailable(error.to_string()))
    }

    fn trigger(value: &str) -> String {
        value
            .split('+')
            .map(|part| part.to_ascii_uppercase())
            .collect::<Vec<_>>()
            .join("+")
    }

    pub fn start_listener(
        &self,
        mut on_action: impl FnMut(ShortcutAction) + Send + 'static,
    ) -> Result<std::thread::JoinHandle<()>, PlatformError> {
        let session = self
            .session
            .lock()
            .map_err(|_| PlatformError::Unavailable("快捷键会话锁已损坏".into()))?
            .clone()
            .ok_or(PlatformError::Unavailable("快捷键会话尚未建立".into()))?;
        let connection = self.connection.clone();
        std::thread::Builder::new()
            .name("nuxshot-portal-shortcuts".into())
            .spawn(move || {
                let result = zbus::block_on(async move {
                    let rule = MatchRule::builder()
                        .msg_type(Type::Signal)
                        .sender(PORTAL)
                        .interface(GLOBAL_SHORTCUTS)
                        .member("Activated")
                        .build()?;
                    let mut messages = MessageStream::for_match_rule(
                        rule,
                        &connection,
                        Some(NonZeroUsize::new(64).expect("non-zero queue")),
                    )
                    .await?;
                    while let Some(message) = messages.next().await {
                        let Ok(message) = message else { continue };
                        let body = message.body();
                        let Ok((active, action, _timestamp, _options)) = body.deserialize::<(
                            OwnedObjectPath,
                            &str,
                            u64,
                            HashMap<String, OwnedVariant>,
                        )>(
                        ) else {
                            continue;
                        };
                        if active == session
                            && let Some(action) = ShortcutAction::from_id(action)
                        {
                            on_action(action);
                        }
                    }
                    Ok::<(), zbus::Error>(())
                });
                if let Err(error) = result {
                    eprintln!("NuxShot: portal shortcut listener stopped: {error}");
                }
            })
            .map_err(|error| PlatformError::Unavailable(error.to_string()))
    }
}

impl ShortcutProvider for PortalGlobalShortcuts {
    fn id(&self) -> &'static str {
        "linux-portal-global-shortcuts"
    }

    fn register(&self, bindings: &[ShortcutBinding]) -> Result<(), PlatformError> {
        if let Some(previous) = self
            .session
            .lock()
            .map_err(|_| PlatformError::Unavailable("快捷键会话锁已损坏".into()))?
            .take()
        {
            let _ = self.close_path(&previous);
        }
        let token = format!("nuxshot_{}", std::process::id());
        let options = HashMap::from([
            (
                "handle_token".to_owned(),
                OwnedVariant::from(Str::from(format!("{token}_request").as_str())),
            ),
            (
                "session_handle_token".to_owned(),
                OwnedVariant::from(Str::from(format!("{token}_session").as_str())),
            ),
        ]);
        let request: OwnedObjectPath = zbus::block_on(async {
            let proxy = Proxy::new(&self.connection, PORTAL, OBJECT, GLOBAL_SHORTCUTS).await?;
            proxy.call("CreateSession", &(options,)).await
        })
        .map_err(|error| PlatformError::Unavailable(error.to_string()))?;
        let session = Self::session_path(&self.response(&request)?)?;
        let shortcuts = bindings
            .iter()
            .filter(|binding| !binding.accelerator.is_empty())
            .map(|binding| {
                let options = HashMap::from([
                    (
                        "description".to_owned(),
                        OwnedVariant::from(Str::from(binding.action.as_str())),
                    ),
                    (
                        "preferred_trigger".to_owned(),
                        OwnedVariant::from(Str::from(Self::trigger(&binding.accelerator).as_str())),
                    ),
                ]);
                (binding.id.clone(), options)
            })
            .collect::<Vec<_>>();
        let request_options: HashMap<String, OwnedVariant> = HashMap::new();
        let request: OwnedObjectPath = zbus::block_on(async {
            let proxy = Proxy::new(&self.connection, PORTAL, OBJECT, GLOBAL_SHORTCUTS).await?;
            proxy
                .call(
                    "BindShortcuts",
                    &(&session, &shortcuts, "", request_options),
                )
                .await
        })
        .map_err(|error| PlatformError::Unavailable(error.to_string()))?;
        self.response(&request)?;
        *self
            .session
            .lock()
            .map_err(|_| PlatformError::Unavailable("快捷键会话锁已损坏".into()))? = Some(session);
        Ok(())
    }

    fn unregister(&self) -> Result<(), PlatformError> {
        let previous = self
            .session
            .lock()
            .map_err(|_| PlatformError::Unavailable("快捷键会话锁已损坏".into()))?
            .take();
        if let Some(previous) = previous {
            self.close_path(&previous)?;
        }
        Ok(())
    }
}

pub enum LinuxShortcuts {
    Kde(KdeGlobalShortcuts),
    Portal {
        portal: PortalGlobalShortcuts,
        kde: KdeGlobalShortcuts,
        active: Mutex<ShortcutBackend>,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ShortcutBackend {
    Portal,
    Kde,
}

impl LinuxShortcuts {
    pub fn new(connection: Connection) -> Self {
        let kde = KdeGlobalShortcuts::new(connection.clone());
        match PortalGlobalShortcuts::connect(connection) {
            Ok(portal) => Self::Portal {
                portal,
                kde,
                active: Mutex::new(ShortcutBackend::Portal),
            },
            Err(_) => Self::Kde(kde),
        }
    }

    pub fn start_listener(
        &self,
        on_action: impl FnMut(ShortcutAction) + Send + 'static,
    ) -> Result<std::thread::JoinHandle<()>, PlatformError> {
        match self {
            Self::Kde(provider) => {
                crate::shortcuts::start_listener(provider.connection.clone(), on_action)
                    .map_err(|error| PlatformError::Unavailable(error.to_string()))
            }
            Self::Portal {
                portal,
                kde,
                active,
            } => match *active
                .lock()
                .map_err(|_| PlatformError::Unavailable("快捷键后端状态锁已损坏".into()))?
            {
                ShortcutBackend::Portal => portal.start_listener(on_action),
                ShortcutBackend::Kde => {
                    crate::shortcuts::start_listener(kde.connection.clone(), on_action)
                        .map_err(|error| PlatformError::Unavailable(error.to_string()))
                }
            },
        }
    }
}

impl ShortcutProvider for LinuxShortcuts {
    fn id(&self) -> &'static str {
        match self {
            Self::Kde(provider) => provider.id(),
            Self::Portal { active, .. } => match active.lock() {
                Ok(backend) => match *backend {
                    ShortcutBackend::Portal => "linux-portal-global-shortcuts",
                    ShortcutBackend::Kde => "linux-kglobalaccel",
                },
                Err(_) => "linux-shortcuts-state-error",
            },
        }
    }

    fn register(&self, bindings: &[ShortcutBinding]) -> Result<(), PlatformError> {
        match self {
            Self::Kde(provider) => provider.register(bindings),
            Self::Portal {
                portal,
                kde,
                active,
            } => match portal.register(bindings) {
                Ok(()) => {
                    *active.lock().map_err(|_| {
                        PlatformError::Unavailable("快捷键后端状态锁已损坏".into())
                    })? = ShortcutBackend::Portal;
                    Ok(())
                }
                Err(portal_error) => {
                    let _ = portal.unregister();
                    match kde.register(bindings) {
                        Ok(()) => {
                            *active.lock().map_err(|_| {
                                PlatformError::Unavailable("快捷键后端状态锁已损坏".into())
                            })? = ShortcutBackend::Kde;
                            eprintln!(
                                "NuxShot: Portal GlobalShortcuts 不可用，已回退 KDE KGlobalAccel: {portal_error}"
                            );
                            Ok(())
                        }
                        Err(kde_error) => Err(PlatformError::Unavailable(format!(
                            "Portal GlobalShortcuts 失败: {portal_error}; KDE KGlobalAccel 失败: {kde_error}"
                        ))),
                    }
                }
            },
        }
    }

    fn unregister(&self) -> Result<(), PlatformError> {
        match self {
            Self::Kde(provider) => provider.unregister(),
            Self::Portal {
                portal,
                kde,
                active,
            } => match *active
                .lock()
                .map_err(|_| PlatformError::Unavailable("快捷键后端状态锁已损坏".into()))?
            {
                ShortcutBackend::Portal => portal.unregister(),
                ShortcutBackend::Kde => kde.unregister(),
            },
        }
    }
}

impl KdeGlobalShortcuts {
    pub fn new(connection: Connection) -> Self {
        Self { connection }
    }
}

impl ShortcutProvider for KdeGlobalShortcuts {
    fn id(&self) -> &'static str {
        "linux-kglobalaccel"
    }

    fn register(&self, bindings: &[ShortcutBinding]) -> Result<(), PlatformError> {
        crate::shortcuts::apply_bindings(&self.connection, bindings)
            .map_err(|error| PlatformError::Unavailable(error.to_string()))
    }
}
