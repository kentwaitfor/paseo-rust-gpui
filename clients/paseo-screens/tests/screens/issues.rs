//! Issues and pull requests that go with a message.

use super::*;

impl App {
    /// The daemon tells where the repository comes from.
    pub(crate) fn comes_from(&mut self, remote: &str) {
        let (remotes, remote) = (self.asked.remotes.clone(), remote.to_owned());
        self.driver
            .update(|_, cx| cx.defer(move |cx| tell(&remotes, "/", Some(remote), cx)));
    }
}

#[test]
fn a_link_to_an_issue_goes_with_the_message() {
    let mut app = App::open_chat(Turn::default());
    app.comes_from("https://github.com/a/b.git");
    assert!(
        app.asked.forges.borrow().is_empty(),
        "nothing depends on it"
    );
    app.driver.type_text("Do https://github.com/a/b/issues/7");
    app.driver.wait(Duration::from_millis(310));
    assert_eq!(app.asked.take(), [r#"references in / for "7""#]);
    let chip = paseo_attachments_view::names::remove("composer-a", "issue:7");
    assert!(app.is_there(&chip));
    assert!(app.asked.forges.borrow().contains_key("/"));
    app.driver.click(&chip);
    assert!(app.asked.forges.borrow().is_empty());
}
