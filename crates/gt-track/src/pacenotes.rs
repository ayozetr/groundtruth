//! Pace notes worked out from the AI line: each bend's severity (1 the tightest, 6 the most open),
//! its direction, whether it is long, and the distance to the next one. Good enough to review a
//! stage and to read out to a driver; a real co-driver's notes come from driving it.

use crate::ai::AiPath;

/// Bends tighter than each radius (metres) get grades 1 to 6; anything more open is a straight.
pub const GRADE_RADII: [f32; 6] = [15.0, 25.0, 40.0, 60.0, 90.0, 140.0];
/// Bends on the same side closer than this run into one note.
const JOIN_M: f64 = 12.0;
/// Shorter wiggles are left out unless they are grade 1 or 2.
const MIN_LENGTH_M: f64 = 8.0;
/// A bend longer than this is called long.
const LONG_M: f64 = 60.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    Left,
    Right,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Note {
    /// Where the bend starts and ends, along the road.
    pub start: f64,
    pub end: f64,
    /// 1 (hairpin) to 6 (barely a bend).
    pub grade: u8,
    pub side: Side,
    /// Metres from this bend's end to the next bend's start; None for the last one.
    pub to_next: Option<f64>,
}

impl Note {
    pub fn is_long(&self) -> bool {
        self.end - self.start > LONG_M
    }
}

pub fn grade(radius: f32) -> Option<u8> {
    GRADE_RADII.iter().position(|&r| radius < r).map(|i| i as u8 + 1)
}

pub fn notes(ai: &AiPath) -> Vec<Note> {
    let mut out: Vec<Note> = Vec::new();
    for q in &ai.points {
        let Some(g) = grade(q.radius) else { continue };
        let side = if q.turn > 0.0 { Side::Left } else { Side::Right };
        match out.last_mut() {
            Some(n) if n.side == side && q.road_s - n.end < JOIN_M => {
                n.end = q.road_s;
                n.grade = n.grade.min(g);
            }
            _ => out.push(Note {
                start: q.road_s,
                end: q.road_s,
                grade: g,
                side,
                to_next: None,
            }),
        }
    }
    out.retain(|n| n.end - n.start >= MIN_LENGTH_M || n.grade <= 2);
    for k in 1..out.len() {
        out[k - 1].to_next = Some(out[k].start - out[k - 1].end);
    }
    out
}

/// The notes of the timed stage only, as a co-driver reads them: those from the start gate at
/// `start` to the finish gate at `finish` (road distances), measured from the start gate. A bend
/// across a gate is kept, its distance clamped to it.
pub fn timed(notes: &[Note], start: f64, finish: f64) -> Vec<Note> {
    let mut out: Vec<Note> = notes
        .iter()
        .filter(|n| n.end >= start && n.start <= finish)
        .map(|n| Note {
            start: (n.start - start).max(0.0),
            end: (n.end.min(finish) - start).max(0.0),
            ..n.clone()
        })
        .collect();
    if let Some(last) = out.last_mut() {
        last.to_next = None;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ai::AiPoint;

    fn point(s: f64, radius: f32, turn: f32) -> AiPoint {
        AiPoint {
            pos: [0.0; 3],
            length: s as f32,
            road_s: s,
            speed: 10.0,
            gas: 1.0,
            brake: 0.0,
            radius,
            side_left: 3.0,
            side_right: 3.0,
            turn,
            forward: [0.0, 1.0, 0.0],
            grade: 0.0,
        }
    }

    #[test]
    fn grades_follow_the_radius() {
        assert_eq!(grade(10.0), Some(1));
        assert_eq!(grade(15.0), Some(2));
        assert_eq!(grade(59.9), Some(4));
        assert_eq!(grade(139.0), Some(6));
        assert_eq!(grade(140.0), None);
    }

    #[test]
    fn bends_join_split_and_measure_the_gap() {
        // A long left 3 (0 to 70 m), a straight, a short right hairpin at 150 m, a blip at 300 m.
        let mut pts = Vec::new();
        for k in 0..=400 {
            let s = k as f64;
            pts.push(match k {
                0..=70 => point(s, 30.0, 1.0),
                150..=153 => point(s, 12.0, -1.0),
                300..=302 => point(s, 80.0, 1.0),
                _ => point(s, 1000.0, 0.0),
            });
        }
        let n = notes(&AiPath { points: pts });
        assert_eq!(n.len(), 2, "{n:?}");
        assert_eq!((n[0].grade, n[0].side, n[0].is_long()), (3, Side::Left, true));
        assert_eq!((n[1].grade, n[1].side, n[1].is_long()), (1, Side::Right, false));
        assert_eq!(n[0].to_next, Some(80.0));
        assert_eq!(n[1].to_next, None);
    }

    #[test]
    fn timed_notes_start_at_the_gate_and_stop_at_the_finish() {
        let note = |start: f64, end: f64| Note {
            start,
            end,
            grade: 3,
            side: Side::Left,
            to_next: Some(10.0),
        };
        // Behind the start, across it, inside, across the finish, after it.
        let all = [
            note(10.0, 30.0),
            note(40.0, 60.0),
            note(200.0, 220.0),
            note(890.0, 910.0),
            note(950.0, 960.0),
        ];
        let t = timed(&all, 50.0, 900.0);
        assert_eq!(
            t.iter().map(|n| (n.start, n.end)).collect::<Vec<_>>(),
            [(0.0, 10.0), (150.0, 170.0), (840.0, 850.0)]
        );
        assert_eq!(t.last().unwrap().to_next, None);
        assert_eq!(t[0].to_next, Some(10.0));
    }

    #[test]
    fn a_change_of_side_starts_a_new_note() {
        let pts: Vec<_> = (0..40)
            .map(|k| point(k as f64, 30.0, if k < 20 { 1.0 } else { -1.0 }))
            .collect();
        let n = notes(&AiPath { points: pts });
        assert_eq!(
            n.iter().map(|n| n.side).collect::<Vec<_>>(),
            vec![Side::Left, Side::Right]
        );
    }
}
