//! Dedos y lápiz: decide si un toque pinta, mueve la vista o deshace.

use crate::engine::Engine;

/// Duración máxima de un toque de dos dedos para que cuente como deshacer.
const TAP_MS: f64 = 350.0;
/// Un segundo dedo antes de este tiempo descarta el trazo del primero.
const GESTURE_MS: f64 = 300.0;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Phase {
    Down,
    Move,
    Up,
    Cancel,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tool {
    Finger,
    Pen,
}

#[derive(Clone, Copy, Debug)]
pub struct Touch {
    pub phase: Phase,
    pub id: i32,
    pub tool: Tool,
    pub x: f32,
    pub y: f32,
    pub pressure: f32,
    pub ms: f64,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Action {
    None,
    /// Terminó un trazo.
    Painted,
    Undone,
}

#[derive(Clone, Copy)]
struct Finger {
    id: i32,
    start: (f32, f32),
    at: (f32, f32),
}

#[derive(Clone, Copy)]
struct Drawing {
    id: i32,
    tool: Tool,
    since: f64,
}

pub struct Input {
    /// Cuánto puede temblar un dedo sin que se considere movimiento.
    pub slop: f32,
    fingers: Vec<Finger>,
    drawing: Option<Drawing>,
    /// Hubo más de un dedo: nada pinta hasta levantarlos todos.
    gesture: bool,
    moved: bool,
    /// El gesto todavía puede ser un toque de dos dedos.
    tap: bool,
    most: usize,
    began: f64,
}

impl Default for Input {
    fn default() -> Input {
        Input {
            slop: 24.0,
            fingers: Vec::new(),
            drawing: None,
            gesture: false,
            moved: false,
            tap: false,
            most: 0,
            began: 0.0,
        }
    }
}

impl Engine {
    pub fn set_touch_slop(&mut self, pixels: f32) {
        self.input.slop = pixels.clamp(4.0, 80.0);
    }

    /// Olvida los dedos apoyados, por ejemplo al salir del lienzo.
    pub fn reset_touches(&mut self) {
        self.pointer_up();
        self.input = Input {
            slop: self.input.slop,
            ..Input::default()
        };
    }

    pub fn is_touching(&self) -> bool {
        !self.input.fingers.is_empty()
    }

    pub fn touch(&mut self, t: Touch) -> Action {
        match t.phase {
            Phase::Down => self.touch_down(t),
            Phase::Move => {
                self.touch_move(t);
                Action::None
            }
            Phase::Up | Phase::Cancel => self.touch_end(t),
        }
    }

    fn touch_down(&mut self, t: Touch) -> Action {
        let mut action = Action::None;
        if let Some(d) = self.input.drawing {
            if d.tool == Tool::Pen {
                return action; // rechazo de palma
            }
        }
        if t.tool == Tool::Pen {
            // El lápiz manda: se descarta lo que estuvieran haciendo los dedos.
            if self.input.drawing.is_some() {
                self.pointer_cancel();
            }
            self.reset_input();
        }
        self.input.fingers.retain(|f| f.id != t.id);
        self.input.fingers.push(Finger {
            id: t.id,
            start: (t.x, t.y),
            at: (t.x, t.y),
        });
        let count = self.input.fingers.len();
        self.input.most = self.input.most.max(count);
        if count == 1 {
            self.input.began = t.ms;
            self.input.drawing = Some(Drawing {
                id: t.id,
                tool: t.tool,
                since: t.ms,
            });
            self.pointer_down(t.x, t.y, t.pressure);
            return action;
        }
        if !self.input.gesture {
            self.input.gesture = true;
            self.input.tap = true;
            if let Some(d) = self.input.drawing.take() {
                if t.ms - d.since < GESTURE_MS {
                    // Si el primer dedo ya iba lejos, no era un toque.
                    self.input.tap = !self.input.moved;
                    self.pointer_cancel();
                } else {
                    self.input.tap = false;
                    self.pointer_up();
                    action = Action::Painted;
                }
            }
            self.input.moved = false;
        }
        if count > 2 {
            self.input.tap = false;
        }
        action
    }

    fn touch_move(&mut self, t: Touch) {
        let Some(i) = self.input.fingers.iter().position(|f| f.id == t.id) else {
            return;
        };
        let before = self.first_two();
        let finger = &mut self.input.fingers[i];
        finger.at = (t.x, t.y);
        let far = (t.x - finger.start.0).hypot(t.y - finger.start.1) > self.input.slop;
        self.input.moved |= far;
        if self.input.gesture {
            if self.input.moved {
                self.input.tap = false;
                // Hasta superar el margen la vista no se mueve.
                if let (Some(from), Some(to)) = (before, self.first_two()) {
                    self.pinch(from, to);
                }
            }
        } else if self.input.drawing.is_some_and(|d| d.id == t.id) {
            self.pointer_move(t.x, t.y, t.pressure);
        }
    }

    fn touch_end(&mut self, t: Touch) -> Action {
        let Some(i) = self.input.fingers.iter().position(|f| f.id == t.id) else {
            return Action::None;
        };
        self.input.fingers.remove(i);
        let mut action = Action::None;
        if t.phase == Phase::Cancel {
            self.input.tap = false;
        }
        if self.input.drawing.is_some_and(|d| d.id == t.id) {
            self.input.drawing = None;
            if t.phase == Phase::Cancel {
                self.pointer_cancel();
            } else {
                self.pointer_up();
                action = Action::Painted;
            }
        }
        if self.input.fingers.is_empty() {
            let tapped = self.input.tap && self.input.most == 2 && t.ms - self.input.began <= TAP_MS;
            if tapped && self.can_undo() {
                self.undo();
                action = Action::Undone;
            }
            self.reset_input();
        }
        action
    }

    fn reset_input(&mut self) {
        self.input = Input {
            slop: self.input.slop,
            ..Input::default()
        };
    }

    fn first_two(&self) -> Option<[(f32, f32); 2]> {
        match self.input.fingers.as_slice() {
            [a, b, ..] => Some([a.at, b.at]),
            _ => None,
        }
    }
}
