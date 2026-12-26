//! What a page asks of its window: menus, messages, files, the whole screen, and keys that it has no use for.

use std::path::PathBuf;
use std::time::Duration;

use gpui::{
    ClipboardItem, Context, Entity, Keystroke, Modifiers, PathPromptOptions, Window, point, px,
};
use paseo_browser::{Does, Line, PageKey, UnusedKey, Wish, edit_of};
use paseo_browser_link::{Edit, FileWish, Held, Message, PageAsk, Point, QuestionId};
use paseo_ui::menu::{Entry, Item, Menu, MenuEvent};
use paseo_ui::shortcuts::{platform, run_unused};
use paseo_ui::toast::{self, Toast};
use paseo_ui::{leaving, question};

use crate::names;
use crate::pane::BrowserPane;

/// How often a message looks whether the one before it has its answer.
const PATIENCE: Duration = Duration::from_millis(100);

/// The page has the whole screen.
#[derive(Default)]
pub struct Whole {
    /// The window had it before.
    was_large: bool,
    /// The window has it now. It can take a moment, and the person can take it back by the window's own means.
    is_large: bool,
}

fn downloads() -> PathBuf {
    let home = std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_default();
    let downloads = home.join("Downloads");
    if downloads.is_dir() { downloads } else { home }
}

fn entries(lines: Vec<Line>) -> Vec<Entry<Does>> {
    let entry = |(index, line)| match line {
        Line::Separator => Entry::Separator,
        Line::Entry { label, does } => {
            let is_possible = does.is_some();
            let does = does.unwrap_or(Does::Edit(Edit::Copy));
            let item = Item::new(names::page_menu_item(index), label, does);
            item.disabled(!is_possible).into()
        }
    };
    lines.into_iter().enumerate().map(entry).collect()
}

impl BrowserPane {
    pub(crate) fn grant(&mut self, wish: Wish, window: &mut Window, cx: &mut Context<Self>) {
        match wish {
            Wish::Menu { at, lines } => self.open_menu(at, lines, window, cx),
            Wish::Message { question, message } => {
                self.show_message(question, message, window, cx);
            }
            Wish::Files { question, wish } => self.choose_files(question, wish, cx),
            Wish::Fullscreen(true) => self.take_screen(window, cx),
            Wish::Fullscreen(false) => self.leave_screen(window, cx),
            Wish::Key(key) => self.use_key(&key, window, cx),
        }
    }

    fn open_menu(
        &mut self,
        at: Point,
        lines: Vec<Line>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let place = self.origin.get() + point(px(at.x), px(at.y));
        self.page_menu.update(cx, |menu, cx| {
            menu.close(window, cx);
            menu.show(entries(lines), cx);
            menu.open_at(place, window, cx);
        });
    }

    pub(crate) fn hear_menu(
        &mut self,
        _: &Entity<Menu<Does>>,
        event: &MenuEvent<Does>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            MenuEvent::Opened => {}
            // Unless something else has the keyboard already.
            MenuEvent::Closed => {
                if window.focused(cx).is_none() {
                    self.focus.focus(window, cx);
                }
                self.tell_focus(window, cx);
            }
            MenuEvent::Chosen(does) => self.choose(does.clone(), cx),
        }
    }

    fn choose(&mut self, does: Does, cx: &mut Context<Self>) {
        let ask = match does {
            Does::ReplaceWord(word) => PageAsk::ReplaceWord { word },
            Does::LearnWord(word) => PageAsk::LearnWord { word },
            Does::OpenLink(link) => {
                // It leads to the web, and so to no place in the app.
                let _ = leaving::open(&link, cx);
                return;
            }
            Does::CopyLink(link) => {
                cx.write_to_clipboard(ClipboardItem::new_string(link));
                return;
            }
            Does::CopyImage(address) => PageAsk::CopyImage { address },
            Does::SaveImage(address) => PageAsk::Download { address },
            Does::Edit(edit) => {
                if edit == Edit::Paste {
                    self.share_clipboard(cx);
                }
                PageAsk::Edit { edit }
            }
        };
        self.ask(ask, cx);
    }

    pub(crate) fn share_clipboard(&self, cx: &mut Context<Self>) {
        self.tabs.update(cx, |tabs, cx| tabs.share_clipboard(cx));
    }

    /// The page stands still until it has the answer.
    fn show_message(
        &self,
        question: QuestionId,
        message: Message,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        cx.spawn_in(window, async move |pane, cx| {
            // A question that is there already would vanish without an answer.
            while cx
                .update(|window, _| window.has_active_prompt())
                .unwrap_or(false)
            {
                cx.background_executor().timer(PATIENCE).await;
            }
            let answer =
                cx.update(|window, cx| question::say(&message.text, message.asks, window, cx));
            let yes = match answer {
                Ok(answer) => answer.await,
                Err(_) => false,
            };
            let ask = PageAsk::Answer { question, yes };
            // The tab may be closed.
            let _ = pane.update(cx, |pane, cx| pane.ask(ask, cx));
        })
        .detach();
    }

    fn choose_files(&self, question: QuestionId, wish: FileWish, cx: &mut Context<Self>) {
        cx.spawn(async move |pane, cx| {
            let chosen = match wish {
                FileWish::Save { name } => {
                    let place = cx.update(|cx| cx.prompt_for_new_path(&downloads(), Some(&name)));
                    let one = |place: Option<PathBuf>| place.map(|place| vec![place]);
                    place.await.map(|place| place.map(one))
                }
                FileWish::One | FileWish::Several | FileWish::Folder => {
                    let options = PathPromptOptions {
                        files: wish != FileWish::Folder,
                        directories: wish == FileWish::Folder,
                        multiple: wish == FileWish::Several,
                        prompt: None,
                    };
                    cx.update(|cx| cx.prompt_for_paths(options)).await
                }
            };
            let files = match chosen {
                Ok(Ok(files)) => files.unwrap_or_default(),
                Ok(Err(error)) => {
                    cx.update(|cx| toast::show(Toast::error(error.to_string()), cx));
                    Vec::new()
                }
                Err(_) => Vec::new(),
            };
            let ask = PageAsk::Files { question, files };
            // The tab may be closed.
            let _ = pane.update(cx, |pane, cx| pane.ask(ask, cx));
        })
        .detach();
    }

    fn take_screen(&mut self, window: &Window, cx: &mut Context<Self>) {
        if self.whole.is_some() {
            return;
        }
        let was_large = window.is_fullscreen();
        self.whole = Some(Whole {
            was_large,
            is_large: was_large,
        });
        if !was_large {
            window.toggle_fullscreen();
        }
        cx.notify();
    }

    /// The page is where it was before.
    pub(crate) fn leave_screen(&mut self, window: &Window, cx: &mut Context<Self>) {
        if let Some(whole) = self.whole.take() {
            whole.give_back(window);
            cx.notify();
        }
    }

    pub(crate) fn follow_size(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(whole) = &mut self.whole else {
            return;
        };
        let was_large = std::mem::replace(&mut whole.is_large, window.is_fullscreen());
        if was_large && !whole.is_large {
            self.ask(PageAsk::LeaveFullscreen, cx);
        }
    }

    fn use_key(&self, key: &UnusedKey, window: &Window, cx: &mut Context<Self>) {
        // The person may have gone on while the page had the key.
        if !self.focus.is_focused(window) {
            return;
        }
        let (name, is_mac) = (&key.key.name, platform(cx).is_mac);
        if let Some(edit) = edit_of(name, key.held, is_mac) {
            self.ask(PageAsk::Edit { edit }, cx);
            return;
        }
        if self.tabs.read(cx).is_window(&self.id) {
            let anew = match PageKey::of(name, key.held, is_mac) {
                Some(PageKey::Reload) => false,
                Some(PageKey::ReloadAll) => true,
                Some(PageKey::Address) | None => return,
            };
            self.ask(PageAsk::Reload { anew }, cx);
            return;
        }
        let stroke = Keystroke {
            modifiers: modifiers(key.held),
            key: name.clone(),
            ..Keystroke::default()
        };
        let (repeats, writes) = (key.repeated, key.writes);
        window.defer(cx, move |window, cx| {
            run_unused(&stroke, repeats, writes, window, cx);
        });
    }
}

impl Whole {
    pub(crate) fn give_back(self, window: &Window) {
        if !self.was_large && window.is_fullscreen() {
            window.toggle_fullscreen();
        }
    }
}

fn modifiers(held: Held) -> Modifiers {
    Modifiers {
        control: held.control,
        alt: held.alt,
        shift: held.shift,
        platform: held.platform,
        ..Modifiers::default()
    }
}
