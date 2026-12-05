import { installHarness } from './enablement-harness.mjs';
import { control, denialCases } from './enablement-wire.mjs';
import { element, invoke, report, start } from './ui.mjs';

export async function run() {
	const identity = await start('probe');
	const client = control(identity, invoke);
	const cases = await denialCases(identity, invoke, client);
	element('h1', 'Actual native enablement denial probe');
	element('pre', JSON.stringify(cases, null, 2));
	installHarness(identity, async () => ({ cases }));
	await report(identity, cases);
}
