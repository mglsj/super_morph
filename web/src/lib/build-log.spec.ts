import { describe, expect, it } from 'vitest';
import { logText, parseSteps, pendingSteps, stepSeconds, stepStatus } from './build-log.js';

const log = [
	'::phase::1000 Set up',
	'Building YouTube',
	'::phase::3500 Get the APK',
	'Downloading',
	'Downloaded'
];

describe('build log steps', () => {
	it('splits the log at markers', () => {
		const steps = parseSteps(log);
		expect(steps.map((s) => [s.name, s.start, s.lines])).toEqual([
			['Set up', 1000, ['Building YouTube']],
			['Get the APK', 3500, ['Downloading', 'Downloaded']]
		]);
	});

	it('keeps logs from before steps as one step', () => {
		expect(parseSteps(['a', 'b'])).toEqual([{ name: 'Log', start: null, lines: ['a', 'b'] }]);
		expect(parseSteps([])).toEqual([]);
	});

	it('times each step up to the next, the last up to the end', () => {
		const steps = parseSteps(log);
		expect(stepSeconds(steps, 0, null, 9000)).toBe(2.5);
		expect(stepSeconds(steps, 1, null, 9000)).toBe(5.5);
		expect(stepSeconds(steps, 1, 5, 9000)).toBe(1.5);
		expect(stepSeconds(parseSteps(['a']), 0, null, 9000)).toBeNull();
	});

	it('takes the last step status from the build', () => {
		expect(stepStatus(0, 2, 'failed')).toBe('succeeded');
		expect(stepStatus(1, 2, 'failed')).toBe('failed');
		expect(stepStatus(1, 2, 'running')).toBe('running');
	});

	it('lists the steps not reached yet', () => {
		expect(pendingSteps(parseSteps(log))).toEqual(['Choose patches', 'Prepare', 'Patch', 'Sign', 'Publish']);
		expect(pendingSteps([])).toHaveLength(7);
		expect(pendingSteps(parseSteps(['old']))).toEqual([]);
	});

	it('copies as text with headings', () => {
		expect(logText(parseSteps(log))).toBe(
			'## Set up\nBuilding YouTube\n\n## Get the APK\nDownloading\nDownloaded'
		);
		expect(logText(parseSteps(['a', 'b']))).toBe('a\nb');
	});
});
