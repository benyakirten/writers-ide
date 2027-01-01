import { spawn } from 'node:child_process';
import { platform } from 'node:os';
import { validWorkload } from './packaged-word-count-campaign.mjs';
import { resultsDirectory, saveResult, supervise } from './packaged-word-count-process.mjs';
import {
	choice,
	exact,
	flag,
	integer,
	lineReader,
	mode,
	nullable,
	pass,
	reportReader,
	routes,
} from './packaged-word-count-report.mjs';

const prefix = Buffer.from('WIDE_DIAGNOSTIC_V1 ');
const ordinal = integer(100, 1);
const native = exact({
	phase: choice(
		'idle',
		'reserved',
		'offered',
		'pinned',
		'claimed',
		'paused',
		'reading',
		'disposed',
		'receipt',
		'failed',
	),
	pass: nullable(pass),
	mode: nullable(mode),
	ordinal: nullable(ordinal),
	writer: choice('absent', 'idle', 'loading', 'recording', 'closing', 'closed'),
	hintPending: flag,
	settled: integer(2),
	ownerIdle: flag,
	reported: exact({ editor: flag, consumer: flag, probe: flag }),
	lastStep: nullable(choice(...routes)),
	lastNotice: nullable(choice('start', 'cancel', 'drained', 'hint', 'result', 'capture')),
});

function progress(...phases) {
	const shape = exact({
		step: integer(64, 1),
		phase: choice(...phases),
		pass: nullable(pass),
		ordinal: nullable(ordinal),
	});
	return nullable((marker) => {
		if (!shape(marker)) {
			return false;
		}
		const needsPass = ['checkpoint', 'setup', 'read', 'dispose', 'receipt'].includes(marker.phase);
		return (
			(marker.pass !== null) === needsPass &&
			(marker.ordinal !== null) === (marker.phase === 'read')
		);
	});
}

const diagnostic = exact({
	v: choice(1),
	trial: choice('active'),
	failure: nullable(
		choice(
			'operationDeadline',
			'scenarioDeadline',
			'roleFailure',
			'rejectedReport',
			'transport',
			'retirement',
		),
	),
	native,
	roles: exact({
		editor: progress(
			'bind',
			'start',
			'frame',
			'accept',
			'apply',
			'checkpoint',
			'drained',
			'close',
			'report',
		),
		consumer: progress('bind', 'hint', 'setup', 'read', 'dispose', 'receipt', 'report'),
		probe: progress('denials', 'report'),
	}),
	drained: nullable(flag),
	cleaned: nullable(flag),
});

function validDiagnostic(value) {
	if (!diagnostic(value)) {
		return false;
	}
	const { phase, pass, mode, ordinal, writer, settled, ownerIdle, reported, hintPending } =
		value.native;
	if ((pass === null) !== (mode === null) || (phase === 'idle') !== (pass === null)) {
		return false;
	}
	if ((phase === 'paused' || phase === 'reading') !== (ordinal !== null)) {
		return false;
	}
	if (value.failure !== null) {
		return true;
	}
	return (
		phase === 'idle' &&
		writer === 'closed' &&
		settled === 2 &&
		ownerIdle &&
		!hintPending &&
		reported.editor &&
		reported.consumer &&
		reported.probe
	);
}

export function diagnosticReader() {
	return lineReader(prefix, 4096, validDiagnostic);
}

export async function runDiagnostic({ launch }) {
	const snapshot = diagnosticReader();
	const measurement = reportReader('active');
	const evidence = { v: 1, exitCode: null, timedOut: false, emptyParent: null, diagnostic: null };
	const reader = {
		push(chunk) {
			snapshot.push(chunk);
			measurement.push(chunk);
		},
		finish() {
			evidence.diagnostic = snapshot.finish();
			return measurement.finish();
		},
	};
	const report = await supervise('--diagnose-word-count-active', launch, reader, evidence);
	const line = evidence.diagnostic;
	// M5 establishes workload correctness, not timing or overlap for a campaign pair.
	const passed =
		evidence.exitCode === 0 &&
		!evidence.timedOut &&
		evidence.emptyParent === true &&
		line?.failure === null &&
		line.drained === true &&
		line.cleaned === true &&
		report != null &&
		validWorkload(report);
	return { evidence, passed };
}

export async function saveDiagnostic(directory, evidence) {
	await saveResult(directory, 'word-count-diagnostic.json', evidence);
}

if (import.meta.main) {
	try {
		if (platform() !== 'darwin' || process.argv.length !== 2) {
			throw new Error('Expected macOS and no arguments');
		}
		const directory = await resultsDirectory();
		const { evidence, passed } = await runDiagnostic({ launch: spawn });
		await saveDiagnostic(directory, evidence);
		if (!passed) {
			process.exitCode = 1;
		}
	} catch {
		console.error('Packaged diagnostic unavailable.');
		process.exitCode = 1;
	}
}
