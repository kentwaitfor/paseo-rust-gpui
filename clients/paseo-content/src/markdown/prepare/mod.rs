//! Changes a text before it is read to be shown. Paseo has to do this because its reader knows no HTML, reads math
//! where there is only an amount of money, and would show the marks of a text that is still being written.

mod html;
mod lines;
mod math;
mod source;
mod split;
mod stabilize;

pub use html::normalize;
pub use math::{Adapted, Block, adapt, blocks, scan};
pub use source::{Destinations, Image, ImageState, Options, PENDING_IMAGE, Prepared, prepare};
pub use split::{Growth, Parts, Split, Splitter};
pub use stabilize::{PENDING_LINK, Stabilizer};
