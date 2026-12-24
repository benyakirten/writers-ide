import { expect, test } from '@playwright/test';

type Layout = {
	pages: number;
	peers: number;
	overflowingPages: number;
	raw: string;
	authored: string;
};
type Result = {
	authoredBaseline: string;
	withoutExplicitBreak: string;
	narrow: Layout;
	wide: Layout;
	bootstrap: { singlePage: boolean; matchesInput: boolean };
	reopened: Layout;
};

test('two real layouts and a reopened chapter preserve the same authored content', async ({
	page,
}) => {
	await page.goto('/?case=authored-content');
	await page.getByRole('button', { name: 'Compare layouts' }).click();
	const output = page.getByTestId('authored-content-result');
	await expect(output).not.toHaveText('');
	const proof: Result = JSON.parse((await output.textContent()) ?? '');

	expect(proof.narrow.pages).toBeGreaterThan(proof.wide.pages);
	expect(proof.wide.peers).toBeGreaterThan(0);
	expect(proof.narrow.peers).toBeGreaterThan(proof.wide.peers);
	expect(proof.narrow.raw).not.toBe(proof.wide.raw);
	for (const layout of [proof.narrow, proof.wide, proof.reopened]) {
		expect(layout.overflowingPages).toBe(0);
		expect(layout.authored).toBe(proof.authoredBaseline);
	}
	expect(proof.bootstrap).toEqual({ singlePage: true, matchesInput: true });
	expect(proof.reopened.pages).toBe(proof.narrow.pages);
	expect(JSON.parse(proof.narrow.authored)).toEqual([
		expect.objectContaining({
			type: 'paragraph',
			attrs: { indent: 2, align: 'center' },
			content: [expect.objectContaining({ type: 'text', marks: [{ type: 'bold' }] })],
		}),
		{ type: 'pageEnd' },
		expect.objectContaining({
			type: 'paragraph',
			content: [
				{ type: 'text', marks: [{ type: 'italic' }], text: 'The next passage starts here.' },
			],
		}),
	]);
	expect(proof.withoutExplicitBreak).not.toBe(proof.authoredBaseline);
});

test('a split heading has no continuation marker for storage to recover', async ({ page }) => {
	await page.goto('/?case=authored-content');
	await page.getByRole('button', { name: 'Check split heading' }).click();
	const output = page.getByTestId('authored-heading-result');
	await expect(output).not.toHaveText('');
	const proof: { baseline: string; narrow: Layout } = JSON.parse(
		(await output.textContent()) ?? '',
	);

	expect(proof.narrow.pages).toBeGreaterThan(1);
	expect(proof.narrow.peers).toBe(0);
	expect(proof.narrow.overflowingPages).toBe(0);
	expect(JSON.parse(proof.baseline)).toHaveLength(1);
	const blocks: { type: string }[] = JSON.parse(proof.narrow.authored);
	expect(blocks.length).toBeGreaterThan(1);
	expect(blocks.every(({ type }) => type === 'heading')).toBe(true);
});
