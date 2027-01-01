//! Why a page cannot be read, in words for the agent.

use riggy_domain::reading::Failure;

use super::BANNED;

/// Why a page could not be read.
pub(super) enum Trouble {
    /// It asks in the agent browser too.
    Check,
    /// It lets in only the agent browser, where it could not be read for this reason.
    AgentBrowser(String),
    /// It was asked too often.
    TooOften,
    /// It lets in only the agent browser, and the user wants to read only through a VPN.
    OnlyVpn,
    /// Nobody has got as far as the website.
    NoVpn,
    Failure(Failure),
}

impl Trouble {
    /// A sentence for the agent.
    pub(super) fn told(self, address: &str) -> String {
        const ASKS: &str = "asks for a proof that a human is there";
        match self {
            Self::Check => format!(
                "{address} {ASKS}, in the agent browser too. Show it to the user with `show_page` and the reason `check`, and read it again when they say that it is done."
            ),
            Self::AgentBrowser(reason) => {
                format!("{address} could not be read in the agent browser: {reason}.")
            }
            Self::TooOften | Self::Failure(Failure::TooOften) => format!(
                "{address} could not be read: this website says that it was asked too often. Leave it alone for the next {} minutes, with every other tool, too. Go on without it, and tell the user.",
                BANNED.as_secs() / 60
            ),
            Self::OnlyVpn => format!(
                "{address} could not be read through a VPN. The user wants Riggy to read pages only through a VPN, so it cannot try the agent browser. Tell the user."
            ),
            Self::NoVpn => format!(
                "{address} could not be read, since the user wants Riggy to read pages only through a VPN."
            ),
            Self::Failure(Failure::Refused(status)) => {
                format!("{address} could not be read: HTTP {status}.")
            }
            Self::Failure(
                Failure::Vpn(reason) | Failure::Silent(reason) | Failure::Other(reason),
            ) => format!("{address} could not be read: {reason}."),
        }
    }
}
