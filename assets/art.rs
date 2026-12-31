use crate::draw::*;
use tiny_skia::Pixmap;

pub fn icon(size: u32, id: u16) -> Pixmap {
    let mut a = Canvas::new(size, size, size as f32 / 32.);
    let bg = match id {
        1 => 0x138066,
        2 => 0x128462,
        3 => 0x98601e,
        _ => 0x556478,
    };
    a.rect(1., 1., 30., 30., 8., bg);
    a.stroke(&rounded(5.9, 9.2, 18.9, 13.6, 3.), 0xffffff, 2.);
    a.line(&[(27., 14.2), (27., 17.8)], 0xffffff, 2.);
    match id {
        2 => a.line(&[(11., 16.1), (14., 19.), (19.9, 13.1)], 0xffffff, 1.9),
        4 => a.line(&[(11.3, 16.), (19.4, 16.)], 0xffffff, 1.8),
        _ => a.fill(
            &lines(
                &[
                    (16.9, 10.6),
                    (11.3, 16.7),
                    (15., 16.7),
                    (13.8, 21.2),
                    (20.5, 14.7),
                    (16.6, 14.7),
                ],
                true,
            ),
            0xfff0b4,
        ),
    }
    a.img
}
