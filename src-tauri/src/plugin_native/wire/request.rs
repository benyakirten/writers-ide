use super::{Code, REQUEST_BYTES, SMALL_BYTES, URL_BYTES, VERSION};
use serde::{de::Error, Deserialize, Deserializer};

#[derive(Clone, Copy, Eq, PartialEq)]
pub(crate) enum Route {
    Activation,
    Request,
    Control,
}

// No Debug or Serialize: requests contain private credentials and user data.
pub(crate) enum Request {
    Attach {
        attempt_id: String,
        ticket: String,
    },
    Confirm {
        attempt_id: String,
        credential: String,
    },
    Abandon {
        attempt_id: String,
    },
    End {
        credential: String,
    },
    Service {
        credential: String,
        request_id: String,
        operation: Service,
    },
    TakeIndex {
        credential: String,
        request_id: String,
        delivery_id: String,
    },
    AckIndex {
        credential: String,
        request_id: String,
        delivery_id: String,
    },
    Control {
        credential: String,
        request_id: String,
        operation: Control,
    },
}

pub(crate) enum Service {
    Read {
        path: String,
    },
    QueryIndex {
        directory: String,
        after: Option<String>,
    },
    SubscribeIndex,
    Open {
        url: String,
    },
}

pub(crate) enum Control {
    Cancel,
    Dispose,
}

// Deserialize the flat object directly. A JSON map would discard duplicate keys.
// Only absent fields default to None; an explicit null is never a valid string.
fn present<'de, D: Deserializer<'de>>(d: D) -> Result<Option<String>, D::Error> {
    let value = String::deserialize(d)?;
    if value.is_empty() {
        return Err(D::Error::custom("empty field"));
    }
    Ok(Some(value))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct ActivationMessage {
    v: u8,
    op: String,
    #[serde(default, deserialize_with = "present")]
    attempt_id: Option<String>,
    #[serde(default, deserialize_with = "present")]
    ticket: Option<String>,
    #[serde(default, deserialize_with = "present")]
    credential: Option<String>,
}

impl ActivationMessage {
    fn decode(self) -> Result<Request, Code> {
        match (
            self.v,
            self.op.as_str(),
            self.attempt_id,
            self.ticket,
            self.credential,
        ) {
            (VERSION, "attach", Some(attempt_id), Some(ticket), None) => {
                Ok(Request::Attach { attempt_id, ticket })
            }
            (VERSION, "confirm", Some(attempt_id), None, Some(credential)) => {
                Ok(Request::Confirm {
                    attempt_id,
                    credential,
                })
            }
            (VERSION, "abandon", Some(attempt_id), None, None) => {
                Ok(Request::Abandon { attempt_id })
            }
            (VERSION, "end", None, None, Some(credential)) => Ok(Request::End { credential }),
            _ => Err(Code::InvalidInput),
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct ServiceMessage {
    v: u8,
    op: String,
    credential: String,
    request_id: String,
    #[serde(default, deserialize_with = "present")]
    path: Option<String>,
    #[serde(default, deserialize_with = "present")]
    directory: Option<String>,
    #[serde(default, deserialize_with = "present")]
    after: Option<String>,
    #[serde(default, deserialize_with = "present")]
    url: Option<String>,
    #[serde(default, deserialize_with = "present")]
    delivery_id: Option<String>,
}

impl ServiceMessage {
    fn decode(self, has_channel: bool) -> Result<Request, Code> {
        check_header(self.v, &self.credential)?;
        if has_channel != (self.op == "subscribeIndex") {
            return Err(Code::InvalidInput);
        }
        let operation = match (
            self.op.as_str(),
            self.path,
            self.directory,
            self.after,
            self.url,
            self.delivery_id,
        ) {
            ("takeIndex", None, None, None, None, Some(delivery_id)) => {
                super::check_delivery(&self.request_id, &delivery_id)?;
                return Ok(Request::TakeIndex {
                    credential: self.credential,
                    request_id: self.request_id,
                    delivery_id,
                });
            }
            ("read", Some(path), None, None, None, None) => Service::Read { path },
            ("queryIndex", None, Some(directory), after, None, None) => {
                Service::QueryIndex { directory, after }
            }
            ("subscribeIndex", None, None, None, None, None) => Service::SubscribeIndex,
            ("open", None, None, None, Some(url), None) => {
                if url.len() > URL_BYTES {
                    return Err(Code::LimitExceeded);
                }
                Service::Open { url }
            }
            _ => return Err(Code::InvalidInput),
        };
        if has_channel {
            super::check_subscription_id(&self.request_id)?;
        } else {
            super::check_request_id(&self.request_id)?;
        }
        Ok(Request::Service {
            credential: self.credential,
            request_id: self.request_id,
            operation,
        })
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct ControlMessage {
    v: u8,
    op: String,
    credential: String,
    request_id: String,
    #[serde(default, deserialize_with = "present")]
    delivery_id: Option<String>,
}

fn check_header(v: u8, credential: &str) -> Result<(), Code> {
    if v != VERSION || credential.is_empty() {
        return Err(Code::InvalidInput);
    }
    Ok(())
}

pub(crate) fn decode(route: Route, raw: &str, has_channel: bool) -> Result<Request, Code> {
    let limit = match route {
        Route::Activation | Route::Control => SMALL_BYTES,
        Route::Request => REQUEST_BYTES,
    };
    if raw.len() > limit {
        return Err(Code::LimitExceeded);
    }
    // Serde also accepts positional arrays for structs. V1 accepts objects only.
    if !raw.trim_start().starts_with('{') || (has_channel && route != Route::Request) {
        return Err(Code::InvalidInput);
    }
    match route {
        Route::Activation => serde_json::from_str::<ActivationMessage>(raw)
            .map_err(|_| Code::InvalidInput)?
            .decode(),
        Route::Request => serde_json::from_str::<ServiceMessage>(raw)
            .map_err(|_| Code::InvalidInput)?
            .decode(has_channel),
        Route::Control => {
            let message: ControlMessage =
                serde_json::from_str(raw).map_err(|_| Code::InvalidInput)?;
            check_header(message.v, &message.credential)?;
            let operation = match (message.op.as_str(), message.delivery_id) {
                ("ackIndex", Some(delivery_id)) => {
                    super::check_delivery(&message.request_id, &delivery_id)?;
                    return Ok(Request::AckIndex {
                        credential: message.credential,
                        request_id: message.request_id,
                        delivery_id,
                    });
                }
                ("cancel", None) => Control::Cancel,
                ("dispose", None) => Control::Dispose,
                _ => return Err(Code::InvalidInput),
            };
            super::check_request_id(&message.request_id)?;
            Ok(Request::Control {
                credential: message.credential,
                request_id: message.request_id,
                operation,
            })
        }
    }
}
