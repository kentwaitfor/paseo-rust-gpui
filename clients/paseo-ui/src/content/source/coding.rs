//! What an editor knows about the language: which brackets belong together, and how far lines are indented.

use std::sync::Arc;
use std::time::Duration;

use gpui::{App, Context};
use paseo_content::source::Text;
use paseo_content::source::buffer::Selection;
use paseo_content::source::commands::{self, Indent};
use paseo_content::source::comments::Comments;
use paseo_highlight::{Brackets, Break, Language, Syntax};

use super::Source;

/// Nobody waits longer until a text is read.
const WAIT: Duration = Duration::from_millis(20);

#[derive(Default)]
pub(super) struct Coding {
    /// The last text that was read.
    read: Option<(Arc<Text>, Syntax)>,
    /// Reading takes too long to wait for it, so it is done along with the colors.
    is_slow: bool,
    /// What is marked while the caret is there.
    marked: Option<(Arc<Text>, usize, Option<Brackets>)>,
}

impl Coding {
    pub const fn is_slow(&self) -> bool {
        self.is_slow
    }

    pub fn keep(&mut self, text: Arc<Text>, syntax: Syntax) {
        self.read = Some((text, syntax));
    }

    pub fn marked(&self) -> Option<&Brackets> {
        self.marked.as_ref()?.2.as_ref()
    }

    fn of(&self, text: &Arc<Text>) -> Option<&Syntax> {
        let (read, syntax) = self.read.as_ref()?;
        Arc::ptr_eq(read, text).then_some(syntax)
    }
}

impl Source {
    pub(super) fn language(&self) -> Option<Language> {
        self.colored_as.as_deref().and_then(Language::of_file)
    }

    /// The language's view of the text, if there is one in time.
    pub(super) fn syntax(&mut self, cx: &App) -> Option<&Syntax> {
        let text = self.buffer.text().clone();
        if self.coding.of(&text).is_none() && !self.coding.is_slow {
            let until = (self.clock)(cx) + WAIT;
            let is_late = || (self.clock)(cx) > until;
            match Syntax::read_unless(text.whole(), self.language(), is_late) {
                Some(syntax) => self.coding.keep(text.clone(), syntax),
                None => {
                    self.coding.is_slow = true;
                    self.coding.read = None;
                }
            }
        }
        self.coding.of(&text)
    }

    /// Finds out which brackets are marked.
    pub(super) fn mark_brackets(&mut self, cx: &App) {
        let selection = self.buffer.selection();
        if !self.is_editable || !self.has_focus || !selection.is_empty() {
            self.coding.marked = None;
            return;
        }
        let (text, caret) = (self.buffer.text().clone(), selection.head);
        let is_known = self
            .coding
            .marked
            .as_ref()
            .is_some_and(|(known, at, _)| Arc::ptr_eq(known, &text) && *at == caret);
        if is_known {
            return;
        }
        let found = self.syntax(cx).map(|syntax| syntax.brackets(caret));
        self.coding.marked = found.map(|brackets| (text, caret, brackets));
    }

    pub(super) fn line_indent(&mut self, place: usize, breaks: Break, cx: &App) -> Option<Indent> {
        match self.syntax(cx)?.indent(place, breaks) {
            paseo_highlight::Indent::Same => None,
            paseo_highlight::Indent::After { code, steps } => Some(Indent { like: code, steps }),
        }
    }

    /// How comments are written at each place.
    pub(super) fn comments(
        &mut self,
        selection: Selection,
        cx: &App,
    ) -> impl Fn(usize) -> Comments + use<'_> {
        let everywhere = self.language().map(Language::comments).unwrap_or_default();
        let syntax = self.syntax(cx);
        move |place| {
            let own = syntax.map_or(everywhere, |own| own.comments(place, selection.head));
            Comments {
                line: own.line,
                block: own.block,
            }
        }
    }

    pub(super) fn break_line(&mut self, selection: Selection, cx: &App) -> commands::Broken {
        let place = selection.range().start;
        let syntax = self.syntax(cx).filter(|_| selection.is_empty());
        let between = syntax.and_then(|syntax| syntax.between_brackets(place));
        let breaks = if between.is_some() {
            Break::Two
        } else {
            Break::One
        };
        commands::Broken {
            indent: self.line_indent(place, breaks, cx),
            between,
        }
    }

    /// Some languages indent a line anew once its first word shows what it is.
    pub(super) fn indent_anew(&mut self, cx: &mut Context<Self>) {
        let (text, head) = (self.buffer.text().clone(), self.buffer.selection().head);
        let line = text.range(text.line_at(head)).start;
        let before = &text.whole()[line..head];
        let is_wanted = before.len() <= FARTHEST
            && self
                .language()
                .is_some_and(|language| language.indents_anew(before));
        if !is_wanted {
            return;
        }
        let Some(indent) = self.line_indent(line, Break::None, cx) else {
            return;
        };
        let edit = commands::indent_anew(&text, self.buffer.selection(), indent);
        if let Some(edit) = edit {
            self.edit(edit, cx);
        }
    }
}

/// After so much of a line, it is not indented anew.
const FARTHEST: usize = 200;
