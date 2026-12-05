//! The counter's picture: its text drawn by GDI (Consolas, smoothed in grey)
//! into a bitmap of ours, then coloured, shadowed and laid on a dark card, in
//! premultiplied RGBA, with a graph of the latest frames' times.

use windows::Win32::Foundation::{COLORREF, SIZE};
use windows::Win32::Graphics::Gdi::*;
use windows::core::w;

/// Frames the graph can show at most.
pub(super) const GRAPH_MOST: usize = 400;

/// What the counter shows.
#[derive(Clone, Debug, Default)]
pub(super) struct Numbers {
    /// The title's frames a second; with frame generation the frames shown
    /// a second, the title's and the generated ones, are `shown_fps`.
    pub(super) fps: f64,
    pub(super) shown_fps: f64,
    pub(super) generated: bool,
    /// A frame's time (ms), and the 1 % low (frames a second).
    pub(super) frame_ms: f64,
    pub(super) low_fps: Option<f64>,
    /// The card: busy (percent), its time a frame (ms), its own memory in
    /// use and its budget (bytes).
    pub(super) card_busy: f64,
    pub(super) card_ms: f64,
    pub(super) vram: Option<(u64, u64)>,
    /// The PC's processors in use and this program's share of them
    /// (percent).
    pub(super) cpu: Option<(f64, f64)>,
    /// This program's memory in RAM (bytes), and the PC's RAM in use
    /// (percent).
    pub(super) ram: u64,
    pub(super) ram_load: u32,
    /// Pipelines being made now.
    pub(super) making: u64,
    /// The latest frames' times (ms), oldest first.
    pub(super) times: Vec<f32>,
}

/// Premultiplied RGBA, `width` pixels a row.
pub(super) struct Picture {
    pub(super) width: u32,
    pub(super) height: u32,
    pub(super) pixels: Vec<u8>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct Rgb(u8, u8, u8);

const TEXT: Rgb = Rgb(236, 241, 247);
const LABEL: Rgb = Rgb(150, 164, 186);
const GOOD: Rgb = Rgb(108, 222, 148);
const WARN: Rgb = Rgb(255, 196, 84);
const BAD: Rgb = Rgb(255, 106, 96);
const BARS: Rgb = Rgb(118, 184, 255);
const SHADOW: Rgb = Rgb(0, 0, 0);
const CARD: Rgb = Rgb(10, 15, 25);
const CARD_ALPHA: f32 = 0.62;
const SHADOW_ALPHA: f32 = 0.8;
/// The rim's, without the card.
const RIM_ALPHA: f32 = 0.9;

/// The fonts, by their size at 1080 lines: the frame rate, the values, the
/// labels.
const BIG: usize = 0;
const MID: usize = 1;
const SMALL: usize = 2;
const FONT_PIXELS: [f32; 3] = [30.0, 16.0, 12.5];
const FONT_WEIGHTS: [FONT_WEIGHT; 3] = [FW_BOLD, FW_SEMIBOLD, FW_NORMAL];

/// The rows under the graph: the card, its memory, the processors, the RAM,
/// and pipelines being made.
const METERS: i32 = 5;

struct Font {
    handle: HFONT,
    ascent: i32,
    descent: i32,
    /// A character's width (the font's are all one width).
    width: i32,
}

/// A piece of text in its place, as GDI drew it white, and its colour.
struct Run {
    x: i32,
    top: i32,
    width: i32,
    height: i32,
    colour: Rgb,
}

/// Where things go, in pixels.
struct Geometry {
    pad: i32,
    inner: i32,
    gap: i32,
    head: i32,
    sub: i32,
    graph: i32,
    meter: i32,
}

fn geometry(fonts: &[Font; 3], scale: f32, graph: bool) -> Geometry {
    let px = |v: f32, least: i32| ((v * scale).round() as i32).max(least);
    Geometry {
        pad: px(10.0, 4),
        inner: 26 * fonts[MID].width,
        gap: px(6.0, 2),
        head: fonts[BIG].ascent + fonts[BIG].descent,
        sub: fonts[SMALL].ascent + fonts[SMALL].descent,
        graph: if graph { px(30.0, 10) } else { 0 },
        meter: fonts[MID].ascent + fonts[MID].descent + px(3.0, 1),
    }
}

/// GDI's bitmap and fonts, kept for the pictures of one scale.
pub(super) struct Painter {
    scale: f32,
    graph: bool,
    dc: HDC,
    bitmap: HBITMAP,
    /// What the DC held before our bitmap and fonts.
    old: [HGDIOBJ; 2],
    bits: *mut u8,
    size: (u32, u32),
    fonts: [Font; 3],
}

// SAFETY: a memory DC and a bitmap of ours alone, used under the presenter's
// lock by one thread at a time; GDI's memory DCs are not tied to a thread.
unsafe impl Send for Painter {}

impl Drop for Painter {
    fn drop(&mut self) {
        // SAFETY: our own objects, taken out of the DC first.
        unsafe {
            SelectObject(self.dc, self.old[0]);
            SelectObject(self.dc, self.old[1]);
            let _ = DeleteObject(self.bitmap.into());
            for font in &self.fonts {
                let _ = DeleteObject(font.handle.into());
            }
            let _ = DeleteDC(self.dc);
        }
    }
}

impl Painter {
    /// Fonts and a bitmap for pictures at `scale`, with the graph or not;
    /// `None` if GDI could not make them.
    pub(super) fn new(scale: f32, graph: bool) -> Option<Painter> {
        // SAFETY: GDI objects of ours, given back in `drop`, or here when
        // one of them could not be made.
        unsafe {
            let dc = CreateCompatibleDC(None);
            let handles: Vec<HFONT> = FONT_PIXELS
                .iter()
                .zip(FONT_WEIGHTS)
                .map(|(&pixels, weight)| {
                    CreateFontW(
                        -((pixels * scale).round() as i32).max(6),
                        0,
                        0,
                        0,
                        weight.0 as i32,
                        0,
                        0,
                        0,
                        DEFAULT_CHARSET,
                        OUT_TT_PRECIS,
                        CLIP_DEFAULT_PRECIS,
                        ANTIALIASED_QUALITY,
                        u32::from(FIXED_PITCH.0 | FF_MODERN.0),
                        w!("Consolas"),
                    )
                })
                .collect();
            let give_back = |handles: &[HFONT]| {
                for h in handles.iter().filter(|h| !h.is_invalid()) {
                    let _ = DeleteObject((*h).into());
                }
                if !dc.is_invalid() {
                    let _ = DeleteDC(dc);
                }
            };
            if dc.is_invalid() || handles.iter().any(HFONT::is_invalid) {
                give_back(&handles);
                return None;
            }
            let old_font = SelectObject(dc, handles[0].into());
            let fonts: [Font; 3] = std::array::from_fn(|i| {
                SelectObject(dc, handles[i].into());
                let mut m = TEXTMETRICW::default();
                let _ = GetTextMetricsW(dc, &mut m);
                Font { handle: handles[i], ascent: m.tmAscent, descent: m.tmDescent, width: m.tmAveCharWidth.max(1) }
            });
            let g = geometry(&fonts, scale, graph);
            let width = (2 * g.pad + g.inner) as u32;
            let height = (2 * g.pad + g.head + g.sub + g.gap + if graph { g.graph + g.gap } else { 0 } + METERS * g.meter) as u32;
            let info = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: width as i32,
                    // Rows top down.
                    biHeight: -(height as i32),
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB.0,
                    ..Default::default()
                },
                ..Default::default()
            };
            let mut bits = std::ptr::null_mut();
            let Ok(bitmap) = CreateDIBSection(Some(dc), &info, DIB_RGB_COLORS, &mut bits, None, 0) else {
                SelectObject(dc, old_font);
                give_back(&handles);
                return None;
            };
            let old_bitmap = SelectObject(dc, bitmap.into());
            SetBkMode(dc, TRANSPARENT);
            SetTextColor(dc, COLORREF(0x00FF_FFFF));
            Some(Painter {
                scale,
                graph,
                dc,
                bitmap,
                old: [old_font, old_bitmap],
                bits: bits.cast(),
                size: (width, height),
                fonts,
            })
        }
    }

    pub(super) fn scale(&self) -> f32 {
        self.scale
    }

    /// The largest picture's size, all rows shown.
    pub(super) fn size(&self) -> (u32, u32) {
        self.size
    }

    /// The width of `text` in `font`.
    fn measure(&self, font: usize, text: &[u16]) -> i32 {
        let mut size = SIZE::default();
        // SAFETY: our DC and font; the text lives through the calls.
        unsafe {
            SelectObject(self.dc, self.fonts[font].handle.into());
            let _ = GetTextExtentPoint32W(self.dc, text, &mut size);
        }
        size.cx
    }

    /// Draws `text` white at `x`, its baseline at `base`, and notes it in
    /// `runs` in `colour`; where it ends.
    fn put(&self, runs: &mut Vec<Run>, font: usize, x: i32, base: i32, text: &str, colour: Rgb) -> i32 {
        let wide: Vec<u16> = text.encode_utf16().collect();
        let width = self.measure(font, &wide);
        let f = &self.fonts[font];
        // SAFETY: our DC, with the font selected by `measure`.
        unsafe {
            let _ = TextOutW(self.dc, x, base - f.ascent, &wide);
        }
        runs.push(Run { x, top: base - f.ascent, width, height: f.ascent + f.descent, colour });
        x + width
    }

    /// [`Painter::put`] with the text ending at `right`.
    fn put_right(&self, runs: &mut Vec<Run>, font: usize, right: i32, base: i32, text: &str, colour: Rgb) {
        let wide: Vec<u16> = text.encode_utf16().collect();
        let x = right - self.measure(font, &wide);
        self.put(runs, font, x, base, text, colour);
    }

    /// The picture of `n`, on the dark card or not.
    pub(super) fn paint(&mut self, n: &Numbers, card: bool) -> Picture {
        let g = geometry(&self.fonts, self.scale, self.graph);
        let (width, height) = self.size;
        let bytes = (width * height * 4) as usize;
        // SAFETY: the bitmap's own bytes; GDI is done with them (flushed below
        // after every drawing).
        unsafe { std::ptr::write_bytes(self.bits, 0, bytes) };
        let px = |v: f32| ((v * self.scale).round() as i32).max(1);
        let (left, right) = (g.pad, g.pad + g.inner);
        let mut runs = Vec::with_capacity(24);
        // The frame rate and a frame's time.
        let mut y = g.pad;
        let base = y + self.fonts[BIG].ascent;
        let end = self.put(&mut runs, BIG, left, base, &format!("{:.0}", n.shown_fps), rate_colour(n.shown_fps));
        self.put(&mut runs, SMALL, end + px(4.0), base, "FPS", LABEL);
        self.put_right(&mut runs, MID, right, base, &format!("{:.1} ms", n.frame_ms), TEXT);
        y += g.head;
        let base = y + self.fonts[SMALL].ascent;
        let end = self.put(&mut runs, SMALL, left, base, "1% LOW", LABEL);
        match n.low_fps {
            Some(low) => self.put(&mut runs, SMALL, end + px(5.0), base, &format!("{low:.0}"), rate_colour(low)),
            None => self.put(&mut runs, SMALL, end + px(5.0), base, "-", LABEL),
        };
        if n.generated {
            self.put_right(&mut runs, SMALL, right, base, &format!("REAL {:.0}", n.fps), LABEL);
        }
        y += g.sub + g.gap;
        let graph = self.graph.then(|| {
            let area = (left, y, g.inner, g.graph);
            y += g.graph + g.gap;
            area
        });
        // The meters: a label, a value, and beside it at the right a second one.
        let value_at = left + 5 * self.fonts[MID].width;
        let meter = |runs: &mut Vec<Run>, y: &mut i32, label: &str, value: (String, Rgb), aside: (String, Rgb)| {
            let base = *y + self.fonts[MID].ascent + px(1.0);
            self.put(runs, SMALL, left, base, label, LABEL);
            self.put(runs, MID, value_at, base, &value.0, value.1);
            self.put_right(runs, SMALL, right, base, &aside.0, aside.1);
            *y += g.meter;
        };
        let none = || ("-".to_owned(), LABEL);
        meter(
            &mut runs,
            &mut y,
            "GPU",
            (format!("{:.0}%", n.card_busy), share_colour(n.card_busy, 95.0, 101.0)),
            (format!("{:.1} ms", n.card_ms), LABEL),
        );
        let gb = |bytes: u64| bytes as f64 / f64::from(1u32 << 30);
        let (vram, vram_share) = match n.vram {
            Some((used, budget)) if budget > 0 => {
                let share = used as f64 * 100.0 / budget as f64;
                let colour = share_colour(share, 90.0, 100.0);
                ((format!("{:.1}/{:.1} GB", gb(used), gb(budget)), colour), (format!("{share:.0}%"), colour))
            }
            _ => (none(), (String::new(), LABEL)),
        };
        meter(&mut runs, &mut y, "VRAM", vram, vram_share);
        let (cpu, ours) = match n.cpu {
            Some((pc, ours)) => ((format!("{pc:.0}%"), share_colour(pc, 85.0, 97.0)), (format!("GAME {ours:.0}%"), LABEL)),
            None => (none(), (String::new(), LABEL)),
        };
        meter(&mut runs, &mut y, "CPU", cpu, ours);
        let load = f64::from(n.ram_load);
        meter(
            &mut runs,
            &mut y,
            "RAM",
            (format!("{:.1} GB", gb(n.ram)), TEXT),
            (format!("PC {}%", n.ram_load), share_colour(load, 85.0, 95.0)),
        );
        if n.making > 0 {
            let base = y + self.fonts[MID].ascent + px(1.0);
            let what = if n.making == 1 { "PIPELINE" } else { "PIPELINES" };
            self.put(&mut runs, MID, left, base, &format!("MAKING {} {what}", n.making), WARN);
            y += g.meter;
        }
        let used = (y + g.pad).min(height as i32) as u32;
        // SAFETY: a plain call: GDI's drawing is in the bitmap after it.
        unsafe {
            let _ = GdiFlush();
        }
        // SAFETY: the bitmap's own bytes, which GDI has finished with.
        let mask = unsafe { std::slice::from_raw_parts(self.bits, bytes) };
        let mut pixels = vec![0u8; (width * used * 4) as usize];
        if card {
            lay_card(&mut pixels, width, used, 7.0 * self.scale);
        }
        let cover = |x: i32, y: i32| -> f32 {
            if x < 0 || y < 0 || x >= width as i32 || y >= used as i32 {
                return 0.0;
            }
            let at = ((y as u32 * width + x as u32) * 4) as usize;
            f32::from(mask[at].max(mask[at + 1]).max(mask[at + 2])) / 255.0
        };
        // A shadow down and to the right; without the card a dark rim all
        // round as well, for bright skies.
        let shift = px(1.0);
        let (rim, strength) = if card { (0, SHADOW_ALPHA) } else { (1, RIM_ALPHA) };
        for run in &runs {
            let inside = |x: i32, y: i32| x >= run.x && y >= run.top && x < run.x + run.width && y < run.top + run.height;
            for y in run.top - rim..run.top + run.height + shift + rim {
                for x in run.x - rim..run.x + run.width + shift + rim {
                    let mut most = 0.0f32;
                    for dy in -rim..=rim {
                        for dx in -rim..=rim {
                            let (from_x, from_y) = (x - shift + dx, y - shift + dy);
                            if inside(from_x, from_y) {
                                most = most.max(cover(from_x, from_y));
                            }
                        }
                    }
                    put_over(&mut pixels, width, used, x, y, SHADOW, strength * most);
                }
            }
        }
        for run in &runs {
            for y in run.top..run.top + run.height {
                for x in run.x..run.x + run.width {
                    put_over(&mut pixels, width, used, x, y, run.colour, cover(x, y));
                }
            }
        }
        if let Some(area) = graph {
            draw_graph(&mut pixels, (width, used), area, &n.times, self.scale);
        }
        Picture { width, height: used, pixels }
    }
}

fn rate_colour(fps: f64) -> Rgb {
    if fps >= 29.5 {
        GOOD
    } else if fps >= 20.0 {
        WARN
    } else {
        BAD
    }
}

fn share_colour(percent: f64, warn: f64, bad: f64) -> Rgb {
    if percent >= bad {
        BAD
    } else if percent >= warn {
        WARN
    } else {
        TEXT
    }
}

/// `colour` over the premultiplied pixel `p`, covering `a` of it.
fn blend(p: &mut [u8], Rgb(r, g, b): Rgb, a: f32) {
    if a.is_nan() || a <= 0.0 {
        return;
    }
    let a = a.min(1.0);
    let keep = 1.0 - a;
    let mix = |source: u8, there: u8| (f32::from(source) * a + f32::from(there) * keep + 0.5) as u8;
    p[0] = mix(r, p[0]);
    p[1] = mix(g, p[1]);
    p[2] = mix(b, p[2]);
    p[3] = (255.0 * a + f32::from(p[3]) * keep + 0.5) as u8;
}

/// [`blend`] at `(x, y)` of a picture that size, if it lies within.
fn put_over(pixels: &mut [u8], width: u32, height: u32, x: i32, y: i32, colour: Rgb, a: f32) {
    if x < 0 || y < 0 || x >= width as i32 || y >= height as i32 {
        return;
    }
    let at = ((y as u32 * width + x as u32) * 4) as usize;
    blend(&mut pixels[at..at + 4], colour, a);
}

/// The dark card under everything, its corners rounded by `radius`.
fn lay_card(pixels: &mut [u8], width: u32, height: u32, radius: f32) {
    let radius = radius.min(width as f32 / 2.0).min(height as f32 / 2.0).max(0.5);
    for y in 0..height {
        for x in 0..width {
            let (fx, fy) = (x as f32 + 0.5, y as f32 + 0.5);
            let (cx, cy) = (fx.clamp(radius, width as f32 - radius), fy.clamp(radius, height as f32 - radius));
            let distance = ((fx - cx).powi(2) + (fy - cy).powi(2)).sqrt();
            let cover = (radius - distance + 0.5).clamp(0.0, 1.0);
            put_over(pixels, width, height, x as i32, y as i32, CARD, CARD_ALPHA * cover);
        }
    }
}

/// The latest frames' times as bars, the newest at the right, on a faint
/// strip; a frame well over the median stands out in amber or red, and a
/// line marks the median.
fn draw_graph(pixels: &mut [u8], (width, height): (u32, u32), (x0, y0, w, h): (i32, i32, i32, i32), times: &[f32], scale: f32) {
    for y in y0..y0 + h {
        for x in x0..x0 + w {
            put_over(pixels, width, height, x, y, LABEL, 0.08);
        }
    }
    let bar = ((2.0 * scale).round() as i32).max(1);
    let shown = &times[times.len().saturating_sub((w / bar) as usize)..];
    if shown.is_empty() {
        return;
    }
    let mut sorted = shown.to_vec();
    sorted.sort_by(f32::total_cmp);
    let median = sorted[sorted.len() / 2].max(1.0);
    let top = (median * 2.5).max(20.0);
    let first = x0 + w - bar * shown.len() as i32;
    for (i, &t) in shown.iter().enumerate() {
        let tall = ((t / top).min(1.0) * h as f32).round().max(1.0) as i32;
        let colour = if t > 2.0 * median {
            BAD
        } else if t > 1.4 * median {
            WARN
        } else {
            BARS
        };
        let x = first + i as i32 * bar;
        for y in y0 + h - tall..y0 + h {
            for x in x..x + bar {
                put_over(pixels, width, height, x, y, colour, 0.85);
            }
        }
    }
    let line = y0 + h - ((median / top) * h as f32).round() as i32;
    for x in x0..x0 + w {
        put_over(pixels, width, height, x, line, TEXT, 0.3);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn numbers() -> Numbers {
        Numbers {
            fps: 31.0,
            shown_fps: 31.0,
            generated: false,
            frame_ms: 32.3,
            low_fps: Some(22.0),
            card_busy: 64.0,
            card_ms: 20.6,
            vram: Some((11 << 30, 16 << 30)),
            cpu: Some((48.0, 31.0)),
            ram: 9 << 30,
            ram_load: 71,
            making: 3,
            times: std::iter::repeat_n(32.0, 150).chain([90.0]).collect(),
        }
    }

    fn alpha(p: &Picture, x: u32, y: u32) -> u8 {
        p.pixels[((y * p.width + x) * 4 + 3) as usize]
    }

    #[test]
    fn the_picture_has_text_on_a_card_and_stays_premultiplied() {
        let Some(mut painter) = Painter::new(1.0, true) else {
            panic!("GDI made no fonts or bitmap");
        };
        let (width, height) = painter.size();
        let picture = painter.paint(&numbers(), true);
        assert_eq!(picture.width, width);
        assert_eq!(picture.height, height, "all rows used: pipelines are being made");
        assert_eq!(picture.pixels.len(), (width * height * 4) as usize);
        // Premultiplied: no colour above its alpha.
        assert!(picture.pixels.chunks(4).all(|p| p[0] <= p[3] && p[1] <= p[3] && p[2] <= p[3]));
        // The card is under it all: its corner is rounded off, its middle
        // part covered as the card's alpha says (or more, where text is).
        let card = (255.0 * CARD_ALPHA).round() as u8;
        assert_eq!(alpha(&picture, 0, 0), 0, "a rounded corner");
        assert!(alpha(&picture, width - 3, height / 2) >= card - 1);
        // There is text: pixels opaque (or nearly) where glyphs are.
        let opaque = picture.pixels.chunks(4).filter(|p| p[3] >= 250).count();
        assert!(opaque > 200, "{opaque} opaque pixels");
        // Without pipelines being made the last row goes.
        let fewer = painter.paint(&Numbers { making: 0, ..numbers() }, true);
        assert!(fewer.height < height);
        assert_eq!(fewer.pixels.len(), (width * fewer.height * 4) as usize);
    }

    #[test]
    fn without_the_card_only_text_and_graph_cover() {
        let mut painter = Painter::new(1.5, false).expect("GDI");
        let picture = painter.paint(&Numbers { times: Vec::new(), ..numbers() }, false);
        // Most of the picture is bare.
        let bare = picture.pixels.chunks(4).filter(|p| p[3] == 0).count();
        assert!(bare * 2 > picture.pixels.len() / 4, "{bare} bare pixels");
        assert!(picture.pixels.chunks(4).all(|p| p[0] <= p[3] && p[1] <= p[3] && p[2] <= p[3]));
        // A larger scale, a larger picture.
        let small = Painter::new(1.0, false).expect("GDI");
        assert!(painter.size().0 > small.size().0 && painter.size().1 > small.size().1);
    }

    #[test]
    fn the_graph_shows_the_newest_frames_at_the_right() {
        let (width, height) = (60u32, 20u32);
        let mut pixels = vec![0u8; (width * height * 4) as usize];
        // 30 frames of 30 ms and the newest of 90 ms: a full red bar at the
        // right, short bars before it, nothing left of them but the strip.
        let times: Vec<f32> = std::iter::repeat_n(30.0, 30).chain([90.0]).collect();
        draw_graph(&mut pixels, (width, height), (0, 0, 60, 20), &times, 1.0);
        let at = |x: u32, y: u32| &pixels[((y * width + x) * 4) as usize..][..4];
        // Bars are 2 wide: the newest is x 58-59, red to the top.
        assert!(at(59, 0)[0] > at(59, 0)[2], "red at the top of the newest bar: {:?}", at(59, 0));
        // The one before it reaches 30/75 of the height (top = 2.5 x the median).
        assert!(at(57, 19)[3] > 200 && at(57, 0)[3] < 60);
        // Left of 31 bars (62 pixels): no bar room at all here, but on a
        // wider strip the left is the strip only.
        let mut wide = vec![0u8; (200 * 20 * 4) as usize];
        draw_graph(&mut wide, (200, 20), (0, 0, 200, 20), &times, 1.0);
        assert!(wide[(19 * 200 + 5) * 4 + 3] < 30, "only the faint strip left of the bars");
    }

    #[test]
    fn blending_is_premultiplied_over() {
        let mut p = [0u8, 0, 128, 128];
        blend(&mut p, Rgb(255, 255, 255), 0.5);
        assert_eq!(p, [128, 128, 192, 192]);
        blend(&mut p, Rgb(255, 0, 0), 0.0);
        assert_eq!(p, [128, 128, 192, 192]);
        blend(&mut p, Rgb(255, 0, 0), f32::NAN);
        assert_eq!(p, [128, 128, 192, 192]);
        blend(&mut p, Rgb(10, 20, 30), 2.0);
        assert_eq!(p, [10, 20, 30, 255]);
    }
}
