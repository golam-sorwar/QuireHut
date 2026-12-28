//! Additional numeric functions for the bounded cell evaluator. No iteration over loan terms.
use ff_core::{FfError, Result};

fn bad() -> FfError {
    FfError::invalid("Check the function arguments, payment periods and numeric limits.")
}

// Match the workbook's decimal input and output limits, including no subnormal values.
fn valid(n: f64) -> bool {
    n == 0. || (n.is_normal() && n.abs() < 1e308)
}

fn checked(n: f64) -> Result<f64> {
    valid(n).then_some(n).ok_or_else(bad)
}

fn multiple(name: &str, values: &[f64]) -> Result<f64> {
    let &[number, step] = values else { return Err(bad()) };
    if number > 0. && step < 0. {
        return Err(bad());
    }
    if step == 0. {
        return if name == "CEILING" { Ok(0.) } else { Err(bad()) };
    }
    let ratio = checked(number / step)?;
    if ratio.abs() >= 1e15 || (ratio == 0. && number != 0.) {
        return Err(bad());
    }
    // A decimal multiple such as 0.3 / 0.1 can land one binary ulp below an integer.
    let nearest = ratio.round();
    if (ratio - nearest).abs() <= 2. * f64::EPSILON * ratio.abs() {
        return Ok(number);
    }
    checked(step * if name == "CEILING" { ratio.ceil() } else { ratio.floor() })
}

fn periods(rate: f64, payment: f64, present: f64, future: f64, timing: f64) -> Result<f64> {
    if rate == 0. {
        return checked(-(present + future) / payment);
    }
    // Solve the annuity equation for (1 + rate)^n - 1. ln_1p retains small rates.
    let divisor = checked(payment * timing + rate * present)?;
    let delta = checked(-rate * (present + future) / divisor)?;
    if delta <= -1. || (delta == 0. && present != -future) {
        return Err(bad());
    }
    checked(delta.ln_1p() / rate.ln_1p())
}

fn finance(name: &str, values: &[f64]) -> Result<f64> {
    let split = matches!(name, "IPMT" | "PPMT");
    let offset = usize::from(split);
    if !(3 + offset..=5 + offset).contains(&values.len()) {
        return Err(bad());
    }
    let rate = values[0];
    let count = values[1 + offset];
    let amount = values[2 + offset];
    let last = values.get(3 + offset).copied().unwrap_or_default();
    let due = values.get(4 + offset).copied().unwrap_or_default();
    if rate <= -1. || (due != 0. && due != 1.) {
        return Err(bad());
    }
    let timing = 1. + rate * due;
    if name == "NPER" {
        return periods(rate, count, amount, last, timing);
    }
    if count < 0. || (count == 0. && !matches!(name, "FV" | "PV")) {
        return Err(bad());
    }
    let log = rate.ln_1p();
    let power = checked(count * log)?;
    let growth = checked(power.exp())?;
    if growth == 0. {
        return Err(bad());
    }
    let annuity = checked(timing * if rate == 0. { count } else { power.exp_m1() / rate })?;
    if count > 0. && annuity == 0. {
        return Err(bad());
    }
    match name {
        "PV" => return checked(-(amount * annuity + last) / growth),
        "FV" => return checked(-(amount * annuity + last * growth)),
        _ => {}
    }
    let payment = checked(-(amount * growth + last) / annuity)?;
    if !split {
        return Ok(payment);
    }
    let period = values[1];
    if period.fract() != 0. || count.fract() != 0. || period < 1. || period > count {
        return Err(bad());
    }
    if rate == 0. || (period == 1. && due == 1.) {
        return Ok(if name == "IPMT" { 0. } else { payment });
    }
    // Compute the two components directly. Subtracting interest from the
    // payment loses early principal on long loans, and loses late interest
    // when the outstanding balance approaches zero.
    let elapsed = period - 1.;
    let previous = (elapsed * log).exp();
    if name == "PPMT" {
        checked(-(amount + last) * previous / annuity)
    } else {
        let change = previous * ((count - elapsed) * log).exp_m1();
        checked((last * (elapsed * log).exp_m1() - amount * change) / annuity)
    }
}

/// None lets the caller try the existing functions. A recognised name with
/// invalid arguments must return an error rather than reuse a stored value.
pub(super) fn scalar(name: &str, values: &[f64]) -> Option<Result<f64>> {
    let compute = match name {
        "CEILING" | "FLOOR" => multiple,
        "PV" | "FV" | "PMT" | "IPMT" | "PPMT" | "NPER" => finance,
        _ => return None,
    };
    Some(if values.iter().copied().all(valid) {
        compute(name, values)
    } else {
        Err(bad())
    })
}

/// The parser supplies only numeric range values, separately from the rank.
/// PERCENTILE and QUARTILE use inclusive endpoints, as do their .INC aliases.
pub(super) fn sample(name: &str, values: &[f64], parameter: f64) -> Result<f64> {
    if values.is_empty() || values.len() > 100_000 || !valid(parameter) || !values.iter().copied().all(valid) {
        return Err(bad());
    }
    let n = values.len() as f64;
    let rank = match name {
        "SMALL" | "LARGE" if parameter.fract() == 0. && (1.0..=n).contains(&parameter) => {
            if name == "SMALL" {
                parameter - 1.
            } else {
                n - parameter
            }
        }
        "PERCENTILE" | "PERCENTILE.INC" if (0.0..=1.0).contains(&parameter) => (n - 1.) * parameter,
        "QUARTILE" | "QUARTILE.INC" if parameter.fract() == 0. && (0.0..=4.0).contains(&parameter) => {
            (n - 1.) * (parameter / 4.)
        }
        _ => return Err(bad()),
    };
    let mut sorted = values.to_vec();
    sorted.sort_unstable_by(f64::total_cmp);
    let lo = sorted[rank.floor() as usize];
    let hi = sorted[rank.ceil() as usize];
    let weight = rank.fract();
    if lo == hi {
        return Ok(lo);
    }
    // Weighted endpoints avoid overflowing hi - lo when the signs differ.
    checked(lo * (1.0 - weight) + hi * weight)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(actual: f64, expected: f64) {
        assert!(
            (actual - expected).abs() <= 1e-11 * expected.abs().max(1.0),
            "{actual} != {expected}"
        );
    }
    fn value(name: &str, args: &[f64]) -> f64 {
        scalar(name, args).unwrap().unwrap()
    }

    #[test]
    fn rounding_handles_signs_and_exact_decimal_multiples() {
        for (number, step, ceiling, floor) in [
            (3.4, 2., 4., 2.),
            (-3.4, 2., -2., -4.),
            (-3.4, -2., -4., -2.),
            (0.3, 0.1, 0.3, 0.3),
            (0.07, 0.01, 0.07, 0.07),
            (0., 1., 0., 0.),
        ] {
            close(value("CEILING", &[number, step]), ceiling);
            close(value("FLOOR", &[number, step]), floor);
        }
        close(value("CEILING", &[42., 0.]), 0.);
        for (name, args) in [("FLOOR", [3., 0.]), ("CEILING", [2., -1.]), ("FLOOR", [2., -2.])] {
            assert!(scalar(name, &args).unwrap().is_err());
        }
    }

    #[test]
    fn end_and_beginning_payments_split_into_principal_and_interest() {
        let monthly = 0.08 / 12.;
        close(value("PMT", &[monthly, 10., 10000.]), -1037.0320893591522);
        close(value("IPMT", &[monthly, 1., 10., 10000.]), -66.66666666666667);
        close(value("PPMT", &[monthly, 1., 10., 10000.]), -970.3654226924855);
        close(value("IPMT", &[monthly, 1., 10., 10000., 0., 1.]), 0.);
        close(value("PPMT", &[monthly, 1., 10., 10000., 0., 1.]), -1030.1643271779658);
        close(value("IPMT", &[0.1, 7., 12., 1500., 100., 1.]), -83.88254521877415);
        close(value("PPMT", &[0.1, 7., 12., 1500., 100., 1.]), -120.50045856346192);
        close(value("IPMT", &[-0.025, 4., 16., 1200., 100.]), 22.863361611363406);
    }

    #[test]
    fn balance_equations_are_consistent_at_zero_tiny_and_normal_rates() {
        for rate in [0., 1e-14, -0.01, 0.05] {
            for timing in [0., 1.] {
                let pmt = value("PMT", &[rate, 12., 1500., 100., timing]);
                close(value("PV", &[rate, 12., pmt, 100., timing]), 1500.);
                close(value("FV", &[rate, 12., pmt, 1500., timing]), 100.);
                close(value("NPER", &[rate, pmt, 1500., 100., timing]), 12.);
                for period in 1..=12 {
                    let args = [rate, f64::from(period), 12., 1500., 100., timing];
                    close(value("IPMT", &args) + value("PPMT", &args), pmt);
                }
            }
        }
        close(value("NPER", &[0., -50., 300.]), 6.);
        close(value("PV", &[0., 12., -100.]), 1200.);
        close(value("FV", &[0., 12., -100.]), 1200.);
        close(value("NPER", &[0.1, 0., -100., 121.]), 2.);
    }

    #[test]
    fn malformed_or_unsolvable_arguments_do_not_produce_cached_values() {
        assert!(scalar("OTHER", &[1.]).is_none());
        for (name, args) in [
            ("IPMT", &[0., 0., 1., 1.][..]),
            ("PPMT", &[0., 1.5, 2., 1.]),
            ("IPMT", &[0., 3., 2., 1.]),
            ("PMT", &[0., 0., 100.]),
            ("PV", &[0., 1., 1., 1., 2.]),
            ("FV", &[-1., 2., 0.]),
            ("NPER", &[0., 0., 5.]),
            ("NPER", &[0.1, -10., 100.]),
            ("NPER", &[0.1, 0., 1., 1.]),
            ("CEILING", &[1.]),
            ("PMT", &[0., 1., 1., 1., 1., 1.]),
            ("IPMT", &[0., 1., 1.]),
            ("FV", &[1., 100000., 1.]),
            ("PV", &[0., 2., f64::NAN]),
            ("PMT", &[0., 1., f64::INFINITY]),
            ("FLOOR", &[1e307, 1e-20]),
            ("CEILING", &[9e307, 7e307]),
        ] {
            assert!(scalar(name, args).unwrap().is_err(), "{name} {args:?}");
        }
    }

    #[test]
    fn inclusive_percentiles_use_order_statistics_and_keep_duplicates() {
        let data = [11., 2., 5., -1., 2.];
        for (name, param, answer) in [
            ("LARGE", 1., 11.),
            ("SMALL", 3., 2.),
            ("LARGE", 3., 2.),
            ("PERCENTILE", 0.125, 0.5),
            ("PERCENTILE.INC", 1., 11.),
            ("QUARTILE", 0., -1.),
            ("QUARTILE.INC", 3., 5.),
        ] {
            close(sample(name, &data, param).unwrap(), answer);
        }
        close(sample("QUARTILE", &[1., 2., 3., 4.], 1.).unwrap(), 1.75);
        close(sample("PERCENTILE", &[42.], 0.7).unwrap(), 42.);
        close(sample("PERCENTILE", &[-9e307, 9e307], 0.5).unwrap(), 0.);
        assert_eq!(data, [11., 2., 5., -1., 2.]);
        for (name, param) in [
            ("SMALL", 0.),
            ("LARGE", 6.),
            ("LARGE", 2.5),
            ("QUARTILE", 1.5),
            ("QUARTILE", 5.),
            ("PERCENTILE", 1.01),
            ("PERCENTILE", -0.1),
            ("PERCENTILE", f64::NAN),
            ("UNKNOWN", 1.),
        ] {
            assert!(sample(name, &data, param).is_err());
        }
        assert!(sample("LARGE", &[], 1.).is_err());
        assert!(sample("SMALL", &[f64::INFINITY], 1.).is_err());
    }
}
