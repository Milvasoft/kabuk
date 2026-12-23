//! Free drawing in pixels, for surfaces that are no tree of boxes: a picture with marks
//! on it, a selection over the screen (PLAN M24). The same items are drawn on a window
//! or into memory, so a saved picture is what was seen.

use std::borrow::Cow;

use kabuk_theme::Color;
use windows::core::{Interface, HSTRING};
use windows::Win32::Foundation::{POINT, RECT};
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows_numerics::{Matrix3x2, Vector2};

use super::draw::{bitmap, d2d_color, draw_layout, multiply, rect_f, Brushes, Frame, Palette};
use super::offscreen::Pixels;
use super::{Context, Gpu, RenderError, Result, WindowSurface};
use crate::geom::{Point, Rect, Scale};
use crate::node::Layout;

/// A dash and the gap after it, in line widths.
const DASHES: [f32; 2] = [4.0, 3.0];
/// Wider than any line shown, and small enough for centred words to be measured exactly.
const ONE_LINE: f32 = 100_000.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Along {
    Start,
    Middle,
    End,
}

/// Words in any of Windows' fonts, broken into lines within their box.
#[derive(Clone, Debug, PartialEq)]
pub struct Words {
    pub text: String,
    pub font: String,
    pub size: f32,
    pub color: Color,
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub across: Along,
    pub down: Along,
}

pub enum Item<'a> {
    /// A stored picture, or the part `from` of it (its own pixels), into `to`. `smooth`
    /// when scaled; without it every pixel stays a square.
    Picture {
        key: u64,
        from: Option<Rect>,
        to: Rect,
        smooth: bool,
        opacity: f32,
    },
    Fill {
        rect: Rect,
        color: Color,
        radius: f32,
    },
    /// A line inside the edge of `rect`.
    Outline {
        rect: Rect,
        color: Color,
        width: f32,
        radius: f32,
        dashed: bool,
    },
    Oval {
        rect: Rect,
        fill: Option<Color>,
        line: Option<(Color, f32)>,
    },
    /// A line with round ends and corners; one point is a dot.
    Path {
        points: Cow<'a, [(f32, f32)]>,
        color: Color,
        width: f32,
    },
    /// A filled shape.
    Patch {
        points: Cow<'a, [(f32, f32)]>,
        color: Color,
    },
    Words {
        rect: Rect,
        words: Words,
    },
    /// `items` turned clockwise about `about` by `degrees`.
    Turned {
        degrees: f32,
        about: (f32, f32),
        items: Vec<Item<'a>>,
    },
    /// `items` made `by` times as large, then moved to `to`.
    Moved {
        to: (f32, f32),
        by: f32,
        items: Vec<Item<'a>>,
    },
    /// What of `items` lies within `rect`.
    Clip {
        rect: Rect,
        items: Vec<Item<'a>>,
    },
    /// Laid-out nodes at `scale`, their corner at `at`; not within a turn.
    Nodes {
        layout: Cow<'a, Layout>,
        palette: &'a Palette,
        scale: Scale,
        at: (f32, f32),
    },
}

impl WindowSurface {
    /// Draws `items`, in the surface's pixels, over nothing. They appear with
    /// [`Gpu::commit`].
    pub fn draw_board(&mut self, gpu: &Gpu, items: &[Item]) -> Result<()> {
        let (w, h) = self.size();
        let update = RECT {
            left: 0,
            top: 0,
            right: w as i32,
            bottom: h as i32,
        };
        let mut offset = POINT::default();
        let (surface, brushes) = self.parts();
        // SAFETY: BeginDraw/EndDraw bracket every drawing call; the context is used only in
        // between, at 96 DPI so its units are the surface's pixels.
        let drawn = unsafe {
            let ctx: ID2D1DeviceContext = surface.BeginDraw(Some(&update), &mut offset).ctx("begin draw")?;
            ctx.SetDpi(Scale::BASE_DPI, Scale::BASE_DPI);
            ctx.SetTransform(&Matrix3x2::translation(offset.x as f32, offset.y as f32));
            let clip = rect_f(Rect::new(0.0, 0.0, w as f32, h as f32));
            ctx.PushAxisAlignedClip(&clip, D2D1_ANTIALIAS_MODE_ALIASED);
            ctx.Clear(Some(&D2D1_COLOR_F::default()));
            let drawn = draw_items(gpu, &ctx, brushes, items);
            ctx.PopAxisAlignedClip();
            let ended = surface.EndDraw().ctx("end draw");
            drawn.and(ended)
        };
        if matches!(drawn, Err(RenderError::DeviceLost)) {
            *brushes = Brushes::default();
            gpu.images.lose_bitmaps();
        }
        drawn
    }
}

impl Gpu {
    /// `items` drawn into memory, over nothing.
    pub fn render_board(&self, width: u32, height: u32, items: &[Item]) -> Result<Pixels> {
        self.offscreen(width, height, Scale::BASE_DPI, Color::TRANSPARENT, |ctx| {
            draw_items(self, ctx, &mut Brushes::default(), items)
        })
    }

    /// The height `words` take, `width` wide.
    pub fn words_height(&self, words: &Words, width: f32) -> Result<f32> {
        let layout = self.words_layout(words, width, 0.0)?;
        let mut m = DWRITE_TEXT_METRICS::default();
        // SAFETY: a valid out structure.
        unsafe { layout.GetMetrics(&mut m) }.ctx("text metrics")?;
        Ok(m.height)
    }

    /// The width `words` take on one line for each of theirs.
    pub fn words_width(&self, words: &Words) -> Result<f32> {
        let layout = self.words_layout(words, ONE_LINE, 0.0)?;
        let mut m = DWRITE_TEXT_METRICS::default();
        // SAFETY: a valid out structure.
        unsafe { layout.GetMetrics(&mut m) }.ctx("text metrics")?;
        Ok(m.widthIncludingTrailingWhitespace)
    }

    /// Where the caret stands before character `at` (counted in UTF-16 units) of `words`
    /// in `rect`: a line of no width.
    pub fn caret(&self, words: &Words, rect: Rect, at: usize) -> Result<Rect> {
        let layout = self.words_layout(words, rect.w, rect.h)?;
        let (mut x, mut y, mut m) = (0.0, 0.0, DWRITE_HIT_TEST_METRICS::default());
        // SAFETY: valid out pointers.
        unsafe { layout.HitTestTextPosition(at as u32, false, &mut x, &mut y, &mut m) }.ctx("caret")?;
        Ok(Rect::new(rect.x + x, rect.y + y, 0.0, m.height))
    }

    /// The place in `words` (UTF-16 units) nearest to `p`.
    pub fn caret_at(&self, words: &Words, rect: Rect, p: Point) -> Result<usize> {
        let layout = self.words_layout(words, rect.w, rect.h)?;
        let (mut after, mut inside, mut m) = Default::default();
        // SAFETY: valid out pointers.
        unsafe { layout.HitTestPoint(p.x - rect.x, p.y - rect.y, &mut after, &mut inside, &mut m) }.ctx("caret at")?;
        Ok(m.textPosition as usize + if after.as_bool() { m.length as usize } else { 0 })
    }

    fn words_layout(&self, words: &Words, w: f32, h: f32) -> Result<IDWriteTextLayout> {
        let text: Vec<u16> = words.text.encode_utf16().collect();
        let along = |a: Along, start, middle, end| match a {
            Along::Start => start,
            Along::Middle => middle,
            Along::End => end,
        };
        // SAFETY: plain factory calls; the text outlives the one that copies it.
        unsafe {
            let format = self
                .text
                .factory
                .CreateTextFormat(
                    &HSTRING::from(words.font.as_str()),
                    None,
                    if words.bold {
                        DWRITE_FONT_WEIGHT_BOLD
                    } else {
                        DWRITE_FONT_WEIGHT_NORMAL
                    },
                    if words.italic {
                        DWRITE_FONT_STYLE_ITALIC
                    } else {
                        DWRITE_FONT_STYLE_NORMAL
                    },
                    DWRITE_FONT_STRETCH_NORMAL,
                    words.size.max(1.0),
                    &HSTRING::from("en-us"),
                )
                .ctx("words format")?;
            let across = along(
                words.across,
                DWRITE_TEXT_ALIGNMENT_LEADING.0,
                DWRITE_TEXT_ALIGNMENT_CENTER.0,
                DWRITE_TEXT_ALIGNMENT_TRAILING.0,
            );
            let down = along(
                words.down,
                DWRITE_PARAGRAPH_ALIGNMENT_NEAR.0,
                DWRITE_PARAGRAPH_ALIGNMENT_CENTER.0,
                DWRITE_PARAGRAPH_ALIGNMENT_FAR.0,
            );
            format
                .SetTextAlignment(DWRITE_TEXT_ALIGNMENT(across))
                .ctx("alignment")?;
            format
                .SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT(down))
                .ctx("alignment")?;
            let layout = self
                .text
                .factory
                .CreateTextLayout(&text, &format, w.max(1.0), h.max(0.0))
                .ctx("words layout")?;
            if words.underline {
                let all = DWRITE_TEXT_RANGE {
                    startPosition: 0,
                    length: text.len() as u32,
                };
                layout.SetUnderline(true, all).ctx("underline")?;
            }
            Ok(layout)
        }
    }
}

/// The names of Windows' font families, in alphabetical order.
pub fn system_fonts() -> Vec<String> {
    let read = || -> windows::core::Result<Vec<String>> {
        // SAFETY: (whole block) plain queries; each buffer is as long as it is said to be.
        unsafe {
            let factory: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
            let mut all = None;
            factory.GetSystemFontCollection(&mut all, false)?;
            let all = all.ok_or_else(windows::core::Error::empty)?;
            let mut names = Vec::new();
            for i in 0..all.GetFontFamilyCount() {
                let family = all.GetFontFamily(i)?.GetFamilyNames()?;
                let mut name = vec![0u16; family.GetStringLength(0)? as usize + 1];
                family.GetString(0, &mut name)?;
                name.pop();
                names.push(String::from_utf16_lossy(&name));
            }
            Ok(names)
        }
    };
    let mut names = read().unwrap_or_default();
    names.sort();
    names.dedup();
    names
}

fn draw_items(gpu: &Gpu, ctx: &ID2D1DeviceContext, brushes: &mut Brushes, items: &[Item]) -> Result<()> {
    // SAFETY: (whole function) drawing between BeginDraw/EndDraw on the caller's context
    // with resources made on it; every transform and clip set is taken back.
    for item in items {
        // SAFETY: draws with brushes and shapes made here, on a context that is drawing.
        let brush = |c: Color| unsafe { ctx.CreateSolidColorBrush(&d2d_color(c), None) }.ctx("brush");
        match item {
            Item::Picture {
                key,
                from,
                to,
                smooth,
                opacity,
            } => {
                let Some(b) = bitmap(gpu, ctx, *key)? else { continue };
                let from = from.map(rect_f);
                let how = if *smooth {
                    D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC
                } else {
                    D2D1_INTERPOLATION_MODE_NEAREST_NEIGHBOR
                };
                // SAFETY: draws with brushes and shapes made here, on a context that is drawing.
                unsafe {
                    ctx.DrawBitmap(
                        &b,
                        Some(&rect_f(*to)),
                        *opacity,
                        how,
                        from.as_ref().map(std::ptr::from_ref),
                        None,
                    );
                }
            }
            Item::Fill { rect, color, radius } => {
                let shape = rounded(*rect, *radius);
                // SAFETY: draws with brushes and shapes made here, on a context that is drawing.
                unsafe { ctx.FillRoundedRectangle(&shape, &brush(*color)?) };
            }
            Item::Outline {
                rect,
                color,
                width,
                radius,
                dashed,
            } => {
                let half = width / 2.0;
                let inner = Rect::new(rect.x + half, rect.y + half, rect.w - width, rect.h - width);
                let style = if *dashed { Some(stroke(gpu, true)?) } else { None };
                let shape = rounded(inner, (radius - half).max(0.0));
                // SAFETY: draws with brushes and shapes made here, on a context that is drawing.
                unsafe { ctx.DrawRoundedRectangle(&shape, &brush(*color)?, *width, style.as_ref()) };
            }
            Item::Oval { rect, fill, line } => {
                let oval = |r: Rect| D2D1_ELLIPSE {
                    point: Vector2 {
                        X: r.x + r.w / 2.0,
                        Y: r.y + r.h / 2.0,
                    },
                    radiusX: r.w / 2.0,
                    radiusY: r.h / 2.0,
                };
                if let Some(c) = fill {
                    // SAFETY: draws with brushes and shapes made here, on a context that is drawing.
                    unsafe { ctx.FillEllipse(&oval(*rect), &brush(*c)?) };
                }
                if let Some((c, w)) = line {
                    let r = Rect::new(rect.x + w / 2.0, rect.y + w / 2.0, rect.w - w, rect.h - w);
                    // SAFETY: draws with brushes and shapes made here, on a context that is drawing.
                    unsafe { ctx.DrawEllipse(&oval(r), &brush(*c)?, *w, None) };
                }
            }
            Item::Path { points, color, width } => match &points[..] {
                [] => {}
                [(x, y)] => {
                    let dot = D2D1_ELLIPSE {
                        point: Vector2 { X: *x, Y: *y },
                        radiusX: width / 2.0,
                        radiusY: width / 2.0,
                    };
                    // SAFETY: draws with brushes and shapes made here, on a context that is drawing.
                    unsafe { ctx.FillEllipse(&dot, &brush(*color)?) };
                }
                _ => {
                    let g = geometry(gpu, points, false)?;
                    // SAFETY: draws with brushes and shapes made here, on a context that is drawing.
                    unsafe { ctx.DrawGeometry(&g, &brush(*color)?, *width, &stroke(gpu, false)?) };
                }
            },
            Item::Patch { points, color } => {
                if points.len() > 2 {
                    let g = geometry(gpu, points, true)?;
                    // SAFETY: draws with brushes and shapes made here, on a context that is drawing.
                    unsafe { ctx.FillGeometry(&g, &brush(*color)?, None) };
                }
            }
            Item::Words { rect, words } => {
                let layout = gpu.words_layout(words, rect.w, rect.h)?;
                let at = Vector2 { X: rect.x, Y: rect.y };
                // SAFETY: draws with brushes and shapes made here, on a context that is drawing.
                unsafe {
                    ctx.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
                    ctx.DrawTextLayout(
                        at,
                        &layout,
                        &brush(words.color)?,
                        D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT,
                    );
                }
            }
            Item::Turned { degrees, about, items } => {
                let (s, c) = degrees.to_radians().sin_cos();
                let (x, y) = *about;
                let turn = Matrix3x2 {
                    M11: c,
                    M12: s,
                    M21: -s,
                    M22: c,
                    M31: x - c * x + s * y,
                    M32: y - s * x - c * y,
                };
                within(ctx, &turn, || draw_items(gpu, ctx, brushes, items))?;
            }
            Item::Moved { to, by, items } => {
                let m = Matrix3x2 {
                    M11: *by,
                    M12: 0.0,
                    M21: 0.0,
                    M22: *by,
                    M31: to.0,
                    M32: to.1,
                };
                within(ctx, &m, || draw_items(gpu, ctx, brushes, items))?;
            }
            Item::Clip { rect, items } => {
                // A layer, not an axis-aligned clip: that one would clip to the upright
                // rectangle around a turned one.
                // SAFETY: a plain call with a rectangle of ours.
                let shape = unsafe { gpu.d2d_factory.CreateRectangleGeometry(&rect_f(*rect)) }.ctx("clip")?;
                let layer = D2D1_LAYER_PARAMETERS1 {
                    contentBounds: rect_f(*rect),
                    geometricMask: std::mem::ManuallyDrop::new(shape.cast::<ID2D1Geometry>().ok()),
                    maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
                    maskTransform: Matrix3x2::identity(),
                    opacity: 1.0,
                    opacityBrush: std::mem::ManuallyDrop::new(None),
                    layerOptions: D2D1_LAYER_OPTIONS1_NONE,
                };
                // SAFETY: the layer and what it points to outlive the call; popped below.
                unsafe { ctx.PushLayer(&layer, None) };
                let drawn = draw_items(gpu, ctx, brushes, items);
                // SAFETY: ends the layer begun above.
                unsafe { ctx.PopLayer() };
                drop(std::mem::ManuallyDrop::into_inner(layer.geometricMask));
                drawn?;
            }
            Item::Nodes {
                layout,
                palette,
                scale,
                at,
            } => {
                let (mut dpi_x, mut dpi_y) = (0.0, 0.0);
                let mut before = Matrix3x2::default();
                // SAFETY: draws with brushes and shapes made here, on a context that is drawing.
                unsafe {
                    ctx.GetDpi(&mut dpi_x, &mut dpi_y);
                    ctx.GetTransform(&mut before);
                    ctx.SetDpi(scale.0 * Scale::BASE_DPI, scale.0 * Scale::BASE_DPI);
                    // The transform is in DIPs, whose size just changed.
                    ctx.SetTransform(&Matrix3x2::translation(
                        (before.M31 + at.0) / scale.0,
                        (before.M32 + at.1) / scale.0,
                    ));
                    ctx.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
                    ctx.SetTextRenderingParams(gpu.text.rendering_params().as_ref());
                }
                let drawn = draw_layout(
                    gpu,
                    ctx,
                    brushes,
                    &Frame {
                        layout,
                        palette,
                        scale: *scale,
                        origin: (0.0, 0.0),
                        clip: None,
                    },
                );
                // SAFETY: draws with brushes and shapes made here, on a context that is drawing.
                unsafe {
                    ctx.SetDpi(dpi_x, dpi_y);
                    ctx.SetTransform(&before);
                }
                drawn?;
            }
        }
    }
    Ok(())
}

/// `draw` with `m` before the context's own transform.
fn within(ctx: &ID2D1DeviceContext, m: &Matrix3x2, draw: impl FnOnce() -> Result<()>) -> Result<()> {
    let mut before = Matrix3x2::default();
    // SAFETY: a valid out pointer; the transform is set back.
    unsafe {
        ctx.GetTransform(&mut before);
        ctx.SetTransform(&multiply(m, &before));
    }
    let drawn = draw();
    // SAFETY: as above.
    unsafe { ctx.SetTransform(&before) };
    drawn
}

fn rounded(rect: Rect, radius: f32) -> D2D1_ROUNDED_RECT {
    let radius = radius.min(rect.w / 2.0).min(rect.h / 2.0).max(0.0);
    D2D1_ROUNDED_RECT {
        rect: rect_f(rect),
        radiusX: radius,
        radiusY: radius,
    }
}

fn stroke(gpu: &Gpu, dashed: bool) -> Result<ID2D1StrokeStyle> {
    let round = D2D1_STROKE_STYLE_PROPERTIES1 {
        startCap: D2D1_CAP_STYLE_ROUND,
        endCap: D2D1_CAP_STYLE_ROUND,
        dashCap: D2D1_CAP_STYLE_FLAT,
        lineJoin: D2D1_LINE_JOIN_ROUND,
        miterLimit: 1.0,
        dashStyle: if dashed {
            D2D1_DASH_STYLE_CUSTOM
        } else {
            D2D1_DASH_STYLE_SOLID
        },
        dashOffset: 0.0,
        transformType: D2D1_STROKE_TRANSFORM_TYPE_NORMAL,
    };
    // SAFETY: plain creation; the dashes are copied.
    let style = unsafe { gpu.d2d_factory.CreateStrokeStyle(&round, dashed.then_some(&DASHES[..])) };
    style.map(Into::into).ctx("stroke style")
}

fn geometry(gpu: &Gpu, points: &[(f32, f32)], closed: bool) -> Result<ID2D1PathGeometry1> {
    let at = |p: &(f32, f32)| Vector2 { X: p.0, Y: p.1 };
    let rest: Vec<Vector2> = points.iter().skip(1).map(at).collect();
    let first = points.first().map(at).unwrap_or_default();
    let (begin, end) = if closed {
        (D2D1_FIGURE_BEGIN_FILLED, D2D1_FIGURE_END_CLOSED)
    } else {
        (D2D1_FIGURE_BEGIN_HOLLOW, D2D1_FIGURE_END_OPEN)
    };
    // SAFETY: a new geometry, written once and closed.
    unsafe {
        let g = gpu.d2d_factory.CreatePathGeometry().ctx("path")?;
        let sink = g.Open().ctx("path sink")?;
        sink.SetFillMode(D2D1_FILL_MODE_WINDING);
        sink.BeginFigure(first, begin);
        sink.AddLines(&rest);
        sink.EndFigure(end);
        sink.Close().ctx("path end")?;
        Ok(g)
    }
}

#[cfg(test)]
mod tests {
    //! Edge cases: a part of a picture without smoothing, a clip inside a turn, a path of
    //! one point and of none, an oval's line inside its soft edge, nodes at a scale, words that wrap, an unknown picture.
    use super::*;
    use crate::node::{Node, Paint, Role};

    const RED: Color = Color {
        r: 255,
        g: 0,
        b: 0,
        a: 1.0,
    };
    const BLUE: Color = Color {
        r: 0,
        g: 0,
        b: 255,
        a: 1.0,
    };
    const R: [u8; 4] = [255, 0, 0, 255];
    const B: [u8; 4] = [0, 0, 255, 255];
    const NONE: [u8; 4] = [0; 4];

    fn fill(x: f32, y: f32, w: f32, h: f32, color: Color) -> Item<'static> {
        Item::Fill {
            rect: Rect::new(x, y, w, h),
            color,
            radius: 0.0,
        }
    }

    #[test]
    fn a_picture_s_part_keeps_its_pixels() {
        let gpu = Gpu::new().unwrap();
        gpu.images.set_sized(7, 2, 1, vec![0, 0, 255, 255, 255, 0, 0, 255]);
        let part = |key| Item::Picture {
            key,
            from: Some(Rect::new(1.0, 0.0, 1.0, 1.0)),
            to: Rect::new(2.0, 2.0, 4.0, 4.0),
            smooth: false,
            opacity: 1.0,
        };
        let p = gpu.render_board(8, 8, &[part(7), part(8)]).unwrap();
        assert_eq!((p.at(2, 2), p.at(5, 5), p.at(6, 6)), (B, B, NONE));
    }

    #[test]
    fn turns_moves_and_clips_nest() {
        let gpu = Gpu::new().unwrap();
        let p = gpu
            .render_board(
                40,
                40,
                &[Item::Turned {
                    degrees: 90.0,
                    about: (20.0, 20.0),
                    items: vec![Item::Clip {
                        rect: Rect::new(10.0, 18.0, 20.0, 4.0),
                        items: vec![Item::Moved {
                            to: (0.0, 10.0),
                            by: 2.0,
                            items: vec![fill(0.0, 0.0, 20.0, 10.0, RED)],
                        }],
                    }],
                }],
            )
            .unwrap();
        // A wide strip stands upright.
        assert_eq!((p.at(20, 12), p.at(20, 28)), (R, R));
        assert_eq!((p.at(12, 20), p.at(20, 5)), (NONE, NONE));
    }

    #[test]
    fn lines_dots_and_shapes() {
        let gpu = Gpu::new().unwrap();
        let square = [(20.0, 0.0), (30.0, 0.0), (30.0, 10.0), (20.0, 10.0)];
        let p = gpu
            .render_board(
                40,
                20,
                &[
                    Item::Path {
                        points: [(5.0, 5.0)].to_vec().into(),
                        color: RED,
                        width: 6.0,
                    },
                    Item::Path {
                        points: [].to_vec().into(),
                        color: RED,
                        width: 6.0,
                    },
                    Item::Path {
                        points: [(2.0, 15.0), (12.0, 15.0)].to_vec().into(),
                        color: BLUE,
                        width: 4.0,
                    },
                    Item::Patch {
                        points: square.to_vec().into(),
                        color: BLUE,
                    },
                    Item::Outline {
                        rect: Rect::new(20.0, 0.0, 10.0, 10.0),
                        color: RED,
                        width: 2.0,
                        radius: 0.0,
                        dashed: false,
                    },
                    Item::Oval {
                        rect: Rect::new(30.0, 10.0, 10.0, 10.0),
                        fill: Some(RED),
                        line: Some((BLUE, 2.0)),
                    },
                ],
            )
            .unwrap();
        assert_eq!((p.at(5, 5), p.at(7, 15), p.at(25, 5)), (R, B, B));
        assert_eq!((p.at(20, 5), p.at(35, 15), p.at(35, 11)), (R, R, B));
        assert_eq!(p.at(30, 10), NONE);
    }

    #[test]
    fn nodes_and_words_stand_where_they_are_put() {
        let gpu = Gpu::new().unwrap();
        let palette = Palette::new([(Role::Fg, RED)]);
        let node = Node::spacer(4.0, 4.0).paint(Paint {
            fill: Role::Fg,
            border: None,
            radius: 0.0,
        });
        let layout = crate::node::layout(&node, Point::default(), &gpu.text);
        let nodes = Item::Nodes {
            layout: Cow::Borrowed(&layout),
            palette: &palette,
            scale: Scale(2.0),
            at: (10.0, 10.0),
        };
        let p = gpu
            .render_board(30, 30, &[nodes, fill(20.0, 20.0, 2.0, 2.0, BLUE)])
            .unwrap();
        assert_eq!(
            (p.at(10, 10), p.at(17, 17), p.at(18, 18), p.at(20, 20)),
            (R, R, NONE, B)
        );

        let words = Words {
            text: "one two three".into(),
            font: "Segoe UI".into(),
            size: 10.0,
            color: RED,
            bold: false,
            italic: false,
            underline: false,
            across: Along::Start,
            down: Along::Start,
        };
        let one = gpu.words_height(&words, 500.0).unwrap();
        assert!(gpu.words_height(&words, 25.0).unwrap() > 2.0 * one);
        assert!(gpu.words_width(&words).unwrap() > 40.0);
        let start = gpu.words_width(&words).unwrap();
        for across in [Along::Start, Along::Middle, Along::End] {
            let w = gpu
                .words_width(&Words {
                    across,
                    ..words.clone()
                })
                .unwrap();
            assert!((w - start).abs() < 0.1, "{across:?}: {w}, not {start}");
        }
        let place = Rect::new(5.0, 5.0, 200.0, 20.0);
        let end = gpu.caret(&words, place, 13).unwrap();
        assert!(end.x > gpu.caret(&words, place, 3).unwrap().x && end.h > 5.0);
        assert_eq!(
            gpu.caret_at(
                &words,
                place,
                Point {
                    x: end.x + 50.0,
                    y: 8.0
                }
            )
            .unwrap(),
            13
        );
        assert!(system_fonts().iter().any(|f| f == "Segoe UI"));
    }
}
