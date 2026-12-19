//! The egui pointer of the touches. egui-winit gives the pointer to the
//! first touch on the screen. A palm that rests on the screen before the pen
//! comes down then holds the pointer, and a tap of the pen on a button does
//! not click. Here the pen takes the pointer from a finger or a palm.

use eframe::egui::{Event, Modifiers, PointerButton, Pos2, TouchPhase};

/// The touch that holds the pointer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Owner {
    id: u64,
    pen: bool,
}

#[derive(Default)]
pub struct TouchPointer {
    owner: Option<Owner>,
}

impl TouchPointer {
    /// Replaces the pointer events that egui-winit makes from the touches.
    /// `is_pen` tells if a touch id is a pen. Returns true if the pen took
    /// the pointer from another touch.
    pub fn rewrite(
        &mut self,
        events: &mut Vec<Event>,
        modifiers: Modifiers,
        is_pen: impl Fn(u64) -> bool,
    ) -> bool {
        let mut took = false;
        let mut out = Vec::with_capacity(events.len());
        let mut input = std::mem::take(events).into_iter().peekable();
        while let Some(event) = input.next() {
            let Event::Touch { id, phase, pos, .. } = event else {
                out.push(event);
                continue;
            };
            out.push(event);
            for made in made_by_egui_winit(phase) {
                input.next_if(made);
            }
            took |= self.touch(&mut out, id.0, phase, pos, modifiers, &is_pen);
        }
        *events = out;
        took
    }

    fn touch(
        &mut self,
        out: &mut Vec<Event>,
        id: u64,
        phase: TouchPhase,
        pos: Pos2,
        modifiers: Modifiers,
        is_pen: impl Fn(u64) -> bool,
    ) -> bool {
        let button = |pressed| Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers,
        };
        let held = self.owner.is_some_and(|o| o.id == id);
        match phase {
            TouchPhase::Start => {
                let pen = is_pen(id);
                let take = self.owner.is_some_and(|o| pen && !o.pen);
                if self.owner.is_some() && !take {
                    return false;
                }
                self.owner = Some(Owner { id, pen });
                out.push(Event::PointerMoved(pos));
                // The release is far from the press of the other touch, so
                // it is not a click.
                if take {
                    out.push(button(false));
                }
                out.push(button(true));
                take
            }
            TouchPhase::Move if held => {
                out.push(Event::PointerMoved(pos));
                false
            }
            TouchPhase::End if held => {
                self.owner = None;
                out.push(button(false));
                out.push(Event::PointerGone);
                false
            }
            TouchPhase::Cancel if held => {
                self.owner = None;
                out.push(Event::PointerGone);
                false
            }
            _ => false,
        }
    }
}

/// The pointer events that egui-winit can put after a touch event of
/// `phase`, in order, when the touch holds its pointer.
fn made_by_egui_winit(phase: TouchPhase) -> &'static [fn(&Event) -> bool] {
    fn moved(e: &Event) -> bool {
        matches!(e, Event::PointerMoved(_))
    }
    fn pressed(e: &Event) -> bool {
        matches!(e, Event::PointerButton { pressed: true, .. })
    }
    fn released(e: &Event) -> bool {
        matches!(e, Event::PointerButton { pressed: false, .. })
    }
    fn gone(e: &Event) -> bool {
        matches!(e, Event::PointerGone)
    }
    match phase {
        TouchPhase::Start => &[moved, pressed],
        TouchPhase::Move => &[moved],
        TouchPhase::End => &[released, gone],
        TouchPhase::Cancel => &[gone],
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::{TouchDeviceId, TouchId, pos2};

    const PALM: u64 = 2;
    const PEN: u64 = 1;

    fn touch(id: u64, phase: TouchPhase, pos: Pos2) -> Event {
        Event::Touch {
            device_id: TouchDeviceId(0),
            id: TouchId(id),
            phase,
            pos,
            force: None,
        }
    }

    fn button(pos: Pos2, pressed: bool) -> Event {
        Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        }
    }

    fn run(pointer: &mut TouchPointer, mut events: Vec<Event>) -> (Vec<Event>, bool) {
        let took = pointer.rewrite(&mut events, Modifiers::NONE, |id| id == PEN);
        (events, took)
    }

    #[test]
    fn the_first_touch_keeps_the_pointer_events_of_egui_winit() {
        let mut pointer = TouchPointer::default();
        let a = pos2(10.0, 20.0);
        let events = vec![
            touch(PALM, TouchPhase::Start, a),
            Event::PointerMoved(a),
            button(a, true),
            touch(PALM, TouchPhase::Move, a),
            Event::PointerMoved(a),
            touch(PALM, TouchPhase::End, a),
            button(a, false),
            Event::PointerGone,
            Event::PointerMoved(a),
        ];
        let (out, took) = run(&mut pointer, events.clone());
        assert_eq!(out, events);
        assert!(!took);
    }

    #[test]
    fn the_pen_takes_the_pointer_from_a_palm() {
        let mut pointer = TouchPointer::default();
        let (palm, pen) = (pos2(500.0, 700.0), pos2(100.0, 40.0));
        run(
            &mut pointer,
            vec![
                touch(PALM, TouchPhase::Start, palm),
                Event::PointerMoved(palm),
                button(palm, true),
            ],
        );
        // egui-winit gives the pen no pointer events.
        let (out, took) = run(&mut pointer, vec![touch(PEN, TouchPhase::Start, pen)]);
        assert!(took);
        assert_eq!(
            out,
            [
                touch(PEN, TouchPhase::Start, pen),
                Event::PointerMoved(pen),
                button(pen, false),
                button(pen, true),
            ]
        );
        let (out, _) = run(
            &mut pointer,
            vec![
                touch(PALM, TouchPhase::End, palm),
                button(palm, false),
                Event::PointerGone,
                touch(PEN, TouchPhase::End, pen),
            ],
        );
        assert_eq!(
            out,
            [
                touch(PALM, TouchPhase::End, palm),
                touch(PEN, TouchPhase::End, pen),
                button(pen, false),
                Event::PointerGone,
            ]
        );
    }

    #[test]
    fn a_finger_does_not_take_the_pointer_from_the_pen() {
        let mut pointer = TouchPointer::default();
        let (pen, finger) = (pos2(1.0, 2.0), pos2(300.0, 300.0));
        run(&mut pointer, vec![touch(PEN, TouchPhase::Start, pen)]);
        let (out, took) = run(&mut pointer, vec![touch(PALM, TouchPhase::Start, finger)]);
        assert!(!took);
        assert_eq!(out, [touch(PALM, TouchPhase::Start, finger)]);
    }
}
