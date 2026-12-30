//! A window's drawing surface: a DirectComposition surface on a visual of the window
//! (which has `WS_EX_NOREDIRECTIONBITMAP`). Updates can be partial: only the changed
//! rectangle is drawn, DirectComposition keeps the rest. Redrawing a whole bar for a
//! changed number would cost several times more CPU (measured in M1).

use windows::Win32::Foundation::{HWND, POINT, RECT};
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::DirectComposition::{
    IDCompositionAnimation, IDCompositionEffectGroup, IDCompositionScaleTransform, IDCompositionSurface,
    IDCompositionTarget, IDCompositionVisual2,
};
use windows::Win32::Graphics::Dxgi::Common::*;
use windows_numerics::Matrix3x2;

use super::draw::{draw_layout, Brushes, Frame, Palette};
use super::{Context, Gpu, RenderError, Result};
use crate::cascade;
use crate::geom::{Rect, Scale};
use crate::motion::{self, Cubic, Motion, Pose, Transition};
use crate::node::{Draw, Layout, Paint, Role};

/// A rectangle in the surface's physical pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PixelRect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

pub struct WindowSurface {
    surface: IDCompositionSurface,
    _target: IDCompositionTarget,
    visual: IDCompositionVisual2,
    /// The visual's opacity and its scale about the centre, for [`WindowSurface::play`].
    effect: IDCompositionEffectGroup,
    zoom: IDCompositionScaleTransform,
    /// The content before a change, above the new one while it fades out, and when it
    /// has faded.
    fading: Option<(IDCompositionVisual2, IDCompositionSurface, std::time::Instant)>,
    /// The rows coming in one after another, in place of the content.
    cascade: Option<Cascade>,
    /// The light on the part under the mouse, and those going out until they have.
    light: Option<Light>,
    dimming: Vec<(Light, std::time::Instant)>,
    /// Where it grows from, as shares of its size.
    pivot: (f32, f32),
    /// Kept from frame to frame, so a redraw (the dock magnifying, the app grid
    /// wiggling) makes no new brushes.
    brushes: Brushes,
    width: u32,
    height: u32,
}

/// The content taken apart while its rows come in ([`WindowSurface::cascade`]).
struct Cascade {
    /// The panel behind, shown by the window's own visual, and what is on it, shown band by
    /// band by `rows`.
    back: IDCompositionSurface,
    content: IDCompositionSurface,
    rows: Vec<IDCompositionVisual2>,
    ends: std::time::Instant,
}

/// A light over a part of the content ([`WindowSurface::light`]).
struct Light {
    visual: IDCompositionVisual2,
    effect: IDCompositionEffectGroup,
    zoom: IDCompositionScaleTransform,
    /// How strong it is, apart from its coming and going.
    strength: IDCompositionEffectGroup,
    motion: Motion,
}

/// Half of a side, for the centre of what grows.
const HALF: f32 = 0.5;

fn create_surface(gpu: &Gpu, width: u32, height: u32) -> Result<IDCompositionSurface> {
    // SAFETY: plain creation on a live device.
    unsafe {
        gpu.dcomp.CreateSurface(
            width.max(1),
            height.max(1),
            DXGI_FORMAT_B8G8R8A8_UNORM,
            DXGI_ALPHA_MODE_PREMULTIPLIED,
        )
    }
    .ctx("composition surface")
}

impl WindowSurface {
    /// `hwnd` is the raw window handle; `width`/`height` in physical pixels.
    pub fn new(gpu: &Gpu, hwnd: isize, width: u32, height: u32) -> Result<WindowSurface> {
        // SAFETY: plain creation calls on live devices; the window belongs to this thread.
        unsafe {
            let target = gpu
                .dcomp
                .CreateTargetForHwnd(HWND(hwnd as *mut _), true)
                .ctx("composition target")?;
            let visual = gpu.dcomp.CreateVisual().ctx("visual")?;
            let surface = create_surface(gpu, width, height)?;
            visual.SetContent(&surface).ctx("visual content")?;
            let effect = gpu.dcomp.CreateEffectGroup().ctx("effect group")?;
            visual.SetEffect(&effect).ctx("visual effect")?;
            let zoom = gpu.dcomp.CreateScaleTransform().ctx("scale transform")?;
            zoom.SetCenterX2(width as f32 * HALF).ctx("scale centre")?;
            zoom.SetCenterY2(height as f32 * HALF).ctx("scale centre")?;
            visual.SetTransform(&zoom).ctx("visual transform")?;
            target.SetRoot(&visual).ctx("composition root")?;
            gpu.dcomp.Commit().ctx("commit")?;
            Ok(WindowSurface {
                surface,
                _target: target,
                visual,
                effect,
                zoom,
                fading: None,
                cascade: None,
                light: None,
                dimming: Vec::new(),
                pivot: (HALF, HALF),
                brushes: Brushes::default(),
                width,
                height,
            })
        }
    }

    pub fn size(&self) -> (u32, u32) {
        (self.width, self.height)
    }

    /// What a drawing of the whole surface needs.
    pub(super) fn parts(&mut self) -> (&IDCompositionSurface, &mut Brushes) {
        (&self.surface, &mut self.brushes)
    }

    /// Puts a wallpaper's frame (drawn into `canvas` by [`Gpu::draw_wall_frame`]) on the
    /// whole surface.
    pub fn draw_wall(&mut self, canvas: &super::WallCanvas) -> Result<()> {
        let update = RECT {
            left: 0,
            top: 0,
            right: self.width as i32,
            bottom: self.height as i32,
        };
        let mut offset = POINT::default();
        let (w, h) = canvas.size();
        // SAFETY: BeginDraw/EndDraw bracket the one drawing call; the bitmap is of this
        // device.
        unsafe {
            let ctx: ID2D1DeviceContext = self.surface.BeginDraw(Some(&update), &mut offset).ctx("begin draw")?;
            ctx.SetDpi(Scale::BASE_DPI, Scale::BASE_DPI);
            ctx.SetTransform(&Matrix3x2::translation(offset.x as f32, offset.y as f32));
            let dest = D2D_RECT_F {
                left: 0.0,
                top: 0.0,
                right: self.width as f32,
                bottom: self.height as f32,
            };
            let src = D2D_RECT_F {
                left: 0.0,
                top: 0.0,
                right: w as f32,
                bottom: h as f32,
            };
            ctx.DrawBitmap(
                &canvas.bitmap,
                Some(&dest),
                1.0,
                D2D1_INTERPOLATION_MODE_LINEAR,
                Some(&src),
                None,
            );
            self.surface.EndDraw().ctx("end draw")?;
        }
        Ok(())
    }

    /// Puts a still picture (drawn once into `canvas`) on the whole surface over black,
    /// moved `dx`, `dy` pixels and at `light` of its brightness (a still screen saver
    /// wandering and breathing, DECISIONS D58).
    pub fn draw_wall_moved(&mut self, canvas: &super::WallCanvas, dx: f32, dy: f32, light: f32) -> Result<()> {
        let update = RECT {
            left: 0,
            top: 0,
            right: self.width as i32,
            bottom: self.height as i32,
        };
        let mut offset = POINT::default();
        let (w, h) = canvas.size();
        // SAFETY: BeginDraw/EndDraw bracket the drawing calls; the bitmap is of this device.
        unsafe {
            let ctx: ID2D1DeviceContext = self.surface.BeginDraw(Some(&update), &mut offset).ctx("begin draw")?;
            ctx.SetDpi(Scale::BASE_DPI, Scale::BASE_DPI);
            ctx.SetTransform(&Matrix3x2::translation(offset.x as f32, offset.y as f32));
            ctx.Clear(Some(&D2D1_COLOR_F {
                r: 0.0,
                g: 0.0,
                b: 0.0,
                a: 1.0,
            }));
            let dest = D2D_RECT_F {
                left: dx,
                top: dy,
                right: self.width as f32 + dx,
                bottom: self.height as f32 + dy,
            };
            let src = D2D_RECT_F {
                left: 0.0,
                top: 0.0,
                right: w as f32,
                bottom: h as f32,
            };
            ctx.DrawBitmap(
                &canvas.bitmap,
                Some(&dest),
                light.clamp(0.0, 1.0),
                D2D1_INTERPOLATION_MODE_LINEAR,
                Some(&src),
                None,
            );
            self.surface.EndDraw().ctx("end draw")?;
        }
        Ok(())
    }

    /// Resizes (physical pixels). The next render must be full. Nothing changes until
    /// [`Gpu::commit`]: the new surface is shown with what is drawn on it, never empty
    /// (found by users with videos: a resized popup or dock blinked for a frame).
    pub fn resize(&mut self, gpu: &Gpu, width: u32, height: u32) -> Result<()> {
        if (width, height) == (self.width, self.height) {
            return Ok(());
        }
        self.end_cascade()?;
        let surface = create_surface(gpu, width, height)?;
        // SAFETY: the visual is ours; the old surface is released after the swap.
        unsafe { self.visual.SetContent(&surface) }.ctx("visual content")?;
        self.surface = surface;
        self.width = width;
        self.height = height;
        self.set_pivot(self.pivot)
    }

    /// Where the content grows from and shrinks to, as shares of its size (the middle until
    /// told). Nothing changes until [`Gpu::commit`].
    pub fn set_pivot(&mut self, (x, y): (f32, f32)) -> Result<()> {
        self.pivot = (x, y);
        // SAFETY: plain property calls on our own transform.
        unsafe {
            self.zoom.SetCenterX2(self.width as f32 * x).ctx("scale centre")?;
            self.zoom.SetCenterY2(self.height as f32 * y).ctx("scale centre")
        }
    }

    /// Lets the rows of `layout`, just drawn with the same arguments, come in one after
    /// another over the panel behind them, on the compositor from the next [`Gpu::commit`]
    /// (DECISIONS D116); false when it has no rows to tell apart. A drawing meanwhile shows
    /// in the rows; the first one after they have come puts the content back together.
    pub fn cascade(
        &mut self,
        gpu: &Gpu,
        layout: &Layout,
        palette: &Palette,
        scale: Scale,
        origin: (f32, f32),
    ) -> Result<bool> {
        self.end_cascade()?;
        let Some((back, content)) = cascade::split(layout) else {
            return Ok(false);
        };
        let bands = cascade::bands(&content);
        if bands.len() < 2 {
            return Ok(false);
        }
        let all = self.whole();
        let back_surface = create_surface(gpu, self.width, self.height)?;
        let content_surface = create_surface(gpu, self.width, self.height)?;
        for (surface, part) in [(&back_surface, &back), (&content_surface, &content)] {
            draw_area(gpu, surface, &mut self.brushes, part, palette, scale, origin, all)?;
        }
        let mut rows = Vec::with_capacity(bands.len());
        for (i, (top, bottom)) in bands.iter().enumerate() {
            let clip = D2D_RECT_F {
                left: 0.0,
                top: ((top + origin.1) * scale.0).round(),
                right: self.width as f32,
                bottom: ((bottom + origin.1) * scale.0).round(),
            };
            rows.push(row(
                gpu,
                &content_surface,
                clip,
                cascade::RISE * scale.0,
                cascade::delay(i),
            )?);
        }
        let time = cascade::delay(rows.len() - 1) + cascade::ROW_SECONDS;
        self.cascade = Some(Cascade {
            back: back_surface,
            content: content_surface,
            rows,
            ends: std::time::Instant::now() + std::time::Duration::from_secs_f32(time),
        });
        let c = self.cascade.as_ref().expect("just made");
        // SAFETY: plain tree calls on our own visuals; the surfaces are kept with them.
        let shown = unsafe {
            c.rows
                .iter()
                .try_for_each(|r| self.visual.AddVisual(r, true, None))
                .and_then(|()| self.visual.SetContent(&c.back))
        };
        if let Err(e) = shown {
            self.end_cascade()?;
            return Err(e).ctx("rows");
        }
        Ok(true)
    }

    /// Shows the content whole again. Nothing changes until [`Gpu::commit`].
    fn end_cascade(&mut self) -> Result<()> {
        let Some(c) = self.cascade.take() else { return Ok(()) };
        // SAFETY: the visuals are our own; one that was never added is no child to remove.
        unsafe {
            for r in &c.rows {
                let _ = self.visual.RemoveVisual(r);
            }
            self.visual.SetContent(&self.surface).ctx("visual content")
        }
    }

    /// Lights the part at `at` (DIPs from the surface's corner, with a corner radius) and
    /// lets the light elsewhere go out; `None` only puts it out. `moves` is how the light
    /// comes: the pose it starts in and its time ([`crate::motion::Entrance::at`]). It lies
    /// over the content, in the text's colour. Nothing changes until [`Gpu::commit`].
    pub fn light(
        &mut self,
        gpu: &Gpu,
        palette: &Palette,
        scale: Scale,
        at: Option<(Rect, f32)>,
        (hidden, seconds): (Pose, f32),
    ) -> Result<()> {
        let now = std::time::Instant::now();
        self.sweep_lights(now)?;
        if let Some(mut old) = self.light.take() {
            let t = old.motion.towards(hidden, seconds * motion::LEAVE_SHARE, now);
            pose_by(gpu, &old.effect, &old.zoom, &t)?;
            self.dimming.push((old, now + t.duration()));
        }
        let Some((r, radius)) = at else { return Ok(()) };
        let (w, h) = ((r.w * scale.0).ceil(), (r.h * scale.0).ceil());
        if w < 1.0 || h < 1.0 {
            return Ok(());
        }
        let surface = create_surface(gpu, w as u32, h as u32)?;
        let layout = Layout {
            draws: vec![Draw::Panel {
                rect: Rect::new(0.0, 0.0, r.w, r.h),
                paint: Paint {
                    fill: Role::Fg,
                    border: None,
                    radius,
                },
            }],
            ..Layout::default()
        };
        let all = PixelRect {
            left: 0,
            top: 0,
            right: w as i32,
            bottom: h as i32,
        };
        draw_area(
            gpu,
            &surface,
            &mut self.brushes,
            &layout,
            palette,
            scale,
            (0.0, 0.0),
            all,
        )?;
        // SAFETY: plain creation, property and tree calls on our own composition objects;
        // the surface lives as long as the visual that shows it.
        let mut light = unsafe {
            let visual = gpu.dcomp.CreateVisual().ctx("visual")?;
            visual.SetOffsetX2((r.x * scale.0).round()).ctx("offset")?;
            visual.SetOffsetY2((r.y * scale.0).round()).ctx("offset")?;
            let effect = gpu.dcomp.CreateEffectGroup().ctx("effect group")?;
            visual.SetEffect(&effect).ctx("visual effect")?;
            let zoom = gpu.dcomp.CreateScaleTransform().ctx("scale transform")?;
            zoom.SetCenterX2(w * HALF).ctx("scale centre")?;
            zoom.SetCenterY2(h * HALF).ctx("scale centre")?;
            visual.SetTransform(&zoom).ctx("visual transform")?;
            let inner = gpu.dcomp.CreateVisual().ctx("visual")?;
            let strength = gpu.dcomp.CreateEffectGroup().ctx("effect group")?;
            strength.SetOpacity2(motion::LIGHT_OPACITY).ctx("opacity")?;
            inner.SetEffect(&strength).ctx("visual effect")?;
            inner.SetContent(&surface).ctx("visual content")?;
            visual.AddVisual(&inner, true, None).ctx("add visual")?;
            self.visual.AddVisual(&visual, true, None).ctx("add visual")?;
            Light {
                visual,
                effect,
                zoom,
                strength,
                motion: Motion::at_rest(hidden, now),
            }
        };
        let t = light.motion.springing(Pose::SHOWN, seconds, motion::LIGHT.spring, now);
        pose_by(gpu, &light.effect, &light.zoom, &t)?;
        self.light = Some(light);
        Ok(())
    }

    /// Presses the light in while its part is held `down`, or lets it spring back, over
    /// `seconds`. Nothing changes until [`Gpu::commit`].
    pub fn press_light(&mut self, gpu: &Gpu, down: bool, seconds: f32) -> Result<()> {
        let Some(l) = self.light.as_mut() else { return Ok(()) };
        let (scale, strength, spring) = if down {
            (motion::LIGHT_PRESSED, motion::LIGHT_OPACITY_PRESSED, 0.0)
        } else {
            (Pose::SHOWN.scale, motion::LIGHT_OPACITY, motion::LIGHT.spring)
        };
        let to = Pose { scale, ..Pose::SHOWN };
        let t = l.motion.springing(to, seconds, spring, std::time::Instant::now());
        // SAFETY: a plain property call on our own effect.
        unsafe { l.strength.SetOpacity2(strength) }.ctx("opacity")?;
        pose_by(gpu, &l.effect, &l.zoom, &t)
    }

    /// Drops the lights that have gone out by `now`. They are looked for when the next one
    /// comes, so nothing has to wake up for them.
    fn sweep_lights(&mut self, now: std::time::Instant) -> Result<()> {
        let (gone, left): (Vec<_>, Vec<_>) = self.dimming.drain(..).partition(|(_, ends)| *ends <= now);
        self.dimming = left;
        for (l, _) in gone {
            // SAFETY: the visual is our own child.
            unsafe { self.visual.RemoveVisual(&l.visual) }.ctx("remove visual")?;
        }
        Ok(())
    }

    fn whole(&self) -> PixelRect {
        PixelRect {
            left: 0,
            top: 0,
            right: self.width as i32,
            bottom: self.height as i32,
        }
    }

    /// Shows the surface in `pose` at once (its place in DIPs at `scale`). Nothing
    /// changes until [`Gpu::commit`].
    pub fn set_pose(&self, pose: Pose, scale: Scale) -> Result<()> {
        // SAFETY: plain property calls on our own composition objects.
        unsafe {
            self.effect.SetOpacity2(pose.opacity).ctx("opacity")?;
            self.zoom.SetScaleX2(pose.scale).ctx("scale")?;
            self.zoom.SetScaleY2(pose.scale).ctx("scale")?;
            self.visual.SetOffsetY2(pose.y * scale.0).ctx("offset")?;
        }
        Ok(())
    }

    /// Plays `t` on the compositor from the next [`Gpu::commit`] (places in DIPs at
    /// `scale`); the surface stays in the end pose afterwards. A transition of no time
    /// is [`WindowSurface::set_pose`].
    pub fn play(&self, gpu: &Gpu, t: &Transition, scale: Scale) -> Result<()> {
        if t.seconds <= 0.0 {
            return self.set_pose(t.to, scale);
        }
        pose_by(gpu, &self.effect, &self.zoom, t)?;
        let (y, px) = (t.y(), scale.0);
        let along = Cubic {
            constant: y.constant * px,
            linear: y.linear * px,
            quadratic: y.quadratic * px,
            cubic: y.cubic * px,
        };
        let offset = animation(gpu, along, t.seconds, t.to.y * px)?;
        // SAFETY: a plain property call on our own visual.
        unsafe { self.visual.SetOffsetY(&offset) }.ctx("offset")
    }

    /// Moves the content `x` physical pixels across at once (the app grid's pages, a
    /// strip wider than the window). Nothing changes until [`Gpu::commit`].
    pub fn set_offset_x(&self, x: f32) -> Result<()> {
        // SAFETY: a plain property call on our own visual.
        unsafe { self.visual.SetOffsetX2(x) }.ctx("offset")
    }

    /// Slides the content from `from` to `to` physical pixels across over `seconds`,
    /// easing out, on the compositor from the next [`Gpu::commit`]; it stays at `to`.
    pub fn slide_x(&self, gpu: &Gpu, from: f32, to: f32, seconds: f32) -> Result<()> {
        if seconds <= 0.0 {
            return self.set_offset_x(to);
        }
        let along = animation(gpu, crate::motion::ease_out(from, to, seconds), seconds, to)?;
        // SAFETY: a plain property call on our own visual.
        unsafe { self.visual.SetOffsetX(&along) }.ctx("offset")
    }

    /// Keeps the content as it is above the next drawing and fades it out over
    /// `seconds` from the next [`Gpu::commit`], so a change of look or mode blends in.
    /// The next render must be full; [`WindowSurface::settle_crossfade`] drops the old
    /// content once it has faded. A crossfade still playing is cut short.
    pub fn crossfade(&mut self, gpu: &Gpu, seconds: f32) -> Result<()> {
        self.end_crossfade()?;
        self.end_cascade()?;
        let fresh = create_surface(gpu, self.width, self.height)?;
        let fade = animation(gpu, crate::motion::ease_out(1.0, 0.0, seconds), seconds, 0.0)?;
        // SAFETY: plain creation and tree calls on our own composition objects; the old
        // surface moves to the new child visual, so it stays alive while it shows.
        unsafe {
            let old = gpu.dcomp.CreateVisual().ctx("visual")?;
            old.SetContent(&self.surface).ctx("visual content")?;
            let group = gpu.dcomp.CreateEffectGroup().ctx("effect group")?;
            group.SetOpacity(&fade).ctx("opacity")?;
            old.SetEffect(&group).ctx("visual effect")?;
            self.visual.AddVisual(&old, true, None).ctx("add visual")?;
            self.visual.SetContent(&fresh).ctx("visual content")?;
            let before = std::mem::replace(&mut self.surface, fresh);
            let ends = std::time::Instant::now() + std::time::Duration::from_secs_f32(seconds.max(0.0));
            self.fading = Some((old, before, ends));
        }
        Ok(())
    }

    /// Drops the old content now. Nothing changes until [`Gpu::commit`].
    pub fn end_crossfade(&mut self) -> Result<()> {
        if let Some((old, _, _)) = self.fading.take() {
            // SAFETY: the visual is our own child.
            unsafe { self.visual.RemoveVisual(&old) }.ctx("remove visual")?;
        }
        Ok(())
    }

    /// Drops the old content if it has faded by `now`; otherwise when it will have.
    pub fn settle_crossfade(&mut self, now: std::time::Instant) -> Result<Option<std::time::Instant>> {
        match self.fading.as_ref().map(|f| f.2) {
            Some(ends) if ends > now => Ok(Some(ends)),
            Some(_) => self.end_crossfade().map(|()| None),
            None => Ok(None),
        }
    }

    /// Draws `layout` at `origin` (DIPs). `dirty` limits the update to a pixel rectangle;
    /// `None` redraws everything. Pixels outside the rectangle keep their content.
    /// Nothing appears until [`Gpu::commit`].
    pub fn render(
        &mut self,
        gpu: &Gpu,
        layout: &Layout,
        palette: &Palette,
        scale: Scale,
        origin: (f32, f32),
        dirty: Option<PixelRect>,
    ) -> Result<()> {
        let full = self.whole();
        let r = dirty.map_or(full, |d| PixelRect {
            left: d.left.max(0),
            top: d.top.max(0),
            right: d.right.min(full.right),
            bottom: d.bottom.min(full.bottom),
        });
        if r.right <= r.left || r.bottom <= r.top {
            return Ok(());
        }
        let drawn = draw_area(gpu, &self.surface, &mut self.brushes, layout, palette, scale, origin, r)
            .and_then(|()| self.redraw_rows(gpu, layout, palette, scale, origin, r));
        if matches!(drawn, Err(RenderError::DeviceLost)) {
            // The brushes and pictures' bitmaps belong to the lost device.
            self.brushes = Brushes::default();
            gpu.images.lose_bitmaps();
        }
        drawn
    }

    /// Draws `r` in the rows too while they come in; once they have come, or when `layout`
    /// has no panel behind it any more, the content is whole again.
    fn redraw_rows(
        &mut self,
        gpu: &Gpu,
        layout: &Layout,
        palette: &Palette,
        scale: Scale,
        origin: (f32, f32),
        r: PixelRect,
    ) -> Result<()> {
        let Some(c) = &self.cascade else { return Ok(()) };
        let parts = cascade::split(layout).filter(|_| c.ends > std::time::Instant::now());
        let Some((back, content)) = parts else {
            return self.end_cascade();
        };
        for (surface, part) in [(&c.back, &back), (&c.content, &content)] {
            draw_area(gpu, surface, &mut self.brushes, part, palette, scale, origin, r)?;
        }
        Ok(())
    }
}

/// Draws `layout` at `origin` into `r`, a non-empty rectangle inside `surface`.
#[allow(clippy::too_many_arguments)] // What a drawing needs, each once.
fn draw_area(
    gpu: &Gpu,
    surface: &IDCompositionSurface,
    brushes: &mut Brushes,
    layout: &Layout,
    palette: &Palette,
    scale: Scale,
    origin: (f32, f32),
    r: PixelRect,
) -> Result<()> {
    let update = RECT {
        left: r.left,
        top: r.top,
        right: r.right,
        bottom: r.bottom,
    };
    let dpi = scale.0 * Scale::BASE_DPI;
    let mut offset = POINT::default();
    // SAFETY: BeginDraw/EndDraw bracket every drawing call; the context is used only
    // in between. The transform maps surface pixels to the update area's position.
    unsafe {
        let ctx: ID2D1DeviceContext = surface.BeginDraw(Some(&update), &mut offset).ctx("begin draw")?;
        ctx.SetDpi(dpi, dpi);
        ctx.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
        ctx.SetTextRenderingParams(gpu.text.rendering_params().as_ref());
        // Surface pixel (x, y) is drawn at (x - left + offset.x) in the context.
        let dx = (offset.x - r.left) as f32 / scale.0;
        let dy = (offset.y - r.top) as f32 / scale.0;
        ctx.SetTransform(&Matrix3x2 {
            M11: 1.0,
            M12: 0.0,
            M21: 0.0,
            M22: 1.0,
            M31: dx,
            M32: dy,
        });
        // The update area is undefined until drawn: clear exactly it.
        let clip = D2D_RECT_F {
            left: r.left as f32 / scale.0,
            top: r.top as f32 / scale.0,
            right: r.right as f32 / scale.0,
            bottom: r.bottom as f32 / scale.0,
        };
        ctx.PushAxisAlignedClip(&clip, D2D1_ANTIALIAS_MODE_ALIASED);
        ctx.Clear(Some(&D2D1_COLOR_F {
            r: 0.0,
            g: 0.0,
            b: 0.0,
            a: 0.0,
        }));
        let area = crate::geom::Rect::new(clip.left, clip.top, clip.right - clip.left, clip.bottom - clip.top);
        let frame = Frame {
            layout,
            palette,
            scale,
            origin,
            clip: Some(area),
        };
        let drawn = draw_layout(gpu, &ctx, brushes, &frame);
        ctx.PopAxisAlignedClip();
        let ended = surface.EndDraw().ctx("end draw");
        drawn?;
        ended?;
    }
    Ok(())
}

/// Moves `effect` and `zoom` through `t` (its opacity and size), or puts them at its end
/// when it takes no time.
fn pose_by(
    gpu: &Gpu,
    effect: &IDCompositionEffectGroup,
    zoom: &IDCompositionScaleTransform,
    t: &Transition,
) -> Result<()> {
    // SAFETY: plain property calls on our own composition objects.
    unsafe {
        if t.seconds <= 0.0 {
            effect.SetOpacity2(t.to.opacity).ctx("opacity")?;
            zoom.SetScaleX2(t.to.scale).ctx("scale")?;
            return zoom.SetScaleY2(t.to.scale).ctx("scale");
        }
        let opacity = animation(gpu, t.opacity(), t.seconds, t.to.opacity)?;
        let scale = animation(gpu, t.scale(), t.seconds, t.to.scale)?;
        effect.SetOpacity(&opacity).ctx("opacity")?;
        zoom.SetScaleX(&scale).ctx("scale")?;
        zoom.SetScaleY(&scale).ctx("scale")
    }
}

/// A visual showing what `clip` (pixels) has of `content`, which `delay` seconds after the
/// next commit rises `by` pixels into its place as it fades in.
fn row(
    gpu: &Gpu,
    content: &IDCompositionSurface,
    clip: D2D_RECT_F,
    by: f32,
    delay: f32,
) -> Result<IDCompositionVisual2> {
    let seconds = cascade::ROW_SECONDS;
    let rise = animation_after(gpu, delay, motion::ease_out(by, 0.0, seconds), seconds, 0.0)?;
    let fade = animation_after(gpu, delay, motion::ease_out(0.0, 1.0, seconds), seconds, 1.0)?;
    // SAFETY: plain creation, property and tree calls on our own composition objects.
    unsafe {
        // The clip is on a visual of its own, which the outer one moves with all it holds.
        let inner = gpu.dcomp.CreateVisual().ctx("visual")?;
        inner.SetContent(content).ctx("visual content")?;
        inner.SetClip2(&clip).ctx("clip")?;
        let outer = gpu.dcomp.CreateVisual().ctx("visual")?;
        let effect = gpu.dcomp.CreateEffectGroup().ctx("effect group")?;
        effect.SetOpacity(&fade).ctx("opacity")?;
        outer.SetEffect(&effect).ctx("visual effect")?;
        outer.SetOffsetY(&rise).ctx("offset")?;
        outer.AddVisual(&inner, true, None).ctx("add visual")?;
        Ok(outer)
    }
}

/// One eased segment, then `end` held from `seconds` on.
fn animation(gpu: &Gpu, c: Cubic, seconds: f32, end: f32) -> Result<IDCompositionAnimation> {
    animation_after(gpu, 0.0, c, seconds, end)
}

/// [`animation`] starting after `delay` seconds; its first value is held until then.
fn animation_after(gpu: &Gpu, delay: f32, c: Cubic, seconds: f32, end: f32) -> Result<IDCompositionAnimation> {
    // SAFETY: plain creation and setup calls on a live device's new object.
    unsafe {
        let a = gpu.dcomp.CreateAnimation().ctx("animation")?;
        if delay > 0.0 {
            a.AddCubic(0.0, c.constant, 0.0, 0.0, 0.0).ctx("animation wait")?;
        }
        a.AddCubic(f64::from(delay), c.constant, c.linear, c.quadratic, c.cubic)
            .ctx("animation segment")?;
        a.End(f64::from(delay + seconds), end).ctx("animation end")?;
        Ok(a)
    }
}

impl WindowSurface {
    /// Draws a whole frame of an animated scene over black (DECISIONS D36): `draw` gets a
    /// canvas in the surface's pixels. Nothing appears until [`Gpu::commit`].
    pub fn draw_scene(
        &mut self,
        gpu: &Gpu,
        cache: &mut super::scene::SceneCache,
        draw: impl FnOnce(&mut dyn kabuk_scenes::Canvas),
    ) -> Result<()> {
        let update = RECT {
            left: 0,
            top: 0,
            right: self.width as i32,
            bottom: self.height as i32,
        };
        let mut offset = POINT::default();
        // SAFETY: BeginDraw/EndDraw bracket every drawing call; the context is used only in
        // between, at 96 DPI so its units are the surface's pixels.
        unsafe {
            let ctx: ID2D1DeviceContext = self.surface.BeginDraw(Some(&update), &mut offset).ctx("begin draw")?;
            ctx.SetDpi(Scale::BASE_DPI, Scale::BASE_DPI);
            ctx.SetTransform(&Matrix3x2::translation(offset.x as f32, offset.y as f32));
            ctx.Clear(Some(&D2D1_COLOR_F {
                r: 0.0,
                g: 0.0,
                b: 0.0,
                a: 1.0,
            }));
            let drawn = super::scene::SceneCanvas::new(gpu, &ctx, cache).map(|mut c| draw(&mut c));
            let ended = self.surface.EndDraw().ctx("end draw");
            drawn?;
            ended?;
        }
        Ok(())
    }
}

impl Gpu {
    /// Shows what was drawn since the last commit, on every surface at once.
    pub fn commit(&self) -> Result<()> {
        // SAFETY: plain call on a live device.
        unsafe { self.dcomp.Commit() }.ctx("commit")
    }
}
