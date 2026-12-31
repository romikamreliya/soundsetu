//! SoundSetu engine: everything behind the UI.

/// Raised when two app versions can no longer talk to each other.
pub const PROTOCOL_VERSION: u16 = 1;

/// Version text shown in the app.
pub fn version() -> String {
    format!(
        "{} (protocol {PROTOCOL_VERSION})",
        env!("CARGO_PKG_VERSION")
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_names_the_protocol() {
        assert_eq!(version(), "0.1.0 (protocol 1)");
    }
}
