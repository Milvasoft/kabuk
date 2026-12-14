//! Kabuk's bars and dock seen by a drag (DECISIONS D86): a drop target that tells its
//! window where a drag is over it, so the bar can bring forward the window of the app a
//! dragged file is held over, as Windows' taskbar does. It takes nothing, but for the
//! files dropped where its [`Drops`] says (the drawer, D112).

use std::cell::Cell;
use std::path::PathBuf;

use windows::core::{implement, Ref};
use windows::Win32::Foundation::{POINT, POINTL};
use windows::Win32::System::Com::{CoCreateInstance, IDataObject, CLSCTX_INPROC_SERVER};
use windows::Win32::System::Ole::{
    IDropTarget, IDropTarget_Impl, OleInitialize, RegisterDragDrop, RevokeDragDrop, DROPEFFECT, DROPEFFECT_COPY,
    DROPEFFECT_LINK, DROPEFFECT_NONE,
};
use windows::Win32::System::SystemServices::MODIFIERKEYS_FLAGS;
use windows::Win32::UI::Shell::{CLSID_DragDropHelper, IDropTargetHelper};

use crate::msgloop::{post_message, Msg};
use crate::window::Hwnd;

/// `wparam` of the message: a drag is over the window at the point in `lparam`.
pub const OVER: usize = 1;
/// `wparam` of the message: as [`OVER`], and a drop there would be taken.
pub const TAKEN: usize = 2;
/// `wparam` of the message: the drag left the window, or was dropped on it.
pub const LEFT: usize = 0;

/// A screen point in an `lparam`: x in the low 16 bits, y in the next 16, both signed.
pub fn pack(x: i32, y: i32) -> isize {
    let lo = x as i16 as u16 as u32;
    let hi = y as i16 as u16 as u32;
    ((hi << 16) | lo) as i32 as isize
}

/// The screen point [`pack`] put in `lparam`.
pub fn unpack(lparam: isize) -> (i32, i32) {
    let v = lparam as u32;
    (i32::from(v as u16 as i16), i32::from((v >> 16) as u16 as i16))
}

/// Where a window takes dropped files, and what becomes of them.
pub trait Drops {
    /// Whether files are taken at this screen point.
    fn takes(&self, x: i32, y: i32) -> bool;
    /// The folder for files that have no place of their own ([`crate::dragfiles::take`]).
    fn folder(&self) -> PathBuf;
    fn dropped(&self, files: Vec<PathBuf>);
}

#[implement(IDropTarget)]
struct Target {
    window: Hwnd,
    message: u32,
    drops: Option<Box<dyn Drops>>,
    /// The drag over the window brings files.
    files: Cell<bool>,
    /// Draws the picture a drag brings (Explorer's of the files) over the window: Windows
    /// shows it only over windows that ask.
    picture: Option<IDropTargetHelper>,
}

impl Target {
    fn tell(&self, over: Option<(&POINTL, bool)>) {
        let (wparam, lparam) = match over {
            Some((p, taken)) => (if taken { TAKEN } else { OVER }, pack(p.x, p.y)),
            None => (LEFT, 0),
        };
        let _ = post_message(
            self.window,
            Msg {
                id: self.message,
                wparam,
                lparam,
            },
        );
    }
}

impl Target {
    /// Answers the drag at `pt`: files are taken where `drops` says, else the drag shows
    /// the "no" cursor. Never as a move: the files stay where they are. Whether they are
    /// taken.
    fn answer(&self, pt: &POINTL, effect: *mut DROPEFFECT) -> bool {
        if effect.is_null() {
            return false;
        }
        let takes = self.files.get() && self.drops.as_ref().is_some_and(|d| d.takes(pt.x, pt.y));
        // SAFETY: OLE passes a valid in/out pointer for the effect when it is not null.
        unsafe {
            let allowed = *effect;
            *effect = [DROPEFFECT_LINK, DROPEFFECT_COPY]
                .into_iter()
                .find(|e| takes && allowed.0 & e.0 != 0)
                .unwrap_or(DROPEFFECT_NONE);
            *effect != DROPEFFECT_NONE
        }
    }
}

fn point(p: &POINTL) -> POINT {
    POINT { x: p.x, y: p.y }
}

/// The effect answered through OLE's pointer.
fn effect_of(effect: *const DROPEFFECT) -> DROPEFFECT {
    if effect.is_null() {
        return DROPEFFECT_NONE;
    }
    // SAFETY: not null, OLE's valid pointer.
    unsafe { *effect }
}

impl IDropTarget_Impl for Target_Impl {
    fn DragEnter(
        &self,
        data: Ref<IDataObject>,
        _keys: MODIFIERKEYS_FLAGS,
        pt: &POINTL,
        effect: *mut DROPEFFECT,
    ) -> windows::core::Result<()> {
        self.files
            .set(self.drops.is_some() && data.as_ref().is_some_and(crate::dragfiles::brings_files));
        let taken = self.answer(pt, effect);
        self.tell(Some((pt, taken)));
        if let (Some(p), Some(data)) = (&self.picture, data.as_ref()) {
            // SAFETY: our own window, the drag's data and a valid point.
            let _ = unsafe { p.DragEnter(self.window.raw(), data, &point(pt), effect_of(effect)) };
        }
        Ok(())
    }

    fn DragOver(&self, _keys: MODIFIERKEYS_FLAGS, pt: &POINTL, effect: *mut DROPEFFECT) -> windows::core::Result<()> {
        let taken = self.answer(pt, effect);
        self.tell(Some((pt, taken)));
        if let Some(p) = &self.picture {
            // SAFETY: a valid point.
            let _ = unsafe { p.DragOver(&point(pt), effect_of(effect)) };
        }
        Ok(())
    }

    fn DragLeave(&self) -> windows::core::Result<()> {
        self.tell(None);
        if let Some(p) = &self.picture {
            // SAFETY: ends what DragEnter began.
            let _ = unsafe { p.DragLeave() };
        }
        Ok(())
    }

    fn Drop(
        &self,
        data: Ref<IDataObject>,
        _keys: MODIFIERKEYS_FLAGS,
        pt: &POINTL,
        effect: *mut DROPEFFECT,
    ) -> windows::core::Result<()> {
        let taken = self.answer(pt, effect);
        self.tell(None);
        if let (Some(p), Some(data)) = (&self.picture, data.as_ref()) {
            // SAFETY: the drag's data and a valid point.
            let _ = unsafe { p.Drop(data, &point(pt), effect_of(effect)) };
        }
        if let (true, Some(drops), Some(data)) = (taken, &self.drops, data.as_ref()) {
            match crate::dragfiles::take(data, &drops.folder(), &std::env::temp_dir()) {
                Ok(files) => drops.dropped(files),
                Err(e) => {
                    tracing::warn!(error = %e, "dropped files not taken");
                    // SAFETY: not null: `answer` took the files through it.
                    unsafe { *effect = DROPEFFECT_NONE };
                }
            }
        }
        Ok(())
    }
}

/// `window`'s drop target while it lives: `message` comes to the window with [`OVER`] or
/// [`TAKEN`] and the point, or [`LEFT`]; files are taken where `drops` says, if given. Made on the window's own thread.
pub struct DragWatch {
    window: Hwnd,
}

impl DragWatch {
    pub fn register(window: Hwnd, message: u32, drops: Option<Box<dyn Drops>>) -> std::io::Result<DragWatch> {
        // SAFETY: OLE on this thread (once per thread; again it only counts up), which
        // owns the window, as drag and drop needs.
        unsafe { OleInitialize(None) }.map_err(crate::sync::io_error)?;
        let target: IDropTarget = Target {
            window,
            message,
            drops,
            files: Cell::new(false),
            // SAFETY: a plain COM object of the shell's, on this thread.
            picture: unsafe { CoCreateInstance(&CLSID_DragDropHelper, None, CLSCTX_INPROC_SERVER) }.ok(),
        }
        .into();
        // SAFETY: a window of this thread and a drop target that lives in OLE's hold.
        unsafe { RegisterDragDrop(window.raw(), &target) }.map_err(crate::sync::io_error)?;
        Ok(DragWatch { window })
    }
}

impl Drop for DragWatch {
    fn drop(&mut self) {
        // SAFETY: the registration made in `register` for the same window.
        let _ = unsafe { RevokeDragDrop(self.window.raw()) };
    }
}

#[cfg(test)]
mod tests {
    //! Edge cases: points with negative coordinates (a monitor left of the main one) come
    //! back as they went; the target refuses every drop and tells its window where the
    //! drag is, then that it left; files are taken only where they are said to be, never
    //! as a move, and a drag allowing only a move is refused.
    use super::*;
    use std::cell::RefCell;
    use std::rc::Rc;

    #[test]
    fn a_point_comes_back_as_it_went() {
        for (x, y) in [(0, 0), (1920, 1080), (-2560, 40), (-1, -1), (3839, 2159)] {
            assert_eq!(unpack(pack(x, y)), (x, y));
        }
    }

    #[test]
    fn a_drag_over_the_window_is_told_and_nothing_is_dropped() {
        const MSG: u32 = crate::msgloop::msg::APP + 900;
        let seen = Rc::new(RefCell::new(Vec::new()));
        let s = seen.clone();
        let w = crate::msgloop::MessageWindow::new("Kabuk.Test.Drag", "", move |m| {
            (m.id == MSG).then(|| {
                s.borrow_mut().push((m.wparam, unpack(m.lparam)));
                0
            })
        })
        .unwrap();
        let target: IDropTarget = Target {
            window: w.hwnd(),
            message: MSG,
            drops: None,
            files: Cell::new(false),
            picture: None,
        }
        .into();
        let mut effect = DROPEFFECT(7);
        let pt = POINTL { x: -300, y: 12 };
        // SAFETY: calls on our own object with valid arguments, as OLE would make them.
        unsafe {
            target.DragEnter(None, MODIFIERKEYS_FLAGS(0), pt, &mut effect).unwrap();
            assert_eq!(effect, DROPEFFECT_NONE);
            effect = DROPEFFECT(7);
            target
                .DragOver(MODIFIERKEYS_FLAGS(0), POINTL { x: 40, y: 50 }, &mut effect)
                .unwrap();
            assert_eq!(effect, DROPEFFECT_NONE);
            target.DragLeave().unwrap();
        }
        // The posted messages, delivered.
        // SAFETY: the standard way to take this thread's waiting messages.
        unsafe {
            use windows::Win32::UI::WindowsAndMessaging::{DispatchMessageW, PeekMessageW, MSG as WinMsg, PM_REMOVE};
            let mut m = WinMsg::default();
            while PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() {
                DispatchMessageW(&m);
            }
        }
        assert_eq!(
            *seen.borrow(),
            vec![(OVER, (-300, 12)), (OVER, (40, 50)), (LEFT, (0, 0))]
        );
    }

    /// Takes files right of x 100.
    struct Right(Rc<RefCell<Vec<PathBuf>>>);

    impl Drops for Right {
        fn takes(&self, x: i32, _y: i32) -> bool {
            x >= 100
        }
        fn folder(&self) -> PathBuf {
            std::env::temp_dir().join("kabuk-drops-not-used")
        }
        fn dropped(&self, files: Vec<PathBuf>) {
            self.0.borrow_mut().extend(files);
        }
    }

    #[test]
    fn files_are_taken_where_the_drawer_is_and_stay_where_they_are() {
        use windows::Win32::System::Ole::DROPEFFECT_MOVE;
        // SAFETY: OLE on the test's own thread.
        let _ = unsafe { OleInitialize(None) };
        let taken = Rc::new(RefCell::new(Vec::new()));
        let w = crate::msgloop::MessageWindow::new("Kabuk.Test.Drops", "", |_| None).unwrap();
        let target: IDropTarget = Target {
            window: w.hwnd(),
            message: crate::msgloop::msg::APP + 907,
            drops: Some(Box::new(Right(taken.clone()))),
            files: Cell::new(false),
            picture: None,
        }
        .into();
        // A file that is always there and not in the temp folder.
        let file = std::env::current_exe().unwrap();
        let data = crate::dragfiles::data_of(std::slice::from_ref(&file)).unwrap();
        let all = DROPEFFECT(DROPEFFECT_COPY.0 | DROPEFFECT_MOVE.0 | DROPEFFECT_LINK.0);
        let at = |x| POINTL { x, y: 0 };
        let keys = MODIFIERKEYS_FLAGS(0);
        let mut effect = all;
        // SAFETY: calls on our own object with valid arguments, as OLE would make them.
        unsafe {
            target.DragEnter(&data, keys, at(0), &mut effect).unwrap();
            assert_eq!(effect, DROPEFFECT_NONE, "beside the drawer");
            effect = all;
            target.DragOver(keys, at(150), &mut effect).unwrap();
            assert_eq!(effect, DROPEFFECT_LINK);
            effect = DROPEFFECT_COPY;
            target.DragOver(keys, at(150), &mut effect).unwrap();
            assert_eq!(effect, DROPEFFECT_COPY);
            effect = DROPEFFECT_MOVE;
            target.DragOver(keys, at(150), &mut effect).unwrap();
            assert_eq!(effect, DROPEFFECT_NONE, "never a move");
            effect = all;
            target.Drop(&data, keys, at(0), &mut effect).unwrap();
            assert!(taken.borrow().is_empty(), "dropped beside it");
            effect = all;
            target.Drop(&data, keys, at(150), &mut effect).unwrap();
        }
        assert_eq!(taken.borrow().len(), 1);
        assert!(file.exists() && taken.borrow()[0].exists());
    }
}
