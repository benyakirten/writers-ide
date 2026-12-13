import { EditorView, type DirectEditorProps } from 'prosemirror-view';
import type { EditorState, Plugin, Transaction } from 'prosemirror-state';
import { EditorMutationGate, editorMutationGate } from '../../state/editor-mutation-gate';

function isOrderedSubset(plugins: readonly Plugin[], baseline: readonly Plugin[]): boolean {
	let index = 0;
	for (const plugin of baseline) {
		if (plugin === plugins[index]) {
			index++;
		}
	}
	return index === plugins.length;
}

function preservesState(
	next: EditorState,
	previous: EditorState,
	baseline: readonly Plugin[],
): boolean {
	if (
		next.schema !== previous.schema ||
		next.doc !== previous.doc ||
		next.selection !== previous.selection ||
		next.storedMarks !== previous.storedMarks ||
		!isOrderedSubset(next.plugins, previous.plugins) ||
		!isOrderedSubset(baseline, next.plugins)
	) {
		return false;
	}
	return next.plugins.every((plugin) => plugin.getState(next) === plugin.getState(previous));
}

// Plugin-view setup can call public view methods before the subclass constructor returns.
const propsGates = new WeakMap<DirectEditorProps, EditorMutationGate>();

function guardedProps(props: DirectEditorProps, gate: EditorMutationGate): DirectEditorProps {
	const editable = props.editable;
	const dispatchTransaction = props.dispatchTransaction;
	function dispatch(this: EditorView, transaction: Transaction): void {
		if (!gate.confirmed) {
			dispatchTransaction?.call(this, transaction);
		}
	}
	const guarded: DirectEditorProps = {
		...props,
		// Keep the prop callable safe even when a caller replaces it through update/setProps.
		dispatchTransaction: dispatchTransaction ? dispatch : undefined,
		editable: (state) => {
			if (gate.confirmed) {
				return false;
			}
			const enabled = editable?.(state) ?? true;
			return !gate.confirmed && enabled;
		},
	};
	propsGates.set(guarded, gate);
	return guarded;
}

export class GuardedEditorView extends EditorView {
	declare private gate: EditorMutationGate | undefined;
	private readonly baselinePlugins: readonly Plugin[];

	get mutationGate(): EditorMutationGate {
		if (!this.gate) {
			this.gate = propsGates.get(this.props)!;
		}
		return this.gate;
	}
	private unsubscribe: () => void;

	constructor(
		place: ConstructorParameters<typeof EditorView>[0],
		props: DirectEditorProps,
		gate: EditorMutationGate = editorMutationGate,
	) {
		const dispatchTransaction = props.dispatchTransaction;
		function dispatch(this: GuardedEditorView, transaction: Transaction): void {
			if (gate.confirmed) {
				return;
			}
			if (dispatchTransaction) {
				dispatchTransaction.call(this, transaction);
				return;
			}
			const exit = gate.admit();
			if (!exit) {
				return;
			}
			try {
				const state = this.state.apply(transaction);
				this.installDispatchedState(state);
			} catch (error) {
				gate.fail(error);
				throw error;
			} finally {
				exit();
			}
		}
		super(place, guardedProps({ ...props, dispatchTransaction: dispatch }, gate));
		this.gate = gate;
		this.baselinePlugins = props.state.plugins;
		const dispatchToView = this.dispatch;
		this.dispatch = (transaction) => {
			if (!gate.confirmed) {
				dispatchToView(transaction);
			}
		};
		this.unsubscribe = gate.subscribe(() => {
			// Provider reads must see the cutoff even while an admitted update is on stack.
			this.editable = false;
			void gate.whenIdle().then(() => {
				if (this.isDestroyed) {
					return;
				}
				try {
					this.setProps({ editable: () => false });
				} catch (error) {
					gate.fail(error);
				}
			});
		});
	}

	override updateState(state: EditorState): void {
		this.checkState(state);
		this.installDispatchedState(state);
	}

	override update(props: DirectEditorProps): void {
		this.checkState(props.state);
		if (
			this.mutationGate.confirmed &&
			!isOrderedSubset(props.plugins ?? this.props.plugins ?? [], this.props.plugins ?? [])
		) {
			this.rejectUpdate();
		}
		const exit = this.mutationGate.track();
		try {
			super.update(guardedProps(props, this.mutationGate));
		} catch (error) {
			this.mutationGate.fail(error);
			throw error;
		} finally {
			exit();
		}
	}

	// setProps delegates to the public update override, including its state/plugin checks.
	override setProps(props: Partial<DirectEditorProps>): void {
		super.setProps(props);
	}

	/** Only the dispatch owner may install the final state of an already-admitted root. */
	installDispatchedState(state: EditorState): void {
		const exit = this.mutationGate.track();
		try {
			// Bypass our admission check for this install only, not for callbacks it invokes.
			super.updateState(state);
		} catch (error) {
			this.mutationGate.fail(error);
			throw error;
		} finally {
			exit();
		}
	}

	override destroy(): void {
		this.unsubscribe();
		super.destroy();
	}

	private checkState(state: EditorState): void {
		if (
			this.mutationGate.confirmed &&
			!preservesState(state, this.state, this.baselinePlugins ?? this.state.plugins)
		) {
			this.rejectUpdate();
		}
	}

	private rejectUpdate(): never {
		const error = new Error('Editor state update rejected after discard confirmation');
		this.mutationGate.fail(error);
		throw error;
	}
}
