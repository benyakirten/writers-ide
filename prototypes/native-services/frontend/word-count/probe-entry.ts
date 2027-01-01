import { denyPlugin } from '../capture/fixture';
import { runRole } from './run';
import { denyCounter, denyWorkspace } from './transport';

void runRole('probe', async ({ session }) => {
	await denyWorkspace(session);
	await denyPlugin();
	await denyCounter(session);
	return {};
});
