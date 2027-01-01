import { EventEmitter } from 'node:events';
import { PassThrough } from 'node:stream';

export function fixture(trial) {
	const active = trial === 'active';
	const cancelling = trial === 'cancel';
	const carets = cancelling ? [16] : [16, 22];
	const gestures = carets.map((caret) => ({
		acceptUs: 0,
		secondFrameUs: 20,
		sendUs: 1,
		applyUs: 10,
		focused: true,
		visible: true,
		caret,
	}));
	const modes = ['live', 'recorded', 'recorded', 'live', 'live', 'recorded'];
	const passes = modes.slice(0, active ? 6 : cancelling ? 2 : 0).map((mode, index) => ({
		pass: index + 1,
		mode,
		gitReads: cancelling && index === 1 ? 2 : [100, 100, 1, 1, 0, 1][index],
		uploads: mode === 'live' ? 1 : 0,
		outcome: index === 1 ? (cancelling ? 'abandoned' : 'stale') : 'shown',
		trigger: index < 2 ? 'initial' : index === 4 ? 'edit' : 'confirmation',
	}));
	const frames = passes.map(({ pass }) => ({ pass, maxGapUs: null }));
	const samples = passes.map(({ pass, mode, gitReads, outcome }) => ({
		pass,
		mode,
		reads: gitReads || 1,
		disposeUs: 1,
		receiptUs: outcome === 'abandoned' ? null : 2,
	}));
	return {
		v: 1,
		trial,
		roles: {
			editor: {
				gestures,
				frames,
				focusChanges: 0,
				visibilityChanges: 0,
				staleOrder: active ? 'afterApply' : 'none',
			},
			consumer: {
				passes: samples,
				abortUs: cancelling ? 0 : null,
				rejectUs: cancelling ? 1 : null,
			},
			probe: {},
		},
		writes: carets.map(() => ({ workerUs: 2, settleUs: 3 })),
		passes,
		waits:
			trial === 'idle'
				? []
				: [
						{
							write: 1,
							pass: 2,
							ordinal: 3,
							waitUs: 0,
							end: cancelling ? 'cancelled' : 'admitted',
						},
					],
		traffic: ['editor', 'consumer', 'probe'].map((role) => ({
			role,
			route: 'fixture_session',
			kind: 'request',
			measurement: true,
			count: 1,
			bytes: 0,
		})),
		buffers: { peakStagedBytes: 0, peakRetainedBytes: 0, peakCopyBytes: 0 },
		cancel: cancelling
			? { releaseUs: 0, cleanupUs: 1, disposedToCleanUs: null, cleanBeforeDispose: true }
			: null,
		checks: {
			roles: true,
			writer: true,
			selection: true,
			counts: true,
			publication: true,
			drained: true,
			cleanup: true,
			overlap: trial !== 'idle',
		},
	};
}

export function fakeChild() {
	const child = new EventEmitter();
	child.pid = 123;
	child.stdout = new PassThrough();
	child.finish = (code) => {
		child.stdout.end();
		child.emit('exit', code);
		if (child.stdout.closed) {
			child.emit('close', code);
		} else {
			child.stdout.once('close', () => child.emit('close', code));
		}
	};
	return child;
}
