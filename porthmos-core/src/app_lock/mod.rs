//! The app lock: when it is on, the window asks for a PIN or password at start and after the idle timeout.
//! Only logic lives here; the screen is in `porthmos-gui` and the verifier sits in the system keyring.

use std::{
    collections::hash_map::RandomState,
    hash::{BuildHasher, Hasher},
    time::{Duration, Instant},
};

use sha2::{Digest, Sha256};

/// Keyring account holding the verifier (never the passphrase itself).
pub const ACCOUNT: &str = "applock:verifier";
/// 0 means never: the app is only locked at start.
pub const NEVER: u64 = 0;
pub const DEFAULT_IDLE_MINUTES: u64 = 30;
pub const IDLE_MINUTES_RANGE: std::ops::RangeInclusive<u64> = 0..=1440;
pub const MIN_SECRET_CHARS: usize = 4;

const VERSION: &str = "v1";
const ROUNDS: u32 = 100_000;
const SALT_BYTES: usize = 16;
const FREE_ATTEMPTS: u32 = 3;
const DELAY_STEP: Duration = Duration::from_secs(5);
const DELAY_CAP: Duration = Duration::from_secs(60);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LockSettings {
    pub enabled: bool,
    pub idle_minutes: u64,
}

impl Default for LockSettings {
    fn default() -> Self {
        Self { enabled: false, idle_minutes: DEFAULT_IDLE_MINUTES }
    }
}

/// What is stored for a passphrase: `v1$salt$hash` (hex), a salted and repeated SHA-256.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Verifier(String);

impl Verifier {
    pub fn new(secret: &str) -> Self {
        let salt = random_salt();
        let hash = digest(&salt, secret);
        Self(format!("{VERSION}${}${}", hex(&salt), hex(&hash)))
    }

    pub fn parse(text: &str) -> Option<Self> {
        let mut parts = text.split('$');
        let (version, salt, hash) = (parts.next()?, parts.next()?, parts.next()?);
        let valid = version == VERSION && unhex(salt).is_some() && unhex(hash).is_some_and(|hash| hash.len() == 32);
        (valid && parts.next().is_none()).then(|| Self(text.to_string()))
    }

    pub fn text(&self) -> &str {
        &self.0
    }

    pub fn matches(&self, secret: &str) -> bool {
        let mut parts = self.0.split('$').skip(1);
        let (Some(salt), Some(hash)) = (parts.next().and_then(unhex), parts.next().and_then(unhex)) else {
            return false;
        };
        let given = digest(&salt, secret);
        // Compares every byte so the time taken does not say how many were right.
        given.iter().zip(&hash).fold(given.len() ^ hash.len(), |diff, (a, b)| diff | usize::from(a ^ b)) == 0
    }
}

fn digest(salt: &[u8], secret: &str) -> [u8; 32] {
    let mut hash: [u8; 32] = Sha256::new().chain_update(salt).chain_update(secret).finalize().into();
    for _ in 1..ROUNDS {
        hash = Sha256::new().chain_update(hash).chain_update(salt).chain_update(secret).finalize().into();
    }
    hash
}

// A salt only has to differ between installs; std's per-process random hash keys are enough.
fn random_salt() -> Vec<u8> {
    let mut salt = Vec::with_capacity(SALT_BYTES);
    while salt.len() < SALT_BYTES {
        let mut hasher = RandomState::new().build_hasher();
        hasher.write_u128(std::time::UNIX_EPOCH.elapsed().map_or(0, |time| time.as_nanos()));
        salt.extend(hasher.finish().to_le_bytes());
    }
    salt.truncate(SALT_BYTES);
    salt
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn unhex(text: &str) -> Option<Vec<u8>> {
    if text.is_empty() || !text.len().is_multiple_of(2) || !text.is_ascii() {
        return None;
    }
    (0..text.len()).step_by(2).map(|at| u8::from_str_radix(&text[at..at + 2], 16).ok()).collect()
}

/// Whether a new passphrase is long enough to be set.
pub fn acceptable_secret(secret: &str) -> bool {
    secret.chars().count() >= MIN_SECRET_CHARS
}

/// What a try at unlocking led to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unlock {
    Opened,
    Wrong,
    /// Too many wrong tries: nothing is checked until this long has passed.
    Wait(Duration),
}

/// The lock itself: locked or not, the idle clock and the wrong-attempt limit.
#[derive(Debug, Clone)]
pub struct AppLock {
    enabled: bool,
    locked: bool,
    timeout: Duration,
    last_input: Instant,
    failures: u32,
    blocked_until: Option<Instant>,
}

impl AppLock {
    /// A lock that starts locked when it is turned on.
    pub fn new(settings: LockSettings, now: Instant) -> Self {
        Self {
            enabled: settings.enabled,
            locked: settings.enabled,
            timeout: Duration::from_secs(settings.idle_minutes * 60),
            last_input: now,
            failures: 0,
            blocked_until: None,
        }
    }

    pub fn locked(&self) -> bool {
        self.locked
    }

    pub fn enabled(&self) -> bool {
        self.enabled
    }

    /// Applies a changed setting; turning it off opens the app, turning it on does not lock it at once.
    pub fn configure(&mut self, settings: LockSettings, now: Instant) {
        self.enabled = settings.enabled;
        self.timeout = Duration::from_secs(settings.idle_minutes * 60);
        self.locked &= settings.enabled;
        self.last_input = now;
    }

    /// Keyboard or mouse input: restarts the idle time. Input while locked counts for nothing.
    pub fn input(&mut self, now: Instant) {
        if !self.locked {
            self.last_input = now;
        }
    }

    /// Locks the app when it has been idle for the timeout. Returns whether it just locked.
    pub fn tick(&mut self, now: Instant) -> bool {
        let idle = !self.timeout.is_zero() && now.saturating_duration_since(self.last_input) >= self.timeout;
        let lock = self.enabled && !self.locked && idle;
        self.locked |= lock;
        lock
    }

    pub fn lock(&mut self) {
        self.locked = self.enabled;
    }

    /// How long until the next try is allowed, if one is being held back.
    pub fn wait(&self, now: Instant) -> Option<Duration> {
        self.blocked_until.map(|until| until.saturating_duration_since(now)).filter(|left| !left.is_zero())
    }

    /// Records the result of checking a passphrase that was given at `now`.
    pub fn answer(&mut self, correct: bool, now: Instant) -> Unlock {
        if let Some(left) = self.wait(now) {
            return Unlock::Wait(left);
        }
        if correct {
            self.locked = false;
            self.failures = 0;
            self.blocked_until = None;
            self.last_input = now;
            return Unlock::Opened;
        }
        self.failures += 1;
        if self.failures >= FREE_ATTEMPTS {
            let delay = (DELAY_STEP * (self.failures - FREE_ATTEMPTS + 1)).min(DELAY_CAP);
            self.blocked_until = Some(now + delay);
        }
        Unlock::Wrong
    }
}

#[cfg(test)]
mod tests;
