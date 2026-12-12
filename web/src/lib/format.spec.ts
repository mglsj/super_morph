import { describe, expect, it } from 'vitest';
import { formatBytes, shortKey, timeAgo, plural } from './format.js';

describe('format', () => {
	it('formats bytes', () => {
		expect(formatBytes(500)).toBe('500 B');
		expect(formatBytes(21571278)).toBe('21 MB');
		expect(formatBytes(1536)).toBe('1.5 KB');
	});

	it('formats relative time', () => {
		const now = 1_000_000_000_000;
		expect(timeAgo(now / 1000 - 120, now)).toMatch(/2 minutes ago/);
		expect(timeAgo(now / 1000 - 3 * 86400, now)).toMatch(/3 days ago/);
	});

	it('shortens keys', () => {
		expect(shortKey('g8Ys9leTu2yeixojeR35HrNkK6eOSLpA6nNIizRutqI=')).toBe('g8Ys9l…tqI=');
		expect(shortKey('short')).toBe('short');
	});
});

describe('plural', () => {
	it('picks the form for the count', () => {
		expect(plural(1, 'patch', 'patches')).toBe('1 patch');
		expect(plural(0, 'profile')).toBe('0 profiles');
		expect(plural(3, 'option')).toBe('3 options');
	});
});
