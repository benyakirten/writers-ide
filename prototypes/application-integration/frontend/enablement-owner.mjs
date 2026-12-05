import { counter, instanceKey } from './enablement-wire.mjs';

// Execution guards restrict a native envelope. This module never computes a plan.
export class EnablementOwner {
	constructor(live, send, now = () => performance.now()) {
		this.live = live;
		this.send = send;
		this.now = now;
		this.highwater = 0n;
		this.generation = 0n;
		this.record = null;
		this.entered = false;
		this.current = false;
		this.admissionReady = false;
		this.closed = false;
		this.lease = 0;
		this.blocked = new Set();
		this.openings = [];
	}
	changed(_external) {
		this.generation++;
		if (this.record?.valid && !this.entered) {
			this.record.valid = false;
			this.current = false;
		}
		this.safety();
	}
	instances() {
		return this.live.instances().map((value) => {
			const key = instanceKey(value);
			if (value.history.blocked) {
				this.blocked.add(key);
			}
			return { ...value, history: { ...value.history, blocked: this.blocked.has(key) } };
		});
	}
	observation(ownedAction = null) {
		return {
			generation: this.generation.toString(),
			source: this.source,
			revision: this.revision,
			catalog: this.catalog,
			planningCurrent: this.current && this.now() < this.lease && !this.closed,
			recorderHealthy: this.live.ready && this.live.bridge.host.setupObservationHealthy,
			entered: this.entered,
			highwater: this.highwater.toString(),
			ownedAction,
			openings: this.openings.map(({ ticket, opening, project }) => ({ ticket, opening, project })),
			instances: this.instances(),
		};
	}
	async observe(ownedAction = null) {
		return this.send({
			kind: 'observe',
			attachment: this.attachment,
			observation: this.observation(ownedAction),
		});
	}
	synchronize(value) {
		if (this.entered || this.closed) {
			throw new Error('Owner cannot synchronize while entered/closed');
		}
		if (this.service && (this.service !== value.service || this.catalog !== value.catalogId)) {
			throw new Error('Service/catalog replacement requires controlled teardown');
		}
		if (this.record) {
			this.record.valid = false;
		}
		this.admissionReady = false;
		this.service = value.service;
		this.document = value.document;
		this.attachment = value.attachment;
		this.catalog = value.catalogId;
		this.source = value.source;
		this.revision = value.revision;
		this.base = structuredClone(value.base);
		this.current = true;
		this.generation++;
	}
	retire(value) {
		if (this.entered || !value.challenge) {
			throw new Error('Retirement unavailable');
		}
		const expected = counter(value.expectedHighwater);
		const retired = counter(value.retiredThrough);
		if (expected > this.highwater || retired < this.highwater) {
			throw new Error('Retirement mismatch');
		}
		this.highwater = retired;
		if (this.record) {
			this.record.valid = false;
		}
		this.generation++;
		return this.send({
			kind: 'retireAck',
			attachment: this.attachment,
			challenge: value.challenge,
			highwater: this.highwater.toString(),
		});
	}
	matches(value) {
		return (
			value.service === this.service &&
			value.document === this.document &&
			value.attachment === this.attachment
		);
	}
	async prepare(value) {
		if (!this.matches(value)) {
			throw new Error('Foreign preparation');
		}
		const sequence = counter(value.sequence);
		if (this.record?.prepare && JSON.stringify(this.record.prepare) === JSON.stringify(value)) {
			if (!this.record.valid || this.now() >= this.record.deadline || !this.current) {
				throw new Error('Preparation already retired');
			}
			return this.send(this.record.ack);
		}
		if (sequence !== this.highwater + 1n || this.entered) {
			throw new Error('Execution sequence refused');
		}
		// Retire on receipt even when refusing; a delayed delivery cannot become a new action.
		this.highwater = sequence;
		const identities = new Set(this.instances().map(instanceKey));
		const targets = new Set(value.targets.map(instanceKey));
		const accepted =
			this.current &&
			!this.closed &&
			this.now() < this.lease &&
			this.live.ready &&
			this.live.bridge.host.setupObservationHealthy &&
			value.generation === this.generation.toString() &&
			value.source === this.source &&
			value.revision === this.revision &&
			value.catalog === this.catalog &&
			value.fenceMs === 5000 &&
			targets.size === value.targets.length &&
			value.targets.every((target) => identities.has(instanceKey(target)));
		const ack = {
			kind: 'prepareAck',
			attachment: this.attachment,
			action: value.action,
			sequence: value.sequence,
			generation: value.generation,
			accepted,
		};
		if (accepted) {
			this.admissionReady = true;
		}
		this.record = {
			prepare: structuredClone(value),
			ack,
			deadline: this.now() + 5000,
			valid: accepted,
			attempted: new Set(),
			report: null,
		};
		return this.send(ack);
	}
	gate(value) {
		const record = this.record;
		return (
			record &&
			record.valid &&
			this.matches(value) &&
			value.action === record.prepare.action &&
			value.sequence === record.prepare.sequence &&
			value.generation === record.prepare.generation &&
			this.now() < record.deadline &&
			this.now() < this.lease &&
			this.current &&
			this.admissionReady &&
			!this.closed &&
			this.live.ready &&
			this.live.bridge.host.setupObservationHealthy
		);
	}
	find(target) {
		return this.live.rows.find(
			(row) =>
				row.component.packageId === target.packageId &&
				row.component.componentId === target.componentId &&
				(row.project?.openingId ?? null) === target.openingId &&
				(row.project?.id ?? null) === target.projectId &&
				target.windowId === this.document,
		);
	}
	intentAllows(row) {
		const identity = (value) =>
			value.packageId === row.component.packageId &&
			value.componentId === row.component.componentId;
		const application = this.base.applications.find(identity);
		if (!application) {
			return false;
		}
		let choice = application.choice;
		if (row.project) {
			if (this.live.bridge.host.projectReference(row.project.openingId) !== row.project) {
				return false;
			}
			const override = this.base.overrides.find(
				(value) => identity(value) && value.projectId === row.project.id,
			);
			if (!override) {
				return false;
			}
			if (override.choice !== 'inherit') {
				choice = override.choice;
			}
		}
		const prerequisites = this.base.prerequisites.find(
			(value) => identity(value) && value.projectId === (row.project?.id ?? null),
		);
		return choice === 'enabled' && prerequisites?.blockers.length === 0;
	}
	providersReady(row) {
		for (const dependency of row.component.dependencies.filter((value) => !value.optional)) {
			const provider = this.live.rows.find(
				(candidate) =>
					candidate.component.packageId === dependency.provider.packageId &&
					candidate.component.componentId === dependency.provider.componentId &&
					(candidate.project === null || candidate.project === row.project),
			);
			if (!provider || this.live.bridge.host.get(provider.slotId)?.status !== 'active') {
				return false;
			}
			const connection = this.live.bridge.host.unavailableRequiredPublications(row.slotId);
			if (connection.length) {
				return false;
			}
		}
		return true;
	}
	safety() {
		if (this.safetyEntered || this.entered) {
			return;
		}
		this.safetyEntered = true;
		try {
			for (const row of this.live.rows) {
				const runtime = this.live.bridge.host.get(row.slotId);
				if (
					runtime?.status === 'active' &&
					this.live.bridge.host.unavailableRequiredPublications(row.slotId).length
				) {
					row.stopActivation = runtime.instanceId;
					row.blocked = true;
					this.generation++;
				}
			}
			for (const row of this.live.rows) {
				if (
					row.stopActivation &&
					this.live.bridge.host.get(row.slotId)?.instanceId === row.stopActivation
				) {
					this.live.bridge.host.deactivate(row.slotId, { cascade: true });
					row.stopActivation = null;
				}
			}
		} finally {
			this.safetyEntered = false;
		}
	}
	async apply(value) {
		const record = this.record;
		if (
			!record ||
			!this.matches(value) ||
			value.action !== record.prepare.action ||
			value.sequence !== record.prepare.sequence
		) {
			throw new Error('Stale execution');
		}
		if (record.report) {
			if (record.delivery !== JSON.stringify(value)) {
				throw new Error('Duplicate payload mismatch');
			}
			return this.send(record.report);
		}
		if (
			!this.gate(value) ||
			value.extendsFence !== false ||
			value.catalog !== this.catalog ||
			value.preparedSource !== this.source ||
			value.preparedRevision !== this.revision ||
			JSON.stringify(value.targets) !== JSON.stringify(record.prepare.targets)
		) {
			record.valid = false;
			this.current = false;
			throw new Error('Expired or invalid execution fence');
		}
		if (value.kind === 'advanceAndApply') {
			if (
				counter(value.source) !== counter(this.source) + 1n ||
				counter(value.revision) <= counter(this.revision)
			) {
				throw new Error('Invalid source successor');
			}
			// One synchronous source transition; it never extends the original deadline.
			for (const change of value.changes) {
				const rows = change.projectId === null ? this.base.applications : this.base.overrides;
				const row = rows.find(
					(candidate) =>
						candidate.packageId === change.component.packageId &&
						candidate.componentId === change.component.componentId &&
						(candidate.projectId ?? null) === change.projectId,
				);
				if (!row || row.choice !== change.before) {
					throw new Error('Saved choice provenance mismatch');
				}
			}
			for (const change of value.changes) {
				const rows = change.projectId === null ? this.base.applications : this.base.overrides;
				const row = rows.find(
					(candidate) =>
						candidate.packageId === change.component.packageId &&
						candidate.componentId === change.component.componentId &&
						(candidate.projectId ?? null) === change.projectId,
				);
				row.choice = change.after;
			}
			if (value.policy) {
				this.base.retryPolicy = value.policy;
			}
			this.source = value.source;
			this.revision = value.revision;
		} else if (value.source !== this.source || value.revision !== this.revision) {
			throw new Error('No-write provenance mismatch');
		}
		for (const instance of value.instances) {
			if (instance.blockers?.length) {
				const row = this.find(instance);
				if (row && !this.blocked.has(instanceKey(instance))) {
					row.blocked = true;
					this.blocked.add(instanceKey(instance));
					this.generation++;
				}
			}
		}
		const outcomes = new Map(
			value.targets.map((target) => {
				const preview = value.instances.find(
					(instance) => instanceKey(instance) === instanceKey(target),
				);
				return [
					instanceKey(target),
					preview?.observed.status !== 'active' && preview?.blockers.length
						? 'blocked'
						: 'unchanged',
				];
			}),
		);
		record.delivery = JSON.stringify(value);
		for (const [operation, targets] of [
			['stop', value.stops],
			['start', value.starts],
		]) {
			for (const target of targets) {
				const key = instanceKey(target);
				if (!outcomes.has(key)) {
					throw new Error('Envelope widens prepared targets');
				}
				const row = this.find(target);
				if (!row) {
					outcomes.set(key, 'departed');
					continue;
				}
				if (!this.gate(value)) {
					outcomes.set(key, 'unfinished');
					continue;
				}
				if (operation === 'start') {
					const retry =
						value.request?.kind === 'retry' &&
						instanceKey(value.request.instance) === key &&
						value.retryAllowances.some((allowance) => instanceKey(allowance) === key);
					if (
						!row.registered ||
						!this.intentAllows(row) ||
						record.attempted.has(key) ||
						(row.setup === 'failed' && !retry) ||
						!this.providersReady(row)
					) {
						row.blocked = true;
						outcomes.set(key, 'blocked');
						continue;
					}
					if (this.live.bridge.host.get(row.slotId)?.status === 'active') {
						continue;
					}
					record.attempted.add(key);
				}
				this.entered = true;
				try {
					if (operation === 'start') {
						this.live.bridge.host.activate(row.slotId);
						outcomes.set(key, 'started');
					} else {
						this.live.bridge.host.deactivate(row.slotId, { cascade: true });
						outcomes.set(key, 'stopped');
					}
				} catch {
					outcomes.set(
						key,
						row.setup === 'failed'
							? 'own-setup-failed'
							: operation === 'start'
								? 'blocked'
								: 'unfinished',
					);
				} finally {
					this.entered = false;
				}
				if (!this.live.bridge.host.setupObservationHealthy) {
					record.valid = false;
					this.current = false;
					outcomes.set(key, 'unfinished');
				}
				this.safety();
			}
		}
		const instances = value.targets.map((target) => {
			const observed = this.live.bridge.host.setupObservationHealthy
				? (this.instances().find((candidate) => instanceKey(candidate) === instanceKey(target)) ??
					null)
				: null;
			let outcome = outcomes.get(instanceKey(target));
			if (outcome === 'started' && observed?.status !== 'active') {
				outcome = 'stopped';
			}
			if (!observed) {
				outcome = this.live.bridge.host.setupObservationHealthy ? 'departed' : 'unfinished';
			}
			return { ...target, outcome, observed };
		});
		const complete = instances.every(
			(row) => row.outcome !== 'unfinished' && row.outcome !== 'departed',
		);
		record.report = {
			kind: 'applied',
			attachment: this.attachment,
			action: value.action,
			sequence: value.sequence,
			source: this.source,
			revision: this.revision,
			report: { instances, complete },
		};
		return this.send(record.report);
	}
}
