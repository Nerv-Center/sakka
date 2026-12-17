use super::*;

/// Once stopped, the writer takes the rest of the archive without sending it,
/// so the ZIP writer's finish, which also runs when it drops, succeeds.
#[test]
fn a_stopped_archive_finishes_without_sending_more() {
    let (chunks, mut receiver) = mpsc::channel(CHUNKS_WAITING);
    let mut zip = zip::ZipWriter::new_stream(ChunkWriter {
        chunks,
        pending: Vec::new(),
        stopped: Arc::new(AtomicBool::new(true)),
    });
    zip.start_file("a.bin", zip::write::SimpleFileOptions::default())
        .expect("start a file");
    zip.write_all(&[1; 1024]).expect("write the file");
    zip.finish()
        .expect("finish the archive")
        .into_inner()
        .flush()
        .expect("flush");
    assert!(receiver.try_recv().is_err(), "a chunk was sent");
}
