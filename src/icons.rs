//! Windows icon fonts and Segoe UI levels in a transparent tray badge.
use crate::{extras::Kind, model::Power, State};
use std::mem::size_of;
use std::ptr::null_mut;
use windows_sys::{core::w, Win32::Graphics::Gdi::*};

const WHITE: u32 = 0xfffafafa;
const EDGE: u32 = 0xff242424;
const MUTED: u32 = 0xffc7c7c7;

fn measured(mut s: &State) -> &State {
    while let State::Cached { value, .. } = s {
        s = value;
    }
    s
}
fn label(state: &State, side: usize) -> String {
    match measured(state) {
        State::Percent(n)
        | State::Estimated { percent: n, .. }
        | State::JblFlip3 { percent: n, .. }
            if *n <= 100 =>
        {
            if side >= 24 && (*n < 100 || side >= 32) {
                format!("{n}%")
            } else {
                n.to_string()
            }
        }
        State::ProXReading {
            mode: Power::Charging,
            ..
        } => "+".into(),
        State::ProXReading {
            mode: Power::Full, ..
        } => "P".into(),
        State::Voltage(mv)
        | State::ProXReading {
            mv,
            mode: Power::OnBattery,
        } => {
            let n = (u32::from(*mv) + 50) / 100;
            format!("{},{}V", n / 10, n % 10)
        }
        State::Label(s) => match s.trim().to_lowercase().as_str() {
            "faible" | "low" => "F".into(),
            "critique" | "critical" => "C".into(),
            "en charge" | "charge en cours" | "charging" => "+".into(),
            "plein" | "pleine" | "charge complète" | "chargé" | "full" => "P".into(),
            _ => "·".into(),
        },
        State::Offline => "-".into(),
        _ => "?".into(),
    }
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum Mark {
    None,
    Cached,
    Charging,
    Low,
    Approx,
    CachedApprox,
    LowApprox,
}
fn mark(state: &State) -> Mark {
    match state {
        State::Cached { .. } if matches!(measured(state), State::Estimated { .. }) => {
            Mark::CachedApprox
        }
        State::Cached { .. } => Mark::Cached,
        State::JblFlip3 {
            percent: 0..=100,
            charging: true,
        } => Mark::Charging,
        State::Estimated {
            percent: 0..=20, ..
        } => Mark::LowApprox,
        State::Estimated {
            percent: 21..=100, ..
        } => Mark::Approx,
        State::Percent(0..=20)
        | State::JblFlip3 {
            percent: 0..=20,
            charging: false,
        } => Mark::Low,
        _ => Mark::None,
    }
}

/// Microsoft Segoe Fluent Icons catalog (also supported by Segoe MDL2 Assets).
/// Keep the known system glyphs, rather than bundling artwork.
fn glyph(kind: Kind) -> &'static str {
    match kind {
        Kind::Mouse => "\u{e962}",
        Kind::Headset => "\u{e95b}",
        Kind::Keyboard => "\u{e765}",
        Kind::Gamepad => "\u{e7fc}",
        Kind::Speaker => "\u{e767}",
        Kind::Pen => "\u{edfb}",
        Kind::Other => "\u{e702}",
    }
}

/// Render with Windows GDI then crop to actual (not typographic) ink bounds.
fn gdi_text(
    text: &str,
    max_w: usize,
    max_h: usize,
    side: usize,
    family: *const u16,
    symbol: bool,
) -> Option<(Vec<bool>, usize, usize)> {
    let wide: Vec<_> = text.encode_utf16().collect();
    let scratch = side * 4;
    let bi = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: scratch as i32,
            biHeight: -(scratch as i32),
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB,
            ..Default::default()
        },
        ..Default::default()
    };
    unsafe {
        let dc = CreateCompatibleDC(null_mut());
        if dc.is_null() {
            return None;
        }
        let mut bits = null_mut();
        let dib = CreateDIBSection(dc, &bi, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
        if dib.is_null() || bits.is_null() {
            if !dib.is_null() {
                DeleteObject(dib);
            }
            DeleteDC(dc);
            return None;
        }
        let old_bitmap = SelectObject(dc, dib);
        SetTextColor(dc, 0x00ffffff);
        SetBkMode(dc, TRANSPARENT as i32);
        let mut out = None;
        for height in (5..=max_h * 3 / 2 + 2).rev() {
            let font = CreateFontW(
                -(height as i32),
                0,
                0,
                0,
                if symbol { FW_NORMAL } else { FW_SEMIBOLD } as i32,
                0,
                0,
                0,
                DEFAULT_CHARSET as u32,
                OUT_DEFAULT_PRECIS as u32,
                CLIP_DEFAULT_PRECIS as u32,
                NONANTIALIASED_QUALITY as u32,
                DEFAULT_PITCH as u32,
                family,
            );
            if font.is_null() {
                break;
            }
            let old = SelectObject(dc, font);
            std::ptr::write_bytes(bits.cast::<u32>(), 0, scratch * scratch);
            let mut glyph_id = 0u16;
            let supported = !symbol
                || (wide.len() == 1
                    && GetGlyphIndicesW(
                        dc,
                        wide.as_ptr(),
                        1,
                        &mut glyph_id,
                        GGI_MARK_NONEXISTING_GLYPHS,
                    ) != u32::MAX
                    && glyph_id != u16::MAX
                    && glyph_id != 0);
            let ok = supported && TextOutW(dc, 3, 0, wide.as_ptr(), wide.len() as i32) != 0;
            GdiFlush();
            SelectObject(dc, old);
            DeleteObject(font);
            if !ok {
                break;
            }
            let buffer = std::slice::from_raw_parts(bits.cast::<u32>(), scratch * scratch);
            let set = |x: usize, y: usize| buffer[y * scratch + x] & 0x00ffffff != 0;
            let (mut l, mut t, mut r, mut b) = (scratch, scratch, 0, 0);
            for y in 0..scratch.min(height * 2 + 4) {
                for x in 0..scratch {
                    if set(x, y) {
                        l = l.min(x);
                        t = t.min(y);
                        r = r.max(x + 1);
                        b = b.max(y + 1);
                    }
                }
            }
            if r > l && b > t && r - l <= max_w && b - t <= max_h {
                let mut ink = Vec::with_capacity((r - l) * (b - t));
                for y in t..b {
                    for x in l..r {
                        ink.push(set(x, y));
                    }
                }
                out = Some((ink, r - l, b - t));
                break;
            }
        }
        SelectObject(dc, old_bitmap);
        DeleteObject(dib);
        DeleteDC(dc);
        out
    }
}
pub(super) fn raster(kind: Kind, state: &State, side: usize) -> Option<Vec<u32>> {
    let side = side.clamp(16, 128);
    let status = mark(state);
    let area_h = side
        - if status == Mark::None {
            0
        } else {
            (side / 6).max(3)
        };
    let margin = (side / 16).max(1);
    let mut ink = vec![false; side * side];

    // On compact notification areas put the icon over the number. At larger
    // sizes share one line. The units are shortened before shrinking digits.
    let stacked = side < 28;
    let face_w = if stacked { side - 2 * margin } else { side / 3 };
    let face_h = if stacked {
        (side * 3 / 8).max(5)
    } else {
        (area_h - 2 * margin).min(side / 2)
    };
    let face = gdi_text(
        glyph(kind),
        face_w,
        face_h,
        side,
        w!("Segoe Fluent Icons"),
        true,
    )
    .or_else(|| {
        gdi_text(
            glyph(kind),
            face_w,
            face_h,
            side,
            w!("Segoe MDL2 Assets"),
            true,
        )
    })
    .or_else(|| {
        gdi_text(
            glyph(Kind::Other),
            face_w,
            face_h,
            side,
            w!("Segoe Fluent Icons"),
            true,
        )
    })
    .or_else(|| {
        gdi_text(
            glyph(Kind::Other),
            face_w,
            face_h,
            side,
            w!("Segoe MDL2 Assets"),
            true,
        )
    });
    let full_label = label(state, side);
    let compact_label = label(state, 16);
    let bottom_top = if face.is_some() && stacked { face_h } else { 0 };
    let bound_left = if face.is_some() && !stacked {
        face_w + margin + 2
    } else {
        margin
    };
    let max_w = side - bound_left - margin;
    let max_h = (area_h - bottom_top).saturating_sub(margin).max(4);
    let text_font = w!("Segoe UI");
    let (text, w, h) = if matches!(
        measured(state),
        State::Voltage(_)
            | State::ProXReading {
                mode: Power::OnBattery,
                ..
            }
    ) && stacked
        && side <= 20
    {
        // Complete voltage remains available in the existing tooltip.
        gdi_text("V", max_w, max_h, side, text_font, false)
    } else {
        gdi_text(&full_label, max_w, max_h, side, text_font, false)
            .filter(|t| t.2 >= if stacked { 5 } else { side / 4 })
            .or_else(|| gdi_text(&compact_label, max_w, max_h, side, text_font, false))
    }?;
    let (left, top) = (
        bound_left + (max_w - w) / 2,
        bottom_top + (area_h - bottom_top - h) / 2,
    );
    let mut stamp = |buf: &[bool], w: usize, left: usize, top: usize| {
        for (y, row) in buf.chunks(w).enumerate() {
            for (x, &pixel) in row.iter().enumerate() {
                ink[(top + y) * side + left + x] |= pixel;
            }
        }
    };
    if let Some((symbol, sw, sh)) = face {
        let (x, y) = if stacked {
            ((side - sw) / 2, (face_h - sh) / 2)
        } else {
            (margin + (face_w - sw) / 2, (area_h - sh) / 2)
        };
        stamp(&symbol, sw, x, y);
    }
    stamp(&text, w, left, top);
    let (cx, cy, line) = (bound_left + max_w / 2, side - 2, (side / 10).max(2));
    let mut put = |x: usize, y: usize| ink[y * side + x] = true;
    match status {
        Mark::None => {}
        Mark::Charging => {
            for i in 0..5 {
                put(cx + i - 2, cy);
            }
            put(cx, cy - 1);
            put(cx, cy + 1);
        }
        Mark::Cached | Mark::CachedApprox => {
            for i in 0..line {
                put(cx - 1 - line + i, cy);
                put(cx + 1 + i, cy);
            }
            if status == Mark::CachedApprox {
                put(cx, cy - 1);
            }
        }
        Mark::Low | Mark::LowApprox => {
            for i in 0..2 * line + 1 {
                put(cx - line + i, cy);
            }
            if status == Mark::LowApprox {
                put(cx, cy - 1);
            }
        }
        Mark::Approx => {
            put(cx - 2, cy);
            put(cx - 1, cy - 1);
            put(cx, cy - 1);
            put(cx + 1, cy);
            put(cx + 2, cy);
        }
    }
    // White for dark taskbars, with a thin dark outline for light taskbars.
    let mut px = vec![0; side * side];
    let color = if matches!(state, State::Offline | State::Cached { .. }) {
        MUTED
    } else {
        WHITE
    };
    for y in 0..side {
        for x in 0..side {
            if ink[y * side + x] {
                for dy in y.saturating_sub(1)..=(y + 1).min(side - 1) {
                    for dx in x.saturating_sub(1)..=(x + 1).min(side - 1) {
                        px[dy * side + dx] = EDGE;
                    }
                }
            }
        }
    }
    for (i, p) in px.iter_mut().enumerate() {
        if ink[i] {
            *p = color;
        }
    }
    Some(px)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;
    fn cases() -> [State; 10] {
        [
            State::Percent(93),
            State::Percent(100),
            State::Percent(20),
            State::Unavailable,
            State::Offline,
            State::JblFlip3 {
                percent: 59,
                charging: true,
            },
            State::Estimated {
                percent: 67,
                mv: 3800,
            },
            State::Cached {
                value: Box::new(State::Percent(68)),
                observed_at: 123,
            },
            State::Voltage(3805),
            State::ProXReading {
                mv: 3800,
                mode: Power::Charging,
            },
        ]
    }
    #[test]
    fn native_type_has_all_distinct_levels_at_each_size() {
        for s in [16, 20, 24, 32] {
            let vals: HashSet<_> = (0..=100)
                .map(|p| raster(Kind::Mouse, &State::Percent(p), s).unwrap())
                .collect();
            assert_eq!(vals.len(), 101, "all values at {s}px");
            assert!(vals.iter().all(|buf| buf.len() == s * s
                && buf.contains(&0)
                && buf.contains(&WHITE)
                && buf.contains(&EDGE)));
        }
    }
    #[test]
    fn states_and_real_units_are_distinct() {
        for s in [16, 20, 24, 32] {
            let v = cases();
            let different: HashSet<_> = v
                .iter()
                .map(|one| raster(Kind::Mouse, one, s).unwrap())
                .collect();
            assert_eq!(different.len(), v.len());
            assert_eq!(label(&v[8], s), "3,8V");
            assert!(raster(Kind::Mouse, &v[7], s).unwrap().contains(&MUTED));
            assert_ne!(
                raster(Kind::Mouse, &v[8], s),
                raster(Kind::Mouse, &State::Percent(38), s)
            );
            assert_ne!(
                raster(Kind::Mouse, &v[6], s),
                raster(Kind::Mouse, &State::Percent(67), s)
            );
        }
    }
    #[test]
    fn native_device_shapes_are_distinct() {
        for s in [16, 20, 24, 32] {
            let vals: HashSet<_> = KINDS
                .into_iter()
                .map(|k| raster(k, &State::Percent(53), s).unwrap())
                .collect();
            assert_eq!(vals.len(), 7, "distinct Windows glyphs at {s}px");
        }
    }
    const KINDS: [Kind; 7] = [
        Kind::Mouse,
        Kind::Headset,
        Kind::Speaker,
        Kind::Keyboard,
        Kind::Gamepad,
        Kind::Pen,
        Kind::Other,
    ];

    #[test]
    fn preview_fixture() {
        let Some(path) = std::env::var_os("BATTERY_ICON_PREVIEW_PPM") else {
            return;
        };
        let (w, h) = (448, 352);
        let mut pixels = vec![230_u8; w * h * 3];
        for (row, s) in [16, 20, 24, 32].into_iter().enumerate() {
            for bg in 0..2 {
                let y = row * 88 + bg * 44;
                pixels[y * w * 3..(y + 44) * w * 3].fill(if bg == 0 { 31 } else { 231 });
                for (col, state) in cases().iter().enumerate() {
                    let p = raster(KINDS[col % KINDS.len()], state, s).unwrap();
                    for j in 0..s {
                        for i in 0..s {
                            let c = p[j * s + i];
                            if c != 0 {
                                let k = ((y + 5 + j) * w + 10 + 44 * col + i) * 3;
                                pixels[k..k + 3].fill(c as u8);
                            }
                        }
                    }
                }
            }
        }
        let mut data = format!("P6\n{w} {h}\n255\n").into_bytes();
        data.extend(pixels);
        std::fs::write(path, data).unwrap();
    }
}
