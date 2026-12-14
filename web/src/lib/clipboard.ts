/**
 * Copies `text`. The Async Clipboard API only exists in secure contexts, and
 * this server is often opened over plain http on a LAN address, so it falls
 * back to the old `execCommand('copy')` (run it from a click handler).
 * Returns whether the text was copied.
 */
export async function copyText(text: string): Promise<boolean> {
	try {
		await navigator.clipboard.writeText(text);
		return true;
	} catch {
		return legacyCopy(text);
	}
}

function legacyCopy(text: string): boolean {
	const previousFocus = document.activeElement as HTMLElement | null;
	const field = Object.assign(document.createElement('textarea'), { value: text });
	field.setAttribute('readonly', '');
	field.style.cssText = 'position:fixed;inset-block-start:0;opacity:0';
	document.body.append(field);
	field.select();
	try {
		return document.execCommand('copy');
	} catch {
		return false;
	} finally {
		field.remove();
		// Selecting the field moved focus; give it back.
		previousFocus?.focus({ preventScroll: true });
	}
}
