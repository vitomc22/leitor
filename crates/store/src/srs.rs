//! Agendamento de revisão espaçada (FSRS-5, pesos padrão).
//!
//! Funções puras: o banco guarda o estado ([`Card`]) e chama [`review`].
//! Tempos em segundos Unix; intervalos longos em dias.

/// Pesos padrão do FSRS-5.
pub const W: [f64; 19] = [
    0.40255, 1.18385, 3.173, 15.69105, 7.1949, 0.5345, 1.4604, 0.0046, 1.54575, 0.1192, 1.01925, 1.9395, 0.11, 0.29605, 2.2698, 0.2315,
    2.9898, 0.51655, 0.6621,
];
const DECAY: f64 = -0.5;
/// Escolhido para que R(S, S) = 0,9.
const FACTOR: f64 = 19.0 / 81.0;
const DAY: i64 = 86_400;
/// "De novo" volta para a fila em 10 minutos.
pub const RELEARN_SECS: i64 = 600;
/// A partir desta estabilidade (dias) a palavra conta como dominada.
pub const MASTERED_DAYS: f64 = 21.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rating {
    Again = 1,
    Hard = 2,
    Good = 3,
    Easy = 4,
}

impl Rating {
    pub fn from_i32(v: i32) -> Option<Rating> {
        Some(match v {
            1 => Rating::Again,
            2 => Rating::Hard,
            3 => Rating::Good,
            4 => Rating::Easy,
            _ => return None,
        })
    }
    fn g(self) -> f64 {
        self as i32 as f64
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Card {
    /// Estabilidade em dias (0 = nunca revisada).
    pub stability: f64,
    /// Dificuldade 1–10.
    pub difficulty: f64,
    pub reps: u32,
    pub lapses: u32,
    pub last_review: i64,
    pub due: i64,
}

impl Card {
    pub fn new(now: i64) -> Card {
        Card {
            due: now,
            ..Default::default()
        }
    }
    pub fn is_new(&self) -> bool {
        self.reps == 0
    }
    /// Probabilidade de lembrar no instante `at`.
    pub fn retrievability(&self, at: i64) -> f64 {
        if self.is_new() || self.stability <= 0.0 {
            return 0.0;
        }
        let t = ((at - self.last_review).max(0) as f64) / DAY as f64;
        retrievability(t, self.stability)
    }
}

pub fn retrievability(elapsed_days: f64, s: f64) -> f64 {
    (1.0 + FACTOR * elapsed_days / s).powf(DECAY)
}

fn d0(g: f64) -> f64 {
    (W[4] - (W[5] * (g - 1.0)).exp() + 1.0).clamp(1.0, 10.0)
}

fn next_d(d: f64, g: f64) -> f64 {
    let delta = -W[6] * (g - 3.0);
    let d1 = d + delta * (10.0 - d) / 9.0;
    (W[7] * d0(4.0) + (1.0 - W[7]) * d1).clamp(1.0, 10.0)
}

fn success_s(d: f64, s: f64, r: f64, rating: Rating) -> f64 {
    let hard = if rating == Rating::Hard { W[15] } else { 1.0 };
    let easy = if rating == Rating::Easy { W[16] } else { 1.0 };
    s * (W[8].exp() * (11.0 - d) * s.powf(-W[9]) * ((W[10] * (1.0 - r)).exp() - 1.0) * hard * easy + 1.0)
}

fn fail_s(d: f64, s: f64, r: f64) -> f64 {
    let f = W[11] * d.powf(-W[12]) * ((s + 1.0).powf(W[13]) - 1.0) * (W[14] * (1.0 - r)).exp();
    f.min(s)
}

fn short_term_s(s: f64, g: f64) -> f64 {
    s * (W[17] * (g - 3.0 + W[18])).exp()
}

/// Novo estado e intervalo (segundos) sem considerar as outras notas.
fn raw(c: &Card, rating: Rating, now: i64) -> (Card, i64) {
    let g = rating.g();
    let mut n = *c;
    if c.is_new() {
        n.stability = W[rating as usize - 1];
        n.difficulty = d0(g);
    } else {
        let elapsed = (now - c.last_review).max(0) as f64 / DAY as f64;
        n.difficulty = next_d(c.difficulty, g);
        n.stability = if elapsed < 1.0 {
            short_term_s(c.stability, g)
        } else {
            let r = retrievability(elapsed, c.stability);
            if rating == Rating::Again {
                fail_s(c.difficulty, c.stability, r)
            } else {
                success_s(c.difficulty, c.stability, r, rating)
            }
        };
        if rating == Rating::Again {
            n.lapses += 1;
        }
    }
    n.stability = n.stability.clamp(0.01, 36_500.0);
    n.reps += 1;
    n.last_review = now;
    let secs = if rating == Rating::Again {
        RELEARN_SECS
    } else {
        // Retenção alvo 0,9 ⇒ intervalo (dias) = S.
        (n.stability.round().max(1.0) as i64) * DAY
    };
    (n, secs)
}

/// Intervalos (segundos) para De novo / Difícil / Bom / Fácil, em ordem crescente.
pub fn preview(c: &Card, now: i64) -> [i64; 4] {
    let mut v = [0i64; 4];
    for (i, r) in [Rating::Again, Rating::Hard, Rating::Good, Rating::Easy].into_iter().enumerate() {
        v[i] = raw(c, r, now).1;
    }
    for i in 2..4 {
        if v[i] <= v[i - 1] {
            v[i] = v[i - 1] + DAY;
        }
    }
    v
}

/// Aplica a nota e devolve o novo estado (com `due` já calculado).
pub fn review(c: &Card, rating: Rating, now: i64) -> Card {
    let (mut n, _) = raw(c, rating, now);
    n.due = now + preview(c, now)[rating as usize - 1];
    n
}

/// "< 10 min", "12 h", "2 dias", "3 meses".
pub fn fmt_interval(secs: i64) -> String {
    // Arredonda para a unidade mais próxima (um vencimento de "3 dias" visto
    // minutos depois não deve aparecer como "2 dias").
    let m = (secs + 30) / 60;
    if m < 60 {
        return format!("{m} min");
    }
    let h = (secs + 1800) / 3600;
    if h < 24 {
        return format!("{h} h");
    }
    let d = (secs + 43_200) / 86_400;
    if d == 1 {
        return "1 dia".into();
    }
    if d < 31 {
        return format!("{d} dias");
    }
    if d < 365 {
        let mo = (d as f64 / 30.4).round() as i64;
        return if mo == 1 { "1 mês".into() } else { format!("{mo} meses") };
    }
    let y = d as f64 / 365.0;
    format!("{y:.1} anos").replace('.', ",")
}

#[cfg(test)]
mod tests {
    use super::*;

    const T0: i64 = 1_800_000_000;

    #[test]
    fn retention_at_stability_is_ninety_percent() {
        assert!((retrievability(10.0, 10.0) - 0.9).abs() < 1e-9);
        assert!((retrievability(0.0, 3.0) - 1.0).abs() < 1e-9);
    }

    #[test]
    fn new_card_intervals_increase() {
        let c = Card::new(T0);
        let p = preview(&c, T0);
        assert_eq!(p[0], RELEARN_SECS);
        assert!(p[0] < p[1] && p[1] < p[2] && p[2] < p[3], "{p:?}");
        // Bom numa palavra nova: S0 = 3,17 dias ⇒ 3 dias.
        assert_eq!(p[2], 3 * DAY);
    }

    #[test]
    fn good_reviews_grow_and_again_shrinks() {
        let mut c = review(&Card::new(T0), Rating::Good, T0);
        let mut now = c.due;
        let s1 = c.stability;
        c = review(&c, Rating::Good, now);
        assert!(c.stability > s1 * 1.5, "{} vs {}", c.stability, s1);
        now = c.due;
        let before = c.stability;
        let failed = review(&c, Rating::Again, now);
        assert!(failed.stability < before);
        assert_eq!(failed.lapses, 1);
        assert_eq!(failed.due, now + RELEARN_SECS);
        // Difícil aumenta a dificuldade, Fácil diminui.
        let hard = review(&c, Rating::Hard, now);
        let easy = review(&c, Rating::Easy, now);
        assert!(hard.difficulty > c.difficulty && easy.difficulty < c.difficulty);
    }

    #[test]
    fn same_day_relearn_uses_short_term() {
        let c = review(&Card::new(T0), Rating::Again, T0);
        let again = review(&c, Rating::Good, T0 + RELEARN_SECS);
        assert!(again.stability > c.stability);
        assert!(again.due >= T0 + RELEARN_SECS + DAY);
    }

    #[test]
    fn formats() {
        assert_eq!(fmt_interval(600), "10 min");
        assert_eq!(fmt_interval(12 * 3600), "12 h");
        assert_eq!(fmt_interval(2 * DAY), "2 dias");
        assert_eq!(fmt_interval(61 * DAY), "2 meses");
        assert_eq!(fmt_interval(3 * DAY - 300), "3 dias");
    }
}
