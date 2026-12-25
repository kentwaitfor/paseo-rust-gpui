//! What a person can do with the Git repository of a workspace, and which of it is offered first.
//!
//! [`Situation::actions`] decides it from what the daemon tells about the repository, about its
//! change request, and about what is running. It does nothing by itself.

mod action;
mod forge;
mod offers;
mod repository;
mod request;

pub use action::{Action, Method, Progress, Ship};
pub use forge::{Forge, SignIn};
pub use offers::{Actions, Archiving, Offer, Situation};
pub use repository::{Base, Repository, Upstream};
pub use request::{Hosting, Mergeable, Merging, Outcome, Request, RequestState};
