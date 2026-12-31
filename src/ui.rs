use crate::{
    charging::{wide, Status},
    draw::*,
};
use std::{cell::OnceCell, ptr::null_mut};
use tiny_skia::{FilterQuality, Pixmap, PixmapPaint, Transform};
use windows_sys::{
    core::w,
    Win32::{Foundation::RECT, Graphics::Gdi::*},
};

pub const SIZE: (i32, i32) = (314, 390);
pub const PROTECT: i32 = 1;
pub const FULL: i32 = 2;
pub const REFRESH: i32 = 3;
pub const MANAGER: i32 = 4;
pub const STARTUP: i32 = 5;
pub const EXIT: i32 = 6;
pub const BUTTONS: [(i32, i32, i32, i32, i32); 6] = [
    (PROTECT, 13, 170, 140, 54),
    (FULL, 161, 170, 140, 54),
    (REFRESH, 9, 233, 296, 36),
    (MANAGER, 9, 269, 296, 36),
    (STARTUP, 9, 305, 296, 36),
    (EXIT, 9, 347, 296, 36),
];

#[derive(Clone, Copy, Default)]
pub struct View {
    pub status: Status,
    pub light: bool,
    pub startup: bool,
    pub busy: bool,
}

#[derive(Clone, Copy, Default)]
pub struct Interaction {
    pub hot: bool,
    pub down: bool,
    pub focus: bool,
}

impl View {
    pub fn enabled(self, id: i32) -> bool {
        match id {
            PROTECT => !self.busy && self.status.protected == Some(false),
            FULL => !self.busy && self.status.protected == Some(true),
            REFRESH | MANAGER => !self.busy,
            _ => true,
        }
    }

    pub fn name(self, id: i32) -> String {
        match id {
            PROTECT => format!(
                "充电保护，{}{}",
                self.protection_limit(),
                if self.status.protected == Some(true) {
                    "，当前模式"
                } else {
                    ""
                }
            ),
            FULL if self.status.protected == Some(false) => "充满模式，100%，当前模式".into(),
            FULL => "充满模式，100%".into(),
            REFRESH => "刷新充电状态".into(),
            MANAGER => "打开小米电脑管家".into(),
            STARTUP if self.startup => "随 Windows 启动，已开启".into(),
            STARTUP => "随 Windows 启动，已关闭".into(),
            EXIT => "退出托盘".into(),
            _ => String::new(),
        }
    }

    fn protection_limit(self) -> String {
        self.status
            .threshold
            .map(|value| format!("{value}% 上限"))
            .unwrap_or_else(|| "管家当前档位".into())
    }
}

struct Palette {
    bg: Ink,
    panel: Ink,
    fg: Ink,
    muted: Ink,
    border: Ink,
    accent: Ink,
    active: Ink,
    hover: Ink,
    down: Ink,
    amber: Ink,
}
impl Palette {
    fn new(light: bool) -> Self {
        if light {
            Self {
                bg: 0xfbfcfc,
                panel: 0xf1f5f4,
                fg: 0x10251f,
                muted: 0x536960,
                border: 0xd7e2de,
                accent: 0x087354,
                active: 0xe8f5ee,
                hover: 0xedf2f0,
                down: 0xe0ebe5,
                amber: 0x8c541d,
            }
        } else {
            Self {
                bg: 0x18201f,
                panel: 0x212e2a,
                fg: 0xedf8f3,
                muted: 0xacc1b8,
                border: 0x344840,
                accent: 0x82dfb5,
                active: 0x214237,
                hover: 0x263630,
                down: 0x324940,
                amber: 0xf0b972,
            }
        }
    }
}

struct Label {
    value: String,
    x: f32,
    y: f32,
    w: f32,
    size: f32,
    bold: bool,
    color: Ink,
}
struct Frame {
    canvas: Canvas,
    labels: Vec<Label>,
}

impl Frame {
    fn label(
        &mut self,
        value: impl Into<String>,
        position: (f32, f32),
        width: f32,
        size: f32,
        bold: bool,
        color: Ink,
    ) {
        self.labels.push(Label {
            value: value.into(),
            x: position.0,
            y: position.1,
            w: width,
            size,
            bold,
            color,
        });
    }
}

fn tick(a: &mut Canvas, x: f32, y: f32, color: Ink) {
    a.line(
        &[(x - 4., y), (x - 1., y + 3.), (x + 5., y - 3.5)],
        color,
        1.6,
    )
}

fn icon(a: &mut Canvas, id: i32, x: f32, y: f32, color: Ink) {
    use tiny_skia::PathBuilder;
    let line = |a: &mut Canvas, points: &[(f32, f32)]| {
        let absolute: Vec<_> = points.iter().map(|&(dx, dy)| (x + dx, y + dy)).collect();
        a.line(&absolute, color, 1.45);
    };
    match id {
        PROTECT => {
            let p = lines(
                &[
                    (x, y - 7.),
                    (x + 6.5, y - 4.5),
                    (x + 6., y + 1.8),
                    (x, y + 7.),
                    (x - 6., y + 1.8),
                    (x - 6.5, y - 4.5),
                ],
                true,
            );
            a.stroke(&p, color, 1.5);
            line(a, &[(-2.5, 0.), (-0.5, 2.), (3., -2.)]);
        }
        FULL => line(
            a,
            &[
                (1.5, -7.),
                (-4., 0.),
                (-0.2, 0.),
                (-1.5, 7.),
                (4.8, -1.),
                (1., -1.),
                (1.5, -7.),
            ],
        ),
        REFRESH => {
            let mut arc = PathBuilder::new();
            arc.move_to(x + 6., y - 1.);
            arc.cubic_to(x + 4., y - 8., x - 6., y - 7.5, x - 6.5, y - 0.2);
            arc.cubic_to(x - 7., y + 6., x + 2.5, y + 10., x + 6., y + 3.);
            a.stroke(&arc.finish().unwrap(), color, 1.45);
            line(a, &[(2.1, -0.3), (6., -0.5), (6.7, -4.8)]);
        }
        MANAGER => {
            a.stroke(&rounded(x - 7., y - 5.8, 14., 10., 2.), color, 1.45);
            line(a, &[(-4., 7.), (4., 7.)]);
            line(a, &[(0., 4.3), (0., 7.)]);
        }
        STARTUP => {
            a.stroke(&rounded(x - 6.5, y - 6.5, 13., 13., 3.), color, 1.45);
            line(a, &[(0., 3.), (0., -3.), (-2.7, -0.4)]);
            line(a, &[(0., -3.), (2.7, -0.4)]);
        }
        _ => {
            a.stroke(&rounded(x - 6.7, y - 6.8, 8.5, 13.6, 2.), color, 1.45);
            line(a, &[(-2., 0.), (7.5, 0.), (4.4, -3.)]);
            line(a, &[(7.5, 0.), (4.4, 3.)]);
        }
    }
}

pub unsafe fn paint(
    dc: HDC,
    id: i32,
    view: View,
    interaction: Interaction,
    width: i32,
    height: i32,
    scale: f32,
) {
    if width <= 0 || height <= 0 || width > 8192 || height > 8192 {
        return;
    }
    let p = Palette::new(view.light);
    let mut f = Frame {
        canvas: Canvas::new(width as u32, height as u32, scale),
        labels: Vec::new(),
    };
    let a = &mut f.canvas;
    a.img.fill(color(p.bg));
    let Interaction { hot, down, focus } = interaction;
    if id == 0 {
        thread_local! {
            static LOGO: OnceCell<Pixmap> = const { OnceCell::new() };
        }
        LOGO.with(|logo| {
            let logo = logo.get_or_init(|| {
                Pixmap::decode_png(include_bytes!(concat!(env!("OUT_DIR"), "/logo.png"))).unwrap()
            });
            let transform = Transform::from_row(
                25. * scale / 64.,
                0.,
                0.,
                25. * scale / 64.,
                13. * scale,
                12. * scale,
            );
            a.img.draw_pixmap(
                0,
                0,
                logo.as_ref(),
                &PixmapPaint {
                    quality: FilterQuality::Bicubic,
                    ..Default::default()
                },
                transform,
                None,
            );
        });
        let hairline = 1. / scale;
        a.stroke(
            &rounded(
                hairline / 2.,
                hairline / 2.,
                SIZE.0 as f32 - hairline,
                SIZE.1 as f32 - hairline,
                5.,
            ),
            p.border,
            hairline,
        );
        a.rect(13., 51., 288., 106., 10., p.panel);
        a.rect(16., 343., 282., 1., 0., p.border);
        // Ten segments indicate the configured limit, independently of battery charge.
        let limit = view.status.limit();
        let status_color = match view.status.protected {
            Some(true) => p.accent,
            Some(false) => p.amber,
            None => p.muted,
        };
        a.stroke(&rounded(164., 91., 109., 29., 6.), p.border, 1.4);
        a.line(&[(277., 101.), (277., 109.)], p.muted, 1.8);
        for i in 0..10 {
            let amount = limit.map_or(0., |n| (n as f32 / 10. - i as f32).clamp(0., 1.));
            let x = 169. + i as f32 * 10.;
            a.rect(x, 97., 8., 17., 2., p.border);
            if amount > 0. {
                a.rect(x, 97., 8. * amount, 17., 2., status_color);
            }
        }
        f.label("小米充电上限", (48., 25.), 240., 17., true, p.fg);
        let state = if view.busy {
            "正在切换…"
        } else {
            match view.status.protected {
                Some(true) => "保护已开启",
                Some(false) => "保护已关闭",
                None => "未检测到保护配置",
            }
        };
        f.label(state, (27., 72.), 257., 13., true, status_color);
        let limit = limit.map(|n| format!("{n}%")).unwrap_or_else(|| "—".into());
        f.label(limit, (26., 109.), 132., 35., true, p.fg);
        f.label("当前充电上限", (27., 139.), 244., 12., false, p.muted);
    } else if id == PROTECT || id == FULL {
        let active = view.status.protected == Some(id == PROTECT);
        let enabled = view.enabled(id);
        let bg = if enabled && down {
            p.down
        } else if enabled && hot {
            p.hover
        } else if active {
            p.active
        } else {
            p.bg
        };
        a.rect(0.5, 0.5, 139., 53., 8., bg);
        a.stroke(
            &rounded(0.5, 0.5, 139., 53., 8.),
            if focus || active { p.accent } else { p.border },
            1.,
        );
        let icon_color = if active { p.accent } else { p.muted };
        icon(a, id, 18., 19., icon_color);
        if active {
            tick(a, 123., 19., p.accent);
        }
        f.label(
            if id == PROTECT {
                "充电保护"
            } else {
                "充满模式"
            },
            (31., 18.),
            86.,
            14.,
            true,
            if enabled || active { p.fg } else { p.muted },
        );
        f.label(
            if id == PROTECT {
                view.protection_limit()
            } else {
                "100% 上限".into()
            },
            (31., 38.),
            100.,
            11.5,
            false,
            p.muted,
        );
    } else {
        let enabled = view.enabled(id);
        if enabled && (hot || down || focus) {
            a.rect(0., 0., 296., 36., 6., if down { p.down } else { p.hover });
        }
        if focus {
            a.stroke(&rounded(0.7, 0.7, 294.6, 34.6, 6.), p.accent, 1.2);
        }
        icon(a, id, 17., 18., p.muted);
        if id == STARTUP {
            a.rect(
                255.,
                9.5,
                29.,
                17.,
                8.5,
                if view.startup { p.accent } else { p.border },
            );
            a.dot(if view.startup { 275.5 } else { 263.5 }, 18., 5.7, p.bg);
        }
        let title = match id {
            REFRESH => "刷新状态",
            MANAGER => "打开小米电脑管家",
            STARTUP => "随 Windows 启动",
            _ => "退出托盘",
        };
        f.label(
            title,
            (36., 18.),
            210.,
            13.5,
            false,
            if enabled { p.fg } else { p.muted },
        );
    }
    f.blit(dc);
}

impl Frame {
    unsafe fn blit(&self, dc: HDC) {
        let a = &self.canvas;
        let (width, height) = (a.img.width() as i32, a.img.height() as i32);
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width,
                biHeight: -height,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits = null_mut();
        let bmp = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
        if bmp.is_null() {
            return;
        }
        let memory = CreateCompatibleDC(dc);
        if memory.is_null() {
            DeleteObject(bmp);
            return;
        }
        let previous = SelectObject(memory, bmp);
        let pixels = std::slice::from_raw_parts_mut(bits.cast::<u8>(), a.img.data().len());
        for (dest, src) in pixels
            .as_chunks_mut::<4>()
            .0
            .iter_mut()
            .zip(a.img.data().as_chunks::<4>().0)
        {
            *dest = [src[2], src[1], src[0], 255];
        }
        SetBkMode(memory, TRANSPARENT as i32);
        let px = |units: f32| (units * a.scale).round() as i32;
        for label in &self.labels {
            let font = CreateFontW(
                -px(label.size),
                0,
                0,
                0,
                if label.bold { 650 } else { 400 },
                0,
                0,
                0,
                DEFAULT_CHARSET as u32,
                0,
                0,
                CLEARTYPE_QUALITY as u32,
                0,
                w!("Microsoft YaHei UI"),
            );
            let previous_font = SelectObject(memory, font);
            SetTextColor(memory, label.color.swap_bytes() >> 8);
            let mut rect = RECT {
                left: px(label.x),
                top: px(label.y - label.size),
                right: px(label.x + label.w),
                bottom: px(label.y + label.size),
            };
            DrawTextW(
                memory,
                wide(&label.value).as_ptr(),
                -1,
                &mut rect,
                DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX,
            );
            SelectObject(memory, previous_font);
            DeleteObject(font);
        }
        BitBlt(dc, 0, 0, width, height, memory, 0, 0, SRCCOPY);
        SelectObject(memory, previous);
        DeleteDC(memory);
        DeleteObject(bmp);
    }
}
