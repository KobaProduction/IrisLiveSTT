//! Git-derived three-component release identity, independent of OS and GitHub.
//! Stable `vX.Y.N` is immutable; rolling Nightly displays `Nightly X.Y.N`.
use std::str::FromStr;

pub const MAX_ANDROID_VERSION_CODE: u32 = 2_100_000_000;
pub const DEFAULT_ANDROID_VERSION_CODE_BASE: u32 = 0;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd)]
pub struct Version {
    pub major: u16,
    pub minor: u16,
    pub patch: u16,
}

impl FromStr for Version {
    type Err = &'static str;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        let mut parts = value.split('.');
        let (Some(major), Some(minor), Some(patch), None) =
            (parts.next(), parts.next(), parts.next(), parts.next())
        else {
            return Err("Expected X.Y.Z version");
        };
        if !valid_decimal(major) || !valid_decimal(minor) || !valid_decimal(patch) {
            return Err("Version must contain canonical decimal numbers");
        }
        let major: u16 = major.parse().map_err(|_| "Version major exceeds u16")?;
        let minor: u16 = minor.parse().map_err(|_| "Version minor exceeds u16")?;
        let patch: u16 = patch.parse().map_err(|_| "Version patch exceeds u16")?;
        if major > 2099 || minor > 999 || patch > 999 {
            return Err("Version outside the supported bound");
        }
        Ok(Self {
            major,
            minor,
            patch,
        })
    }
}

impl std::fmt::Display for Version {
    fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(out, "{}.{}.{}", self.major, self.minor, self.patch)
    }
}

fn valid_decimal(value: &str) -> bool {
    !value.is_empty()
        && (value == "0" || !value.starts_with('0'))
        && value.bytes().all(|byte| byte.is_ascii_digit())
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Channel {
    Stable,
    Nightly,
}

impl Channel {
    #[must_use]
    pub const fn tag(self) -> &'static str {
        match self {
            Self::Stable => "stable", // Actual release tag is vX.Y.Z.
            Self::Nightly => "nightly",
        }
    }

    #[must_use]
    pub const fn as_str(self) -> &'static str {
        self.tag()
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Build {
    pub version: Version,
    pub channel: Channel,
    pub sequence: u32,
    pub revision: u32,
    pub android_version_code: u32,
}

impl Build {
    /// Constructs a channel-specific signed-build identity.
    ///
    /// # Errors
    /// Returns an error when the revision, sequence or Android version code
    /// is outside the supported upgrade policy.
    pub fn new(
        version: Version,
        channel: Channel,
        sequence: u32,
        revision: u32,
        code_base: u32,
    ) -> Result<Self, &'static str> {
        if sequence == 0
            || u32::from(version.patch) != sequence
            || (channel == Channel::Nightly && revision != sequence)
            || (channel == Channel::Stable && revision != 0)
        {
            return Err("Invalid release revision or sequence");
        }
        let offset = sequence.checked_mul(2).ok_or("Version code overflow")?;
        let flag = u32::from(channel == Channel::Stable);
        let code = code_base
            .checked_add(offset)
            .and_then(|n| n.checked_add(flag))
            .ok_or("Version code overflow")?;
        if code > MAX_ANDROID_VERSION_CODE {
            return Err("Version code exceeds Android limit");
        }
        Ok(Self {
            version,
            channel,
            sequence,
            revision,
            android_version_code: code,
        })
    }

    #[must_use]
    pub fn release_tag(self) -> String {
        match self.channel {
            Channel::Stable => format!("v{}", self.version),
            Channel::Nightly => "nightly".to_owned(),
        }
    }

    #[must_use]
    pub fn display(self) -> String {
        match self.channel {
            Channel::Stable => format!("{} · Stable", self.version),
            Channel::Nightly => format!("Nightly {}", self.version),
        }
    }

    /// Separate Android package identities allow both release channels
    /// to be installed independently.
    #[must_use]
    pub const fn package_id(self, core: bool) -> &'static str {
        match (self.channel, core) {
            (Channel::Stable, false) => "dev.tinyasr.app",
            (Channel::Stable, true) => "dev.tinyasr.app.core",
            (Channel::Nightly, false) => "dev.tinyasr.app.nightly",
            (Channel::Nightly, true) => "dev.tinyasr.app.nightly.core",
        }
    }

    /// An installed build may update only within its channel and package ID.
    #[must_use]
    pub fn newer_than(self, installed: Self) -> bool {
        if self.channel != installed.channel
            || self.android_version_code <= installed.android_version_code
            || self.version < installed.version
        {
            return false;
        }
        match self.channel {
            Channel::Stable => self.version > installed.version,
            Channel::Nightly => self.sequence > installed.sequence,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exact_three_component_versions_only() -> Result<(), &'static str> {
        assert_eq!(
            "0.1.1".parse::<Version>()?,
            Version {
                major: 0,
                minor: 1,
                patch: 1
            }
        );
        for invalid in ["0.1", "0.1.1.2", "v0.1.1", "00.1.1", "0.01.1", "0.1.01", ""] {
            assert!(invalid.parse::<Version>().is_err(), "{invalid}");
        }
        Ok(())
    }

    #[test]
    fn stable_and_nightly_share_version_with_distinct_tags() -> Result<(), &'static str> {
        let version = "0.1.1".parse()?;
        let nightly = Build::new(version, Channel::Nightly, 1, 1, 0)?;
        let stable = Build::new(version, Channel::Stable, 1, 0, 0)?;
        assert_eq!(nightly.display(), "Nightly 0.1.1");
        assert_eq!(stable.display(), "0.1.1 · Stable");
        assert_eq!(nightly.release_tag(), "nightly");
        assert_eq!(stable.release_tag(), "v0.1.1");
        assert_eq!(nightly.android_version_code, 2);
        assert_eq!(stable.android_version_code, 3);
        Ok(())
    }

    #[test]
    fn next_commit_moves_both_channels_forward() -> Result<(), &'static str> {
        let old = Build::new("0.1.1".parse()?, Channel::Nightly, 1, 1, 0)?;
        let next = Build::new("0.1.2".parse()?, Channel::Nightly, 2, 2, 0)?;
        assert!(next.newer_than(old));
        assert!(!old.newer_than(next));
        let stable = Build::new("0.1.2".parse()?, Channel::Stable, 2, 0, 0)?;
        assert!(!stable.newer_than(old));
        assert!(!next.newer_than(stable));
        Ok(())
    }

    #[test]
    fn invalid_revision_and_sequence_are_rejected() -> Result<(), &'static str> {
        let version = "0.1.1".parse()?;
        assert!(Build::new(version, Channel::Nightly, 0, 1, 0).is_err());
        assert!(Build::new(version, Channel::Nightly, 1, 2, 0).is_err());
        assert!(Build::new(version, Channel::Nightly, 2, 2, 0).is_err());
        assert!(Build::new(version, Channel::Stable, 1, 1, 0).is_err());
        Ok(())
    }
}
