pub const PROD: bool = cfg!(feature = "prod");

pub const APP_NAME: &str = if PROD { "Murmure" } else { "Murmure Dev" };

/// Names the keychain service, so the two builds never share a secret.
pub const APP_ID: &str = if PROD {
    "app.murmure.Murmure"
} else {
    "dev.murmure.app"
};

pub const DATA_DIR: &str = if PROD { "murmure" } else { "murmure-dev" };

pub const DEFAULT_HOMESERVER: &str = if PROD {
    "matrix.org"
} else {
    "http://localhost:8008"
};
