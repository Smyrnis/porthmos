use serde_json::json;

use super::*;
use crate::tools::testing::{PROBE, answering, run, with_processes};

fn count(text: &str) -> usize {
    text.lines().count()
}

#[tokio::test]
async fn get_server_info_reports_host_name_and_os() {
    let runner = answering(PROBE);

    let output = run(&GetServerInfo, &runner, json!({})).await.unwrap();

    assert_eq!(
        output.text,
        "hostname: web-01\nos: Debian GNU/Linux 12 (bookworm)\nkernel: 6.1.0-18-amd64\nuptime_seconds: 351735\ncpu_cores: 2\n"
    );
    assert_eq!((output.status, output.truncated, output.stderr.as_str()), (Some(0), false, ""));
    assert_eq!(runner.calls(), 1);
    assert_eq!(runner.shells(), ["sh -s"]);
}

#[tokio::test]
async fn get_system_metrics_reports_memory_load_and_disks() {
    let runner = answering(PROBE);

    let output = run(&GetSystemMetrics, &runner, json!({})).await.unwrap();

    let lines: Vec<&str> = output.text.lines().collect();
    assert_eq!(lines[0], "load_average: 0.52 0.58 0.59");
    assert_eq!(lines[1], format!("memory_total_bytes: {}", 4028124u64 * 1024));
    assert_eq!(lines[2], format!("memory_available_bytes: {}", 2500000u64 * 1024));
    assert_eq!(lines[3], format!("swap_total_bytes: {}", 1048572u64 * 1024));
    assert_eq!(lines[4], format!("swap_free_bytes: {}", 1000572u64 * 1024));
    assert_eq!(
        lines[5],
        format!("disk: mount=/ device=/dev/vda1 used_bytes={} total_bytes={}", 12345678u64 * 1024, 41151808u64 * 1024)
    );
    assert_eq!(lines.len(), 7, "{}", output.text);
    assert!(output.text.contains("mount=/boot/efi"));
    assert_eq!(runner.calls(), 1);
}

#[tokio::test]
async fn list_processes_honours_limit_and_never_exceeds_200() {
    let runner = answering(with_processes(250));

    let few = run(&ListProcesses, &runner, json!({"limit": 3})).await.unwrap();
    assert_eq!(count(&few.text), 3);
    assert!(few.truncated);
    assert!(few.text.starts_with("pid=250 user=alice "), "{}", few.text);
    assert!(few.text.lines().next().unwrap().contains("name=worker250 command=worker-250 --flag"));

    let most = run(&ListProcesses, &runner, json!({"limit": 200})).await.unwrap();
    assert_eq!(count(&most.text), 200);
    assert!(most.truncated);

    let default = run(&ListProcesses, &runner, json!({})).await.unwrap();
    assert_eq!(count(&default.text), 50);

    for refused in
        [json!({"limit": 201}), json!({"limit": 0}), json!({"limit": -1}), json!({"limit": "5"}), json!({"limit": 1.5})]
    {
        assert_eq!(ListProcesses.preview(&refused).unwrap_err(), ArgumentError::Invalid("limit".to_string()));
        assert_eq!(
            super::super::testing::failure(run(&ListProcesses, &runner, refused).await),
            "the arguments are not valid"
        );
    }
    assert_eq!(runner.calls(), 3);
}

#[tokio::test]
async fn list_processes_is_not_truncated_when_everything_fits() {
    let runner = answering(PROBE);

    let output = run(&ListProcesses, &runner, json!({})).await.unwrap();

    assert_eq!(count(&output.text), 3);
    assert!(!output.truncated);
}
