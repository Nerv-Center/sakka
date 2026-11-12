//! Connects the authenticated editor to confined, bounded language-server IO.

use crate::api::lsp::{
    LspAuth,
    framing::MAX_FRAME,
    messages::Bridge,
    transport::{self, Channels, Packet},
    workspace::VirtualWorkspace,
};
use crate::compiler_process::{
    CompileError,
    supervisor::{CancelOnDrop, CancelSignal},
};
use axum::extract::ws::{CloseFrame, Message, WebSocket};
use std::path::PathBuf;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
use std::time::Duration;
use tokio::sync::{OwnedSemaphorePermit, Semaphore, mpsc, oneshot};

pub(super) async fn proxy_lsp(
    mut socket: WebSocket,
    image: PathBuf,
    root: PathBuf,
    project: PathBuf,
    scope: LspAuth,
    pool: sakka_db::Pool,
    permit: OwnedSemaphorePermit,
) {
    let cancel = CancelSignal::default();
    let _cancel_on_disconnect = CancelOnDrop(cancel.clone());
    let (modules, permit) = match tokio::time::timeout(
        transport::INITIALIZE_TIMEOUT,
        capture_sources(project, &pool, &scope, permit),
    )
    .await
    {
        Ok(Ok(snapshot)) => snapshot,
        _ => {
            close(&mut socket, "Language server is unavailable").await;
            return;
        }
    };
    let initialized = Arc::new(AtomicBool::new(false));
    let (input, reader) = mpsc::channel(transport::QUEUE_MESSAGES);
    let (writer, mut output) = mpsc::channel(transport::QUEUE_MESSAGES);
    let input_budget = Arc::new(Semaphore::new(transport::QUEUE_BYTES));
    let (ready, receive) = oneshot::channel();
    let channels = Channels {
        input: reader,
        output: writer,
        output_budget: Arc::new(Semaphore::new(transport::QUEUE_BYTES)),
        ready,
        cancel: cancel.clone(),
        initialized: initialized.clone(),
        runtime: tokio::runtime::Handle::current(),
    };
    // The blocking supervisor owns admission even if this WebSocket future is
    // dropped. No native compilation or parsing happens in the server thread.
    let supervisor = tokio::task::spawn_blocking(move || {
        let result = transport::run(image, modules, channels, permit);
        if let Err(error) = &result {
            tracing::error!(%error, "Language-server supervisor stopped");
        }
        result
    });
    let ready = match tokio::time::timeout(transport::INITIALIZE_TIMEOUT, receive).await {
        Ok(Ok(ready)) => ready,
        _ => {
            close(&mut socket, "Language server is unavailable").await;
            return;
        }
    };
    let workspace = match VirtualWorkspace::new(root, ready.workspace.clone(), ready.modules) {
        Ok(workspace) => workspace,
        Err(error) => {
            tracing::warn!(?error, "Language-server source limit");
            close(&mut socket, "Language-server input exceeds its limit").await;
            return;
        }
    };
    let mut bridge = Bridge::new(workspace, &ready.workspace);
    let mut tick = tokio::time::interval(Duration::from_millis(20));
    let mut access_tick = tokio::time::interval(Duration::from_secs(1));
    access_tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    let mut access_revoked = false;
    loop {
        tokio::select! {
            _ = access_tick.tick() => {
                if !scope.currently_allowed(&pool).await {
                    access_revoked = true;
                    break;
                }
            },
            _ = tick.tick() => { if cancel.is_cancelled() { break; } },
            message = socket.recv() => {
                if !scope.currently_allowed(&pool).await {
                    access_revoked = true;
                    break;
                }
                let bytes = match message {
                    Some(Ok(Message::Text(text))) => text.as_bytes().to_vec(),
                    Some(Ok(Message::Binary(bytes))) => bytes.to_vec(),
                    Some(Ok(Message::Ping(_) | Message::Pong(_))) => continue,
                    _ => break,
                };
                if bytes.len() > MAX_FRAME { break; }
                let Ok(message) = serde_json::from_slice(&bytes) else { break; };
                match bridge.incoming(message) {
                    Ok(messages) => { if send_values(&input, &input_budget, messages).await.is_err() { break; } },
                    Err(error) => { tracing::warn!(?error, "Rejected language-server request"); break; },
                }
            },
            packet = output.recv() => {
                if !scope.currently_allowed(&pool).await {
                    access_revoked = true;
                    break;
                }
                let Some(packet) = packet else { break; };
                let Ok(message) = serde_json::from_slice(&packet.bytes) else { break; };
                match bridge.outgoing(message) {
                    Ok((client, worker)) => {
                        initialized.store(bridge.initialized(), Ordering::Release);
                        if let Some(worker) = worker
                            && send_values(&input, &input_budget, vec![worker]).await.is_err() {
                            break;
                        }
                        if let Some(client) = client {
                            let text = client.to_string();
                            if text.len() > MAX_FRAME { break; }
                            if !matches!(tokio::time::timeout(transport::WRITE_TIMEOUT, socket.send(Message::Text(text.into()))).await, Ok(Ok(()))) { break; }
                        }
                    },
                    Err(error) => { tracing::warn!(?error, "Rejected language-server response"); break; },
                }
            },
        }
    }
    cancel.cancel();
    // Closing both queue directions unblocks transport threads before joining.
    drop(input);
    drop(output);
    let _ = supervisor.await;
    if access_revoked {
        close_with_code(&mut socket, 1008, "LSP access revoked").await;
    } else {
        close(&mut socket, "Language server stopped").await;
    }
}

async fn capture_sources(
    project: PathBuf,
    pool: &sakka_db::Pool,
    scope: &LspAuth,
    permit: OwnedSemaphorePermit,
) -> Result<(Vec<(String, String)>, OwnedSemaphorePermit), CompileError> {
    let sources = crate::mutation_store::recovery::read(&project, pool)
        .await
        .map_err(|_| CompileError::InvalidInput("Source recovery is unavailable".into()))?;
    if !scope.currently_allowed(pool).await {
        return Err(CompileError::InvalidInput("LSP access revoked".into()));
    }
    #[cfg(test)]
    crate::api::auth::credential_race_tests::pause(
        "lsp-source-capture",
        &project.to_string_lossy(),
    )
    .await;
    tokio::task::spawn_blocking(move || {
        let _sources = sources;
        let modules = crate::compiler_process::sources::load_modules(&project, 0)?;
        Ok((modules, permit))
    })
    .await
    .map_err(|_| CompileError::Cancelled)?
}

#[cfg(test)]
mod recovery_tests;

async fn send_values(
    sender: &mpsc::Sender<Packet>,
    budget: &Arc<Semaphore>,
    messages: Vec<serde_json::Value>,
) -> Result<(), CompileError> {
    for message in messages {
        let bytes = serde_json::to_vec(&message)
            .map_err(|_| CompileError::Protocol("Invalid LSP JSON".into()))?;
        if bytes.len() > MAX_FRAME {
            return Err(CompileError::InputLimit);
        }
        transport::send(sender, budget, super::lsp_frame(&bytes)).await?;
    }
    Ok(())
}

async fn close(socket: &mut WebSocket, reason: &'static str) {
    close_with_code(socket, 1011, reason).await;
}

async fn close_with_code(socket: &mut WebSocket, code: u16, reason: &'static str) {
    let _ = tokio::time::timeout(
        Duration::from_secs(1),
        socket.send(Message::Close(Some(CloseFrame {
            code,
            reason: reason.into(),
        }))),
    )
    .await;
}
