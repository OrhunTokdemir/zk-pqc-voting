// SPDX-License-Identifier: MIT OR Apache-2.0

//! Network profiles (task.md §3.8). `anvil` and `arlocal` are local; the others reach real networks.

use core::fmt;
use core::str::FromStr;

use serde::{Deserialize, Serialize};

/// Ethereum profile (`ETH_PROFILE`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum EthProfile {
    Anvil,
    AnvilFork,
    Sepolia,
    Mainnet,
}

impl EthProfile {
    pub const ALL: [Self; 4] = [Self::Anvil, Self::AnvilFork, Self::Sepolia, Self::Mainnet];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Anvil => "anvil",
            Self::AnvilFork => "anvil-fork",
            Self::Sepolia => "sepolia",
            Self::Mainnet => "mainnet",
        }
    }

    /// Allowed in CI and tests (no network, no funds).
    pub const fn is_local(self) -> bool {
        matches!(self, Self::Anvil)
    }

    /// Chain ids a manifest may name for this profile (a fork keeps the forked chain's id).
    pub fn allowed_chain_ids(self) -> &'static [u64] {
        match self {
            Self::Anvil => &[31_337],
            Self::AnvilFork => &[11_155_111, 1],
            Self::Sepolia => &[11_155_111],
            Self::Mainnet => &[1],
        }
    }
}

/// Arweave profile (`ARWEAVE_PROFILE`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ArweaveProfile {
    Arlocal,
    TurboDev,
    ArweaveMainnet,
}

impl ArweaveProfile {
    pub const ALL: [Self; 3] = [Self::Arlocal, Self::TurboDev, Self::ArweaveMainnet];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Arlocal => "arlocal",
            Self::TurboDev => "turbo-dev",
            Self::ArweaveMainnet => "arweave-mainnet",
        }
    }

    pub const fn is_local(self) -> bool {
        matches!(self, Self::Arlocal)
    }
}

/// An unknown profile name.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("unknown {kind} profile (expected one of: {expected})")]
pub struct UnknownProfile {
    pub kind: &'static str,
    pub expected: &'static str,
}

impl FromStr for EthProfile {
    type Err = UnknownProfile;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Self::ALL
            .into_iter()
            .find(|p| p.as_str() == s)
            .ok_or(UnknownProfile {
                kind: "Ethereum",
                expected: "anvil, anvil-fork, sepolia, mainnet",
            })
    }
}

impl FromStr for ArweaveProfile {
    type Err = UnknownProfile;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Self::ALL
            .into_iter()
            .find(|p| p.as_str() == s)
            .ok_or(UnknownProfile {
                kind: "Arweave",
                expected: "arlocal, turbo-dev, arweave-mainnet",
            })
    }
}

impl fmt::Display for EthProfile {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl fmt::Display for ArweaveProfile {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_round_trip() {
        for p in EthProfile::ALL {
            assert_eq!(p.as_str().parse::<EthProfile>().unwrap(), p);
            assert_eq!(
                serde_json::to_string(&p).unwrap(),
                format!("\"{}\"", p.as_str())
            );
        }
        for p in ArweaveProfile::ALL {
            assert_eq!(p.as_str().parse::<ArweaveProfile>().unwrap(), p);
            assert_eq!(
                serde_json::to_string(&p).unwrap(),
                format!("\"{}\"", p.as_str())
            );
        }
        assert!("Anvil".parse::<EthProfile>().is_err());
        assert!("arweave".parse::<ArweaveProfile>().is_err());
    }
}
