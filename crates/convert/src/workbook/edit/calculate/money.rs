//! Iterative functions are bounded by both iteration count and the input length.
use super::{bad, Data, Input, Result};
fn root(guess: f64, evaluate: impl Fn(f64) -> (f64, f64)) -> Result<Data> {
    let mut rate = guess;
    for _ in 0..64 {
        if !(-1.0..1e8).contains(&rate) || rate == -1. {
            break;
        }
        let (f, derivative) = evaluate(rate);
        if !f.is_finite() || !derivative.is_finite() || derivative == 0. {
            break;
        }
        let step = f / derivative;
        let next = rate - step;
        if step.abs() <= 1e-12 * (1. + rate.abs()) && next.is_finite() && next > -1. {
            return Ok(Data::Num(next));
        }
        rate = if next <= -1. { (rate - 1.) / 2. } else { next };
    }
    Err(bad())
}
pub(super) fn compute(name: &str, a: &[Input]) -> Result<Data> {
    let numeric = |i: usize, default: f64| a.get(i).map_or(Ok(default), Input::num);
    match name {
        "NPV" if a.len() >= 2 => {
            let base = 1. + a[0].num()?;
            if base <= 0. {
                return Err(bad());
            }
            let mut sum = 0.;
            for val in a[1..].iter().rev().flat_map(|v| v.items.iter().rev()) {
                if let Data::Num(n) | Data::Date(n) = val {
                    sum = (sum + n) / base;
                }
            }
            Ok(Data::Num(sum))
        }
        "IRR" if (1..=2).contains(&a.len()) => {
            let cash: Vec<_> = a[0].items.iter().filter_map(|v| v.numeric()).collect();
            if cash.len() > 10000 || !cash.iter().any(|n| *n > 0.) || !cash.iter().any(|n| *n < 0.) {
                return Err(bad());
            }
            root(numeric(1, 0.1)?, |r| {
                let mut sum = 0.;
                let mut d = 0.;
                for x in cash.iter().rev() {
                    d = (d - sum / (1. + r)) / (1. + r);
                    sum = x + sum / (1. + r);
                }
                (sum, d)
            })
        }
        "RATE" if (3..=6).contains(&a.len()) => {
            let (n, pmt, pv, fv, due) = (a[0].num()?, a[1].num()?, a[2].num()?, numeric(3, 0.)?, numeric(4, 0.)?);
            if !(0.0..=1e6).contains(&n) || n == 0. || !(due == 0. || due == 1.) {
                return Err(bad());
            }
            root(numeric(5, 0.1)?, |r| {
                let gain = (n * r.ln_1p()).exp_m1();
                let slope = n * (gain + 1.) / (1. + r);
                let (annuity, ds) = if r.abs() < 1e-10 {
                    (n + n * (n - 1.) * r / 2., n * (n - 1.) / 2.)
                } else {
                    (gain / r, (r * slope - gain) / (r * r))
                };
                (
                    pv * (1. + gain) + pmt * (1. + r * due) * annuity + fv,
                    pv * slope + pmt * (annuity * due + (1. + r * due) * ds),
                )
            })
        }
        _ => Err(bad()),
    }
}
