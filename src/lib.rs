pub mod app;
pub use evades_assets as assets;
pub mod game;
pub mod net;
pub use evades_platform as platform;
pub use evades_proto as proto;
pub mod render;
pub mod settings;

// Preserve the public module paths used by integration tests and native startup.
pub use game::{input, movement, prediction as self_prediction, session, world};
use net::auth;
pub use platform::{browser, credentials};
pub use render as view;
