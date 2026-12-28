//! The pilot's hands on the simulator in a native program: the keys, the
//! pointer, the mouse, the pads and a finger, and the menus they work.
//! The scene program has none (`--cfg=stage`, app/src/stage/README.md).

use super::Sim;
use crate::platform;

impl Sim {
    /// A key pressed, by its `KeyboardEvent.code` and `.key`: as the
    /// page takes it, including the shared pause UI.
    pub fn key_down(&mut self, code: &str, key: &str, repeat: bool) {
        if let Some(tape) = self.tape() {
            tape.encoder().key_down(code, key, repeat);
        }
        let app = &mut *self.app.borrow_mut();
        // The first Escape lets go of the mouse (`mouse_flies`).
        if crate::mouse::key(app, code, platform::now()).is_some() { return; }
        if crate::pause::key(app, code, key, repeat) { return; }
        if crate::during_setup(app, code) {
            return;
        }
        if crate::pause::actions_key(app, code, repeat) { return; }
        if !repeat {
            if let Some(command) = input::key_command_at(crate::air_combat::commanded(app), code, key) {
                crate::obey(app, command);
            }
        }
        app.keys.insert(code.to_string());
    }

    pub fn pointer(&mut self, x: f32, y: f32) -> bool {
        if let Some(tape) = self.tape() {
            tape.encoder().pointer(x, y);
        }
        let app = &mut *self.app.borrow_mut();
        crate::tutorial::point(app, x, y) || crate::pause::pointer(app, x, y)
    }

    /// The pointer moved with a menu open: over its map, or dragging it.
    pub fn pointer_moved(&mut self, x: f32, y: f32) {
        if self.app.borrow().pause.is_none() {
            return;
        }
        if let Some(tape) = self.tape() {
            tape.encoder().pointer_moved(x, y);
        }
        crate::roam::moved(&mut self.app.borrow_mut(), crate::roam::MOUSE, x, y);
    }

    /// The pointer's button let go.
    pub fn pointer_up(&mut self) {
        if let Some(tape) = self.tape() {
            tape.encoder().pointer_up();
        }
        crate::roam::up(&mut self.app.borrow_mut(), crate::roam::MOUSE);
    }

    /// A finger on the window's own screen: on the menu's map, or where it
    /// comes down a click.
    pub fn finger(&mut self, id: u32, phase: record::Phase, x: f32, y: f32) {
        if let Some(tape) = self.tape() {
            tape.encoder().finger(id, phase, x, y);
        }
        let (app, id) = (&mut *self.app.borrow_mut(), (id & 0xffff) as i32);
        match phase {
            record::Phase::Down => {
                let _ = crate::roam::down(app, id, x, y) || crate::tutorial::point(app, x, y) || crate::pause::pointer(app, x, y);
            }
            record::Phase::Move => drop(crate::roam::moved(app, id, x, y)),
            record::Phase::Up => drop(crate::roam::up(app, id)),
            record::Phase::Lost => drop(crate::roam::lost(app, id)),
        }
    }

    /// A pinch on a trackpad: how much larger, as a share.
    pub fn pinch(&mut self, larger: f64) {
        if let Some(tape) = self.tape() {
            tape.encoder().pinch(larger);
        }
        crate::roam::wheel(&mut self.app.borrow_mut(), -100.0 * larger, 0, true);
    }

    /// The mouse as a yoke (`app/src/mouse.rs`), as in the page: a click
    /// on the picture with no menu open should grab the pointer, and the
    /// grab is then `mouse_captured`. The window lets go of the pointer
    /// when `mouse_flies` turns false: Escape, or a menu opening.
    pub fn mouse_may_capture(&self) -> bool {
        self.app.borrow().pause.is_none()
    }

    pub fn mouse_captured(&mut self) {
        if let Some(tape) = self.tape() {
            tape.encoder().mouse_captured();
        }
        crate::mouse::captured(&mut self.app.borrow_mut(), platform::now());
    }

    pub fn mouse_flies(&self) -> bool {
        self.app.borrow().mouse.state.captured
    }

    /// The grab is gone: the window lost focus, or let go.
    pub fn mouse_lost(&mut self) {
        if let Some(tape) = self.tape() {
            tape.encoder().mouse_lost();
        }
        crate::mouse::lost(&mut self.app.borrow_mut(), platform::now());
    }

    /// Raw movement, the device's counts, right and down positive.
    pub fn mouse_moved(&mut self, dx: f64, dy: f64) {
        if let Some(tape) = self.tape() {
            tape.encoder().mouse_moved(dx, dy);
        }
        let app = &mut *self.app.borrow_mut();
        let shift = crate::mouse::looks(app);
        crate::mouse::moved(app, dx, dy, shift, platform::now());
    }

    /// A button by `MouseEvent.button`'s numbers: 0 left, 2 right.
    pub fn mouse_button(&mut self, button: i16, down: bool) {
        if let Some(tape) = self.tape() {
            tape.encoder().mouse_button(button, down);
        }
        crate::mouse::button(&mut self.app.borrow_mut(), button, down, platform::now());
    }

    /// The wheel, as `WheelEvent.deltaY` (down the page positive) and its
    /// `deltaMode`: 0 pixels, 1 lines.
    pub fn mouse_wheel(&mut self, delta: f64, mode: u32) {
        if let Some(tape) = self.tape() {
            tape.encoder().mouse_wheel(delta, mode);
        }
        let app = &mut *self.app.borrow_mut();
        if crate::roam::wheel(app, delta, mode, false) {
            return;
        }
        let shift = crate::mouse::looks(app);
        crate::mouse::wheel(app, delta, mode, shift, platform::now());
    }

    pub fn key_up(&mut self, code: &str) {
        if let Some(tape) = self.tape() {
            tape.encoder().key_up(code);
        }
        self.app.borrow_mut().keys.remove(code);
    }

    /// The window lost the keyboard: no key is held.
    pub fn keys_lost(&mut self) {
        if let Some(tape) = self.tape() {
            tape.encoder().keys_lost();
        }
        self.app.borrow_mut().keys.clear();
    }

    /// The gamepads as they are now, in the browser's standard layout.
    pub fn set_pads(&mut self, pads: Vec<input::Pad>) {
        self.record_pads(&pads);
        *self.window.pads.borrow_mut() = pads;
    }

    /// The touch controls laid out as a page `css` pixels in size has
    /// them, so the menus make room for them; `None` hides them. The
    /// window's pixels over `css` are the page's device pixel ratio.
    pub fn show_touch(&mut self, css: Option<(f64, f64)>) {
        self.app.borrow_mut().touch.viewport = css;
    }

    /// Where the tutorial's prompt or card is, window pixels, if one shows.
    pub fn tutorial_tapped(&self) -> Option<[f32; 4]> {
        crate::tutorial::tapped(&self.app.borrow())
    }

    /// The lower edge of the panel of the lesson that runs, and where the
    /// radar is drawn as [left, top, width, height], window pixels.
    pub fn lesson_and_radar(&self) -> Option<(f32, [f32; 4])> {
        let app = self.app.borrow();
        let mut frame = render::ui::Frame::new(app.renderer.size(), false);
        frame.text_size = crate::pause::text_size(&app);
        Some((crate::lesson::panel(&app, &mut frame, &app.lesson.running()?), crate::air_combat::radar_place(&app)?))
    }

    /// In Air Combat, where the lines of a warning that says `words` go, the
    /// score with HEALTH, and the radar: [left, top, width, height], window
    /// pixels.
    pub fn warning_places(&self, words: &str) -> Option<(Vec<[f32; 4]>, [f32; 4], [f32; 4])> {
        let app = self.app.borrow();
        let mut frame = render::ui::Frame::new(app.renderer.size(), false);
        frame.text_size = crate::pause::text_size(&app);
        crate::air_combat::warning_places(&app, &frame, words)
    }

    /// A finger down at (`x`, `y`), window pixels, where the touch
    /// controls' page would pass it on: to the pause menu (a tap where
    /// it lifts, or a drag), or a row of the Aircraft Actions list,
    /// tapped. Whether either took it.
    pub fn touch_down(&mut self, id: i32, x: f32, y: f32) -> bool {
        let app = &mut *self.app.borrow_mut();
        crate::pause::touch_down(app, id, x, y) || crate::pause::actions_tap(app, x, y)
    }

    /// The finger moved: a drag of the menu's rows.
    pub fn touch_move(&mut self, id: i32, x: f32, y: f32) -> bool {
        crate::pause::touch_move(&mut self.app.borrow_mut(), id, x, y)
    }

    /// The finger lifted: a tap on the menu where it went down, if it
    /// did not drag.
    pub fn touch_up(&mut self, id: i32) -> bool {
        crate::pause::touch_up(&mut self.app.borrow_mut(), id)
    }

    /// Where the menu's rows, the instruments' strip and the list are
    /// drawn with the touch controls, and what the strip shows, CSS
    /// pixels: the page's `data-touch` `drawn`.
    pub fn touch_drawn(&self) -> serde_json::Value {
        let app = self.app.borrow();
        let css = app.touch.viewport.map_or(0.0, |(w, _)| w);
        crate::pause::drawn(&app, css)
    }

    /// The readouts along the foot of the window, renderer pixels: the
    /// name, the place as [left, top, width, height], and how wide the
    /// value or its label is drawn.
    pub fn readouts(&self) -> Vec<(&'static str, [f32; 4], f32)> {
        crate::pause::readouts(&self.app.borrow())
    }

    /// The map alone as the pause menu draws it, with its rectangle,
    /// pixels: none where the menu draws no map.
    pub fn map_frame(&self) -> Option<([f32; 4], render::ui::Frame)> {
        let app = self.app.borrow();
        let p = app.pause.as_ref()?;
        let rect = crate::pause::map_place(&app, p)?;
        let mut frame = render::ui::Frame::new(app.renderer.size(), true);
        crate::map::draw(&app, &mut frame, rect, crate::pause::text_size(&app));
        Some((rect, frame))
    }

    /// The menus, the map, the instrument line and the Aircraft Actions
    /// list as the frame draws them over the picture:
    /// for a test to read or to make a picture of.
    pub fn menu_frame(&self) -> render::ui::Frame {
        let app = self.app.borrow();
        let mut frame = render::ui::Frame::new(app.renderer.size(), app.pause.is_some());
        frame.text_size = crate::pause::text_size(&app);
        crate::pause::draw(&app, &mut frame);
        crate::ending::draw(&app, &mut frame);
        crate::pause::draw_actions(&app, &mut frame);
        frame
    }

    /// The corners of what lies over the last picture drawn, the cockpit's
    /// panel among it: for a test to make a picture of.
    pub fn over_picture(&self) -> Vec<([f32; 3], [f32; 4], [f32; 4])> {
        // A panel's corners have their depth yet to be divided by.
        let seen = |([x, y, w], color, stroke): ([f32; 3], _, _)| ([x / w, y / w, 1.0], color, stroke);
        self.app.borrow().renderer.ui().map(|ui| ui.corners().into_iter().map(seen).collect()).unwrap_or_default()
    }

    /// Sets its range, nautical miles.
    pub fn map_range(&mut self, range: f64) {
        self.app.borrow_mut().flight.map_range = session::actions::MAP_RANGES.iter().position(|&r| r == range).expect("a range of the map") as u8;
    }

    /// What the cockpit's map shows: `cockpit_map::shown`.
    pub fn cockpit_map(&self) -> serde_json::Value {
        crate::cockpit_map::shown(&self.app.borrow())
    }

    /// Where the pause menu draws its map, renderer pixels, and what it
    /// shows: `map::shown`.
    pub fn map(&self) -> serde_json::Value {
        crate::map::shown(&self.app.borrow())
    }

    /// What the player has on it: `roam::shown`.
    pub fn roam(&self) -> serde_json::Value {
        crate::roam::shown(&self.app.borrow())
    }
}
