use std::ops::Deref;
use std::rc::Rc;

/// Something in the code, such as a block, that knows what is around it. Copies share their memory.
pub struct Nesting<T>(Rc<Level<T>>);

struct Level<T> {
    value: T,
    around: Option<Nesting<T>>,
}

impl<T> Nesting<T> {
    pub fn new(around: Option<&Self>, value: T) -> Self {
        let around = around.cloned();
        Self(Rc::new(Level { value, around }))
    }

    pub fn around(&self) -> Option<&Self> {
        self.0.around.as_ref()
    }
}

impl<T> Clone for Nesting<T> {
    fn clone(&self) -> Self {
        Self(Rc::clone(&self.0))
    }
}

impl<T> Deref for Nesting<T> {
    type Target = T;

    fn deref(&self) -> &T {
        &self.0.value
    }
}

/// Frees what is around in a loop. The usual way would call itself for each level, and code can have thousands.
impl<T> Drop for Level<T> {
    fn drop(&mut self) {
        let mut around = self.around.take();
        while let Some(mut level) = around.and_then(|nesting| Rc::try_unwrap(nesting.0).ok()) {
            around = level.around.take();
        }
    }
}
