use super::*;

fn lock_on(minutes: u64, now: Instant) -> AppLock {
    AppLock::new(LockSettings { enabled: true, idle_minutes: minutes }, now)
}

#[test]
fn the_right_passphrase_matches_and_others_do_not() {
    let verifier = Verifier::new("correct horse");

    assert!(verifier.matches("correct horse"));
    assert!(!verifier.matches("correct horse "));
    assert!(!verifier.matches(""));
}

#[test]
fn the_stored_text_has_no_passphrase_and_differs_per_salt() {
    let (first, second) = (Verifier::new("correct horse"), Verifier::new("correct horse"));

    assert!(!first.text().contains("horse"));
    assert_ne!(first, second);
    assert_eq!(Verifier::parse(first.text()), Some(first));
}

#[test]
fn damaged_stored_text_is_not_a_verifier() {
    for text in ["", "v1", "v1$ab$cd", "v2$ab$cd", "v1$zz$00", "v1$ab$", "garbage"] {
        assert_eq!(Verifier::parse(text), None, "{text}");
    }
    let good = Verifier::new("secret").text().to_string();
    assert_eq!(Verifier::parse(&format!("{good}$extra")), None);
}

#[test]
fn a_new_pin_or_password_must_have_the_minimum_length() {
    assert!(!acceptable_secret("123"));
    assert!(acceptable_secret("1234"));
    assert!(acceptable_secret("ηηηη"));
}

#[test]
fn with_never_the_app_is_locked_at_start_only() {
    let start = Instant::now();
    let mut lock = lock_on(NEVER, start);
    assert!(lock.locked());
    lock.answer(true, start);

    assert!(!lock.tick(start + Duration::from_secs(10 * 86_400)));
}

#[test]
fn it_starts_locked_only_when_turned_on() {
    let now = Instant::now();

    assert!(lock_on(5, now).locked());
    assert!(!AppLock::new(LockSettings::default(), now).locked());
}

#[test]
fn it_locks_after_the_idle_time_and_input_restarts_the_clock() {
    let start = Instant::now();
    let mut lock = lock_on(5, start);
    lock.answer(true, start);
    let minute = Duration::from_secs(60);

    assert!(!lock.tick(start + minute * 4));
    lock.input(start + minute * 4);
    assert!(!lock.tick(start + minute * 8));
    assert!(lock.tick(start + minute * 9));
    assert!(lock.locked());
}

#[test]
fn a_lock_that_is_off_never_locks() {
    let start = Instant::now();
    let mut lock = AppLock::new(LockSettings::default(), start);

    assert!(!lock.tick(start + Duration::from_secs(86_400)));
    lock.lock();
    assert!(!lock.locked());
}

#[test]
fn input_while_locked_does_not_restart_the_idle_time() {
    let start = Instant::now();
    let mut lock = lock_on(1, start);
    lock.input(start + Duration::from_secs(50));
    lock.answer(true, start + Duration::from_secs(50));
    lock.lock();

    lock.input(start + Duration::from_secs(100));
    lock.answer(true, start + Duration::from_secs(100));

    assert!(!lock.locked());
    assert!(!lock.tick(start + Duration::from_secs(150)));
    assert!(lock.tick(start + Duration::from_secs(160)));
}

#[test]
fn a_wrong_passphrase_keeps_it_locked() {
    let now = Instant::now();
    let mut lock = lock_on(5, now);

    assert_eq!(lock.answer(false, now), Unlock::Wrong);
    assert!(lock.locked());
    assert_eq!(lock.answer(true, now), Unlock::Opened);
    assert!(!lock.locked());
}

#[test]
fn the_third_wrong_try_holds_back_the_next_ones_for_longer_each_time() {
    let start = Instant::now();
    let mut lock = lock_on(5, start);
    for _ in 0..2 {
        assert_eq!(lock.answer(false, start), Unlock::Wrong);
        assert_eq!(lock.wait(start), None);
    }

    assert_eq!(lock.answer(false, start), Unlock::Wrong);
    assert_eq!(lock.wait(start), Some(Duration::from_secs(5)));
    // Even the right one is refused while held back.
    assert_eq!(lock.answer(true, start + Duration::from_secs(2)), Unlock::Wait(Duration::from_secs(3)));
    assert!(lock.locked());

    let later = start + Duration::from_secs(5);
    assert_eq!(lock.answer(false, later), Unlock::Wrong);
    assert_eq!(lock.wait(later), Some(Duration::from_secs(10)));
}

#[test]
fn the_hold_back_is_capped() {
    let mut now = Instant::now();
    let mut lock = lock_on(5, now);
    for _ in 0..40 {
        lock.answer(false, now);
        now += Duration::from_secs(61);
    }
    lock.answer(false, now);

    assert_eq!(lock.wait(now), Some(Duration::from_secs(60)));
}

#[test]
fn a_right_passphrase_clears_the_count() {
    let start = Instant::now();
    let mut lock = lock_on(5, start);
    lock.answer(false, start);
    lock.answer(false, start);
    lock.answer(true, start);
    lock.lock();

    assert_eq!(lock.answer(false, start), Unlock::Wrong);
    assert_eq!(lock.wait(start), None);
}

#[test]
fn turning_it_off_opens_the_app_and_turning_it_on_does_not_lock_it() {
    let now = Instant::now();
    let mut lock = lock_on(5, now);

    lock.configure(LockSettings { enabled: false, idle_minutes: 5 }, now);
    assert!(!lock.locked());
    lock.configure(LockSettings { enabled: true, idle_minutes: 5 }, now);
    assert!(!lock.locked());
    assert!(lock.tick(now + Duration::from_secs(300)));
}
