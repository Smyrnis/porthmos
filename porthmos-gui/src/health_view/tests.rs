use porthmos_core::{Cpu, Disk, HealthProcess, HealthSnapshot, Host, Interface, MonitorState};

use super::*;

pub(crate) fn process(pid: u32) -> HealthProcess {
    HealthProcess {
        pid,
        uid: 1000,
        user: Some("mine".to_string()),
        name: format!("proc{pid}"),
        command: format!("/usr/bin/proc{pid} --flag"),
        cpu_percent: Some(pid as f32 / 10.0),
        memory_percent: 1.5,
        nice: 0,
    }
}

pub(crate) fn snapshot(pids: &[u32]) -> HealthSnapshot {
    HealthSnapshot {
        host: Host::default(),
        cpu: Cpu::default(),
        load: None,
        memory: None,
        disks: Vec::new(),
        interfaces: Vec::new(),
        processes: pids.iter().copied().map(process).collect(),
        uid: 1000,
        problems: Vec::new(),
    }
}

#[test]
fn percent_and_uptime_text_cover_unknown_zero_and_huge_values() {
    assert_eq!(percent_text(None), "\u{2026}");
    assert_eq!(percent_text(Some(f32::NAN)), "\u{2026}");
    assert_eq!(percent_text(Some(-3.0)), "\u{2026}");
    assert_eq!(percent_text(Some(f32::INFINITY)), "\u{2026}");
    assert_eq!(percent_text(Some(0.0)), "0.0%");
    assert_eq!(percent_text(Some(3.46)), "3.5%");
    assert_eq!(percent_text(Some(12.34)), "12%");
    assert_eq!(percent_text(Some(100.0)), "100%");
    assert_eq!(percent_text(Some(1.0e9)), "1000000000%");

    assert_eq!(uptime_text(0), "0m");
    assert_eq!(uptime_text(59), "0m");
    assert_eq!(uptime_text(60 * 42), "42m");
    assert_eq!(uptime_text(3600 * 5 + 60 * 12), "5h 12m");
    assert_eq!(uptime_text(86_400 * 3 + 3600 * 4 + 60), "3d 4h");
    assert!(uptime_text(u64::MAX).ends_with('h'));
}

#[test]
fn the_state_keeps_the_filter_and_sort_across_snapshots_and_clears_selection_when_the_process_disappears() {
    let mut state = HealthState { filter: "nginx".to_string(), sort: ProcessSort::Memory, ..HealthState::default() };
    state.begin(3);
    state.selected = Some(20);

    state.apply(3, MonitorState::Snapshot(Box::new(snapshot(&[10, 20]))));
    assert_eq!(state.selected, Some(20));
    state.apply(3, MonitorState::Snapshot(Box::new(snapshot(&[10, 30]))));

    assert_eq!(state.selected, None);
    assert_eq!((state.filter.as_str(), state.sort), ("nginx", ProcessSort::Memory));
    assert!(matches!(&state.state, Some(MonitorState::Snapshot(snapshot)) if snapshot.processes.len() == 2));
}

#[test]
fn events_for_another_session_are_ignored_and_clear_resets_everything_but_the_view_settings() {
    let mut state = HealthState { filter: "x".to_string(), ..HealthState::default() };
    state.begin(3);

    state.apply(4, MonitorState::Snapshot(Box::new(snapshot(&[1]))));
    assert!(state.state.is_none());
    state.apply(3, MonitorState::Snapshot(Box::new(snapshot(&[1]))));
    state.selected = Some(1);
    state.clear();

    assert_eq!((state.session, state.selected), (None, None));
    assert!(state.state.is_none());
    assert_eq!(state.filter, "x");
}

#[test]
fn a_failure_keeps_the_last_snapshot_flags_failing_and_a_later_snapshot_recovers() {
    let mut state = HealthState::default();
    state.begin(3);
    assert!(!state.failing() && state.snapshot().is_none());

    state.apply(3, MonitorState::Snapshot(Box::new(snapshot(&[10, 20]))));
    state.selected = Some(20);
    state.apply(3, MonitorState::Failing("down".into()));
    assert!(state.failing());
    assert_eq!(state.snapshot().map(|snapshot| snapshot.processes.len()), Some(2));
    assert_eq!(state.selected, Some(20));

    state.apply(3, MonitorState::Failing("still down".into()));
    assert_eq!(state.snapshot().map(|snapshot| snapshot.processes.len()), Some(2));

    state.apply(3, MonitorState::Snapshot(Box::new(snapshot(&[10]))));
    assert!(!state.failing());
    assert_eq!(state.snapshot().map(|snapshot| snapshot.processes.len()), Some(1));
    assert_eq!(state.selected, None);
}

#[test]
fn a_failure_with_no_snapshot_has_nothing_to_show_and_unavailable_drops_the_kept_one() {
    let mut state = HealthState::default();
    state.begin(3);
    state.apply(3, MonitorState::Failing("down".into()));
    assert!(state.failing() && state.snapshot().is_none());

    state.apply(3, MonitorState::Snapshot(Box::new(snapshot(&[1]))));
    state.apply(3, MonitorState::Failing("down".into()));
    state.apply(3, MonitorState::Unavailable("nope".into()));
    assert!(!state.failing() && state.snapshot().is_none());
}

#[test]
fn clear_and_begin_forget_the_kept_snapshot() {
    let mut state = HealthState::default();
    state.begin(3);
    state.apply(3, MonitorState::Snapshot(Box::new(snapshot(&[1]))));
    state.apply(3, MonitorState::Failing("down".into()));

    state.begin(4);
    state.apply(4, MonitorState::Failing("down".into()));
    assert!(state.snapshot().is_none());
    state.clear();
    assert!(state.state.is_none());
}

#[test]
fn readings_are_kept_up_to_a_limit_and_forgotten_with_the_session() {
    let mut state = HealthState::default();
    state.begin(3);
    for _ in 0..HISTORY + 5 {
        state.apply(3, MonitorState::Snapshot(Box::new(snapshot(&[1]))));
    }
    assert_eq!(state.history.len(), HISTORY);

    state.apply(3, MonitorState::Failing("no".into()));
    assert_eq!(state.history.len(), HISTORY);

    state.begin(4);
    assert!(state.history.is_empty());
}

#[test]
fn a_reading_without_network_rates_is_unknown_rather_than_zero() {
    let mut taken = snapshot(&[]);
    taken.interfaces.clear();

    assert_eq!(sample(&taken, std::time::Instant::now()).network, None);
}

fn disk(mount: &str, total: u64, used: u64) -> Disk {
    Disk { mount: mount.into(), device: "dev".into(), total, used }
}

fn interface(name: &str, down: Option<u64>, up: Option<u64>) -> Interface {
    Interface { name: name.into(), rx_per_second: down, tx_per_second: up }
}

#[test]
fn a_full_disk_and_failed_services_are_the_only_warnings() {
    let mut snapshot = snapshot(&[1]);
    snapshot.disks = vec![disk("/", 1000, 100), disk("/data", 1000, 900), disk("/empty", 0, 0)];
    assert_eq!(warnings(&snapshot, 0), vec![Warning::DiskFull { mount: "/data".into(), used: 900, total: 1000 }]);
    assert_eq!(warnings(&snapshot, 2).last(), Some(&Warning::FailedServices(2)));
    snapshot.disks.clear();
    assert!(warnings(&snapshot, 0).is_empty());
}

#[test]
fn kernel_threads_are_the_bracketed_commands() {
    let mut kernel = process(2);
    kernel.command = "[kworker/0:1]".into();
    let mut user = process(3);
    user.command = "sshd: tester [priv]".into();
    assert!(is_kernel_thread(&kernel));
    assert!(!is_kernel_thread(&user));
}

#[test]
fn empty_mounts_and_idle_interfaces_hide_until_asked_for() {
    let disks = [disk("/", 100, 10), disk("/sys", 0, 0), disk("/proc", 0, 0)];
    let (shown, hidden) = disks_shown(&disks, false);
    assert_eq!((shown.len(), hidden), (1, 2));
    let (shown, hidden) = disks_shown(&disks, true);
    assert_eq!((shown.len(), hidden), (3, 0));

    let interfaces =
        [interface("lo", Some(5), Some(5)), interface("eth0", Some(0), None), interface("eth1", None, None)];
    let (shown, hidden) = interfaces_shown(&interfaces, false);
    assert_eq!((shown.len(), hidden), (1, 2));
    assert_eq!(interfaces_shown(&interfaces, true).0.len(), 3);
}

#[test]
fn an_ended_process_leaves_the_list_and_the_selection_at_once() {
    let mut state = HealthState::default();
    state.begin(3);
    state.apply(3, MonitorState::Snapshot(Box::new(snapshot(&[10, 20]))));
    state.selected = Some(20);
    state.forget(4, 20);
    assert_eq!(state.snapshot().unwrap().processes.len(), 2);
    state.forget(3, 20);
    assert_eq!(state.snapshot().unwrap().processes.len(), 1);
    assert_eq!(state.selected, None);
}

#[test]
fn each_reveal_flips_only_its_own_flag() {
    let mut state = HealthState::default();
    state.toggle(Reveal::KernelThreads);
    assert!(state.show_kernel && !state.show_idle && !state.show_empty_mounts);
    state.toggle(Reveal::KernelThreads);
    assert!(!state.show_kernel);
}
