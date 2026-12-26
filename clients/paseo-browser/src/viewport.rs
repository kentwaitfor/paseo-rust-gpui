//! How large the page of a tab is.

use serde::{Deserialize, Deserializer, Serialize};

/// In the page's own units.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(tag = "mode", rename_all = "lowercase", deny_unknown_fields)]
pub enum Viewport {
    /// As large as the pane.
    #[default]
    Responsive,
    Fixed {
        #[serde(deserialize_with = "side")]
        width: u32,
        #[serde(deserialize_with = "side")]
        height: u32,
    },
}

/// Paseo rounds it, and never goes below one.
fn side<'de, D: Deserializer<'de>>(from: D) -> Result<u32, D::Error> {
    let side = f64::deserialize(from)?;
    if side > 0. {
        Ok(side.round().max(1.) as u32)
    } else {
        Err(serde::de::Error::custom(
            "a side has to be longer than zero",
        ))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeviceKind {
    Pane,
    Phone,
    Tablet,
    Computer,
}

/// A size that a person can choose for a page.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Device {
    pub name: &'static str,
    pub kind: DeviceKind,
    pub viewport: Viewport,
}

impl Device {
    const fn new(name: &'static str, kind: DeviceKind, width: u32, height: u32) -> Self {
        let viewport = Viewport::Fixed { width, height };
        Self {
            name,
            kind,
            viewport,
        }
    }

    pub fn label(&self) -> String {
        match self.viewport {
            Viewport::Responsive => self.name.into(),
            Viewport::Fixed { width, height } => format!("{} · {width}×{height}", self.name),
        }
    }

    /// `None` if none of them has this size.
    pub fn of(viewport: Viewport) -> Option<&'static Self> {
        DEVICES.iter().find(|device| device.viewport == viewport)
    }
}

pub const DEVICES: [Device; 14] = {
    use DeviceKind::{Computer, Pane, Phone, Tablet};
    [
        Device {
            name: "Responsive",
            kind: Pane,
            viewport: Viewport::Responsive,
        },
        Device::new("iPhone SE", Phone, 375, 667),
        Device::new("iPhone 14", Phone, 390, 844),
        Device::new("iPhone 14 Pro Max", Phone, 430, 932),
        Device::new("Pixel 7", Phone, 412, 915),
        Device::new("Galaxy S20", Phone, 360, 800),
        Device::new("iPad Mini", Tablet, 768, 1024),
        Device::new("iPad Air", Tablet, 820, 1180),
        Device::new("iPad Pro 11\"", Tablet, 834, 1194),
        Device::new("iPad Pro 12.9\"", Tablet, 1024, 1366),
        Device::new("Surface Pro", Tablet, 912, 1368),
        Device::new("Laptop", Computer, 1366, 768),
        Device::new("Desktop 1080p", Computer, 1920, 1080),
        Device::new("Desktop 1440p", Computer, 2560, 1440),
    ]
};
