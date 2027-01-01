//! Commands registered only by the --word-count runner.
use super::*;

pub(super) fn register(builder: tauri::Builder<tauri::Wry>) -> tauri::Builder<tauri::Wry> {
    builder.invoke_handler(tauri::generate_handler![
        super::fixture_session,
        super::fixture_report,
        super::editor_capture,
        super::plugin_activation,
        super::plugin_request,
        super::plugin_control,
        fixture_writer,
        fixture_display,
        fixture_counter
    ])
}

impl State {
    fn runtime(&mut self) -> Result<&mut count::Runtime> {
        self.count.as_mut().ok_or(Code::Revoked)
    }

    pub(super) fn retire(&mut self) -> Vec<Channel<Value>> {
        self.stop_wait(Code::Revoked, Instant::now());
        self.reader = None;
        self.owner.close_editor(Instant::now());
        let mut retired: Vec<_> = self.editor.take().into_iter().collect();
        if let Some(runtime) = &mut self.count {
            retired.extend(runtime.retire().into_iter().flatten());
        }
        retired
    }
}

#[tauri::command]
async fn fixture_writer(
    window: WebviewWindow,
    host: Managed<'_>,
    request: IpcRequest<'_>,
) -> Reply<Value> {
    let call = Call::start(&host, &window, "fixture_writer", request.body());
    let reply = write(&window, &host, request.body()).await;
    call.json(&host, reply)
}

async fn write(window: &WebviewWindow, host: &Host, body: &InvokeBody) -> Reply<Value> {
    let (ticket, retired) = {
        let (_, mut state) = caller(window, host, Some(Role::Editor))?;
        let ticket = state
            .runtime()
            .and_then(|r| r.admit(body, Instant::now()))
            .map_err(failure)?;
        let retired = if ticket.is_close() {
            state.retire()
        } else {
            vec![]
        };
        (ticket, retired)
    };
    drop(retired);
    let close = ticket.is_close();
    if close {
        // Admission is already closed. Only wait for the previous writer, never a reader or a JS receipt.
        loop {
            let busy = host
                .lock()
                .runtime()
                .and_then(|r| r.writer())
                .map_err(failure)?
                .is_busy();
            if !busy {
                break;
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    }
    let recording = ticket.is_mutation();
    let worker = {
        let mut state = host.lock();
        let runtime = state.runtime().map_err(failure)?;
        let sample = runtime.sample.clone();
        runtime.writer().map_err(failure)?.worker(sample, ticket)
    };
    let (done, elapsed) = tauri::async_runtime::spawn_blocking(move || {
        let start = Instant::now();
        let done = worker();
        (done, start.elapsed())
    })
    .await
    .map_err(|_| failure(Code::Unavailable))?;
    let bytes = {
        let mut state = host.lock();
        if recording {
            state.worker_time(elapsed);
        }
        let bytes = state.settle_writer(done, Instant::now()).map_err(failure)?;
        if state.runtime().map_err(failure)?.failed {
            return Err(failure(Code::Revoked));
        }
        bytes
    };
    structured(bytes)
}

fn route(
    window: &WebviewWindow,
    host: &Host,
    role: Role,
    body: &InvokeBody,
) -> Reply<count::Delivery> {
    let (_, channel) = json_body(body).map_err(failure)?;
    let channel = channel
        .map(str::parse::<JavaScriptChannelId>)
        .transpose()
        .map_err(|_| failure(Code::InvalidInput))?;
    let channel = channel.map(|id| id.channel_on(window.as_ref().clone()));
    let (_, mut state) = caller(window, host, Some(role))?;
    // A rejected total or receipt can stop the lane and remove its pass.
    let before = state.snapshot();
    let State {
        count,
        reader,
        peers,
        ..
    } = &mut *state;
    let session = peers[role as usize]
        .session
        .as_deref()
        .ok_or_else(|| failure(Code::Revoked))?;
    let runtime = count
        .as_mut()
        .filter(|c| !c.closing())
        .ok_or_else(|| failure(Code::Revoked))?;
    let now = Instant::now();
    let effect = match role {
        Role::Consumer => {
            let reader = reader.as_mut().ok_or_else(|| failure(Code::Revoked))?;
            runtime.counter(reader, session, body, channel.as_ref(), now)
        }
        Role::Editor => runtime.display(session, body, channel.as_ref(), now),
        Role::Probe => Err(Code::Revoked),
    };
    if let Err(code) = &effect {
        let denial = *code == Code::PermissionDenied
            && role == Role::Consumer
            && peers[role as usize].rounds == 1;
        if !denial {
            let reason = if *code == Code::DeadlineExceeded {
                Failure::OperationDeadline
            } else {
                Failure::Transport
            };
            state.freeze_snapshot(Some(reason), before);
        }
    }
    state.progress(now);
    effect.map_err(failure)
}

async fn deliver(host: &Host, delivery: count::Delivery) -> Reply<Value> {
    if let Some((channel, message)) = delivery.notice {
        // Results require editor receipts. Hints use the consumer binding.
        let (role, route) = if delivery.receipt.is_some() {
            (Role::Editor, "fixture_display")
        } else {
            (Role::Consumer, "fixture_counter")
        };
        let diagnostic = host.lock().record_notice(role, route, &message);
        if channel.send(message).is_err() {
            let retired = {
                let mut state = host.lock();
                state.freeze(Some(Failure::Transport));
                state.runtime().map_err(failure)?.failed = true;
                state.retire()
            };
            drop(retired);
            return Err(failure(Code::Unavailable));
        }
        if diagnostic {
            let name = if delivery.receipt.is_some() {
                "result"
            } else {
                "hint"
            };
            host.lock().notice_sent(name);
        }
    }
    if let Some(receipt) = delivery.receipt {
        receipt
            .await
            .unwrap_or(Err(Code::Revoked))
            .map_err(failure)?;
    }
    Ok(delivery.reply)
}

#[tauri::command]
async fn fixture_display(
    window: WebviewWindow,
    host: Managed<'_>,
    request: IpcRequest<'_>,
) -> Reply<Value> {
    let call = Call::start(&host, &window, "fixture_display", request.body());
    let reply = dispatch_delivery(&window, &host, Role::Editor, request.body()).await;
    call.json(&host, reply)
}

#[tauri::command]
async fn fixture_counter(
    window: WebviewWindow,
    host: Managed<'_>,
    request: IpcRequest<'_>,
) -> Reply<Value> {
    let call = Call::start(&host, &window, "fixture_counter", request.body());
    let reply = dispatch_delivery(&window, &host, Role::Consumer, request.body()).await;
    call.json(&host, reply)
}

async fn dispatch_delivery(
    window: &WebviewWindow,
    host: &Host,
    role: Role,
    body: &InvokeBody,
) -> Reply<Value> {
    let delivery = route(window, host, role, body)?;
    host.send_signal().map_err(failure)?;
    deliver(host, delivery).await
}

pub(super) fn finish(host: &Host, code: i32) -> bool {
    let trace = {
        let mut state = host.lock();
        let unexpected = code != 0 || !state.completed;
        state.freeze(unexpected.then_some(Failure::Retirement));
        state.diagnostic.take()
    };
    let (passed, drained, cleaned) = finish_project(host, code);
    if let Some(trace) = trace {
        match trace.output(passed, drained, cleaned) {
            Ok(Some(line)) => println!("{line}"),
            Ok(None) => {}
            Err(_) => return false,
        }
    }
    passed
}

fn finish_project(host: &Host, code: i32) -> (bool, bool, Option<bool>) {
    let retired = host.lock().retire();
    drop(retired);
    let until = Instant::now() + Duration::from_secs(30);
    loop {
        let drained = {
            let mut state = host.lock();
            state.owner.poll(Instant::now());
            let runtime = state.count.as_ref().unwrap();
            state.owner.idle()
                && Arc::strong_count(&runtime.sample) == 1
                && runtime
                    .writer
                    .as_ref()
                    .is_none_or(|writer| !writer.is_busy())
        };
        if drained {
            break;
        }
        if Instant::now() >= until {
            eprintln!("Word-count workers did not drain");
            return (false, false, None);
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    let (runtime, completed, traffic, staged, retained) = {
        let mut state = host.lock();
        let completed = state.completed && state.traffic.complete();
        (
            state.count.take().unwrap(),
            completed,
            completed.then(|| state.traffic.rows()),
            state.owner.peak_staged,
            state.owner.peak_retained,
        )
    };
    drop(runtime.writer);
    let unchanged = runtime.measure.as_ref().map_or_else(
        || runtime.sample.publication_unchanged(),
        |measure| measure.verify_project(&runtime.sample),
    );
    let cleaned = Arc::try_unwrap(runtime.sample)
        .ok()
        .map(|sample| sample.cleanup().is_ok());
    if code != 0 || !completed || !unchanged || cleaned != Some(true) {
        eprintln!(
            "Word-count fixture failed; cleanup confirmed: {}",
            cleaned == Some(true)
        );
        return (false, true, cleaned);
    }
    if let Some(measure) = runtime.measure {
        let Ok(line) = measure.output(traffic.unwrap(), staged, retained) else {
            eprintln!("Incomplete word-count evidence");
            return (false, true, cleaned);
        };
        println!("{line}");
        return (measure.expected_workload(), true, cleaned);
    }
    println!("Word-count fixture passed: 20 passes, live/recorded 200/200, edit 201/200, second edit live 202, record 1 recorded 201, record 2 202/202, Undo 201/201, Redo 202/202, rename/reorder/Add/Undo Add/Redo Add 202/202; 212 consumer reads, 210 Git reads, one editor load, five records, ordinary file unchanged; temporary project removed");
    (true, true, cleaned)
}
