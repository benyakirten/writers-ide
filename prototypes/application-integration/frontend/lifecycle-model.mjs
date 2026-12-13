import {
	boundedText,
	fixtureConfig,
	generation,
	requireThat,
	REPLACEMENT_VARIANTS,
	QUIT_RACE_VARIANTS,
	EMPTY_REPLACEMENT_HASH,
} from './lifecycle-transport.mjs';

export async function hashText(text) {
	const bytes = new TextEncoder().encode(boundedText(text));
	const digest = await crypto.subtle.digest('SHA-256', bytes);
	return Array.from(new Uint8Array(digest), (byte) => byte.toString(16).padStart(2, '0')).join('');
}
export function generatedText(nonce) {
	requireThat(typeof nonce === 'string' && /^[0-9a-f]{32}$/.test(nonce), 'Page nonce required');
	return `Generated lifecycle smoke text. Disposable page instance: ${nonce}.`;
}
export function boundedStall(now = () => performance.now()) {
	const start = now();
	let previous = start;
	requireThat(Number.isFinite(start), 'Monotonic clock required');
	while (previous - start < 15000) {
		const current = now();
		requireThat(Number.isFinite(current) && current >= previous, 'Clock moved backwards');
		previous = current;
	}
}
export function asynchronousSentinel() {
	return new Promise((resolve) => setTimeout(resolve, 0));
}
function pendingSentinel() {
	return new Promise(() => {});
}
async function failedSentinel() {
	await asynchronousSentinel();
	throw new Error('Deliberate synthetic consumer cleanup failure');
}
function sameTuple(left, right) {
	return left.attempt === right.attempt && left.generation === right.generation;
}
export class LifecycleModel {
	constructor({
		config,
		send,
		render = () => {},
		reportError = () => {},
		hash = hashText,
		consumer,
		provider = asynchronousSentinel,
		now,
		delay = (milliseconds) => new Promise((resolve) => setTimeout(resolve, milliseconds)),
	}) {
		this.config = fixtureConfig(config, config.role);
		this.send = send;
		this.render = render;
		this.reportError = reportError;
		this.hash = hash;
		this.consumer =
			consumer ??
			(config.variant === 'l05-failure'
				? failedSentinel
				: ['l05-pending', 'l05-stall'].includes(config.variant)
					? pendingSentinel
					: asynchronousSentinel);
		this.provider = provider;
		this.now = now;
		this.delay = delay;
		this.replacement = config.bootstrap === 'replacement-workspace';
		this.replacementReadyStage = null;
		this.replacementStart = false;
		this.consentDecision = null;
		this.consentStage = null;
		this.initializationTask = null;
		this.initialized = false;
		this.statusReadOnly = false;
		this.recoveryStage = null;
		this.hiddenProgress = null;
		this.generation = '0';
		this.attempt = null;
		this.text = '';
		this.fenced = false;
		this.busy = false;
		this.decision = null;
		this.ready = false;
		this.readyRequested = false;
		this.fixtureQuitReadyStage = null;
		this.fixtureQuitDecision = null;
		this.automaticStopped = false;
		this.hiddenProbesReady = false;
		this.accepted = false;
		this.cancelledOnce = false;
		this.staleTest = false;
		this.staleTestDone = false;
		this.cleanupTask = null;
		this.waitingTask = null;
		this.switchedTask = null;
		this.automaticTask = Promise.resolve();
		this.error = null;
	}
	binding() {
		return { attempt: this.attempt, generation: this.generation };
	}
	update() {
		this.render(this);
	}
	fail(error) {
		this.error = error instanceof Error ? error.message : String(error);
		this.update();
		this.reportError(error);
	}
	async call(kind, binding = this.binding(), extra = {}, replyKind = kind) {
		const reply = await this.send({ kind, ...extra }, binding);
		requireThat(
			reply.kind === replyKind && reply.document === this.config.document,
			'Unexpected native reply',
		);
		requireThat(sameTuple(reply, binding), 'Native reply tuple mismatch');
		return reply;
	}
	async start(text) {
		this.initialText = text;
		const attached = await this.send({ kind: 'attach' }, { generation: '0', attempt: null });
		requireThat(
			attached.kind === (this.replacement ? 'replacement-attached' : 'attached') &&
				attached.document === this.config.document,
			'Invalid attachment reply',
		);
		generation(attached.generation);
		if (this.config.role === 'workspace') {
			requireThat(
				attached.generation === '0' && attached.attempt === null,
				'Invalid workspace attachment',
			);
			if (this.replacement) {
				this.replacementReadyStage = 'pending';
				try {
					await this.call('replacement-ready');
					this.replacementReadyStage = 'succeeded';
				} catch (error) {
					this.replacementReadyStage = 'failed';
					throw error;
				}
				await this.presentReplacementConsent();
				await this.initializeReplacement();
				return;
			}
			this.initialized = true;
			await this.edit(typeof text === 'function' ? text() : text);
		} else {
			requireThat(attached.attempt !== null, 'Status requires accepted attempt');
			this.attempt = attached.attempt;
			this.generation = attached.generation;
		}
		await this.finishStart();
	}
	presentReplacementConsent() {
		if (this.replacementReadyStage !== 'succeeded' || !this.consentDecision || this.error) {
			return;
		}
		if (this.consentStage !== 'pending') {
			return;
		}
		this.consentStage = 'observing';
		this.attempt = this.consentDecision.attempt;
		this.decision = this.consentDecision;
		this.update();
		this.automaticTask = this.observeReplacementConsent(this.decision);
		this.automaticTask.catch((error) => this.fail(error));
		return this.automaticTask;
	}
	async observeReplacementConsent(decision) {
		requireThat(this.text === '' && this.generation === '0', 'Replacement must remain empty');
		const hash = await this.hash(this.text);
		if (['cancelling', 'cancelled'].includes(this.consentStage)) {
			return;
		}
		requireThat(!this.error && hash === EMPTY_REPLACEMENT_HASH, 'Invalid empty replacement hash');
		await this.call('replacement-consent-observed', decision, {
			hash,
			sentinel: 'empty-replacement-document',
		});
		if (['cancelling', 'cancelled'].includes(this.consentStage)) {
			return;
		}
		requireThat(!this.error && this.decision === decision, 'Consent decision changed');
		this.consentStage = 'observed';
		await this.accept();
	}
	initializeReplacement() {
		if (this.replacementReadyStage !== 'succeeded' || !this.replacementStart || this.error) {
			return;
		}
		if (!this.initializationTask) {
			this.initializationTask = this.initializeGeneratedText();
		}
		return this.initializationTask;
	}
	async initializeGeneratedText() {
		this.initialized = true;
		const text = typeof this.initialText === 'function' ? this.initialText() : this.initialText;
		await this.edit(text);
		await this.finishStart();
	}
	async finishStart() {
		this.readyRequested = true;
		if (this.config.variant === 'l10-fixture-quit' && this.config.role === 'workspace') {
			this.fixtureQuitReadyStage = 'pending';
			try {
				await this.call('ready');
				this.fixtureQuitReadyStage = 'succeeded';
			} catch (error) {
				this.fixtureQuitReadyStage = 'failed';
				throw error;
			}
		} else {
			await this.call('ready');
		}
		this.ready = true;
		this.update();
		if (this.config.role === 'workspace' && this.config.variant === 'l10-fixture-quit') {
			this.presentFixtureQuitDecision();
		} else if (this.config.role === 'workspace' && this.config.variant !== 'l01-window-control') {
			await this.close();
		} else if (
			this.config.role === 'status' &&
			this.config.automatic &&
			['l05-failure', 'l05-pending'].includes(this.config.variant)
		) {
			await this.keepWaiting();
		}
	}
	presentFixtureQuitDecision() {
		if (
			this.fixtureQuitReadyStage !== 'succeeded' ||
			!this.fixtureQuitDecision ||
			this.error ||
			this.automaticStopped
		) {
			return;
		}
		this.attempt = this.fixtureQuitDecision.attempt;
		this.decision = this.fixtureQuitDecision;
		this.update();
		this.automaticTask = this.automaticTask.then(() => this.automaticDecision());
		this.automaticTask.catch((error) => this.fail(error));
	}
	async edit(text) {
		requireThat(
			this.config.role === 'workspace' &&
				(!this.replacement || this.initialized) &&
				!this.error &&
				!this.fenced &&
				!this.busy &&
				!this.accepted,
			'Mutation gate is closed',
		);
		boundedText(text);
		const next = generation((BigInt(this.generation) + 1n).toString());
		this.busy = true;
		this.text = text;
		this.generation = next;
		this.update();
		try {
			const hash = await this.hash(text);
			await this.call('changed', this.binding(), { hash, sentinel: 'generated-lifecycle-text' });
		} finally {
			this.busy = false;
			this.update();
		}
	}
	async close() {
		requireThat(this.config.variant !== 'l10-fixture-quit', 'Fixture Quit forbids frontend Close');
		requireThat(this.ready && !this.fenced && !this.busy && !this.accepted, 'Close unavailable');
		requireThat(
			this.config.variant !== 'l01-window-control',
			'Use the physical window close control',
		);
		await this.call('close', this.binding(), {}, 'close-requested');
	}
	accept() {
		const decision = this.decision;
		if (this.config.variant === 'l10-fixture-quit') {
			requireThat(
				this.fixtureQuitReadyStage === 'succeeded' && this.ready,
				'Matching Ready reply required before Accept',
			);
		}
		requireThat(
			!this.error && (!this.consentDecision || this.consentStage === 'observed'),
			'Consent acknowledgement required before Accept',
		);
		requireThat(decision && !this.busy && !this.fenced && !this.accepted, 'Accept unavailable');
		requireThat(sameTuple(decision, this.binding()), 'Stale local decision');
		if (this.config.variant === 'l01-window-control') {
			requireThat(this.cancelledOnce, 'Cancel the first physical close decision');
		}
		// Close every local edit path before any asynchronous invocation. A missing
		// or rejected response does not restore permission to mutate.
		this.fenced = true;
		if (this.consentDecision) {
			this.consentStage = 'accepting';
		}
		this.update();
		return this.finishAccept(decision);
	}
	async finishAccept(decision) {
		if (this.config.variant === 'l02-lost-reply') {
			await this.recoverAcceptance(decision);
		} else {
			await this.call('accept', decision, { fenced: true }, 'accepted');
		}
		this.accepted = true;
		if (this.consentDecision) {
			this.consentStage = 'accepted';
		}
		this.update();
	}
	async recoverAcceptance(binding) {
		this.recoveryStage = 'accepting';
		let withheld = false;
		try {
			await this.call('accept', binding, { fenced: true }, 'accepted');
		} catch (error) {
			if (
				error?.lifecycleInvokeRejected !== true ||
				error.cause !== 'fixture-accept-reply-withheld'
			) {
				throw error;
			}
			withheld = true;
		}
		requireThat(withheld, 'Acceptance reply was not withheld');
		this.recoveryStage = 'checking';
		await this.checkRetainedClose(binding);
		// These two probes deliberately bypass UI guards only in this exact case.
		await this.call('accept', binding, { fenced: true }, 'accepted');
		let refused = false;
		try {
			await this.call('cancel', binding, {}, 'cancelled');
		} catch (error) {
			if (
				error?.lifecycleInvokeRejected !== true ||
				error.cause !== 'accepted close cannot be cancelled'
			) {
				throw error;
			}
			refused = true;
		}
		requireThat(refused, 'Native incorrectly allowed late Cancel');
		await this.checkRetainedClose(binding);
		requireThat(
			!this.error && this.fenced && sameTuple(binding, this.binding()) && !this.cleanupTask,
			'Recovery fence or order changed',
		);
		this.recoveryStage = 'acknowledging';
		await this.call('close-recovery-observed', binding, { fenced: true });
		this.recoveryStage = 'observed';
	}
	async checkRetainedClose(binding) {
		const { state } = await this.call('close-status', binding);
		requireThat(
			!this.error &&
				this.fenced &&
				sameTuple(binding, this.binding()) &&
				state.outcome === 'accepted' &&
				state.acceptedGeneration === binding.generation &&
				state.host === 'pending' &&
				state.drain === 'not-requested' &&
				state.destroyed === false,
			'Retained close state changed',
		);
	}
	async cancel() {
		const decision = this.decision;
		requireThat(
			decision && !this.error && !this.fenced && !this.busy && !this.accepted && !this.cleanupTask,
			'Cancel unavailable',
		);
		this.fenced = true;
		this.busy = true;
		if (['l10-last-window', 'l10-fixture-quit'].includes(this.config.variant)) {
			this.automaticStopped = true;
		}
		if (this.consentDecision) {
			this.consentStage = 'cancelling';
		}
		this.update();
		try {
			await this.call('cancel', decision, {}, 'cancelled');
			requireThat(
				this.decision === decision && sameTuple(decision, this.binding()),
				'Cancel no longer matches decision',
			);
		} finally {
			this.busy = false;
			this.update();
		}
		this.fenced = false;
		this.decision = null;
		this.cancelledOnce = true;
		this.update();
		if (this.consentDecision) {
			this.consentStage = 'cancelled';
			this.update();
			return;
		}
		// Fresh capture also proves that Cancel preserved exactly the same text.
		await this.edit(this.text);
	}
	isHiddenVariant() {
		return ['l04-hidden', 'l04-other-application'].includes(this.config.variant);
	}
	event(event) {
		if (event.kind === 'decision' && this.config.variant === 'l10-fixture-quit') {
			requireThat(
				!this.error &&
					this.config.role === 'workspace' &&
					['pending', 'succeeded'].includes(this.fixtureQuitReadyStage) &&
					!this.fixtureQuitDecision &&
					!this.automaticStopped &&
					!this.busy &&
					!this.fenced &&
					!this.accepted &&
					!this.cleanupTask &&
					this.generation === '1' &&
					this.attempt === null &&
					event.document === this.config.document &&
					event.generation === '1' &&
					typeof event.attempt === 'string' &&
					/^[0-9a-f]{32}$/.test(event.attempt),
				'Unexpected fixture Quit decision binding or order',
			);
			this.fixtureQuitDecision = event;
			this.presentFixtureQuitDecision();
			return;
		}
		if (event.kind === 'replacement-consent') {
			requireThat(
				!this.error &&
					this.replacement &&
					this.config.variant === 'l09-show-success' &&
					['pending', 'succeeded'].includes(this.replacementReadyStage) &&
					!this.consentDecision &&
					!this.initialized &&
					this.text === '' &&
					this.generation === '0' &&
					this.attempt === null &&
					event.document === this.config.document &&
					event.generation === '0' &&
					typeof event.attempt === 'string' &&
					/^[0-9a-f]{32}$/.test(event.attempt),
				'Unexpected replacement consent binding or order',
			);
			this.consentDecision = event;
			this.consentStage = 'pending';
			return this.presentReplacementConsent();
		}
		if (event.kind === 'replacement-start') {
			requireThat(!QUIT_RACE_VARIANTS.includes(this.config.variant), 'Quit race forbids starts');
			requireThat(
				!this.error &&
					this.replacement &&
					['pending', 'succeeded'].includes(this.replacementReadyStage) &&
					!this.replacementStart &&
					event.document === this.config.document &&
					event.generation === '0' &&
					event.attempt === null,
				'Unexpected replacement start binding or order',
			);
			this.replacementStart = true;
			return this.initializeReplacement();
		}
		if (event.kind === 'replacement-status') {
			requireThat(
				!this.error &&
					this.config.role === 'status' &&
					REPLACEMENT_VARIANTS.includes(this.config.variant) &&
					this.readyRequested &&
					!this.statusReadOnly &&
					event.document === this.config.document &&
					event.attempt !== null &&
					sameTuple(event, this.binding()),
				'Unexpected replacement status binding or order',
			);
			this.statusReadOnly = true;
			this.update();
			return;
		}
		if (this.replacement && this.consentDecision) {
			requireThat(
				!this.error &&
					event.document === this.config.document &&
					sameTuple(event, this.binding()) &&
					((event.kind === 'cleanup' &&
						this.fenced &&
						['accepting', 'accepted'].includes(this.consentStage)) ||
						(event.kind === 'cancelled' && this.consentStage === 'cancelling')),
				'Unexpected consent-only event binding or order',
			);
		} else {
			requireThat(!this.replacement || this.initialized, 'Replacement initialization not granted');
		}
		if (event.kind === 'hidden-probes-ready') {
			requireThat(
				!this.error &&
					this.config.role === 'status' &&
					this.config.variant === 'l04-other-application' &&
					this.readyRequested &&
					event.document === this.config.document &&
					sameTuple(event, this.binding()) &&
					!this.hiddenProbesReady &&
					!this.switchedTask,
				'Unexpected hidden readiness binding or order',
			);
			this.hiddenProbesReady = true;
			this.update();
			return;
		}
		if (['hidden-ipc-complete', 'hidden-check-released'].includes(event.kind)) {
			requireThat(
				!this.error &&
					this.config.role === 'workspace' &&
					this.isHiddenVariant() &&
					event.document === this.config.document &&
					sameTuple(event, this.binding()) &&
					this.fenced &&
					this.hiddenProgress,
				'Unexpected hidden continuation binding or order',
			);
			const progress = this.hiddenProgress;
			if (event.kind === 'hidden-ipc-complete') {
				requireThat(!progress.ipcReceived, 'Duplicate hidden IPC completion');
				progress.ipcReceived = true;
				progress.resolveIpc();
			} else {
				requireThat(
					progress.timerSent && progress.ipcSent && !progress.released,
					'Early or duplicate hidden release',
				);
				progress.released = true;
				progress.resolveRelease();
			}
			return;
		}
		if (event.kind === 'cleanup' && this.isHiddenVariant()) {
			requireThat(
				!this.error &&
					this.config.role === 'workspace' &&
					this.fenced &&
					event.document === this.config.document &&
					sameTuple(event, this.binding()) &&
					!this.cleanupTask,
				'Unexpected hidden cleanup binding or order',
			);
		}
		if (event.kind === 'cleanup' && this.config.variant === 'l02-lost-reply') {
			requireThat(
				!this.error &&
					this.config.role === 'workspace' &&
					this.fenced &&
					event.document === this.config.document &&
					sameTuple(event, this.binding()) &&
					['acknowledging', 'observed'].includes(this.recoveryStage) &&
					!this.cleanupTask,
				'Unexpected recovery cleanup binding or order',
			);
		}
		if (event.document !== this.config.document || this.config.role !== 'workspace') {
			return;
		}
		if (event.generation !== this.generation) {
			return;
		}
		if (event.kind === 'decision') {
			if (event.attempt === null || this.accepted || this.cleanupTask || this.fenced) {
				return;
			}
			if (this.decision && this.decision.attempt !== event.attempt) {
				return;
			}
			if (this.decision && sameTuple(this.decision, event)) {
				return;
			}
			this.attempt = event.attempt;
			this.decision = event;
			this.freshDecision?.(event);
			this.update();
			if (this.config.automatic && !this.staleTest) {
				this.automaticTask = this.automaticTask.then(() => this.automaticDecision());
				this.automaticTask.catch((error) => this.fail(error));
			}
		} else if (event.kind === 'cleanup' && this.fenced && sameTuple(event, this.binding())) {
			if (!this.cleanupTask) {
				this.accepted = true;
				this.cleanupTask = this.cleanup(event);
				this.cleanupTask.catch((error) => this.fail(error));
			}
		}
		// Channel cancellation alone never unlocks a mutation fence.
	}
	async automaticDecision() {
		if (this.automaticStopped) {
			return;
		}
		if (this.config.variant === 'l01-cancel' && !this.cancelledOnce) {
			await this.cancel();
			await this.close();
			return;
		}
		if (this.config.variant === 'l01-stale' && !this.staleTestDone) {
			this.staleTest = true;
			const old = this.decision;
			const fresh = new Promise((resolve) => {
				this.freshDecision = resolve;
			});
			await this.edit(`${this.text}\nGenerated stale-generation edit.`);
			await fresh;
			this.freshDecision = null;
			this.fenced = true;
			this.update();
			let refused = false;
			try {
				await this.call('accept', old, { fenced: true }, 'accepted');
			} catch (error) {
				// Only the native invocation rejection proves refusal. Parsing errors
				// and mismatched successful replies must remain visible failures.
				if (error?.lifecycleInvokeRejected !== true) {
					throw error;
				}
				refused = true;
			}
			requireThat(refused, 'Native incorrectly accepted stale generation');
			requireThat(
				this.decision !== old && this.decision?.generation === this.generation,
				'Fresh native decision missing',
			);
			this.staleTestDone = true;
			this.staleTest = false;
			await this.finishAccept(this.decision);
			return;
		}
		await this.accept();
	}
	async hiddenContinuations(binding) {
		requireThat(!this.hiddenProgress, 'Hidden probes are one-shot');
		const progress = { ipcReceived: false, timerSent: false, ipcSent: false, released: false };
		const ipc = new Promise((resolve) => {
			progress.resolveIpc = resolve;
		});
		const release = new Promise((resolve) => {
			progress.resolveRelease = resolve;
		});
		this.hiddenProgress = progress;
		const timer = this.delay(60000);
		async function reportProbe(model, continuation, probe) {
			await continuation;
			requireThat(!model.error, 'Hidden probe stopped after application error');
			progress[`${probe}Sent`] = true;
			await model.call('hidden-probe-observed', binding, { probe });
		}
		const timerReport = reportProbe(this, timer, 'timer');
		const ipcReport = this.call('hidden-ipc-start', binding, {}, 'hidden-ipc-started').then(() =>
			reportProbe(this, ipc, 'ipc'),
		);
		await Promise.all([timerReport, ipcReport, release]);
	}
	async cleanup(binding) {
		if (this.isHiddenVariant()) {
			await this.hiddenContinuations(binding);
		}
		if (this.config.variant === 'l05-stall') {
			const started = this.call('stall-started', binding);
			// Do not yield between initiating the report and blocking JavaScript.
			// Waiting for its reply first would create a responsive pre-stall gap.
			boundedStall(this.now);
			await started;
			await this.call('stall-finished', binding);
		}
		try {
			await this.consumer();
		} catch (error) {
			if (this.config.variant !== 'l05-failure') {
				throw error;
			}
			await this.call('cleanup-failed', binding);
			this.fail(error);
			return;
		}
		await this.call('consumer-complete', binding);
		await this.provider();
		await this.call('provider-complete', binding);
	}
	operatorSwitchedApplication() {
		requireThat(
			this.config.role === 'status' &&
				this.config.variant === 'l04-other-application' &&
				this.ready &&
				this.hiddenProbesReady &&
				!this.error &&
				!this.switchedTask,
			'Operator confirmation unavailable',
		);
		this.switchedTask = this.call('operator-switched-application');
		this.update();
		return this.switchedTask;
	}
	keepWaiting() {
		requireThat(
			this.config.role === 'status' && this.ready && !this.statusReadOnly && !this.error,
			'Status not ready',
		);
		if (!this.waitingTask) {
			this.waitingTask = this.observeWaiting();
			this.update();
		}
		return this.waitingTask;
	}
	async observeWaiting() {
		const binding = this.binding();
		await this.call('keep-waiting', binding);
		if (!this.statusReadOnly) {
			await this.call('keep-waiting-observed', binding);
		}
		this.update();
	}
}
