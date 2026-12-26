//! How the daemons look beside the workspaces.

use std::collections::BTreeMap;

use paseo_ui::host_badge::HostBadge;
use paseo_ui::host_icon::Reach;
use paseo_ui::icon::Icon;
use paseo_workspaces::HostId;

#[derive(Debug, Clone, PartialEq)]
pub struct HostLook {
    pub machine: Icon,
    pub reach: Reach,
    /// `None` if the user does not want to see where a workspace is.
    pub badge: Option<HostBadge>,
}

pub type Hosts = BTreeMap<HostId, HostLook>;

pub(crate) type Badges = BTreeMap<HostId, HostBadge>;

pub(crate) fn badges(hosts: &Hosts) -> Badges {
    let badge = |(id, own): (&HostId, &HostLook)| Some((id.clone(), own.badge.clone()?));
    hosts.iter().filter_map(badge).collect()
}
