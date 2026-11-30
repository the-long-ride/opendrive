//! Local MCP tools and transport entry points.

mod listing;
mod policy;
mod server;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod tools_tests;
mod transport;

pub use policy::SessionGrant;
pub use transport::run_command;
