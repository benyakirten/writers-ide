export const scenarios = ['unicode', 'many', 'near-limit'] as const;
export type Scenario = (typeof scenarios)[number];

export function chapter(number: number) {
	return { id: number.toString(16).padStart(32, '0'), title: `Chapter ${number}` };
}

export function count(scenario?: Scenario) {
	return scenario === 'many' ? 100 : 3;
}

// Keep the draft as immutable repeated text, not an array of serialized chapters.
export function draft(scenario: Scenario, number: number) {
	if (number !== 1) {
		return { first: `Added ${number}`, unit: '', copies: 0 };
	}
	return {
		first: `${scenario}: "quoted" \\ line!\n`,
		unit: '🌊'.repeat(4096),
		copies: scenario === 'near-limit' ? 511 : 8,
	};
}
