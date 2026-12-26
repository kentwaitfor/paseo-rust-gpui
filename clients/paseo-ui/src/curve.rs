//! How fast something moves on its way, as in a browser. Both the time and the way go from 0 to 1.

/// The curve that browsers call `ease`.
#[must_use]
pub fn ease(time: f32) -> f32 {
    bezier([0.25, 0.1], [0.25, 1.], time)
}

/// The curve that browsers call `ease-out`.
#[must_use]
pub fn ease_out(time: f32) -> f32 {
    bezier([0., 0.], [0.58, 1.], time)
}

/// The curve that browsers call `ease-in`.
#[must_use]
pub fn ease_in(time: f32) -> f32 {
    bezier([0.42, 0.], [1., 1.], time)
}

/// The curve that browsers call `ease-in-out`.
#[must_use]
pub fn ease_in_out(time: f32) -> f32 {
    bezier([0.42, 0.], [0.58, 1.], time)
}

/// The curve with which things come that cover the window.
#[must_use]
pub fn ease_out_cubic(time: f32) -> f32 {
    bezier([0.215, 0.61], [0.355, 1.], time)
}

/// A curve from (0, 0) to (1, 1) that is drawn towards two points.
fn bezier([x1, y1]: [f32; 2], [x2, y2]: [f32; 2], time: f32) -> f32 {
    let curve = |one: f32, two: f32, at: f32| {
        let rest = 1. - at;
        3. * rest * rest * at * one + 3. * rest * at * at * two + at * at * at
    };
    let (mut low, mut high) = (0_f32, 1_f32);
    for _ in 0..20 {
        let middle = (low + high) / 2.;
        if curve(x1, x2, middle) < time {
            low = middle;
        } else {
            high = middle;
        }
    }
    curve(y1, y2, low)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_follows_the_curve_that_browsers_call_ease() {
        // What a browser computes for `transition-timing-function: ease`.
        for (time, place) in [
            (0., 0.),
            (0.25, 0.4085),
            (0.5, 0.8024),
            (0.75, 0.9604),
            (1., 1.),
        ] {
            assert!((ease(time) - place).abs() < 0.001, "{time}: {}", ease(time));
        }
    }
}
