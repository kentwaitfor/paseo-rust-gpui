//! What goes with the next message of a workspace, whichever chat sends it, such as a comment on its
//! pull request. As in Paseo, it is gone when the app ends.

use std::collections::BTreeMap;
use std::rc::Rc;

use gpui::Context;
use paseo_attachments::{Body, Element, Item, Part};
use paseo_changes_view::Feedback;
use paseo_client::prompts::{Draft, When};
use paseo_composer::SendBehavior;
use paseo_protocol::{ActiveTurnBehavior, AgentAttachment};
use paseo_workspaces::{AgentId, WorkspaceKey};

use crate::explorer::From;
use crate::screens::Screens;

#[derive(Default)]
struct There {
    parts: Rc<[Part]>,
    /// The last who told the comments on changes, if nothing was added after that.
    told_by: Option<From>,
}

#[derive(Default)]
pub(crate) struct Attached(BTreeMap<WorkspaceKey, There>);

impl Attached {
    /// One that is there already comes last again.
    fn add(&mut self, workspace: &WorkspaceKey, part: &Part) {
        let there = self.0.entry(workspace.clone()).or_default();
        let others = there.parts.iter().filter(|other| other.key != part.key);
        there.parts = others.chain([part]).cloned().collect();
        there.told_by = None;
    }

    /// The user can choose the same one twice.
    fn element(&mut self, workspace: &WorkspaceKey, element: Element) {
        let there = self.0.entry(workspace.clone()).or_default();
        let added = Part::element(element);
        there.parts = there.parts.iter().cloned().chain([added]).collect();
        there.told_by = None;
    }

    fn elements(&self, workspace: &WorkspaceKey) -> impl Iterator<Item = &Element> + use<'_> {
        let there = self.0.get(workspace).into_iter();
        let parts = there.flat_map(|there| there.parts.iter());
        parts.filter_map(|part| match &part.body {
            Body::Element(element) => Some(&**element),
            Body::Text(_) | Body::Review(..) => None,
        })
    }

    /// The comments on the changes that somebody sees are other ones now. As in Paseo, they take the
    /// place of everything else that the workspace has.
    fn review(&mut self, workspace: &WorkspaceKey, by: From, review: Option<Part>) {
        let there = self.0.entry(workspace.clone()).or_default();
        let is_there = |review: &Part| there.parts.iter().any(|part| part.key == review.key);
        if !review.as_ref().is_some_and(is_there) {
            there.parts = review.into_iter().collect();
            there.told_by = Some(by);
        }
    }

    /// Nobody sees the changes there any more.
    fn leave(&mut self, workspace: &WorkspaceKey, by: From) {
        if self.0.get(workspace).and_then(|there| there.told_by) == Some(by) {
            self.0.remove(workspace);
        }
    }

    /// As in Paseo, it leaves all workspaces that have it.
    fn forget(&mut self, is_gone: impl Fn(&Part) -> bool) {
        for there in self.0.values_mut() {
            if there.parts.iter().any(&is_gone) {
                let stays = |part: &&Part| !is_gone(part);
                there.parts = there.parts.iter().filter(stays).cloned().collect();
            }
        }
    }
}

/// The parts among these.
pub(crate) fn parts_of(items: &[Item]) -> Vec<Part> {
    let part = |item: &Item| match item {
        Item::Part(part) => Some(part.clone()),
        _ => None,
    };
    items.iter().filter_map(part).collect()
}

impl Screens {
    /// Those of the open workspace.
    pub(crate) fn parts(&self) -> Rc<[Part]> {
        let workspace = self.selected.as_ref();
        let own = workspace.and_then(|key| self.attached.0.get(key));
        own.map(|there| there.parts.clone()).unwrap_or_default()
    }

    pub(crate) fn attach_parts(
        &mut self,
        workspace: &WorkspaceKey,
        parts: &[Part],
        cx: &mut Context<Self>,
    ) {
        for part in parts {
            self.attached.add(workspace, part);
        }
        self.parts_changed(cx);
    }

    fn parts_changed(&self, cx: &mut Context<Self>) {
        self.show_soon(cx);
        // Pages in tabs mark what was chosen on them.
        cx.notify();
    }

    /// Every chat of the workspace offers it, until one of them sends it or the user removes it.
    pub fn attach_element(
        &mut self,
        workspace: &WorkspaceKey,
        element: Element,
        cx: &mut Context<Self>,
    ) {
        self.attached.element(workspace, element);
        self.parts_changed(cx);
    }

    /// Those that wait to be sent, of all pages, in the order in which they were chosen. Observe this
    /// to hear when they change.
    pub fn elements_of(
        &self,
        workspace: &WorkspaceKey,
    ) -> impl Iterator<Item = &Element> + use<'_> {
        self.attached.elements(workspace)
    }

    pub(crate) fn attach_review(
        &mut self,
        workspace: &WorkspaceKey,
        by: From,
        review: Option<Part>,
        cx: &mut Context<Self>,
    ) {
        self.attached.review(workspace, by, review);
        self.parts_changed(cx);
    }

    pub(crate) fn leave_review(
        &mut self,
        workspace: &WorkspaceKey,
        by: From,
        cx: &mut Context<Self>,
    ) {
        self.attached.leave(workspace, by);
        self.parts_changed(cx);
    }

    pub(crate) fn drop_part(&mut self, key: &str, cx: &mut Context<Self>) {
        self.attached.forget(|part| part.key == key);
        self.parts_changed(cx);
    }

    /// A message took them along.
    pub(crate) fn parts_went(&mut self, sent: &[Part], cx: &mut Context<Self>) {
        if sent.is_empty() {
            return;
        }
        // All comments of a comparison go, also those that were changed meanwhile. So does Paseo.
        let name = |part: &Part| match &part.body {
            Body::Review(_, name) => name.clone(),
            Body::Text(_) | Body::Element(_) => part.key.clone(),
        };
        let names: Vec<_> = sent.iter().map(name).collect();
        self.attached.forget(|part| names.contains(&name(part)));
        for part in sent {
            if let Body::Review(_, name) = &part.body {
                self.reviews
                    .update(cx, |reviews, cx| reviews.clear(name, cx));
            }
        }
        self.parts_changed(cx);
    }

    /// Sends comments on changes without going to the chat.
    pub(crate) fn send_feedback(&self, feedback: &Feedback, cx: &mut Context<Self>) {
        let draft = Draft {
            text: Feedback::TEXT.into(),
            pictures: vec![],
            attachments: vec![AgentAttachment::Review(Box::new(
                feedback.attachment.clone(),
            ))],
            switch: None,
        };
        let turn = match self.sending.behavior {
            SendBehavior::Steer => ActiveTurnBehavior::Steer,
            SendBehavior::Interrupt | SendBehavior::Queue => ActiveTurnBehavior::Interrupt,
        };
        let Some(daemon) = self.daemon_here() else {
            return;
        };
        let agent = AgentId::new(&*feedback.to.agent);
        let answer = daemon.send(&agent, draft, When::Now(turn));
        let (reviews, feedback) = (self.reviews.clone(), feedback.clone());
        cx.spawn(async move |_, cx| {
            let result = answer.await.result.map_err(|why| Some(why.to_string()));
            reviews.update(cx, |reviews, cx| {
                reviews.was_sent(feedback, result.map(drop), cx);
            });
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use paseo_workspaces::HostId;

    use super::*;

    fn part(key: &str, text: &str) -> Part {
        Part {
            key: key.into(),
            title: String::new(),
            label: String::new(),
            body: Body::Text(text.into()),
        }
    }

    #[test]
    fn a_part_is_there_once_and_leaves_all_workspaces() {
        let [one, two] = ["1", "2"].map(|id| WorkspaceKey {
            host: HostId("host".into()),
            id: id.into(),
        });
        let mut all = Attached::default();
        for (workspace, part) in [
            (&one, part("a", "old")),
            (&one, part("b", "")),
            (&one, part("a", "new")),
            (&two, part("a", "old")),
        ] {
            all.add(workspace, &part);
        }
        assert_eq!(*all.0[&one].parts, [part("b", ""), part("a", "new")]);
        all.forget(|part| part.key == "a");
        assert_eq!(*all.0[&one].parts, [part("b", "")]);
        assert!(all.0[&two].parts.is_empty());
    }

    #[test]
    fn an_element_can_be_there_twice() {
        let one = WorkspaceKey {
            host: HostId("host".into()),
            id: "1".into(),
        };
        let element = |tag: &str| Element {
            tag: tag.into(),
            ..Element::default()
        };
        let mut all = Attached::default();
        all.element(&one, element("a"));
        all.add(&one, &part("b", ""));
        all.element(&one, element("p"));
        all.element(&one, element("a"));
        let tags = |all: &Attached| -> Vec<String> {
            all.elements(&one).map(|own| own.tag.clone()).collect()
        };
        assert_eq!(tags(&all), ["a", "p", "a"]);
        let key = Part::element(element("a")).key;
        all.forget(|part| part.key == key);
        assert_eq!(tags(&all), ["p"]);
    }

    #[test]
    fn the_comments_on_changes_take_the_place_of_all() {
        let one = WorkspaceKey {
            host: HostId("host".into()),
            id: "1".into(),
        };
        let review = || part("review", "");
        let mut all = Attached::default();
        all.add(&one, &part("a", ""));
        all.review(&one, From::Explorer, Some(review()));
        assert_eq!(*all.0[&one].parts, [review()]);
        all.leave(&one, From::Tab(0));
        assert_eq!(all.0[&one].parts.len(), 1, "the explorer told them");
        all.add(&one, &part("a", ""));
        all.review(&one, From::Explorer, Some(review()));
        assert_eq!(all.0[&one].parts.len(), 2, "they are the same");
        all.leave(&one, From::Explorer);
        assert_eq!(all.0[&one].parts.len(), 2, "something was added since");
        all.review(&one, From::Tab(0), None);
        assert!(all.0[&one].parts.is_empty());
    }
}
