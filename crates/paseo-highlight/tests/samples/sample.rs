#![allow(dead_code)] //! doc
use std::{fmt::{self, Display}, io as i};
/// Doc
#[derive(Debug, Clone)] pub(crate) struct Point<'a, T: ?Sized + 'a, const N: usize = 3> where T: Copy { pub x: &'a T, y: [u8; N] }
enum E { A(i32), B { x: f64 } = 2, C } union U { a: u8 } type R<T> = Result<T, Box<dyn Error>>;
impl<'a, T> Display for Point<'a, T> { const X: u8 = b'\n'; async fn f(&mut self, _: impl Fn(u8) -> u8) -> Self::Out {} }
macro_rules! m { ($x:expr, $($y:ty),*) => { println!("{}", $x) }; }
unsafe extern "C" { static mut COUNT: u32; fn c(x: *const u8, ...); }
fn main() -> impl Iterator<Item = u8> {
    let r = r#"raw "x""#; let b = br"\x"; let mut n = 1_000.5e-3f32 + 1. + 0xFFu8 as f32; let c = '\u{1F600}';
    'outer: loop { if let Some(ref x @ 1..=5) = y && !z { break 'outer n } else { continue 'outer; } }
    match x { 0 | 1 if a => a?.b.await, Point { x, .. } => |a: u8, b| a << b >> 1, _ => return Vec::<u8>::new() }
    let v = vec![1; 2]; for i in 0..v.len() { n += -i; } /* block /* nested */ */ let a = &&b.0.1;
}
