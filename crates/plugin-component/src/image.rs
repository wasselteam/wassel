use std::path::PathBuf;

use wasmtime::{
    Engine,
    component::{Component, HasSelf, Linker},
    error::Context as _,
};
use wasmtime_wasi_http::p3::bindings::ServicePre;
use wassel_world::wassel::database::sql;

use crate::{SqlPool, instance::PluginInstance, meta::PluginMeta, state::PluginState};

pub struct PluginImage {
    pre: ServicePre<PluginState>,
    meta: PluginMeta,
    data_dir: PathBuf,
    sql: Option<SqlPool>,
}

fn plugin_linker(engine: &Engine, allow_sql: bool) -> wasmtime::Result<Linker<PluginState>> {
    let mut linker = Linker::new(engine);
    wassel_world::add_to_linker(&mut linker).context("Could not add wassel world to linker")?;
    if allow_sql {
        sql::add_to_linker::<_, HasSelf<PluginState>>(&mut linker, |state| state)?;
    }
    Ok(linker)
}

impl PluginImage {
    pub async fn load(
        engine: &Engine,
        bytes: &[u8],
        meta: PluginMeta,
        data_dir: impl Into<PathBuf>,
        sql: Option<SqlPool>,
    ) -> anyhow::Result<Self> {
        let component = Component::new(engine, bytes).context("Creating WASM component")?;

        let pre = plugin_linker(engine, sql.is_some())?
            .instantiate_pre(&component)
            .context("Pre-instantiating plugin")?;
        let pre = ServicePre::new(pre).context("Checking wasi:http/handler@0.3.0")?;

        let image = Self {
            pre,
            meta,
            data_dir: data_dir.into(),
            sql,
        };

        Ok(image)
    }

    pub async fn instantiate(&self, engine: &Engine) -> anyhow::Result<PluginInstance> {
        let mut store = wasmtime::Store::new(
            engine,
            PluginState::new(&self.data_dir, &self.meta.variables, self.sql.clone())?,
        );

        let instance = self.pre.instantiate_async(&mut store).await?;

        Ok(PluginInstance::new(
            self.id().to_owned(),
            instance,
            store,
            self.meta.endpoint.clone(),
        ))
    }

    pub fn id(&self) -> &str {
        &self.meta.id
    }

    pub fn meta(&self) -> &PluginMeta {
        &self.meta
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn runtime_imports_link_alongside_http_p3() -> wasmtime::Result<()> {
        let engine = Engine::new(wasmtime::Config::new().wasm_component_model_async(true))?;
        let component = Component::new(
            &engine,
            r#"(component
                (import "wasi:http/types@0.3.0" (instance
                    (export "request" (type (sub resource)))))
                (import "wasi:cli/environment@0.2.12" (instance
                    (export "get-arguments" (func (result (list string))))))
                (import "wasi:io/streams@0.2.12" (instance
                    (export "input-stream" (type (sub resource)))))
                (import "wasi:filesystem/types@0.2.12" (instance
                    (export "descriptor" (type (sub resource)))))
                (import "wasi:sockets/network@0.2.0" (instance
                    (export "network" (type (sub resource)))))
                (import "wasi:sockets/tcp@0.2.0" (instance
                    (export "tcp-socket" (type (sub resource)))))
                (import "wasi:sockets/udp@0.2.0" (instance
                    (export "udp-socket" (type (sub resource)))))
            )"#,
        )?;
        plugin_linker(&engine, false)?.instantiate_pre(&component)?;
        Ok(())
    }

    #[test]
    fn sql_requires_explicit_grant_and_coexists_with_wasi_p2() -> wasmtime::Result<()> {
        let engine = Engine::new(wasmtime::Config::new().wasm_component_model_async(true))?;
        let component = Component::new(
            &engine,
            r#"(component
                (import "wasi:random/random@0.2.0" (instance
                    (export "get-random-u64" (func (result u64)))))
                (import "wassel:database/sql@0.1.0" (instance
                    (export "query" (func (param "statement" string)
                                          (param "params" (list string))
                                          (result (result (list (list (option string)))
                                                          (error string)))))))
            )"#,
        )?;
        assert!(
            plugin_linker(&engine, false)?
                .instantiate_pre(&component)
                .is_err()
        );
        plugin_linker(&engine, true)?.instantiate_pre(&component)?;
        Ok(())
    }
}
