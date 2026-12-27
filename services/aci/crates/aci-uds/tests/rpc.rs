use aci_protocol::{CallError, Effect, MAX_BYTES, WriteOutcome};
use aci_uds::{self as uds, Request, attach};
use anyhow::Result;
use serde_json::{Value, json};
use std::time::Duration;
use tokio::{io::AsyncWriteExt, net::UnixStream, sync::mpsc::Receiver, time::timeout};

async fn within<F: Future>(future: F) -> F::Output {
    timeout(Duration::from_secs(3), future)
        .await
        .expect("RPC stalled")
}

async fn next(incoming: &mut Receiver<Request>) -> Request {
    within(incoming.recv())
        .await
        .expect("unexpected disconnect")
}

#[tokio::test]
async fn both_directions_can_use_the_same_id() -> Result<()> {
    let (a, b) = UnixStream::pair()?;
    let (manager, mut at_manager) = attach(a);
    let (provider, mut at_provider) = attach(b);
    let registered = provider.begin_call(uds::REGISTER, json!({}))?;
    let action = manager.begin_call(uds::EXECUTE, json!({"dispatch_id":"work"}))?;
    let register = next(&mut at_manager).await;
    let execute = next(&mut at_provider).await;
    assert_eq!(register.method, uds::REGISTER);
    assert_eq!(execute.method, uds::EXECUTE);
    assert_eq!(register.id, execute.id);

    manager.notify(uds::PROVIDER_CANCEL, execute.params.clone())?;
    let cancel = next(&mut at_provider).await;
    assert_eq!(cancel.method, uds::PROVIDER_CANCEL);
    assert!(cancel.id.is_none());
    assert_eq!(cancel.params, execute.params);

    let failure = CallError::provider_failed(Some(json!({"retry":false}))).for_write(true);
    manager.respond(register.id.unwrap(), Ok(Value::Null))?;
    provider.respond(execute.id.unwrap(), Err(failure.clone().into()))?;
    assert_eq!(within(registered).await?, Value::Null);
    assert_eq!(*within(action).await.unwrap_err(), failure);
    Ok(())
}

#[tokio::test]
async fn dropped_calls_free_capacity_and_late_replies_do_not_cross_calls() -> Result<()> {
    let (a, b) = UnixStream::pair()?;
    let (caller, _events) = attach(a);
    let (manager, mut incoming) = attach(b);
    // Exceed the in-flight limit without ever receiving a reply. Drain the
    // request queue each time so only the pending reply slots are exercised.
    for _ in 0..256 {
        drop(caller.begin_call(uds::DISCOVER, json!({}))?);
        next(&mut incoming).await;
    }
    drop(caller.begin_call(uds::DISCOVER, json!({}))?);
    let stale = next(&mut incoming).await;
    let first = caller.begin_call(uds::DISCOVER, json!({}))?;
    let second = caller.begin_call(uds::ACCESS, json!({}))?;
    let discover = next(&mut incoming).await;
    let access = next(&mut incoming).await;
    manager.respond(stale.id.unwrap(), Ok(json!("late")))?;
    manager.respond(access.id.unwrap(), Ok(json!(2)))?;
    manager.respond(discover.id.unwrap(), Ok(json!(1)))?;
    assert_eq!(within(first).await?, 1);
    assert_eq!(within(second).await?, 2);
    Ok(())
}

#[tokio::test]
async fn disconnect_and_invalid_lengths_wake_pending_calls() -> Result<()> {
    for header in [None, Some(0), Some(MAX_BYTES as u32 + 1)] {
        let (a, mut remote) = UnixStream::pair()?;
        let (caller, mut events) = attach(a);
        let waiting = caller.begin_call(uds::ACCESS, json!({}))?;
        if let Some(length) = header {
            // Keep the peer open. The header alone must cause rejection.
            remote.write_u32(length).await?;
        } else {
            drop(remote);
        }
        assert_eq!(within(waiting).await.unwrap_err().code, "TransportFailed");
        assert!(within(events.recv()).await.is_none());
        assert!(caller.is_closed());
    }
    Ok(())
}

#[tokio::test]
async fn oversized_local_payloads_return_errors_without_corrupting_the_stream() -> Result<()> {
    let (a, b) = UnixStream::pair()?;
    let (caller, _events) = attach(a);
    let (manager, mut incoming) = attach(b);
    let large = json!({"data": "a".repeat(MAX_BYTES)});
    let rejected = within(caller.call(uds::INVOKE, large.clone()))
        .await
        .unwrap_err();
    assert_eq!(rejected.downcast::<CallError>()?.code, "RequestTooLarge");
    let response = caller.begin_call(uds::DISCOVER, json!({}))?;
    let request = next(&mut incoming).await;
    assert_eq!(request.method, uds::DISCOVER);
    manager.respond(request.id.unwrap(), Ok(large.clone()))?;
    assert_eq!(within(response).await.unwrap_err().code, "ResponseTooLarge");
    let write = caller.begin_call(uds::INVOKE, json!({}))?;
    let request = next(&mut incoming).await;
    manager.respond_action(request.id.unwrap(), Ok(large), Effect::Write)?;
    let error = within(write).await.unwrap_err();
    assert_eq!(error.code, "ResponseTooLarge");
    assert_eq!(error.outcome, Some(WriteOutcome::Unknown));
    Ok(())
}

#[tokio::test]
async fn failed_reply_closes_instead_of_silently_losing_the_result() -> Result<()> {
    let (stream, _remote) = UnixStream::pair()?;
    let (peer, mut events) = attach(stream);
    let pending = peer.begin_call(uds::ACCESS, json!({}))?;
    // The current-thread runtime cannot drain the queue until we yield.
    while peer.notify(uds::CHANGED, json!({})).is_ok() {}
    assert!(peer.respond(json!(1), Ok(Value::Null)).is_err());
    assert_eq!(within(pending).await.unwrap_err().code, "TransportFailed");
    assert!(within(events.recv()).await.is_none());
    Ok(())
}
