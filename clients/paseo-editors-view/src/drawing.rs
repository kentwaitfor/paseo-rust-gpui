//! What stands for a program or a host of repositories.

use std::collections::HashMap;
use std::sync::Arc;

use gpui::prelude::*;
use gpui::{AnyElement, App};
use paseo_editors::Icon as ProgramIcon;
use paseo_git_actions::Forge;
use paseo_ui::content::{Bitmap, Picture, thumbnail};
use paseo_ui::icon::Icon;
use paseo_ui::layout::Sizing;
use paseo_ui::menu::Item;
use paseo_ui::theme::{Theme, icon};

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Drawing {
    Program(ProgramIcon),
    Forge(Forge),
}

/// Paseo's own copies of the logos, unchanged.
const LOGOS: [(&str, &[u8]); 8] = [
    (
        "android-studio.png",
        include_bytes!("../assets/android-studio.png"),
    ),
    (
        "antigravity.png",
        include_bytes!("../assets/antigravity.png"),
    ),
    ("cursor.png", include_bytes!("../assets/cursor.png")),
    ("finder.png", include_bytes!("../assets/finder.png")),
    ("vscode.png", include_bytes!("../assets/vscode.png")),
    ("webstorm.png", include_bytes!("../assets/webstorm.png")),
    ("xcode.png", include_bytes!("../assets/xcode.png")),
    ("zed.png", include_bytes!("../assets/zed.png")),
];

/// The logos that were read so far.
#[derive(Default)]
pub(crate) struct Logos(HashMap<&'static str, Arc<Bitmap>>);

/// What to draw now.
enum Form {
    Picture(Arc<Bitmap>),
    Icon(Icon),
}

impl Logos {
    /// Reads the logo of a program, if it has one.
    pub(crate) fn read(&mut self, drawing: &Drawing, cx: &App) {
        let Drawing::Program(ProgramIcon::Picture(name)) = drawing else {
            return;
        };
        if self.0.contains_key(name) {
            return;
        }
        let file = LOGOS.iter().find(|(own, _)| own == name);
        let picture = file.map(|(_, file)| Picture::read(file.to_vec(), &cx.svg_renderer()));
        if let Some(Picture::Ready(logo)) = picture {
            self.0.insert(name, logo);
        }
    }

    fn form(&self, drawing: &Drawing) -> Form {
        Form::Icon(match drawing {
            Drawing::Program(ProgramIcon::Picture(name)) => match self.0.get(name) {
                Some(logo) => return Form::Picture(logo.clone()),
                None => Icon::SquareTerminal,
            },
            Drawing::Program(ProgramIcon::Folder) => Icon::Folder,
            Drawing::Program(ProgramIcon::Terminal) => Icon::SquareTerminal,
            Drawing::Forge(forge) => mark(forge),
        })
    }

    pub(crate) fn draw(&self, drawing: &Drawing, sizing: Sizing, theme: &Theme) -> AnyElement {
        match self.form(drawing) {
            Form::Picture(logo) => thumbnail(logo, icon::MD, gpui::px(0.)).into_any_element(),
            Form::Icon(icon) => {
                let color = icon.own_color().unwrap_or(theme.colors.foreground_muted);
                let drawn = icon.draw(icon::MD, sizing);
                drawn.text_color(color).into_any_element()
            }
        }
    }

    pub(crate) fn before<A>(&self, drawing: &Drawing, item: Item<A>) -> Item<A> {
        match self.form(drawing) {
            Form::Picture(logo) => item.picture(logo),
            Form::Icon(icon) => match icon.own_color() {
                Some(color) => item.colored_icon(icon, icon::MD, color),
                None => item.icon(icon),
            },
        }
    }
}

const fn mark(forge: &Forge) -> Icon {
    match forge {
        Forge::GitHub => Icon::GitHub,
        Forge::GitLab => Icon::GitLab,
        Forge::Gitea => Icon::Gitea,
        Forge::Forgejo => Icon::Forgejo,
        Forge::Codeberg => Icon::Codeberg,
        Forge::Other(_) => Icon::GitPullRequest,
    }
}

#[cfg(test)]
mod tests {
    use std::io;

    use gpui::SvgRenderer;
    use paseo_editors::{Disk, Entry, EntryKind, Machine, System, offered};

    use super::*;

    /// Everything is there, and each folder has a project of Xcode.
    struct Full;

    impl Disk for Full {
        fn exists(&self, _: &str) -> bool {
            true
        }

        fn list(&self, _: &str) -> io::Result<Vec<Entry>> {
            Ok(vec![Entry {
                name: "App.xcodeproj".into(),
                kind: EntryKind::Folder,
            }])
        }
    }

    #[test]
    fn every_logo_that_a_program_has_can_be_read() {
        let renderer = SvgRenderer::new(Arc::new(()));
        let machine = Machine {
            system: System::MacOs,
            environment: &[("PATH".to_owned(), "/bin".to_owned())].into(),
            home: "/home",
            disk: &Full,
        };
        let offers = offered(&machine, Some("/work")).unwrap();
        let named: Vec<_> = offers
            .iter()
            .filter_map(|offer| match offer.icon {
                ProgramIcon::Picture(name) => Some(name),
                ProgramIcon::Folder | ProgramIcon::Terminal => None,
            })
            .collect();
        assert_eq!(named.len(), LOGOS.len());
        for name in named {
            let logo = LOGOS.iter().find(|(own, _)| *own == name);
            let (_, file) = logo.unwrap_or_else(|| panic!("there is no {name}"));
            let picture = Picture::read(file.to_vec(), &renderer);
            assert!(matches!(picture, Picture::Ready(_)), "{name}");
        }
    }
}
