import { check, wait, type Mode } from '../capture/wire';

const passes = [
	['live', 200, 100],
	['recorded', 200, 100],
	['live', 201, 1],
	['live', 202, 1],
	['recorded', 201, 1],
	['recorded', 202, 1],
	['live', 201, 1],
	['recorded', 201, 1],
	['live', 202, 1],
	['recorded', 202, 1],
	['live', 202, 0],
	['recorded', 202, 0],
	['live', 202, 0],
	['recorded', 202, 0],
	['live', 202, 1],
	['recorded', 202, 1],
	['live', 202, 0],
	['recorded', 202, 0],
	['live', 202, 1],
	['recorded', 202, 1],
] as const;

const checkpoints = {
	initial: 2,
	edited: 3,
	firstRecord: 5,
	recorded: 6,
	undone: 8,
	redone: 10,
	renamed: 12,
	moved: 14,
	added: 16,
	undoAdd: 18,
	redoAdd: 20,
};

// Each WebView advances independently, only after its own acknowledged exchange.
export function countCheckpoints() {
	const receipts = passes.map(() => Promise.withResolvers<void>());
	let index = 0;
	function acknowledge(mode: Mode, total: number, reads?: number) {
		const expected = passes[index];
		check(!!expected && mode === expected[0] && total === expected[1]);
		check(reads === undefined || reads === expected[2]);
		receipts[index].resolve();
		index++;
	}
	function through(name: keyof typeof checkpoints, signal: AbortSignal) {
		const receipt = receipts[checkpoints[name] - 1];
		return wait(performance.now() + 75_000, () => receipt.promise, signal);
	}
	return { acknowledge, through };
}
