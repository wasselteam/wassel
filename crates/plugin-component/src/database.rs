use std::env;

use anyhow::{Context as _, anyhow, ensure};
use deadpool_postgres::{Manager, Pool};
use tokio_postgres::{
    NoTls, Row,
    types::{ToSql, Type},
};
use wassel_world::wassel::database::sql;

use crate::state::PluginState;

/// One pool shared by the explicitly authorized components in a stack.
#[derive(Clone)]
pub struct SqlPool(Pool);

type Rows = Vec<Vec<Option<String>>>;

impl SqlPool {
    pub fn from_env() -> anyhow::Result<Self> {
        let url =
            env::var("DATABASE_URL").map_err(|_| anyhow!("SQL access requires DATABASE_URL"))?;
        let size = match env::var("DB_POOL_SIZE") {
            Ok(value) => value.parse().context("Invalid DB_POOL_SIZE")?,
            Err(env::VarError::NotPresent) => 10,
            Err(_) => anyhow::bail!("Invalid DB_POOL_SIZE"),
        };
        Self::new(&url, size)
    }

    fn new(url: &str, size: usize) -> anyhow::Result<Self> {
        ensure!(
            (1..=tokio::sync::Semaphore::MAX_PERMITS).contains(&size),
            "DB_POOL_SIZE must be a positive, supported pool size"
        );
        // Do not include parse errors, server diagnostics or the URI in errors.
        let config = url.parse().map_err(|_| anyhow!("Invalid DATABASE_URL"))?;
        let pool = Pool::builder(Manager::new(config, NoTls))
            .max_size(size)
            .build()
            .map_err(|_| anyhow!("Could not create SQL pool"))?;
        Ok(Self(pool))
    }

    async fn query(&self, statement: &str, params: &[String]) -> Result<Rows, String> {
        let client = self.0.get().await.map_err(|_| "Database unavailable")?;
        // Specify TEXT on the wire, so PostgreSQL handles casts such as
        // $1::integer. query_typed binds values in a single round trip.
        let params: Vec<_> = params
            .iter()
            .map(|s| (s as &(dyn ToSql + Sync), Type::TEXT))
            .collect();
        let rows = client
            .query_typed(statement, &params)
            .await
            .map_err(|_| "Database query failed")?;
        rows.iter().map(decode_row).collect()
    }
}

fn decode_row(row: &Row) -> Result<Vec<Option<String>>, String> {
    row.columns()
        .iter()
        .enumerate()
        .map(|(index, column)| {
            match *column.type_() {
                Type::INT4 => row
                    .try_get::<_, Option<i32>>(index)
                    .map(|v| v.map(|i| i.to_string())),
                Type::TEXT | Type::VARCHAR => row.try_get::<_, Option<String>>(index),
                _ => return Err("Unsupported database column type".into()),
            }
            .map_err(|_| "Could not decode database row".into())
        })
        .collect()
}

impl sql::Host for PluginState {
    async fn query(&mut self, statement: String, params: Vec<String>) -> Result<Rows, String> {
        let pool = self.sql.as_ref().ok_or("SQL access disabled")?;
        pool.query(&statement, &params).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_invalid_settings_without_exposing_credentials() {
        let err = SqlPool::new("postgres://user:secret@localhost:badport/db", 1)
            .err()
            .unwrap();
        assert_eq!(format!("{err:#}"), "Invalid DATABASE_URL");
        assert!(SqlPool::new("postgres://localhost/db", 0).is_err());
        assert!(SqlPool::new("postgres://localhost/db", usize::MAX).is_err());
    }

    #[tokio::test]
    #[ignore = "requires a PostgreSQL DATABASE_URL"]
    async fn postgres_round_trip() {
        let pool = SqlPool::from_env().unwrap();
        let text = "O'Brien; SELECT 1; --";
        let rows = pool
            .query(
                "SELECT $1::integer, $2::text, NULL::text, ''::text, NULL::integer",
                &["-42".into(), text.into()],
            )
            .await
            .unwrap();
        assert_eq!(
            rows,
            [[
                Some("-42".into()),
                Some(text.into()),
                None,
                Some("".into()),
                None
            ]]
        );
        assert_eq!(
            pool.query("SELECT $1::integer", &["secret".into()])
                .await
                .unwrap_err(),
            "Database query failed"
        );
        assert!(pool.query("SELECT true", &[]).await.is_err());
        assert_eq!(pool.0.status().size, 1);
    }
}
