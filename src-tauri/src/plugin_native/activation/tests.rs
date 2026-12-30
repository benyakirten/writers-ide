use super::*;
use crate::plugin_native::wire::request::{decode, Route, Service};
use crate::plugin_registry::{
    ActivationScope, ApprovalSource, ComponentId, Coverage, DecisionKey, NativePermission,
    NativePermission::*, PermissionMode::*, ProjectId,
};
use serde_json::{json, Value};

const PROJECT: ProjectId = ProjectId(7);

fn approval(permission: NativePermission, coverage: Coverage) -> PermissionDecision {
    PermissionDecision {
        key: DecisionKey {
            component: ComponentId(1),
            permission,
            coverage,
        },
        approval: Some(ApprovalSource::Explicit),
        denied: false,
        recovered: None,
    }
}

fn component(requirements: &[NativePermission]) -> EnablementComponent {
    let decisions = requirements
        .iter()
        .map(|p| approval(*p, Coverage::Project(PROJECT)))
        .collect();
    EnablementComponent {
        id: ComponentId(1),
        local_id: "reader".into(),
        scope: ActivationScope::Project,
        requirements: requirements.to_vec(),
        application_choice: Some(true),
        project_overrides: vec![],
        baseline: None,
        blocker: None,
        acknowledgement: None,
        decisions,
    }
}

fn request(credential: &str, operation: Service) -> Request {
    Request::Service {
        credential: credential.into(),
        request_id: "1".into(),
        operation,
    }
}

fn read() -> Service {
    Service::Read {
        path: "chapter.txt".into(),
    }
}

struct Start {
    opening: Option<Opening>,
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
        Self::with(&component(&[ProjectFilesRead]), Secure)
    }

    fn with(component: &EnablementComponent, mode: PermissionMode) -> Self {
        let now = Instant::now();
        let document = Document::default();
        let opening = (component.scope == ActivationScope::Project).then(|| Opening::new(PROJECT));
        let authorization =
            Authorization::new(&document, component, mode, opening.as_ref()).unwrap();
        let (activation, offer) = Activation::start(&authorization, now).unwrap();
        Self {
            opening,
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
        self.attach_groups(true, false)
    }

    fn attach_groups(&mut self, files: bool, links: bool) -> String {
        let response = self.send(self.attach_request()).unwrap();
        let result = &response["result"];
        assert_eq!(result["projectFiles"], files);
        assert_eq!(result["externalLinks"], links);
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
        self.service(credential, read())
    }

    fn service(&mut self, credential: &str, operation: Service) -> Result<Gate, Code> {
        self.activation.authorize(
            &self.document,
            self.opening.as_ref(),
            &request(credential, operation),
            self.now,
        )
    }
}

fn link() -> Service {
    Service::Open {
        url: "https://example.org/".into(),
    }
}

#[test]
fn each_operation_requires_its_own_declaration_even_with_saved_approvals() {
    for permission in [ProjectFilesList, ProjectFilesRead, ExternalOpen] {
        let mut selected = component(&[permission]);
        selected.decisions =
            component(&[ProjectFilesList, ProjectFilesRead, ExternalOpen]).decisions;
        let mut run = Start::with(&selected, Secure);
        let token = run.attach_groups(permission != ExternalOpen, permission == ExternalOpen);
        for gate in [Gate::WaitForSetup, Gate::Confirmed] {
            if gate == Gate::Confirmed {
                run.send(run.confirm(&token)).unwrap();
            }
            let query = Service::QueryIndex {
                directory: ".".into(),
                after: None,
            };
            for (operation, required) in [
                (read(), ProjectFilesRead),
                (query, ProjectFilesList),
                (Service::SubscribeIndex, ProjectFilesList),
                (link(), ExternalOpen),
            ] {
                let result = run.service(&token, operation);
                if permission == required {
                    assert_eq!(result.as_ref(), Ok(&gate));
                } else {
                    assert_eq!(result, Err(Code::PermissionDenied));
                }
            }
        }
    }
}

#[test]
fn no_ticket_for_partial_sibling_recovered_or_wrong_project_coverage() {
    let document = Document::default();
    let opening = Opening::new(PROJECT);
    let denied = |selected: &EnablementComponent| {
        assert!(matches!(
            Authorization::new(&document, selected, Trust, Some(&opening)),
            Err(Code::PermissionDenied)
        ));
    };
    denied(&component(&[]));
    let mut selected = component(&[ProjectFilesRead, ExternalOpen]);
    let mut missing = selected.decisions.pop().unwrap();
    denied(&selected);
    missing.key.component = ComponentId(2);
    selected.decisions.push(missing);
    denied(&selected);
    selected
        .decisions
        .push(approval(ExternalOpen, Coverage::Project(ProjectId(8))));
    denied(&selected);
    let mut recovered = approval(ExternalOpen, Coverage::Application);
    recovered.approval = None;
    recovered.recovered = Some((true, true));
    selected.decisions.push(recovered);
    denied(&selected);
}

#[test]
fn application_requires_application_link_coverage_and_no_project() {
    let document = Document::default();
    let opening = Opening::new(PROJECT);
    let mut selected = component(&[ExternalOpen]);
    assert!(matches!(
        Authorization::new(&document, &selected, Secure, None),
        Err(Code::PermissionDenied)
    ));
    selected.scope = ActivationScope::Application;
    assert!(matches!(
        Authorization::new(&document, &selected, Secure, None),
        Err(Code::PermissionDenied)
    ));
    selected.decisions = vec![approval(ExternalOpen, Coverage::Application)];
    assert!(matches!(
        Authorization::new(&document, &selected, Secure, Some(&opening)),
        Err(Code::PermissionDenied)
    ));
    let mut run = Start::with(&selected, Secure);
    let token = run.attach_groups(false, true);
    run.send(run.confirm(&token)).unwrap();
    assert_eq!(run.service(&token, link()), Ok(Gate::Confirmed));
    assert_eq!(run.gate(&token), Err(Code::PermissionDenied));
    selected.requirements.push(ProjectFilesRead);
    selected
        .decisions
        .push(approval(ProjectFilesRead, Coverage::Application));
    assert!(matches!(
        Authorization::new(&document, &selected, Secure, None),
        Err(Code::PermissionDenied)
    ));
}

#[test]
fn application_coverage_never_transfers_an_opening() {
    let mut selected = component(&[ProjectFilesRead, ExternalOpen]);
    for decision in &mut selected.decisions {
        decision.key.coverage = Coverage::Application;
    }
    let mut run = Start::with(&selected, Secure);
    let token = run.attach_groups(true, true);
    run.send(run.confirm(&token)).unwrap();
    let other = Opening::new(PROJECT);
    for target in [None, Some(&other)] {
        assert_eq!(
            run.activation
                .authorize(&run.document, target, &request(&token, read()), run.now),
            Err(Code::PermissionDenied)
        );
    }
    assert_eq!(run.gate(&token), Ok(Gate::Confirmed));
    run.opening = Some(other);
    assert_eq!(run.service(&token, link()), Err(Code::Revoked));
    assert_eq!(run.gate(&token), Err(Code::Revoked));
    assert!(matches!(
        Activation::start(&run.authorization, run.now),
        Err(Code::Revoked)
    ));
}

#[test]
fn denial_at_either_scope_revokes_all_operations_and_cannot_be_undone_in_place() {
    for coverage in [Coverage::Application, Coverage::Project(PROJECT)] {
        let selected = component(&[ProjectFilesRead, ExternalOpen]);
        let mut run = Start::with(&selected, Secure);
        let token = run.attach_groups(true, true);
        run.send(run.confirm(&token)).unwrap();
        let mut changed = selected.decisions.clone();
        changed[1].key.coverage = if coverage == Coverage::Application {
            Coverage::Project(PROJECT)
        } else {
            Coverage::Application
        };
        let mut denial = approval(ExternalOpen, coverage);
        denial.denied = true;
        changed.push(denial);
        assert_eq!(
            run.authorization.revalidate(Trust, &changed),
            Err(Code::PermissionDenied)
        );
        assert_eq!(
            run.authorization.revalidate(Secure, &selected.decisions),
            Err(Code::Revoked)
        );
        assert_eq!(run.gate(&token), Err(Code::Revoked));
        assert_eq!(run.send(run.confirm(&token)), Err(Code::Revoked));
        assert!(matches!(
            Activation::start(&run.authorization, run.now),
            Err(Code::Revoked)
        ));
    }
}

#[test]
fn switching_to_secure_invalidates_automatic_coverage_during_setup() {
    let mut selected = component(&[ProjectFilesRead]);
    selected.decisions[0].approval = Some(ApprovalSource::Automatic);
    for attached in [false, true] {
        let mut run = Start::with(&selected, Trust);
        let token = attached.then(|| run.attach());
        run.authorization
            .revalidate(Trust, &selected.decisions)
            .unwrap();
        assert_eq!(
            run.authorization.revalidate(Secure, &selected.decisions),
            Err(Code::PermissionDenied)
        );
        if let Some(token) = token {
            assert_eq!(run.send(run.confirm(&token)), Err(Code::Revoked));
        } else {
            assert_eq!(run.send(run.attach_request()), Err(Code::Revoked));
        }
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
    let attach = run.attach_request();
    assert_eq!(
        run.activation.handle(&other, attach, run.now),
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
        run.activation.authorize(
            &other,
            run.opening.as_ref(),
            &request(&token, read()),
            run.now
        ),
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
        run.authorization = Authorization::new(
            &run.document,
            &component(&[ProjectFilesRead]),
            Secure,
            run.opening.as_ref(),
        )
        .unwrap();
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
