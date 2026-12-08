use super::*;

#[test]
fn parse_accepts_every_spelling_with_padding_and_any_case() {
    let cases = [
        ("dev", EnvironmentTier::Dev),
        ("development", EnvironmentTier::Dev),
        ("  DEV ", EnvironmentTier::Dev),
        ("Development\n", EnvironmentTier::Dev),
        ("staging", EnvironmentTier::Staging),
        ("stage", EnvironmentTier::Staging),
        ("STAGING", EnvironmentTier::Staging),
        ("prod", EnvironmentTier::Prod),
        ("Production", EnvironmentTier::Prod),
        ("PRODUCTION", EnvironmentTier::Prod),
        ("Prod ", EnvironmentTier::Prod),
        ("\tprod", EnvironmentTier::Prod),
    ];
    for (text, tier) in cases {
        assert_eq!(EnvironmentTier::parse(text), Some(tier), "{text:?}");
    }
}

#[test]
fn parse_rejects_anything_else() {
    for text in ["", "   ", "prd", "1", "production-eu", "pro d", "test", "dev,prod"] {
        assert_eq!(EnvironmentTier::parse(text), None, "{text:?}");
    }
}

#[test]
fn the_stored_word_round_trips() {
    for tier in [EnvironmentTier::Dev, EnvironmentTier::Staging, EnvironmentTier::Prod] {
        assert_eq!(EnvironmentTier::parse(tier.as_str()), Some(tier));
        assert_eq!(tier.to_string(), tier.as_str());
    }
    assert_eq!(EnvironmentTier::Dev.as_str(), "dev");
    assert_eq!(EnvironmentTier::Staging.as_str(), "staging");
    assert_eq!(EnvironmentTier::Prod.as_str(), "prod");
}

#[test]
fn the_badge_is_a_short_upper_case_word() {
    assert_eq!(EnvironmentTier::Dev.badge(), "DEV");
    assert_eq!(EnvironmentTier::Staging.badge(), "STAGING");
    assert_eq!(EnvironmentTier::Prod.badge(), "PROD");
}

#[test]
fn a_saved_red_server_is_now_pink() {
    assert_eq!(ServerColor::parse("Red"), Some(ServerColor::Pink));
    assert_eq!(ServerColor::parse("pink"), Some(ServerColor::Pink));
}
