use crate::conn::Price;

/// Rough estimate: 4 chars per token, rounded up.
pub fn tokens(text: &str) -> u64 {
    (text.chars().count() as u64).div_ceil(4)
}

pub fn usd(p: &Price, tin: u64, tout: u64) -> f64 {
    (tin as f64 * p.input + tout as f64 * p.output) / 1e6
}

pub fn check_budget(spent: f64, budget: f64, estimate: f64) -> Result<(), String> {
    if spent + estimate > budget {
        Err(format!(
            "Budget reached: ${spent:.2} of ${budget:.2} spent."
        ))
    } else {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maths() {
        assert_eq!(tokens("abcde"), 2);
        let c = usd(
            &Price {
                input: 4.0,
                output: 20.0,
            },
            68_000,
            6_000,
        );
        assert!((c - 0.392).abs() < 1e-9);
        let e = check_budget(1.93, 2.0, 0.39).unwrap_err();
        assert!(e.contains("$1.93 of $2.00"));
        assert!(check_budget(1.0, 2.0, 0.39).is_ok());
    }
}
