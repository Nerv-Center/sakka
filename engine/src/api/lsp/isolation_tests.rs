//! Exercises the bounded bridge with a real, independently installed Tinymist.

use crate::api::lsp::{
    messages::Bridge,
    transport::{self, Channels},
    workspace::VirtualWorkspace,
};
use crate::compiler_process::supervisor::{CancelOnDrop, CancelSignal};
use serde_json::{Value, json};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
use std::time::Duration;
use tokio::sync::{Semaphore, mpsc, oneshot};

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "requires an installed Tinymist; run explicitly on each supported OS"]
async fn real_tinymist_uses_only_virtual_sources_and_returns_editor_results() {
    let (image, _) =
        super::resolve_tinymist().expect("Install the pinned Tinymist before running this test");
    let project = tempfile::tempdir().unwrap();
    std::fs::create_dir(project.path().join("lib")).unwrap();
    std::fs::write(
        project.path().join("lib/greeting.typ"),
        "#let greet(name) = [Hello, #name!]",
    )
    .unwrap();
    let client = url::Url::from_file_path(project.path().join("article.typ"))
        .unwrap()
        .to_string();
    let cancel = CancelSignal::default();
    let _cancel = CancelOnDrop(cancel.clone());
    let initialized = Arc::new(AtomicBool::new(false));
    let capacity = Arc::new(Semaphore::new(1));
    let permit = capacity.clone().acquire_owned().await.unwrap();
    let (input, reader) = mpsc::channel(transport::QUEUE_MESSAGES);
    let (writer, mut output) = mpsc::channel(transport::QUEUE_MESSAGES);
    let budget = Arc::new(Semaphore::new(transport::QUEUE_BYTES));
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
    let modules = crate::compiler_process::sources::load_modules(project.path(), 0).unwrap();
    let supervisor =
        tokio::task::spawn_blocking(move || transport::run(image, modules, channels, permit));
    let ready = tokio::time::timeout(sakka_db::test_support::HANG_LIMIT, receive)
        .await
        .unwrap()
        .unwrap();
    let workspace = VirtualWorkspace::new(
        project.path().canonicalize().unwrap(),
        ready.workspace.clone(),
        ready.modules,
    )
    .unwrap();
    let mut bridge = Bridge::new(workspace, &ready.workspace);
    let mut client_messages = Vec::new();
    let mut changed = false;
    let mut recovered = false;
    let mut resolve_requested = false;
    let result = tokio::time::timeout(sakka_db::test_support::HANG_LIMIT, async {
        let mut pending = vec![json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{
            "processId":null,"rootUri":url::Url::from_directory_path(project.path()).unwrap().to_string(),
            "capabilities":{"textDocument":{"hover":{"contentFormat":["markdown","plaintext"]},"completion":{"completionItem":{"resolveSupport":{"properties":["documentation","detail"]}}}}}}})];
        loop {
            for message in pending.drain(..) {
                for value in bridge.incoming(message).unwrap() {
                    transport::send(&input, &budget, super::lsp_frame(&serde_json::to_vec(&value).unwrap())).await.unwrap();
                }
            }
            let Some(packet) = output.recv().await else { return Err("Tinymist stopped before completing requests"); };
            let message: Value = serde_json::from_slice(&packet.bytes).unwrap();
            eprintln!("Tinymist: {}", message.to_string().chars().take(1200).collect::<String>());
            let (editor, local) = bridge.outgoing(message).unwrap();
            initialized.store(bridge.initialized(), Ordering::Release);
            if let Some(local) = local { transport::send(&input, &budget, super::lsp_frame(&serde_json::to_vec(&local).unwrap())).await.unwrap(); }
            if let Some(editor) = editor {
                if editor["id"] == 1 {
                    pending.push(json!({"jsonrpc":"2.0","method":"initialized","params":{}}));
                    pending.push(json!({"jsonrpc":"2.0","method":"textDocument/didOpen","params":{"textDocument":{
                        "uri":client,"languageId":"typst","version":1,"text":"#import \"greeting.typ\": greet\n#greet(\"桜\")\n"}}}));
                    pending.push(json!({"jsonrpc":"2.0","id":2,"method":"textDocument/hover","params":{"textDocument":{"uri":client},"position":{"line":1,"character":3}}}));
                    pending.push(json!({"jsonrpc":"2.0","id":3,"method":"textDocument/completion","params":{"textDocument":{"uri":client},"position":{"line":1,"character":3}}}));
                }
                if editor["id"] == 3
                    && let Some(item) = editor["result"]["items"].as_array().and_then(|items| items.iter().find(|item| item.get("data").is_some())) {
                        resolve_requested = true;
                        pending.push(json!({"jsonrpc":"2.0","id":5,"method":"completionItem/resolve","params":item}));
                }
                if changed && !recovered && editor["method"] == "textDocument/publishDiagnostics" && editor["params"]["uri"] == client
                    && editor["params"]["diagnostics"].to_string().contains("isolation_missing_variable") {
                    recovered = true;
                    pending.push(json!({"jsonrpc":"2.0","method":"textDocument/didChange","params":{"textDocument":{"uri":client,"version":3},"contentChanges":[{"text":"#import \"greeting.typ\": greet\n#greet(\"桜\")\n"}]}}));
                    pending.push(json!({"jsonrpc":"2.0","id":4,"method":"textDocument/hover","params":{"textDocument":{"uri":client},"position":{"line":1,"character":3}}}));
                }
                client_messages.push(editor);
                if !changed && client_messages.iter().any(|value| value["id"] == 2) && client_messages.iter().any(|value| value["id"] == 3) {
                    changed = true;
                    pending.push(json!({"jsonrpc":"2.0","method":"textDocument/didChange","params":{"textDocument":{"uri":client,"version":2},"contentChanges":[{"text":"#isolation_missing_variable"}]}}));
                }
                if recovered && client_messages.iter().any(|value| value["id"] == 4)
                    && (!resolve_requested || client_messages.iter().any(|value| value["id"] == 5)) { break; }
            }
        }
        // Keep the session alive long enough for background work as well as
        // request handlers. A fast request can otherwise conceal a late crash.
        let idle = tokio::time::sleep(Duration::from_secs(5)); tokio::pin!(idle);
        loop {
            tokio::select! {
                _ = &mut idle => break,
                packet = output.recv() => { if packet.is_none() { return Err("Tinymist stopped while idle"); } },
            }
        }
        Ok(())
    }).await;
    #[cfg(target_os = "linux")]
    if let Ok(status) = std::fs::read_to_string(format!("/proc/{}/status", ready.pid)) {
        for line in status.lines().filter(|line| {
            ["VmPeak:", "VmRSS:", "Threads:"]
                .iter()
                .any(|field| line.starts_with(field))
        }) {
            eprintln!("Tinymist resource observation: {line}");
        }
    }
    cancel.cancel();
    drop(input);
    drop(output);
    let stopped = tokio::time::timeout(sakka_db::test_support::HANG_LIMIT, supervisor)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        capacity.available_permits(),
        1,
        "Capacity must return only after cleanup"
    );
    assert!(
        matches!(result, Ok(Ok(()))),
        "Tinymist requests failed: {result:?}; supervisor: {stopped:?}"
    );
    let hover = client_messages
        .iter()
        .find(|value| value["id"] == 2)
        .unwrap();
    assert!(hover.get("error").is_none(), "{hover}");
    assert!(
        !hover["result"].is_null(),
        "The injected helper must provide hover information: {hover}"
    );
    let completion = client_messages
        .iter()
        .find(|value| value["id"] == 3)
        .unwrap();
    assert!(completion.get("error").is_none(), "{completion}");
    assert!(!completion["result"].is_null(), "{completion}");
    assert!(
        recovered,
        "Diagnostics and a corrected source must both work"
    );
    assert!(
        !client_messages
            .iter()
            .find(|value| value["id"] == 4)
            .unwrap()["result"]
            .is_null()
    );
    if resolve_requested {
        assert!(
            client_messages
                .iter()
                .find(|value| value["id"] == 5)
                .unwrap()
                .get("error")
                .is_none()
        );
    }
}
