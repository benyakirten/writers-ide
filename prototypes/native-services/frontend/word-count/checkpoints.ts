import { check, wait, type Mode } from '../capture/wire';

const passes = [
	['live', 200, 100],
	['recorded', 200, 100],
	['live', 201, 1],
	['recorded', 201, 1],
	['live', 200, 1],
	['recorded', 200, 1],
	['live', 201, 1],
	['recorded', 201, 1],
] as const;

const checkpoints = { initial: 2, edited: 3, recorded: 4, undone: 6, redone: 8 };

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
