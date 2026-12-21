import type { NodeViewConstructor } from 'prosemirror-view';

// This fixture checks image attributes, not asset loading. Keep the desktop CSP unchanged.
const image: NodeViewConstructor = (node, view) => {
	const dom = view.dom.ownerDocument.createElement('span');
	dom.className = 'writing-preview-image';
	dom.setAttribute('role', 'img');
	dom.setAttribute('aria-label', node.attrs.alt ?? 'Sample image');
	if (node.attrs.title) {
		dom.title = node.attrs.title;
	}
	dom.textContent = '▧';
	return { dom };
};

export const writingPreviewNodeViews = { image };
