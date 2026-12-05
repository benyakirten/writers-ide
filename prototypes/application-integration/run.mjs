import { spawn, execFile } from 'node:child_process';
import { promisify } from 'node:util';
import { performance } from 'node:perf_hooks';
import { createHash, randomBytes } from 'node:crypto';
import { mkdir, readFile, realpath, rm, writeFile, lstat } from 'node:fs/promises';
import { platform, release, arch } from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

import {
	EnvironmentUnavailable,
	platformPlan,
	nativeParentPath,
	requireFile,
	findTool,
	pnpmInvocation,
	selectDeb,
	windowsEnvironmentProbe,
	copyLauncher,
	parseEnvironmentProbe,
	requireAvailableEnvironment,
} from './platform.mjs';

export const enablementStages = Object.freeze({
	normal: Object.freeze([
		'role-separation',
		'selected-catalog-provenance',
		'native-review-save',
		'per-owner-application',
		'controlled-reopen-persistence',
		'default-override-inheritance',
		'required-provider-cascade',
		'optional-provider-return',
		'exact-instance-retry',
		'retry-policy',
		'content-undo-placement-preserved',
		'healthy-activations-unchanged',
		'awaited-broker-settings-registry-cleanup',
	]),
	faults: Object.freeze([
		'unattached-member',
		'frozen-member',
		'preparation-expiry',
		'source-aba',
		'live-aba',
		'resource-noop-invalidation',
		'manager-destroyed-after-admission',
		'participant-close-before-cutoff',
		'participant-close-after-cutoff',
		'late-ack',
		'duplicate-confirmation',
		'duplicate-delivery',
		'lost-terminal-setup-history',
		'transaction-completion-uncertainty',
		'receipt-expiry',
		'full-budgets',
		'shutdown-service-replacement',
		'awaited-broker-settings-registry-cleanup',
	]),
});
export function enablementSelector(args) {
	if (args.length === 0) {
		return null;
	}
	if (args.length !== 1 || !/^--enablement=(normal|faults)$/.test(args[0])) {
		throw new Error(
			'Use no arguments for the existing campaigns, or exactly --enablement=normal|faults',
		);
	}
	return args[0].slice('--enablement='.length);
}
export function parseEnablementReport(output, runId, scenario) {
	if (!Object.hasOwn(enablementStages, scenario)) {
		throw new Error('Unknown enablement scenario');
	}
	const lines = output
		.split(/\r?\n/)
		.filter((line) => line.startsWith('APPLICATION_INTEGRATION_RESULT '));
	if (lines.length !== 1) {
		throw new Error('Exactly one enablement report required');
	}
	const raw = lines[0].slice('APPLICATION_INTEGRATION_RESULT '.length);
	if (Buffer.byteLength(raw, 'utf8') > 1024 * 1024) {
		throw new Error('Enablement report exceeds 1 MiB');
	}
	const report = JSON.parse(raw);
	if (
		report.version !== 1 ||
		report.campaign !== 'enablement' ||
		report.scenario !== scenario ||
		report.runId !== runId ||
		report.ok !== true ||
		report.cleanupComplete !== true
	) {
		throw new Error(
			`Invalid or incomplete enablement report: ${report.error ?? 'identity/outcome mismatch'}`,
		);
	}
	if (
		report.verifiedExecutableDelivery !== false ||
		report.trustedStaticCallbacks !== true ||
		report.catalogId !==
			'application-integration-enablement-b2-v1:1718103934b71d42ffb58ceff53f4252083911e4a6f27906b148c01d2234ee31'
	) {
		throw new Error('Missing exact catalog provenance/disclosure');
	}
	if (!Array.isArray(report.stages) || report.stages.length !== enablementStages[scenario].length) {
		throw new Error('Incomplete enablement stage set');
	}
	const names = new Set();
	for (const stage of report.stages) {
		if (
			!enablementStages[scenario].includes(stage.name) ||
			names.has(stage.name) ||
			stage.ok !== true ||
			!stage.evidence ||
			typeof stage.evidence !== 'object' ||
			Array.isArray(stage.evidence) ||
			Object.keys(stage.evidence).length === 0
		) {
			throw new Error('Missing, duplicate or unproved enablement stage');
		}
		names.add(stage.name);
	}
	// A stage label or frontend boolean cannot stand in for actual retained native observations.
	if (
		!Array.isArray(report.observations) ||
		report.observations.length !== 4 ||
		new Set(report.observations.map((row) => row.document)).size !== 4 ||
		!['manager', 'workspace-a', 'workspace-b', 'probe'].every((label) =>
			report.observations.some(
				(row) =>
					row.document === label &&
					Array.isArray(row.cases) &&
					row.cases.length > 0 &&
					row.cases.every((entry) => entry.ok === true),
			),
		)
	) {
		throw new Error('Missing actual role observations');
	}
	if (scenario === 'faults') {
		validateEnablementFaults(report);
	} else {
		validateEnablementNormal(report);
	}
	return report;
}

function enablementProof(condition, message) {
	if (!condition) {
		throw new Error(`Invalid enablement evidence: ${message}`);
	}
}
function canonicalCounter(value) {
	return (
		typeof value === 'string' &&
		/^(0|[1-9][0-9]*)$/.test(value) &&
		BigInt(value) <= 9223372036854775807n
	);
}
function enablementOwners(owners) {
	enablementProof(Array.isArray(owners) && owners.length === 2, 'two exact owners required');
	const names = owners.map((owner) => owner.document).sort();
	enablementProof(sameJson(names, ['workspace-a', 'workspace-b']), 'owner identities');
	for (const owner of owners) {
		const observation = owner.observation;
		enablementProof(
			observation?.catalog ===
				'application-integration-enablement-b2-v1:1718103934b71d42ffb58ceff53f4252083911e4a6f27906b148c01d2234ee31' &&
				canonicalCounter(observation.source) &&
				canonicalCounter(observation.revision) &&
				canonicalCounter(observation.generation) &&
				canonicalCounter(observation.highwater),
			'owner source provenance',
		);
		enablementProof(
			observation.planningCurrent === true &&
				observation.recorderHealthy === true &&
				observation.entered === false &&
				owner.eventFailure === null,
			'owner health',
		);
		enablementProof(
			Array.isArray(observation.openings) &&
				observation.openings.length === (owner.document === 'workspace-a' ? 2 : 1),
			'complete opening population',
		);
		enablementProof(
			Array.isArray(observation.instances) &&
				observation.instances.length === (owner.document === 'workspace-a' ? 13 : 8),
			'complete instance population',
		);
		for (const row of observation.instances) {
			enablementProof(
				row.windowId === owner.document &&
					row.packageId === '@enablement/fixture' &&
					['active', 'inactive', 'failed'].includes(row.status) &&
					Array.isArray(row.unavailableRequiredPublications) &&
					typeof row.history?.blocked === 'boolean' &&
					['not-run', 'succeeded', 'failed'].includes(row.history.setup),
				'complete instance observation',
			);
			enablementProof(
				row.status === 'active'
					? typeof row.activationId === 'string' && row.history.setup === 'succeeded'
					: row.activationId === null,
				'activation/history consistency',
			);
		}
	}
	return owners.flatMap((owner) => owner.observation.instances);
}
function enablementIds(owners, component) {
	return enablementOwners(owners)
		.filter((row) => row.componentId === component)
		.map((row) => row.activationId);
}
function enablementAction(action, durable) {
	const receipt = action?.receipt;
	enablementProof(
		receipt?.admission === 'admitted' &&
			receipt.terminal === true &&
			receipt.durable?.kind === durable &&
			/^[a-f0-9]{32}$/.test(receipt.action) &&
			canonicalCounter(receipt.sequence),
		'native-owned terminal receipt',
	);
	enablementProof(
		action.confirmation?.review === action.review?.review &&
			action.confirmation?.sequence === receipt.sequence &&
			action.confirmation?.consent === true &&
			/^[a-f0-9]{32}$/.test(action.review?.review),
		'review/confirmation binding',
	);
	enablementProof(
		Array.isArray(action.review.plan?.instances) &&
			Array.isArray(action.review.plan?.starts) &&
			Array.isArray(action.review.plan?.stops) &&
			Array.isArray(action.review.plan?.changes),
		'retained native plan',
	);
	for (const document of ['workspace-a', 'workspace-b']) {
		const result = receipt.runtime?.members?.[document];
		const expected = action.review.plan.instances.filter((row) => row.windowId === document);
		enablementProof(
			result?.kind === 'reported' &&
				result.report?.complete === true &&
				result.report.instances?.length === expected.length,
			'separate exact per-owner application report',
		);
		const keys = (rows) =>
			rows
				.map((row) =>
					JSON.stringify([
						row.packageId,
						row.componentId,
						row.projectId,
						row.windowId,
						row.openingId,
					]),
				)
				.sort();
		enablementProof(
			sameJson(keys(result.report.instances), keys(expected)),
			'exact applied instance set',
		);
	}
	enablementProof(
		action.durableObserved?.durable?.kind === durable,
		'configuration outcome separately observed',
	);
}
// This validates only the implemented native probes. It never qualifies a full faults PASS.
export function validateEnablementFaultProgress(report) {
	const required = [
		'receipt-expiry',
		'full-budgets',
		'participant-close-before-cutoff',
		'participant-close-after-cutoff',
		'manager-destroyed-after-admission',
	];
	const stages = new Map();
	for (const stage of report.stages ?? []) {
		if (!required.includes(stage.name)) {
			continue;
		}
		enablementProof(
			!stages.has(stage.name) && stage.ok === true && stage.evidence,
			'unique native fault evidence',
		);
		stages.set(stage.name, stage.evidence);
	}
	enablementProof(stages.size === required.length, 'complete implemented native fault subset');
	const expiry = stages.get('receipt-expiry');
	enablementProof(
		/^[a-f0-9]{32}$/.test(expiry.original?.action) &&
			canonicalCounter(expiry.original?.sequence) &&
			expiry.original.terminal === true,
		'expired terminal identity',
	);
	enablementProof(
		expiry.aged?.action === expiry.original.action &&
			expiry.aged.sequence === expiry.original.sequence &&
			expiry.aged.expiredBy === 'native-receipt-age',
		'native receipt ageing',
	);
	for (const result of [expiry.query, expiry.duplicate]) {
		enablementProof(
			result?.ok === false && result.error?.code === 'result-expired',
			'expiry cannot replay a sequence',
		);
	}
	enablementProof(sameJson(expiry.before, expiry.after), 'expiry performs no durable write');
	enablementProof(
		sameJson(enablementOwners(expiry.beforeOwners), enablementOwners(expiry.afterOwners)) &&
			sameJson(
				expiry.beforeOwners.map((owner) => owner.attempts),
				expiry.afterOwners.map((owner) => owner.attempts),
			),
		'expiry performs no setup replay',
	);
	const budget = stages.get('full-budgets');
	const reservation = budget.reservation;
	enablementProof(
		reservation?.totalCap === 32 * 1024 * 1024 &&
			reservation.ordinaryCap === reservation.totalCap - 320 * 1024 &&
			Number.isSafeInteger(reservation.retainedBefore) &&
			reservation.retainedBefore >= 0 &&
			Number.isSafeInteger(reservation.reserved) &&
			reservation.reserved > 0 &&
			reservation.retainedBefore + reservation.reserved === reservation.ordinaryCap,
		'real aggregate capacity reservation',
	);
	enablementProof(
		budget.refusal?.ok === false &&
			budget.refusal.error?.code === 'encoded-budget' &&
			budget.renewal?.valid === true &&
			budget.renewal.service === budget.before?.service,
		'budget refusal preserves essential renewal',
	);
	enablementProof(
		sameJson(budget.before, budget.after) &&
			canonicalCounter(budget.nextSequenceBefore) &&
			budget.nextSequenceBefore === budget.nextSequenceAfter,
		'budget refusal consumes no action or write',
	);
	for (const name of required.slice(2)) {
		const row = stages.get(name);
		const beforeCutoff = name === 'participant-close-before-cutoff';
		const document = name === 'manager-destroyed-after-admission' ? 'manager' : 'workspace-b';
		const point = beforeCutoff ? 'before-admission' : 'after-admission';
		enablementProof(
			row.closedDocument === document &&
				/^[a-f0-9]{32}$/.test(row.closedSession) &&
				/^[a-f0-9]{32}$/.test(row.replacementSession) &&
				row.closedSession !== row.replacementSession,
			'native termination and new lifetime',
		);
		enablementProof(
			row.gate?.point === point &&
				row.gate.action === row.receipt?.action &&
				row.gate.action === row.heldReceipt?.action &&
				/^[a-f0-9]{32}$/.test(row.gate.action) &&
				row.gate.released === false &&
				row.gate.finished === false &&
				row.gate.forcedRelease === false,
			'actual held native cutoff',
		);
		enablementProof(
			row.finishedGate?.action === row.gate.action &&
				row.finishedGate.point === point &&
				row.finishedGate.finished === true &&
				row.finishedGate.released === true &&
				row.finishedGate.forcedRelease === false,
			'explicit gate release without extending fence',
		);
		enablementProof(
			row.confirmation?.review === row.review &&
				row.receipt.operation?.review === row.review &&
				row.confirmation?.consent === true &&
				row.confirmation.sequence === row.receipt.sequence &&
				row.heldReceipt.sequence === row.receipt.sequence &&
				canonicalCounter(row.receipt.sequence) &&
				row.receipt.terminal === true,
			'retained review/action receipt',
		);
		enablementProof(
			Array.isArray(row.membersAfterClose) &&
				row.membersAfterClose.length === (document === 'manager' ? 2 : 1) &&
				row.membersAfterClose.every((member) => member.document !== document),
			'native membership ends only after document termination',
		);
		enablementProof(
			canonicalCounter(row.before?.revision) &&
				canonicalCounter(row.after?.revision) &&
				/^[a-f0-9]{32}$/.test(row.before.service) &&
				row.before.service === row.after.service &&
				row.heldReceipt.durable?.kind === 'pending',
			'bound durable observations',
		);
		if (beforeCutoff) {
			enablementProof(
				row.heldReceipt.admission === 'preparing' &&
					row.receipt.admission === 'not-admitted' &&
					row.receipt.durable?.kind === 'not-admitted' &&
					sameJson(row.before, row.after),
				'departure before admission commits nothing',
			);
		} else {
			enablementProof(
				row.heldReceipt.admission === 'admitted' &&
					row.receipt.admission === 'admitted' &&
					row.receipt.durable?.kind === 'saved' &&
					BigInt(row.after.revision) === BigInt(row.before.revision) + 1n &&
					row.after.providerChoice === (document === 'manager'),
				'admitted write survives caller/participant loss',
			);
			if (document !== 'manager') {
				enablementProof(
					row.receipt.runtime?.members?.[document]?.kind === 'departed',
					'saved choice does not fabricate departed application',
				);
			}
		}
		if (document === 'manager') {
			enablementProof(
				row.oldReviewRefusal?.ok === false && row.oldReviewRefusal.error?.code === 'stale-review',
				'replacement manager cannot reuse old consent',
			);
		}
	}
}

function nativeId(value) {
	return typeof value === 'string' && /^[a-f0-9]{32}$/.test(value);
}
function faultRefusal(value, code) {
	enablementProof(value?.ok === false && value.error?.code === code, `expected ${code} refusal`);
}
function faultDurable(value) {
	enablementProof(
		nativeId(value?.service) &&
			canonicalCounter(value.revision) &&
			typeof value.providerChoice === 'boolean',
		'current durable service/revision/choice',
	);
}
function faultReview(value) {
	enablementProof(
		value?.kind === 'review' &&
			nativeId(value.review) &&
			canonicalCounter(value.source) &&
			canonicalCounter(value.revision) &&
			value.expiresInMs === 60000 &&
			['instances', 'changes', 'starts', 'stops'].every((key) => Array.isArray(value.plan?.[key])),
		'retained native review schema',
	);
}
function faultBinding(action) {
	faultReview(action?.review);
	const receipt = action.receipt;
	enablementProof(
		nativeId(receipt?.action) &&
			canonicalCounter(receipt.sequence) &&
			receipt.sequence !== '0' &&
			receipt.terminal === true &&
			receipt.operation?.review === action.review.review &&
			action.confirmation?.kind === 'confirm' &&
			action.confirmation.review === action.review.review &&
			action.confirmation.sequence === receipt.sequence &&
			action.confirmation.consent === true &&
			sameJson(action.durableObserved?.durable, receipt.durable),
		'exact terminal action/review/confirmation/sequence binding',
	);
	return receipt;
}
function faultSaved(action) {
	const receipt = faultBinding(action);
	enablementAction(action, 'saved');
	enablementProof(canonicalCounter(receipt.durable.revision), 'saved stamped revision');
	return receipt;
}
function faultRoles(rows) {
	const documents = ['manager', 'probe', 'workspace-a', 'workspace-b'];
	enablementProof(Array.isArray(rows) && rows.length === 4, 'four role observations');
	const names = rows.map((row) => row.document).sort();
	enablementProof(sameJson(names, documents), 'exact native document roles');
	for (const row of rows) {
		const role = row.document.startsWith('workspace-') ? 'workspace' : row.document;
		const expected =
			role === 'manager'
				? ['enablement-manager-native-catalog']
				: ['review', 'confirm', 'resourceSave'].map((kind) => `enablement-${role}-denied-${kind}`);
		if (role === 'workspace') {
			expected.push(
				'enablement-workspace-real-host',
				'enablement-workspace-native-openings',
				'enablement-workspace-complete-observation',
			);
		}
		enablementProof(
			Array.isArray(row.cases) && row.cases.every((entry) => entry.ok === true),
			'role checks passed',
		);
		const actual = row.cases.map((entry) => entry.name).sort();
		expected.sort();
		enablementProof(sameJson(actual, expected), 'actual role-specific checks');
	}
}
function faultDrain(row, final = false) {
	enablementProof(
		row &&
			['brokerDrained', 'settingsDrained', 'attachmentSchedulerJoined', 'registryClosed'].every(
				(key) => row[key] === true,
			) &&
			row.registryError === null &&
			(final ? row.allRoundsClean === true : row.locationOwnerDropped === true && row.ok === true),
		'awaited broker/settings/registry/location drain',
	);
}
function faultDocuments(rows) {
	enablementProof(Array.isArray(rows) && rows.length === 4, 'complete document lifetimes');
	const names = rows.map((row) => row.document).sort();
	const sessions = rows.map((row) => row.session);
	enablementProof(
		sameJson(names, ['manager', 'probe', 'workspace-a', 'workspace-b']) &&
			sessions.every(nativeId) &&
			new Set(sessions).size === 4,
		'exact distinct native document lifetimes',
	);
}
function faultMembers(status, fresh = false) {
	enablementProof(
		nativeId(status?.service) &&
			canonicalCounter(status.source) &&
			canonicalCounter(status.revision) &&
			typeof status.invalid === 'boolean' &&
			status.stopping === false &&
			status.cleanupFailed === false &&
			Array.isArray(status.members) &&
			status.members.length === 2,
		'native service status',
	);
	const names = status.members.map((row) => row.document).sort();
	enablementProof(
		sameJson(names, ['workspace-a', 'workspace-b']),
		'exact native workspace members',
	);
	for (const member of status.members) {
		enablementProof(
			nativeId(member.session) &&
				nativeId(member.attachment) &&
				Array.isArray(member.openings) &&
				member.openings.length === (member.document === 'workspace-a' ? 2 : 1),
			'member lifetime/attachment/openings',
		);
		for (const opening of member.openings) {
			enablementProof(
				nativeId(opening.ticket) &&
					typeof opening.opening === 'string' &&
					opening.opening.length > 0 &&
					typeof opening.project === 'string' &&
					(!fresh || opening.state === 'live'),
				'native opening identities',
			);
		}
		const tickets = member.openings.map((row) => row.ticket);
		const openings = member.openings.map((row) => row.opening);
		enablementProof(
			new Set(tickets).size === member.openings.length &&
				new Set(openings).size === member.openings.length,
			'distinct opening identities',
		);
	}
}
function faultOwnerBindings(owners, status) {
	for (const owner of owners) {
		const member = status.members.find((row) => row.document === owner.document);
		enablementProof(
			owner.attachment === member?.attachment && owner.service === status.service,
			'exact snapshot service/member attachment',
		);
		const openings = owner.observation.openings;
		enablementProof(Array.isArray(openings), 'complete owner openings');
		const keys = (rows) =>
			rows.map(({ ticket, opening, project }) => JSON.stringify([ticket, opening, project])).sort();
		enablementProof(sameJson(keys(openings), keys(member.openings)), 'exact live owner openings');
	}
}
function faultNoReplay(before, after, service) {
	for (const rows of [before, after]) {
		enablementProof(Array.isArray(rows) && rows.length === 2, 'two setup snapshots');
		const names = rows.map((row) => row.document).sort();
		enablementProof(sameJson(names, ['workspace-a', 'workspace-b']), 'exact setup owners');
		for (const row of rows) {
			enablementProof(
				row.service === service &&
					nativeId(row.attachment) &&
					row.attempts &&
					typeof row.attempts === 'object' &&
					!Array.isArray(row.attempts) &&
					Object.values(row.attempts).every((count) => Number.isSafeInteger(count) && count >= 0) &&
					row.observation?.catalog ===
						'application-integration-enablement-b2-v1:1718103934b71d42ffb58ceff53f4252083911e4a6f27906b148c01d2234ee31' &&
					canonicalCounter(row.observation.source) &&
					canonicalCounter(row.observation.revision) &&
					canonicalCounter(row.observation.generation) &&
					canonicalCounter(row.observation.highwater) &&
					Array.isArray(row.observation.instances) &&
					row.observation.instances.length === (row.document === 'workspace-a' ? 13 : 8),
				'service-bound setup counters/population',
			);
		}
	}
	for (const old of before) {
		const current = after.find((row) => row.document === old.document);
		enablementProof(
			old.attachment === current.attachment && sameJson(old.attempts, current.attempts),
			'no setup replay or attachment replacement',
		);
	}
}

// Full campaign validation is separate from the five independently usable native progress probes.
export function validateEnablementFaults(report) {
	enablementProof(
		Array.isArray(report.stages) &&
			report.stages.length === enablementStages.faults.length &&
			report.stages.every(
				(stage) =>
					stage?.ok === true &&
					stage.evidence &&
					typeof stage.evidence === 'object' &&
					!Array.isArray(stage.evidence),
			),
		'all required fault stages passed',
	);
	const names = report.stages.map((stage) => stage.name).sort();
	enablementProof(
		sameJson(names, [...enablementStages.faults].sort()) &&
			Array.isArray(report.errors) &&
			report.errors.length === 0 &&
			report.error === null,
		'complete fault evidence without retained errors',
	);
	validateEnablementFaultProgress(report);
	const stages = Object.fromEntries(report.stages.map((stage) => [stage.name, stage.evidence]));
	faultRoles(report.observations);
	const unattached = stages['unattached-member'];
	faultRefusal(unattached?.refusal, 'incomplete-member');
	enablementProof(
		nativeId(unattached.nativeStatus?.service) &&
			unattached.nativeStatus.members?.length === 2 &&
			unattached.nativeStatus.members.some((row) => row.document === 'workspace-a') &&
			unattached.nativeStatus.members.some(
				(row) => row.document === 'workspace-b' && row.attachment === null,
			),
		'actual unattached workspace',
	);
	const aba = stages['source-aba'];
	faultReview(aba?.review);
	faultRefusal(aba.refusal, 'stale-review');
	const away = faultSaved(aba.away);
	const back = faultSaved(aba.back);
	enablementProof(
		away.action !== back.action &&
			BigInt(back.sequence) === BigInt(away.sequence) + 1n &&
			BigInt(back.durable.revision) === BigInt(away.durable.revision) + 1n &&
			away.operation.request?.choice === 'disabled' &&
			back.operation.request?.choice === 'enabled',
		'source ABA uses separate stamped writes',
	);
	const live = stages['live-aba'];
	faultReview(live?.review);
	faultRefusal(live.refusal, 'stale-review');
	enablementProof(
		live.transition?.document === 'workspace-a' &&
			live.transition.service === unattached.nativeStatus.service &&
			canonicalCounter(live.transition.observation?.generation) &&
			live.transition.observation.planningCurrent === true &&
			live.transition.observation.recorderHealthy === true &&
			live.transition.observation.instances?.length === 13,
		'live ABA complete observation',
	);
	const noop = stages['resource-noop-invalidation'];
	faultReview(noop?.review);
	faultRefusal(noop.refusal, 'stale-review');
	const resource = noop.write;
	enablementProof(
		resource?.receipt?.terminal === true &&
			resource.receipt.admission === 'admitted' &&
			nativeId(resource.receipt.action) &&
			canonicalCounter(resource.receipt.sequence) &&
			resource.receipt.operation?.kind === 'resourceSave' &&
			resource.receipt.operation.expectedRevision === resource.before?.revision &&
			resource.receipt.durable?.kind === 'saved' &&
			canonicalCounter(resource.before?.revision) &&
			sameJson(resource.before, resource.after) &&
			canonicalCounter(noop.after?.revision) &&
			noop.after.revision !== noop.review.revision,
		'real resource no-op invalidates old review',
	);
	const duplicate = stages['duplicate-confirmation'];
	const original = faultSaved(duplicate?.original);
	enablementProof(
		sameJson(original, duplicate.duplicate),
		'duplicate returns exact retained terminal receipt',
	);
	const delivery = stages['duplicate-delivery'];
	faultSaved(delivery?.action);
	enablementProof(
		sameJson(delivery.action, duplicate.original),
		'same duplicate confirmation/delivery action',
	);
	enablementOwners(delivery.before);
	enablementOwners(delivery.after);
	enablementProof(
		sameJson(original.operation.request, {
			kind: 'project-choice',
			component: { packageId: '@enablement/fixture', componentId: 'editor' },
			projectId: 'project-1',
			choice: 'inherit',
		}),
		'exact duplicate-delivery project action',
	);
	for (const before of delivery.before) {
		const after = delivery.after.find((owner) => owner.document === before.document);
		const opening = before.observation.openings.find((row) => row.project === 'project-1');
		enablementProof(
			opening && before.attempts && after.attempts,
			'duplicate setup counter population',
		);
		const key = `editor:${opening.opening}`;
		const expected = { ...before.attempts, [key]: (before.attempts[key] ?? 0) + 1 };
		enablementProof(
			sameJson(after.attempts, expected),
			'duplicate delivery starts each exact editor only once',
		);
	}
	faultRefusal(stages['late-ack']?.response, 'stale-application');
	const expired = faultBinding(stages['preparation-expiry']?.action);
	enablementProof(
		expired.admission === 'not-admitted' &&
			expired.durable?.kind === 'not-admitted' &&
			expired.durable.error?.code === 'prepare-expired' &&
			sameJson(expired.operation.request, { kind: 'recheck' }),
		'preparation expiry typed non-admission',
	);
	const history = stages['lost-terminal-setup-history'];
	faultSaved(history?.action);
	faultRefusal(history.response, 'lost-setup-history');
	enablementProof(
		history.action.receipt.runtime.members['workspace-a'].report.instances.some(
			(row) => row.componentId === 'provider' && row.outcome === 'own-setup-failed',
		),
		'real failed setup precedes lost history rejection',
	);
	const frozen = stages['frozen-member'];
	enablementProof(
		frozen?.freeze?.denied === true &&
			frozen.freeze.before &&
			sameJson(frozen.freeze.before, frozen.freeze.after) &&
			frozen.freeze.owner?.document === 'workspace-a' &&
			frozen.nativeStatus?.members?.length === 2 &&
			frozen.nativeStatus.members.some(
				(row) => row.document === 'workspace-a' && row.available === false,
			),
		'frozen actual member cannot admit work',
	);
	validateEnablementReplacement(stages);
	faultDrain(stages['awaited-broker-settings-registry-cleanup'], true);
}

function validateEnablementReplacement(stages) {
	const cases = stages['transaction-completion-uncertainty']?.cases;
	const rounds = stages['shutdown-service-replacement']?.rounds;
	enablementProof(
		Array.isArray(cases) && cases.length === 2 && Array.isArray(rounds) && rounds.length === 3,
		'two uncertainty cases and three controlled replacements',
	);
	const services = new Set();
	const sessions = new Set();
	const attachments = new Set();
	const tickets = new Set();
	const openings = new Set();
	const actions = new Set();
	enablementProof(
		rounds[0].oldStatus?.service === stages['full-budgets'].before.service,
		'first replacement retires original campaign service',
	);
	for (let index = 0; index < rounds.length; index++) {
		const row = rounds[index];
		const previous = index === 0 ? null : cases[index - 1];
		const phase = ['after-stale-member', 'after-transaction', 'after-completion'][index];
		enablementProof(
			row.phase === phase && row.ok === true && row.historicalOutcomeResolved === false,
			'ordered replacements reread current facts, not historical resolution',
		);
		faultDrain(row.drain);
		const replacement = row.replacement;
		faultDrain(replacement?.drain);
		enablementProof(sameJson(row.drain, replacement.drain), 'same retired service drain');
		faultDocuments(replacement.oldDocuments);
		faultDocuments(replacement.destruction?.documents);
		faultDocuments(replacement.freshDocuments);
		if (index > 0) {
			enablementProof(
				sameJson(replacement.oldDocuments, rounds[index - 1].replacement.freshDocuments),
				'next round retires the exact installed documents',
			);
		}
		enablementProof(
			replacement.destruction.nativeDestroyed === true &&
				sameJson(replacement.oldDocuments, replacement.destruction.documents),
			'confirmed old native destruction',
		);
		faultRoles(replacement.freshObservations);
		faultMembers(row.oldStatus);
		faultMembers(row.freshStatus, true);
		const oldService = row.oldStatus.service;
		const freshService = row.freshStatus.service;
		enablementProof(
			oldService !== freshService &&
				!services.has(freshService) &&
				row.freshStatus.invalid === false,
			'fresh healthy service identity',
		);
		if (index > 0) {
			enablementProof(
				oldService === rounds[index - 1].freshStatus.service &&
					sameJson(row.oldStatus, previous.status),
				'replacement retires exact uncertain service',
			);
		}
		services.add(oldService);
		services.add(freshService);
		for (const document of replacement.oldDocuments) {
			sessions.add(document.session);
		}
		for (const member of row.oldStatus.members) {
			attachments.add(member.attachment);
			for (const opening of member.openings) {
				tickets.add(opening.ticket);
				openings.add(opening.opening);
			}
		}
		for (const document of replacement.freshDocuments) {
			enablementProof(!sessions.has(document.session), 'no historical document authority reuse');
			sessions.add(document.session);
			enablementProof(
				!replacement.oldDocuments.some((old) => old.session === document.session),
				'fresh document sessions',
			);
		}
		for (const member of row.freshStatus.members) {
			enablementProof(
				!attachments.has(member.attachment),
				'no historical attachment authority reuse',
			);
			attachments.add(member.attachment);
			for (const opening of member.openings) {
				enablementProof(
					!tickets.has(opening.ticket) && !openings.has(opening.opening),
					'no historical opening authority reuse',
				);
				tickets.add(opening.ticket);
				openings.add(opening.opening);
			}
			const old = row.oldStatus.members.find((item) => item.document === member.document);
			const identity = replacement.freshDocuments.find((item) => item.document === member.document);
			const retired = replacement.oldDocuments.find((item) => item.document === member.document);
			enablementProof(
				member.session === identity.session &&
					old.session === retired.session &&
					member.session !== old.session &&
					member.attachment !== old.attachment,
				'fresh exact member sessions and attachments',
			);
			for (const opening of member.openings) {
				enablementProof(
					!row.oldStatus.members.some((item) =>
						item.openings.some(
							(oldOpening) =>
								oldOpening.ticket === opening.ticket || oldOpening.opening === opening.opening,
						),
					),
					'fresh genuine opening identities',
				);
			}
		}
		faultRefusal(row.staleService, 'stale-service');
		faultRefusal(row.staleDocument, 'denied');
		faultRefusal(row.oldResult, 'stale-service');
		faultDurable(row.recoveredCurrent);
		enablementProof(
			row.recoveredCurrent.service === freshService &&
				sameJson(row.recoveredCurrent, row.afterReplayCurrent),
			'replay cannot write fresh service',
		);
		faultNoReplay(row.beforeReplayOwners, row.afterReplayOwners, freshService);
		faultOwnerBindings(row.beforeReplayOwners, row.freshStatus);
		faultOwnerBindings(row.afterReplayOwners, row.freshStatus);
		const current = row.freshCurrent;
		enablementProof(
			current?.version === 1 &&
				current.service === freshService &&
				current.catalogId === row.beforeReplayOwners[0].observation.catalog &&
				current.nextActionSequence === '1' &&
				current.revision === row.recoveredCurrent.revision &&
				current.base?.source?.revision === current.revision,
			'fresh attachment/current reread',
		);
		if (previous) {
			const completion = previous.case === 'completion';
			const expectedRevision = BigInt(previous.before.revision) + (completion ? 1n : 0n);
			enablementProof(
				BigInt(row.recoveredCurrent.revision) === expectedRevision &&
					row.recoveredCurrent.providerChoice ===
						(completion ? previous.requestedChoice === 'enabled' : previous.before.providerChoice),
				'real fault recovered expected revision and choice',
			);
		}
		if (index < cases.length) {
			const proof = cases[index];
			const name = ['transaction', 'completion'][index];
			enablementProof(proof.case === name && proof.ok === true, 'ordered typed uncertainty cases');
			faultDurable(proof.before);
			enablementProof(
				sameJson(proof.before, row.recoveredCurrent) &&
					proof.requestedChoice === (proof.before.providerChoice ? 'disabled' : 'enabled'),
				'uncertainty bound to fresh service/current choice',
			);
			const receipt = faultBinding(proof.result);
			faultReview(proof.review);
			enablementProof(
				sameJson(proof.review, proof.result.review) &&
					proof.review.revision === proof.before.revision &&
					receipt.sequence === '1' &&
					receipt.operation.request?.kind === 'application-choice' &&
					sameJson(receipt.operation.request.component, {
						packageId: '@enablement/fixture',
						componentId: 'provider',
					}) &&
					receipt.operation.request.choice === proof.requestedChoice &&
					receipt.admission === 'admitted' &&
					receipt.durable?.kind === `${name}-outcome-unknown` &&
					proof.fault?.fault === name &&
					proof.fault.armed === true &&
					proof.fault.admitted === true &&
					proof.fault.action === receipt.action &&
					!actions.has(receipt.action),
				'exact real fault/action and distinct typed uncertainty',
			);
			actions.add(receipt.action);
			enablementProof(
				sameJson(proof.query, receipt) && sameJson(proof.duplicate, receipt),
				'query and duplicate retain same terminal uncertainty',
			);
			faultRefusal(proof.newReview, 'unavailable');
			faultMembers(proof.status);
			for (const member of proof.status.members) {
				const installed = row.freshStatus.members.find((item) => item.document === member.document);
				enablementProof(
					member.session === installed.session && member.attachment === installed.attachment,
					'uncertainty uses exact installed member authority',
				);
			}
			enablementProof(
				proof.status.service === freshService &&
					proof.status.invalid === true &&
					receipt.runtime?.kind === 'terminal' &&
					sameJson(Object.keys(receipt.runtime.members ?? {}).sort(), [
						'workspace-a',
						'workspace-b',
					]) &&
					Object.values(receipt.runtime.members).every((member) => member.kind === 'unfinished'),
				'uncertain service suspends starts without invented runtime success',
			);
			faultNoReplay(proof.beforeOwners, proof.afterOwners, freshService);
			faultOwnerBindings(proof.beforeOwners, proof.status);
			faultOwnerBindings(proof.afterOwners, proof.status);
		}
	}
	const fresh = rounds[2].freshAction;
	const receipt = faultSaved(fresh);
	enablementProof(
		receipt.sequence === '1' &&
			!actions.has(receipt.action) &&
			fresh.review.revision === rounds[2].recoveredCurrent.revision &&
			BigInt(receipt.durable.revision) === BigInt(fresh.review.revision) + 1n &&
			receipt.operation.request?.kind === 'application-choice' &&
			sameJson(receipt.operation.request.component, {
				packageId: '@enablement/fixture',
				componentId: 'provider',
			}) &&
			receipt.operation.request.choice === 'enabled' &&
			cases.every((proof) => proof.review.review !== fresh.review.review),
		'new explicit saved action after recovery',
	);
}

function validateEnablementNormal(report) {
	const stages = Object.fromEntries(report.stages.map((stage) => [stage.name, stage.evidence]));
	const roles = stages['role-separation'];
	enablementProof(
		Array.isArray(roles.roles) &&
			roles.roles.length === 4 &&
			new Set(roles.roles.map((row) => row.session)).size === 4 &&
			roles.roles.every((row) => row.handshaken === true && /^[a-f0-9]{32}$/.test(row.session)),
		'native document lifetimes',
	);
	enablementProof(
		roles.probe?.cases?.length === 3 &&
			roles.probe.cases.every(
				(row) => row.ok === true && row.name.startsWith('enablement-probe-denied-'),
			),
		'actual probe denials',
	);
	const initial = stages['selected-catalog-provenance'].initial;
	enablementProof(
		initial?.catalogId === report.catalogId &&
			initial.base?.catalog?.components?.length === 8 &&
			initial.base.projects?.length === 3 &&
			initial.base.artifacts?.length === 1,
		'complete selected catalog',
	);
	const artifact = initial.base.artifacts[0];
	enablementProof(
		artifact.packageId === '@enablement/fixture' &&
			artifact.artifactId === 'b2'.repeat(16) &&
			artifact.version === '1.0.0' &&
			/^[a-f0-9]{64}$/.test(artifact.fingerprint),
		'exact selected artifact',
	);
	const boot = enablementOwners(stages['per-owner-application'].owners);
	enablementProof(
		boot.filter((row) => row.status === 'active').length === 10,
		'real initial activation population',
	);
	const saved = stages['native-review-save'].action;
	enablementAction(saved, 'saved');
	const noOp = stages['native-review-save'].noOpAction;
	enablementAction(noOp, 'saved');
	enablementProof(
		noOp.review.plan.changes.length === 0 &&
			noOp.review.plan.starts.length === 0 &&
			noOp.review.plan.stops.length === 0 &&
			canonicalCounter(initial.revision) &&
			canonicalCounter(noOp.receipt.durable.revision) &&
			BigInt(noOp.receipt.durable.revision) === BigInt(initial.revision) + 1n,
		'semantic no-op uses one actual stamped native write',
	);
	enablementProof(saved.review.plan.requiresConsent === true, 'cascade consent');
	const cascade = stages['required-provider-cascade'];
	enablementAction(cascade.action, 'saved');
	enablementProof(
		cascade.action.receipt.action === saved.receipt.action &&
			cascade.action.review.plan.stops.length === 4,
		'retained cascade action',
	);
	const stopped = enablementOwners(cascade.owners);
	enablementProof(
		stopped
			.filter((row) => ['provider', 'required'].includes(row.componentId))
			.every((row) => row.status !== 'active'),
		'required consumer cascade',
	);
	const optional = stages['optional-provider-return'];
	enablementAction(optional.action, 'saved');
	enablementProof(
		sameJson(
			enablementIds(optional.before, 'optional'),
			enablementIds(optional.disabled, 'optional'),
		) &&
			sameJson(
				enablementIds(optional.before, 'optional'),
				enablementIds(optional.returned, 'optional'),
			),
		'optional activation preservation',
	);
	const returned = optional.returned.flatMap((owner) => owner.optional);
	enablementProof(
		returned.length === 3 && returned.every((row) => typeof row.value === 'string'),
		'real optional-provider return',
	);
	const inheritance = stages['default-override-inheritance'];
	enablementAction(inheritance.overrideAction, 'saved');
	enablementAction(inheritance.inheritAction, 'saved');
	const overridden = enablementOwners(inheritance.overridden).filter(
		(row) => row.componentId === 'editor',
	);
	enablementProof(
		overridden
			.filter((row) => row.projectId === 'project-1')
			.every((row) => row.status === 'inactive') &&
			overridden
				.filter((row) => row.projectId === 'project-2')
				.every((row) => row.status === 'active'),
		'project override scope',
	);
	const preservation = stages['content-undo-placement-preserved'];
	enablementOwners(preservation.before);
	enablementOwners(preservation.after);
	enablementProof(
		sameJson(
			preservation.before.map((owner) => owner.documents),
			preservation.after.map((owner) => owner.documents),
		) &&
			sameJson(
				preservation.before.map((owner) => owner.placements),
				preservation.after.map((owner) => owner.placements),
			),
		'document/selection/placement preservation',
	);
	enablementProof(
		preservation.before.every(
			(owner) =>
				owner.toolbarLayout?.ids?.length > 0 &&
				owner.toolbarLayout.sizes.every((row) => row.horizontal === 1 && row.vertical === 2),
		) &&
			sameJson(
				preservation.before.map((owner) => owner.toolbarLayout),
				preservation.disabled.map((owner) => owner.toolbarLayout),
			) &&
			sameJson(
				preservation.before.map((owner) => owner.toolbarLayout),
				preservation.after.map((owner) => owner.toolbarLayout),
			),
		'real retained bar order, geometry and disabled costs',
	);
	enablementProof(
		preservation.before.every((owner) => owner.placements.length > 0 && owner.documents.length > 0),
		'real documents and contribution placements',
	);
	enablementProof(
		Array.isArray(preservation.undo) &&
			preservation.undo.length === 2 &&
			preservation.undo.flat().length === 3 &&
			preservation.undo
				.flat()
				.every(
					(row) =>
						row.undone === true &&
						row.redone === true &&
						sameJson(row.before, row.after) &&
						!sameJson(row.before, row.withoutMark),
				),
		'real ProseMirror undo/redo',
	);
	const retry = stages['exact-instance-retry'];
	enablementAction(retry.failedAction, 'saved');
	enablementAction(retry.recheck, 'not-needed');
	enablementAction(retry.retry, 'not-needed');
	const failed = enablementOwners(retry.stillFailed).find(
		(row) => row.windowId === 'workspace-a' && row.componentId === 'provider',
	);
	enablementProof(
		failed?.status === 'failed' && failed.history.setup === 'failed',
		'no automatic setup-exception retry',
	);
	const afterRetry = enablementOwners(retry.retried).find(
		(row) => row.windowId === 'workspace-a' && row.componentId === 'provider',
	);
	enablementProof(
		afterRetry?.status === 'active' &&
			retry.retry.review.plan.request.kind === 'retry' &&
			retry.retry.review.plan.request.instance.windowId === 'workspace-a',
		'exact Retry target',
	);
	const failedOwner = retry.failed.find((owner) => owner.document === 'workspace-a');
	const beforeRetryOwner = retry.stillFailed.find((owner) => owner.document === 'workspace-a');
	const afterRetryOwner = retry.retried.find((owner) => owner.document === 'workspace-a');
	const failedAttempts = failedOwner?.attempts?.['provider:application'];
	const afterAttempts = afterRetryOwner?.attempts?.['provider:application'];
	enablementProof(
		Number.isSafeInteger(failedAttempts) &&
			failedAttempts === beforeRetryOwner?.attempts?.['provider:application'] &&
			afterAttempts === failedAttempts + 1,
		'one exact Retry callback and no automatic setup-exception retry',
	);
	const healthyBefore = enablementOwners(retry.failed).find(
		(row) => row.windowId === 'workspace-b' && row.componentId === 'provider',
	);
	const healthyAfter = enablementOwners(retry.retried).find(
		(row) => row.windowId === 'workspace-b' && row.componentId === 'provider',
	);
	enablementProof(
		healthyBefore?.status === 'active' && healthyBefore.activationId === healthyAfter?.activationId,
		'healthy provider sibling not retried',
	);
	const healthy = stages['healthy-activations-unchanged'];
	enablementProof(
		sameJson(enablementIds(healthy.before, 'optional'), enablementIds(healthy.after, 'optional')),
		'unrelated healthy activations',
	);
	const policy = stages['retry-policy'];
	for (const action of [policy.manual, policy.automatic, policy.manualAgain]) {
		enablementAction(action, 'saved');
	}
	enablementProof(
		policy.manual.review.policy === 'manual' &&
			policy.automatic.review.policy === 'automatic' &&
			policy.manualAgain.review.policy === 'manual',
		'policy sequence',
	);
	for (const action of [policy.manualRecheck, policy.providerRetry, policy.consumerRetry]) {
		enablementAction(action, 'not-needed');
		enablementProof(
			action.receipt.durable.revision === policy.manual.receipt.durable.revision &&
				action.review.plan.changes.length === 0,
			'Retry/recheck does not write choices',
		);
	}
	const manualRows = enablementOwners(policy.manualBlocked);
	const providerRows = enablementOwners(policy.providerReturned);
	const oneRows = enablementOwners(policy.oneReturned);
	const autoRows = enablementOwners(policy.automaticallyReturned);
	enablementProof(
		policy.prerequisiteLost?.observation?.planningCurrent === false &&
			manualRows
				.filter(
					(row) =>
						row.windowId === 'workspace-a' && ['provider', 'required'].includes(row.componentId),
				)
				.every((row) => row.status !== 'active' && row.history.blocked === true),
		'Manual preserves genuine safety-stop blockage',
	);
	enablementProof(
		providerRows
			.filter((row) => row.windowId === 'workspace-a' && row.componentId === 'required')
			.every((row) => row.status !== 'active') &&
			oneRows.filter(
				(row) =>
					row.windowId === 'workspace-a' &&
					row.componentId === 'required' &&
					row.status === 'active',
			).length === 1 &&
			autoRows
				.filter((row) => row.componentId === 'required' && row.projectId !== 'project-2')
				.every((row) => row.status === 'active'),
		'Manual exact Retry and distinct Automatic return',
	);
	const reopened = stages['controlled-reopen-persistence'];
	enablementProof(
		reopened.freshRegistryDrained === true &&
			canonicalCounter(reopened.before?.revision) &&
			reopened.reopened?.source?.revision === reopened.before.revision &&
			reopened.reopened.retryPolicy === reopened.before.retryPolicy &&
			sameJson(reopened.before.applications, reopened.reopened.applications) &&
			sameJson(reopened.before.overrides, reopened.reopened.overrides),
		'closed/reopened durable facts',
	);
	const cleanup = stages['awaited-broker-settings-registry-cleanup'];
	enablementProof(
		cleanup.brokerDrained === true &&
			cleanup.settingsDrained === true &&
			cleanup.attachmentSchedulerJoined === true &&
			cleanup.registryClosed === true,
		'awaited ordered native cleanup',
	);
}

const root = fileURLToPath(new URL('.', import.meta.url));
const defaultTarget = path.join(root, 'src-tauri/target');
let launcherSnapshot;
const execFileAsync = promisify(execFile);

async function snapshotLauncher(artifacts) {
	return copyLauncher(platformPlan('win32', defaultTarget).launcher, artifacts);
}

async function getLauncher() {
	launcherSnapshot ??= (async () => {
		// Standalone execute() callers (including tests) also use a private copy.
		const artifacts = path.join(root, 'reports', randomBytes(16).toString('hex'), 'artifacts');
		await mkdir(artifacts, { recursive: true });
		return snapshotLauncher(artifacts);
	})();
	return launcherSnapshot;
}

async function awaitGroupCleanup(group) {
	const deadline = performance.now() + 5000;
	let ps;
	while (performance.now() < deadline) {
		try {
			process.kill(-group, 0);
		} catch (error) {
			if (error.code === 'ESRCH') {
				return;
			}
			// Reparented zombies can make kill(0) return EPERM on macOS.
			// Inspect their states below; an unkillable live member still fails.
			if (error.code !== 'EPERM') {
				throw error;
			}
		}
		ps ??= await findTool('ps');
		const { stdout } = await execFileAsync(ps, ['-A', '-o', 'pid=,pgid=,stat='], {
			timeout: 1000,
			maxBuffer: 4 * 1024 * 1024,
			shell: false,
		});
		const lines = stdout.trim().split(/\r?\n/);
		const processes = lines.map((line) => line.trim().split(/\s+/));
		const members = processes.filter((fields) => Number(fields[1]) === group);
		// Linux init may retain orphan zombies. They cannot run or retain open files.
		if (members.every((fields) => /^[ZX]/.test(fields[2]))) {
			return;
		}
		await new Promise((resolve) => setTimeout(resolve, 25));
	}
	throw new Error('Process group cleanup deadline exceeded');
}
const resultMarker = 'APPLICATION_INTEGRATION_RESULT ';
const ownerMarker = '.application-integration-owner.json';
export const requiredStages = Object.freeze([
	'strict-schema3-owned-startup',
	'native-inert-resource-requester-policy',
	'second-process-ownership-refusal',
	'two-native-initial-acknowledgments',
	'packaged-workspace-management-invokes-denied',
	'native-admitted-save-confirmed',
	'native-identical-duplicate-not-replayed',
	'native-duplicate-payload-mismatch-denied',
	'real-stale-revision-conflict',
	'real-noop-preserves-revision',
	'two-native-saved-revision-acknowledgments',
	'controlled-cancellation-retention-observations',
	'native-frozen-workspace-lease-expires',
	'frozen-synchronous-gate-observation',
	'explicit-reattach-fresh-native-identity',
	'probe-raw-invoke-observations',
	'packaged-popup-native-denial',
	'packaged-navigation-revokes-before-denial',
	'packaged-reload-revokes-document-session',
	'packaged-reload-acknowledged-attachment-baseline',
	'packaged-explicit-detach-before-reattach',
	'packaged-label-reuse-new-lifetime',
	'packaged-delayed-old-document-ack-denied',
	'campaign-not-interrupted',
	'attachment-scheduler-joined',
	'settings-and-attachments-awaited',
	'registry-shutdown-awaited',
	'inert-resources-released',
	'real-sqlite-clean-reopen-persistence',
	'reopened-registry-shutdown-awaited',
	'native-watchdog-not-expired',
	'packaged-primary-manager-saved-settings-visible',
	'packaged-replacement-old-windows-destroyed',
	'packaged-replacement-router-swapped',
	'packaged-replacement-new-document-lifetimes',
	'packaged-replacement-captured-old-host-closed',
	'packaged-replacement-workspace-initial-acks',
	'packaged-replacement-real-frontend-hosts-ready',
	'packaged-replacement-delayed-old-requests-denied',
	'packaged-replacement-manager-zero-settings-visible',
	'replacement-attachment-scheduler-joined',
	'packaged-cross-service-explicit-reattachment',
]);

export function parseReport(output, runId, policy) {
	const outputLines = output.split(/\r?\n/);
	const lines = outputLines.filter((line) => line.startsWith(resultMarker));
	if (lines.length !== 1 || Buffer.byteLength(lines[0]) > 128 * 1024) {
		throw new Error('Expected one bounded native completion report');
	}
	const report = JSON.parse(lines[0].slice(resultMarker.length));
	if (
		report.version !== 1 ||
		report.runId !== runId ||
		report.ok !== true ||
		report.cleanupComplete !== true ||
		report.fixture?.resourcePolicy !== policy ||
		report.fixture?.publicationAttempted !== false ||
		report.fixture?.preseededSchema !== 3 ||
		!Array.isArray(report.nativeStages) ||
		report.nativeStages.length > 128 ||
		!report.nativeStages.every((stage) => typeof stage.name === 'string' && stage.ok === true)
	) {
		throw new Error('Native campaign failed or completion evidence is incomplete');
	}
	const stageNames = report.nativeStages.map((stage) => stage.name);
	const stages = new Set(stageNames);
	for (const name of requiredStages) {
		if (!stages.has(name)) {
			throw new Error(`Required native stage missing: ${name}`);
		}
	}
	const resourceStage =
		policy === 'strict-baseline'
			? 'packaged-strict-csp-blocks-resource-connectivity'
			: 'packaged-actual-requester-inert-resource-access';
	if (!stages.has(resourceStage)) {
		throw new Error('Missing policy-specific packaged resource check');
	}
	for (const key of ['nativeSourceSha256', 'frontendDistSha256']) {
		if (!/^[a-f0-9]{64}$/.test(report.fixture[key] ?? '')) {
			throw new Error('Missing source/build attribution');
		}
	}
	const replacement = report.fixture.replacement;
	if (
		replacement?.ok !== true ||
		replacement.frontendReattached !== true ||
		replacement.cleanupComplete !== true ||
		replacement.current?.revision !== '0' ||
		replacement.previous?.epoch === replacement.current?.epoch
	) {
		throw new Error('Missing fresh-service packaged replacement evidence');
	}
	if (policy === 'requester-denial') {
		const statuses = report.fixture.resourceRequestStatuses;
		if (
			statuses?.['workspace-a'] !== 200 ||
			statuses?.['workspace-b'] !== 200 ||
			statuses?.manager !== 403 ||
			statuses?.probe !== 403
		) {
			throw new Error('Missing positive-control and denied-resource observations');
		}
	}
	return report;
}

export const requiredShutdownStages = Object.freeze([
	'shutdown-window-connected',
	'shutdown-default-keep-waiting',
	'shutdown-peer-authority-denied',
	'shutdown-confirmation-cancelled',
	'shutdown-no-automatic-force',
	'shutdown-close-prevented',
	'shutdown-settings-authority-denied',
	'shutdown-exact-force-warning',
	'shutdown-reload-new-lifetime',
	'shutdown-reload-channel-connected',
	'shutdown-reload-default-keep-waiting',
	'shutdown-reload-stale-confirmation-denied',
]);
const shutdownScenarios = Object.freeze(['slow', 'failure', 'active-save', 'force']);

export function parseShutdownReport(output, runId, scenario) {
	const outputLines = output.split(/\r?\n/);
	const lines = outputLines.filter((line) => line.startsWith(resultMarker));
	if (lines.length !== 1 || Buffer.byteLength(lines[0]) > 128 * 1024) {
		throw new Error('Expected one bounded native shutdown report');
	}
	const report = JSON.parse(lines[0].slice(resultMarker.length));
	const forced = scenario === 'force';
	if (
		!shutdownScenarios.includes(scenario) ||
		report?.version !== 1 ||
		report.runId !== runId ||
		report.shutdownScenario !== scenario ||
		report.ok !== !forced ||
		report.cleanupComplete !== !forced ||
		report.shutdown?.version !== 1 ||
		report.shutdown.phase !== (forced ? 'forced' : 'complete') ||
		report.shutdown.failure !==
			(scenario === 'failure' ? 'Simulated native finalization failure' : null) ||
		report.fixture?.publicationAttempted !== false ||
		!Array.isArray(report.nativeStages) ||
		report.nativeStages.length > 128 ||
		!report.nativeStages.every(
			(stage) => stage !== null && typeof stage.name === 'string' && stage.ok === true,
		)
	) {
		throw new Error('Native shutdown outcome failed or completion evidence is incomplete');
	}
	for (const key of ['nativeSourceSha256', 'frontendDistSha256']) {
		if (typeof report.fixture[key] !== 'string' || !/^[a-f0-9]{64}$/.test(report.fixture[key])) {
			throw new Error('Missing shutdown source/build attribution');
		}
	}
	const required = [
		...requiredShutdownStages,
		...(forced
			? ['shutdown-force-confirmed']
			: [
					'shutdown-cleanup-awaited',
					'shutdown-status-scheduler-awaited',
					'native-watchdog-not-expired',
				]),
		...(scenario === 'failure'
			? ['shutdown-failure-immediate', 'shutdown-original-failure-preserved']
			: []),
		...(scenario === 'active-save'
			? ['shutdown-active-save-admitted', 'shutdown-active-save-drained']
			: []),
	];
	const stageNames = report.nativeStages.map((stage) => stage.name);
	const stages = new Set(stageNames);
	for (const name of required) {
		if (!stages.has(name)) {
			throw new Error(`Required native shutdown stage missing: ${name}`);
		}
	}
	return report;
}

export const upgradeScenarios = Object.freeze([
	'upgrade',
	'current',
	'unknown',
	'occupied',
	'count-full',
	'bytes-full',
]);
const upgradeCommonStages = [
	'upgrade-common-records-preserved',
	'upgrade-schema-version',
	'upgrade-retained-evidence-preserved',
	'upgrade-backup-bounds',
	'upgrade-backup-evidence',
	'upgrade-awaited-cleanup',
];
const upgradeReadyStages = [
	'upgrade-selected-owned-startup',
	'upgrade-authoritative-settings',
	'upgrade-packaged-manager-workspaces-ready',
	'upgrade-clean-reopen-settings-preserved',
];
const upgradeRefusalStages = [
	'upgrade-expected-refusal',
	'upgrade-no-ready-service-on-refusal',
	'upgrade-ownership-retained-through-cleanup',
	'upgrade-ownership-retained-after-cleanup',
];
function upgradeReady(scenario) {
	return scenario === 'upgrade' || scenario === 'current';
}
function upgradeSourceSchema(scenario) {
	return scenario === 'current' ? 3 : scenario === 'unknown' ? 4 : 1;
}

export function parseUpgradeReport(output, runId, scenario) {
	const outputLines = output.split(/\r?\n/);
	const lines = outputLines.filter((line) => line.startsWith(resultMarker));
	if (lines.length !== 1 || Buffer.byteLength(lines[0]) > 128 * 1024) {
		throw new Error('Expected one bounded native upgrade report');
	}
	const report = JSON.parse(lines[0].slice(resultMarker.length));
	const ready = upgradeReady(scenario);
	if (
		!upgradeScenarios.includes(scenario) ||
		report?.version !== 1 ||
		report.runId !== runId ||
		report.upgradeScenario !== scenario ||
		report.ok !== ready ||
		report.startupOutcome !== (ready ? 'ready' : 'refused') ||
		report.cleanupComplete !== true ||
		report.fixture?.publicationAttempted !== false ||
		!Array.isArray(report.nativeStages) ||
		report.nativeStages.length > 128 ||
		!report.nativeStages.every(
			(stage) => stage !== null && typeof stage.name === 'string' && stage.ok === true,
		)
	) {
		throw new Error('Native upgrade outcome failed or completion evidence is incomplete');
	}
	for (const key of ['nativeSourceSha256', 'frontendDistSha256']) {
		if (typeof report.fixture[key] !== 'string' || !/^[a-f0-9]{64}$/.test(report.fixture[key])) {
			throw new Error('Missing upgrade source/build attribution');
		}
	}
	const stageNames = report.nativeStages.map((stage) => stage.name);
	const stages = new Set(stageNames);
	for (const name of [
		...upgradeCommonStages,
		...(ready ? upgradeReadyStages : upgradeRefusalStages),
	]) {
		if (!stages.has(name)) {
			throw new Error(`Required native upgrade stage missing: ${name}`);
		}
	}
	if (!ready && upgradeReadyStages.some((name) => stages.has(name))) {
		throw new Error('Refused upgrade contains ready-service evidence');
	}
	const proof = report.upgrade;
	const counts = {
		upgrade: 1,
		current: 2,
		unknown: 0,
		occupied: 1,
		'count-full': 2,
		'bytes-full': 1,
	};
	const retainedBytes = {
		current: 16 * 1024 * 1024,
		unknown: 0,
		occupied: Buffer.byteLength('retained obstruction; never overwrite'),
		'count-full': 7,
		'bytes-full': 8 * 1024 * 1024,
	};
	if (
		proof?.sourceSchemaBefore !== upgradeSourceSchema(scenario) ||
		proof.sourceSchemaAfter !== (ready ? 3 : upgradeSourceSchema(scenario)) ||
		proof.backupCount !== counts[scenario] ||
		!Number.isSafeInteger(proof.backupBytes) ||
		(scenario === 'upgrade'
			? proof.backupBytes <= 0 || proof.backupBytes > 8 * 1024 * 1024
			: proof.backupBytes !== retainedBytes[scenario]) ||
		proof.maxBackupCount !== 2 ||
		proof.maxDatabaseBytes !== 8 * 1024 * 1024 ||
		proof.maxEvidenceBytes !== 16 * 1024 * 1024 ||
		proof.auxiliaryReservationBytes !== 512 * 1024 ||
		proof.commonRecordsPreserved !== true ||
		proof.retainedEvidencePreserved !== true ||
		proof.backupValidated !== true
	) {
		throw new Error('Invalid upgrade schema, backup or preservation evidence');
	}
	const expectedRefusalKind = ready
		? null
		: scenario === 'unknown'
			? 'unsupported-schema'
			: scenario === 'occupied'
				? 'occupied-evidence'
				: 'evidence-capacity';
	const expectedRefusalReason = ready
		? null
		: scenario === 'unknown'
			? 'registry recovery required: unsupported registry schema version 4'
			: scenario === 'occupied'
				? 'registry limit exceeded: upgrade backup refused: unknown attempt output'
				: 'registry limit exceeded: upgrade backup refused: backup evidence reservation does not fit';
	if (proof.refusalKind !== expectedRefusalKind || proof.refusalReason !== expectedRefusalReason) {
		throw new Error('Invalid upgrade refusal kind or reason');
	}
	const expectedSettings = ready
		? {
				revision: scenario === 'current' ? '3' : '0',
				limits: {
					payload: { maxBytes: 8_388_608, maxDepth: 64, maxEntries: 100_000 },
					maxComponentBytes: 33_554_432,
					maxWindowBytes: 134_217_728,
					maxCallerPending: scenario === 'current' ? 9 : 32,
					maxProviderPending: 64,
					maxWindowPending: 256,
				},
			}
		: null;
	if (!sameJson(proof.settings, expectedSettings)) {
		throw new Error('Invalid upgrade authoritative settings evidence');
	}
	return report;
}

function sameJson(left, right) {
	if (left === right) {
		return true;
	}
	if (!left || !right || typeof left !== 'object' || typeof right !== 'object') {
		return false;
	}
	const keys = Object.keys(left);
	return (
		keys.length === Object.keys(right).length &&
		keys.every((key) => Object.hasOwn(right, key) && sameJson(left[key], right[key]))
	);
}

export async function executeUpgradeCampaign({
	executable,
	seedExecutable,
	parent,
	runId,
	scenario,
	runDirectory,
	env,
	executeChild = execute,
}) {
	if (!upgradeScenarios.includes(scenario)) {
		throw new Error('Unknown upgrade scenario');
	}
	const args = [
		'--parent',
		nativeParentPath(parent),
		'--run-id',
		runId,
		'--upgrade-scenario',
		scenario,
	];
	const seedOutput = await executeChild(seedExecutable, args, {
		cwd: root,
		env,
		log: path.join(runDirectory, 'seed.log'),
	});
	const seedLines = seedOutput.split(/\r?\n/);
	const lines = seedLines.filter((line) => line.startsWith('APPLICATION_INTEGRATION_SEED '));
	if (lines.length !== 1 || Buffer.byteLength(lines[0]) > 128 * 1024) {
		throw new Error('Expected one bounded upgrade seed completion');
	}
	const seed = JSON.parse(lines[0].slice('APPLICATION_INTEGRATION_SEED '.length));
	if (
		seed?.version !== 1 ||
		seed.runId !== runId ||
		seed.upgradeScenario !== scenario ||
		seed.schema !== upgradeSourceSchema(scenario) ||
		seed.closed !== true ||
		seed.preseeded !== true ||
		seed.publicationAttempted !== false
	) {
		throw new Error('Invalid upgrade seed evidence');
	}
	const ready = upgradeReady(scenario);
	const output = await executeChild(executable, args, {
		cwd: root,
		env,
		timeout: 120_000,
		log: path.join(runDirectory, 'packaged.log'),
		expectedCode: ready ? 0 : 1,
	});
	const report = parseUpgradeReport(output, runId, scenario);
	const filename = path.join(parent, 'native-result.json');
	const metadata = await lstat(filename);
	if (!metadata.isFile() || metadata.isSymbolicLink() || metadata.size > 128 * 1024) {
		throw new Error('Invalid retained upgrade report file');
	}
	const nativeText = await readFile(filename, 'utf8');
	const outputLines = output.split(/\r?\n/);
	const resultLine = outputLines.find((line) => line.startsWith(resultMarker));
	const stdoutText = resultLine.slice(resultMarker.length);
	if (nativeText !== stdoutText) {
		throw new Error('Native retained report differs from stdout report');
	}
	await writeFile(path.join(runDirectory, 'native-result.json'), nativeText, { flag: 'wx' });
	if (ready) {
		await verifyOwnership(parent, runId);
		await rm(parent, { recursive: true });
	}
	return { report, expectedRefusal: !ready, scratchRetained: !ready };
}

export async function execute(
	command,
	args,
	{ cwd, env, timeout = 120_000, budget = 256 * 1024, log, expectedCode = 0, stdoutOnly = false },
) {
	const windows = platform() === 'win32';
	if (windows && stdoutOnly) {
		throw new Error(
			'stdoutOnly capture is POSIX-only; the Windows launcher combines child streams',
		);
	}
	let executable = command;
	let childArgs = args;
	if (windows) {
		executable = (await getLauncher()).executable;
		const resolved = await findTool(command, { env, cwd });
		childArgs = [
			'--timeout-ms',
			String(timeout),
			'--budget-bytes',
			String(budget),
			'--',
			resolved,
			...args,
		];
	}
	const output = await new Promise((resolve, reject) => {
		const child = spawn(executable, childArgs, {
			cwd,
			env,
			shell: false,
			detached: !windows,
			stdio: ['ignore', 'pipe', 'pipe'],
		});
		const chunks = [];
		const stdoutChunks = [];
		let bytes = 0;
		let failure;
		const diagnostics = [];
		let groupStopped = false;
		let cleanup = Promise.resolve();
		let closeTimer;
		function terminate() {
			if (child.pid && !groupStopped) {
				groupStopped = true;
				try {
					if (windows) {
						// Closing the launcher's non-inherited job handle kills every descendant.
						child.kill('SIGKILL');
					} else {
						process.kill(-child.pid, 'SIGKILL');
					}
				} catch (error) {
					if (error.code !== 'ESRCH') {
						failure = `${failure ?? 'Process cleanup failed'}; termination failed: ${error.message}`;
					}
				}
			}
		}
		function stop(reason) {
			failure ??= reason;
			terminate();
		}
		// The launcher owns the Windows deadline and five-second cleanup grace.
		// This later watchdog only handles a wedged supervisor, not normal cleanup.
		const timer = setTimeout(
			() => stop('Child deadline exceeded'),
			timeout + (windows ? 10_000 : 0),
		);
		function collect(chunk, isStdout) {
			if (bytes + chunk.length > budget) {
				stop('Child output budget exceeded');
				return;
			}
			bytes += chunk.length;
			chunks.push(chunk);
			if (stdoutOnly && isStdout) {
				stdoutChunks.push(chunk);
			}
			process.stdout.write(chunk);
		}
		child.stdout.on('data', (chunk) => collect(chunk, true));
		child.stderr.on('data', (chunk) => {
			if (windows) {
				const diagnosticBytes = diagnostics.reduce((total, value) => total + value.length, 0);
				if (diagnosticBytes + chunk.length > 4096) {
					stop('Launcher diagnostic budget exceeded');
					return;
				}
				diagnostics.push(chunk);
				process.stdout.write(chunk);
			} else {
				collect(chunk, false);
			}
		});
		child.once('error', (error) => {
			clearTimeout(timer);
			reject(error);
		});
		child.once('exit', () => {
			clearTimeout(timer);
			if (!windows) {
				// Signal immediately while the isolated group identity is still known.
				// Never signal this numeric group again after observing its disappearance.
				terminate();
				cleanup = awaitGroupCleanup(child.pid).catch((error) => {
					failure = `${failure ?? 'Process cleanup failed'}; ${error.message}`;
				});
			}
			closeTimer = setTimeout(() => {
				failure ??= 'Child output closure deadline exceeded';
				child.stdout.destroy();
				child.stderr.destroy();
			}, 6500);
		});
		child.once('close', async (code, signal) => {
			clearTimeout(timer);
			clearTimeout(closeTimer);
			await cleanup;
			const diagnostic = Buffer.concat(diagnostics).toString('utf8');
			if (windows && (code === 125 || diagnostic.length > 0)) {
				failure ??= `Windows launcher failed: ${diagnostic || 'missing WRITERS_IDE_PROCESS_LAUNCHER diagnostic'}`;
			}
			resolve({
				code,
				signal,
				failure,
				output: Buffer.concat([...chunks, ...diagnostics]).toString('utf8'),
				stdout: stdoutOnly ? Buffer.concat(stdoutChunks).toString('utf8') : undefined,
			});
		});
	});
	if (log) {
		await writeFile(log, output.output, { flag: 'wx' });
	}
	if (output.failure || output.code !== expectedCode || output.signal !== null) {
		throw new Error(output.failure ?? `Child failed: code=${output.code}, signal=${output.signal}`);
	}
	return stdoutOnly ? output.stdout : output.output;
}

export async function verifyOwnership(parent, runId) {
	if (!/^[a-f0-9]{32}$/.test(runId)) {
		throw new Error('Invalid cleanup run ID');
	}
	const metadata = await lstat(parent);
	if (!metadata.isDirectory() || metadata.isSymbolicLink() || (await realpath(parent)) !== parent) {
		throw new Error('Cleanup parent is not a canonical owned directory');
	}
	const marker = path.join(parent, ownerMarker);
	const stat = await lstat(marker);
	if (!stat.isFile() || stat.isSymbolicLink() || stat.size > 256) {
		throw new Error('Invalid cleanup ownership marker');
	}
	const value = JSON.parse(await readFile(marker, 'utf8'));
	if (
		Object.keys(value).sort().join(',') !== 'runId,schema' ||
		value.schema !== 1 ||
		value.runId !== runId
	) {
		throw new Error('Cleanup ownership marker mismatch');
	}
}

async function main() {
	const enablementScenario = enablementSelector(process.argv.slice(2));
	const target = defaultTarget;
	const invocation = randomBytes(16).toString('hex');
	const reports = path.join(root, 'reports', invocation);
	await mkdir(reports, { recursive: true });
	const env = { ...process.env, CARGO_TARGET_DIR: target, CARGO_NET_OFFLINE: 'true' };
	const result = {
		schema: 'writers-ide.application-integration-run/1',
		ok: false,
		status: 'failed',
		invocation,
		platform: platform(),
		release: release(),
		arch: arch(),
		runs: [],
	};
	try {
		if (Number(process.versions.node.split('.')[0]) !== 26) {
			throw new EnvironmentUnavailable('The packaged fixture runner requires Node 26');
		}
		const artifacts = path.join(reports, 'artifacts');
		await mkdir(artifacts);
		const plan = platformPlan(platform(), target, artifacts);
		result.artifactKind = plan.artifactKind;
		if (plan.launcher) {
			await requireFile(
				plan.launcher,
				'Prebuilt process_launcher.exe; run cargo build --locked --bin process_launcher in the fixture src-tauri directory',
			);
			launcherSnapshot = snapshotLauncher(artifacts);
			const snapshot = await launcherSnapshot;
			result.launcher = snapshot.executable;
			result.launcherSha256 = snapshot.sha256;
		}
		const pnpm = await pnpmInvocation({ env });
		const cargo = await findTool('cargo', { env });
		let dpkg;
		if (platform() === 'linux') {
			dpkg = await findTool('dpkg-deb', { env });
			result.display = env.DISPLAY ?? null;
			await execute(cargo, ['build', '--locked', '--bin', 'environment_probe'], {
				cwd: path.join(root, 'src-tauri'),
				env,
				timeout: 120_000,
				budget: 1024 * 1024,
				log: path.join(reports, 'environment-build.log'),
			});
			result.environment = parseEnvironmentProbe(
				await execute(path.join(target, 'debug/environment_probe'), [], {
					cwd: root,
					env,
					timeout: 30_000,
					log: path.join(reports, 'environment.log'),
					stdoutOnly: true,
				}),
				'linux',
			);
			requireAvailableEnvironment(result.environment);
		}
		if (platform() === 'win32') {
			const powershell = await findTool('powershell', { env });
			result.environment = parseEnvironmentProbe(
				(
					await execute(
						powershell,
						['-NoLogo', '-NoProfile', '-NonInteractive', '-Command', windowsEnvironmentProbe],
						{ cwd: root, env, timeout: 30_000, log: path.join(reports, 'environment.log') },
					)
				).trim(),
				'win32',
			);
			requireAvailableEnvironment(result.environment);
		}
		result.toolchain = {
			node: process.version,
			nodeExecutable: process.execPath,
			pnpmCli: pnpm.cli,
			pnpmCliSha256: createHash('sha256')
				.update(await readFile(pnpm.cli))
				.digest('hex'),
			pnpm: (await execute(pnpm.command, [...pnpm.prefix, '--version'], { cwd: root, env })).trim(),
			cargo: (await execute(cargo, ['--version'], { cwd: root, env })).trim(),
			rustc: (
				await execute(await findTool('rustc', { env }), ['--version', '--verbose'], {
					cwd: root,
					env,
				})
			).trim(),
		};
		await execute(pnpm.command, [...pnpm.prefix, ...plan.buildArgs], {
			cwd: root,
			env,
			timeout: 600_000,
			budget: 4 * 1024 * 1024,
			log: path.join(reports, 'build.log'),
		});
		await execute(cargo, ['build', '--locked', '--bin', 'seed'], {
			cwd: path.join(root, 'src-tauri'),
			env,
			timeout: 120_000,
			budget: 1024 * 1024,
			log: path.join(reports, 'seed-build.log'),
		});
		if (dpkg) {
			const deb = await selectDeb(plan.bundleDirectory);
			result.artifact = deb;
			result.artifactSha256 = createHash('sha256')
				.update(await readFile(deb))
				.digest('hex');
			await execute(dpkg, ['--extract', deb, plan.appDir], {
				cwd: root,
				env,
				timeout: 120_000,
				log: path.join(reports, 'extract.log'),
			});
		}
		const executable = await requireFile(plan.executable, 'Built fixture executable');
		result.executable = executable;
		const seedExecutable = await requireFile(plan.seed, 'Built seed executable');
		result.executableSha256 = createHash('sha256')
			.update(await readFile(executable))
			.digest('hex');
		result.seedSha256 = createHash('sha256')
			.update(await readFile(seedExecutable))
			.digest('hex');
		const campaigns = enablementScenario
			? [{ name: `enablement-${enablementScenario}`, enablement: enablementScenario }]
			: [
					...['strict-baseline', 'requester-denial'].map((policy) => ({ name: policy, policy })),
					...shutdownScenarios.map((scenario) => ({ name: `shutdown-${scenario}`, scenario })),
					...upgradeScenarios.map((upgradeScenario) => ({
						name: `upgrade-${upgradeScenario}`,
						upgradeScenario,
					})),
				];
		for (const { name, policy, scenario, upgradeScenario, enablement } of campaigns) {
			const runId = randomBytes(16).toString('hex');
			const runDirectory = path.join(reports, name);
			await mkdir(path.join(runDirectory, 'scratch'), { recursive: true });
			const parent = await realpath(path.join(runDirectory, 'scratch'));
			await writeFile(path.join(parent, ownerMarker), JSON.stringify({ schema: 1, runId }), {
				flag: 'wx',
			});
			const run = {
				runId,
				...(enablement
					? { campaign: 'enablement', scenario: enablement }
					: upgradeScenario
						? { upgradeScenario, expectedRefusal: !upgradeReady(upgradeScenario) }
						: scenario
							? { scenario, expectedForcedExit: scenario === 'force' }
							: { policy }),
				ok: false,
				scratchRetained: true,
			};
			result.runs.push(run);
			try {
				if (upgradeScenario) {
					Object.assign(
						run,
						await executeUpgradeCampaign({
							executable,
							seedExecutable,
							parent,
							runId,
							scenario: upgradeScenario,
							runDirectory,
							env,
						}),
					);
					run.ok = true;
					continue;
				}
				const args = [
					'--parent',
					nativeParentPath(parent),
					'--run-id',
					runId,
					...(enablement ? [`--enablement=${enablement}`] : []),
				];
				const seedOutput = await execute(seedExecutable, args, {
					cwd: root,
					env,
					log: path.join(runDirectory, 'seed.log'),
				});
				const seedLines = seedOutput.trim().split(/\r?\n/);
				const seedLine = seedLines.filter((line) =>
					line.startsWith('APPLICATION_INTEGRATION_SEED '),
				);
				if (seedLine.length !== 1) {
					throw new Error('Missing seed completion');
				}
				const seed = JSON.parse(seedLine[0].slice('APPLICATION_INTEGRATION_SEED '.length));
				if (
					seed.runId !== runId ||
					seed.schema !== 3 ||
					seed.closed !== true ||
					seed.preseeded !== true ||
					seed.publicationAttempted !== false ||
					(enablement && (seed.campaign !== 'enablement' || seed.scenario !== enablement))
				) {
					throw new Error('Invalid preseeded-input evidence');
				}
				const output = await execute(
					executable,
					scenario
						? [...args, '--shutdown-scenario', scenario]
						: policy === 'requester-denial'
							? [...args, '--resource-denial-policy']
							: args,
					{
						cwd: root,
						env,
						timeout: 120_000,
						...(enablement ? { budget: 2 * 1024 * 1024 } : {}),
						log: path.join(runDirectory, 'packaged.log'),
						expectedCode: scenario === 'force' ? 2 : 0,
					},
				);
				run.report = enablement
					? parseEnablementReport(output, runId, enablement)
					: scenario
						? parseShutdownReport(output, runId, scenario)
						: parseReport(output, runId, policy);
				const nativePath = path.join(parent, 'native-result.json');
				if (enablement) {
					const metadata = await lstat(nativePath);
					if (!metadata.isFile() || metadata.isSymbolicLink() || metadata.size > 1024 * 1024) {
						throw new Error('Invalid or oversized native enablement report file');
					}
				}
				const nativeEvidence = JSON.parse(await readFile(nativePath, 'utf8'));
				if (JSON.stringify(nativeEvidence) !== JSON.stringify(run.report)) {
					throw new Error('Native retained report differs from stdout report');
				}
				await writeFile(
					path.join(runDirectory, 'native-result.json'),
					JSON.stringify(nativeEvidence, null, 2) + '\n',
					{ flag: 'wx' },
				);
				if (scenario !== 'force') {
					await verifyOwnership(parent, runId);
					await rm(parent, { recursive: true });
					run.scratchRetained = false;
				}
				run.ok = true;
			} catch (error) {
				run.error = error.message;
				console.error(`Campaign ${name} failed: ${run.error}`);
			}
		}
		result.ok = result.runs.length === campaigns.length && result.runs.every((run) => run.ok);
		result.status = result.ok ? 'passed' : 'failed';
	} catch (error) {
		result.status = error instanceof EnvironmentUnavailable ? 'unavailable' : 'failed';
		result.error = error.message;
		console.error(`Packaged fixture ${result.status}: ${result.error}`);
	} finally {
		await writeFile(path.join(reports, 'result.json'), JSON.stringify(result, null, 2) + '\n', {
			flag: 'wx',
		});
		console.log(`Packaged fixture ${result.status}: ${path.join(reports, 'result.json')}`);
		process.exitCode = result.ok ? 0 : 1;
	}
}
if (process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
	main().catch((error) => {
		console.error(error.message);
		process.exitCode = 1;
	});
}
