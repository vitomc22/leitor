//! Reconhecedor de gestos para touch impreciso: toque, toque longo, arrasto, swipe.

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Gesture {
    Tap {
        x: f32,
        y: f32,
    },
    LongPress {
        x: f32,
        y: f32,
    },
    /// Arrasto começou (após passar da tolerância). `x0,y0` = ponto inicial.
    DragStart {
        x0: f32,
        y0: f32,
    },
    Drag {
        x: f32,
        y: f32,
        dx: f32,
        dy: f32,
    },
    DragEnd {
        x: f32,
        y: f32,
    },
    /// Swipe horizontal: +1 = próxima página (dedo para a esquerda), −1 = anterior.
    Swipe {
        dir: i32,
    },
    /// Movimento depois de um toque longo (ex.: estender seleção).
    LongMove {
        x: f32,
        y: f32,
    },
    LongEnd {
        x: f32,
        y: f32,
    },
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum State {
    Idle,
    Pressed,
    Dragging,
    Long,
}

pub struct Recognizer {
    pub slop: f32,
    pub long_ms: u64,
    pub swipe_min: f32,
    state: State,
    x0: f32,
    y0: f32,
    t0: u64,
    lx: f32,
    ly: f32,
}

impl Recognizer {
    pub fn new(slop: f32, long_ms: u64, swipe_min: f32) -> Self {
        Recognizer {
            slop,
            long_ms,
            swipe_min,
            state: State::Idle,
            x0: 0.0,
            y0: 0.0,
            t0: 0,
            lx: 0.0,
            ly: 0.0,
        }
    }

    pub fn is_pressed(&self) -> bool {
        self.state == State::Pressed
    }

    pub fn down(&mut self, x: f32, y: f32, t: u64) -> Vec<Gesture> {
        self.state = State::Pressed;
        (self.x0, self.y0, self.t0, self.lx, self.ly) = (x, y, t, x, y);
        Vec::new()
    }

    /// Deve ser chamado periodicamente (timer) enquanto pressionado.
    pub fn tick(&mut self, t: u64) -> Vec<Gesture> {
        if self.state == State::Pressed && t.saturating_sub(self.t0) >= self.long_ms {
            self.state = State::Long;
            return vec![Gesture::LongPress { x: self.x0, y: self.y0 }];
        }
        Vec::new()
    }

    pub fn moved(&mut self, x: f32, y: f32, t: u64) -> Vec<Gesture> {
        let mut out = self.tick(t);
        match self.state {
            State::Pressed => {
                if (x - self.x0).hypot(y - self.y0) > self.slop {
                    self.state = State::Dragging;
                    out.push(Gesture::DragStart { x0: self.x0, y0: self.y0 });
                    out.push(Gesture::Drag {
                        x,
                        y,
                        dx: x - self.lx,
                        dy: y - self.ly,
                    });
                    (self.lx, self.ly) = (x, y);
                }
            }
            State::Dragging => {
                out.push(Gesture::Drag {
                    x,
                    y,
                    dx: x - self.lx,
                    dy: y - self.ly,
                });
                (self.lx, self.ly) = (x, y);
            }
            State::Long => {
                out.push(Gesture::LongMove { x, y });
                (self.lx, self.ly) = (x, y);
            }
            State::Idle => {}
        }
        out
    }

    pub fn up(&mut self, x: f32, y: f32, t: u64) -> Vec<Gesture> {
        let mut out = Vec::new();
        match self.state {
            State::Pressed => {
                if t.saturating_sub(self.t0) >= self.long_ms {
                    out.push(Gesture::LongPress { x: self.x0, y: self.y0 });
                    out.push(Gesture::LongEnd { x, y });
                } else {
                    out.push(Gesture::Tap { x: self.x0, y: self.y0 });
                }
            }
            State::Dragging => {
                let (dx, dy) = (x - self.x0, y - self.y0);
                let fast = t.saturating_sub(self.t0) < 700;
                if fast && dx.abs() >= self.swipe_min && dx.abs() > 2.0 * dy.abs() {
                    out.push(Gesture::Swipe {
                        dir: if dx < 0.0 { 1 } else { -1 },
                    });
                }
                out.push(Gesture::DragEnd { x, y });
            }
            State::Long => out.push(Gesture::LongEnd { x, y }),
            State::Idle => {}
        }
        self.state = State::Idle;
        out
    }

    pub fn cancel(&mut self) {
        self.state = State::Idle;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn r() -> Recognizer {
        Recognizer::new(12.0, 450, 80.0)
    }

    #[test]
    fn tap_with_jitter() {
        let mut g = r();
        g.down(100.0, 100.0, 0);
        assert!(g.moved(105.0, 103.0, 50).is_empty());
        assert_eq!(g.up(104.0, 104.0, 120), vec![Gesture::Tap { x: 100.0, y: 100.0 }]);
    }

    #[test]
    fn long_press_via_tick_then_move() {
        let mut g = r();
        g.down(10.0, 10.0, 0);
        assert!(g.tick(300).is_empty());
        assert_eq!(g.tick(460), vec![Gesture::LongPress { x: 10.0, y: 10.0 }]);
        assert_eq!(g.moved(50.0, 10.0, 500), vec![Gesture::LongMove { x: 50.0, y: 10.0 }]);
        assert_eq!(g.up(50.0, 10.0, 600), vec![Gesture::LongEnd { x: 50.0, y: 10.0 }]);
    }

    #[test]
    fn swipe_left_is_next_page() {
        let mut g = r();
        g.down(500.0, 300.0, 0);
        let v = g.moved(380.0, 310.0, 80);
        assert!(matches!(v[0], Gesture::DragStart { .. }));
        let v = g.up(300.0, 315.0, 200);
        assert_eq!(v[0], Gesture::Swipe { dir: 1 });
    }

    #[test]
    fn vertical_drag_is_not_swipe() {
        let mut g = r();
        g.down(500.0, 300.0, 0);
        g.moved(500.0, 200.0, 50);
        assert_eq!(g.up(510.0, 100.0, 150), vec![Gesture::DragEnd { x: 510.0, y: 100.0 }]);
    }
}
