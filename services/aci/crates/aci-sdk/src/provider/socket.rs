//! The provider dials the manager, then serves RPCs on that same connection.
use super::*;
use futures_util::stream::FuturesUnordered;
use serde_json::json;
use tokio::sync::mpsc;

async fn register(peer: &uds::Peer, manifest: Manifest, on_demand: bool) -> Result<()> {
    let params = uds::Register {
        manifest,
        on_demand,
    };
    peer.call(uds::REGISTER, serde_json::to_value(params)?)
        .await?;
    Ok(())
}

pub(super) async fn register_command(manifest: Manifest) -> Result<()> {
    let (peer, _incoming) = uds::connect().await?;
    register(&peer, manifest, true).await
}

fn manager_offline(err: &anyhow::Error) -> bool {
    err.downcast_ref::<io::Error>().is_some_and(|io| {
        matches!(
            io.kind(),
            io::ErrorKind::NotFound
                | io::ErrorKind::ConnectionRefused
                | io::ErrorKind::ConnectionReset
        )
    })
}

impl Provider {
    /// Connect to the manager's Unix socket and remain available for calls.
    pub async fn serve_uds(self) -> Result<()> {
        let (_keep_alive, rx) = watch::channel(self.manifest.clone());
        self.serve_uds_with(rx).await
    }

    /// Publish the latest complete manifest on each connection and update.
    /// Dropping the last watch sender unregisters the application.
    pub async fn serve_uds_with(self, mut current: watch::Receiver<Manifest>) -> Result<()> {
        while current.has_changed().is_ok() {
            match uds::connect().await {
                Ok((peer, incoming)) => {
                    let endpoint = Endpoint {
                        current: current.clone(),
                        pending: Mutex::default(),
                        handler: self.handler.clone(),
                    };
                    // Keep receiving cancellations during a manifest update.
                    tokio::select! {
                        () = endpoint.listen(&peer, incoming) => (),
                        result = self.publish(&peer, &mut current) => match result {
                            Err(e) if e.downcast_ref::<CallError>()
                                .is_some_and(|err| err.code == "TransportFailed") => (),
                            other => return other,
                        }
                    }
                }
                Err(e) if manager_offline(&e) => (),
                Err(e) => return Err(e),
            }
            tokio::time::sleep(Duration::from_secs(1)).await;
        }
        Ok(())
    }

    async fn publish(
        &self,
        peer: &uds::Peer,
        current: &mut watch::Receiver<Manifest>,
    ) -> Result<()> {
        loop {
            let manifest = current.borrow_and_update().clone();
            ensure!(self.manifest.id == manifest.id, "ApplicationIdChanged");
            manifest.validate()?;
            register(peer, manifest, false).await?;
            if current.changed().await.is_err() {
                peer.call(uds::UNREGISTER, json!({"app": self.manifest.id}))
                    .await?;
                return Ok(());
            }
        }
    }
}

impl Endpoint {
    async fn listen(&self, peer: &uds::Peer, mut incoming: mpsc::Receiver<uds::Request>) {
        let mut jobs = FuturesUnordered::new();
        while !peer.is_closed() {
            let (id, result) = tokio::select! {
                Some(done) = jobs.next(), if !jobs.is_empty() => done,
                msg = incoming.recv() => {
                    let Some(msg) = msg else { return };
                    let Some(id) = msg.id else {
                        if msg.method == uds::PROVIDER_CANCEL
                            && let Some(dispatch) = msg.params["dispatch_id"].as_str() {
                            self.cancel_dispatch(dispatch);
                        }
                        continue;
                    };
                    match self.start_uds(msg.method, msg.params) {
                        Ok(job) => {
                            jobs.push(async move {
                                (id, job.await.map_err(|e| Box::new(e.bounded().into_call_error())))
                            });
                            continue;
                        }
                        Err(err) => (id, Err(err)),
                    }
                }
            };
            if peer.respond(id, result).is_err() {
                return;
            }
        }
    }

    fn start_uds(
        &self,
        method: String,
        params: Value,
    ) -> CallResult<impl Future<Output = Result<Value, ProviderFailure>>> {
        if method != uds::EXECUTE {
            return Err(CallError::new("MethodNotFound", "Unknown provider method.").into());
        }
        let request = uds::decode_execute(params)
            .map_err(|_| CallError::new("InvalidParams", "Check the execution parameters."))?;
        self.start(request)
            .ok_or_else(|| CallError::new("Busy", "The provider is busy. Try again later.").into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn cancellation_before_first_poll_and_on_disconnect() -> Result<()> {
        let manifest: Manifest = serde_json::from_value(json!({
            "id":"app", "name":"Sample", "actions":[{
                "id":"read","name":"Read","output":{"type":"boolean"},
                "input":{"type":"object","properties":{},"required":[],"additionalProperties":false}
            }]
        }))?;
        let (_, current) = watch::channel(manifest);
        let endpoint = Endpoint {
            current,
            pending: Mutex::default(),
            handler: Arc::new(|_, _| panic!("cancelled handler ran")),
        };
        let params = json!({
            "dispatch_id":"work", "app":"app", "action":"read", "args":{},
            "version":1, "generation":"1", "timeout_ms":1000
        });
        let job = endpoint.start_uds(uds::EXECUTE.into(), params.clone())?;
        assert!(
            endpoint
                .start_uds(uds::EXECUTE.into(), params.clone())
                .is_err()
        );
        endpoint.cancel_dispatch("work");
        assert!(matches!(job.await, Err(ProviderFailure::Cancelled)));

        let pending = endpoint.start_uds(uds::EXECUTE.into(), params)?;
        let token = endpoint.pending.lock().unwrap()["work"].clone();
        drop(pending);
        drop(endpoint);
        assert!(token.is_cancelled());
        Ok(())
    }
}
