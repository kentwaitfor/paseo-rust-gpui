#[rustfmt::skip]
mod grammar;
mod tokens;

pub use grammar::SPEC;
pub type Context = ();
