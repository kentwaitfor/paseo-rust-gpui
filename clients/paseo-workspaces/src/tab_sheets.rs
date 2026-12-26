//! What a narrow window shows in a sheet over the tabs: files and what agents started. So its tabs
//! are left to the agents and terminals of the user.

use crate::tabs::{FileSpot, Subject, Tabs};

/// Something in a sheet, with what a tab of it would have.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TabSheet {
    subject: Subject,
    /// From where it was opened, which can be another sheet. That can be gone, or be there again.
    parent: Option<Subject>,
    /// Something in it is not saved yet.
    is_unsaved: bool,
}

impl TabSheet {
    /// `None` for what is always in a tab. `is_started_here` counts for an agent only. See
    /// [`is_started_here`](crate::is_started_here).
    fn of(subject: &Subject, is_started_here: bool) -> Option<Self> {
        let fits = match subject {
            Subject::Agent(_) => is_started_here,
            Subject::Subagent(_) | Subject::File(_) => true,
            Subject::Terminal(_)
            | Subject::Draft(_)
            | Subject::Changes(_)
            | Subject::Commit(_)
            | Subject::Setup(_)
            | Subject::View(_)
            | Subject::Browser(_)
            | Subject::New(_) => false,
        };
        fits.then(|| Self {
            subject: subject.clone(),
            parent: None,
            is_unsaved: false,
        })
    }

    pub const fn subject(&self) -> &Subject {
        &self.subject
    }

    pub const fn parent(&self) -> Option<&Subject> {
        self.parent.as_ref()
    }

    /// Whether the user can take it out of the sheet into a tab. An agent gets its message box back
    /// there.
    pub const fn may_be_tab(&self) -> bool {
        matches!(self.subject, Subject::Agent(_))
    }
}

/// What a narrow window does. A wide one has no sheets.
impl Tabs {
    /// The sheets over the tabs. The last one is on top.
    pub fn sheets(&self) -> &[TabSheet] {
        &self.sheets
    }

    pub fn is_in_sheet(&self, subject: &Subject) -> bool {
        self.place_of_sheet(subject).is_some()
    }

    /// What going to this shows in a sheet. `None` if it goes to a tab. The user comes from `parent`,
    /// which can be in a sheet itself.
    pub fn sheet_of(
        &self,
        subject: &Subject,
        parent: Option<&Subject>,
        is_started_here: bool,
    ) -> Option<TabSheet> {
        if self.has(subject) {
            return None;
        }
        let sheet = TabSheet::of(subject, is_started_here)?;
        let parent = parent.map(|parent| self.tab_behind(parent));
        Some(TabSheet { parent, ..sheet })
    }

    /// Puts it over all other sheets. If it is in one already, those above that close, except where
    /// something is not saved yet.
    pub fn open_sheet(&mut self, sheet: TabSheet) {
        let at = self.place_of_sheet(&sheet.subject);
        let Some(at) = at else {
            self.sheets.push(sheet);
            return;
        };
        let above = self.sheets.split_off(at + 1);
        let (stay, go) = above
            .into_iter()
            .partition::<Vec<_>, _>(|sheet| sheet.is_unsaved);
        self.sheets.extend(stay);
        self.forget_all(&go);
    }

    /// Goes to it in a sheet if it belongs there, and otherwise in a tab.
    pub fn go_to_in_narrow(
        &mut self,
        subject: Subject,
        parent: Option<&Subject>,
        is_started_here: bool,
    ) {
        if let Some(sheet) = self.sheet_of(&subject, parent, is_started_here) {
            self.open_sheet(sheet);
            return;
        }
        match parent.map(|parent| self.tab_behind(parent)) {
            Some(parent) => self.go_to_from(&parent, subject),
            None => self.go_to(subject),
        }
    }

    /// The same for a file, where the user goes to these lines of it.
    pub fn go_to_file_in_narrow(&mut self, file: &FileSpot, parent: Option<&Subject>) {
        self.go_to_in_narrow(Subject::File(file.path().into()), parent, false);
        self.point_at(file);
    }

    /// What is in a sheet was opened from the tab from which that sheet was, if there is one.
    fn tab_behind(&self, subject: &Subject) -> Subject {
        let sheet = self.sheets.iter().find(|own| own.subject == *subject);
        let parent = sheet.and_then(|sheet| sheet.parent.clone());
        parent.unwrap_or_else(|| subject.clone())
    }

    /// Takes it out of its sheet, or out of a list that shows it itself, into a tab.
    pub fn take_out(&mut self, sheet: &TabSheet) {
        self.promote(sheet);
        self.uncover();
    }

    pub fn close_sheet(&mut self, subject: &Subject) {
        if let Some(at) = self.place_of_sheet(subject) {
            self.sheets.remove(at);
            self.forget(subject);
        }
    }

    /// Whether something in this sheet is not saved yet. Then only the user closes it.
    pub fn hold_sheet(&mut self, subject: &Subject, is_unsaved: bool) {
        if let Some(at) = self.place_of_sheet(subject) {
            self.sheets[at].is_unsaved = is_unsaved;
        }
    }

    /// The window is wide now. What was in sheets is in tabs from now on.
    pub fn widen(&mut self) {
        for sheet in self.sheets.clone() {
            self.promote(&sheet);
        }
    }

    fn promote(&mut self, sheet: &TabSheet) {
        // Not to forget what is known of it.
        self.sheets.retain(|own| own.subject != sheet.subject);
        // The user did not ask for it to stay, so an agent goes when it is archived.
        self.paned.add(sheet.subject.clone());
        self.paned.select(&sheet.subject);
        if let Some(parent) = &sheet.parent {
            self.paned.attach(&sheet.subject, parent);
        }
    }

    fn place_of_sheet(&self, subject: &Subject) -> Option<usize> {
        let mut sheets = self.sheets.iter();
        sheets.position(|sheet| sheet.subject == *subject)
    }

    /// Another tab is to see now, so the sheets over it close.
    pub(crate) fn uncover(&mut self) {
        self.close_sheets_unless(|sheet| sheet.is_unsaved);
    }

    pub(crate) fn close_sheets_unless(&mut self, stays: impl Fn(&TabSheet) -> bool) {
        let (stay, go) = std::mem::take(&mut self.sheets)
            .into_iter()
            .partition::<Vec<_>, _>(stays);
        self.sheets = stay;
        self.forget_all(&go);
    }

    pub(crate) fn rename_parents(&mut self, before: &Subject, after: &Subject) {
        for sheet in &mut self.sheets {
            if sheet.parent.as_ref() == Some(before) {
                sheet.parent = Some(after.clone());
            }
        }
    }

    fn forget_all(&mut self, gone: &[TabSheet]) {
        gone.iter().for_each(|sheet| self.forget(&sheet.subject));
    }
}
