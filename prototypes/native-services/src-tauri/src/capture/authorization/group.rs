use super::*;
use crate::plugin_registry::{Coverage, PermissionEffect};

pub(in crate::plugin_native::capture) struct Group {
    host: Coordinator<Readers>,
}

#[derive(Default)]
struct Readers(Vec<Option<Reader>>);

struct Reader {
    client: Client,
    opening: Opening,
    document: Document,
    authorization: Authorization,
    activation: Activation,
    credential: String,
}

impl Reader {
    fn access(&mut self) -> (&str, Access<'_>) {
        let access = Access {
            activation: &mut self.activation,
            document: &self.document,
            opening: &self.opening,
        };
        (&self.credential, access)
    }
}

impl Live for Readers {
    fn stop_all(&mut self) {
        for slot in &mut self.0 {
            *slot = None;
        }
    }

    fn update(
        &mut self,
        registry: &Fixture,
        snapshot: &EnablementSnapshot,
        change: Change,
        immediate: bool,
    ) {
        let project = registry.project();
        for slot in &mut self.0 {
            let Some(reader) = slot else { continue };
            if !change.applies(reader.client, project, project) {
                continue;
            }
            if immediate && !matches!(change, Change::Mode(_)) {
                *slot = None;
                continue;
            }
            let selected = registry.selected(snapshot, project, reader.client);
            let valid = selected.is_some_and(|component| {
                reader
                    .authorization
                    .revalidate(snapshot.permission_mode, &component.decisions)
                    .is_ok()
            });
            if !valid {
                *slot = None;
            }
        }
    }
}

impl Group {
    pub(in crate::plugin_native::capture) async fn new() -> Self {
        let mut host = Coordinator::create(|_| Readers::default()).await;
        let coverage = Coverage::Project(host.registry.project());
        for client in Client::ALL {
            host.change(Change::Review(
                client,
                coverage,
                PermissionEffect::ApproveExplicit,
            ))
            .await
            .unwrap();
        }
        Self { host }
    }

    pub(in crate::plugin_native::capture) fn opening(&self) -> Opening {
        self.host.registry.opening()
    }

    pub(in crate::plugin_native::capture) fn start(
        &mut self,
        client: Client,
        window: &Window,
        opening: &Opening,
        now: Instant,
    ) -> Result<usize> {
        self.host.check()?;
        let identity = opening.identity();
        let project = *identity.upgrade().ok_or(Code::Revoked)?;
        let registry = &self.host.registry;
        if project != registry.project() {
            return Err(Code::PermissionDenied);
        }
        self.host
            .decisions
            .allow_start(client, project, registry.project())?;
        let readers = &mut self.host.live.0;
        if readers
            .iter()
            .flatten()
            .any(|r| r.client == client && r.opening.identity().ptr_eq(&identity))
        {
            return Err(Code::LimitExceeded);
        }
        let snapshot = &self.host.snapshot;
        let component = registry
            .selected(snapshot, project, client)
            .ok_or(Code::PermissionDenied)?;
        let document = window.document();
        let authorization =
            Authorization::for_content(&document, &component, snapshot.permission_mode, opening)?;
        let (mut activation, bytes) = Activation::start(&authorization, now)?;
        let offer = fixture::parse(bytes);
        let attached = activation.handle(&document, attach(&offer), now)?;
        let reply = fixture::parse(attached);
        let credential = reply["result"]["credential"]
            .as_str()
            .ok_or(Code::Unavailable)?
            .to_owned();
        activation.handle(&document, confirm(&offer, &credential), now)?;
        let id = readers.len();
        readers.push(Some(Reader {
            client,
            opening: opening.clone(),
            document,
            authorization,
            activation,
            credential,
        }));
        Ok(id)
    }

    pub(in crate::plugin_native::capture) fn lease(
        &mut self,
        id: usize,
        now: Instant,
    ) -> Result<Lease> {
        let (credential, mut access) = self.reader(id)?.access();
        access.confirmed(credential, now)
    }

    pub(in crate::plugin_native::capture) fn access(
        &mut self,
        id: usize,
    ) -> Result<impl ConsumerAccess + '_> {
        let (_, access) = self.reader(id)?.access();
        Ok(access)
    }

    fn reader(&mut self, id: usize) -> Result<&mut Reader> {
        self.host.check()?;
        self.host
            .live
            .0
            .get_mut(id)
            .and_then(Option::as_mut)
            .ok_or(Code::Revoked)
    }

    pub(in crate::plugin_native::capture) fn credential(&self, id: usize) -> Result<String> {
        if !self.host.registry.valid() || self.host.decisions.blocked() {
            return Err(Code::Revoked);
        }
        let reader = self
            .host
            .live
            .0
            .get(id)
            .and_then(Option::as_ref)
            .ok_or(Code::Revoked)?;
        Ok(reader.credential.clone())
    }

    pub(in crate::plugin_native::capture) fn stop(&mut self, id: usize) {
        if let Some(slot) = self.host.live.0.get_mut(id) {
            *slot = None;
        }
    }

    pub(in crate::plugin_native::capture) async fn deny(&mut self, client: Client) {
        let coverage = Coverage::Project(self.host.registry.project());
        self.host
            .change(Change::Review(client, coverage, PermissionEffect::Deny))
            .await
            .unwrap();
    }

    pub(in crate::plugin_native::capture) async fn disable_provider(&mut self) {
        self.host.change(Change::DisableProvider).await.unwrap();
    }

    pub(in crate::plugin_native::capture) async fn invalidate(&mut self) {
        self.host.registry.invalidate().await.unwrap();
        assert_eq!(self.host.check(), Err(Code::Revoked));
    }

    pub(in crate::plugin_native::capture) async fn shutdown(mut self) {
        self.host.stop_all();
        self.host.close().await;
    }
}

#[cfg(test)]
mod tests {
    use super::super::{decisions::Failure, tests::run, Group};
    use super::*;
    use crate::plugin_registry::RegistryError;
    use Client::*;

    #[test]
    fn independent_activations_bind_to_document_window_and_exact_opening() {
        run(async {
            let mut group = Group::new().await;
            assert!(group.host.live.0.is_empty());
            let first = group.opening();
            let second = group.opening();
            let wrong = Opening::new(group.host.registry.other_project());
            let window = Window::default();
            let now = Instant::now();
            for client in Client::ALL {
                assert_eq!(
                    group.start(client, &window, &wrong, now),
                    Err(Code::PermissionDenied)
                );
                let selected = group
                    .host
                    .registry
                    .selected(
                        &group.host.snapshot,
                        group.host.registry.other_project(),
                        client,
                    )
                    .unwrap();
                assert!(Authorization::for_content(
                    &window.document(),
                    &selected,
                    group.host.snapshot.permission_mode,
                    &wrong
                )
                .is_err());
            }
            let scanner = group.start(Scanner, &window, &first, now).unwrap();
            let short = group.start(Short, &window, &first, now).unwrap();
            let listener = group
                .start(Listener, &Window::default(), &first, now)
                .unwrap();
            let other = group.start(Scanner, &window, &second, now).unwrap();
            assert_eq!(
                group.start(Scanner, &Window::default(), &first, now),
                Err(Code::LimitExceeded)
            );
            let scan = group.lease(scanner, now).unwrap();
            let quick = group.lease(short, now).unwrap();
            assert!(scan.same_window(&quick));
            assert!(!scan.same_activation(&quick));
            assert!(!scan.same_window(&group.lease(listener, now).unwrap()));
            let credential = group.credential(scanner).unwrap();
            for id in [short, listener, other] {
                assert_eq!(
                    group.access(id).unwrap().confirmed(&credential, now).err(),
                    Some(Code::Revoked)
                );
            }
            {
                let mut access = group.access(scanner).unwrap();
                let (activation, document) = access.session();
                assert_eq!(
                    activation
                        .content(document, &second, &credential, now)
                        .err(),
                    Some(Code::PermissionDenied)
                );
                assert_eq!(
                    activation
                        .content(&window.document(), &first, &credential, now)
                        .err(),
                    Some(Code::Revoked)
                );
            }
            group.stop(scanner);
            let fresh = group.start(Scanner, &window, &first, now).unwrap();
            assert_ne!(fresh, scanner);
            assert_eq!(scan.gate(now), Err(Code::Revoked));
            assert_eq!(group.lease(scanner, now).err(), Some(Code::Revoked));
            assert_eq!(
                group
                    .access(fresh)
                    .unwrap()
                    .confirmed(&credential, now)
                    .err(),
                Some(Code::Revoked)
            );
            for id in [short, listener, other, fresh] {
                group.lease(id, now).unwrap();
            }
            group.shutdown().await;
        });
    }

    #[test]
    fn failed_denial_survives_reload_reopening_and_another_components_save() {
        run(async {
            let mut group = Group::new().await;
            let first = group.opening();
            let second = group.opening();
            let window = Window::default();
            let now = Instant::now();
            let [scanner, short, listener] =
                Client::ALL.map(|client| group.start(client, &window, &first, now).unwrap());
            let other = group.start(Short, &window, &second, now).unwrap();
            let lease = group.lease(short, now).unwrap();
            let coverage = Coverage::Project(group.host.registry.project());
            let deny = Change::Review(Short, coverage, PermissionEffect::Deny);
            let error = RegistryError::Unavailable("busy".into());
            assert_eq!(
                group.host.fail_before_write(deny, error),
                Err(Failure::RetrySave)
            );
            assert_eq!(lease.gate(now), Err(Code::Revoked));
            assert_eq!(group.credential(other), Err(Code::Revoked));
            group.lease(listener, now).unwrap();
            group.lease(scanner, now).unwrap();
            group.deny(Listener).await;
            assert_eq!(group.lease(listener, now).err(), Some(Code::Revoked));
            for opening in [&first, &group.opening()] {
                for client in [Short, Listener] {
                    assert_eq!(
                        group.start(client, &window, opening, now),
                        Err(Code::PermissionDenied)
                    );
                }
            }
            group.deny(Short).await;
            assert_eq!(
                group.start(Short, &window, &second, now),
                Err(Code::PermissionDenied)
            );
            group.lease(scanner, now).unwrap();
            group.shutdown().await;
        });
    }

    #[test]
    fn provider_loss_stops_only_scanners_and_registry_loss_stops_everyone() {
        run(async {
            let mut group = Group::new().await;
            let window = Window::default();
            let now = Instant::now();
            let openings = [group.opening(), group.opening()];
            let readers = openings.each_ref().map(|opening| {
                Client::ALL.map(|client| {
                    let id = group.start(client, &window, opening, now).unwrap();
                    (id, group.lease(id, now).unwrap())
                })
            });
            group.disable_provider().await;
            for [(scanner, scan), (short, quick), (listener, slow)] in &readers {
                assert_eq!(scan.gate(now), Err(Code::Revoked));
                assert_eq!(group.credential(*scanner), Err(Code::Revoked));
                assert!(quick.same_activation(&group.lease(*short, now).unwrap()));
                assert!(slow.same_activation(&group.lease(*listener, now).unwrap()));
            }
            assert_eq!(
                group.start(Scanner, &window, &openings[0], now),
                Err(Code::PermissionDenied)
            );
            group.deny(Short).await;
            for [_, (_, quick), (_, slow)] in &readers {
                assert_eq!(quick.gate(now), Err(Code::Revoked));
                assert_eq!(slow.gate(now), Ok(Gate::Confirmed));
            }
            group.invalidate().await;
            for (id, lease) in readers.into_iter().flatten() {
                assert_eq!(lease.gate(now), Err(Code::Revoked));
                assert_eq!(group.lease(id, now).err(), Some(Code::Revoked));
            }
            assert_eq!(
                group.start(Listener, &window, &openings[0], now),
                Err(Code::Revoked)
            );
            group.shutdown().await;
        });
    }
}
