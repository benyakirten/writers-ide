use super::reply::{self, Attachment, Entry, Kind, Page, Status};
use super::request::{decode, Control, Request, Route, Service};
use super::*;
use serde_json::{json, Value};

const READ: &str = r#"{"v":1,"op":"read","credential":"c","requestId":"1","path":"a"}"#;
const SUBSCRIBE: &str = r#"{"v":1,"op":"subscribeIndex","credential":"c","requestId":"2"}"#;
const CANCEL: &str = r#"{"v":1,"op":"cancel","credential":"c","requestId":"2"}"#;
const ATTACH: &str = r#"{"v":1,"op":"attach","attemptId":"a","ticket":"t"}"#;

#[test]
fn lifecycle_messages_are_distinct() {
    assert!(
        matches!(decode(Route::Activation, ATTACH, false), Ok(Request::Attach { attempt_id, ticket }) if attempt_id == "a" && ticket == "t")
    );
    let confirm = r#"{"v":1,"op":"confirm","attemptId":"a","credential":"c"}"#;
    assert!(matches!(
        decode(Route::Activation, confirm, false),
        Ok(Request::Confirm { .. })
    ));
    let abandon = r#"{"v":1,"op":"abandon","attemptId":"a"}"#;
    assert!(matches!(
        decode(Route::Activation, abandon, false),
        Ok(Request::Abandon { .. })
    ));
    let end = r#"{"v":1,"op":"end","credential":"c"}"#;
    assert!(matches!(
        decode(Route::Activation, end, false),
        Ok(Request::End { .. })
    ));
    for raw in [
        ATTACH.replace("ticket", "credential"),
        confirm.replace("confirm", "end"),
        abandon.replace("abandon", "confirm"),
        end.replace("\"c\"", "\"\""),
    ] {
        assert_eq!(
            decode(Route::Activation, &raw, false).err(),
            Some(Code::InvalidInput)
        );
    }
}

#[test]
fn services_and_control_use_their_own_routes() {
    assert!(
        matches!(decode(Route::Request, READ, false), Ok(Request::Service { operation: Service::Read { path }, .. }) if path == "a")
    );
    let query = r#"{"v":1,"op":"queryIndex","credential":"c","requestId":"3","directory":"."}"#;
    assert!(matches!(
        decode(Route::Request, query, false),
        Ok(Request::Service {
            operation: Service::QueryIndex { after: None, .. },
            ..
        })
    ));
    let mut page: Value = serde_json::from_str(query).unwrap();
    page["after"] = json!("next");
    assert!(
        matches!(decode(Route::Request, &page.to_string(), false), Ok(Request::Service { operation: Service::QueryIndex { after: Some(token), .. }, .. }) if token == "next")
    );
    page["after"] = Value::Null;
    assert_eq!(
        decode(Route::Request, &page.to_string(), false).err(),
        Some(Code::InvalidInput)
    );
    assert!(matches!(
        decode(Route::Request, SUBSCRIBE, true),
        Ok(Request::Service {
            operation: Service::SubscribeIndex,
            ..
        })
    ));
    assert!(matches!(
        decode(Route::Control, CANCEL, false),
        Ok(Request::Control {
            operation: Control::Cancel,
            ..
        })
    ));
    assert!(matches!(
        decode(Route::Control, &CANCEL.replace("cancel", "dispose"), false),
        Ok(Request::Control {
            operation: Control::Dispose,
            ..
        })
    ));
    for (route, raw, channel) in [
        (Route::Request, SUBSCRIBE, false),
        (Route::Request, READ, true),
        (Route::Request, CANCEL, false),
        (Route::Control, READ, false),
        (Route::Control, CANCEL, true),
        (Route::Activation, ATTACH, true),
        (Route::Activation, READ, false),
    ] {
        assert_eq!(decode(route, raw, channel).err(), Some(Code::InvalidInput));
    }
}

const DELIVERY: &str = "0123456789abcdef0123456789abcdef";

fn delivery_message(op: &str, request_id: &str, delivery_id: &str) -> String {
    json!({"v":1,"op":op,"credential":"c","requestId":request_id,"deliveryId":delivery_id})
        .to_string()
}

#[test]
fn delivery_steps_require_exact_fields_routes_and_no_channel() {
    let take = delivery_message("takeIndex", "2", DELIVERY);
    let ack = delivery_message("ackIndex", "2", DELIVERY);
    assert!(matches!(decode(Route::Request, &take, false),
        Ok(Request::TakeIndex { credential, request_id, delivery_id })
        if credential == "c" && request_id == "2" && delivery_id == DELIVERY));
    assert!(matches!(decode(Route::Control, &ack, false),
        Ok(Request::AckIndex { credential, request_id, delivery_id })
        if credential == "c" && request_id == "2" && delivery_id == DELIVERY));
    for (route, wrong, raw, op) in [
        (Route::Request, Route::Control, take, "takeIndex"),
        (Route::Control, Route::Request, ack, "ackIndex"),
    ] {
        assert_eq!(decode(wrong, &raw, false).err(), Some(Code::InvalidInput));
        assert_eq!(decode(route, &raw, true).err(), Some(Code::InvalidInput));
        for invalid in [
            CANCEL.replace("cancel", op),
            raw.replace('}', r#", "path":"a"}"#),
            raw.replace('}', r#", "delivery\u0049d":"x"}"#),
            raw.replace(&format!("\"{DELIVERY}\""), "null"),
            raw.replace("\"2\"", "2"),
            raw.replace("\"c\"", "\"\""),
        ] {
            assert_eq!(
                decode(route, &invalid, false).err(),
                Some(Code::InvalidInput)
            );
        }
    }
    for (route, op, channel) in [
        (Route::Request, "subscribeIndex", true),
        (Route::Control, "cancel", false),
        (Route::Control, "dispose", false),
    ] {
        let raw = delivery_message(op, "2", DELIVERY);
        assert_eq!(decode(route, &raw, channel).err(), Some(Code::InvalidInput));
    }
}

#[test]
fn delivery_ids_and_subscription_ids_are_strict_in_both_directions() {
    let status = index_status();
    let reject = |request_id: &str, delivery_id: &str, code| {
        for (route, op) in [(Route::Request, "takeIndex"), (Route::Control, "ackIndex")] {
            let raw = delivery_message(op, request_id, delivery_id);
            assert_eq!(decode(route, &raw, false).err(), Some(code));
        }
        assert_eq!(reply::notice(request_id, delivery_id), Err(code));
        assert_eq!(reply::taken(request_id, delivery_id, &status), Err(code));
    };
    for id in ["", "0", "01", "-1", "１", "2 "] {
        reject(id, DELIVERY, Code::InvalidInput);
    }
    for id in [
        "",
        &DELIVERY[..31],
        &"0".repeat(33),
        &DELIVERY.to_uppercase(),
        &"g".repeat(32),
        &"é".repeat(16),
    ] {
        reject("2", id, Code::InvalidInput);
    }
    let max = "9".repeat(128);
    let subscribe = SUBSCRIBE.replace('2', &max);
    assert!(decode(Route::Request, &subscribe, true).is_ok());
    assert!(reply::notice(&max, DELIVERY).unwrap().len() < 4096);
    let ack = delivery_message("ackIndex", &max, DELIVERY);
    assert!(decode(Route::Control, &ack, false).is_ok());
    let long = max + "0";
    reject(&long, DELIVERY, Code::LimitExceeded);
    assert_eq!(
        decode(Route::Request, &SUBSCRIBE.replace('2', &long), true).err(),
        Some(Code::LimitExceeded)
    );
    assert!(decode(Route::Control, &CANCEL.replace('2', &long), false).is_ok());
    assert!(decode(
        Route::Request,
        &READ.replace("\"1\"", &format!("\"{long}\"")),
        false
    )
    .is_ok());
}

#[test]
fn malformed_inputs_do_not_disclose_payloads() {
    for raw in [
        r#"[1,"read","c","1","a"]"#,
        r#"{"v":1,"op":"read","credential":"c","requestId":"1","path":"a","p\u0061th":"b"}"#,
        r#"{"v":1,"v":1,"op":"read","credential":"c","requestId":"1","path":"a"}"#,
        r#"{"v":1,"op":"read","credential":"c","requestId":"1","path":"a","pluginId":"other"}"#,
        r#"{"v":1,"op":"read","credential":"c","requestId":"1","path":"a","directory":"."}"#,
    ] {
        assert_eq!(
            decode(Route::Request, raw, false).err(),
            Some(Code::InvalidInput)
        );
    }
    for raw in [
        READ.replace(":1,", ":2,"),
        READ.replace(":1,", ":1.0,"),
        READ.replace("read", "write"),
        READ.replace("path", "url"),
        format!("{READ}{{}}"),
        READ.replace("\"a\"", "null"),
    ] {
        assert_eq!(
            decode(Route::Request, &raw, false).err(),
            Some(Code::InvalidInput)
        );
    }
    for id in ["0", "01", "-1", "1.0", "", "１", " 1"] {
        let raw = CANCEL.replace("\"2\"", &format!("\"{id}\""));
        assert_eq!(
            decode(Route::Control, &raw, false).err(),
            Some(Code::InvalidInput)
        );
    }
}

#[test]
fn request_limits_count_encoded_bytes_and_decoded_url_bytes() {
    for (route, raw, cap) in [
        (Route::Activation, ATTACH, 4096),
        (Route::Control, CANCEL, 4096),
        (Route::Request, READ, 65536),
    ] {
        let exact = raw.to_owned() + &" ".repeat(cap - raw.len());
        assert!(decode(route, &exact, false).is_ok());
        assert_eq!(
            decode(route, &(exact + " "), false).err(),
            Some(Code::LimitExceeded)
        );
    }
    let url = format!("https://example.org/{}", "é".repeat((8192 - 20) / 2));
    assert_eq!(url.len(), 8192);
    let raw = json!({"v":1,"op":"open","credential":"c","requestId":"7","url":url})
        .to_string()
        .replace('é', "\\u00e9");
    assert!(
        matches!(decode(Route::Request,&raw,false),Ok(Request::Service { operation: Service::Open { url: decoded }, .. }) if decoded == url)
    );
    assert_eq!(
        decode(Route::Request, &raw.replace("org/", "org/x"), false).err(),
        Some(Code::LimitExceeded)
    );
}

fn json_reply(bytes: Result<Vec<u8>, Code>) -> Value {
    serde_json::from_slice(&bytes.unwrap()).unwrap()
}

#[test]
fn failures_match_the_shared_sdk_fixture() {
    let fixture: Vec<Value> = serde_json::from_str(include_str!(
        "../../../../packages-js/plugins/native-errors.test.json"
    ))
    .unwrap();
    let actual = [
        Code::Revoked,
        Code::Cancelled,
        Code::DeadlineExceeded,
        Code::PermissionDenied,
        Code::InvalidInput,
        Code::Unavailable,
        Code::NotFound,
        Code::FileChanged,
        Code::LimitExceeded,
        Code::UnsupportedEntry,
        Code::Io,
    ]
    .map(|code| json_reply(reply::failure(code)));
    assert_eq!(fixture, actual);
}

#[test]
fn offers_and_replies_are_not_interchangeable() {
    assert_eq!(
        json_reply(reply::offer("a", "t")),
        json!({"v":1,"attemptId":"a","ticket":"t"})
    );
    assert_eq!(
        json_reply(reply::attached(Attachment {
            credential: "c",
            project_files: true,
            external_links: false
        })),
        json!({"v":1,"result":{"credential":"c","projectFiles":true,"externalLinks":false}})
    );
    assert_eq!(json_reply(reply::ack()), json!({"v":1,"result":null}));
    let overhead = reply::offer("a", "").unwrap().len();
    let ticket = "x".repeat(4096 - overhead);
    assert_eq!(reply::offer("a", &ticket).unwrap().len(), 4096);
    assert_eq!(reply::offer("a", &(ticket + "x")), Err(Code::LimitExceeded));
    assert_eq!(
        reply::offer("a", &"\n".repeat(2048)),
        Err(Code::LimitExceeded)
    );
}

fn index_status() -> Status<'static> {
    Status {
        revision: "r",
        initialized: true,
        reconciling: false,
        needs_reconciliation: false,
        last_reconciled_at: None,
        last_error: None,
    }
}

#[test]
fn notices_exclude_status_and_takes_bound_the_whole_success() {
    let mut status = index_status();
    assert_eq!(
        json_reply(reply::notice("2", DELIVERY)),
        json!({"v":1,"requestId":"2","deliveryId":DELIVERY})
    );
    let taken = reply::taken("2", DELIVERY, &status).unwrap();
    assert_eq!(
        serde_json::from_slice::<Value>(&taken).unwrap(),
        json!({"v":1,"result":{"requestId":"2","deliveryId":DELIVERY,"status":status}})
    );
    let revision = "x".repeat(16 * 1024 - taken.len() - 1) + "\n";
    status.revision = &revision;
    assert_eq!(
        reply::taken("2", DELIVERY, &status).unwrap().len(),
        16 * 1024
    );
    assert_eq!(
        reply::taken("22", DELIVERY, &status),
        Err(Code::LimitExceeded)
    );
}

#[test]
fn index_pages_and_status_are_bounded_separately() {
    let status = index_status();
    let entries = (0..257)
        .map(|_| Entry {
            path: "a",
            kind: Kind::File,
            size_bytes: Some(1),
            modified_at: None,
        })
        .collect::<Vec<_>>();
    let page = |count| {
        reply::page(Page {
            entries: &entries[..count],
            status: &status,
            next_token: Some("next"),
        })
    };
    let full = json_reply(page(256));
    assert_eq!(full["result"]["entries"][0]["sizeBytes"], 1);
    assert_eq!(full["result"]["nextToken"], "next");
    assert_eq!(page(257), Err(Code::LimitExceeded));
    let large = "x".repeat(1024 * 1024);
    assert_eq!(
        reply::page(Page {
            entries: &[],
            status: &status,
            next_token: Some(&large)
        }),
        Err(Code::LimitExceeded)
    );
    let oversized = Status {
        last_error: Some(&large[..16 * 1024]),
        ..status
    };

    assert_eq!(
        reply::page(Page {
            entries: &[],
            status: &oversized,
            next_token: None
        }),
        Err(Code::LimitExceeded)
    );
}

#[test]
fn binary_read_preserves_the_buffer_without_json_encoding() {
    let bytes = vec![0xff; 16 * 1024 * 1024];
    let address = bytes.as_ptr();
    let mut result = reply::read(bytes).unwrap();
    assert_eq!(result.as_ptr(), address);
    result.push(0);
    assert_eq!(reply::read(result), Err(Code::LimitExceeded));
}
