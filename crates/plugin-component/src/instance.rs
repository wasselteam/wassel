use bytes::Bytes;
use http::{
    header::HOST,
    uri::{PathAndQuery, Scheme},
};
use http_body_util::{BodyExt as _, combinators::UnsyncBoxBody};
use hyper::{Request, Response, body::Incoming};
use tokio::sync::oneshot;
use wasmtime::Store;
use wasmtime_wasi_http::{
    Error, default_hooks,
    p3::{self, bindings::Service},
};

use crate::{errors::PluginHandleError, state::PluginState};

pub struct PluginInstance {
    id: String,
    service: Service,
    store: Store<PluginState>,
    endpoint: String,
}

impl PluginInstance {
    pub fn new(id: String, service: Service, store: Store<PluginState>, endpoint: String) -> Self {
        Self {
            id,
            service,
            store,
            endpoint,
        }
    }

    pub fn id(&self) -> &str {
        &self.id
    }

    pub async fn handle(
        mut self,
        req: Request<Incoming>,
    ) -> Result<Response<UnsyncBoxBody<Bytes, Error>>, PluginHandleError> {
        // HTTP/1 origin-form requests carry authority in Host instead of the URI.
        let host = req
            .headers()
            .get(HOST)
            .and_then(|v| v.to_str().ok()?.parse().ok());
        let (mut req, io) = p3::Request::from_http(default_hooks(), req);
        req.scheme.get_or_insert(Scheme::HTTP);
        req.authority = req.authority.or(host);
        req.path_with_query = Some(local_path(req.path_with_query, &self.endpoint)?);

        let (mut send, receive) = oneshot::channel();
        let task = tokio::spawn(async move {
            self.store
                .run_concurrent(async |store| {
                    let serve = async {
                        let res = tokio::select! {
                            result = self.service.handle(store, req) => result??,
                            _ = send.closed() => return Ok(()),
                        };
                        let res = store.with(|ctx| res.into_http(ctx, async { Ok(()) }))?;
                        // WASI streams progress only while run_concurrent is polled.
                        // Keep the store alive until Hyper drops the body (including
                        // on disconnect), without buffering frames or trailers here.
                        let (mut finished, guard) = oneshot::channel::<()>();
                        let res = res.map(|body| {
                            body.map_frame(move |frame| {
                                let _ = &guard;
                                frame
                            })
                            .boxed_unsync()
                        });
                        let _ = send.send(res);
                        finished.closed().await;
                        Ok::<_, PluginHandleError>(())
                    };
                    tokio::pin!(serve);
                    tokio::select! {
                        result = &mut serve => result,
                        result = io => {
                            result?;
                            serve.await
                        }
                    }
                })
                .await?
        });

        match receive.await {
            Ok(response) => Ok(response),
            Err(_) => {
                task.await??;
                Err(PluginHandleError::NoResponse)
            }
        }
    }
}

fn local_path(
    path: Option<PathAndQuery>,
    endpoint: &str,
) -> Result<PathAndQuery, PluginHandleError> {
    let path = path.ok_or(PluginHandleError::InvalidPath)?;
    let prefix = endpoint.trim_end_matches('/');
    if prefix.is_empty() {
        return Ok(path);
    }
    let local = path
        .as_str()
        .strip_prefix(prefix)
        .filter(|s| s.starts_with('/'))
        .ok_or(PluginHandleError::InvalidPath)?;
    local.parse().map_err(|_| PluginHandleError::InvalidPath)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strips_only_mount_prefix() {
        let path = Some(PathAndQuery::from_static("/api/hello?q=1"));
        assert_eq!(local_path(path.clone(), "/").unwrap(), "/api/hello?q=1");
        assert_eq!(local_path(path.clone(), "/api/").unwrap(), "/hello?q=1");
        assert_eq!(local_path(path.clone(), "/api").unwrap(), "/hello?q=1");
        assert!(local_path(path, "/a").is_err());
    }
}
