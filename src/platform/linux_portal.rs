//! xdg-desktop-portal Screenshot provider.
//!
//! The portal owns compositor-sensitive selection. Desktop captures are
//! non-interactive; window requests explicitly enter the portal's interactive
//! chooser, while region requests crop a non-interactive desktop capture.

use super::{
    core::{CaptureRequest, CaptureTarget, CapturedFrame, DisplayInfo, PlatformError, Point},
    sdk::CaptureProvider,
};
use futures_util::StreamExt;
use std::{collections::HashMap, path::PathBuf, time::Instant};
use zbus::{Connection, OwnedObjectPath, OwnedVariant, Proxy};

const PORTAL: &str = "org.freedesktop.portal.Desktop";
const OBJECT: &str = "/org/freedesktop/portal/desktop";
const SCREENSHOT: &str = "org.freedesktop.portal.Screenshot";
const REQUEST: &str = "org.freedesktop.portal.Request";

pub struct PortalCapture {
    connection: Connection,
}

impl PortalCapture {
    pub fn connect() -> Result<Self, PlatformError> {
        let connection = zbus::block_on(Connection::session()).map_err(|error| {
            PlatformError::Unavailable(format!("portal session bus unavailable: {error}"))
        })?;
        let owned: bool = zbus::block_on(async {
            let bus = Proxy::new(
                &connection,
                "org.freedesktop.DBus",
                "/org/freedesktop/DBus",
                "org.freedesktop.DBus",
            )
            .await?;
            bus.call("NameHasOwner", &(PORTAL,)).await
        })
        .map_err(|error| PlatformError::Unavailable(error.to_string()))?;
        if !owned {
            return Err(PlatformError::Unavailable(
                "xdg-desktop-portal is not running".into(),
            ));
        }
        Ok(Self { connection })
    }

    fn screenshot(
        &self,
        interactive: bool,
        include_cursor: bool,
    ) -> Result<PathBuf, PlatformError> {
        let (code, results): (u32, HashMap<String, OwnedVariant>) = zbus::block_on(async {
            let proxy = Proxy::new(&self.connection, PORTAL, OBJECT, SCREENSHOT).await?;
            let options = HashMap::from([
                ("interactive", OwnedVariant::from(interactive)),
                ("show-pointer", OwnedVariant::from(include_cursor)),
            ]);
            let request: OwnedObjectPath = proxy.call("Screenshot", &("", options)).await?;
            let request_proxy =
                Proxy::new(&self.connection, PORTAL, request.as_str(), REQUEST).await?;
            let mut responses = request_proxy.receive_signal("Response").await?;
            let message = responses
                .next()
                .await
                .ok_or_else(|| zbus::Error::Failure("portal response stream ended".into()))?;
            message.body().deserialize()
        })
        .map_err(|error| {
            PlatformError::Unavailable(format!("portal screenshot request failed: {error}"))
        })?;
        if code != 0 {
            return Err(if code == 1 {
                PlatformError::UserCancelled
            } else {
                PlatformError::Unavailable(format!("portal response code {code}"))
            });
        }
        let uri = results.get("uri").ok_or(PlatformError::Unavailable(
            "portal response has no screenshot URI".into(),
        ))?;
        let uri = uri.try_clone().map_err(|error| {
            PlatformError::Unavailable(format!("invalid portal screenshot URI: {error}"))
        })?;
        let uri = String::try_from(uri).map_err(|error| {
            PlatformError::Unavailable(format!("invalid portal screenshot URI: {error}"))
        })?;
        file_uri_to_path(&uri)
    }

    fn displays_from_session() -> Result<Vec<DisplayInfo>, PlatformError> {
        crate::capture::screens()
            .map(|screens| {
                screens
                    .into_iter()
                    .map(|screen| DisplayInfo {
                        id: screen.name.clone(),
                        name: screen.name.clone(),
                        bounds: super::core::Rect {
                            x: screen.bounds.x,
                            y: screen.bounds.y,
                            w: screen.bounds.w,
                            h: screen.bounds.h,
                        },
                        scale: f64::from(screen.scale),
                    })
                    .collect()
            })
            .map_err(|error| PlatformError::Unavailable(error.to_string()))
    }

    fn crop_display(
        frame: CapturedFrame,
        display: &DisplayInfo,
        displays: &[DisplayInfo],
    ) -> Result<CapturedFrame, PlatformError> {
        if displays.len() == 1 {
            return Ok(frame);
        }
        let left = displays
            .iter()
            .map(|item| item.bounds.x)
            .fold(f64::INFINITY, f64::min);
        let top = displays
            .iter()
            .map(|item| item.bounds.y)
            .fold(f64::INFINITY, f64::min);
        let width = displays
            .iter()
            .map(|item| item.bounds.right() - left)
            .fold(0., f64::max);
        let height = displays
            .iter()
            .map(|item| item.bounds.bottom() - top)
            .fold(0., f64::max);
        if width <= 0. || height <= 0. {
            return Err(PlatformError::InvalidData("显示器布局无效"));
        }
        let scale_x = frame.pixels.width as f64 / width;
        let scale_y = frame.pixels.height as f64 / height;
        let x = ((display.bounds.x - left) * scale_x).round().max(0.) as u32;
        let y = ((display.bounds.y - top) * scale_y).round().max(0.) as u32;
        let right = ((display.bounds.right() - left) * scale_x)
            .round()
            .min(frame.pixels.width as f64) as u32;
        let bottom = ((display.bounds.bottom() - top) * scale_y)
            .round()
            .min(frame.pixels.height as f64) as u32;
        Ok(CapturedFrame {
            pixels: frame
                .pixels
                .crop(x, y, right.saturating_sub(x), bottom.saturating_sub(y))?,
            origin: Point {
                x: display.bounds.x,
                y: display.bounds.y,
            },
            scale: display.scale,
            source: "linux-portal/display".into(),
        })
    }

    fn crop_area(
        frame: CapturedFrame,
        area: super::core::Rect,
        displays: &[DisplayInfo],
    ) -> Result<CapturedFrame, PlatformError> {
        if area.w <= 0. || area.h <= 0. {
            return Err(PlatformError::InvalidData("区域尺寸无效"));
        }
        let left = displays
            .iter()
            .map(|item| item.bounds.x)
            .fold(f64::INFINITY, f64::min);
        let top = displays
            .iter()
            .map(|item| item.bounds.y)
            .fold(f64::INFINITY, f64::min);
        let width = displays
            .iter()
            .map(|item| item.bounds.right() - left)
            .fold(0., f64::max);
        let height = displays
            .iter()
            .map(|item| item.bounds.bottom() - top)
            .fold(0., f64::max);
        if width <= 0. || height <= 0. {
            return Err(PlatformError::InvalidData("显示器布局无效"));
        }
        let scale_x = frame.pixels.width as f64 / width;
        let scale_y = frame.pixels.height as f64 / height;
        let x = ((area.x - left) * scale_x).round().max(0.) as u32;
        let y = ((area.y - top) * scale_y).round().max(0.) as u32;
        let right = ((area.right() - left) * scale_x)
            .round()
            .min(frame.pixels.width as f64) as u32;
        let bottom = ((area.bottom() - top) * scale_y)
            .round()
            .min(frame.pixels.height as f64) as u32;
        let pixels = frame
            .pixels
            .crop(x, y, right.saturating_sub(x), bottom.saturating_sub(y))?;
        Ok(CapturedFrame {
            pixels,
            origin: Point {
                x: area.x,
                y: area.y,
            },
            scale: scale_x,
            source: "linux-portal/area".into(),
        })
    }
}

impl CaptureProvider for PortalCapture {
    fn id(&self) -> &'static str {
        "linux-portal"
    }

    fn displays(&self) -> Result<Vec<DisplayInfo>, PlatformError> {
        Self::displays_from_session()
    }

    fn capture(&self, request: CaptureRequest) -> Result<CapturedFrame, PlatformError> {
        let started = Instant::now();
        let target = request.target;
        let interactive = match &target {
            CaptureTarget::Desktop => false,
            CaptureTarget::Window(_) => true,
            CaptureTarget::Display(_) => false,
            // xdg-desktop-portal has no area argument. Capture the desktop
            // without an interactive chooser and crop it below so scroll
            // sampling never opens a second screenshot request.
            CaptureTarget::Area(_) => false,
        };
        let path = self.screenshot(interactive, request.include_cursor)?;
        let image = super::image::load_png(&path)?;
        crate::capture::profile_capture(
            "portal",
            format_args!(
                "target={} elapsed_ms={:.2} pixels={}x{} path={}",
                match &target {
                    CaptureTarget::Desktop => "desktop",
                    CaptureTarget::Window(_) => "window",
                    CaptureTarget::Display(_) => "display",
                    CaptureTarget::Area(_) => "area",
                },
                started.elapsed().as_secs_f64() * 1000.,
                image.width,
                image.height,
                path.display(),
            ),
        );
        let frame = CapturedFrame {
            pixels: image,
            origin: Point::default(),
            scale: 1.,
            source: "linux-portal/screenshot".into(),
        };
        if let CaptureTarget::Display(id) = target {
            let displays = Self::displays_from_session()?;
            let display = displays
                .iter()
                .find(|display| display.id == id)
                .ok_or_else(|| PlatformError::Unavailable(format!("显示器不存在: {id}")))?;
            return Self::crop_display(frame, display, &displays);
        }
        if let CaptureTarget::Area(area) = target {
            return Self::crop_area(frame, area, &Self::displays_from_session()?);
        }
        Ok(frame)
    }
}

fn file_uri_to_path(uri: &str) -> Result<PathBuf, PlatformError> {
    let encoded = uri
        .strip_prefix("file://")
        .ok_or(PlatformError::InvalidData("portal URI is not a file URI"))?;
    let mut bytes = Vec::with_capacity(encoded.len());
    let raw = encoded.as_bytes();
    let mut index = 0;
    while index < raw.len() {
        if raw[index] == b'%' {
            if index + 2 >= raw.len() {
                return Err(PlatformError::InvalidData("truncated URI escape"));
            }
            let high = (raw[index + 1] as char).to_digit(16);
            let low = (raw[index + 2] as char).to_digit(16);
            let (Some(high), Some(low)) = (high, low) else {
                return Err(PlatformError::InvalidData("invalid URI escape"));
            };
            bytes.push((high * 16 + low) as u8);
            index += 3;
        } else {
            bytes.push(raw[index]);
            index += 1;
        }
    }
    let path = PathBuf::from(
        String::from_utf8(bytes)
            .map_err(|_| PlatformError::InvalidData("portal URI is not UTF-8"))?,
    );
    if path.is_absolute() {
        Ok(path)
    } else {
        Err(PlatformError::InvalidData("portal URI is not absolute"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn decodes_file_uri() {
        assert_eq!(
            file_uri_to_path("file:///tmp/a%20b.png").unwrap(),
            PathBuf::from("/tmp/a b.png")
        );
    }
    #[test]
    fn rejects_non_file_uri() {
        assert!(file_uri_to_path("https://example.invalid/a").is_err());
    }

    #[test]
    fn crops_area_from_a_noninteractive_desktop_frame() {
        let frame = CapturedFrame {
            pixels: crate::platform::core::PixelBuffer::new(
                4,
                2,
                [
                    1, 2, 3, 255, 4, 5, 6, 255, 7, 8, 9, 255, 10, 11, 12, 255, 13, 14, 15, 255, 16,
                    17, 18, 255, 19, 20, 21, 255, 22, 23, 24, 255,
                ]
                .to_vec(),
            )
            .unwrap(),
            origin: Point::default(),
            scale: 1.,
            source: "test".into(),
        };
        let displays = vec![DisplayInfo {
            id: "display".into(),
            name: "display".into(),
            bounds: crate::platform::core::Rect {
                x: 0.,
                y: 0.,
                w: 4.,
                h: 2.,
            },
            scale: 1.,
        }];
        let cropped = PortalCapture::crop_area(
            frame,
            crate::platform::core::Rect {
                x: 1.,
                y: 0.,
                w: 2.,
                h: 2.,
            },
            &displays,
        )
        .unwrap();
        assert_eq!(cropped.pixels.width, 2);
        assert_eq!(cropped.pixels.height, 2);
        assert_eq!(
            cropped.pixels.rgba,
            [4, 5, 6, 255, 7, 8, 9, 255, 16, 17, 18, 255, 19, 20, 21, 255]
        );
        assert_eq!(cropped.source, "linux-portal/area");
    }
}
