use super::*;
use std::io::Cursor;

fn request() -> CompileRequest {
    CompileRequest {
        data: vec![],
        body: "= 桜\n#import \"helpers.typ\": greet\n#greet(\"夜\")".into(),
        modules: vec![(
            "helpers.typ".into(),
            "#let greet(name) = [Hello #name]".into(),
        )],
        spoiler_labels_json: "{\"en\":\"Reveal\"}".into(),
        media_base: "/media".into(),
    }
}

#[test]
fn helper_heavy_request_uses_bounded_batches_and_preserves_every_byte() {
    #[derive(Default)]
    struct Writes {
        bytes: Vec<u8>,
        calls: usize,
    }
    impl Write for Writes {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            self.calls += 1;
            self.bytes.extend_from_slice(bytes);
            Ok(bytes.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    let mut source = request();
    source.modules = (0..MAX_MODULES)
        .map(|n| (format!("helper{n}.typ"), "#let x = 1".repeat(16)))
        .collect();
    let mut output = Writes::default();
    write_request(&mut output, &source).unwrap();
    assert!(
        output.calls <= 16,
        "{} pipe writes for small helpers",
        output.calls
    );
    assert_eq!(
        read_request(&mut Cursor::new(output.bytes)).unwrap(),
        source
    );
}

#[test]
fn buffered_frame_flush_errors_reach_the_caller() {
    struct Broken;
    impl Write for Broken {
        fn write(&mut self, _: &[u8]) -> std::io::Result<usize> {
            Err(std::io::ErrorKind::BrokenPipe.into())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    assert!(matches!(
        write_request(&mut Broken, &request()),
        Err(CompileError::Protocol(_))
    ));
    assert!(matches!(
        write_response(&mut Broken, &Ok("<p>hello</p>".into())),
        Err(CompileError::Protocol(_))
    ));
}

#[test]
fn helper_heavy_request_does_not_read_the_pipe_once_per_field() {
    struct Reads {
        bytes: Cursor<Vec<u8>>,
        calls: usize,
    }
    impl Read for Reads {
        fn read(&mut self, bytes: &mut [u8]) -> std::io::Result<usize> {
            self.calls += 1;
            self.bytes.read(bytes)
        }
    }
    let mut source = request();
    source.modules = (0..MAX_MODULES)
        .map(|n| (format!("helper{n}.typ"), "#let x = 1".repeat(16)))
        .collect();
    let mut wire = Vec::new();
    write_request(&mut wire, &source).unwrap();
    let mut input = Reads {
        bytes: Cursor::new(wire),
        calls: 0,
    };
    assert_eq!(read_request(&mut input).unwrap(), source);
    assert!(
        input.calls <= 16,
        "{} pipe reads for small helpers",
        input.calls
    );
}

#[test]
fn virtual_sources_and_unicode_survive_transport() {
    let expected = request();
    let mut wire = Vec::new();
    write_request(&mut wire, &expected).unwrap();
    assert_eq!(read_request(&mut Cursor::new(wire)).unwrap(), expected);
}

#[test]
fn oversized_manifest_is_rejected_before_payload_read() {
    let mut wire = b"SAKKAC02".to_vec();
    wire.extend(u64::MAX.to_be_bytes());
    assert!(matches!(
        read_request(&mut Cursor::new(wire)),
        Err(CompileError::InvalidInput(_))
    ));
}

#[test]
fn reserved_escaping_and_duplicate_module_names_are_rejected() {
    for name in [
        "../bad.typ",
        "dir/file.typ",
        "dir\\file.typ",
        "C:bad.typ",
        "SAKKA.typ",
        "bad\0.typ",
    ] {
        let mut source = request();
        source.modules.push((name.into(), "= bad".into()));
        assert!(
            matches!(
                write_request(&mut Vec::new(), &source),
                Err(CompileError::InvalidInput(_))
            ),
            "{name:?}"
        );
    }
    let mut source = request();
    source
        .modules
        .push(("helpers.typ".into(), "= different".into()));
    assert!(matches!(
        write_request(&mut Vec::new(), &source),
        Err(CompileError::InvalidInput(_))
    ));
}

fn raw_request(manifest: serde_json::Value, data: &[u8]) -> Vec<u8> {
    let json = serde_json::to_vec(&manifest).unwrap();
    let mut bytes = b"SAKKAC02".to_vec();
    bytes.extend((json.len() as u64).to_be_bytes());
    bytes.extend(json);
    bytes.extend(data);
    bytes
}

#[test]
fn request_boundaries_reject_truncation_trailing_data_and_invalid_utf8() {
    let mut valid = Vec::new();
    write_request(&mut valid, &request()).unwrap();
    for end in 0..valid.len() {
        assert!(
            read_request(&mut Cursor::new(&valid[..end])).is_err(),
            "length {end}"
        );
    }
    valid.push(0);
    assert!(read_request(&mut Cursor::new(valid)).is_err());
    let manifest = serde_json::json!({"body_bytes":1, "data":[],"modules":[], "labels":"{}", "media":"/media"});
    assert!(read_request(&mut Cursor::new(raw_request(manifest, &[255]))).is_err());
}

#[test]
fn source_lengths_and_counts_are_checked_before_payload_allocation() {
    for manifest in [
        serde_json::json!({"body_bytes":MAX_DOCUMENT_BYTES + 1, "data":[],"modules":[], "labels":"", "media":""}),
        serde_json::json!({"body_bytes":0, "data":[],"modules":[{"name":"a.typ", "bytes":u64::MAX}], "labels":"", "media":""}),
        serde_json::json!({"body_bytes":MAX_DOCUMENT_BYTES, "data":[],"modules":[{"name":"a.typ", "bytes":MAX_SOURCE_BYTES}], "labels":"", "media":""}),
        serde_json::json!({"body_bytes":0, "data":[],"modules":(0..257).map(|n| serde_json::json!({"name":format!("{n}.typ"), "bytes":0})).collect::<Vec<_>>(), "labels":"", "media":""}),
    ] {
        assert!(matches!(
            read_request(&mut Cursor::new(raw_request(manifest, &[]))),
            Err(CompileError::InputLimit)
        ));
    }
    let mut source = request();
    source.body = "x".repeat(MAX_DOCUMENT_BYTES + 1);
    let mut output = Vec::new();
    assert!(validate_request(&source).is_err());
    assert!(write_request(&mut output, &source).is_err());
    assert!(output.is_empty());
}

#[test]
fn responses_are_bounded_typed_and_have_one_result() {
    for expected in [
        Ok("<p>桜</p>".to_owned()),
        Err(CompileError::Source("invalid source".into())),
        Err(CompileError::OutputLimit),
    ] {
        let mut wire = Vec::new();
        write_response(&mut wire, &expected).unwrap();
        let received = read_response(&mut Cursor::new(&wire)).unwrap();
        assert_eq!(
            received.as_ref().map_err(ToString::to_string),
            expected.as_ref().map_err(ToString::to_string)
        );
        wire.push(0);
        assert!(read_response(&mut Cursor::new(wire)).is_err());
    }
    let mut wire = b"SAKKAR01".to_vec();
    wire.push(0);
    wire.extend(u64::MAX.to_be_bytes());
    assert!(matches!(
        read_response(&mut Cursor::new(wire)),
        Err(CompileError::OutputLimit)
    ));
    assert!(
        write_response(
            &mut Vec::new(),
            &Ok("x".repeat(super::super::MAX_HTML_BYTES + 1))
        )
        .is_err()
    );
}

#[test]
fn response_rejects_bad_order_and_truncation() {
    let mut wire = Vec::new();
    write_response(&mut wire, &Ok("Hello".to_owned())).unwrap();
    for end in 0..wire.len() {
        assert!(read_response(&mut Cursor::new(&wire[..end])).is_err());
    }
    wire[8] = 255;
    assert!(read_response(&mut Cursor::new(wire)).is_err());
}

#[test]
fn unknown_versions_fields_and_excessive_json_depth_are_rejected() {
    let mut wire = Vec::new();
    write_request(&mut wire, &request()).unwrap();
    wire[7] = b'3';
    assert!(read_request(&mut Cursor::new(wire)).is_err());
    let extra = serde_json::json!({"body_bytes":0,"data":[],"modules":[],"labels":"","media":"","path":"/etc/shadow"});
    assert!(read_request(&mut Cursor::new(raw_request(extra, &[]))).is_err());
    let deep = format!("{}0{}", "[".repeat(200), "]".repeat(200));
    let mut wire = b"SAKKAC02".to_vec();
    wire.extend((deep.len() as u64).to_be_bytes());
    wire.extend(deep.as_bytes());
    assert!(read_request(&mut Cursor::new(wire)).is_err());
}

proptest::proptest! {
    #[test]
    fn arbitrary_frames_fail_without_panicking(bytes in proptest::collection::vec(proptest::prelude::any::<u8>(), 0..8192)) {
        let _ = read_request(&mut Cursor::new(&bytes));
        let _ = read_response(&mut Cursor::new(&bytes));
    }
}

#[test]
fn version_two_frame_carries_virtual_csv_without_disk_reads() {
    let csv = "Name,Value\n0012,桜\n".as_bytes();
    let manifest = serde_json::json!({"body_bytes":0,"modules":[],"data":[{"path":"/sakka-data/11111111-2222-4333-8444-555555555555.csv","bytes":csv.len()}],"labels":"{}","media":"/media"});
    let json = serde_json::to_vec(&manifest).unwrap();
    let mut wire = b"SAKKAC02".to_vec();
    wire.extend((json.len() as u64).to_be_bytes());
    wire.extend(json);
    wire.extend(csv);
    let decoded = read_request(&mut Cursor::new(wire));
    let decoded = decoded.unwrap();
    assert_eq!(decoded.data.len(), 1);
    assert_eq!(decoded.data[0].bytes, csv);
    let mut roundtrip = Vec::new();
    write_request(&mut roundtrip, &decoded).unwrap();
    assert_eq!(read_request(&mut Cursor::new(roundtrip)).unwrap(), decoded);
}

#[test]
fn version_one_is_rejected_and_data_lengths_are_checked_before_payload() {
    let mut old = b"SAKKAC01".to_vec();
    old.extend(0u64.to_be_bytes());
    assert!(matches!(
        read_request(&mut Cursor::new(old)),
        Err(CompileError::InvalidInput(_))
    ));
    let path = "/sakka-data/11111111-2222-4333-8444-555555555555.csv";
    for data in [
        serde_json::json!([{"path":path,"bytes":u64::MAX}]),
        serde_json::json!([{"path":path,"bytes":1024*1024+1}]),
        serde_json::json!(
            (0..33)
                .map(|_| serde_json::json!({"path":path,"bytes":0}))
                .collect::<Vec<_>>()
        ),
    ] {
        let manifest =
            serde_json::json!({"body_bytes":0,"modules":[],"data":data,"labels":"","media":""});
        assert!(matches!(
            read_request(&mut Cursor::new(raw_request(manifest, &[]))),
            Err(CompileError::InputLimit)
        ));
    }
    for data in [
        serde_json::json!([{"path":"/sakka-data/../host.csv","bytes":0}]),
        serde_json::json!([{"path":path,"bytes":0},{"path":path,"bytes":0}]),
    ] {
        let manifest =
            serde_json::json!({"body_bytes":0,"modules":[],"data":data,"labels":"","media":""});
        assert!(matches!(
            read_request(&mut Cursor::new(raw_request(manifest, &[]))),
            Err(CompileError::InvalidInput(_))
        ));
    }
}

#[test]
fn csv_payload_is_bounded_utf8_and_counts_toward_the_entire_frame() {
    let path = "/sakka-data/11111111-2222-4333-8444-555555555555.csv";
    let manifest = serde_json::json!({"body_bytes":0,"modules":[],"data":[{"path":path,"bytes":1}],"labels":"","media":""});
    assert!(matches!(
        read_request(&mut Cursor::new(raw_request(manifest.clone(), &[255]))),
        Err(CompileError::InvalidInput(_))
    ));
    assert!(read_request(&mut Cursor::new(raw_request(manifest, &[]))).is_err());
    let combined = serde_json::json!({"body_bytes":MAX_DOCUMENT_BYTES,"modules":[{"name":"a.typ","bytes":MAX_SOURCE_BYTES-MAX_DOCUMENT_BYTES}],"data":[{"path":path,"bytes":1}],"labels":"","media":""});
    assert!(matches!(
        read_request(&mut Cursor::new(raw_request(combined, &[]))),
        Err(CompileError::InputLimit)
    ));
    let mut request = request();
    request
        .data
        .push(sakka_content::compiler::virtual_inputs::VirtualDataFile {
            path: path.into(),
            bytes: vec![255],
        });
    let mut wire = Vec::new();
    assert!(matches!(
        write_request(&mut wire, &request),
        Err(CompileError::InvalidInput(_))
    ));
    assert!(wire.is_empty());
}

fn raw_svg(claimed: u64, data: &[u8]) -> Vec<u8> {
    let mut wire = b"SAKKAS01".to_vec();
    wire.extend(claimed.to_be_bytes());
    wire.extend_from_slice(data);
    wire
}

#[test]
fn an_svg_frame_round_trips() {
    for data in [&b"<svg/>"[..], &[0, 255, b'<'][..], &[][..]] {
        let mut wire = Vec::new();
        write_svg_request(&mut wire, data).unwrap();
        assert_eq!(wire, raw_svg(data.len() as u64, data));
        match read_worker_request(&mut Cursor::new(wire)).unwrap() {
            WorkerRequest::Svg(read) => assert_eq!(read, data),
            WorkerRequest::Compile(_) => panic!("An SVG frame read as a compile request"),
        }
    }
}

#[test]
fn an_svg_frame_over_the_limit_is_refused_before_allocating() {
    for claimed in [MAX_SVG_BYTES as u64 + 1, u64::MAX] {
        assert!(matches!(
            read_worker_request(&mut Cursor::new(raw_svg(claimed, &[]))),
            Err(CompileError::InputLimit)
        ));
    }
}

#[test]
fn an_svg_frame_with_trailing_data_is_refused() {
    assert!(matches!(
        read_worker_request(&mut Cursor::new(raw_svg(1, b"xy"))),
        Err(CompileError::InvalidInput(_))
    ));
    assert!(matches!(
        read_worker_request(&mut Cursor::new(raw_svg(2, b"x"))),
        Err(CompileError::Protocol(_))
    ));
}

#[test]
fn a_compile_frame_still_reads_as_compile() {
    let expected = request();
    let mut wire = Vec::new();
    write_request(&mut wire, &expected).unwrap();
    match read_worker_request(&mut Cursor::new(wire)).unwrap() {
        WorkerRequest::Compile(read) => assert_eq!(read, expected),
        WorkerRequest::Svg(_) => panic!("A compile frame read as an SVG request"),
    }
}

#[test]
fn a_compile_reader_refuses_an_svg_frame() {
    assert!(matches!(
        read_request(&mut Cursor::new(raw_svg(1, b"x"))),
        Err(CompileError::InvalidInput(_))
    ));
}

#[test]
fn an_unknown_magic_is_refused() {
    let mut wire = b"SAKKAX01".to_vec();
    wire.extend(0u64.to_be_bytes());
    assert!(matches!(
        read_worker_request(&mut Cursor::new(wire)),
        Err(CompileError::InvalidInput(_))
    ));
}

#[test]
fn svg_verdicts_round_trip() {
    for (verdict, byte) in [(true, 1), (false, 0)] {
        let mut wire = Vec::new();
        write_svg_verdict(&mut wire, verdict).unwrap();
        assert_eq!(wire, [&b"SAKKAV01"[..], &[byte]].concat());
        assert_eq!(read_svg_verdict(&mut Cursor::new(wire)).unwrap(), verdict);
    }
}

#[test]
fn a_verdict_byte_other_than_0_or_1_is_refused() {
    for byte in [2, b'1', 255] {
        let wire = [&b"SAKKAV01"[..], &[byte]].concat();
        assert!(matches!(
            read_svg_verdict(&mut Cursor::new(wire)),
            Err(CompileError::InvalidInput(_))
        ));
    }
    assert!(matches!(
        read_svg_verdict(&mut Cursor::new(b"SAKKAR01\x01".to_vec())),
        Err(CompileError::InvalidInput(_))
    ));
}

#[test]
fn a_truncated_or_overlong_verdict_is_refused() {
    let valid = b"SAKKAV01\x01";
    for end in 0..valid.len() {
        assert!(matches!(
            read_svg_verdict(&mut Cursor::new(&valid[..end])),
            Err(CompileError::Protocol(_))
        ));
    }
    assert!(matches!(
        read_svg_verdict(&mut Cursor::new(b"SAKKAV01\x01\x00".to_vec())),
        Err(CompileError::InvalidInput(_))
    ));
}
