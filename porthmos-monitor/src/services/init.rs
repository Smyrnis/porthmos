#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum InitSystem {
    #[default]
    Systemd,
    OpenRc,
    Runit,
    SysV,
    Procd,
}

impl InitSystem {
    pub const ALL: [Self; 5] = [Self::Systemd, Self::OpenRc, Self::Runit, Self::SysV, Self::Procd];

    pub fn word(self) -> &'static str {
        match self {
            Self::Systemd => "systemd",
            Self::OpenRc => "openrc",
            Self::Runit => "runit",
            Self::SysV => "sysv",
            Self::Procd => "procd",
        }
    }

    pub fn from_word(word: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|init| init.word() == word)
    }
}
