use std::{
    cell::Cell,
    ptr::{null, null_mut},
    time::Instant,
};
use windows_sys::{
    core::{w, BOOL},
    Win32::{
        Foundation::*, Graphics::Gdi::*, System::LibraryLoader::GetModuleHandleW,
        UI::WindowsAndMessaging::*,
    },
};

pub const TIMER: usize = 2;
const OPEN_MS: f32 = 170.;
const CLOSE_MS: f32 = 120.;

struct Reveal {
    window: RECT,
    anchor: POINT,
    scale: f32,
    start: Instant,
    from: f32,
    to: f32,
}

impl Reveal {
    fn progress(&self) -> (f32, bool) {
        let duration = if self.to == 1. { OPEN_MS } else { CLOSE_MS };
        let time = (self.start.elapsed().as_secs_f32() * 1000. / duration).min(1.);
        let eased = if self.to == 1. {
            1. - (1. - time).powi(3)
        } else {
            time * time
        };
        (self.from + (self.to - self.from) * eased, time >= 1.)
    }

    fn region(&self, amount: f32) -> RECT {
        let width = self.window.right - self.window.left;
        let height = self.window.bottom - self.window.top;
        let x = (self.anchor.x - self.window.left).clamp(0, width);
        let y = (self.anchor.y - self.window.top).clamp(0, height);
        let expand =
            |anchor: i32, end: i32| (anchor as f32 + amount * (end - anchor) as f32).round() as i32;
        RECT {
            left: expand(x, 0).min(width - 1),
            top: expand(y, 0).min(height - 1),
            right: expand(x, width).max(1),
            bottom: expand(y, height).max(1),
        }
    }
}

thread_local! {
    static SHADOW: Cell<HWND> = const { Cell::new(null_mut()) };
    static REVEAL: Cell<Option<Reveal>> = const { Cell::new(None) };
}

unsafe fn animations_enabled() -> bool {
    [SPI_GETCLIENTAREAANIMATION, SPI_GETMENUANIMATION]
        .into_iter()
        .all(|setting| {
            let mut enabled: BOOL = 0;
            SystemParametersInfoW(setting, 0, (&mut enabled as *mut BOOL).cast(), 0) != 0
                && enabled != 0
        })
}

unsafe fn shadow_window() -> HWND {
    let mut hwnd = SHADOW.get();
    if hwnd.is_null() {
        hwnd = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT,
            w!("STATIC"),
            w!("XCS.MenuShadow"),
            WS_POPUP,
            0,
            0,
            0,
            0,
            null_mut(),
            null_mut(),
            GetModuleHandleW(null()),
            null(),
        );
        SHADOW.set(hwnd);
    }
    hwnd
}

pub unsafe fn open(hwnd: HWND, anchor: POINT, scale: f32) {
    let mut window = RECT::default();
    GetWindowRect(hwnd, &mut window);
    let animated = animations_enabled();
    let reveal = Reveal {
        window,
        anchor,
        scale,
        start: Instant::now(),
        from: if animated { 0.035 } else { 1. },
        to: 1.,
    };
    let shadow = shadow_window();
    frame(hwnd, &reveal, reveal.from);
    if !shadow.is_null() {
        SetWindowPos(
            shadow,
            HWND_TOPMOST,
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW,
        );
    }
    SetWindowPos(
        hwnd,
        HWND_TOPMOST,
        0,
        0,
        0,
        0,
        SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW,
    );
    if animated && SetTimer(hwnd, TIMER, 10, None) != 0 {
        REVEAL.set(Some(reveal));
    } else {
        frame(hwnd, &reveal, 1.);
        REVEAL.set(Some(Reveal { from: 1., ..reveal }));
    }
}

pub unsafe fn close(hwnd: HWND) {
    if IsWindowVisible(hwnd) == 0 {
        return;
    }
    if let Some(reveal) = REVEAL.take() {
        if reveal.to == 0. {
            REVEAL.set(Some(reveal));
            return;
        }
        if animations_enabled() && SetTimer(hwnd, TIMER, 10, None) != 0 {
            let (from, _) = reveal.progress();
            REVEAL.set(Some(Reveal {
                start: Instant::now(),
                from,
                to: 0.,
                ..reveal
            }));
            return;
        }
    }
    hide(hwnd);
}

pub unsafe fn hide(hwnd: HWND) {
    REVEAL.set(None);
    KillTimer(hwnd, TIMER);
    ShowWindow(hwnd, SW_HIDE);
    let shadow = SHADOW.get();
    if !shadow.is_null() {
        ShowWindow(shadow, SW_HIDE);
    }
}

pub unsafe fn shutdown(hwnd: HWND) {
    hide(hwnd);
    let shadow = SHADOW.replace(null_mut());
    if !shadow.is_null() {
        DestroyWindow(shadow);
    }
}

pub unsafe fn tick(hwnd: HWND) {
    let Some(reveal) = REVEAL.take() else {
        return;
    };
    let (amount, done) = reveal.progress();
    if done && reveal.to == 0. {
        hide(hwnd);
        return;
    }
    frame(hwnd, &reveal, amount);
    if done {
        KillTimer(hwnd, TIMER);
    }
    REVEAL.set(Some(reveal));
}

unsafe fn frame(hwnd: HWND, reveal: &Reveal, amount: f32) {
    let bounds = reveal.region(amount);
    let radius = (5. * reveal.scale).round() as i32;
    let diameter = (2 * radius)
        .min(bounds.right - bounds.left)
        .min(bounds.bottom - bounds.top)
        .max(1);
    let mask = CreateRoundRectRgn(
        bounds.left,
        bounds.top,
        bounds.right + 1,
        bounds.bottom + 1,
        diameter,
        diameter,
    );
    if !mask.is_null() && SetWindowRgn(hwnd, mask, 1) == 0 {
        DeleteObject(mask);
    }
    let shadow = SHADOW.get();
    if !shadow.is_null() {
        render_shadow(
            shadow,
            &reveal.window,
            bounds,
            reveal.scale,
            diameter as f32 / 2.,
            amount,
        );
    }
}

unsafe fn render_shadow(
    hwnd: HWND,
    window: &RECT,
    bounds: RECT,
    scale: f32,
    radius: f32,
    amount: f32,
) {
    let pad = (11. * scale).ceil() as i32;
    let size = SIZE {
        cx: window.right - window.left + pad * 2,
        cy: window.bottom - window.top + pad * 2,
    };
    if size.cx <= 0 || size.cy <= 0 {
        return;
    }
    let info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: size.cx,
            biHeight: -size.cy,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB,
            ..Default::default()
        },
        ..Default::default()
    };
    let mut bits = null_mut();
    let bitmap = CreateDIBSection(null_mut(), &info, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
    if bitmap.is_null() {
        return;
    }
    let dc = CreateCompatibleDC(null_mut());
    if dc.is_null() {
        DeleteObject(bitmap);
        return;
    }
    let previous = SelectObject(dc, bitmap);
    let data = std::slice::from_raw_parts_mut(bits.cast::<u32>(), (size.cx * size.cy) as usize);
    let cx = pad as f32 + (bounds.left + bounds.right) as f32 / 2.;
    let cy = pad as f32 + (bounds.top + bounds.bottom) as f32 / 2. + 2. * scale;
    let hw = (bounds.right - bounds.left) as f32 / 2. - radius;
    let hh = (bounds.bottom - bounds.top) as f32 / 2. - radius;
    let feather = 8. * scale;
    let strength = 24. * amount;
    for (y, row) in data.chunks_exact_mut(size.cx as usize).enumerate() {
        let dy = ((y as f32 + 0.5 - cy).abs() - hh).max(0.);
        for (x, pixel) in row.iter_mut().enumerate() {
            let dx = ((x as f32 + 0.5 - cx).abs() - hw).max(0.);
            let distance = (dx.hypot(dy) - radius).max(0.);
            let fade = (1. - distance / feather).max(0.);
            *pixel = ((strength * fade * fade).round() as u32) << 24;
        }
    }
    let offset = POINT {
        x: window.left - pad,
        y: window.top - pad,
    };
    let blend = BLENDFUNCTION {
        BlendOp: AC_SRC_OVER as u8,
        BlendFlags: 0,
        SourceConstantAlpha: 255,
        AlphaFormat: AC_SRC_ALPHA as u8,
    };
    UpdateLayeredWindow(
        hwnd,
        null_mut(),
        &offset,
        &size,
        dc,
        &POINT::default(),
        0,
        &blend,
        ULW_ALPHA,
    );
    SelectObject(dc, previous);
    DeleteDC(dc);
    DeleteObject(bitmap);
}
