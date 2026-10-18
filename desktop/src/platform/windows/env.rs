//! Windows hands every app the environment from the registry, and
//! portable-pty merges in what changed there since, so a PATH an installer
//! added after kennel started still reaches new tabs. Nothing to adopt.

pub fn adopt_login_environment() {}
