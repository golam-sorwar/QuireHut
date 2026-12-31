//! Output naming and transactional publishing. Nothing here ever writes to an input in place.
pub mod archive;
mod clock;
pub mod disk;
pub mod files;
mod fold;
pub mod folder_diff;
pub mod manifest_transfer;
pub mod names;
pub mod pack;
pub mod publish;
pub mod rename;
pub mod report;
pub mod sync;
pub mod transfer;
pub use folder_diff::sha256_file;
pub use names::{expand, sanitise, Tokens};
pub use publish::{find_saved, is_one_of, publish, publish_known, publish_noted, Identity, Outcome};
