//! Which `#media` and `#youtube` calls become media blocks, and which stay source.
use crate::EditorSource;
use serde_json::{Value, json};

const IMPORT: &str = "#import \"sakka.typ\": media\n\n";

fn project(body: &str) -> Value {
    serde_json::to_value(EditorSource::open(0, body.into()).unwrap().project()).unwrap()
}

fn last_node(body: &str) -> Value {
    project(body)["nodes"]
        .as_array()
        .unwrap()
        .last()
        .unwrap()
        .clone()
}

fn slice(body: &str, range: &Value) -> String {
    let from = range["from"].as_u64().unwrap() as usize;
    let to = range["to"].as_u64().unwrap() as usize;
    body[from..to].to_owned()
}

fn argument_names(node: &Value) -> Vec<String> {
    node["media"]["arguments"]
        .as_array()
        .unwrap()
        .iter()
        .map(|argument| argument["name"].as_str().unwrap().to_owned())
        .collect()
}

fn assert_opaque(body: &str) {
    let node = last_node(body);
    assert_eq!(node["kind"], "opaque", "{body}: {node}");
    assert!(node.get("media").is_none(), "{body}: {node}");
}

fn argument_value(body: &str, name: &str) -> Value {
    let node = last_node(body);
    assert_eq!(node["role"], "media", "{body}: {node}");
    node["media"]["arguments"]
        .as_array()
        .unwrap()
        .iter()
        .find(|argument| argument["name"] == name)
        .unwrap_or_else(|| panic!("{body}: no {name} in {node}"))["value"]
        .clone()
}

#[test]
fn media_after_sakka_import_is_a_media_block() {
    let body = format!("{IMPORT}#media(\"a.jpg\", alt: \"A cat\", width: 50%, align: center)");
    let projection = project(&body);
    let node = &projection["nodes"][1];
    assert_eq!(node["kind"], "editable", "{projection}");
    assert_eq!(node["role"], "media");
    assert_eq!(node["text"], "");
    assert_eq!(node["capabilities"], json!([]));
    assert_eq!(slice(&body, &node["range"]), &body[IMPORT.len()..]);
    let media = &node["media"];
    assert_eq!(media["call"], "media");
    assert_eq!(media["kind"], "image");
    assert_eq!(media["source"]["value"], "a.jpg");
    assert_eq!(slice(&body, &media["source"]["valueRange"]), "\"a.jpg\"");
    assert_eq!(argument_names(node), ["alt", "width", "align"]);
    assert_eq!(
        media["arguments"][0]["value"],
        json!({"kind": "string", "value": "A cat"})
    );
    assert_eq!(
        media["arguments"][1]["value"],
        json!({"kind": "ratio", "percent": 50.0})
    );
    assert_eq!(
        media["arguments"][2]["value"],
        json!({"kind": "align", "value": "center"})
    );
}

#[test]
fn media_lengths_auto_none_and_strings_are_literal_values() {
    let body = format!(
        "{IMPORT}#media(\"a.jpg\", width: 12.5pt, height: auto, caption: none, fit: \"contain\", scaling: \"smooth\", align: \"right\")"
    );
    assert_eq!(
        argument_value(&body, "width"),
        json!({"kind": "length", "value": 12.5, "unit": "pt"})
    );
    assert_eq!(argument_value(&body, "height"), json!({"kind": "auto"}));
    assert_eq!(argument_value(&body, "caption"), json!({"kind": "none"}));
    assert_eq!(
        argument_value(&body, "fit"),
        json!({"kind": "string", "value": "contain"})
    );
    assert_eq!(
        argument_value(&body, "align"),
        json!({"kind": "string", "value": "right"})
    );
}

#[test]
fn decorative_true_is_a_bool_argument() {
    let body = format!("{IMPORT}#media(\"a.png\", decorative: true)");
    let node = last_node(&body);
    assert_eq!(argument_names(&node), ["decorative"]);
    assert_eq!(
        argument_value(&body, "decorative"),
        json!({"kind": "bool", "value": true})
    );
}

#[test]
fn decorative_false_is_a_bool_argument() {
    let body = format!("{IMPORT}#media(\"a.png\", alt: \"A cat\", decorative: false)");
    let node = last_node(&body);
    assert_eq!(argument_names(&node), ["alt", "decorative"]);
    assert_eq!(
        argument_value(&body, "decorative"),
        json!({"kind": "bool", "value": false})
    );
}

#[test]
fn decorative_string_is_opaque() {
    assert_opaque(&format!("{IMPORT}#media(\"a.png\", decorative: \"yes\")"));
}

#[test]
fn youtube_refuses_decorative() {
    assert_opaque("#import \"sakka.typ\": youtube\n\n#youtube(\"abc\", decorative: true)");
}

#[test]
fn video_extension_makes_a_video_block() {
    for source in ["clip.MP4", "a.webm", "b.mov", "c.ogg", "d.OGV"] {
        let node = last_node(&format!("{IMPORT}#media(\"{source}\")"));
        assert_eq!(node["media"]["kind"], "video", "{source}: {node}");
    }
    let node = last_node(&format!("{IMPORT}#media(\"mp4.png\")"));
    assert_eq!(node["media"]["kind"], "image");
}

#[test]
fn youtube_after_import_is_a_youtube_block() {
    let body = "#import \"sakka.typ\": media, youtube\n\n#youtube(\"https://youtu.be/x\", width: 80%, height: 300pt)";
    let node = last_node(body);
    assert_eq!(node["role"], "media", "{node}");
    assert_eq!(node["media"]["call"], "youtube");
    assert_eq!(node["media"]["kind"], "youtube");
    assert_eq!(node["media"]["source"]["value"], "https://youtu.be/x");
    assert_eq!(argument_names(&node), ["width", "height"]);
    for argument in ["alt: \"x\"", "caption: \"x\"", "fit: \"x\""] {
        assert_opaque(&format!(
            "#import \"sakka.typ\": youtube\n\n#youtube(\"https://youtu.be/x\", {argument})"
        ));
    }
}

#[test]
fn image_call_stays_opaque() {
    let projection = project("#image(\"karens-prison-1.png\")");
    assert_eq!(projection["nodes"].as_array().unwrap().len(), 1);
    assert_eq!(projection["nodes"][0]["kind"], "opaque");
    assert_opaque(&format!("{IMPORT}#image(\"karens-prison-1.png\")"));
    assert_opaque("#import \"sakka.typ\": *\n\n#image(\"karens-prison-1.png\")");
}

#[test]
fn media_without_import_stays_opaque() {
    assert_opaque("#media(\"a.jpg\")");
    assert_opaque("#youtube(\"https://youtu.be/x\")");
    assert_opaque("#import \"other.typ\": media\n\n#media(\"a.jpg\")");
    assert_opaque("#import \"sakka.typ\": youtube\n\n#media(\"a.jpg\")");
    // The import has to come before the call.
    let body = "#media(\"a.jpg\")\n\n#import \"sakka.typ\": media";
    assert_eq!(project(body)["nodes"][0]["kind"], "opaque");
}

#[test]
fn renamed_or_shadowed_names_stay_opaque() {
    assert_opaque("#import \"sakka.typ\": media as m\n\n#media(\"a.jpg\")");
    assert_opaque("#import \"sakka.typ\": media as m\n\n#m(\"a.jpg\")");
    for shadow in [
        "#let media(x) = x",
        "#let media = image",
        "#import \"other.typ\": media",
        "#import \"other.typ\": *",
        "#import \"media.typ\"",
        "#import \"other.typ\" as media",
        "#import \"sakka.typ\" as media",
        "= Title #let media(x) = x",
        "Some text #let media(x) = x more",
    ] {
        assert_opaque(&format!("{IMPORT}{shadow}\n\n#media(\"a.jpg\")"));
    }
    // A later sakka.typ import binds the name again.
    let body =
        format!("{IMPORT}#let media(x) = x\n\n#import \"sakka.typ\": media\n\n#media(\"a.jpg\")");
    assert_eq!(last_node(&body)["role"], "media");
    // A renamed-module import of the same item, or one with no item list,
    // leaves the name bound to sakka.typ.
    for import in ["#import \"sakka.typ\" as s: media", "#import \"sakka.typ\""] {
        let body = format!("{IMPORT}{import}\n\n#media(\"a.jpg\")");
        let projection = project(&body);
        assert_eq!(
            projection["nodes"].as_array().unwrap().last().unwrap()["role"],
            "media",
            "{body}: {projection}"
        );
        assert!(projection.get("mediaInsertionEnd").is_none(), "{body}");
    }
}

#[test]
fn wildcard_import_binds_media() {
    let node = last_node("#import \"sakka.typ\": *\n\n#media(\"a.jpg\", alt: \"x\")");
    assert_eq!(node["role"], "media", "{node}");
    let node = last_node("#import \"sakka.typ\": *\n\n#youtube(\"https://youtu.be/x\")");
    assert_eq!(node["role"], "media", "{node}");
}

#[test]
fn computed_or_unknown_arguments_stay_opaque() {
    for arguments in [
        "\"a.jpg\", alt: \"a\" + \"b\"",
        "\"a.jpg\", fit: f",
        "\"a.jpg\", foo: 1",
        "\"a.jpg\", ..args",
        "\"a.jpg\", height: 1fr",
        "\"a.jpg\", width: 90deg",
        "\"a.jpg\", width: 1e400pt",
        "\"a.jpg\", align: top",
        "\"a.jpg\", align: center + horizon",
        "\"a.jpg\", alt: none",
        "\"a.jpg\", scaling: auto",
        "\"a.jpg\", alt: \"x\", alt: \"y\"",
        "\"a.jpg\", \"b.jpg\"",
        "alt: \"x\", \"a.jpg\"",
        "path",
        "",
    ] {
        assert_opaque(&format!("{IMPORT}#media({arguments})"));
    }
    assert_opaque(&format!("{IMPORT}#media(\"a.jpg\")[caption]"));
}

#[test]
fn comment_in_arguments_stays_opaque() {
    for arguments in [
        "\"a.jpg\", /* keep */ alt: \"x\"",
        "\"a.jpg\", // keep\n alt: \"x\"",
        "\"a.jpg\", caption: [a /* keep */ b]",
    ] {
        assert_opaque(&format!("{IMPORT}#media({arguments})"));
    }
}

#[test]
fn rich_caption_stays_opaque() {
    for caption in [
        "[*bold*]",
        "[_em_]",
        "[`raw`]",
        "[a #b c]",
        "[a \\ b]",
        "[a <label>]",
        "[@ref]",
        "[a\n\nb]",
    ] {
        assert_opaque(&format!("{IMPORT}#media(\"a.jpg\", caption: {caption})"));
    }
    assert_eq!(
        argument_value(
            &format!("{IMPORT}#media(\"a.jpg\", caption: [plain])"),
            "caption"
        ),
        json!({"kind": "content", "text": "plain"})
    );
    assert_eq!(
        argument_value(
            &format!("{IMPORT}#media(\"a.jpg\", caption: [two\n   words \\#1])"),
            "caption"
        ),
        json!({"kind": "content", "text": "two words #1"})
    );
}

#[test]
fn caption_reads_shorthands_as_characters() {
    for (caption, text) in [
        ("[Wait...]", "Wait\u{2026}"),
        ("[a -- b]", "a \u{2013} b"),
        ("[costs -5]", "costs \u{2212}5"),
        ("[x---y]", "x\u{2014}y"),
        ("[a~b]", "a\u{a0}b"),
        ("[co-?op]", "co\u{ad}op"),
    ] {
        assert_eq!(
            argument_value(
                &format!("{IMPORT}#media(\"a.jpg\", caption: {caption})"),
                "caption"
            ),
            json!({"kind": "content", "text": text}),
            "{caption}"
        );
    }
    for caption in ["[a #x b]", "[a *b* c]"] {
        assert_opaque(&format!("{IMPORT}#media(\"a.jpg\", caption: {caption})"));
    }
}

#[test]
fn content_caption_keeps_smart_quotes() {
    assert_eq!(
        argument_value(
            &format!("{IMPORT}#media(\"cat.jpg\", caption: [Karen's cat])"),
            "caption"
        ),
        json!({"kind": "content", "text": "Karen's cat"})
    );
}

#[test]
fn escaped_quote_in_alt_is_decoded() {
    assert_eq!(
        argument_value(
            &format!("{IMPORT}#media(\"a.jpg\", alt: \"A \\\"cat\\\"\")"),
            "alt"
        ),
        json!({"kind": "string", "value": "A \"cat\""})
    );
}

#[test]
fn inline_media_call_stays_opaque_inline() {
    let projection = project(&format!("{IMPORT}text #media(\"a.jpg\") more"));
    let node = projection["nodes"].as_array().unwrap().last().unwrap();
    assert_eq!(node["kind"], "editable", "{projection}");
    assert!(node.get("role").is_none(), "{projection}");
    assert!(node.get("media").is_none(), "{projection}");
    let children = node["children"].as_array().unwrap();
    assert!(
        children.iter().any(|child| child["kind"] == "opaque"),
        "{projection}"
    );
}

#[test]
fn argument_ranges_remove_cleanly() {
    let body = format!("{IMPORT}#media(\"a.jpg\", alt: \"x\", width: 50%)");
    let node = last_node(&body);
    let arguments = node["media"]["arguments"].as_array().unwrap();
    assert_eq!(slice(&body, &arguments[0]["range"]), "alt: \"x\"");
    assert_eq!(slice(&body, &arguments[0]["valueRange"]), "\"x\"");
    assert_eq!(slice(&body, &arguments[0]["removeRange"]), ", alt: \"x\"");
    assert_eq!(slice(&body, &arguments[1]["removeRange"]), ", width: 50%");
    assert_eq!(slice(&body, &arguments[1]["valueRange"]), "50%");
    let append_at = node["media"]["appendAt"].as_u64().unwrap() as usize;
    assert_eq!(append_at, body.find("50%").unwrap() + 3);

    // Without arguments, new ones go after the source; a trailing comma stays after them.
    let body = format!("{IMPORT}#media(\n  \"a.jpg\",\n  alt: \"x\",\n)");
    let node = last_node(&body);
    assert_eq!(
        slice(&body, &node["media"]["arguments"][0]["removeRange"]),
        ",\n  alt: \"x\""
    );
    assert_eq!(
        node["media"]["appendAt"].as_u64().unwrap() as usize,
        body.find("\"x\"").unwrap() + 3
    );
    let body = format!("{IMPORT}#media(\"a.jpg\")");
    let node = last_node(&body);
    assert_eq!(
        node["media"]["appendAt"].as_u64().unwrap() as usize,
        body.find(")").unwrap()
    );
}

#[test]
fn sakka_import_and_insertion_end_are_reported() {
    let body = "Intro\n\n#import \"sakka.typ\": media, youtube\n\n#import \"sakka.typ\": *\n\nText\n\n#let youtube(x) = x\n\n#let media(x) = x";
    let projection = project(body);
    let import = &projection["sakkaImport"];
    assert_eq!(
        slice(body, &import["range"]),
        "#import \"sakka.typ\": media, youtube"
    );
    assert_eq!(
        import["itemsEnd"].as_u64().unwrap() as usize,
        body.find("youtube\n").unwrap() + "youtube".len()
    );
    assert_eq!(import["names"], json!(["media", "youtube"]));
    assert_eq!(import["wildcard"], false);
    assert_eq!(
        projection["mediaInsertionEnd"].as_u64().unwrap() as usize,
        body.find("#let youtube").unwrap()
    );

    let projection = project("#import \"sakka.typ\": *\n\n#media(\"a.jpg\")");
    assert_eq!(projection["sakkaImport"]["wildcard"], true);
    assert_eq!(projection["sakkaImport"]["names"], json!([]));
    assert_eq!(projection["sakkaImport"]["itemsEnd"], json!(22));

    // Only unrenamed names are listed; a trailing comma stays after itemsEnd.
    let body = "#import \"sakka.typ\": (media, x as y, z.w,)";
    let import = &project(body)["sakkaImport"];
    assert_eq!(import["names"], json!(["media"]));
    assert_eq!(
        import["itemsEnd"].as_u64().unwrap() as usize,
        body.find(",)").unwrap()
    );
}

#[test]
fn import_without_items_binds_nothing() {
    for import in ["#import \"sakka.typ\"", "#import \"sakka.typ\" as sakka"] {
        let body = format!("{import}\n\n#media(\"a.jpg\")");
        let projection = project(&body);
        assert!(projection.get("sakkaImport").is_none(), "{projection}");
        assert_opaque(&body);
    }
}

#[test]
fn insertion_end_is_absent_without_shadowing() {
    for body in [
        "Text",
        "#import \"sakka.typ\": media\n\n#media(\"a.jpg\")",
        "#let other(x) = x\n\n#import \"other.typ\": table",
    ] {
        let projection = project(body);
        assert!(
            projection.get("mediaInsertionEnd").is_none(),
            "{body}: {projection}"
        );
    }
}

#[test]
fn renamed_module_import_binds_its_items() {
    let import = "#import \"sakka.typ\" as s: media";
    let body = format!("{import}\n\n#media(\"a.jpg\")");
    let projection = project(&body);
    let node = projection["nodes"].as_array().unwrap().last().unwrap();
    assert_eq!(node["role"], "media", "{projection}");
    let reported = &projection["sakkaImport"];
    assert_eq!(slice(&body, &reported["range"]), import, "{projection}");
    assert_eq!(reported["itemsEnd"], json!(import.len()));
    assert_eq!(reported["names"], json!(["media"]));
    assert_eq!(reported["wildcard"], json!(false));
    assert!(
        projection.get("mediaInsertionEnd").is_none(),
        "{projection}"
    );
}

#[test]
fn renamed_module_import_can_shadow() {
    let shadow = "#import \"sakka.typ\" as s: youtube as media";
    let body = format!("{IMPORT}{shadow}\n\n#media(\"a.jpg\")");
    assert_opaque(&body);
    assert_eq!(project(&body)["mediaInsertionEnd"], json!(IMPORT.len()));
}

#[test]
fn assignment_shadows_media() {
    for shadow in [
        "#(media = image)",
        "#{ media = image }",
        "#((media, x) = (image, 1))",
        "#{ media += none }",
        "#let f() = { media = image }",
        "Text [#(media = image)] more",
    ] {
        let body = format!("{IMPORT}{shadow}\n\n#media(\"a.jpg\")");
        assert_opaque(&body);
        // The bound sits at the `#` of the expression that assigns.
        assert_eq!(
            project(&body)["mediaInsertionEnd"],
            json!(IMPORT.len() + shadow.find('#').unwrap()),
            "{body}"
        );
    }
}

#[test]
fn byte_offsets_hold_for_crlf_and_non_ascii() {
    let call = "#media(\"ä.jpg\",\r\n  alt: \"ø\")";
    let body = format!("{IMPORT}Ünï 日本語\r\n\r\n{call}");
    let node = last_node(&body);
    assert_eq!(node["role"], "media", "{node}");
    assert_eq!(slice(&body, &node["range"]), call);
    let media = &node["media"];
    assert_eq!(media["source"]["value"], "ä.jpg");
    assert_eq!(slice(&body, &media["source"]["valueRange"]), "\"ä.jpg\"");
    let alt = &media["arguments"][0];
    assert_eq!(slice(&body, &alt["range"]), "alt: \"ø\"");
    assert_eq!(slice(&body, &alt["valueRange"]), "\"ø\"");
    assert_eq!(slice(&body, &alt["removeRange"]), ",\r\n  alt: \"ø\"");
    let append_at = media["appendAt"].as_u64().unwrap() as usize;
    assert_eq!(&body[append_at..], ")");
}
