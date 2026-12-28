use std::{collections::HashMap, path::Path, time::Duration};

use lazy_static::lazy_static;
use wasmtime::error::Context as _;
use wasmtime_wasi::{FsPerms, ResourceTable, WasiCtx, WasiCtxBuilder, WasiCtxView, WasiView};
use wasmtime_wasi_config::WasiConfigVariables;
use wasmtime_wasi_http::{WasiHttpCtx, WasiHttpCtxView, WasiHttpView};
use wassel_interface_http_client::{HttpClientCtxView, HttpClientView};
use wassel_interface_postgres::{PostgresCtxView, PostgresView};
use wassel_interface_redis::{RedisCtxView, RedisView};
use wassel_world::{WasiConfigCtxView, WasiConfigView};

use crate::SqlPool;

lazy_static! {
    static ref HTTP_CLIENT: reqwest::Client = reqwest::Client::builder()
        .read_timeout(Duration::from_secs(5))
        .build()
        .expect("Creating HTTP client");
}

pub struct PluginState {
    ctx: WasiCtx,
    config_vars: WasiConfigVariables,
    table: ResourceTable,
    http_ctx: WasiHttpCtx,
    pub sql: Option<SqlPool>,
}

impl PluginState {
    pub fn new(
        data_dir: impl AsRef<Path>,
        config: &HashMap<String, String>,
        sql: Option<SqlPool>,
    ) -> anyhow::Result<Self> {
        let ctx = {
            let mut builder = WasiCtxBuilder::new();
            builder.inherit_stdout();
            builder.inherit_stderr();
            builder
                .preopened_dir(data_dir.as_ref(), ".", FsPerms::ReadWrite)
                .context(format!(
                    "Preopening data directory `{}`",
                    data_dir.as_ref().to_string_lossy()
                ))?;
            builder.build()
        };

        let s = Self {
            ctx,
            config_vars: WasiConfigVariables::from_iter(config),
            table: ResourceTable::new(),
            http_ctx: WasiHttpCtx::new(),
            sql,
        };

        Ok(s)
    }
}

impl WasiView for PluginState {
    fn ctx(&mut self) -> WasiCtxView<'_> {
        WasiCtxView {
            ctx: &mut self.ctx,
            table: &mut self.table,
        }
    }
}

impl WasiHttpView for PluginState {
    fn http(&mut self) -> WasiHttpCtxView<'_> {
        WasiHttpCtxView {
            ctx: &mut self.http_ctx,
            table: &mut self.table,
            hooks: wasmtime_wasi_http::default_hooks(),
        }
    }
}

impl WasiConfigView for PluginState {
    fn wasi_config(&mut self) -> WasiConfigCtxView<'_> {
        WasiConfigCtxView {
            variables: &self.config_vars,
        }
    }
}

impl PostgresView for PluginState {
    fn postgres(&mut self) -> PostgresCtxView<'_> {
        PostgresCtxView {
            table: &mut self.table,
        }
    }
}

impl HttpClientView for PluginState {
    fn http_client(&mut self) -> HttpClientCtxView<'_> {
        HttpClientCtxView {
            table: &mut self.table,
            client: &HTTP_CLIENT,
        }
    }
}

impl RedisView for PluginState {
    fn redis(&mut self) -> RedisCtxView<'_> {
        RedisCtxView {
            table: &mut self.table,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use wasmtime_wasi::p2::bindings::sockets::{
        network::{ErrorCode, IpAddressFamily},
        tcp_create_socket::Host as _,
        udp_create_socket::Host as _,
    };
    use wasmtime_wasi::sockets::WasiSocketsView;

    #[tokio::test]
    async fn wasi_socket_creation_is_denied() {
        let mut state = PluginState::new(".", &HashMap::new(), None).unwrap();
        let mut sockets = state.sockets();
        let tcp = sockets
            .create_tcp_socket(IpAddressFamily::Ipv4)
            .unwrap_err();
        let udp = sockets
            .create_udp_socket(IpAddressFamily::Ipv4)
            .await
            .unwrap_err();
        for error in [tcp, udp] {
            assert!(matches!(error.downcast(), Ok(ErrorCode::AccessDenied)));
        }
    }
}
