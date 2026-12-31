import { denyPlugin, run } from '../capture/fixture';
import { fields, id } from '../capture/wire';
import { denyCounter, denyWorkspace } from './transport';

void run(async (session, context) => {
	fields(context, 'session');
	id(session);
	await denyWorkspace(session);
	await denyPlugin();
	await denyCounter(session);
	return 'passed';
});
