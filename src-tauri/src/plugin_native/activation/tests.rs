use super::*;
use crate::plugin_native::wire::request::{decode, Route};
use serde_json::{json, Value};

struct Start {
    now: Instant,
    document: Document,
    authorization: Authorization,
    activation: Activation,
    offer: Value,
}

fn parse(bytes: Vec<u8>) -> Value {
    serde_json::from_slice(&bytes).unwrap()
}

impl Start {
    fn new() -> Self {
        let now = Instant::now();
        let document = Document::default();
        let authorization = Authorization::new(&document, true, false);
        let (activation, offer) = Activation::start(&authorization, now).unwrap();
        Self {
            now,
            document,
            authorization,
            activation,
            offer: parse(offer),
        }
    }

    fn attach_request(&self) -> Request {
        let mut raw = self.offer.clone();
        raw["op"] = json!("attach");
        decode(Route::Activation, &raw.to_string(), false).unwrap()
    }

    fn send(&mut self, request: Request) -> Result<Value, Code> {
        self.activation
            .handle(&self.document, request, self.now)
            .map(parse)
    }

    fn attach(&mut self) -> String {
        let response = self.send(self.attach_request()).unwrap();
        let result = &response["result"];
        assert_eq!(result["projectFiles"], true);
        assert_eq!(result["externalLinks"], false);
        result["credential"].as_str().unwrap().to_owned()
    }

    fn confirm(&self, credential: &str) -> Request {
        Request::Confirm {
            attempt_id: self.id(),
            credential: credential.to_owned(),
        }
    }

    fn id(&self) -> String {
        self.offer["attemptId"].as_str().unwrap().to_owned()
    }

    fn abandon(&mut self) -> Result<Value, Code> {
        self.send(Request::Abandon {
            attempt_id: self.id(),
        })
    }

    fn gate(&mut self, credential: &str) -> Result<Gate, Code> {
        self.activation.gate(&self.document, credential, self.now)
    }
}

#[test]
fn redemption_is_one_use_and_confirmation_is_bounded() {
    let mut run = Start::new();
    let token = run.attach();
    assert_eq!(run.send(run.attach_request()), Err(Code::Revoked));
    assert_eq!(run.gate(&token), Ok(Gate::WaitForSetup));
    assert_eq!(run.send(run.confirm("wrong")), Err(Code::Revoked));
    assert_eq!(run.gate(&token), Ok(Gate::WaitForSetup));
    let ack = json!({"v":1,"result":null});
    assert_eq!(run.send(run.confirm(&token)), Ok(ack.clone()));
    assert_eq!(run.abandon(), Err(Code::Revoked));
    assert_eq!(run.send(run.confirm(&token)), Ok(ack));
    assert_eq!(run.send(run.confirm(&token)), Err(Code::LimitExceeded));
    run.now += Duration::from_secs(86400);
    assert_eq!(run.gate(&token), Ok(Gate::Confirmed));
    run.send(Request::End {
        credential: token.clone(),
    })
    .unwrap();
    assert_eq!(run.send(run.confirm(&token)), Err(Code::Revoked));
    assert_eq!(run.gate(&token), Err(Code::Revoked));
}

#[test]
fn foreign_documents_and_other_attempts_cannot_change_setup() {
    let mut run = Start::new();
    let other = Document::default();
    let request = run.attach_request();
    assert_eq!(
        run.activation.handle(&other, request, run.now),
        Err(Code::Revoked)
    );
    let (mut sibling, offer) = Activation::start(&run.authorization, run.now).unwrap();
    let sibling_id = parse(offer)["attemptId"].as_str().unwrap().to_owned();
    assert_eq!(
        sibling.handle(&run.document, run.attach_request(), run.now),
        Err(Code::Revoked)
    );
    let wrong = Request::Attach {
        attempt_id: run.id(),
        ticket: "wrong".into(),
    };
    assert_eq!(run.send(wrong), Err(Code::Revoked));
    let token = run.attach();
    let wrong = Request::Confirm {
        attempt_id: sibling_id,
        credential: token.clone(),
    };
    assert_eq!(run.send(wrong), Err(Code::Revoked));
    for request in [
        run.confirm(&token),
        Request::Abandon {
            attempt_id: run.id(),
        },
        Request::End {
            credential: token.clone(),
        },
    ] {
        assert_eq!(
            run.activation.handle(&other, request, run.now),
            Err(Code::Revoked)
        );
    }
    assert_eq!(
        run.activation.gate(&other, &token, run.now),
        Err(Code::Revoked)
    );
    assert_eq!(run.gate(&token), Ok(Gate::WaitForSetup));
}

#[test]
fn deadlines_start_at_offer_and_redemption_and_never_slide() {
    let mut run = Start::new();
    run.now += Duration::from_secs(10);
    assert_eq!(run.send(run.attach_request()), Err(Code::Revoked));
    let mut run = Start::new();
    run.now += Duration::from_secs(9);
    let token = run.attach();
    run.now += Duration::from_secs(29);
    assert_eq!(run.gate(&token), Ok(Gate::WaitForSetup));
    assert_eq!(run.send(run.attach_request()), Err(Code::Revoked));
    run.now += Duration::from_secs(1);
    assert_eq!(run.send(run.confirm(&token)), Err(Code::Revoked));
    assert_eq!(run.gate(&token), Err(Code::Revoked));
}

#[test]
fn lost_reply_requires_abandonment_and_allows_only_one_replacement() {
    for delivered in [false, true] {
        let mut run = Start::new();
        let old = run.attach_request();
        let old_id = run.id();
        let token = delivered.then(|| run.attach());
        assert_eq!(
            run.activation.recover(&run.document, run.now),
            Err(Code::Revoked)
        );
        run.abandon().unwrap();
        assert_eq!(
            run.activation.recover(&Document::default(), run.now),
            Err(Code::Revoked)
        );
        run.offer = parse(run.activation.recover(&run.document, run.now).unwrap());
        assert_ne!(run.id(), old_id);
        assert_eq!(run.send(old), Err(Code::Revoked));
        assert_eq!(
            run.send(Request::Abandon { attempt_id: old_id }),
            Err(Code::Revoked)
        );
        let fresh = run.attach();
        if let Some(old) = token {
            assert_ne!(old, fresh);
            assert_eq!(run.gate(&old), Err(Code::Revoked));
            assert_eq!(run.send(run.confirm(&old)), Err(Code::Revoked));
        }
        run.abandon().unwrap();
        assert_eq!(
            run.activation.recover(&run.document, run.now),
            Err(Code::LimitExceeded)
        );
        assert_eq!(run.gate(&fresh), Err(Code::Revoked));
    }
}

#[test]
fn replacement_authorization_cannot_revive_an_old_start() {
    #[derive(PartialEq)]
    enum Stage {
        Offered,
        Pending,
        Active,
        Abandoned,
    }
    use Stage::*;
    for stage in [Offered, Pending, Active, Abandoned] {
        let mut run = Start::new();
        let token = (stage != Offered).then(|| run.attach());
        if stage == Active {
            run.send(run.confirm(token.as_ref().unwrap())).unwrap();
        } else if stage == Abandoned {
            run.abandon().unwrap();
        }
        run.authorization = Authorization::new(&run.document, true, false);
        assert_eq!(run.send(run.attach_request()), Err(Code::Revoked));
        if let Some(token) = token {
            assert_eq!(run.send(run.confirm(&token)), Err(Code::Revoked));
            assert_eq!(run.gate(&token), Err(Code::Revoked));
        }
        assert_eq!(
            run.activation.recover(&run.document, run.now),
            Err(Code::Revoked)
        );
    }
}

#[test]
fn closing_the_document_or_stopping_setup_is_terminal() {
    let mut run = Start::new();
    let token = run.attach();
    run.document = Document::default();
    assert_eq!(run.gate(&token), Err(Code::Revoked));
    assert!(matches!(
        Activation::start(&run.authorization, run.now),
        Err(Code::Revoked)
    ));
    let mut run = Start::new();
    let token = run.attach();
    run.send(Request::End {
        credential: token.clone(),
    })
    .unwrap();
    assert_eq!(run.send(run.confirm(&token)), Err(Code::Revoked));
    let mut run = Start::new();
    let token = run.attach();
    run.send(run.confirm(&token)).unwrap();
    run.activation.revoke();
    assert_eq!(run.gate(&token), Err(Code::Revoked));
    assert_eq!(run.send(run.confirm(&token)), Err(Code::Revoked));
}
