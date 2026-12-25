use std::rc::Rc;

use crate::lezer::Mixed;

#[rustfmt::skip]
mod grammar;
mod nested;
mod tokens;

pub use grammar::SPEC;
pub use tokens::Context;

pub fn start(text: Rc<[u16]>) -> Mixed {
    Mixed::new(super::svelte_page(Rc::clone(&text)), text, nested::nested)
}
