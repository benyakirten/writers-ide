import type { Chapter, ProjectOutline } from './project';
import { createCaptureState, type FrozenCapture, type Order } from './capture-state';

type Mode = 'live' | 'recorded';
type Position = { commit: string; generation: number };
type Capture = Position & {
	sequence?: number;
	outline?: readonly Chapter[];
	edits?: { id: string; document: string }[];
	retired?: string[];
};

export interface CaptureProbe {
	request(mode: Mode): Promise<Capture>;
	status(): { sequence: number; submitted: number; serialized: number };
}

interface BrowserFixture {
	connect(probe: CaptureProbe): void;
	pin(position: Position): Promise<void>;
}

// The browser harness supplies the ordering check. There is no native capture route.
export function openCaptureFixture(project: ProjectOutline, order: Order) {
	const fixture = Reflect.get(window, '__writersIdeCaptureFixture') as BrowserFixture | undefined;
	if (!fixture) {
		return;
	}
	const state = createCaptureState(project, order);
	let serialized = 0;
	const transport = fixture;
	async function request(mode: Mode): Promise<Capture> {
		const frozen = await state.request(mode, (position) => transport.pin(position));
		return serialize(frozen);
	}

	function serialize(frozen: FrozenCapture): Capture {
		if (state.signal.aborted) {
			throw new Error('Capture unavailable');
		}
		if (!frozen.bodies) {
			return { ...frozen.position };
		}
		const edits = [];
		for (const [id, doc] of frozen.bodies) {
			const document = JSON.stringify(doc.toJSON());
			serialized++;
			edits.push({ id, document });
		}
		return {
			...frozen.position,
			sequence: frozen.sequence,
			outline: frozen.outline,
			retired: frozen.retired,
			edits,
		};
	}

	function status() {
		const { sequence, submitted } = state.status();
		return { sequence, submitted, serialized };
	}
	fixture.connect({ request, status });
	return state;
}
