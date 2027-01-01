import { denyPlugin } from '../capture/fixture';
import { runRole } from './run';
import { denyCounter, denyWorkspace } from './transport';

void runRole('probe', async ({ session }, _trial, startProgress) => {
	startProgress()?.begin('denials');
	await denyWorkspace(session);
	await denyPlugin();
	await denyCounter(session);
	return {};
});
