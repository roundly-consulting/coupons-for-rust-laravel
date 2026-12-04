//! The host fixture (a `Customer` with the morph name the PHP contract scenario maps) and the
//! test application.

#![allow(dead_code)]

use coupons_for_rust_laravel::{CouponsServiceProvider, HasCoupons};
use laravel::foundation::ApplicationBuilder;
use laravel::model::model;
use laravel::testing::prelude::*;
use laravel::time::Timestamp;
use money_for_rust_laravel::MoneyServiceProvider;

laravel::db::migrations!(pub fn fixture_migrations = "tests/migrations");

pub const DIR: &str = env!("CARGO_MANIFEST_DIR");

#[model(table = "customers", morph = "Customer")]
pub struct Customer {
    pub id: i64,
    #[default]
    pub name: String,
    pub created_at: Option<Timestamp>,
    pub updated_at: Option<Timestamp>,
}

impl HasCoupons for Customer {}

/// The database the tests run on: `DB_CONNECTION` / `DATABASE_URL`, in-memory SQLite otherwise.
pub fn database() -> Vec<(String, String)> {
    vec![
        (
            "DB_CONNECTION".to_owned(),
            std::env::var("DB_CONNECTION").unwrap_or_else(|_| "sqlite".to_owned()),
        ),
        (
            "DATABASE_URL".to_owned(),
            std::env::var("DATABASE_URL").unwrap_or_else(|_| "sqlite::memory:".to_owned()),
        ),
    ]
}

/// The application without a database.
pub fn bare(envs: &[(&str, &str)]) -> ApplicationBuilder {
    testing_for_rust_laravel::app::configure(DIR, CouponsServiceProvider)
        .with_providers(|providers| {
            providers.add(MoneyServiceProvider);
        })
        .with_envs(envs.iter().map(|(key, value)| ((*key).to_owned(), (*value).to_owned())))
}

/// The application without a database.
pub fn create_bare() -> Application {
    bare(&[]).create()
}

/// The test application with extra environment.
pub fn configure_with(envs: &[(&str, &str)]) -> ApplicationBuilder {
    let mut all = database();
    all.extend(envs.iter().map(|(key, value)| ((*key).to_owned(), (*value).to_owned())));
    testing_for_rust_laravel::app::configure(DIR, CouponsServiceProvider)
        .with_providers(|providers| {
            providers.add(MoneyServiceProvider);
        })
        .with_envs(all)
        .with_migrations(fixture_migrations())
        .refresh_database()
}

pub fn configure() -> ApplicationBuilder {
    configure_with(&[])
}

pub fn create() -> Application {
    configure().create()
}

/// Redeemer tracking off.
pub fn create_untracked() -> Application {
    configure_with(&[("COUPONS_TRACK_REDEEMERS", "false")]).create()
}

pub fn is_sqlite() -> bool {
    std::env::var("DB_CONNECTION").map_or(true, |connection| connection == "sqlite")
}
