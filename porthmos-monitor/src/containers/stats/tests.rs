use super::*;

#[test]
fn stats_are_asked_once_with_full_ids_and_sudo_when_needed() {
    let direct = stats_command(Privilege::Direct);
    assert!(direct.starts_with("docker stats --no-stream --no-trunc --format "), "{direct}");
    assert!(stats_command(Privilege::Sudo).starts_with("sudo -n docker stats "));
}

#[test]
fn each_row_gives_cpu_and_memory_and_bad_rows_are_dropped() {
    let output = b"abc123\t0.51%\t12.5MiB / 15.4GiB\t0.08%\nnonsense\nabc\t--\t--\t--\n";

    assert_eq!(
        parse_stats(output),
        [ContainerStat {
            id: ContainerRef::new("abc123").unwrap(),
            cpu: "0.51%".to_string(),
            memory: "12.5MiB".to_string(),
            memory_limit: "15.4GiB".to_string(),
            memory_share: "0.08%".to_string(),
        }]
    );
}
