//! Names and tokens that nobody can guess.

/// 32 random bytes as 64 hex digits.
pub fn random_hex() -> Result<String, String> {
    let mut bytes = [0; 32];
    getrandom::fill(&mut bytes).map_err(|e| format!("this computer has no random bytes: {e}"))?;
    Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
}

/// Whether two are equal, in time that does not depend on where they differ.
pub fn matches(a: &str, b: &str) -> bool {
    a.len() == b.len() && a.bytes().zip(b.bytes()).fold(0, |acc, (x, y)| acc | (x ^ y)) == 0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_is_another_and_equals_only_itself() {
        let (a, b) = (random_hex().unwrap(), random_hex().unwrap());
        assert!(a.len() == 64 && a.bytes().all(|c| c.is_ascii_hexdigit()));
        assert!(matches(&a, &a.clone()) && !matches(&a, &b) && !matches(&a, &a[1..]) && !matches(&a, ""));
    }
}
