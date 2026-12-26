//! Notices in the notification center of macOS, and the number on the app's icon in the Dock.
//!
//! macOS asks the person once, and keeps the answer. After that it answers by itself.

mod center;
#[cfg(test)]
mod tests;

use std::num::NonZeroUsize;
use std::sync::{Arc, Mutex, PoisonError};

use objc2::MainThreadMarker;
use paseo_notifications::{NoticeId, Permission, Shown, System};

use self::center::{Center, RealCenter, set_number};
use crate::Event;

type Tell = Arc<dyn Fn(Event) + Send + Sync>;

pub struct Mac {
    /// `None` for a program outside of an app's folder. macOS ends one that asks for the center.
    center: Option<Box<dyn Center>>,
    set_number: Box<dyn FnMut(Option<NonZeroUsize>)>,
    bring_to_front: Box<dyn FnMut() -> bool>,
    tell: Tell,
    /// What the person answered, since the app started.
    answer: Arc<Mutex<Option<bool>>>,
}

impl Mac {
    /// `bring_to_front` is as in [`System`]. `tell` gets the events, each on any thread.
    ///
    /// It has to be there before the app has started, or macOS drops the click that started it.
    pub fn new(
        main: MainThreadMarker,
        bring_to_front: impl FnMut() -> bool + 'static,
        tell: impl Fn(Event) + Send + Sync + 'static,
    ) -> Self {
        let tell: Tell = Arc::new(tell);
        let center = RealCenter::new(tell.clone()).map(|center| Box::new(center) as _);
        let number = move |number| set_number(number, main);
        Self::with(center, number, bring_to_front, tell)
    }

    fn with(
        center: Option<Box<dyn Center>>,
        set_number: impl FnMut(Option<NonZeroUsize>) + 'static,
        bring_to_front: impl FnMut() -> bool + 'static,
        tell: Tell,
    ) -> Self {
        Self {
            center,
            set_number: Box::new(set_number),
            bring_to_front: Box::new(bring_to_front),
            tell,
            answer: Arc::default(),
        }
    }
}

impl System for Mac {
    fn permission(&self) -> Permission {
        if self.center.is_none() {
            return Permission::Unsupported;
        }
        match *self.answer.lock().unwrap_or_else(PoisonError::into_inner) {
            Some(true) => Permission::Granted,
            Some(false) => Permission::Denied,
            None => Permission::Open,
        }
    }

    fn ask(&mut self) {
        let Some(center) = &self.center else { return };
        let (answer, tell) = (self.answer.clone(), self.tell.clone());
        center.ask(Box::new(move |is_granted| {
            *answer.lock().unwrap_or_else(PoisonError::into_inner) = Some(is_granted);
            tell(Event::Answered(is_granted));
        }));
    }

    fn show(&mut self, id: NoticeId, notice: Shown) {
        let Some(center) = &self.center else { return };
        let tell = self.tell.clone();
        center.show(
            id,
            &notice,
            Box::new(move |why| tell(Event::Failed(id, why))),
        );
    }

    fn bring_to_front(&mut self) -> bool {
        (self.bring_to_front)()
    }

    fn count(&mut self, number: Option<NonZeroUsize>) {
        (self.set_number)(number);
    }
}
