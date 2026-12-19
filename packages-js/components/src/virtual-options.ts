export const optionHeight = 32;
const overscan = 3;

export function optionWindow(count: number, scrollTop: number, height: number) {
	const start = Math.min(count, Math.max(0, Math.floor(scrollTop / optionHeight) - overscan));
	const end = Math.min(count, Math.ceil((scrollTop + height) / optionHeight) + overscan);
	return { start, end };
}

export function revealOption(index: number, scrollTop: number, height: number) {
	const top = index * optionHeight;
	const bottom = top + optionHeight;
	if (top < scrollTop) {
		return top;
	}
	if (bottom > scrollTop + height) {
		return bottom - height;
	}
	return scrollTop;
}
