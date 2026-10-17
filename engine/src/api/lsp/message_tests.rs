//! Boundary regressions for the production message bridge.
use super::*;

struct Fixture {
    site: tempfile::TempDir,
    private: tempfile::TempDir,
    bridge: Bridge,
}
impl Fixture {
    fn new() -> Self {
        let site = tempfile::tempdir().unwrap();
        let private = tempfile::tempdir().unwrap();
        let workspace = VirtualWorkspace::new(
            site.path().canonicalize().unwrap(),
            private.path().to_owned(),
            vec![("helpers.typ".into(), "#let helper = 1".into())],
        )
        .unwrap();
        let bridge = Bridge::new(workspace, private.path());
        Self {
            site,
            private,
            bridge,
        }
    }
    fn initialize(&mut self) {
        self.bridge
            .incoming(json!({"jsonrpc":"2.0","id":0,"method":"initialize","params":{}}))
            .unwrap();
        self.bridge
            .outgoing(json!({"jsonrpc":"2.0","id":0,"result":{"capabilities":{}}}))
            .unwrap();
    }
    fn open(&mut self, name: &str) -> (String, String) {
        let client = url::Url::from_file_path(self.site.path().join(name))
            .unwrap()
            .to_string();
        let frames = self.bridge.incoming(json!({"jsonrpc":"2.0","method":"textDocument/didOpen","params":{"textDocument":{"uri":client,"languageId":"typst","version":1,"text":"= Current"}}})).unwrap();
        let worker = frames.last().unwrap()["params"]["textDocument"]["uri"]
            .as_str()
            .unwrap()
            .to_owned();
        (client, worker)
    }
}

#[test]
fn editor_document_highlight_is_read_only_and_scoped_to_an_open_buffer() {
    let mut fixture = Fixture::new();
    fixture.initialize();
    let (client, worker) = fixture.open("post.typ");
    let messages = fixture.bridge.incoming(json!({"jsonrpc":"2.0","id":7,"method":"textDocument/documentHighlight","params":{"textDocument":{"uri":client},"position":{"line":0,"character":2}}})).unwrap();
    assert_eq!(messages[0]["params"]["textDocument"]["uri"], worker);
    let (reply, _) = fixture.bridge.outgoing(json!({"jsonrpc":"2.0","id":7,"result":[{"range":{"start":{"line":0,"character":2},"end":{"line":0,"character":4}},"kind":1}]})).unwrap();
    assert_eq!(reply.unwrap()["id"], 7);
    assert!(fixture.bridge.incoming(json!({"id":8,"method":"textDocument/documentHighlight","params":{"textDocument":{"uri":"file:///private.typ"}}})).is_err());
}

#[test]
fn initialization_cannot_select_a_root_process_or_configuration() {
    let mut fixture = Fixture::new();
    let message = fixture
        .bridge
        .incoming(
            json!({"jsonrpc":"2.0","id":0,"method":"initialize","params":{
        "rootUri":"file:///", "rootPath":"/", "processId":42,
        "workspaceFolders":[{"uri":"file:///","name":"all"}],
        "initializationOptions":{"typstExtraArgs":["--root","/"],"exportPdf":"onSave"}}}),
        )
        .unwrap()
        .remove(0);
    assert_eq!(
        message["params"]["rootUri"],
        crate::api::settings::path_to_file_uri(fixture.private.path())
    );
    assert!(message["params"]["processId"].is_null());
    assert_eq!(
        message["params"]["initializationOptions"],
        json!({"exportTarget":"html","exportPdf":"never"})
    );
    assert!(
        fixture
            .bridge
            .incoming(json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}))
            .is_err()
    );
}

#[test]
fn helper_collision_is_editable_but_workspace_commands_and_unopened_files_are_denied() {
    let mut fixture = Fixture::new();
    fixture.initialize();
    let (client, worker) = fixture.open("helpers.typ");
    let changed = fixture.bridge.incoming(json!({"method":"textDocument/didChange","params":{"textDocument":{"uri":client,"version":2},"contentChanges":[{"text":"= Changed"}]}})).unwrap();
    assert_eq!(changed[0]["params"]["textDocument"]["uri"], worker);
    for method in [
        "workspace/executeCommand",
        "workspace/didChangeConfiguration",
        "textDocument/unknown",
    ] {
        assert!(
            fixture
                .bridge
                .incoming(json!({"method":method,"params":{}}))
                .is_err()
        );
    }
    let unopened = url::Url::from_file_path(fixture.site.path().join("secret.typ"))
        .unwrap()
        .to_string();
    assert!(fixture.bridge.incoming(json!({"id":10,"method":"textDocument/hover","params":{"textDocument":{"uri":unopened}}})).is_err());
}

#[test]
fn resolve_metadata_must_come_from_this_worker_and_cache_is_bounded() {
    let mut fixture = Fixture::new();
    fixture.initialize();
    let (client, _) = fixture.open("post.typ");
    fixture.bridge.incoming(json!({"id":1,"method":"textDocument/completion","params":{"textDocument":{"uri":client}}})).unwrap();
    let sensitive = json!({"opaque":"worker-data", "uri":"file:///private"});
    let (message, _) = fixture.bridge.outgoing(json!({"id":1,"result":[{"label":"helper","data":sensitive,"command":{"command":"unsafe"}}]})).unwrap();
    let token = message.unwrap()["result"][0]["data"].clone();
    let trusted = fixture.bridge.incoming(json!({"id":2,"method":"completionItem/resolve","params":{"label":"helper","data":token,"command":{"command":"unsafe"}}})).unwrap();
    assert_eq!(trusted[0]["params"]["data"], sensitive);
    assert!(trusted[0]["params"].get("command").is_none());
    let forged = fixture.bridge.incoming(json!({"id":3,"method":"completionItem/resolve","params":{"label":"helper","data":{"uri":"file:///secret"}}})).unwrap();
    assert!(forged[0]["params"].get("data").is_none());
    for index in 0..4100 {
        fixture
            .bridge
            .protect_resolve(&mut json!({"label":"item","data":index}))
            .unwrap();
    }
    assert_eq!(fixture.bridge.resolves.len(), 4096);
    assert!(fixture.bridge.resolve_bytes <= MAX_FRAME);
    let expired = fixture.bridge.incoming(json!({"id":4,"method":"completionItem/resolve","params":{"label":"helper","data":token}})).unwrap();
    assert!(expired[0]["params"].get("data").is_none());
}

#[test]
fn outgoing_locations_are_mapped_and_unknown_diagnostics_are_discarded() {
    let mut fixture = Fixture::new();
    fixture.initialize();
    let (client, worker) = fixture.open("桜 file.typ");
    fixture.bridge.incoming(json!({"id":1,"method":"textDocument/definition","params":{"textDocument":{"uri":client}}})).unwrap();
    let (message, _) = fixture.bridge.outgoing(json!({"id":1,"result":[{"targetUri":worker,"targetRange":{},"targetSelectionRange":{}}]})).unwrap();
    assert_eq!(message.unwrap()["result"][0]["targetUri"], client);
    let (message, _) = fixture.bridge.outgoing(json!({"method":"textDocument/publishDiagnostics","params":{"uri":worker,"diagnostics":[{"message":"literal file:///unchanged"}]}})).unwrap();
    assert_eq!(message.as_ref().unwrap()["params"]["uri"], client);
    assert_eq!(
        message.unwrap()["params"]["diagnostics"][0]["message"],
        "literal file:///unchanged"
    );
    let (message, _) = fixture.bridge.outgoing(json!({"method":"textDocument/publishDiagnostics","params":{"uri":"file:///secret","diagnostics":[]}})).unwrap();
    assert!(message.is_none());
    fixture
        .bridge
        .incoming(
            json!({"method":"textDocument/didClose","params":{"textDocument":{"uri":client}}}),
        )
        .unwrap();
    assert!(fixture.bridge.outgoing(json!({"method":"textDocument/publishDiagnostics","params":{"uri":worker,"diagnostics":[]}})).unwrap().0.is_none());
}

#[test]
fn pending_requests_are_bounded_and_server_requests_cannot_reach_the_client() {
    let mut fixture = Fixture::new();
    fixture.initialize();
    for id in 1..=256 {
        fixture
            .bridge
            .incoming(json!({"id":id,"method":"completionItem/resolve","params":{"label":"item"}}))
            .unwrap();
    }
    assert!(matches!(
        fixture
            .bridge
            .incoming(json!({"id":257,"method":"completionItem/resolve","params":{}})),
        Err(MessageError::Capacity)
    ));
    let (client, local) = fixture
        .bridge
        .outgoing(json!({"id":1000,"method":"workspace/applyEdit","params":{"edit":{}}}))
        .unwrap();
    assert!(client.is_none());
    assert_eq!(local.unwrap()["result"], Value::Null);
}
