import { denyEditor, denyPlugin, run } from './fixture';
import { fields } from './wire';

void run(async (session, context) => {
	fields(context, 'session');
	await denyEditor(session);
	await denyPlugin();
	return 'passed';
});
