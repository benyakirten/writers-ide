//! Application payloads only. Never retain credentials, messages or channel handles.
use super::*;

const MAX_BYTES: u64 = (1 << 53) - 1;
const MAX_GROUPS: usize = 96;

#[derive(PartialEq, Eq)]
struct Group {
    role: Role,
    route: &'static str,
    kind: &'static str,
    measurement: bool,
}

#[derive(Default)]
struct Totals {
    count: u16,
    bytes: u64,
}

#[derive(Default)]
pub(super) struct Traffic {
    groups: Vec<(Group, Totals)>,
    pending: usize,
    failed: bool,
}

fn compact(value: &Value) -> Option<usize> {
    serde_json::to_vec(value).ok().map(|bytes| bytes.len())
}

impl Traffic {
    fn record(&mut self, group: Group, length: Option<usize>) {
        let Some(bytes) = length.and_then(|n| u64::try_from(n).ok()) else {
            self.failed = true;
            return;
        };
        let index = self.groups.iter().position(|(key, _)| *key == group);
        let totals = match index {
            Some(i) => &mut self.groups[i].1,
            None if self.groups.len() < MAX_GROUPS => {
                self.groups.push((group, Totals::default()));
                &mut self.groups.last_mut().unwrap().1
            }
            None => {
                self.failed = true;
                return;
            }
        };
        let count = totals.count.checked_add(1);
        let bytes = totals.bytes.checked_add(bytes).filter(|n| *n <= MAX_BYTES);
        match (count, bytes) {
            (Some(count), Some(bytes)) => *totals = Totals { count, bytes },
            _ => self.failed = true,
        }
    }

    pub(super) fn notice(
        &mut self,
        role: Role,
        route: &'static str,
        value: &Value,
        measurement: bool,
    ) {
        self.record(
            Group {
                role,
                route,
                kind: "notice",
                measurement,
            },
            compact(value),
        );
    }

    pub(super) fn failed(&self) -> bool {
        self.failed
    }

    pub(super) fn complete(&self) -> bool {
        !self.failed && self.pending == 0
    }

    pub(super) fn rows(&self) -> Vec<Value> {
        assert!(self.complete(), "incomplete measurement traffic");
        self.groups
            .iter()
            .map(|(group, totals)| {
                let role = group.role.key();
                json!({"role":role,"route":group.route,"kind":group.kind,
                "measurement":group.measurement,"count":totals.count,"bytes":totals.bytes})
            })
            .collect()
    }
}

impl State {
    fn measuring(&self) -> bool {
        self.count.as_ref().is_some_and(|r| r.measure.is_some())
    }

    // Only diagnostics need a second lock after the channel send succeeds.
    pub(super) fn record_notice(&mut self, role: Role, route: &'static str, value: &Value) -> bool {
        if self.measuring() {
            self.traffic.notice(role, route, value, false);
        }
        self.diagnostic.as_ref().is_some_and(Diagnostic::frontend)
    }
}

// Keep only the group across the handler, never a lock guard. Even rejected
// requests belong to the calling window, not the role required by the route.
pub(super) struct Call(Option<Group>);

impl Call {
    pub(super) fn start(
        host: &Host,
        window: &WebviewWindow,
        route: &'static str,
        body: &InvokeBody,
    ) -> Self {
        let label = window.label();
        let mut state = host.lock();
        if !state.measuring() {
            return Self(None);
        }
        let Some(role) = ROLES.into_iter().find(|role| role.label(true) == label) else {
            state.traffic.failed = true;
            return Self(None);
        };
        let bytes = match body {
            InvokeBody::Raw(bytes) => bytes.len(),
            InvokeBody::Json(frame) => frame.get("raw").and_then(Value::as_str).map_or(0, str::len),
        };
        let measurement = matches!(route, "fixture_session" | "fixture_report");
        let traffic = &mut state.traffic;
        traffic.record(
            Group {
                role,
                route,
                kind: "request",
                measurement,
            },
            Some(bytes),
        );
        // Bounded by MAX_GROUPS times the per-group count limit.
        if traffic.failed {
            return Self(None);
        }
        traffic.pending += 1;
        Self(Some(Group {
            role,
            route,
            kind: "reply",
            measurement,
        }))
    }

    pub(super) fn finish<T>(
        self,
        host: &Host,
        reply: Reply<T>,
        size: fn(&T) -> Option<usize>,
    ) -> Reply<T> {
        if let Some(mut group) = self.0 {
            let length = match &reply {
                Ok(value) => size(value),
                Err(error) => {
                    group.kind = "error";
                    compact(error)
                }
            };
            let mut state = host.lock();
            state.observed_reply(group.role, group.route, reply.as_ref().err());
            state.traffic.record(group, length);
            state.traffic.pending -= 1;
        }
        reply
    }

    pub(super) fn json(self, host: &Host, reply: Reply<Value>) -> Reply<Value> {
        self.finish(host, reply, compact)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn notices_count_compact_utf8_and_separate_measurement() {
        let mut traffic = Traffic::default();
        for measurement in [false, true, false] {
            traffic.notice(
                Role::Editor,
                "fixture_display",
                &json!({"x":"é"}),
                measurement,
            );
        }
        assert_eq!(
            traffic.rows(),
            vec![
                json!({"role":"editor","route":"fixture_display","kind":"notice",
                "measurement":false,"count":2,"bytes":20}),
                json!({"role":"editor","route":"fixture_display","kind":"notice",
                "measurement":true,"count":1,"bytes":10}),
            ]
        );
    }

    #[test]
    fn overflow_prevents_completion() {
        for (count, bytes) in [(u16::MAX, 0), (1, MAX_BYTES)] {
            let mut traffic = Traffic::default();
            traffic.notice(Role::Consumer, "fixture_counter", &Value::Null, false);
            traffic.groups[0].1 = Totals { count, bytes };
            traffic.notice(Role::Consumer, "fixture_counter", &Value::Null, false);
            assert!(traffic.failed());
            assert!(!traffic.complete());
        }
    }
}
