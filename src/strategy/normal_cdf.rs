/// Normal cumulative distribution function N(x) = P(Z ≤ x) for Z ~ N(0,1).
///
/// Uses the Abramowitz & Stegun rational approximation (7.1.26) via the error function.
/// Maximum absolute error < 7.5e-8.
pub fn normal_cdf(x: f64) -> f64 {
    0.5 * (1.0 + erf_approx(x / std::f64::consts::SQRT_2))
}

/// Abramowitz & Stegun 7.1.26 — maximum |error| < 1.5e-7.
fn erf_approx(x: f64) -> f64 {
    const A1: f64 = 0.254_829_592;
    const A2: f64 = -0.284_496_736;
    const A3: f64 = 1.421_413_741;
    const A4: f64 = -1.453_152_027;
    const A5: f64 = 1.061_405_429;
    const P: f64 = 0.327_591_1;

    let sign = if x < 0.0 { -1.0_f64 } else { 1.0_f64 };
    let x = x.abs();
    let t = 1.0 / (1.0 + P * x);
    let t2 = t * t;
    let t3 = t2 * t;
    let t4 = t3 * t;
    let t5 = t4 * t;
    let poly = A1 * t + A2 * t2 + A3 * t3 + A4 * t4 + A5 * t5;
    let y = 1.0 - poly * (-x * x).exp();
    sign * y
}
