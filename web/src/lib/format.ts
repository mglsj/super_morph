/** Display helpers. */

export function formatBytes(n: number): string {
	if (n < 1024) return `${n} B`;
	const units = ['KB', 'MB', 'GB'];
	let v = n / 1024;
	let i = 0;
	while (v >= 1024 && i < units.length - 1) {
		v /= 1024;
		i++;
	}
	return `${v.toFixed(v < 10 ? 1 : 0)} ${units[i]}`;
}

const rtf = new Intl.RelativeTimeFormat(undefined, { numeric: 'auto' });

/** "3 minutes ago" for a unix timestamp in seconds. */
export function timeAgo(unixSeconds: number, now = Date.now()): string {
	const diff = unixSeconds - now / 1000;
	const steps: [Intl.RelativeTimeFormatUnit, number][] = [
		['second', 60],
		['minute', 60],
		['hour', 24],
		['day', 30],
		['month', 12],
		['year', Infinity]
	];
	let v = diff;
	for (const [unit, size] of steps) {
		if (Math.abs(v) < size) return rtf.format(Math.round(v), unit);
		v /= size;
	}
	return '';
}

/** Short form of a base64 public key for display. */
export const shortKey = (key: string) => (key.length > 12 ? `${key.slice(0, 6)}…${key.slice(-4)}` : key);

/** `1 patch`, `2 patches`. */
export const plural = (n: number, one: string, many = `${one}s`) => `${n} ${n === 1 ? one : many}`;
