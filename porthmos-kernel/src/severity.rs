use std::time::Duration;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Severity {
    Info,
    Warning,
    Error,
}

impl Severity {
    pub fn lifetime(self) -> Duration {
        match self {
            Severity::Info => Duration::from_secs(4),
            Severity::Warning => Duration::from_secs(8),
            Severity::Error => Duration::from_secs(15),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn notices_stay_longer_the_more_serious_they_are() {
        use std::time::Duration;

        assert_eq!(Severity::Info.lifetime(), Duration::from_secs(4));
        assert_eq!(Severity::Warning.lifetime(), Duration::from_secs(8));
        assert_eq!(Severity::Error.lifetime(), Duration::from_secs(15));
    }
}
