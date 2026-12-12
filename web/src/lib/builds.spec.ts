import { describe, expect, it } from 'vitest';
import { formatDuration } from './builds.js';

describe('formatDuration', () => {
	it('formats seconds, minutes and hours', () => {
		expect(formatDuration(42)).toBe('42s');
		expect(formatDuration(65)).toBe('1m 05s');
		expect(formatDuration(3725)).toBe('1h 02m');
		expect(formatDuration(-3)).toBe('0s');
	});
});
