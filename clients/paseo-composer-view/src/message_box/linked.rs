//! The issues and pull requests that go with a message.

use gpui::{App, Context, Entity};
use paseo_attachments::Item;
use paseo_client::references::{Found, Kind, Reference};
use paseo_git_actions::Forge;

use super::{BoxEvent, MessageBox, Purpose};
use crate::attach;
use crate::references::{ReferenceEvent, References, Repository};

impl MessageBox {
    /// What came of a search for issues and pull requests with this text. `None` if it failed.
    pub fn found_references(&self, text: &str, found: Option<Vec<Found>>, cx: &mut Context<Self>) {
        self.references
            .update(cx, |own, cx| own.answered(text, found, cx));
    }

    /// This one does not go with the message any more.
    pub fn remove(&mut self, reference: Reference, cx: &mut Context<Self>) {
        self.basket.remove_reference(reference);
        self.changed(cx);
    }

    /// The change requests of one project say nothing about another one.
    /// Tells whether there were any.
    pub fn remove_changes(&mut self, cx: &mut Context<Self>) -> bool {
        let own = self.items().iter().filter_map(Item::reference);
        let changes: Vec<_> = own.filter(|one| one.kind == Kind::ChangeRequest).collect();
        let has_some = !changes.is_empty();
        for change in changes {
            self.remove(change, cx);
        }
        has_some
    }

    /// Whether something here depends on where the repository is hosted. The daemon has to start a
    /// program to find that out, so Paseo asks for it only then.
    pub fn wants_forge(&self, cx: &App) -> bool {
        let picker = self.references.read(cx).picker();
        picker.read(cx).is_open() || self.items().iter().any(|item| item.reference().is_some())
    }

    pub(super) fn show_repository(&self, repository: &Repository, cx: &mut Context<Self>) {
        if self.feed.repository.forge != repository.forge {
            let forge = Forge::new(repository.forge.as_deref());
            self.attach
                .update(cx, |menu, cx| attach::fill(menu, &forge, cx));
        }
        let text = self.text(cx).to_owned();
        let repository = repository.clone();
        self.references
            .update(cx, |own, cx| own.show(repository, &text, cx));
    }

    /// What is written has links to them.
    pub(super) fn follow_links(&self, cx: &mut Context<Self>) {
        if self.launching().is_some() {
            return;
        }
        let text = self.text(cx).to_owned();
        let attached: Vec<_> = self.items().iter().filter_map(Item::reference).collect();
        self.references
            .update(cx, |own, cx| own.changed(&text, attached, cx));
    }

    pub(super) fn hear_references(
        &mut self,
        _: Entity<References>,
        event: &ReferenceEvent,
        cx: &mut Context<Self>,
    ) {
        // A new workspace can start from a change request.
        let creates = self.feed.purpose == Purpose::Create;
        match event {
            ReferenceEvent::Search(text) => cx.emit(BoxEvent::SearchReferences(text.clone())),
            ReferenceEvent::Attach(found) => {
                self.add(found.iter().cloned().map(Item::Reference).collect(), cx);
                let changes = found.iter().filter(|one| one.kind == Kind::ChangeRequest);
                for change in changes.filter(|_| creates) {
                    cx.emit(BoxEvent::FoundChange(Box::new(change.clone())));
                }
            }
            ReferenceEvent::Linked if creates => cx.emit(BoxEvent::LinkedChange),
            ReferenceEvent::Linked => {}
            ReferenceEvent::Add(found) => self.add(vec![Item::Reference((**found).clone())], cx),
            ReferenceEvent::Remove(reference) => self.remove(*reference, cx),
        }
    }
}
