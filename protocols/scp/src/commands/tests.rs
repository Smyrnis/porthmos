use porthmos_vfs::VfsPath;

use super::*;

#[test]
fn scp_transfers_quote_the_path_after_a_double_dash() {
    assert_eq!(scp_source(&VfsPath::new("/f")), "scp -f -- '/f'");
    assert_eq!(scp_sink(&VfsPath::new("/f")), ": > '/f' && scp -t -- '/f'");
}

#[test]
fn the_probe_marks_a_working_shell() {
    assert!(PROBE.starts_with("printf 'porthmos"));
}
