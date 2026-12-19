//! Native registration and coordination only. IDs are supplied by the native
//! owner; parsing a wire ID cannot construct a caller capability.
use std::rc::Rc;

use super::receipts::Caller;
use super::{AttachmentId, ChallengeId, Clock, Counter, DocumentId, ProtocolError, ServiceId};

pub(crate) const RENEW_INTERVAL_MS: u64 = 5_000;
pub(crate) const START_LEASE_MS: u64 = 20_000;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Role {
    Workspace,
    Shutdown,
}

/// The native adapter retains this capability and supplies it outside JSON.
/// Its allocation identity, not any serialized ID or caller-selected role,
/// authenticates the registration. It is intentionally not serializable.
#[derive(Clone)]
pub(crate) struct NativeCaller {
    identity: Rc<()>,
    role: Role,
}

struct Registration {
    identity: Rc<()>,
    document: DocumentId,
}

impl Registration {
    fn matches(&self, caller: &NativeCaller, role: Role) -> bool {
        caller.role == role && Rc::ptr_eq(&self.identity, &caller.identity)
    }
}

struct Workspace {
    registration: Registration,
    attachment: Option<AttachmentId>,
    live: bool,
    synchronized: bool,
    challenge: Option<ChallengeId>,
    renewal_sequence: Counter,
    deadline: Option<u64>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Renewal {
    pub request_sequence: Counter,
    pub next_challenge: ChallengeId,
    pub remaining_ms: u64,
}

pub(crate) struct Authority<C> {
    clock: C,
    service: ServiceId,
    workspace: Option<Workspace>,
    shutdown: Option<Registration>,
}

impl<C: Clock> Authority<C> {
    pub(crate) fn new(clock: C, service: ServiceId) -> Self {
        Self {
            clock,
            service,
            workspace: None,
            shutdown: None,
        }
    }

    /// Reserve before WebView creation. Uncertain creation does not free this
    /// slot. This model has no timeout-based registration release.
    pub(crate) fn register_workspace(
        &mut self,
        document: DocumentId,
    ) -> Result<NativeCaller, ProtocolError> {
        if self.workspace.is_some() {
            return Err(ProtocolError::Busy);
        }
        if self
            .shutdown
            .as_ref()
            .is_some_and(|entry| entry.document == document)
        {
            return Err(ProtocolError::InvalidInput);
        }
        let identity = Rc::new(());
        self.workspace = Some(Workspace {
            registration: Registration {
                identity: identity.clone(),
                document,
            },
            attachment: None,
            live: false,
            synchronized: false,
            challenge: None,
            renewal_sequence: Counter::ZERO,
            deadline: None,
        });
        Ok(NativeCaller {
            identity,
            role: Role::Workspace,
        })
    }

    pub(crate) fn register_shutdown(
        &mut self,
        document: DocumentId,
    ) -> Result<NativeCaller, ProtocolError> {
        if self.shutdown.is_some() {
            return Err(ProtocolError::Busy);
        }
        if self
            .workspace
            .as_ref()
            .is_some_and(|entry| entry.registration.document == document)
        {
            return Err(ProtocolError::InvalidInput);
        }
        let identity = Rc::new(());
        self.shutdown = Some(Registration {
            identity: identity.clone(),
            document,
        });
        Ok(NativeCaller {
            identity,
            role: Role::Shutdown,
        })
    }

    pub(crate) fn authorize_shutdown(
        &self,
        caller: &NativeCaller,
        service: &ServiceId,
        document: &DocumentId,
    ) -> Result<(), ProtocolError> {
        let registration = self.shutdown.as_ref().ok_or(ProtocolError::Unavailable)?;
        if service != &self.service
            || document != &registration.document
            || !registration.matches(caller, Role::Shutdown)
        {
            return Err(ProtocolError::Stale);
        }
        Ok(())
    }

    fn workspace(&self, caller: &NativeCaller) -> Result<&Workspace, ProtocolError> {
        let workspace = self.workspace.as_ref().ok_or(ProtocolError::Unavailable)?;
        if !workspace.registration.matches(caller, Role::Workspace) {
            return Err(ProtocolError::Stale);
        }
        Ok(workspace)
    }

    /// Catalog agreement is checked by the parent before this transition.
    /// A repeated initializing attach replaces only the event association.
    /// Attachment and challenge IDs must be fresh native-issued values.
    pub(crate) fn attach(
        &mut self,
        caller: &NativeCaller,
        attachment: AttachmentId,
        challenge: ChallengeId,
    ) -> Result<Caller, ProtocolError> {
        if self.workspace(caller)?.live {
            return Err(ProtocolError::Stale);
        }
        self.replace_attachment(caller, attachment, challenge)
    }

    pub(crate) fn reattach(
        &mut self,
        caller: &NativeCaller,
        service: &ServiceId,
        document: &DocumentId,
        attachment: AttachmentId,
        challenge: ChallengeId,
    ) -> Result<Caller, ProtocolError> {
        let workspace = self.workspace(caller)?;
        if service != &self.service
            || document != &workspace.registration.document
            || workspace.attachment.is_none()
        {
            return Err(ProtocolError::Stale);
        }
        self.replace_attachment(caller, attachment, challenge)
    }

    fn replace_attachment(
        &mut self,
        caller: &NativeCaller,
        attachment: AttachmentId,
        challenge: ChallengeId,
    ) -> Result<Caller, ProtocolError> {
        let workspace = self.workspace(caller)?;
        if workspace.attachment.as_ref() == Some(&attachment)
            || workspace.challenge.as_ref() == Some(&challenge)
        {
            return Err(ProtocolError::Stale);
        }
        let binding = Caller {
            service: self.service.clone(),
            document: workspace.registration.document.clone(),
            attachment: attachment.clone(),
        };
        let workspace = self.workspace.as_mut().unwrap();
        workspace.attachment = Some(attachment);
        workspace.challenge = Some(challenge);
        workspace.synchronized = false;
        workspace.deadline = None;
        Ok(binding)
    }

    pub(crate) fn authorize_workspace(
        &self,
        caller: &NativeCaller,
        binding: &Caller,
    ) -> Result<Caller, ProtocolError> {
        let workspace = self.workspace(caller)?;
        if binding.service != self.service
            || binding.document != workspace.registration.document
            || workspace.attachment.as_ref() != Some(&binding.attachment)
        {
            return Err(ProtocolError::Stale);
        }
        Ok(binding.clone())
    }

    /// The parent calls this only after complete current capture/reconciliation.
    /// Renewal alone cannot declare an attached host synchronized.
    pub(crate) fn synchronized(
        &mut self,
        caller: &NativeCaller,
        binding: &Caller,
    ) -> Result<(), ProtocolError> {
        self.authorize_workspace(caller, binding)?;
        let workspace = self.workspace.as_mut().unwrap();
        workspace.live = true;
        workspace.synchronized = true;
        Ok(())
    }

    pub(crate) fn next_renewal_sequence(&self) -> Result<Counter, ProtocolError> {
        self.workspace
            .as_ref()
            .ok_or(ProtocolError::Unavailable)?
            .renewal_sequence
            .next()
    }

    pub(crate) fn renew(
        &mut self,
        caller: &NativeCaller,
        binding: &Caller,
        challenge: &ChallengeId,
        request_sequence: Counter,
        next_challenge: ChallengeId,
    ) -> Result<Renewal, ProtocolError> {
        self.authorize_workspace(caller, binding)?;
        let workspace = self.workspace.as_ref().unwrap();
        let expected = workspace.renewal_sequence.next()?;
        if request_sequence != expected
            || workspace.challenge.as_ref() != Some(challenge)
            || challenge == &next_challenge
        {
            return Err(ProtocolError::Stale);
        }
        let deadline = self
            .clock
            .now_ms()
            .checked_add(START_LEASE_MS)
            .ok_or(ProtocolError::LimitExceeded)?;
        let workspace = self.workspace.as_mut().unwrap();
        workspace.renewal_sequence = request_sequence;
        workspace.challenge = Some(next_challenge.clone());
        workspace.deadline = Some(deadline);
        Ok(Renewal {
            request_sequence,
            next_challenge,
            remaining_ms: START_LEASE_MS,
        })
    }

    /// A start-only gate. Expiration does not stop healthy instances, release
    /// cleanup ownership, or invalidate already admitted native saves.
    pub(crate) fn may_start(&self, caller: &NativeCaller, binding: &Caller) -> bool {
        if self.authorize_workspace(caller, binding).is_err() {
            return false;
        }
        let workspace = self.workspace.as_ref().unwrap();
        workspace.synchronized
            && workspace
                .deadline
                .is_some_and(|deadline| self.clock.now_ms() < deadline)
    }

    pub(crate) fn suspend(&mut self) {
        if let Some(workspace) = self.workspace.as_mut() {
            workspace.synchronized = false;
            workspace.deadline = None;
        }
    }
}

/// Conservative receiving-side guard. Its deadline uses request time, not
/// reply arrival. Recreate it for each attachment; never reuse an old reply.
pub(crate) struct StartPermission<C> {
    clock: C,
    highest_request: Counter,
    outstanding: Option<(Counter, u64)>,
    deadline: Option<u64>,
}

impl<C: Clock> StartPermission<C> {
    pub(crate) fn new(clock: C) -> Self {
        Self {
            clock,
            highest_request: Counter::ZERO,
            outstanding: None,
            deadline: None,
        }
    }

    pub(crate) fn requested(&mut self, sequence: Counter) -> Result<(), ProtocolError> {
        if sequence <= self.highest_request {
            return Err(ProtocolError::Stale);
        }
        let sent = self.clock.now_ms();
        sent.checked_add(START_LEASE_MS)
            .ok_or(ProtocolError::LimitExceeded)?;
        self.highest_request = sequence;
        self.outstanding = Some((sequence, sent));
        Ok(())
    }

    pub(crate) fn renewed(&mut self, reply: &Renewal) -> Result<(), ProtocolError> {
        let (sequence, sent) = self.outstanding.ok_or(ProtocolError::Stale)?;
        if reply.request_sequence != sequence || reply.remaining_ms > START_LEASE_MS {
            return Err(ProtocolError::Stale);
        }
        let deadline = sent + reply.remaining_ms;
        self.outstanding = None;
        if self.clock.now_ms() >= deadline {
            return Err(ProtocolError::Expired);
        }
        self.deadline = Some(deadline);
        Ok(())
    }

    pub(crate) fn may_start(&self) -> bool {
        self.deadline
            .is_some_and(|deadline| self.clock.now_ms() < deadline)
    }

    pub(crate) fn suspend(&mut self) {
        self.outstanding = None;
        self.deadline = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    #[derive(Clone, Default)]
    struct Time(Rc<Cell<u64>>);
    impl Clock for Time {
        fn now_ms(&self) -> u64 {
            self.0.get()
        }
    }
    fn service() -> ServiceId {
        ServiceId::parse(&"1".repeat(32)).unwrap()
    }
    fn document(n: u8) -> DocumentId {
        DocumentId::parse(&format!("{n:032x}")).unwrap()
    }
    fn attachment(n: u8) -> AttachmentId {
        AttachmentId::parse(&format!("{n:032x}")).unwrap()
    }
    fn challenge(n: u8) -> ChallengeId {
        ChallengeId::parse(&format!("{n:032x}")).unwrap()
    }
    fn sequence(n: u64) -> Counter {
        Counter::new(n).unwrap()
    }

    #[test]
    fn native_capability_not_matching_wire_ids_authorizes_calls() {
        let mut authority = Authority::new(Time::default(), service());
        let caller = authority.register_workspace(document(1)).unwrap();
        assert!(matches!(
            authority.register_workspace(document(2)),
            Err(ProtocolError::Busy)
        ));
        let shutdown = authority.register_shutdown(document(2)).unwrap();
        let binding = authority
            .attach(&caller, attachment(1), challenge(1))
            .unwrap();
        assert!(authority.authorize_workspace(&shutdown, &binding).is_err());
        assert!(authority
            .authorize_shutdown(&caller, &service(), &document(2))
            .is_err());
        assert!(authority
            .authorize_shutdown(&shutdown, &service(), &document(2))
            .is_ok());
        let mut foreign = Authority::new(Time::default(), service());
        let impostor = foreign.register_workspace(document(1)).unwrap();
        assert!(authority.authorize_workspace(&impostor, &binding).is_err());
        assert!(authority
            .attach(&impostor, attachment(2), challenge(2))
            .is_err());
    }

    #[test]
    fn reconnect_preserves_document_and_retires_attachment_without_start_authority() {
        let mut authority = Authority::new(Time::default(), service());
        let caller = authority.register_workspace(document(1)).unwrap();
        let old = authority
            .attach(&caller, attachment(1), challenge(1))
            .unwrap();
        authority.synchronized(&caller, &old).unwrap();
        authority
            .renew(&caller, &old, &challenge(1), sequence(1), challenge(2))
            .unwrap();
        assert!(authority.may_start(&caller, &old));
        assert!(authority
            .attach(&caller, attachment(2), challenge(3))
            .is_err());
        assert!(authority
            .reattach(
                &caller,
                &service(),
                &document(2),
                attachment(2),
                challenge(3)
            )
            .is_err());
        let new = authority
            .reattach(
                &caller,
                &service(),
                &document(1),
                attachment(2),
                challenge(3),
            )
            .unwrap();
        assert_eq!(old.document, new.document);
        assert!(authority.authorize_workspace(&caller, &old).is_err());
        assert!(!authority.may_start(&caller, &new));
        assert_eq!(authority.next_renewal_sequence().unwrap(), sequence(2));
        authority
            .renew(&caller, &new, &challenge(3), sequence(2), challenge(4))
            .unwrap();
        assert!(!authority.may_start(&caller, &new));
        authority.synchronized(&caller, &new).unwrap();
        assert!(authority.may_start(&caller, &new));
        authority.suspend();
        assert!(!authority.may_start(&caller, &new));
        assert!(authority.authorize_workspace(&caller, &new).is_ok());
    }

    #[test]
    fn renewal_is_exact_no_replay_and_expires_at_twenty_seconds() {
        let time = Time::default();
        let mut authority = Authority::new(time.clone(), service());
        let caller = authority.register_workspace(document(1)).unwrap();
        let binding = authority
            .attach(&caller, attachment(1), challenge(1))
            .unwrap();
        authority.synchronized(&caller, &binding).unwrap();
        for (token, seq) in [(2, 1), (1, 0), (1, 2)] {
            assert!(authority
                .renew(
                    &caller,
                    &binding,
                    &challenge(token),
                    sequence(seq),
                    challenge(3)
                )
                .is_err());
        }
        authority
            .renew(&caller, &binding, &challenge(1), sequence(1), challenge(2))
            .unwrap();
        time.0.set(19_999);
        assert!(authority.may_start(&caller, &binding));
        assert!(authority
            .renew(&caller, &binding, &challenge(1), sequence(1), challenge(3))
            .is_err());
        time.0.set(20_000);
        assert!(!authority.may_start(&caller, &binding));
        // Expiration is not document death: control and healthy features survive.
        assert!(authority.authorize_workspace(&caller, &binding).is_ok());
        authority
            .renew(&caller, &binding, &challenge(2), sequence(2), challenge(3))
            .unwrap();
        assert!(authority.may_start(&caller, &binding));
    }

    #[test]
    fn delayed_duplicate_and_superseded_replies_cannot_extend_request_deadline() {
        let time = Time::default();
        let mut guard = StartPermission::new(time.clone());
        let mut reply = Renewal {
            request_sequence: sequence(1),
            next_challenge: challenge(2),
            remaining_ms: START_LEASE_MS,
        };
        guard.requested(sequence(1)).unwrap();
        time.0.set(5_000);
        guard.renewed(&reply).unwrap();
        assert!(guard.renewed(&reply).is_err());
        time.0.set(20_000);
        assert!(!guard.may_start());
        guard.requested(sequence(2)).unwrap();
        assert!(guard.requested(sequence(2)).is_err());
        guard.requested(sequence(3)).unwrap();
        reply.request_sequence = sequence(2);
        assert!(guard.renewed(&reply).is_err());
        reply.request_sequence = sequence(3);
        time.0.set(40_000);
        assert_eq!(guard.renewed(&reply), Err(ProtocolError::Expired));
        assert!(!guard.may_start());
        guard.requested(sequence(4)).unwrap();
        guard.suspend();
        reply.request_sequence = sequence(4);
        assert!(guard.renewed(&reply).is_err());
    }

    #[test]
    fn initializing_attach_can_retry_but_cannot_reuse_current_attachment() {
        let mut authority = Authority::new(Time::default(), service());
        let caller = authority.register_workspace(document(1)).unwrap();
        let old = authority
            .attach(&caller, attachment(1), challenge(1))
            .unwrap();
        assert!(authority
            .attach(&caller, attachment(1), challenge(2))
            .is_err());
        let new = authority
            .attach(&caller, attachment(2), challenge(2))
            .unwrap();
        assert_eq!(old.document, new.document);
        assert!(authority.authorize_workspace(&caller, &old).is_err());
    }

    #[test]
    fn clock_overflow_cannot_grant_permission() {
        let time = Time::default();
        time.0.set(u64::MAX);
        let mut guard = StartPermission::new(time.clone());
        assert_eq!(
            guard.requested(sequence(1)),
            Err(ProtocolError::LimitExceeded)
        );
        let mut authority = Authority::new(time, service());
        let caller = authority.register_workspace(document(1)).unwrap();
        let binding = authority
            .attach(&caller, attachment(1), challenge(1))
            .unwrap();
        assert_eq!(
            authority.renew(&caller, &binding, &challenge(1), sequence(1), challenge(2)),
            Err(ProtocolError::LimitExceeded)
        );
        assert_eq!(authority.next_renewal_sequence().unwrap(), sequence(1));
    }
}
