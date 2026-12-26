import { EditorState, type Transaction } from 'prosemirror-state';
import { EditorView, type DirectEditorProps } from 'prosemirror-view';

function total(samples: number[]): number {
	return samples.reduce((sum, sample) => sum + sample, 0);
}

// This fixture runs one editor at a time. Restore the prototypes before the next phase.
export function startProseMirrorUpdateProbe() {
	const modelApply: number[] = [];
	const documentView: number[] = [];
	const otherView: number[] = [];
	const applyTransaction = EditorState.prototype.applyTransaction;
	const updateState = EditorView.prototype.updateState;
	const update = EditorView.prototype.update;

	EditorState.prototype.applyTransaction = function (this: EditorState, transaction: Transaction) {
		const started = performance.now();
		try {
			return applyTransaction.call(this, transaction);
		} finally {
			modelApply.push(performance.now() - started);
		}
	};
	EditorView.prototype.updateState = function (this: EditorView, state: EditorState) {
		const samples = this.state.doc === state.doc ? otherView : documentView;
		const started = performance.now();
		try {
			updateState.call(this, state);
		} finally {
			samples.push(performance.now() - started);
		}
	};
	EditorView.prototype.update = function (this: EditorView, props: DirectEditorProps) {
		const samples = this.state.doc === props.state.doc ? otherView : documentView;
		const started = performance.now();
		try {
			update.call(this, props);
		} finally {
			samples.push(performance.now() - started);
		}
	};

	return () => {
		EditorState.prototype.applyTransaction = applyTransaction;
		EditorView.prototype.updateState = updateState;
		EditorView.prototype.update = update;
		return {
			modelApplyMs: total(modelApply),
			documentViewMs: total(documentView),
			otherViewMs: total(otherView),
			updateSamplesMs: { modelApply, documentView, otherView },
		};
	};
}
