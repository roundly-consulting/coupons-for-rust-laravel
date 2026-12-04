//! The service provider: config, translations, the API, the commands and the migrations.

use std::sync::Arc;

use laravel::config::{Config, Env};
use laravel::container::{Container, Registrar};
use laravel::embed::Embedded;
use laravel::foundation::ServiceProvider;
use package_toolkit_for_rust_laravel::{reference, translation};

use crate::NAMESPACE;
use crate::config::CouponsConfig;
use crate::contract::CouponsApi;
use crate::manager::CouponsManager;

static LANG: Embedded = laravel::embed!("resources/lang");

laravel::db::migrations!(fn migrations = "database/migrations");

/// Registers the package: its config and translations, the [`CouponsApi`], the
/// `coupons:expire` and `coupons:prune` commands and the two migrations. Register money's
/// `MoneyServiceProvider` too: the money columns follow its settings. The settings are checked
/// at boot, so a typo stops the boot.
#[derive(Debug, Clone, Copy, Default)]
pub struct CouponsServiceProvider;

impl ServiceProvider for CouponsServiceProvider {
    fn config(&self, config: &mut Config, env: &Env) {
        package_toolkit_for_rust_laravel::configure(config, env);
        config.discover(env!("CARGO_CRATE_NAME"), env);
    }

    fn register(&self, app: &mut Registrar) {
        translation::register(NAMESPACE, &LANG);
        reference::register_default(app);
        app.instance_as(Arc::new(CouponsManager) as Arc<dyn CouponsApi>);
        app.discover(env!("CARGO_CRATE_NAME"));
        if app.config().section::<CouponsConfig>().run_migrations {
            app.migrations().add(migrations());
        }
    }

    // The trait's method is async; checking the settings needs no await.
    #[allow(clippy::unused_async_trait_impl)]
    async fn boot(&self, app: &Container) -> laravel::Result<()> {
        app.config().section::<CouponsConfig>().validate()?;
        Ok(())
    }
}
