//! Java source index: maps heap-dump class names back to source declarations.

mod index;
mod nav;
mod parse;
mod resolve;
mod scope;

pub use index::{CodeAnchor, Confidence, Entry, Index, Unresolved, build};
pub use nav::{MAX_REFERENCES, Target};
pub use scope::{MethodScope, Var, vars_at};
