use std::time::{Duration, Instant};

use super::*;

fn rules() -> PathRules {
    PathRules::new(&[])
}

#[test]
fn built_in_secret_paths_are_withheld_in_any_case_and_separator() {
    let paths = [
        "/srv/app/.env",
        "/srv/app/.ENV.production",
        "C:\\Users\\a\\.ssh\\ID_RSA",
        "/home/a/.ssh/id_ed25519",
        "/etc/shadow",
        "/x/server.PEM",
        "~/.aws/credentials",
        "/etc/ssl/private/site.key",
        "/home/a/.netrc",
        "/home/a/.pgpass",
        "/home/a/.git-credentials",
        "/home/a/.npmrc",
        "/home/a/.pypirc",
        "/etc/gshadow",
        "/home/a/vault.kdbx",
        "/srv/cert.p12",
        "/srv/cert.pfx",
        "/home/a/.ssh/id_ecdsa",
        "/home/a/.ssh/id_dsa",
        "/home/a/.ssh/some_other_file",
    ];
    for path in paths {
        assert!(rules().withheld(path), "{path} should be withheld");
    }
}

#[test]
fn public_material_is_not_withheld() {
    let paths = [
        "/home/a/.ssh/id_rsa.pub",
        "/home/a/.ssh/known_hosts",
        "/home/a/.ssh/config",
        "/home/a/.ssh/authorized_keys",
        "/srv/app/environment.md",
        "/srv/app/env.rs",
        "/var/log/syslog",
        "/etc/nginx/nginx.conf",
        "/srv/app/keyboard.txt",
    ];
    for path in paths {
        assert!(!rules().withheld(path), "{path} should not be withheld");
    }
}

#[test]
fn a_dotdot_path_is_withheld() {
    assert!(rules().withheld("/srv/app/../../etc/shadow"));
    assert!(rules().withheld("a/../b"));
    assert!(rules().withheld("..\\x"));
    assert!(!rules().withheld("/srv/app/..hidden/file"));
}

#[test]
fn extra_globs_add_to_the_built_ins_and_cannot_remove_them() {
    let rules = PathRules::new(&["/srv/app/secrets/**".to_string(), "".to_string(), "   ".to_string()]);
    assert!(rules.withheld("/srv/app/secrets/db/prod.yml"));
    assert!(rules.withheld("/srv/app/.env"));
    assert!(!rules.withheld("/srv/app/public/index.html"));
    let only_blank = PathRules::new(&["".to_string(), " ".to_string()]);
    assert!(!only_blank.withheld("/srv/app/public/index.html"));
    assert!(only_blank.withheld("/srv/app/.env"));
}

#[test]
fn a_withheld_path_never_reads_the_bytes() {
    let huge = vec![0xffu8; MAX_INPUT_BYTES + 1];
    let started = Instant::now();
    let result = redact_file("/srv/app/.env", &huge, &rules());
    assert!(matches!(result, Redaction::Withheld(WithheldReason::SecretPath)));
    assert!(started.elapsed() < Duration::from_millis(200));
}

#[test]
fn an_ordinary_file_is_redacted() {
    let result = redact_file("/srv/app/config.yml", b"db_password: hunter2\nport: 80\n", &rules());
    let Redaction::Clean(redacted) = result else { panic!("expected clean text") };
    assert_eq!(redacted.text, "db_password: [REDACTED:secret_value]\nport: 80\n");
    assert_eq!(redacted.total, 1);
}

#[test]
fn invalid_utf8_nul_and_oversize_are_withheld_with_the_right_reason() {
    assert!(matches!(redact_bytes(&[0x66, 0xff, 0x6f]), Redaction::Withheld(WithheldReason::NotText)));
    assert!(matches!(redact_bytes(b"abc\0def"), Redaction::Withheld(WithheldReason::NotText)));
    assert!(matches!(redact_bytes(&vec![b'a'; MAX_INPUT_BYTES + 1]), Redaction::Withheld(WithheldReason::TooLarge)));
    assert!(matches!(redact_bytes(&vec![b'a'; MAX_INPUT_BYTES]), Redaction::Clean(_)));
}

#[test]
fn a_5_mib_text_is_withheld_quickly() {
    let text = "log line\n".repeat(5 * 1024 * 1024 / 9 + 1);
    let started = Instant::now();
    assert!(matches!(redact_bytes(text.as_bytes()), Redaction::Withheld(WithheldReason::TooLarge)));
    assert!(started.elapsed() < Duration::from_millis(200));
}

#[test]
fn a_png_header_is_withheld_as_not_text() {
    let png = [0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a, 0, 0, 0, 13, b'I', b'H', b'D', b'R'];
    assert!(matches!(redact_bytes(&png), Redaction::Withheld(WithheldReason::NotText)));
}

#[test]
fn crlf_text_is_cleaned_and_keeps_its_line_endings() {
    let Redaction::Clean(redacted) = redact_bytes(b"a\r\nPASSWORD=x1\r\nb\r\n") else { panic!("expected clean text") };
    assert_eq!(redacted.text, "a\r\nPASSWORD=[REDACTED:secret_value]\r\nb\r\n");
}

#[test]
fn empty_input_is_clean_and_empty() {
    let Redaction::Clean(redacted) = redact_bytes(b"") else { panic!("expected clean text") };
    assert_eq!(redacted.text, "");
    assert_eq!(redacted.total, 0);
}

#[test]
fn trailing_separators_do_not_hide_a_secret_name() {
    for path in [
        "/home/u/.env/",
        "/home/u/.env//",
        "/home/u/.ENV///",
        "id_rsa/",
        "C:\\Users\\u\\.env\\",
        "/home/u/.ssh/id_ed25519/",
    ] {
        assert!(rules().withheld(path), "{path} should be withheld");
    }
    for path in ["/home/u/", "/", "//", "", "/home/u/.ssh/", "/home/u/.ssh/known_hosts/"] {
        assert!(!rules().withheld(path), "{path} should not be withheld");
    }
    assert!(rules().withheld("a/../"));
}
