//! The machine's name, and what sort of machine it is. Clients show both.

use std::time::Duration;

use tokio::process::Command;

use crate::adapters::starting::output_of;

const PROBE_LIMIT: Duration = Duration::from_millis(1_500);

async fn output(program: &str, args: &[&str]) -> Option<String> {
    let run = output_of(Command::new(program).args(args).kill_on_drop(true));
    let output = tokio::time::timeout(PROBE_LIMIT, run).await.ok()?.ok()?;
    let text = String::from_utf8(output.stdout).ok()?.trim().to_owned();
    (output.status.success() && !text.is_empty()).then_some(text)
}

/// The name and version of the operating system's core.
pub async fn system() -> Option<String> {
    output("uname", &["-sr"]).await
}

/// How many programs wanted to run in the last 1, 5 and 15 minutes.
pub async fn load() -> Option<String> {
    let text = if cfg!(target_os = "macos") {
        output("/usr/sbin/sysctl", &["-n", "vm.loadavg"]).await?
    } else {
        std::fs::read_to_string("/proc/loadavg").ok()?
    };
    let words = text.trim_start_matches('{').split_whitespace();
    let loads: Vec<_> = words.take(3).collect();
    Some(loads.join(", "))
}

/// All of the machine's memory, in bytes.
pub async fn memory() -> Option<u64> {
    if cfg!(target_os = "macos") {
        let bytes = output("/usr/sbin/sysctl", &["-n", "hw.memsize"]).await?;
        return bytes.parse().ok();
    }
    let facts = std::fs::read_to_string("/proc/meminfo").ok()?;
    let total = facts
        .lines()
        .find_map(|line| line.strip_prefix("MemTotal:"))?;
    kibibytes(total.trim().strip_suffix("kB")?)
}

/// The memory that the daemon uses, in bytes.
pub async fn memory_used() -> Option<u64> {
    let id = std::process::id().to_string();
    kibibytes(&output("ps", &["-o", "rss=", "-p", &id]).await?)
}

/// The free and the whole space of the disk that a folder is on, in bytes.
pub async fn disk(folder: &std::path::Path) -> Option<(u64, u64)> {
    disk_space(&output("df", &["-Pk", folder.to_str()?]).await?)
}

/// Reads the last line of `df -Pk`. Its first and last column can have spaces.
fn disk_space(df: &str) -> Option<(u64, u64)> {
    let words: Vec<_> = df.lines().last()?.split_whitespace().collect();
    let used = words.iter().position(|word| word.ends_with('%'))?;
    let column = |back| kibibytes(words.get(used.checked_sub(back)?)?);
    Some((column(1)?, column(3)?))
}

fn kibibytes(text: &str) -> Option<u64> {
    text.trim().parse::<u64>().ok()?.checked_mul(1024)
}

/// The versions of these programs, as they tell them.
pub async fn tools<const N: usize>(names: [&'static str; N]) -> [(&'static str, String); N] {
    let versions = names.map(|name| async move {
        let version = output(name, &["--version"]).await;
        let version = version.unwrap_or_else(|| "error: it did not tell its version".into());
        (name, version.lines().next().unwrap_or_default().to_owned())
    });
    let versions = futures_util::future::join_all(versions).await;
    // There is one version for each name.
    versions
        .try_into()
        .unwrap_or_else(|_| names.map(|name| (name, String::new())))
}

/// On a Mac, the name the user gave it. The network name can be "UNKNOWN" there.
pub async fn host_name() -> String {
    let name = if cfg!(target_os = "macos") {
        output("/usr/sbin/scutil", &["--get", "ComputerName"]).await
    } else {
        std::fs::read_to_string("/proc/sys/kernel/hostname")
            .ok()
            .map(|name| name.trim().into())
    };
    name.unwrap_or_else(|| "localhost".into())
}

pub async fn kind() -> Option<&'static str> {
    if cfg!(target_os = "macos") {
        mac_kind().await
    } else {
        linux_kind()
    }
}

async fn mac_kind() -> Option<&'static str> {
    // Apple silicon can give a generic model in the first place and the product name in the second.
    let places: [&[&str]; 2] = [
        &["-rd1", "-c", "IOPlatformExpertDevice"],
        &[
            "-r",
            "-c",
            "IOPlatformDevice",
            "-k",
            "product-name",
            "-d",
            "1",
        ],
    ];
    for args in places {
        let found = output("/usr/sbin/ioreg", args).await;
        if let Some(kind) = found
            .as_deref()
            .and_then(product_name)
            .and_then(classify_mac)
        {
            return Some(kind);
        }
    }
    classify_mac(&output("/usr/sbin/sysctl", &["-n", "hw.model"]).await?)
}

/// Finds `"product-name" = <"Mac mini">` in the output of `ioreg`, or the model without one.
fn product_name(ioreg: &str) -> Option<&str> {
    ["\"product-name\"", "\"model\""].iter().find_map(|key| {
        let value = ioreg.split_once(key)?.1.trim_start().strip_prefix('=')?;
        value
            .trim_start()
            .strip_prefix("<\"")?
            .split_once("\">")
            .map(|(name, _)| name)
    })
}

fn classify_mac(model: &str) -> Option<&'static str> {
    let model = model.to_lowercase().replace(' ', "");
    let kinds = [
        ("macbook", "laptop"),
        ("macmini", "mini"),
        ("imac", "desktop"),
        ("macstudio", "workstation"),
        ("macpro", "workstation"),
    ];
    kinds
        .iter()
        .find(|(name, _)| model.contains(name))
        .map(|(_, kind)| *kind)
}

#[derive(Default)]
struct LinuxFacts {
    container: bool,
    kernel: String,
    board: String,
    firmware: String,
    chassis: String,
}

fn linux_kind() -> Option<&'static str> {
    let read = |path: &str| {
        let text = std::fs::read_to_string(path).unwrap_or_default();
        text.replace('\0', "").trim().to_lowercase()
    };
    let dmi = |name: &str| read(&format!("/sys/class/dmi/id/{name}"));
    classify_linux(&LinuxFacts {
        container: ["/.dockerenv", "/run/.containerenv"]
            .iter()
            .any(|path| std::path::Path::new(path).exists()),
        kernel: read("/proc/version"),
        board: read("/proc/device-tree/model"),
        firmware: ["sys_vendor", "product_name", "bios_vendor", "board_vendor"]
            .map(dmi)
            .join(" "),
        chassis: dmi("chassis_type"),
    })
}

const BOARDS: [&str; 9] = [
    "raspberry pi",
    "orange pi",
    "banana pi",
    "rock pi",
    "jetson",
    "beaglebone",
    "odroid",
    "pine64",
    "radxa",
];
const CLOUDS: [&str; 25] = [
    "amazon",
    "aws",
    "ec2",
    "google",
    "gce",
    "digitalocean",
    "hetzner",
    "linode",
    "akamai",
    "vultr",
    "ovh",
    "scaleway",
    "oracle",
    "qemu",
    "kvm",
    "vmware",
    "virtualbox",
    "xen",
    "bochs",
    "parallels",
    "proxmox",
    "hyper-v",
    "virtual machine",
    "openstack",
    "upcloud",
];

fn classify_linux(facts: &LinuxFacts) -> Option<&'static str> {
    if facts.container {
        return Some("container");
    }
    if facts.kernel.contains("microsoft") || facts.kernel.contains("wsl") {
        return Some("desktop");
    }
    if BOARDS.iter().any(|name| facts.board.contains(name)) {
        return Some("board");
    }
    if facts.firmware.contains("fly.io") || CLOUDS.iter().any(|name| facts.firmware.contains(name))
    {
        return Some("cloud");
    }
    match facts.chassis.parse::<u8>().ok()? {
        8..=11 | 14 | 30..=32 => Some("laptop"),
        35 => Some("mini"),
        3..=7 | 13 | 15 | 16 => Some("desktop"),
        17 | 23 | 25 | 28 | 29 => Some("server"),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_a_mac_by_its_product() {
        let ioreg = "  \"model\" = <\"Mac16,11\">\n  \"product-name\" = <\"Mac mini (2024)\">\n";
        assert_eq!(product_name(ioreg), Some("Mac mini (2024)"));
        assert_eq!(product_name(ioreg).and_then(classify_mac), Some("mini"));
        assert_eq!(classify_mac("MacBookPro18,1"), Some("laptop"));
        assert_eq!(classify_mac("Mac16,11"), None);
    }

    #[test]
    fn the_space_of_a_disk_is_found_between_names_with_spaces() {
        let df = "Filesystem 1024-blocks Used Available Capacity Mounted on\n\
                  map auto home 100 60 40 60% /Volumes/My Disk";
        assert_eq!(disk_space(df), Some((40 * 1024, 100 * 1024)));
        assert_eq!(disk_space("Filesystem"), None);
    }

    #[test]
    fn a_cloud_machine_wins_over_its_chassis() {
        let facts = |firmware: &str, chassis: &str| LinuxFacts {
            firmware: firmware.into(),
            chassis: chassis.into(),
            ..LinuxFacts::default()
        };
        assert_eq!(classify_linux(&facts("amazon ec2", "3")), Some("cloud"));
        assert_eq!(classify_linux(&facts("dell inc.", "10")), Some("laptop"));
        assert_eq!(classify_linux(&facts("", "")), None);
    }
}
