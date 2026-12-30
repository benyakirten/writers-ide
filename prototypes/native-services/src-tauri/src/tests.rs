use super::*;
use wire::request::Control;

#[test]
fn roles_require_exact_local_entries() {
    for entry in [
        "tauri://localhost/workspace.html",
        "http://tauri.localhost/workspace.html",
    ] {
        let url = tauri::Url::parse(entry).unwrap();
        assert!(Role::Workspace.accepts(&url));
        assert!(!Role::Probe.accepts(&url));
    }
    for entry in [
        "https://localhost/workspace.html",
        "tauri://remote/workspace.html",
        "tauri://localhost/probe.html",
        "tauri://localhost/workspace.html?x",
        "tauri://localhost/workspace.html#x",
        "tauri://localhost:3000/workspace.html",
        "tauri://user:password@localhost/workspace.html",
    ] {
        assert!(!Role::Workspace.accepts(&tauri::Url::parse(entry).unwrap()));
    }
}

#[test]
fn routes_accept_only_a_single_raw_string() {
    let raw =
        json!({"v":1,"op":"read","credential":"a".repeat(64),"requestId":"1","path":"fixture.bin"})
            .to_string();
    for body in [
        InvokeBody::Raw(raw.as_bytes().to_vec()),
        InvokeBody::Json(json!({"raw":raw,"extra":true})),
        InvokeBody::Json(json!({"raw":1})),
        InvokeBody::Json(json!({"raw":"{"})),
    ] {
        assert!(matches!(
            message(Route::Request, &body),
            Err(Code::InvalidInput)
        ));
    }
}

pub(super) fn attach(host: &Host) -> (String, String, String) {
    host.reset(Role::Workspace, None, true);
    let mut state = host.lock();
    let session = state.workspace.handshake(Role::Workspace).unwrap();
    let offer = state.enroll(&session, Channel::new(|_| Ok(()))).unwrap();
    let mut frame = fixture::parse(offer);
    frame["op"] = json!("attach");
    let body = InvokeBody::Json(json!({"raw":frame.to_string()}));
    let request = message(Route::Activation, &body).unwrap();
    let reply = fixture::parse(state.lifecycle(request).unwrap());
    (
        session,
        frame["attemptId"].as_str().unwrap().into(),
        reply["result"]["credential"].as_str().unwrap().into(),
    )
}

fn request(key: &str, id: &str) -> Request {
    Request::Service {
        credential: key.into(),
        request_id: id.into(),
        operation: Service::Read {
            path: "fixture.bin".into(),
        },
    }
}

#[test]
fn replacement_rejects_old_authority_and_ignores_late_send_failure() {
    let host = Host::default();
    assert_eq!(
        host.lock().workspace.handshake(Role::Workspace),
        Err(Code::Revoked)
    );
    let (old, _, stale) = attach(&host);
    assert_eq!(
        host.lock().workspace.handshake(Role::Workspace),
        Err(Code::Revoked)
    );
    let waiting = host.lock().admit(request(&stale, "1")).unwrap();
    let (session, _, current) = attach(&host);
    assert_eq!(waiting.check(), Err(Code::Revoked));
    let fail = || Channel::new(|_| Err(tauri::Error::AssetNotFound("fixture".into())));
    assert!(deliver(&host, &old, fail(), b"{}".to_vec()).is_err());
    {
        let mut state = host.lock();
        assert_eq!(state.workspace.verify(&old), Err(Code::Revoked));
        state.workspace.verify(&session).unwrap();
        assert!(matches!(
            state.admit(request(&stale, "1")),
            Err(Code::Revoked)
        ));
        assert!(matches!(
            state.admit(fixture::request(&current, fixture::link())),
            Err(Code::PermissionDenied)
        ));
        assert!(matches!(
            state.admit(request(&current, "1")),
            Err(Code::PermissionDenied)
        ));
        state
            .subscribe(fixture::request(&current, Service::SubscribeIndex))
            .unwrap();
    }
    assert!(deliver(&host, &session, fail(), b"{}".to_vec()).is_err());
    assert!(host.lock().reader.is_none());
    assert_eq!(host.lock().workspace.verify(&session), Err(Code::Revoked));
}

#[test]
fn read_reload_and_control_at_capacity() {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_time()
        .build()
        .unwrap();
    let host = Host::default();
    let (_, attempt_id, credential) = attach(&host);
    let work = host.lock().admit(request(&credential, "1")).unwrap();
    host.lock()
        .lifecycle(Request::Confirm {
            attempt_id,
            credential,
        })
        .unwrap();
    assert_eq!(
        runtime.block_on(read(&host, work)).unwrap(),
        b"WIDE\0\xff\x80\n"
    );
    let _list_round = attach(&host);
    let (_, _, credential) = attach(&host);
    assert!(host.lock().reloaded);
    let admit = |id| host.lock().admit(request(&credential, id));
    let first = admit("1").unwrap();
    let second = admit("2").unwrap();
    assert!(matches!(admit("3"), Err(Code::LimitExceeded)));
    host.lock()
        .control(Request::Control {
            credential: credential.clone(),
            request_id: "1".into(),
            operation: Control::Cancel,
        })
        .unwrap();
    assert_eq!(runtime.block_on(read(&host, first)), Err(Code::Cancelled));
    let fourth = admit("4").unwrap();
    host.lock().lifecycle(Request::End { credential }).unwrap();
    for work in [second, fourth] {
        assert_eq!(runtime.block_on(read(&host, work)), Err(Code::Revoked));
    }
    let mut state = host.lock();
    assert!(!state.passed());
    state.workspace.passed = true;
    assert!(!state.passed());
    state.probe.passed = true;
    assert!(state.ended_at_capacity);
    assert_eq!((state.pending, state.cancelled), (0, 1));
    assert!(
        !state.passed(),
        "the skipped index round must prevent success"
    );
}
