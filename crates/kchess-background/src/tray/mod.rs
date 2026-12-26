use std::sync::Arc;

#[cfg_attr(target_os = "macos", path = "macos.rs")]
#[cfg_attr(windows, path = "windows.rs")]
#[cfg_attr(target_os = "linux", path = "linux.rs")]
#[cfg_attr(
    not(any(target_os = "macos", windows, target_os = "linux")),
    path = "none.rs"
)]
mod platform;

#[derive(Clone, Debug, PartialEq)]
pub enum Item {
    Action {
        id: u32,
        label: String,
        enabled: bool,
        checked: Option<bool>,
    },
    Submenu {
        label: String,
        items: Vec<Item>,
    },
    Separator,
}

impl Item {
    pub fn action(id: u32, label: impl Into<String>) -> Item {
        Item::Action {
            id,
            label: label.into(),
            enabled: true,
            checked: None,
        }
    }

    pub fn check(id: u32, label: impl Into<String>, on: bool) -> Item {
        Item::Action {
            id,
            label: label.into(),
            enabled: true,
            checked: Some(on),
        }
    }

    pub fn note(label: impl Into<String>) -> Item {
        Item::Action {
            id: 0,
            label: label.into(),
            enabled: false,
            checked: None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Event {
    Open,
    Chose(u32),
}

pub type Events = Arc<dyn Fn(Event) + Send + Sync>;

pub struct Icon {
    pub template_png: &'static [u8],
    pub color_png: &'static [u8],
}

pub struct Tray(platform::Tray);

impl Tray {
    pub fn new(
        tooltip: &str,
        icon: &Icon,
        menu: Vec<Item>,
        events: Events,
    ) -> Result<Tray, String> {
        platform::Tray::new(tooltip, icon, menu, events).map(Tray)
    }

    pub fn set_menu(&mut self, menu: Vec<Item>) {
        self.0.set_menu(menu);
    }
}

pub const SUPPORTED: bool = cfg!(any(target_os = "macos", windows, target_os = "linux"));
