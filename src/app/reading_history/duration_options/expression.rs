//! Bounded arithmetic for the page-duration keypad.

/// Evaluate a bounded expression and return milliseconds, preserving decimal
/// second values to the precision supported by the journal.
pub(super) fn milliseconds(input: &str) -> Option<u32> {
    if input.is_empty() || input.len() > 40 || !input.is_ascii() {
        return None;
    }
    let mut parser = Parser {
        input: input.as_bytes(),
        at: 0,
        depth: 0,
    };
    let value = parser.sum()?;
    parser.skip_space();
    if parser.at != parser.input.len() || !value.is_finite() || value < 0.0 {
        return None;
    }
    let scaled = value * 1000.0;
    let rounded = scaled.round();
    if (scaled - rounded).abs() > 1e-7 || rounded > f64::from(u32::MAX) {
        return None;
    }
    Some(rounded as u32)
}

struct Parser<'a> {
    input: &'a [u8],
    at: usize,
    depth: u8,
}

impl Parser<'_> {
    fn skip_space(&mut self) {
        while self.input.get(self.at).is_some_and(u8::is_ascii_whitespace) {
            self.at += 1;
        }
    }

    fn take(&mut self, expected: u8) -> bool {
        self.skip_space();
        if self.input.get(self.at) == Some(&expected) {
            self.at += 1;
            true
        } else {
            false
        }
    }

    fn sum(&mut self) -> Option<f64> {
        let mut value = self.product()?;
        loop {
            if self.take(b'+') {
                value += self.product()?;
            } else if self.take(b'-') {
                value -= self.product()?;
            } else {
                return value.is_finite().then_some(value);
            }
        }
    }

    fn product(&mut self) -> Option<f64> {
        let mut value = self.factor()?;
        loop {
            if self.take(b'*') {
                value *= self.factor()?;
            } else if self.take(b'/') {
                let divisor = self.factor()?;
                if divisor == 0.0 {
                    return None;
                }
                value /= divisor;
            } else {
                return value.is_finite().then_some(value);
            }
        }
    }

    fn factor(&mut self) -> Option<f64> {
        self.skip_space();
        if self.depth >= 12 {
            return None;
        }
        if self.take(b'+') {
            self.depth += 1;
            let value = self.factor();
            self.depth -= 1;
            return value;
        }
        if self.take(b'-') {
            self.depth += 1;
            let value = self.factor().map(|value| -value);
            self.depth -= 1;
            return value;
        }
        if self.take(b'(') {
            self.depth += 1;
            let value = self.sum();
            self.depth -= 1;
            let value = value?;
            return self.take(b')').then_some(value);
        }
        let start = self.at;
        while self
            .input
            .get(self.at)
            .is_some_and(|byte| byte.is_ascii_digit() || *byte == b'.')
        {
            self.at += 1;
        }
        std::str::from_utf8(&self.input[start..self.at])
            .ok()?
            .parse()
            .ok()
    }
}

#[cfg(test)]
mod tests {
    use super::milliseconds;

    #[test]
    fn bounded_duration_expressions_keep_millisecond_precision() {
        assert_eq!(milliseconds("1.25"), Some(1250));
        assert_eq!(milliseconds("1 + 1 / 2"), Some(1500));
        assert_eq!(milliseconds("0.001"), Some(1));
        assert_eq!(milliseconds("7200"), Some(7_200_000));
        assert_eq!(milliseconds("1 / 3"), None);
        assert_eq!(milliseconds("1e3"), None);
        assert_eq!(milliseconds("1 / 0"), None);
        assert_eq!(milliseconds("-0.5"), None);
        assert_eq!(milliseconds("1.0001"), None);
    }
}
