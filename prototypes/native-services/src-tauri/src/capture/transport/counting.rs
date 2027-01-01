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
    let (ticket, retired) = {
        let (_, mut state) = caller(&window, &host, Some(Role::Editor))?;
        let ticket = state
            .runtime()
            .and_then(|r| r.admit(request.body(), Instant::now()))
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
    let worker = {
        let mut state = host.lock();
        let runtime = state.runtime().map_err(failure)?;
        let sample = runtime.sample.clone();
        runtime.writer().map_err(failure)?.worker(sample, ticket)
    };
    let done = tauri::async_runtime::spawn_blocking(worker)
        .await
        .map_err(|_| failure(Code::Unavailable))?;
    let bytes = {
        let mut state = host.lock();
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
    state.progress(now);
    effect.map_err(failure)
}

async fn deliver(host: &Host, delivery: count::Delivery) -> Reply<Value> {
    if let Some((channel, message)) = delivery.notice {
        if channel.send(message).is_err() {
            let retired = {
                let mut state = host.lock();
                state.runtime().map_err(failure)?.failed = true;
                state.retire()
            };
            drop(retired);
            return Err(failure(Code::Unavailable));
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
    let delivery = route(&window, &host, Role::Editor, request.body())?;
    deliver(&host, delivery).await
}

#[tauri::command]
async fn fixture_counter(
    window: WebviewWindow,
    host: Managed<'_>,
    request: IpcRequest<'_>,
) -> Reply<Value> {
    let delivery = route(&window, &host, Role::Consumer, request.body())?;
    deliver(&host, delivery).await
}

pub(super) fn finish(host: &Host, code: i32) -> bool {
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
            return false;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    let (runtime, completed) = {
        let mut state = host.lock();
        (state.count.take().unwrap(), state.completed)
    };
    drop(runtime.writer);
    let unchanged = runtime.sample.publication_unchanged();
    let cleaned = Arc::try_unwrap(runtime.sample).is_ok_and(|sample| sample.cleanup().is_ok());
    if code != 0 || !completed || !unchanged || !cleaned {
        eprintln!("Word-count fixture failed; cleanup confirmed: {cleaned}");
        return false;
    }
    println!("Word-count fixture passed: 20 passes, live/recorded 200/200, edit 201/200, second edit live 202, record 1 recorded 201, record 2 202/202, Undo 201/201, Redo 202/202, rename/reorder/Add/Undo Add/Redo Add 202/202; 212 consumer reads, 210 Git reads, one editor load, five records, ordinary file unchanged; temporary project removed");
    true
}
