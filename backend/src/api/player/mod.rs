pub mod id;
pub mod login;
pub mod register;

use serde::Deserialize;

/// Body of login.
#[derive(Deserialize)]
pub struct Credentials {
    pub username: String,
    pub password: String,
}
