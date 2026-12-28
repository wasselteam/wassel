# Wassel

An extensible server for modern web powered by WebAssembly plugins

## Quick start

Build with a current stable Rust toolchain:

```console
cargo build --locked --release --bin wassel-cli
```

The binary is `target/release/wassel-cli`. For a smaller development build use
`CARGO_BUILD_JOBS=4 CARGO_PROFILE_DEV_DEBUG=0 cargo build --locked --bin wassel-cli`
and run `target/debug/wassel-cli`.

## Serving a component

Wassel uses Wasmtime 52.0.1. Export the native async
`wasi:http/handler@0.3.0` interface from a WebAssembly component. The
[WIT worlds](wit/wassel.wit) describe the available interfaces. The host
also links WASI 0.2 imports for composed language runtimes, including
Go components importing 0.2.12 and Python components importing 0.2.0.
Plugins using the old custom handler export need rebuilding.
Each request gets a fresh instance; request and response bodies stream
through Wasmtime's WASI HTTP implementation.

The `wasi:sockets` interfaces are available for linking. Wasmtime's
default sandbox denies TCP and UDP socket creation and DNS lookups via
these interfaces. Separate host interfaces for outbound HTTP, PostgreSQL
and Redis can still reach the network. Only run plugins you trust.

Put `component.wasm` and these two files in a dedicated directory:

```toml
# plugin.toml
id = "example"
component = "component.wasm"
endpoint = "/"
```

```toml
# wassel.toml
host = "127.0.0.1"
port = 9000
```

From that directory, run `/absolute/path/to/wassel-cli plugin serve`.
The CLI recreates `./plugins/` during staging; keep source files elsewhere.
Requests to `http://127.0.0.1:9000/` now go to the component. For multiple
plugins, set `[stack]` with `plugins = ["./first", "./second"]` in the
stack's `wassel.toml` and run `wassel-cli stack serve` from its directory.
Choose distinct endpoints in the plugins' `plugin.toml` files.

### Optional pooled PostgreSQL

To grant a trusted plugin the [SQL import](wit/deps/database.wit), add
`sql_plugins = ["example"]` at the **top level of `wassel.toml`**. The host
only registers `wassel:database/sql@0.1.0` for listed plugin IDs. An
unlisted component that requires it fails to link. Without this setting
the server needs no database. This grant is independent of the existing
guest-configured `wassel:postgres` interface.

Set `DATABASE_URL` in the host environment to a PostgreSQL connection URI.
Use a local or otherwise protected connection (the pool uses `NoTls`).
`DB_POOL_SIZE` defaults to 10 and limits the shared pool across authorized
plugins. Use a least-privilege role: plugins can issue arbitrary statements
and share connections, so only grant access within one trust boundary.
Keep credentials out of plugin variables, build scripts and guest data.

`query` binds each parameter as `text`, so use explicit casts such as
`SELECT $1::integer, $2::text`. Results are lists of rows in column order;
`int4`, `text` and `varchar` values are strings and SQL `NULL` is `none`.
Database diagnostics are withheld from the guest. The optional live test
uses the same environment variables and only runs `SELECT` statements:

```console
cargo test -p wassel-plugin-component postgres_round_trip -- --ignored
```

## Roadmap

- [x] Support handling HTTP requests
- [x] Automatically spin up additional plugin instances for incoming requests
- [x] Add wasi:config support
- [ ] Add ability to configure instantiated plugin pool
- [ ] Support for various middlewares
- [ ] Plugin bindings for popular languages. Support for more languages will
      come later
    - [ ] Rust
    - [ ] Python
    - [ ] JavaScript
    - [ ] Go
    - [ ] C#
- [ ] Hot-reload plugins as they are modified
- [x] Support for WASIp3 and concurrent instance execution

## Notice

This project includes [Wasmtime](https://github.com/bytecodealliance/wasmtime),
which is licensed under Apache License 2.0 (with LLVM exceptions)
