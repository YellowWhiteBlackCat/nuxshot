use super::{copy, recognize, save, screen, success};
use crate::{
    editor::{Action, Editor},
    graphics::{Image, Point, Rect, pt, rect},
    panel,
    platform::{core, host::PlatformServices},
    preferences, scroll,
};
use anyhow::{Result, ensure};
use std::{
    ptr::{null, null_mut},
    time::{Duration, Instant},
};
use windows_sys::{
    Win32::{
        Foundation::{HWND, POINT, RECT},
        Graphics::{Dwm::DwmFlush, Gdi::*},
        System::LibraryLoader::GetModuleHandleW,
        UI::{HiDpi::GetDpiForSystem, Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
    },
    core::w,
};

struct Popup(HWND);
impl Drop for Popup {
    fn drop(&mut self) {
        unsafe {
            DestroyWindow(self.0);
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum PinAction {
    Edit,
    Copy,
    Save,
    Ocr,
    Qr,
    Close,
}

fn pin_menu(window: HWND) -> Option<PinAction> {
    const FIRST: usize = 1;
    let menu = unsafe { CreatePopupMenu() };
    if menu.is_null() {
        return None;
    }
    let items = [
        ("编辑截图", PinAction::Edit),
        ("复制到剪贴板", PinAction::Copy),
        ("保存图片", PinAction::Save),
        ("识别文字（OCR）", PinAction::Ocr),
        ("识别二维码", PinAction::Qr),
        ("关闭贴图", PinAction::Close),
    ];
    unsafe {
        for (index, (label, _)) in items.iter().enumerate() {
            AppendMenuW(menu, MF_STRING, FIRST + index, super::wide(label).as_ptr());
        }
        let mut cursor = POINT::default();
        GetCursorPos(&mut cursor);
        SetForegroundWindow(window);
        let id = TrackPopupMenu(
            menu,
            TPM_RETURNCMD | TPM_RIGHTBUTTON,
            cursor.x,
            cursor.y,
            0,
            window,
            null(),
        );
        PostMessageW(window, WM_NULL, 0, 0);
        DestroyMenu(menu);
        items
            .get((id as usize).wrapping_sub(FIRST))
            .map(|(_, action)| *action)
    }
}

unsafe extern "system" fn procedure(
    window: HWND,
    message: u32,
    param: usize,
    data: isize,
) -> isize {
    unsafe {
        match message {
            WM_CLOSE => {
                PostMessageW(window, WM_APP, 0, 0);
                0
            }
            WM_ERASEBKGND => 1,
            _ => DefWindowProcW(window, message, param, data),
        }
    }
}

impl Popup {
    fn new(title: &str, bounds: Rect, flags: u32) -> Result<Self> {
        unsafe {
            let class = WNDCLASSW {
                style: CS_DBLCLKS,
                hInstance: GetModuleHandleW(null()),
                lpfnWndProc: Some(procedure),
                hCursor: LoadCursorW(null_mut(), if flags == 0 { IDC_CROSS } else { IDC_ARROW }),
                lpszClassName: w!("NuxShot.Overlay"),
                ..Default::default()
            };
            RegisterClassW(&class);
            let handle = CreateWindowExW(
                WS_EX_TOPMOST | WS_EX_TOOLWINDOW | flags,
                class.lpszClassName,
                super::wide(title).as_ptr(),
                WS_POPUP | WS_CLIPCHILDREN,
                bounds.x as i32,
                bounds.y as i32,
                bounds.w as i32,
                bounds.h as i32,
                null_mut(),
                null_mut(),
                class.hInstance,
                null(),
            );
            ensure!(
                !handle.is_null(),
                "无法创建窗口：{}",
                std::io::Error::last_os_error()
            );
            Ok(Self(handle))
        }
    }
    fn show(&self, activate: bool) {
        unsafe {
            ShowWindow(self.0, if activate { SW_SHOW } else { SW_SHOWNOACTIVATE });
            if IsWindowVisible(self.0) == 0 {
                ShowWindow(self.0, SW_SHOWNOACTIVATE);
            }
            if activate {
                SetForegroundWindow(self.0);
                SetFocus(self.0);
            }
            self.redraw();
        }
    }
    fn redraw(&self) {
        unsafe {
            InvalidateRect(self.0, null(), 0);
        }
    }
    fn paint(&self, image: &Image) {
        unsafe {
            let mut paint = PAINTSTRUCT::default();
            let context = BeginPaint(self.0, &mut paint);
            let mut area = RECT::default();
            GetClientRect(self.0, &mut area);
            SetStretchBltMode(context, HALFTONE);
            StretchDIBits(
                context,
                0,
                0,
                area.right,
                area.bottom,
                0,
                0,
                image.w,
                image.h,
                image.pixels().as_ptr().cast(),
                &screen::info(image),
                DIB_RGB_COLORS,
                SRCCOPY,
            );
            EndPaint(self.0, &paint);
        }
    }
}

fn event() -> Option<MSG> {
    let mut message = MSG::default();
    (unsafe { GetMessageW(&mut message, null_mut(), 0, 0) } > 0).then_some(message)
}
fn dispatch(message: &MSG) {
    unsafe {
        TranslateMessage(message);
        DispatchMessageW(message);
    }
}
fn down(key: u16) -> bool {
    unsafe { GetKeyState(key as i32) < 0 }
}
fn wheel(message: &MSG) -> i32 {
    ((message.wParam >> 16) as i16).signum() as i32
}
fn key(code: usize) -> u32 {
    match code as u16 {
        VK_ESCAPE => 0xff1b,
        VK_RETURN => 0xff0d,
        VK_LEFT..=VK_DOWN => 0xff51 + code as u32 - VK_LEFT as u32,
        _ => code as u32,
    }
}

struct WindowSearch {
    owner: HWND,
    point: POINT,
    candidate: Option<RECT>,
}

unsafe extern "system" fn find_window(hwnd: HWND, data: isize) -> i32 {
    let search = unsafe { &mut *(data as *mut WindowSearch) };
    if hwnd == search.owner || unsafe { IsWindowVisible(hwnd) } == 0 {
        return 1;
    }
    let style = unsafe { GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32 };
    if style & WS_EX_TOOLWINDOW != 0 {
        return 1;
    }
    let mut area = RECT::default();
    if unsafe { GetWindowRect(hwnd, &mut area) } != 0
        && search.point.x >= area.left
        && search.point.x < area.right
        && search.point.y >= area.top
        && search.point.y < area.bottom
        && area.right - area.left >= 24
        && area.bottom - area.top >= 24
    {
        search.candidate = Some(area);
        return 0;
    }
    1
}

fn native_window_hover(
    owner: HWND,
    point: POINT,
    scale: f64,
    origin: Point,
    bounds: Rect,
) -> Option<Rect> {
    // EnumWindows follows z-order and includes other applications. This
    // avoids hiding the capture overlay on every mouse move and still finds
    // the real top-level window under the pointer.
    let mut search = WindowSearch {
        owner,
        point,
        candidate: None,
    };
    unsafe {
        EnumWindows(
            Some(find_window),
            (&mut search as *mut WindowSearch).cast::<()>() as isize,
        );
    }
    let area = search.candidate?;
    let a = bounds.constrain(pt(
        (area.left as f64 - origin.x) / scale,
        (area.top as f64 - origin.y) / scale,
    ));
    let b = bounds.constrain(pt(
        (area.right as f64 - origin.x) / scale,
        (area.bottom as f64 - origin.y) / scale,
    ));
    let candidate = Rect::between(a, b);
    (candidate.w >= 24. && candidate.h >= 24.).then_some(candidate)
}

fn paint_editor_frame(
    window: &Popup,
    buffer: &mut Image,
    editor: &Editor,
    loaded: bool,
    bounds: Rect,
    fit: f64,
    scale: f64,
) {
    if !loaded {
        buffer.data.copy_from_slice(editor.image.pixels());
    }
    {
        let canvas = buffer.canvas();
        if loaded {
            canvas.block(rect(0., 0., bounds.w, bounds.h), 0., 0x182233, 1.);
            canvas.image(&editor.image, 0., 0., fit, fit);
        }
        canvas.scale(scale, scale);
        panel::paint(&canvas, editor, true);
    }
    window.paint(buffer);
}

fn type_text(window: &Popup, at: Point, scale: f64, editor: &mut Editor) -> Result<()> {
    unsafe {
        let view_width = (editor.viewport.w * scale) as i32;
        let view_height = (editor.viewport.h * scale) as i32;
        let width = view_width.min((360. * scale) as i32);
        let height = view_height.min((66. * scale) as i32);
        let field = CreateWindowExW(
            WS_EX_CLIENTEDGE,
            w!("EDIT"),
            null(),
            WS_VISIBLE | WS_CHILD | WS_VSCROLL | ES_MULTILINE as u32 | ES_AUTOVSCROLL as u32,
            ((at.x * scale) as i32).clamp(0, view_width - width),
            ((at.y * scale) as i32).clamp(0, view_height - height),
            width,
            height,
            window.0,
            null_mut(),
            null_mut(),
            null(),
        );
        ensure!(!field.is_null(), "无法打开文字输入框");
        SendMessageW(
            field,
            WM_SETFONT,
            GetStockObject(DEFAULT_GUI_FONT) as usize,
            1,
        );
        SetFocus(field);
        while let Some(message) = event() {
            match message.message {
                WM_APP | WM_RBUTTONDOWN => break,
                WM_KEYDOWN if message.wParam == VK_ESCAPE as usize => break,
                WM_KEYDOWN if message.wParam == VK_RETURN as usize && !down(VK_SHIFT) => {}
                WM_LBUTTONDOWN if message.hwnd == window.0 => {}
                _ => {
                    dispatch(&message);
                    continue;
                }
            }
            let mut text = vec![0; GetWindowTextLengthW(field) as usize + 1];
            let count = GetWindowTextW(field, text.as_mut_ptr(), text.len() as i32);
            editor.text(at, String::from_utf16_lossy(&text[..count as usize]));
            break;
        }
        DestroyWindow(field);
        SetFocus(window.0);
    }
    Ok(())
}

pub fn edit(image: Image, origin: Point, loaded: bool) -> Result<Option<(Action, Editor)>> {
    let scale = (unsafe { GetDpiForSystem() } as f64 / 96.).max(1.);
    let mut bounds = rect(origin.x, origin.y, image.w as f64, image.h as f64);
    let mut fit = 1.;
    if loaded {
        bounds.w = unsafe { GetSystemMetrics(SM_CXSCREEN) } as f64;
        bounds.h = unsafe { GetSystemMetrics(SM_CYSCREEN) } as f64;
        fit = (bounds.w / image.w as f64)
            .min((bounds.h - 110. * scale).max(1.) / image.h as f64)
            .min(1.);
    }
    let window = Popup::new("NuxShot · 截图标注", bounds, 0)?;
    let mut buffer = Image::new(bounds.w as i32, bounds.h as i32)?;
    let width = image.w as f64 * fit / scale;
    let height = image.h as f64 * fit / scale;
    let mut editor = Editor::new(image, width, height);
    if loaded {
        editor.viewport = rect(0., 0., bounds.w / scale, bounds.h / scale);
        editor.selection = Some(editor.bounds);
    }
    let mut pointer = POINT::default();
    unsafe {
        GetCursorPos(&mut pointer);
    }
    editor.cursor = pt(
        (pointer.x as f64 - origin.x) / scale,
        (pointer.y as f64 - origin.y) / scale,
    );
    window.show(true);
    // Paint the first frame synchronously. WM_PAINT is a low-priority message
    // and can otherwise wait behind mouse input, leaving the crosshair visible
    // while the selection border and toolbar are still missing.
    paint_editor_frame(&window, &mut buffer, &editor, loaded, bounds, fit, scale);
    while let Some(message) = event() {
        let point = pt(
            message.lParam as i16 as f64 / scale,
            (message.lParam >> 16) as i16 as f64 / scale,
        );
        let action = match message.message {
            WM_PAINT if message.hwnd == window.0 => {
                paint_editor_frame(&window, &mut buffer, &editor, loaded, bounds, fit, scale);
                continue;
            }
            WM_APP | WM_QUIT => break,
            WM_RBUTTONDOWN if editor.selection.is_some() => {
                editor.reset();
                None
            }
            WM_RBUTTONDOWN => break,
            WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => {
                let result = editor.press(point, message.message == WM_LBUTTONDBLCLK);
                if !editor.idle() {
                    unsafe {
                        SetCapture(window.0);
                    }
                }
                result
            }
            WM_LBUTTONUP => {
                unsafe {
                    ReleaseCapture();
                }
                editor.release(point);
                None
            }
            WM_MOUSEMOVE => {
                editor.motion(point);
                if editor.idle() && editor.selection.is_none() && preferences::current().snap {
                    let screen = POINT {
                        x: (origin.x + point.x * scale).round() as i32,
                        y: (origin.y + point.y * scale).round() as i32,
                    };
                    if let Some(candidate) =
                        native_window_hover(window.0, screen, scale, origin, editor.bounds)
                    {
                        editor.hover = Some(candidate);
                    }
                }
                None
            }
            WM_MOUSEWHEEL => Some(Action::Size(wheel(&message))),
            WM_KEYDOWN => editor.key(key(message.wParam), down(VK_CONTROL), down(VK_SHIFT)),
            _ => {
                dispatch(&message);
                continue;
            }
        };
        match action.and_then(|action| editor.act(action)) {
            Some(Action::Cancel) => break,
            Some(Action::Type(at)) => {
                type_text(&window, at, scale, &mut editor)?;
            }
            Some(action) => return Ok(Some((action, editor))),
            None => (),
        }
        window.redraw();
        paint_editor_frame(&window, &mut buffer, &editor, loaded, bounds, fit, scale);
    }
    Ok(None)
}

fn pin_editor(services: &PlatformServices, image: &Image) -> Result<()> {
    let source = Image::from_data(image.w, image.h, image.pixels().to_vec())?;
    // Reopen the pinned bitmap in the same local editor used for a normal
    // screenshot.  The loaded-file mode intentionally expands to a full
    // screen canvas, which is useful for opening a file but makes a pin edit
    // feel like a new capture instead of a continuation of the pin workflow.
    let Some((action, editor)) = edit(source, pt(0., 0.), false)? else {
        return Ok(());
    };
    let selection = editor.selection.unwrap_or(editor.bounds);
    let image = editor.export()?;
    match action {
        Action::Copy => copy(services, &image),
        Action::Save => save(services, &image),
        Action::Ocr | Action::Qr => {
            let value = recognize(&image, action == Action::Qr)?;
            services.write_clipboard_text(&value)?;
            success(
                services,
                &format!("已复制 {} 个字符", value.chars().count()),
            );
            Ok(())
        }
        Action::Pin => pin(services, &image, pt(selection.x, selection.y)),
        _ => Ok(()),
    }
}

fn run_pin_action(services: &PlatformServices, image: &Image, action: PinAction) -> Result<bool> {
    match action {
        PinAction::Edit => {
            pin_editor(services, image)?;
            Ok(false)
        }
        PinAction::Copy => {
            copy(services, image)?;
            Ok(false)
        }
        PinAction::Save => {
            save(services, image)?;
            Ok(false)
        }
        PinAction::Ocr | PinAction::Qr => {
            let value = recognize(image, action == PinAction::Qr)?;
            services.write_clipboard_text(&value)?;
            success(
                services,
                &format!("已复制 {} 个字符", value.chars().count()),
            );
            Ok(false)
        }
        PinAction::Close => Ok(true),
    }
}

pub fn pin(services: &PlatformServices, image: &Image, mut origin: Point) -> Result<()> {
    let desktop = screen::desktop();
    let prefs = preferences::current();
    let (width, height) = (image.w as f64, image.h as f64);
    let max = (desktop.w / width).min(desktop.h / height).min(8.);
    let min = (35. / width.max(height)).min(max);
    let mut zoom = (prefs.zoom as f64 / 100.).clamp(min, max);
    let mut opacity = prefs.opacity as f64 / 100.;
    let window = Popup::new("NuxShot · 贴图", image.bounds(), WS_EX_LAYERED)?;
    let mut drag = None;
    let mut first = true;
    loop {
        let (wide, tall) = (
            (width * zoom).round().max(1.),
            (height * zoom).round().max(1.),
        );
        origin.x = origin
            .x
            .clamp(desktop.x, desktop.x + (desktop.w - wide).max(0.));
        origin.y = origin
            .y
            .clamp(desktop.y, desktop.y + (desktop.h - tall).max(0.));
        unsafe {
            SetLayeredWindowAttributes(window.0, 0, (opacity * 255.) as u8, LWA_ALPHA);
            SetWindowPos(
                window.0,
                HWND_TOPMOST,
                origin.x as i32,
                origin.y as i32,
                wide as i32,
                tall as i32,
                SWP_NOACTIVATE,
            );
        }
        if first {
            window.show(true);
            first = false;
        }
        window.redraw();
        loop {
            let Some(message) = event() else {
                return Ok(());
            };
            match message.message {
                WM_PAINT if message.hwnd == window.0 => window.paint(image),
                WM_APP | WM_LBUTTONDBLCLK => return Ok(()),
                WM_RBUTTONDOWN => {
                    if let Some(action) = pin_menu(window.0)
                        && run_pin_action(services, image, action)?
                    {
                        return Ok(());
                    }
                }
                WM_KEYDOWN if message.wParam == VK_ESCAPE as usize => return Ok(()),
                WM_KEYDOWN if down(VK_CONTROL) && message.wParam == 0x43 => copy(services, image)?,
                WM_KEYDOWN if down(VK_CONTROL) && message.wParam == 0x53 => save(services, image)?,
                WM_LBUTTONDOWN => {
                    unsafe {
                        SetCapture(window.0);
                    }
                    drag = Some(pt(
                        message.pt.x as f64 - origin.x,
                        message.pt.y as f64 - origin.y,
                    ));
                }
                WM_LBUTTONUP => {
                    unsafe {
                        ReleaseCapture();
                    }
                    drag = None;
                }
                WM_MOUSEMOVE if drag.is_some() => {
                    if let Some(anchor) = drag {
                        origin = pt(
                            message.pt.x as f64 - anchor.x,
                            message.pt.y as f64 - anchor.y,
                        );
                    }
                    break;
                }
                WM_MOUSEWHEEL => {
                    let delta = wheel(&message);
                    if down(VK_CONTROL) {
                        opacity = (opacity + delta as f64 * 0.08).clamp(0.2, 1.);
                    } else {
                        let next = (zoom * 1.12f64.powi(delta)).clamp(min, max);
                        origin.x += width * (zoom - next) / 2.;
                        origin.y += height * (zoom - next) / 2.;
                        zoom = next;
                    }
                    break;
                }
                _ => dispatch(&message),
            }
        }
    }
}

fn preview(strip: &scroll::Strip, area: Rect, bounds: Rect) -> Result<Image> {
    let mut image = Image::new(bounds.w as i32, bounds.h as i32)?;
    let width = (image.w - 12) as usize;
    let height = (image.h - 60) as usize;
    for (row, rgb) in strip
        .thumbnail(width, height)
        .chunks_exact(width * 3)
        .enumerate()
    {
        let start = ((row + 6) * image.w as usize + 6) * 4;
        for (pixel, color) in image.data[start..]
            .chunks_exact_mut(4)
            .zip(rgb.chunks_exact(3))
        {
            pixel.copy_from_slice(&[color[2], color[1], color[0], 255]);
        }
    }
    {
        let canvas = image.canvas();
        canvas.text(
            pt(bounds.w / 2., bounds.h - 38.),
            &format!("{} × {}", area.w, strip.height()),
            15.,
            0x51eed1,
            true,
        );
        canvas.text(
            pt(bounds.w / 2., bounds.h - 15.),
            "左键完成 · 右键取消",
            13.,
            0xffffff,
            true,
        );
    }
    Ok(image)
}

fn scroll_frame(
    background: &Image,
    preview: &Image,
    desktop: Rect,
    preview_bounds: Rect,
    selection: Rect,
) -> Result<Image> {
    let mut frame = Image::from_bytes(background.w, background.h, background.pixels())?;
    {
        let frame_bounds = frame.bounds();
        let canvas = frame.canvas();
        // Keep the selected page readable while the fixed desktop context is
        // dimmed. A full-frame veil hides the content being scrolled.
        let selection = rect(
            selection.x - desktop.x,
            selection.y - desktop.y,
            selection.w,
            selection.h,
        );
        let shade = |area: Rect| {
            if area.w > 0. && area.h > 0. {
                canvas.block(area, 0., 0x06101e, 0.44);
            }
        };
        shade(rect(
            frame_bounds.x,
            frame_bounds.y,
            frame_bounds.w,
            selection.y,
        ));
        shade(rect(
            frame_bounds.x,
            selection.bottom(),
            frame_bounds.w,
            frame_bounds.bottom() - selection.bottom(),
        ));
        shade(rect(frame_bounds.x, selection.y, selection.x, selection.h));
        shade(rect(
            selection.right(),
            selection.y,
            frame_bounds.right() - selection.right(),
            selection.h,
        ));
        canvas.image(
            preview,
            preview_bounds.x - desktop.x,
            preview_bounds.y - desktop.y,
            1.,
            1.,
        );
        canvas.color(0x51eed1, 1.);
        canvas.rounded(selection.inset(-0.7), 0.);
        canvas.stroke(1.4);
    }
    Ok(frame)
}

fn forward_wheel(window: &Popup, message: &MSG) {
    unsafe {
        let mut cursor = POINT::default();
        if GetCursorPos(&mut cursor) == 0 {
            return;
        }
        // The full-screen confirmation surface owns the pointer. Temporarily
        // remove it while forwarding the wheel to the window below, then
        // restore and re-activate the fixed desktop frame.
        ShowWindow(window.0, SW_HIDE);
        let target = WindowFromPoint(cursor);
        if !target.is_null() && target != window.0 {
            let foreground = GetAncestor(target, GA_ROOT);
            if !foreground.is_null() {
                SetForegroundWindow(foreground);
            }
            // Re-inject the wheel through the normal input path after the
            // overlay is hidden. Sending WM_MOUSEWHEEL directly to the HWND
            // under the pointer skips the target thread's input queue, which
            // makes Chromium and some native controls ignore the event.
            // mouse_event preserves the original delta and lets Windows route
            // the message to the foreground window just as a physical wheel
            // tick would be routed.
            let delta = (message.wParam >> 16) as i16 as i32;
            let flags = if message.message == WM_MOUSEHWHEEL {
                MOUSEEVENTF_HWHEEL
            } else {
                MOUSEEVENTF_WHEEL
            };
            mouse_event(flags, 0, 0, delta, 0);
        }
        // WM_MOUSEWHEEL is posted to the focused window. Re-activate the
        // overlay so the next physical wheel tick reaches this loop too.
        window.show(true);
    }
}

pub fn scroll_capture(origin: Point, selection: Rect) -> Result<Option<Image>> {
    ensure!(
        selection.w >= 90. && selection.h >= 120.,
        "请框选至少 90 × 120 的滚动区域"
    );
    let area = core::Rect {
        x: origin.x + selection.x,
        y: origin.y + selection.y,
        w: selection.w,
        h: selection.h,
    };
    let desktop = screen::desktop();
    let selected = rect(
        origin.x + selection.x,
        origin.y + selection.y,
        selection.w,
        selection.h,
    );
    let relative_selection = rect(
        selected.x - desktop.x,
        selected.y - desktop.y,
        selected.w,
        selected.h,
    );
    let preview_bounds =
        scroll::preview_bounds(rect(0., 0., desktop.w, desktop.h), relative_selection);
    let bounds = rect(
        desktop.x + preview_bounds.x,
        desktop.y + preview_bounds.y,
        preview_bounds.w,
        preview_bounds.h,
    );
    let background = screen::grab(desktop, false)?;
    let desktop_graphics = rect(desktop.x, desktop.y, desktop.w, desktop.h);
    // Keep the scroll overlay active so Windows posts WM_MOUSEWHEEL to this
    // message loop. A no-activate overlay leaves wheel input with the
    // previously focused application and makes forwarding depend on the
    // target window implementation.
    let window = Popup::new("NuxShot · 滚动长截图", desktop_graphics, 0)?;
    let prefs = preferences::current();
    // The confirmation surface covers the entire desktop. Exclude it from
    // captures whenever Windows supports display affinity, and fall back to
    // hiding it during each sample when affinity is unavailable. Checking the
    // preview card bounds here is insufficient because that card is normally
    // placed outside the selected area while the full-screen surface still
    // covers it.
    let hide = unsafe { SetWindowDisplayAffinity(window.0, WDA_EXCLUDEFROMCAPTURE) == 0 };
    unsafe {
        DwmFlush();
    }
    let mut strip = scroll::Strip::new(screen::grab(area, false)?);
    let first = strip.height();
    let mut frame = scroll_frame(
        &background,
        &preview(&strip, selected, bounds)?,
        desktop_graphics,
        bounds,
        selected,
    )?;
    window.show(true);
    window.paint(&frame);
    let mut changed = Instant::now();
    ensure!(
        unsafe { SetTimer(window.0, 1, prefs.scroll_interval as u32, None) } != 0,
        "无法开始采样"
    );
    while let Some(message) = event() {
        match message.message {
            WM_PAINT if message.hwnd == window.0 => window.paint(&frame),
            WM_RBUTTONDOWN | WM_APP => return Ok(None),
            WM_LBUTTONDOWN => break,
            WM_MOUSEWHEEL | WM_MOUSEHWHEEL => forward_wheel(&window, &message),
            WM_TIMER if message.hwnd == window.0 && message.wParam == 1 => {
                if unsafe { GetAsyncKeyState(VK_ESCAPE as i32) } < 0 {
                    return Ok(None);
                }
                let pause = if first == strip.height() {
                    prefs.scroll_pause.max(8)
                } else {
                    prefs.scroll_pause
                };
                if changed.elapsed() >= Duration::from_secs(pause) {
                    break;
                }
                if hide {
                    unsafe {
                        ShowWindow(window.0, SW_HIDE);
                        DwmFlush();
                    }
                }
                let next = screen::grab(area, false)?;
                if hide {
                    window.show(true);
                }
                if strip.push(next)? {
                    changed = Instant::now();
                    frame = scroll_frame(
                        &background,
                        &preview(&strip, selected, bounds)?,
                        desktop_graphics,
                        bounds,
                        selected,
                    )?;
                    window.redraw();
                    window.paint(&frame);
                }
            }
            _ => dispatch(&message),
        }
    }
    Ok(Some(strip.finish(first)?))
}
