//! HTTP/2 wire regressions for unread body disposal and small-frame queue limits.
//! A PING ACK proves that DATA reached h2 before each body is discarded or retained.
//! These tests exercise the library over in-memory async IO, not Sakka's router.

#![cfg(feature = "serve")]

use anyhow::{Context, Result, ensure};
use axum::http::Request;
use tokio::io::{AsyncReadExt, AsyncWriteExt, DuplexStream};
use tokio::sync::mpsc;
use tokio::time::{Duration, timeout};

const DEADLINE: Duration = Duration::from_secs(10);
const INITIAL_WINDOW: u32 = 65_535;
const ENHANCE_YOUR_CALM: u32 = 11;

struct Frame {
    kind: u8,
    flags: u8,
    stream: u32,
    payload: Vec<u8>,
}

#[derive(Debug)]
enum Barrier {
    Processed(usize),
    Rejected,
}

#[derive(Debug, PartialEq, Eq)]
enum PeerOutcome {
    Completed,
    Rejected {
        response: usize,
        code: u32,
        debug: Vec<u8>,
    },
}

// Abort the driver even if an assertion, peer failure, or timeout drops the probe.
struct ConnectionDriver(tokio::task::AbortHandle);

impl Drop for ConnectionDriver {
    fn drop(&mut self) {
        self.0.abort();
    }
}

async fn write_frame(
    io: &mut DuplexStream,
    kind: u8,
    flags: u8,
    stream: u32,
    payload: &[u8],
) -> Result<()> {
    let length = payload.len() as u32;
    let mut header = [0; 9];
    header[..3].copy_from_slice(&length.to_be_bytes()[1..]);
    header[3] = kind;
    header[4] = flags;
    header[5..].copy_from_slice(&stream.to_be_bytes());
    io.write_all(&header).await?;
    io.write_all(payload).await?;
    Ok(())
}

async fn read_frame(io: &mut DuplexStream) -> Result<Frame> {
    let mut header = [0; 9];
    io.read_exact(&mut header).await?;
    let length = u32::from_be_bytes([0, header[0], header[1], header[2]]) as usize;
    ensure!(length < 65_536, "unexpectedly large probe frame: {length}");
    let mut payload = vec![0; length];
    io.read_exact(&mut payload).await?;
    Ok(Frame {
        kind: header[3],
        flags: header[4],
        stream: u32::from_be_bytes(header[5..].try_into()?) & 0x7fff_ffff,
        payload,
    })
}

async fn raw_peer(
    mut io: DuplexStream,
    barriers: mpsc::Sender<Barrier>,
    limit: usize,
) -> Result<PeerOutcome> {
    let mut preface = [0; 24];
    io.read_exact(&mut preface).await?;
    ensure!(
        &preface == b"PRI * HTTP/2.0\r\n\r\nSM\r\n\r\n",
        "invalid client preface"
    );
    write_frame(&mut io, 4, 0, 0, &[]).await?; // SETTINGS

    for response in 1..=limit {
        let stream = loop {
            let frame = read_frame(&mut io).await?;
            if frame.kind == 4 && frame.flags & 1 == 0 {
                write_frame(&mut io, 4, 1, 0, &[]).await?;
            }
            ensure!(frame.kind != 7, "GOAWAY before request {response}");
            if frame.kind == 1 {
                ensure!(frame.flags & 4 != 0, "request HEADERS unexpectedly split");
                break frame.stream;
            }
        };
        write_frame(&mut io, 1, 4, stream, &[0x88]).await?; // HPACK :status 200
        write_frame(&mut io, 0, 0, stream, b"x").await?; // Non-EOS DATA is budgeted.
        write_frame(&mut io, 1, 5, stream, &[]).await?; // EOS trailers finish response.
        let ping = (response as u64).to_be_bytes();
        write_frame(&mut io, 6, 0, 0, &ping).await?;

        loop {
            let frame = read_frame(&mut io).await?;
            if frame.kind == 4 && frame.flags & 1 == 0 {
                write_frame(&mut io, 4, 1, 0, &[]).await?;
            }
            if frame.kind == 7 {
                ensure!(frame.payload.len() >= 8, "truncated GOAWAY");
                barriers.send(Barrier::Rejected).await?;
                return Ok(PeerOutcome::Rejected {
                    response,
                    code: u32::from_be_bytes(frame.payload[4..8].try_into()?),
                    debug: frame.payload[8..].to_vec(),
                });
            }
            if frame.kind == 6 && frame.flags & 1 != 0 && frame.payload == ping {
                break;
            }
        }
        barriers.send(Barrier::Processed(response)).await?;
    }
    Ok(PeerOutcome::Completed)
}

async fn client(
    io: DuplexStream,
    mut barriers: mpsc::Receiver<Barrier>,
    limit: usize,
    retain: bool,
) -> Result<usize> {
    let mut builder = h2::client::Builder::new();
    builder.initial_connection_window_size(INITIAL_WINDOW);
    let (mut sender, connection) = builder.handshake::<_, bytes::Bytes>(io).await?;
    let task = tokio::spawn(connection);
    let _driver = ConnectionDriver(task.abort_handle());
    let mut retained = Vec::new();
    let mut processed = 0;

    for response in 1..=limit {
        std::future::poll_fn(|cx| sender.poll_ready(cx)).await?;
        let request = Request::builder().uri("https://example.test/").body(())?;
        let (response_future, _send) = sender.send_request(request, true)?;
        let response_body = response_future.await?.into_body();
        match barriers.recv().await.context("wire barrier closed")? {
            Barrier::Processed(number) => {
                ensure!(number == response, "wire barrier out of order");
            }
            Barrier::Rejected => break,
        }
        // No DATA is read. In discard mode the preceding body is gone before
        // opening the next request, so the failure cannot be a growing queue.
        if retain {
            retained.push(response_body);
        } else {
            drop(response_body);
        }
        processed += 1;
    }
    Ok(processed)
}

async fn probe(limit: usize, retain: bool) -> (usize, PeerOutcome) {
    timeout(DEADLINE, async {
        let (client_io, peer_io) = tokio::io::duplex(4_096);
        let (barriers_tx, barriers_rx) = mpsc::channel(1);
        let (peer, client) = tokio::join!(
            raw_peer(peer_io, barriers_tx, limit),
            client(client_io, barriers_rx, limit, retain),
        );
        (
            client.expect("h2 probe client"),
            peer.expect("h2 probe peer"),
        )
    })
    .await
    .expect("HTTP/2 wire regression exceeded ten-second deadline")
}

#[tokio::test]
async fn discarded_bodies_replenish_small_data_frame_budget() {
    let (processed, peer) = probe(120, false).await;
    assert_eq!(processed, 120, "discarded DATA leaked frame budget");
    assert_eq!(peer, PeerOutcome::Completed);
}

#[tokio::test]
async fn retained_bodies_still_enforce_small_data_frame_budget() {
    let (processed, peer) = probe(160, true).await;
    // h2 0.4.20's default budget is half the configured 65,535-byte window.
    // Each unread non-EOS one-byte DATA frame charges 255 bytes of overhead.
    assert_eq!(processed, 128);
    assert_eq!(
        peer,
        PeerOutcome::Rejected {
            response: 129,
            code: ENHANCE_YOUR_CALM,
            debug: b"too_many_data_frames".to_vec(),
        }
    );
}
